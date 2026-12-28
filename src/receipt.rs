//! plan2 5: 압축영수증 (기본 꺼짐). 압축이 끝나면 압축 파일 옆에 작은 글자 파일을 만든다.
//! - 이름: `자료.zip.압축영수증.txt`(한국어 화면) / `자료.zip.receipt.txt`(그 밖). 있으면 덮지 않고 ` (2)`.
//! - 옛 이름(`.영수증.txt`, `.receipt.txt`)과 옛 머리글(`햄순이zip 영수증`)도 읽어 맞춰 본다.
//! - UTF-8 + BOM. 만든 때(시간대 포함)·압축 파일 이름·크기·조각마다 SHA-256·형식/방식/암호·개수.
//! - 넣지 않는 것: PC 이름·사용자 이름·전체 경로·암호·받는 사람. 압축 안의 상대 경로와 압축 파일 이름만.
//! - 영수증은 내 기록용. 쓴 뒤에는 읽기 전용으로 둔다. 화면에는 '증명'이라는 말을 쓰지 않는다.
//! - [`check`]: 영수증 옆의 압축 파일을 다시 해시해 같은지 본다. 해시 줄만 읽는다.
use crate::compress::{CompressOptions, CompressReport, Format, Method};
use crate::error::{Error, Result};
use crate::extract::{extract_listing, ExtractOptions};
use crate::model::{Control, EntryKind};
use crate::secret::Secret;
use crate::tempdir::TempRoot;
use std::path::{Path, PathBuf};

/// 0 = 만들지 않음 (기본)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// 압축 파일 이름·크기·SHA-256·형식·개수
    Summary = 1,
    /// + 파일별 이름·크기
    List = 2,
    /// + 파일별 SHA-256 (느려짐)
    Hashes = 3,
}

impl Level {
    pub fn from_u8(n: u8) -> Option<Level> {
        match n {
            1 => Some(Level::Summary),
            2 => Some(Level::List),
            3 => Some(Level::Hashes),
            _ => None,
        }
    }
}

const HEAD: &str = "햄순이zip 압축영수증";
const HEAD_OLD: &str = "햄순이zip 영수증";

/// 영수증 첫 줄이 어느 언어로든 우리 머리글인가 (새·옛 머리글, 12개 언어)
fn is_head(line: &str) -> bool {
    is_head_key(line, HEAD) || is_head_key(line, HEAD_OLD)
}

fn is_head_key(line: &str, key: &'static str) -> bool {
    line == key || crate::i18n::FILES.iter().any(|(c, _)| crate::i18n::tr_in(c, key) == line)
}

/// 문구를 `code` 언어로 옮기고 {a0}… 자리를 채운다
fn tx(code: &str, key: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut s = crate::i18n::tr_in(code, key);
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("{{a{i}}}"), &a.to_string());
    }
    s
}
/// 이 개수보다 많으면 파일 목록은 앞부분만 적음
pub const MAX_LIST: usize = 200_000;

/// 영수증 파일 이름 꼬리 (화면 언어로)
pub fn suffix(korean: bool) -> &'static str {
    if korean { ".압축영수증.txt" } else { ".receipt.txt" }
}

/// 이 이름이 영수증처럼 보이는지 (끌어다 놓기용): 새·옛 꼬리, ` (2)` 붙은 것 포함
pub fn looks_like(path: &Path) -> bool {
    let Some(n) = path.file_name().and_then(|n| n.to_str()) else { return false };
    let l = n.to_lowercase();
    let Some(stem) = l.strip_suffix(".txt") else { return false };
    let stem = strip_copy_no(stem);
    stem.ends_with(".압축영수증") || stem.ends_with(".영수증") || stem.ends_with(".receipt")
}

/// 이 압축 파일 옆에 영수증이 있는지 (정리 창 표시용, 이름만 봄)
pub fn exists_for(archive: &Path) -> bool {
    path_for(archive).is_some()
}

/// 압축 파일 옆에 있는 영수증 경로 (새·옛 꼬리, 처음 찾은 것)
pub fn path_for(archive: &Path) -> Option<PathBuf> {
    let name = archive.file_name()?.to_string_lossy().into_owned();
    let dir = archive.parent().unwrap_or(Path::new(""));
    for tail in [".압축영수증.txt", ".영수증.txt", ".receipt.txt"] {
        let p = dir.join(format!("{name}{tail}"));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// 「이름 (2)」 → 「이름」
fn strip_copy_no(s: &str) -> &str {
    if let Some(open) = s.rfind(" (") {
        let tail = &s[open + 2..];
        if let Some(num) = tail.strip_suffix(')') {
            if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
                return &s[..open];
            }
        }
    }
    s
}

/// 덮지 않는 이름: 있으면 `이름.압축영수증 (2).txt`, (3)…
pub fn free_path(archive: &Path, korean: bool) -> PathBuf {
    let dir = archive.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tail = suffix(korean);
    let first = dir.join(format!("{name}{tail}"));
    if !first.exists() {
        return first;
    }
    let base = tail.strip_suffix(".txt").unwrap_or(tail);
    for i in 2..10_000 {
        let p = dir.join(format!("{name}{base} ({i}).txt"));
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{name}{base} ({}).txt", std::process::id()))
}

/// 1234567 → "1,234,567"
fn commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// 「ZIP · Deflate · 암호 있음(AES-256)」
fn format_line(report: &CompressReport, opts: &CompressOptions, code: &str) -> String {
    let fmt = match opts.format {
        Format::Zip => "ZIP",
        Format::SevenZ => "7Z",
        Format::Tar => "TAR",
        Format::TarGz => "TAR.GZ",
        Format::TarXz => "TAR.XZ",
        Format::TarZst => "TAR.ZST",
    };
    let method = match opts.format {
        Format::Zip if report.zip_zstd => "Zstd",
        Format::Zip => match opts.method {
            Method::Store => "Store",
            _ => "Deflate",
        },
        Format::SevenZ => "LZMA2",
        Format::Tar => "-",
        Format::TarGz => "gzip",
        Format::TarXz => "xz",
        Format::TarZst => "zstd",
    };
    let enc = if !report.encrypted {
        tx(code, "암호 없음", &[])
    } else {
        let how = if report.zip_crypto { "ZipCrypto" } else { "AES-256" };
        if opts.format == Format::SevenZ && opts.encrypt_names {
            tx(code, "암호 있음({a0}, 파일 이름까지)", &[&how])
        } else {
            tx(code, "암호 있음({a0})", &[&how])
        }
    };
    format!("{fmt} · {method} · {enc}")
}

/// 「만든 때」 — ISO 8601, 초와 시간대까지 (예: `T14:56:00+09:00`). 언어와 상관없이 같음.
/// 옛 영수증(` 14:56 (+09:00)`)도 그대로 읽힘 — 맞춰 보기는 날짜 줄을 읽지 않는다.
pub fn iso_time(now: &crate::model::Stamp, off_min: i32) -> String {
    let sign = if off_min < 0 { '-' } else { '+' };
    let o = off_min.unsigned_abs();
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}", now.year, now.month, now.day, now.hour, now.minute, now.second, o / 60, o % 60)
}

/// 영수증 글을 만든다 (파일에 쓰지 않음). 압축 파일과 조각을 다시 읽어 SHA-256 을 계산한다.
/// `parts_sha` 가 비어 있지 않으면(만든 뒤 검사에서 이미 계산) 그걸 쓴다.
pub fn build(report: &CompressReport, opts: &CompressOptions, level: Level, ko: bool, ctl: &Control, tmp: &TempRoot) -> Result<String> {
    build_in(report, opts, level, if ko { "ko" } else { "en" }, ctl, tmp)
}

/// [`build`] 를 12개 언어 중 `code` 로
pub fn build_in(report: &CompressReport, opts: &CompressOptions, level: Level, code: &str, ctl: &Control, tmp: &TempRoot) -> Result<String> {
    let parts: Vec<PathBuf> = if report.parts.is_empty() { vec![report.output.clone()] } else { report.parts.clone() };
    let sums: Vec<(PathBuf, String)> = if report.sha256.len() == parts.len() { report.sha256.clone() } else { crate::verify::sha256_parts(&parts, ctl)? };
    let total: u64 = parts.iter().map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum();
    let (now, off) = crate::platform::now_local_with_offset();
    let when = iso_time(&now, off);
    let mut t = String::new();
    let line = |t: &mut String, s: String| {
        t.push_str(&s);
        t.push_str("\r\n");
    };
    line(&mut t, tx(code, HEAD, &[]));
    let name = file_name(&report.output);
    line(&mut t, tx(code, "만든 때: {a0}", &[&when]));
    if parts.len() > 1 {
        line(&mut t, tx(code, "압축 파일: {a0} (조각 {a1}개)", &[&name, &parts.len()]));
    } else {
        line(&mut t, tx(code, "압축 파일: {a0}", &[&name]));
    }
    line(&mut t, tx(code, "크기: {a0} 바이트", &[&commas(total)]));
    for (p, h) in &sums {
        line(&mut t, format!("SHA-256 ({}): {h}", file_name(p)));
    }
    line(&mut t, format!("{}: {}", tx(code, "형식", &[]), format_line(report, opts, code)));
    line(&mut t, tx(code, "들어 있는 파일: {a0}개, 폴더 {a1}개, 원본 합계 {a2} 바이트", &[&commas(report.files), &commas(report.dirs), &commas(report.bytes_in)]));
    if report.clean_info.any() {
        line(&mut t, tx(code, "압축 파일 정보 지우기: 켬 (아래 크기·SHA-256은 지운 뒤의 내용)", &[]));
    }
    if level >= Level::List {
        let l = crate::open::open_archive_with(&report.output, opts.password.as_ref())?;
        let mut files: Vec<(String, u64)> = l.entries.iter().filter(|e| e.kind == EntryKind::File).map(|e| (e.path.clone(), e.size)).collect();
        files.sort();
        let hashes = if level == Level::Hashes {
            let tap = std::sync::Arc::new(crate::compare::Hashes::default());
            let mut xo = ExtractOptions { test_only: true, password: opts.password.clone(), tap: Some(tap.clone()), ..Default::default() };
            xo.limits.allow_big = true;
            xo.limits.allow_ratio = true;
            xo.limits.allow_many = true;
            extract_listing(&l, &std::env::temp_dir(), &xo, ctl, tmp)?;
            let done = std::mem::take(&mut *tap.done.lock().unwrap_or_else(|e| e.into_inner()));
            Some(done)
        } else {
            None
        };
        line(&mut t, String::new());
        line(&mut t, tx(code, if hashes.is_some() { "파일 목록 (이름 · 크기 · SHA-256)" } else { "파일 목록 (이름 · 크기)" }, &[]));
        for (i, (p, size)) in files.iter().enumerate() {
            if i >= MAX_LIST {
                line(&mut t, tx(code, "… 그 밖에 {a0}개", &[&(files.len() - MAX_LIST)]));
                break;
            }
            ctl.check()?;
            let p = p.replace(['\r', '\n'], " ");
            match &hashes {
                Some(h) => {
                    let hex = h.get(&p).map(|d| d.iter().map(|b| format!("{b:02x}")).collect::<String>()).unwrap_or_else(|| "-".into());
                    line(&mut t, format!("{p} · {} · {hex}", commas(*size)));
                }
                None => line(&mut t, format!("{p} · {}", commas(*size))),
            }
        }
    }
    // `sha256sum -c 이 영수증` 으로 바로 확인할 수 있는 줄 (압축 파일·조각마다 `해시(소문자) 이름`).
    // 맨 아래 구역에 두고, 다른 줄은 sha256sum 이 '모양이 다른 줄'로 건너뛴다.
    line(&mut t, String::new());
    line(&mut t, tx(code, "sha256sum -c 용 (리눅스):", &[]));
    for (p, h) in &sums {
        line(&mut t, format!("{}  {}", h.to_ascii_lowercase(), file_name(p)));
    }
    line(&mut t, String::new());
    let ver = env!("HZ_VERSION");
    line(&mut t, tx(code, "햄순이zip {a0} · 이 파일은 내 PC에만 만들어졌고 어디에도 보내지 않았어요. 내 기록용이에요.", &[&ver]));
    Ok(t)
}

/// 영수증을 만들어 압축 파일 옆에 쓴다 (덮지 않음). 만든 경로
pub fn write(report: &CompressReport, opts: &CompressOptions, level: Level, ko: bool, ctl: &Control, tmp: &TempRoot) -> Result<PathBuf> {
    write_in(report, opts, level, if ko { "ko" } else { "en" }, ctl, tmp)
}

/// [`write`] 를 12개 언어 중 `code` 로 (파일 이름 꼬리는 한국어면 `.압축영수증.txt`, 그 밖은 `.receipt.txt`)
pub fn write_in(report: &CompressReport, opts: &CompressOptions, level: Level, code: &str, ctl: &Control, tmp: &TempRoot) -> Result<PathBuf> {
    let text = build_in(report, opts, level, code, ctl, tmp)?;
    let path = free_path(&report.output, code == "ko");
    let mut bytes = Vec::with_capacity(text.len() + 3);
    bytes.extend_from_slice(b"\xEF\xBB\xBF");
    bytes.extend_from_slice(text.as_bytes());
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(Error::Io)?;
    f.write_all(&bytes).map_err(Error::Io)?;
    drop(f);
    crate::platform::set_file_readonly(&path, true);
    Ok(path)
}

/// 되돌리기: 고치면서 다시 적은 영수증을 원래 내용으로 돌려놓는다 (읽기 전용 유지)
pub fn put_back(path: &Path, old: &[u8]) -> std::io::Result<()> {
    clear_readonly(path);
    let r = std::fs::write(path, old);
    crate::platform::set_file_readonly(path, true);
    r
}

/// 앱이 영수증을 지우거나 바꿔야 할 때: 읽기 전용을 먼저 푼다
pub fn clear_readonly(path: &Path) {
    crate::platform::set_file_readonly(path, false);
}

/// 압축이 끝난 뒤 영수증을 붙인다 (`level` 0 이면 아무것도 안 함). 실패해도 압축은 성공 그대로, 까닭만 적어 둔다
pub fn attach(rep: &mut CompressReport, opts: &CompressOptions, level: u8, ctl: &Control, tmp: &TempRoot) {
    attach_with(rep, opts, level, false, ctl, tmp)
}

/// 암호를 걸었으면 「파일 목록」·「파일별 SHA-256」을 기본으로 막는다 (요약 1 로).
/// 영수증은 암호 없이 읽히는 글자 파일이라, 이름이나 파일별 해시만으로도 안에 든 파일을 맞춰 볼 수 있기 때문.
/// `allow_detail` = 사용자가 경고를 보고 그래도 켠 경우만 true
pub fn safe_level(level: u8, encrypted: bool, allow_detail: bool) -> u8 {
    if encrypted && level >= Level::List as u8 && !allow_detail { Level::Summary as u8 } else { level }
}

/// [`attach`] + 암호 걸린 압축의 자세한 단계 허락 여부
pub fn attach_with(rep: &mut CompressReport, opts: &CompressOptions, level: u8, allow_detail: bool, ctl: &Control, tmp: &TempRoot) {
    let level = safe_level(level, opts.password.is_some(), allow_detail);
    let Some(level) = Level::from_u8(level) else { return };
    let code = crate::i18n::lang();
    rep.receipt = Some(write_in(rep, opts, level, code, ctl, tmp).map_err(|e| e.to_string()));
}

/// 기존 영수증에서 단계를 읽는다. 파일별 해시 줄이 있으면 Hashes, 이름·크기 줄만 있으면 List, 아니면 Summary.
pub fn infer_level(text: &str) -> Level {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut saw_list = false;
    for l in text.lines() {
        let l = l.trim();
        let Some((left, right)) = l.rsplit_once(" · ") else { continue };
        if right.len() == 64 && right.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Level::Hashes;
        }
        if left.contains(" · ") || right.chars().any(|c| c.is_ascii_digit()) {
            saw_list = true;
        }
    }
    if saw_list { Level::List } else { Level::Summary }
}

/// 파일을 넣거나 고친 뒤, 옆에 있던 영수증을 같은 단계로 다시 적어 맞춘다. 없으면 아무것도 안 한다. 실패해도 고치기는 그대로 둔다.
pub fn refresh_for(archive: &Path, opts: &CompressOptions, password: Option<&Secret>, ctl: &Control, tmp: &TempRoot) {
    let Some(path) = path_for(archive) else { return };
    let Ok(raw) = std::fs::read(&path) else { return };
    if raw.len() > 64 * 1024 * 1024 {
        return;
    }
    let text = String::from_utf8_lossy(&raw);
    let level = infer_level(&text);
    let code = if path.to_string_lossy().contains("영수증") { "ko" } else { "en" };
    let listing = crate::open::open_archive_with(archive, password).ok();
    let (files, dirs, bytes_in, encrypted) = if let Some(l) = &listing {
        let is_idx = |p: &str| crate::compress::is_ai_index_name(p);
        let files = l.entries.iter().filter(|e| e.kind == EntryKind::File && !is_idx(&e.path)).count() as u64;
        let dirs = l.entries.iter().filter(|e| e.kind == EntryKind::Dir).count() as u64;
        let bytes_in = l.entries.iter().filter(|e| e.kind == EntryKind::File && !is_idx(&e.path)).map(|e| e.size).sum();
        let encrypted = l.inner_zip.is_some() || l.entries.iter().any(|e| e.encrypted);
        (files, dirs, bytes_in, encrypted)
    } else {
        (0, 0, 0, password.is_some() || opts.password.is_some())
    };
    let allow_detail = level >= Level::List;
    let Some(level) = Level::from_u8(safe_level(level as u8, encrypted, allow_detail)) else { return };
    let meta_len = std::fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
    let report = CompressReport {
        output: archive.to_path_buf(),
        files,
        dirs,
        bytes_in,
        bytes_out: meta_len,
        skipped: Vec::new(),
        parts: vec![archive.to_path_buf()],
        encrypted,
        name_fallbacks: 0,
        zip_crypto: opts.zip_crypto && encrypted,
        zip_zstd: false,
        clean_info: Default::default(),
        clean: Default::default(),
        kept_as_is: 0,
        verify: None,
        sha256: Vec::new(),
        locked: Vec::new(),
        dev_excluded: Vec::new(),
        receipt: None,
        solid_plan: None,
        ai_zip_plain: false,
        renamed_inputs: Vec::new(),
    };
    // 파일 목록·파일별 해시 단계는 안쪽을 다시 읽으므로, 고칠 때 받은 암호를 쓴다 (없으면 예전 영수증이 그대로 남아 「다름」이 떴음)
    let with_pw;
    let opts = if opts.password.is_none() && password.is_some() {
        with_pw = CompressOptions { password: password.cloned(), ..opts.clone() };
        &with_pw
    } else {
        opts
    };
    let Ok(new_text) = build_in(&report, opts, level, code, ctl, tmp) else { return };
    clear_readonly(&path);
    let mut bytes = Vec::with_capacity(new_text.len() + 3);
    bytes.extend_from_slice(b"\xEF\xBB\xBF");
    bytes.extend_from_slice(new_text.as_bytes());
    if std::fs::write(&path, &bytes).is_err() {
        return;
    }
    crate::platform::set_file_readonly(&path, true);
}


/// 영수증 검사 결과
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// 모든 조각이 영수증과 같음
    Same,
    /// 다른 조각 이름들
    Differs(Vec<String>),
    /// 옆에 없는 조각 이름들
    Missing(Vec<String>),
    /// 영수증 모양이 아님
    Unreadable,
}

/// 해시 줄만 읽는다: `SHA-256 (이름): 64자`, 부터는 `64자 이름`(sha256sum 형식) 줄도.
/// 이름에 경로 구분자가 있으면 거절. 같은 이름이 두 형식에 다 있으면 해시가 같아야 함 (다르면 읽지 않음)
pub fn parse(text: &str) -> Option<Vec<(String, String)>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    let head = lines.next()?.trim();
    if !is_head(head) {
        return None;
    }
    let bad_name = |name: &str| name.is_empty() || name.contains(['/', '\\', ':']) || name == "." || name == "..";
    let is_hex = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
    let mut out: Vec<(String, String)> = vec![];
    let add = |out: &mut Vec<(String, String)>, name: &str, hex: &str| -> bool {
        let hex = hex.to_ascii_lowercase();
        match out.iter().find(|(n, _)| n == name) {
            Some((_, h)) => *h == hex,
            None => {
                out.push((name.to_string(), hex));
                true
            }
        }
    };
    for l in lines {
        let l = l.trim_end();
        if let Some(rest) = l.strip_prefix("SHA-256 (") {
            let (name, hex) = rest.rsplit_once("): ")?;
            if !is_hex(hex) || bad_name(name) || !add(&mut out, name, hex) {
                return None;
            }
        } else if l.len() > 66 && l.is_char_boundary(64) && is_hex(&l[..64]) && (l[64..].starts_with("  ") || l[64..].starts_with(" *")) {
            let name = &l[66..];
            if bad_name(name) || !add(&mut out, name, &l[..64]) {
                return None;
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// 영수증 파일 옆의 압축 파일(조각)을 다시 해시해 비교. 영수증은 64MB 까지만 읽는다
pub fn check(receipt: &Path, ctl: &Control) -> Result<Check> {
    check_with(receipt, &[], ctl)
}

/// 짝을 못 찾은 조각 대신 사용자가 고른 파일로 맞춰 본다 (`picked` = (영수증 속 이름, 고른 파일))
pub fn check_with(receipt: &Path, picked: &[(String, PathBuf)], ctl: &Control) -> Result<Check> {
    let meta = std::fs::metadata(receipt).map_err(Error::Io)?;
    if meta.len() > 64 << 20 {
        return Ok(Check::Unreadable);
    }
    let bytes = std::fs::read(receipt).map_err(Error::Io)?;
    let Ok(text) = String::from_utf8(bytes) else { return Ok(Check::Unreadable) };
    let Some(sums) = parse(&text) else { return Ok(Check::Unreadable) };
    let dir = receipt.parent().map(Path::to_path_buf).unwrap_or_default();
    let (mut differs, mut missing) = (vec![], vec![]);
    let sums: Vec<(String, String, PathBuf)> = sums
        .into_iter()
        .map(|(name, want)| {
            let p = picked.iter().find(|(n, _)| *n == name).map(|(_, f)| f.clone()).unwrap_or_else(|| dir.join(&name));
            (name, want, p)
        })
        .collect();
    ctl.begin_phase(2);
    ctl.set_total(sums.iter().filter_map(|(_, _, p)| std::fs::metadata(p).ok().filter(|m| m.is_file())).map(|m| m.len()).sum::<u64>().max(1));
    for (name, want, p) in sums {
        if !p.is_file() {
            missing.push(name);
            continue;
        }
        let got = crate::verify::sha256_file(&p, ctl)?;
        if !got.eq_ignore_ascii_case(&want) {
            differs.push(name);
        }
    }
    Ok(if !missing.is_empty() {
        Check::Missing(missing)
    } else if !differs.is_empty() {
        Check::Differs(differs)
    } else {
        Check::Same
    })
}

/// 짝을 못 찾은 조각을 고른 파일들과 짝지음. 하나면 그 파일, 여럿이면 고른 개수가 같아야 하고 이름 순서대로.
/// 개수가 다르면 Err(고른 개수)
pub fn pair_picked(missing: &[String], mut files: Vec<PathBuf>) -> std::result::Result<Vec<(String, PathBuf)>, usize> {
    if files.len() != missing.len() {
        return Err(files.len());
    }
    files.sort();
    let mut names = missing.to_vec();
    names.sort();
    Ok(names.into_iter().zip(files).collect())
}

/// 영수증에 적힌 압축 파일(조각) 이름. 읽지 못하면 None (64MB 초과·깨짐·이진 파일)
pub fn names_in(path: &Path) -> Option<Vec<String>> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 64 << 20 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    Some(parse(&text)?.into_iter().map(|(n, _)| n).collect())
}

/// 놓은(또는 열린) 파일을 영수증 속 이름과 짝지음. 같은 이름부터 맞추고, 남은 것은 개수가 같으면 이름 순으로.
/// 개수가 안 맞으면 None
pub fn pair_dropped(names: &[String], mut files: Vec<PathBuf>) -> Option<Vec<(String, PathBuf)>> {
    if names.is_empty() {
        return None;
    }
    let mut leftover_names = Vec::new();
    let mut pairs = Vec::new();
    for name in names {
        if let Some(i) = files.iter().position(|f| f.file_name().is_some_and(|n| n == name.as_str())) {
            pairs.push((name.clone(), files.remove(i)));
        } else {
            leftover_names.push(name.clone());
        }
    }
    if leftover_names.is_empty() && files.is_empty() {
        return Some(pairs);
    }
    match pair_picked(&leftover_names, files) {
        Ok(more) => {
            pairs.extend(more);
            Some(pairs)
        }
        Err(_) => None,
    }
}
