//! 화면 없이 쓰는 명령줄 모드 (실제 윈도우에서 모든 형식을 자동으로 검증하기 위한 숨은 기능).
//! `hamsooni-zip.exe l|x|a|tree|--selftest …` — 평소 GUI 사용에는 영향 없음.
//! 결과는 표준 출력과 `--result <파일>` 둘 다에 쓴다 (GUI 서브시스템 exe 라 콘솔이 없을 수 있어서).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::compress::{compress, CompressOptions, Format, Level, Method};
use crate::error::Error;
use crate::extract::{extract, extract_listing, ExtractOptions};
use crate::model::{human_size, Control};
use crate::secret::Secret;
use crate::tempdir::TempRoot;

pub const COMMANDS: &[&str] = &["l", "x", "a", "t", "add", "del", "conv", "sfx", "tree", "repair", "receipt", "scan", "desktop", "formats", "--uninstall", "--version", "-V"];

pub fn is_cli(args: &[std::ffi::OsString]) -> bool {
    args.first().and_then(|a| a.to_str()).is_some_and(|a| COMMANDS.contains(&a))
}

struct Args {
    pos: Vec<String>,
    password: Option<String>,
    /// --password-stdin: 표준 입력에서 한 줄
    pw_stdin: bool,
    /// '--password' 만 쓰고 값이 없거나 '-': 콘솔이면 화면에 안 보이게 묻고, 아니면 표준 입력 한 줄
    pw_prompt: bool,
    /// 암호를 명령줄 값으로 직접 줌 (다른 프로그램·작업 기록에 보일 수 있어 알림)
    pw_inline: bool,
    result: Option<PathBuf>,
    format: Format,
    method: Method,
    level: Level,
    split: Option<u64>,
    solid: bool,
    hdr: bool,
    delete_exe: bool,
    keep_settings: bool,
    legacy_names: bool,
    /// --zipcrypto: ZIP 암호를 옛 방식(ZipCrypto)으로 (약함)
    zip_crypto: bool,
    /// --ai-zip: 목차 ZIP (맨 앞 목차 파일, 파일마다 따로 압축). 플래그 이름은 호환을 위해 유지
    ai_zip: bool,
    /// 아주 큰 파일·아주 높은 압축률도 묻지 않고 풀기 (GUI 의 '그래도 풀기')
    yes: bool,
    /// 손상된 항목만 빼고 풀기
    skip_damaged: bool,
    names: crate::zipname::NameEncoding,
    keep_mac: bool,
    /// --clean-info[=side,time,comment,gps]: 「압축 파일 정보 지우기」 (a·add·conv). 값 없으면 모두
    clean: crate::cleaninfo::CleanOpts,
    /// --threads=N: 압축 일꾼 수 (1 = 빠른 압축 끔, 0 또는 없음 = 자동)
    threads: Option<usize>,
    /// plan2 5: --receipt[=summary|list|hashes] (0 = 만들지 않음)
    receipt: u8,
    /// --keep-compressed=on|off: 이미 압축된 파일은 그대로 담기 (기본 on)
    keep_compressed: bool,
    /// --exclude-dev — node_modules·.git·target 등 개발 폴더 빼기
    exclude_dev: bool,
    merge: bool,
    on_conflict: Option<crate::extract::Resolve>,
    bad: Option<String>,
    /// --format 이나 --send 로 형식을 직접 정했는지 (안 정했으면 결과 이름 확장자를 따름)
    format_set: bool,
    /// desktop update: 옛 버전으로 바꾸는 것도 허락
    allow_downgrade: bool,
    /// a/conv: 만든 뒤 끝까지 풀어 검사하고 SHA-256 출력 (/gg)
    verify: bool,
}

impl Args {
    /// 빠른 압축: `--threads=1` 이면 끔
    fn fast(&self) -> bool {
        self.threads != Some(1)
    }
    fn threads_n(&self) -> usize {
        match self.threads {
            Some(n) if n > 1 => n,
            _ => 0,
        }
    }
}

/// 정보 지우기 결과 한 줄 덧붙이기: 고른 것, 뺀 보조 파일, 주석, 위치 지운 사진·못 지운 사진(이유별)
fn write_clean(out: &mut String, co: crate::cleaninfo::CleanOpts, c: &crate::cleaninfo::CleanTally) {
    use std::fmt::Write as _;
    let _ = write!(
        out,
        " clean={} side={} comment_removed={} gps_removed={} gps_not_removed={} gps_kept_format={} gps_kept_big={} gps_kept_unsafe={} gps_found={} photo_unchecked={} inner_unchecked={}",
        co.to_list(),
        c.side_skipped,
        c.comment_removed as u8,
        c.gps_removed,
        c.gps_not_removed(),
        c.gps_kept_format,
        c.gps_kept_big,
        c.gps_kept_unsafe,
        c.gps_found,
        c.photos_unchecked,
        c.inner_unchecked
    );
}

/// --verify 결과: 통과면 0 과 SHA-256 줄(sha256sum 꼴), 문제면 2 (압축 파일은 남겨 둠)
fn write_verify(out: &mut String, r: &crate::compress::CompressReport) -> i32 {
    use crate::verify::Verify;
    match &r.verify {
        None => 0,
        Some(Verify::Passed { files, bytes }) => {
            let _ = writeln!(out, "verify=passed files={files} bytes={bytes}");
            for (p, h) in &r.sha256 {
                let _ = writeln!(out, "sha256 {h}  {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            }
            0
        }
        Some(Verify::Failed(e)) => {
            let _ = writeln!(out, "verify=FAILED {e}");
            2
        }
        Some(Verify::Cancelled) => {
            let _ = writeln!(out, "verify=cancelled");
            1
        }
    }
}

fn parse(args: &[String]) -> Args {
    let mut a = Args { pos: vec![], password: None, pw_stdin: false, pw_prompt: false, pw_inline: false, result: None, format: Format::Zip, method: crate::compress::DEFAULT_ZIP_METHOD, level: Level::Normal, split: None, solid: true, hdr: true, delete_exe: false, keep_settings: false, legacy_names: false, zip_crypto: false, ai_zip: false, yes: false, skip_damaged: false, names: Default::default(), keep_mac: false, clean: crate::cleaninfo::CleanOpts::NONE, threads: None, receipt: 0, keep_compressed: true, merge: false, on_conflict: None, bad: None, allow_downgrade: false, verify: false, exclude_dev: false, format_set: false };
    // 예전엔 모르는 값(--format bogus 등)을 말없이 기본값으로 바꾸고, 모르는 옵션(--foo)은
    // 위치 인자로 받아 '--foo' 라는 폴더에 풀었음. 값이 빠진 옵션(맨 끝 --password)은 빈 값이 됐음. 이제 모두 사용법 오류.
    const TAKES_VALUE: &[&str] = &["--password", "-p", "--result", "--format", "--method", "--level", "--split", "--names", "--on-conflict"];
    let mut i = 0;
    while i < args.len() {
        let s = args[i].as_str();
        // 맨 끝의 '--password' 는 값을 묻는다는 뜻
        if matches!(s, "--password" | "-p") && i + 1 >= args.len() {
            a.pw_prompt = true;
            break;
        }
        if TAKES_VALUE.contains(&s) && i + 1 >= args.len() {
            a.bad.get_or_insert_with(|| format!("{s} (값 없음)"));
            break;
        }
        let mut val = || {
            i += 1;
            args.get(i).cloned().unwrap_or_default()
        };
        let mut bad = |v: String| {
            a.bad.get_or_insert(v);
        };
        match s {
            "--password" | "-p" => {
                let v = val();
                if v == "-" {
                    a.pw_prompt = true;
                } else {
                    a.password = Some(v);
                    a.pw_inline = true;
                }
            }
            "--password-stdin" => a.pw_stdin = true,
            "--result" => a.result = Some(PathBuf::from(val())),
            "--format" => {
                a.format_set = true;
                let v = val();
                match v.as_str() {
                    "zip" => a.format = Format::Zip,
                    "7z" => a.format = Format::SevenZ,
                    "tar" => a.format = Format::Tar,
                    "tar.gz" | "tgz" => a.format = Format::TarGz,
                    "tar.xz" | "txz" => a.format = Format::TarXz,
                    "tar.zst" | "tzst" => a.format = Format::TarZst,
                    _ => bad(format!("--format {v}")),
                }
            }
            "--method" => {
                let v = val();
                match v.as_str() {
                    "zstd" => a.method = Method::Zstd,
                    "store" => a.method = Method::Store,
                    "deflate" => a.method = Method::Deflate,
                    _ => bad(format!("--method {v}")),
                }
            }
            "--level" => {
                let v = val();
                match v.as_str() {
                    "fast" => a.level = Level::Fast,
                    "max" => a.level = Level::Max,
                    "normal" => a.level = Level::Normal,
                    _ => bad(format!("--level {v}")),
                }
            }
            "--split" => {
                let v = val();
                match crate::compress::parse_split(&v) {
                    Some(n) => a.split = Some(n),
                    None => bad(format!("--split {v}")),
                }
            }
            "--no-solid" => a.solid = false,
            "--no-header-encryption" => a.hdr = false,
            "--legacy-names" | "--cp949-names" => a.legacy_names = true,
            "--zipcrypto" | "--zip-crypto" => a.zip_crypto = true,
            "--ai-zip" => a.ai_zip = true,
            "--delete-exe" => a.delete_exe = true,
            "--keep-settings" => a.keep_settings = true,
            "--allow-downgrade" => a.allow_downgrade = true,
            "--verify" => a.verify = true,
            "--yes" | "-y" => a.yes = true,
            "--skip-damaged" => a.skip_damaged = true,
            "--names" => {
                let v = val();
                match crate::zipname::NameEncoding::from_key(&v) {
                    Some(n) => a.names = n,
                    None => bad(format!("--names {v}")),
                }
            }
            "--keep-mac-files" => a.keep_mac = true,
            "--clean-info" => a.clean = crate::cleaninfo::CleanOpts::ALL,
            // 보내기 좋게 = Deflate ZIP + 정보 지우기 + 나누기 (기본 13MB, --send=0 은 안 나눔). 뒤에 오는 --split 등이 이김
            v if v == "--send" || v.starts_with("--send=") => {
                let mb = if v == "--send" { Some(crate::settings::SEND_MB_DEFAULT) } else { v["--send=".len()..].parse::<u32>().ok().filter(|n| *n <= crate::settings::SEND_MB_MAX) };
                match mb {
                    Some(mb) => {
                        a.format_set = true;
                        a.format = Format::Zip;
                        a.method = Method::Deflate;
                        a.clean = crate::cleaninfo::CleanOpts::ALL;
                        a.split = if mb == 0 { None } else { Some(u64::from(mb) << 20) };
                    }
                    None => bad(v.to_string()),
                }
            }
            "--receipt" | "--receipt=summary" => a.receipt = 1,
            "--receipt=list" => a.receipt = 2,
            "--receipt=hashes" => a.receipt = 3,
            "--keep-compressed=on" => a.keep_compressed = true,
            "--keep-compressed=off" => a.keep_compressed = false,
            v if v.starts_with("--threads=") => match v["--threads=".len()..].parse::<usize>() {
                // yy: 이 PC 의 논리 코어 수까지 (0 = 자동)
                Ok(n) if n <= crate::zippar::logical_cores() => a.threads = Some(n),
                _ => a.bad = Some(v.to_string()),
            },
            v if v.starts_with("--clean-info=") => match crate::cleaninfo::CleanOpts::parse(&v["--clean-info=".len()..]) {
                Some(c) => a.clean = c,
                None => bad(v.to_string()),
            },
            "--merge" => a.merge = true,
            "--exclude-dev" => a.exclude_dev = true,
            "--on-conflict" => {
                let v = val();
                match v.as_str() {
                    "overwrite" => a.on_conflict = Some(crate::extract::Resolve::Overwrite),
                    "skip" => a.on_conflict = Some(crate::extract::Resolve::Skip),
                    "keep-both" => a.on_conflict = Some(crate::extract::Resolve::KeepBoth),
                    _ => bad(format!("--on-conflict {v}")),
                }
            }
            other if other.starts_with("--") && other.len() > 2 => bad(other.to_string()),
            other => a.pos.push(other.to_string()),
        }
        i += 1;
    }
    if a.on_conflict.is_some() && !a.merge {
        a.bad.get_or_insert_with(|| "--on-conflict (--merge 없이)".into());
    }
    a
}

/// a·conv 결과 형식 — 결과 이름 확장자와 맞춤. 전에는 `a 결과.7z …` 가 ZIP 을, `--format 7z` + `결과.zip` 이 7Z 를 만들었음.
/// 형식을 안 정했으면 확장자를 따르고, 정한 형식이 아는 확장자와 다르면 사용법 오류. --zipcrypto 는 ZIP 에서만.
fn out_format(a: &Args, o: &Path, out: &mut String) -> std::result::Result<Format, i32> {
    let format = match (format_of_name(o), a.format_set) {
        (Some(f), false) => f,
        (Some(f), true) if f != a.format => {
            let _ = writeln!(out, "ERR usage {}", crate::t!("알 수 없는 값이에요: {a0}", a0 = format!("--format {} (결과 이름 .{})", a.format.ext(), f.ext())));
            return Err(1);
        }
        _ => a.format,
    };
    if a.ai_zip && format != Format::Zip {
        let _ = writeln!(out, "ERR usage {}", crate::t!("알 수 없는 값이에요: {a0}", a0 = format!("--ai-zip (ZIP 에서만, 지금 .{})", format.ext())));
        return Err(1);
    }
    if a.zip_crypto && format != Format::Zip {
        let _ = writeln!(out, "ERR usage {}", crate::t!("알 수 없는 값이에요: {a0}", a0 = format!("--zipcrypto (ZIP 에서만, 지금 .{})", format.ext())));
        return Err(1);
    }
    Ok(format)
}

/// 결과 이름의 확장자로 아는 압축 형식 (모르는 확장자면 None → 정한 형식 그대로)
fn format_of_name(p: &Path) -> Option<Format> {
    let n = p.file_name()?.to_string_lossy().to_lowercase();
    [(".tar.gz", Format::TarGz), (".tgz", Format::TarGz), (".tar.xz", Format::TarXz), (".txz", Format::TarXz), (".tar.zst", Format::TarZst), (".tzst", Format::TarZst), (".tar", Format::Tar), (".7z", Format::SevenZ), (".zip", Format::Zip)]
        .into_iter()
        .find(|(e, _)| n.ends_with(e))
        .map(|(_, f)| f)
}

fn crc32_file(p: &Path) -> std::io::Result<u32> {
    use std::io::Read;
    let mut f = std::fs::File::open(p)?;
    let mut c = flate2::Crc::new();
    let mut b = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        c.update(&b[..n]);
    }
    Ok(c.sum())
}

fn tree(dir: &Path, base: &Path, out: &mut String) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut v: Vec<_> = rd.flatten().collect();
    v.sort_by_key(|e| e.file_name());
    for e in v {
        let p = e.path();
        let rel = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        match e.file_type() {
            Ok(t) if t.is_dir() => {
                let _ = writeln!(out, "D|{rel}");
                tree(&p, base, out);
            }
            Ok(t) if t.is_file() => {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                let _ = writeln!(out, "F|{rel}|{size}|{:08x}", crc32_file(&p).unwrap_or(0));
            }
            _ => {
                let _ = writeln!(out, "?|{rel}");
            }
        }
    }
}

fn cli_limits(a: &Args) -> crate::limits::Limits {
    crate::limits::Limits { allow_big: a.yes, allow_ratio: a.yes, allow_many: a.yes, zip_names: a.names, keep_mac_files: a.keep_mac, ..Default::default() }
}

/// --password-stdin / 값 없는 --password 의 암호를 채운다. 암호는 어디에도 쓰거나 기록하지 않는다.
/// - 표준 입력: 첫 줄만 (끝의 \r\n 제거). 비었거나 입력이 없으면 사용법 오류
/// - 콘솔(`console` 이 주어짐): 화면에 보이지 않게 묻는다
fn resolve_password(a: &mut Args, input: &mut dyn std::io::BufRead, console: Option<fn() -> Option<String>>) {
    if a.pw_stdin && (a.password.is_some() || a.pw_prompt) {
        a.bad.get_or_insert_with(|| "--password-stdin (--password 와 함께 쓸 수 없음)".into());
        return;
    }
    let got = match console {
        Some(ask) => ask(),
        None => {
            let mut line = String::new();
            match input.read_line(&mut line) {
                Ok(n) if n > 0 => {
                    let v = line.trim_end_matches(['\r', '\n']).to_string();
                    // 읽은 버퍼를 지운다 (암호를 메모리에 덜 남기려고)
                    zero_string(&mut line);
                    Some(v)
                }
                _ => None,
            }
        }
    };
    match got {
        Some(p) if !p.is_empty() => a.password = Some(p),
        _ => {
            a.bad.get_or_insert_with(|| if a.pw_stdin { "--password-stdin (입력 없음)".into() } else { "--password (값 없음)".into() });
        }
    }
}

fn zero_string(s: &mut String) {
    // SAFETY: 0 은 올바른 UTF-8
    unsafe { s.as_bytes_mut().fill(0) };
    s.clear();
}

/// 콘솔에서 암호를 화면에 보이지 않게 입력받는다 (윈도우 콘솔 API, 입력 반향 끔). 콘솔이 없으면 None.
#[cfg(windows)]
fn console_password() -> Option<String> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, ReadConsoleW, SetConsoleMode, WriteConsoleW, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, STD_ERROR_HANDLE, STD_INPUT_HANDLE};
    unsafe {
        let h = GetStdHandle(STD_INPUT_HANDLE);
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut mode = 0u32;
        if GetConsoleMode(h, &mut mode) == 0 {
            return None;
        }
        let err = GetStdHandle(STD_ERROR_HANDLE);
        let say = |t: &str| {
            let w: Vec<u16> = t.encode_utf16().collect();
            let mut n = 0u32;
            let mut m = 0u32;
            if !err.is_null() && err != INVALID_HANDLE_VALUE && GetConsoleMode(err, &mut m) != 0 {
                WriteConsoleW(err, w.as_ptr().cast(), w.len() as u32, &mut n, std::ptr::null());
            }
        };
        say(&format!("{} ", crate::t!("암호(화면에 보이지 않아요):")));
        SetConsoleMode(h, (mode & !ENABLE_ECHO_INPUT) | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT);
        let mut buf = vec![0u16; 1024];
        let mut n = 0u32;
        let ok = ReadConsoleW(h, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n, std::ptr::null());
        SetConsoleMode(h, mode);
        say("\r\n");
        let r = (ok != 0).then(|| String::from_utf16_lossy(&buf[..n as usize]).trim_end_matches(['\r', '\n']).to_string());
        buf.fill(0);
        r
    }
}

#[cfg(not(windows))]
fn console_password() -> Option<String> {
    None
}

/// x: 일부 항목만 풀렸을 때 (나머지는 실패·손상·보안상 건너뜀). 다른 코드(1·2..9·64)와 겹치지 않는 새 값
pub const EXIT_PARTIAL: i32 = 10;

/// 풀리지 않은 항목인가 (맥 보조 파일·사용자가 고른 건너뜀·이름만 바꿈은 제외)
fn is_unextracted(r: &crate::results::Row) -> bool {
    use crate::results::{Status, Why};
    match r.status {
        Status::Failed => true,
        Status::Skipped => !matches!(r.why, Why::Mac | Why::UserSkip),
        _ => false,
    }
}

fn extract_partial(r: &crate::extract::ExtractReport) -> bool {
    // 풀다가 패닉이 나서 손상으로 적힌 항목도 일부만 풀린 것. 끊긴 파일은 말없이 성공으로 치지 않음
    r.rows.iter().any(is_unextracted) || !r.damaged.is_empty() || r.stream_cut
}

/// 만들기·넣기에서 빼고 한 항목: 표준 출력에 이름과 이유, 표준 오류에도 한 줄씩 (스크립트가 바로 볼 수 있게). 일부만 담겼으니 종료 코드 10
fn report_left_out(out: &mut String, notes: &[crate::model::SkipNote]) {
    for s in notes {
        let _ = writeln!(out, "skipped_locked {}\t{}", s.path, s.reason);
        eprintln!("{}\t{}", s.path, s.reason);
    }
}

/// 링크·junction 이나 장치·파이프 같은 특수 파일이라 담지 않은 항목: 이름과 이유를 표준 출력·표준 오류에 한 줄씩 (뺀 항목이 있으니 첫 줄은 PARTIAL, 종료 코드 10)
fn report_skipped(out: &mut String, notes: &[crate::model::SkipNote]) -> bool {
    let mut any = false;
    for s in notes {
        let tag = if s.is_link() {
            "skipped_link"
        } else if s.is_special() {
            "skipped_special"
        } else {
            continue;
        };
        any = true;
        let _ = writeln!(out, "{tag} {}\t{}", s.path, s.reason);
        eprintln!("{}\t{}", s.path, s.reason);
    }
    any
}

fn exit_code(e: &Error) -> i32 {
    match e {
        Error::PasswordRequired => 3,
        Error::WrongPassword => 4,
        Error::Unsafe(_) => 5,
        Error::Bomb(_) => 6,
        Error::NeedsConfirm(_) => 7,
        Error::NoSpace { .. } => 8,
        Error::Conflicts(_) => 9,
        _ => 2,
    }
}

/// 명령 실행. 반환값 = 종료 코드
pub fn run(raw: Vec<std::ffi::OsString>) -> i32 {
    let mut args: Vec<String> = raw.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    drop(raw);
    let cmd = args[0].clone();
    let mut a = parse(&args[1..]);
    // 명령줄의 암호 사본은 다 읽었으니 지움 (윈도우가 보관하는 명령줄 원본은 지울 수 없어 아래에서 알림)
    for s in args.iter_mut() {
        zero_string(s);
    }
    if a.pw_inline {
        eprintln!("WARN {}", crate::t!("명령줄에 쓴 암호는 다른 프로그램이나 작업 기록에 보일 수 있어요. --password-stdin 이나 값 없는 --password 를 쓰면 화면에 보이지 않게 넣을 수 있어요"));
    }
    if a.pw_stdin || a.pw_prompt {
        let console = (!a.pw_stdin && std::io::IsTerminal::is_terminal(&std::io::stdin())).then_some(console_password as fn() -> Option<String>);
        resolve_password(&mut a, &mut std::io::stdin().lock(), console);
    }
    let mut out = String::new();
    let code = dispatch(&cmd, &a, &mut out);
    if let Some(p) = a.password.as_mut() {
        zero_string(p);
    }
    if let Some(r) = &a.result {
        // 'l --result 압축파일' 처럼 결과 파일 자리에 입력을 주면 압축 파일을 결과 글로 덮어썼음.
        // 입력과 같은 파일이거나, 이미 있는 큰 파일(결과 글이 아님)이면 쓰지 않는다.
        let same = |p: &str| match (std::fs::canonicalize(p), std::fs::canonicalize(r)) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        };
        let not_ours = match std::fs::metadata(r) {
            Err(_) => false,
            Ok(m) if m.is_dir() || m.len() > 64 << 20 => true,
            Ok(m) if m.len() == 0 => false,
            Ok(_) => {
                use std::io::Read;
                let mut head = [0u8; 16];
                let n = std::fs::File::open(r).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
                let h = String::from_utf8_lossy(&head[..n]);
                !["OK", "ERR", "STATUS", "D|", "F|", "사용", "햄순", "EXE", "7z ", "\u{feff}"].iter().any(|p| h.starts_with(p))
            }
        };
        if a.pos.iter().any(|p| same(p)) || not_ours {
            out.push_str("ERR usage --result\n");
        } else {
            let _ = std::fs::write(r, &out);
        }
    }
    print!("{out}");
    code
}

fn dispatch(cmd: &str, a: &Args, out: &mut String) -> i32 {
    let pw = a.password.as_deref().map(Secret::new);
    if let Some(b) = &a.bad {
        let _ = writeln!(out, "ERR usage {}", crate::t!("알 수 없는 값이에요: {a0}", a0 = b));
        return 1;
    }
    match cmd {
        "--version" | "-V" => {
            let _ = writeln!(out, "햄순이zip {} ({}) {}", env!("HZ_VERSION"), option_env!("HZ_COMMIT").unwrap_or("unknown"), crate::edition::MARK);
            0
        }
        "l" => {
            let Some(p) = a.pos.first() else { return usage(out) };
            note_online_only(out, p);
            match crate::open::open_archive_ex(Path::new(p), pw.as_ref(), &cli_limits(a)) {
                Ok(l) => {
                    let head = if l.stream_cut || l.entry_cap_hit { "PARTIAL" } else { "OK" };
                    let _ = writeln!(out, "{head} kind={} entries={} parts={} bytes={}", l.kind.label(), l.entries.len(), l.parts.paths.len(), l.file_len);
                    if l.outer_trailer_bad {
                        let _ = writeln!(out, "{}", crate::t!("⚠ 바깥 압축의 끝 검사값이 맞지 않아요. 목록과 푼 파일은 그대로 두었어요. 내용이 달라져 있을 수 있어요"));
                    }
                    if l.stream_cut {
                        let msg = crate::tarfmt::stream_cut_msg();
                        let _ = writeln!(out, "note_stream_cut={msg}");
                        eprintln!("{msg}");
                    }
                    if l.entry_cap_hit {
                        let msg = crate::tarfmt::entry_cap_msg(crate::ziprepair::repair_entry_cap());
                        let _ = writeln!(out, "note_stop={msg}");
                        eprintln!("{msg}");
                    }
                    for e in &l.entries {
                        let _ = writeln!(out, "{:?}|{}|{}|enc={}|weak={}", e.kind, e.path, if e.size_known() { e.size.to_string() } else { "?".into() }, e.encrypted, e.weak_crypto);
                    }
                    print_risk(out, &l.entries);
                    if l.stream_cut || l.entry_cap_hit { EXIT_PARTIAL } else { 0 }
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        // ZIP 고치기. repair <손상된.zip> [결과.zip] — 원본은 그대로, 결과가 없으면 '<이름> (고침).zip'
        "repair" => {
            let Some(p) = a.pos.first() else { return usage(out) };
            match crate::ziprepair::repair_with(Path::new(p), a.pos.get(1).map(Path::new), pw.as_ref(), &Control::new()) {
                Ok(r) => {
                    let head = if r.stop_reason.is_some() { "PARTIAL" } else { "OK" };
                    let _ = writeln!(out, "{head} found={} kept={} dropped={} unverified={} central={} nothing_wrong={}", r.found, r.kept, r.dropped, r.unverified, r.had_central, r.nothing_wrong);
                    if let Some(s) = &r.stop_reason {
                        let _ = writeln!(out, "note_stop={s}");
                        eprintln!("{s}");
                    }
                    if let Some(o) = &r.out {
                        let _ = writeln!(out, "out={}", o.display());
                    }
                    if let Some(m) = &r.missing_piece {
                        let _ = writeln!(out, "missing_piece={m}");
                    }
                    for row in r.rows.iter().filter(|x| x.status == crate::results::Status::Failed) {
                        let _ = writeln!(out, "dropped={}\t{}", row.path, row.reason());
                    }
                    if r.stop_reason.is_some() { EXIT_PARTIAL } else { 0 }
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        "x" => {
            let (Some(p), Some(d)) = (a.pos.first(), a.pos.get(1)) else { return usage(out) };
            // x 는 항목 이름을 고르는 값이 없다. 남는 이름을 말없이 버리고 전부 풀지 않도록 사용법 오류로 멈춘다
            if a.pos.len() > 2 {
                return usage(out);
            }
            note_online_only(out, p);
            // 동기화 폴더에 풀면 알림 (경로·환경 변수만 봄)
            if let Some(svc) = crate::cloud::sync_service(Path::new(d)) {
                let _ = writeln!(out, "note_cloud_dest={svc}");
            }
            let tmp = TempRoot::locate();
            let merge = crate::extract::MergeChoices { all: a.on_conflict, ..Default::default() };
            let mode = if a.merge { crate::extract::Mode::Merge } else { crate::extract::Mode::Smart };
            let limits = cli_limits(a);
            // 풀기 전에 이름만 보고 '주의할 파일'을 알려 준다 (막지 않음, 못 열면 말 없이 넘어감).
            // 연 목록을 그대로 풀기에 써서, tar.gz 같은 형식을 두 번 풀지 않는다.
            let opened = crate::open::open_archive_ex(Path::new(p), pw.as_ref(), &limits);
            if let Ok(l) = &opened {
                print_risk(out, &l.entries);
            }
            let opts = ExtractOptions { password: pw, limits, skip_damaged: a.skip_damaged, mode, merge, ..Default::default() };
            let result = match &opened {
                Ok(l) => extract_listing(l, Path::new(d), &opts, &Control::new(), &tmp),
                Err(_) => extract(Path::new(p), Path::new(d), &opts, &Control::new(), &tmp),
            };
            match result {
                Ok(r) => {
                    let head = if extract_partial(&r) { "PARTIAL" } else { "OK" };
                    let _ = writeln!(out, "{head} files={} dirs={} bytes={} skipped={} weak={}", r.files, r.dirs, r.bytes, r.skipped.len(), r.weak_crypto);
                    if r.outer_trailer_bad {
                        let _ = writeln!(out, "{}", crate::t!("⚠ 바깥 압축의 끝 검사값이 맞지 않아요. 목록과 푼 파일은 그대로 두었어요. 내용이 달라져 있을 수 있어요"));
                    }
                    if r.stream_cut {
                        let msg = crate::tarfmt::stream_cut_msg();
                        let _ = writeln!(out, "note_stream_cut={msg}");
                        eprintln!("{msg}");
                    }
                    for b in &r.av_blocked {
                        let _ = writeln!(out, "av_blocked={b}");
                    }
                    if r.mac_skipped + r.overwritten + r.kept_existing + r.kept_both > 0 {
                        let _ = writeln!(out, "mac_skipped={} overwritten={} kept_existing={} kept_both={}", r.mac_skipped, r.overwritten, r.kept_existing, r.kept_both);
                    }
                    for p in &r.placed {
                        let _ = writeln!(out, "placed={}", p.display());
                    }
                    for d in &r.damaged {
                        let _ = writeln!(out, "damaged={d}");
                    }
                    for (o, n) in &r.case_renamed {
                        let _ = writeln!(out, "case_renamed={o} -> {n}");
                    }
                    for row in r.rows.iter().filter(|x| matches!(x.why, crate::results::Why::Reserved | crate::results::Why::Deep)) {
                        let _ = writeln!(out, "renamed={} -> {}", row.path, row.new_name.as_deref().unwrap_or(""));
                    }
                    // 요약 + 실패·건너뜀 (항목마다 한 줄, 쉬운 말 이유)
                    let list = crate::results::ResultList { rows: r.rows.clone(), folder: None, test: false };
                    let _ = writeln!(out, "summary={}", list.counts().summary_with_dirs(r.dirs));
                    for row in r.rows.iter().filter(|x| matches!(x.status, crate::results::Status::Failed | crate::results::Status::Skipped)) {
                        let key = if row.status == crate::results::Status::Failed { "result_failed" } else { "result_skipped" };
                        let _ = writeln!(out, "{key}={}\t{}", row.path, row.reason());
                    }
                    if extract_partial(&r) {
                        // 일부만 풀렸음: 실패한 항목 이름은 표준 오류에도 (스크립트가 바로 볼 수 있게)
                        for row in r.rows.iter().filter(|x| is_unextracted(x)) {
                            eprintln!("{}\t{}", row.path, row.reason());
                        }
                        EXIT_PARTIAL
                    } else {
                        0
                    }
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    let _ = writeln!(out, "result_failed={p}\t{}", crate::results::why_from_error(&e).label());
                    if let Error::Conflicts(v) = &e {
                        for c in v {
                            let _ = writeln!(out, "conflict={c}");
                        }
                    }
                    exit_code(&e)
                }
            }
        }
        "a" => {
            // 넣을 것을 안 적으면 「압축 파일을 읽을 수 없어요」(2) 대신 사용법 (64)
            let (Some(o), true) = (a.pos.first(), a.pos.len() >= 2) else { return usage(out) };
            let inputs: Vec<PathBuf> = a.pos[1..].iter().map(PathBuf::from).collect();
            let format = match out_format(a, Path::new(o), out) {
                Ok(f) => f,
                Err(code) => return code,
            };
            // 명령줄에는 목차 공개·비공개를 고르는 값이 없어, 앱의 「상세 모드에서 고르세요」 대신 명령줄에 맞는 말로 (종료 코드는 그대로 2)
            if a.ai_zip && pw.is_some() {
                let _ = writeln!(out, "ERR unsupported {}", crate::t!("명령줄에서는 목차 ZIP에 암호를 걸 수 없어요. 앱의 상세 모드에서 목차 공개 또는 목차 비공개를 골라 만들어 주세요"));
                return 2;
            }
            let tmp = TempRoot::locate();
            let opts = CompressOptions {
                format,
                method: a.method,
                level: a.level,
                password: pw,
                split_bytes: a.split,
                solid: a.solid,
                encrypt_names: a.hdr,
                legacy_names: a.legacy_names,
                zip_crypto: a.zip_crypto,
                clean_info: a.clean,
                fast: a.fast(),
                threads: a.threads_n(),
                keep_compressed: a.keep_compressed,
                verify: a.verify,
                ai_index: a.ai_zip,
                exclude_dirs: if a.exclude_dev { crate::devdirs::find(&inputs).0.into_iter().map(|d| d.abs).collect() } else { Vec::new() },
                ..Default::default()
            };
            match compress(&inputs, Path::new(o), &opts, &Control::new(), &tmp) {
                Ok(mut r) => {
                    crate::receipt::attach(&mut r, &opts, a.receipt, &Control::new(), &tmp);
                    let left = r.skipped.iter().any(|s| s.is_link() || s.is_special());
                    let head = if r.locked.is_empty() && !left { "OK" } else { "PARTIAL" };
                    let _ = write!(out, "{head} files={} dirs={} in={} out={} parts={} enc={} fallbacks={} zipcrypto={} kept_as_is={}", r.files, r.dirs, r.bytes_in, human_size(r.bytes_out), r.parts.len(), r.encrypted, r.name_fallbacks, r.zip_crypto, r.kept_as_is);
                    if r.clean_info.any() {
                        write_clean(out, r.clean_info, &r.clean);
                    }
                    out.push('\n');
                    if r.ai_zip_plain {
                        let _ = writeln!(out, "{}", crate::t!("목차가 필요 없는 작은 압축 파일이라 일반 ZIP으로 만들었어요."));
                    }
                    let _ = writeln!(out, "output={}", r.output.display());
                    // 따로 고른 것끼리 이름이 같아 번호를 붙인 것 (원래 이름 -> 압축 파일 안 이름)
                    for (a, b) in &r.renamed_inputs {
                        let _ = writeln!(out, "renamed_input={a} -> {b}");
                    }
                    // 뺀 파일 (잠김·권한 없음·사라짐) — 이름과 이유, 작업은 성공
                    report_left_out(out, &r.locked);
                    report_skipped(out, &r.skipped);
                    for d in &r.dev_excluded {
                        let _ = writeln!(out, "excluded_dev={d}");
                    }
                    match &r.receipt {
                        Some(Ok(p)) => {
                            let _ = writeln!(out, "receipt={}", p.display());
                        }
                        Some(Err(e)) => {
                            let _ = writeln!(out, "receipt_failed={e}");
                        }
                        None => {}
                    }
                    let v = write_verify(out, &r);
                    if v == 0 && (!r.locked.is_empty() || left) {
                        EXIT_PARTIAL
                    } else {
                        v
                    }
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        // xx: 설치된 백신(AMSI)으로 압축 속 파일 검사 (메모리에서만). 0 = 탐지 없음, 10 = 탐지, 11 = AMSI 없음
        "scan" => {
            let Some(p) = a.pos.first() else { return usage(out) };
            note_online_only(out, p);
            let engine = match crate::avscan::amsi() {
                Ok(e) => e,
                Err(msg) => {
                    let _ = writeln!(out, "ERR amsi_unavailable {msg}");
                    return 11;
                }
            };
            let l = match crate::open::open_archive_with(Path::new(p), pw.as_ref()) {
                Ok(l) => l,
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    return exit_code(&e);
                }
            };
            let sel: Vec<String> = a.pos[1..].to_vec();
            let tmp = TempRoot::locate();
            match crate::avscan::scan_listing(&l, (!sel.is_empty()).then_some(sel.as_slice()), pw.as_ref(), engine, &Control::new(), &tmp) {
                Ok(r) => {
                    use crate::avscan::{Outcome, Skip};
                    let _ = writeln!(out, "engine={}", r.engine);
                    for i in &r.items {
                        let _ = match &i.outcome {
                            Outcome::Clean => writeln!(out, "clean\t{}", i.path),
                            Outcome::Detected => writeln!(out, "detected\t{}", i.path),
                            Outcome::Blocked => writeln!(out, "blocked\t{}", i.path),
                            Outcome::Skipped(s) => writeln!(out, "skipped\t{}\t{}", i.path, match s {
                                Skip::Encrypted => "encrypted".to_string(),
                                Skip::TooBig => "too_big".to_string(),
                                Skip::Link => "link".to_string(),
                                Skip::Special => "special".to_string(),
                                Skip::Failed(e) => e.clone(),
                            }),
                        };
                    }
                    let _ = writeln!(out, "OK detected={} clean={} skipped={}", r.detected(), r.clean(), r.skipped());
                    if r.detected() > 0 { 10 } else { 0 }
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        // plan2 5: 영수증과 옆의 압축 파일 맞춰 보기
        "receipt" => {
            let Some(p) = a.pos.first() else { return usage(out) };
            match crate::receipt::check(Path::new(p), &Control::new()) {
                Ok(crate::receipt::Check::Same) => {
                    let _ = writeln!(out, "receipt_same");
                    0
                }
                Ok(crate::receipt::Check::Differs(v)) => {
                    let _ = writeln!(out, "receipt_differs {}", v.join("\t"));
                    2
                }
                Ok(crate::receipt::Check::Missing(v)) => {
                    let _ = writeln!(out, "receipt_missing {}", v.join("\t"));
                    2
                }
                Ok(crate::receipt::Check::Unreadable) => {
                    let _ = writeln!(out, "receipt_unreadable");
                    2
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        "t" => {
            let Some(p) = a.pos.first() else { return usage(out) };
            if a.pos.len() == 1 {
                note_online_only(out, p);
            }
            let tmp = TempRoot::locate();
            // 여러 개면 압축 파일마다 한 줄 + 요약. 하나라도 문제면 첫 문제의 종료 코드
            if a.pos.len() > 1 {
                let (mut ok, mut bad, mut code) = (0usize, 0usize, 0i32);
                for p in &a.pos {
                    note_online_only(out, p);
                    let opts = ExtractOptions { password: pw.clone(), test_only: true, limits: cli_limits(a), ..Default::default() };
                    match extract(Path::new(p), Path::new("."), &opts, &Control::new(), &tmp) {
                        Ok(r) => {
                            if extract_partial(&r) {
                                bad += 1;
                                if code == 0 {
                                    code = EXIT_PARTIAL;
                                }
                                let _ = writeln!(out, "PARTIAL {p} files={} bytes={}", r.files, r.bytes);
                                if r.outer_trailer_bad {
                                    let _ = writeln!(out, "{}", crate::t!("⚠ 바깥 압축의 끝 검사값이 맞지 않아요. 목록과 푼 파일은 그대로 두었어요. 내용이 달라져 있을 수 있어요"));
                                }
                                if r.stream_cut {
                                    let msg = crate::tarfmt::stream_cut_msg();
                                    let _ = writeln!(out, "note_stream_cut={msg}");
                                    eprintln!("{msg}");
                                }
                            } else {
                                ok += 1;
                                let _ = writeln!(out, "OK {p} files={} bytes={}", r.files, r.bytes);
                                if r.outer_trailer_bad {
                                    let _ = writeln!(out, "{}", crate::t!("⚠ 바깥 압축의 끝 검사값이 맞지 않아요. 목록과 푼 파일은 그대로 두었어요. 내용이 달라져 있을 수 있어요"));
                                }
                            }
                        }
                        Err(e) => {
                            bad += 1;
                            let _ = writeln!(out, "ERR {p} {} {e}", e.category());
                            if code == 0 {
                                code = exit_code(&e);
                            }
                        }
                    }
                }
                let _ = writeln!(out, "tested={} ok={ok} failed={bad}", ok + bad);
                return code;
            }
            let opts = ExtractOptions { password: pw, test_only: true, limits: cli_limits(a), ..Default::default() };
            match extract(Path::new(p), Path::new("."), &opts, &Control::new(), &tmp) {
                Ok(r) => {
                    let head = if extract_partial(&r) { "PARTIAL" } else { "OK" };
                    let _ = writeln!(out, "{head} files={} dirs={} bytes={}", r.files, r.dirs, r.bytes);
                    if r.outer_trailer_bad {
                        let _ = writeln!(out, "{}", crate::t!("⚠ 바깥 압축의 끝 검사값이 맞지 않아요. 목록과 푼 파일은 그대로 두었어요. 내용이 달라져 있을 수 있어요"));
                    }
                    if r.stream_cut {
                        let msg = crate::tarfmt::stream_cut_msg();
                        let _ = writeln!(out, "note_stream_cut={msg}");
                        eprintln!("{msg}");
                    }
                    if extract_partial(&r) { EXIT_PARTIAL } else { 0 }
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        "add" | "del" => {
            // add <압축파일> <안쪽폴더("-"=맨 위)> <파일…> / del <압축파일> <안쪽경로…>
            // 넣을 파일·지울 항목이 없으면 사용법 (전에는 「항목을 찾지 못했어요」(2))
            let Some(arc) = a.pos.first() else { return usage(out) };
            if a.pos.len() < if cmd == "add" { 3 } else { 2 } {
                return usage(out);
            }
            let op = if cmd == "add" {
                let Some(pre) = a.pos.get(1) else { return usage(out) };
                crate::modify::Op::Add { inputs: a.pos[2..].iter().map(PathBuf::from).collect(), prefix: if pre == "-" { String::new() } else { pre.clone() }, existing: Default::default() }
            } else {
                crate::modify::Op::Delete { paths: a.pos[1..].to_vec() }
            };
            let tmp = TempRoot::locate();
            // 새로 넣는 파일은 이 압축 파일의 방식을 따른다 (Zstd 면 Zstd). 정도는 --level (없으면 보통)
            let (method, _) = crate::modify::edit_compress_options(Path::new(arc), None);
            match crate::modify::modify_archive(Path::new(arc), &op, pw.as_ref(), &CompressOptions { method, level: a.level, clean_info: if cmd == "add" { a.clean } else { crate::cleaninfo::CleanOpts::NONE }, fast: a.fast(), threads: a.threads_n(), keep_compressed: a.keep_compressed, ..Default::default() }, &Control::new(), &tmp) {
                Ok(r) => {
                    let left = r.skipped.iter().any(|s| s.is_link() || s.is_special());
                    let head = if r.locked.is_empty() && !left { "OK" } else { "PARTIAL" };
                    let _ = write!(out, "{head} added={} dirs={} removed={} replaced={} out={}", r.added_files, r.added_dirs, r.removed, r.replaced, r.bytes_out);
                    if a.clean.any() && cmd == "add" {
                        write_clean(out, a.clean, &r.clean);
                    }
                    out.push('\n');
                    report_left_out(out, &r.locked);
                    report_skipped(out, &r.skipped);
                    if r.locked.is_empty() && !left { 0 } else { EXIT_PARTIAL }
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        "conv" => {
            let (Some(arc), Some(o)) = (a.pos.first(), a.pos.get(1)) else { return usage(out) };
            let format = match out_format(a, Path::new(o), out) {
                Ok(f) => f,
                Err(code) => return code,
            };
            // 명령줄에는 목차 공개·비공개를 고르는 값이 없어, 앱의 「상세 모드에서 고르세요」 대신 명령줄에 맞는 말로 (종료 코드는 그대로 2)
            if a.ai_zip && pw.is_some() {
                let _ = writeln!(out, "ERR unsupported {}", crate::t!("명령줄에서는 목차 ZIP에 암호를 걸 수 없어요. 앱의 상세 모드에서 목차 공개 또는 목차 비공개를 골라 만들어 주세요"));
                return 2;
            }
            let tmp = TempRoot::locate();
            let opts = CompressOptions { format, method: a.method, level: a.level, password: pw.clone(), solid: a.solid, encrypt_names: a.hdr, legacy_names: a.legacy_names, zip_crypto: a.zip_crypto, clean_info: a.clean, fast: a.fast(), threads: a.threads_n(), keep_compressed: a.keep_compressed, verify: a.verify, ai_index: a.ai_zip, ..Default::default() };
            match crate::modify::convert(Path::new(arc), Path::new(o), &opts, pw.as_ref(), &Control::new(), &tmp) {
                Ok(r) => {
                    let _ = writeln!(out, "OK files={} dirs={} out={}", r.files, r.dirs, human_size(r.bytes_out));
                    write_verify(out, &r)
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        "sfx" => {
            let (Some(z), Some(o)) = (a.pos.first(), a.pos.get(1)) else { return usage(out) };
            let me = std::env::current_exe().unwrap_or_default();
            match crate::sfx::build(&me, Path::new(z), Path::new(o), &Control::new()) {
                Ok(n) => {
                    let _ = writeln!(out, "OK bytes={n}");
                    0
                }
                Err(e) => {
                    let _ = writeln!(out, "ERR {} {e}", e.category());
                    exit_code(&e)
                }
            }
        }
        "formats" => {
            let _ = writeln!(out, "{}", crate::engine::formats());
            0
        }
        "desktop" => desktop_cmd(a, out),
        "--uninstall" => uninstall_cmd(a, out),
        "tree" => {
            let Some(d) = a.pos.first() else { return usage(out) };
            tree(Path::new(d), Path::new(d), out);
            0
        }
        _ => usage(out),
    }
}

/// 전문가 모드: 압축 창의 지금 설정을 명령줄 한 줄로 (보여 주기만 함 — 실행하지 않음).
/// 암호는 넣지 않고 `--password -` (실행할 때 묻기)로. 자동 풀기 exe 면 두 번째 줄에 `sfx`
pub struct Preview<'a> {
    pub inputs: &'a [PathBuf],
    /// 결과 파일 이름 (확장자 포함, 예: `자료.7z`)
    pub out: &'a str,
    pub password: bool,
    pub receipt: u8,
    /// 빠른 압축이 켜졌을 때 직접 정한 일꾼 수 (0 = 자동)
    pub threads: usize,
    pub sfx: bool,
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "._-:\\/".contains(c)) {
        s.to_string()
    } else {
        format!("\"{s}\"")
    }
}

pub fn command_preview(o: &CompressOptions, pv: &Preview) -> String {
    let mut a: Vec<String> = vec!["hamsooni-zip.exe".into(), "a".into()];
    let zip_out = if pv.sfx { format!("{}.zip", pv.out.trim_end_matches(".exe")) } else { pv.out.to_string() };
    a.push(shell_quote(&zip_out));
    a.extend(pv.inputs.iter().map(|p| shell_quote(&p.to_string_lossy())));
    a.push(format!("--format {}", o.format.ext()));
    if o.format == Format::Zip {
        a.push(format!("--method {}", o.method.key()));
    }
    if o.format != Format::Tar && !(o.format == Format::Zip && o.method == Method::Store) {
        a.push(format!("--level {}", o.level.key()));
    }
    if pv.password && !o.format.is_tar() {
        a.push("--password -".into());
        if o.format == Format::Zip && o.zip_crypto {
            a.push("--zipcrypto".into());
        }
        if o.format == Format::SevenZ && !o.encrypt_names {
            a.push("--no-header-encryption".into());
        }
    }
    if o.format == Format::SevenZ && !o.solid {
        a.push("--no-solid".into());
    }
    if let Some(b) = o.split_bytes.filter(|_| !o.format.is_tar()) {
        a.push(match b {
            crate::compress::SPLIT_FAT32 => "--split fat32".into(),
            b if b % (1 << 20) == 0 => format!("--split {}m", b >> 20),
            b => format!("--split {b}"),
        });
    }
    if o.format == Format::Zip && o.legacy_names {
        a.push("--legacy-names".into());
    }
    if o.clean_info.any() {
        a.push(if o.clean_info == crate::cleaninfo::CleanOpts::ALL { "--clean-info".into() } else { format!("--clean-info={}", o.clean_info.to_list()) });
    }
    if matches!(o.format, Format::Zip | Format::SevenZ) {
        if !o.fast {
            a.push("--threads=1".into());
        } else if pv.threads > 1 {
            a.push(format!("--threads={}", pv.threads));
        }
        if !o.keep_compressed {
            a.push("--keep-compressed=off".into());
        }
    }
    if !o.exclude_dirs.is_empty() {
        a.push("--exclude-dev".into());
    }
    match pv.receipt {
        1 => a.push("--receipt".into()),
        2 => a.push("--receipt=list".into()),
        3 => a.push("--receipt=hashes".into()),
        _ => {}
    }
    if o.verify {
        a.push("--verify".into());
    }
    let mut s = a.join(" ");
    if pv.sfx {
        s.push_str(&format!("\nhamsooni-zip.exe sfx {} {}", shell_quote(&zip_out), shell_quote(pv.out)));
    }
    s
}

#[cfg(not(feature = "store"))]
mod portable;
#[cfg(not(feature = "store"))]
use portable::{desktop_cmd, uninstall_cmd};

/// 스토어판: 설치·등록 명령은 없고, 기본 앱 설정 열기만 된다
#[cfg(feature = "store")]
fn desktop_cmd(a: &Args, out: &mut String) -> i32 {
    if a.pos.first().map(String::as_str) == Some("defaultapps") {
        crate::desktop::open_default_apps();
        let _ = writeln!(out, "OK opened");
        return 0;
    }
    let _ = writeln!(out, "ERR not available in this edition");
    2
}

#[cfg(feature = "store")]
fn uninstall_cmd(_a: &Args, out: &mut String) -> i32 {
    let _ = writeln!(out, "ERR not available in this edition");
    2
}

fn usage(out: &mut String) -> i32 {
    out.push_str("사용법: l <압축파일> | t <압축파일…> | x <압축파일> <대상폴더> | a <결과> <입력…> | add <압축파일> <안쪽폴더|-> <파일…> | del <압축파일> <안쪽경로…> | conv <원본> <결과> | sfx <원본.zip> <결과.exe> | repair <손상된.zip> [결과.zip] | tree <폴더> | receipt <압축영수증.txt> | scan <압축파일> [항목…] | formats | --version  [--password P | --password-stdin | --password -] [--result 파일] [--yes] [--skip-damaged] [--names auto|ko|ja|zh|zh-hant|western|western-win|utf8] [--zipcrypto] [--ai-zip] [--keep-mac-files] [--clean-info[=side,time,comment,gps]] [--send[=MB]] [--exclude-dev] [--threads=N] [--receipt[=summary|list|hashes]] [--keep-compressed=on|off] [--verify] [--merge [--on-conflict overwrite|skip|keep-both]] …\n종료 코드: 0 모두 성공 | 1 사용법 오류·취소 | 2 일반 오류(열 수 없음·손상 등) | 3 암호 필요 | 4 암호 틀림 | 5 위험한 경로 | 6 압축 폭탄 | 7 확인 필요 | 8 공간 부족 | 9 이름 충돌 | 10 x·a·add: 일부만 풀리거나 담김(빠진 항목 이름은 표준 오류에 한 줄씩, 첫 줄은 PARTIAL) · scan: 탐지 | 11 scan: 백신(AMSI) 없음 | 64 사용법\n");
    64
}

/// 주의할 파일 (없으면 아무것도 안 씀). 보이지 않는 글자·긴 빈칸은 드러내서 적는다
fn print_risk(out: &mut String, entries: &[crate::model::EntryInfo]) {
    let r = crate::risky::scan(entries);
    if r.is_empty() {
        return;
    }
    let _ = writeln!(out, "{}", r.cli_line());
    for (path, kinds) in &r.items {
        let tags: Vec<&str> = kinds.iter().map(|k| k.tag()).collect();
        let _ = writeln!(out, "risky={}\t{}", crate::risky::reveal(path), tags.join(","));
    }
}

/// 내 PC 에 내용이 없는(온라인 전용) 파일이면 한 줄 (열면 윈도우가 내려받음)
fn note_online_only(out: &mut String, p: &str) {
    if crate::cloud::online_only(Path::new(p)) {
        let _ = writeln!(out, "note_online_only={p}");
    }
}

#[cfg(test)]
mod pw_tests {
    use super::*;

    fn run_parse(args: &[&str], stdin: &str, console: Option<fn() -> Option<String>>) -> Args {
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let mut a = parse(&v);
        if a.pw_stdin || a.pw_prompt {
            resolve_password(&mut a, &mut std::io::Cursor::new(stdin.as_bytes().to_vec()), console);
        }
        a
    }

    #[test]
    fn s_password_stdin_reads_one_line() {
        let a = run_parse(&["x.zip", "out", "--password-stdin"], "비밀 암호 1\r\n둘째 줄\n", None);
        assert_eq!(a.password.as_deref(), Some("비밀 암호 1"));
        assert!(a.bad.is_none());
        // 줄바꿈 없는 마지막 줄도
        assert_eq!(run_parse(&["--password-stdin", "x.zip"], "pw", None).password.as_deref(), Some("pw"));
        // 입력 없음·빈 줄 → 사용법 오류, 오류 글에 암호 없음
        for inp in ["", "\n", "\r\n"] {
            let a = run_parse(&["x.zip", "--password-stdin"], inp, None);
            assert!(a.password.is_none() && a.bad.as_deref().unwrap().starts_with("--password-stdin"), "{inp:?}");
        }
        // --password 값과 함께 쓰면 오류 (어느 쪽 암호를 쓸지 헷갈리지 않게), 오류 글에 암호 값이 나오지 않음
        let a = run_parse(&["x.zip", "--password", "보이면안됨", "--password-stdin"], "pw\n", None);
        assert!(a.bad.is_some() && !a.bad.as_deref().unwrap().contains("보이면안됨"));
    }

    #[test]
    fn s_password_without_value_or_dash_asks() {
        // 콘솔이 없으면 표준 입력 한 줄
        for args in [&["x.zip", "out", "--password"][..], &["x.zip", "--password", "-", "out"][..], &["x.zip", "out", "-p"][..]] {
            let a = run_parse(args, "pw-from-stdin\n", None);
            assert_eq!(a.password.as_deref(), Some("pw-from-stdin"), "{args:?}");
            assert_eq!(a.pos.len(), 2, "{args:?}");
        }
        // 콘솔이면 콘솔에서 (표준 입력은 읽지 않음)
        fn fake() -> Option<String> {
            Some("콘솔암호".into())
        }
        assert_eq!(run_parse(&["x.zip", "--password"], "stdin\n", Some(fake)).password.as_deref(), Some("콘솔암호"));
        fn none() -> Option<String> {
            None
        }
        assert!(run_parse(&["x.zip", "--password"], "", Some(none)).bad.is_some());
        // 받을 곳이 없으면 사용법 오류
        assert_eq!(run_parse(&["x.zip", "--password"], "", None).bad.as_deref(), Some("--password (값 없음)"));
        // 예전처럼 값을 주면 그대로
        assert_eq!(run_parse(&["x.zip", "--password", "abc"], "", None).password.as_deref(), Some("abc"));
    }
}
