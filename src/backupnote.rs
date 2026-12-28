//! 예약 백업 기록 파일: 백업 압축 파일 안에 `_햄순이zip 백업 기록.txt` 하나를 넣는다 (ZIP·7Z·목차 ZIP·조각 나누기 모두) (설정에서 끌 수 있고 기본은 켜짐).
//! 왜: 열려 있어 빠진 파일과 원본에서 사라진 파일을 나눠 알려, 사용자가 백업에 무엇이 없는지 압축을 풀지 않고도 보게 하려는 것.
//! 비교는 이전 백업 압축 파일의 중앙 목록(이름·크기·수정 시각)만 읽는다. 내용은 읽지 않으므로 백업 속도에 거의 영향이 없다.
//! 이름은 언어와 상관없이 고정이다. 알아볼 때는 이름과 첫 줄 머리말(`HEADER_MARK`)을 함께 본다 (이름만 같은 사용자 파일을 기록으로 오해하지 않게).

use crate::compress::TrailerFile;
use crate::model::SkipNote;
use crate::t;
use std::collections::HashMap;
use std::path::PathBuf;

/// 압축 파일 안 기록 파일 이름 (원본에 같은 이름이 있으면 ` (2)` 를 붙임)
pub const NOTE_NAME: &str = "_햄순이zip 백업 기록.txt";
/// 기록 파일 맨 첫 줄 (BOM 바로 뒤). 언어와 상관없이 같은 글 — 이름과 함께 확인해 우리 기록임을 알아봄
pub const HEADER_MARK: &str = "[hamsooni-zip backup-record v1]";
const NOTE_STEM: &str = "_햄순이zip 백업 기록";
/// 한 구역에 적는 줄 수 한도. 넘으면 나머지는 「외 N개」
pub const LIST_MAX: usize = 200;
/// 이전 백업을 찾아볼 개수 한도
pub const CANDIDATES_MAX: usize = 5;
/// 이 개수보다 파일이 많은 이전 백업은 비교하지 않음 (메모리 보호)
pub const COMPARE_MAX_FILES: usize = 500_000;

/// 압축 파일 안 파일 하나의 크기와 수정 시각 (ZIP 의 2초 단위 현지 시각)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meta {
    pub size: u64,
    /// (년, 월, 일, 시, 분, 초 ÷ 2)
    pub stamp: Option<(u16, u8, u8, u8, u8, u8)>,
}

pub type List = HashMap<String, Meta>;

/// 이전 백업 후보 하나 (새것부터)
#[derive(Clone, Debug)]
pub struct Candidate {
    pub file_name: String,
    pub path: PathBuf,
    /// 예약이 붙인 「빠짐」 표시가 없는 백업 (모두 들어간 백업)
    pub complete: bool,
}

pub fn stamp_of(t: std::time::SystemTime) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let s = crate::platform::system_time_to_stamp(t);
    let y = u16::try_from(s.year).ok().filter(|y| (1980..=2107).contains(y))?;
    Some((y, s.month as u8, s.day as u8, s.hour as u8, s.minute as u8, (s.second / 2) as u8))
}

fn fmt_stamp(s: Option<(u16, u8, u8, u8, u8, u8)>) -> String {
    match s {
        Some((y, mo, d, h, mi, _)) => format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}"),
        None => "-".into(),
    }
}

/// 백업 파일 이름 `<앞부분> YYYY-MM-DD HHMM…` 에서 「YYYY-MM-DD HH:MM」 을 꺼냄 (못 찾으면 파일 이름 그대로)
pub fn when_from_name(name: &str) -> String {
    let b = name.as_bytes();
    for i in 0..b.len().saturating_sub(14) {
        let w = &b[i..i + 15];
        let ok = w.iter().enumerate().all(|(k, c)| match k {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            _ => c.is_ascii_digit(),
        });
        if ok && (i == 0 || b[i - 1] == b' ') {
            let s = &name[i..i + 15];
            return format!("{} {}:{}", &s[..10], &s[11..13], &s[13..15]);
        }
    }
    name.to_string()
}

/// 이전 백업의 목록(이름·크기·수정 시각)을 읽음. ZIP 은 중앙 목록만, 7Z 등은 열기 목록으로. 못 읽거나 너무 크면 None
pub fn list_of(path: &std::path::Path) -> Option<List> {
    if let Some(l) = list_of_zip(path) {
        return Some(l);
    }
    let l = crate::open::open_archive_with(path, None).ok()?;
    if l.entries.len() > COMPARE_MAX_FILES {
        return None;
    }
    let mut out = List::with_capacity(l.entries.len());
    for e in &l.entries {
        if matches!(e.kind, crate::model::EntryKind::Dir) {
            continue;
        }
        let stamp = e.modified.map(|d| (d.year, d.month, d.day, d.hour, d.minute, d.second / 2));
        out.insert(e.path.clone(), Meta { size: e.size, stamp });
    }
    Some(out)
}

fn list_of_zip(path: &std::path::Path) -> Option<List> {
    let f = std::fs::File::open(path).ok()?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?;
    if z.len() > COMPARE_MAX_FILES {
        return None;
    }
    let mut out = List::with_capacity(z.len());
    for i in 0..z.len() {
        let e = z.by_index_raw(i).ok()?;
        if e.is_dir() {
            continue;
        }
        let dt = e.last_modified();
        let stamp = dt.map(|d| (d.year(), d.month(), d.day(), d.hour(), d.minute(), d.second() / 2));
        let Ok(nm) = e.name() else { continue };
        out.insert(nm.to_string(), Meta { size: e.size(), stamp });
    }
    Some(out)
}

/// 기록에 쓰지 않을 글: 원본 폴더 전체 경로와 그 위 폴더, 윈도우 사용자 이름·사용자 폴더·PC 이름
pub fn hide_list(srcs: &[PathBuf]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for p in srcs {
        v.push(p.to_string_lossy().into_owned());
        if let Some(par) = p.parent() {
            v.push(par.to_string_lossy().into_owned());
        }
    }
    for k in ["USERPROFILE", "HOMEPATH", "APPDATA", "LOCALAPPDATA", "USERNAME", "COMPUTERNAME", "HOME", "LOGNAME", "HOSTNAME"] {
        if let Ok(x) = std::env::var(k) {
            v.push(x);
        }
    }
    v.retain(|x| x.chars().count() >= 3);
    // 긴 것부터 지워야 짧은 것이 긴 것의 일부를 먼저 망가뜨리지 않음
    v.sort_by_key(|x| std::cmp::Reverse(x.len()));
    v.dedup();
    v
}

/// 원본 폴더들의 이름(맨 끝 부분)만. 드라이브 맨 위처럼 이름이 없으면 뺌
pub fn folder_names(srcs: &[PathBuf]) -> Vec<String> {
    srcs.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect()
}

/// `hide` 에 든 글을 (대소문자 가리지 않고, 단어 단위로) 「…」 로 바꿈. 이유 글에만 씀 (파일 경로는 이미 원본 폴더 기준 상대 경로)
pub fn scrub(text: &str, hide: &[String]) -> String {
    let mut out = text.to_string();
    for h in hide {
        let (lo, hl) = (out.to_ascii_lowercase(), h.to_ascii_lowercase());
        let mut res = String::with_capacity(out.len());
        let mut at = 0;
        while let Some(i) = lo[at..].find(&hl) {
            let (a, b) = (at + i, at + i + hl.len());
            // 단어 가운데는 바꾸지 않음 (사용자 이름이 짧으면 다른 글자 속에 들어 있을 수 있음)
            let before_ok = out[..a].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
            let after_ok = out[b..].chars().next().is_none_or(|c| !c.is_alphanumeric());
            res.push_str(&out[at..a]);
            res.push_str(if before_ok && after_ok { "…" } else { &out[a..b] });
            at = b;
        }
        res.push_str(&out[at..]);
        out = res;
    }
    out
}

/// 기록 파일 이름인지 (`_햄순이zip 백업 기록.txt`, `… (2).txt`). 맨 위 항목만 (폴더 안 같은 이름은 사용자 파일)
pub fn is_note_name(n: &str) -> bool {
    let Some(rest) = n.strip_prefix(NOTE_STEM) else { return false };
    let Some(mid) = rest.strip_suffix(".txt") else { return false };
    mid.is_empty() || (mid.starts_with(" (") && mid.ends_with(')') && mid[2..mid.len() - 1].chars().all(|c| c.is_ascii_digit()))
}

/// 글 내용이 우리 기록인지 (BOM 뒤 첫 줄이 머리말)
pub fn has_header(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').lines().next().is_some_and(|l| l.trim() == HEADER_MARK)
}

/// 저장 위치가 클라우드 동기화 폴더이거나 네트워크 경로인지 (그렇다면 백업을 여는 다른 사람도 기록을 읽을 수 있음)
pub fn dest_is_shared(dest: &std::path::Path) -> bool {
    crate::cloud::sync_service(dest).is_some() || crate::platform::is_network_path(dest)
}

/// 백업 압축 파일 안의 기록 파일을 메모리로만 읽어 글로 돌려준다 (풀지 않고, 아무 파일도 만들지 않음).
/// 이름이 맞고 첫 줄 머리말도 맞는 것 중 맨 뒤 것(우리가 덧붙인 것). ZIP·7Z 모두.
pub fn read_note(path: &std::path::Path) -> Result<String, String> {
    read_note_with(path, None)
}

/// [`read_note`] 와 같고, 암호가 걸린 백업이면 같은 암호로 연다 (예약 백업 암호 기능이 붙으면 이 길로 읽음)
pub fn read_note_with(path: &std::path::Path, password: Option<&crate::secret::Secret>) -> Result<String, String> {
    let l = crate::open::open_archive_with(path, password).map_err(|e| e.to_string())?;
    let tmp = crate::tempdir::TempRoot::locate();
    let ctl = crate::model::Control::new();
    for e in l.entries.iter().rev().filter(|e| !matches!(e.kind, crate::model::EntryKind::Dir) && is_note_name(&e.path)) {
        let Ok(bytes) = crate::preview::read_entry(&l, &e.path, password.cloned(), 4 << 20, &ctl, &tmp) else { continue };
        let text = crate::preview::decode_text(&bytes).text;
        if has_header(&text) {
            return Ok(text);
        }
    }
    Err(t!("이 압축 파일에는 백업 기록이 없어요").to_string())
}

/// 원본에 같은 이름이 없는 기록 파일 이름
pub fn pick_note_name(files: &[TrailerFile]) -> String {
    let taken = |n: &str| files.iter().any(|f| f.name.eq_ignore_ascii_case(n));
    if !taken(NOTE_NAME) {
        return NOTE_NAME.to_string();
    }
    for k in 2..10_000 {
        let n = format!("{NOTE_STEM} ({k}).txt");
        if !taken(&n) {
            return n;
        }
    }
    NOTE_NAME.to_string()
}

fn push_list(out: &mut String, items: &[String], extra: impl Fn(&str) -> Option<String>) {
    for n in items.iter().take(LIST_MAX) {
        match extra(n) {
            Some(x) => out.push_str(&format!("- {n} — {x}\r\n")),
            None => out.push_str(&format!("- {n}\r\n")),
        }
    }
    if items.len() > LIST_MAX {
        out.push_str(&format!("- {}\r\n", t!("외 {a0}개", a0 = items.len() - LIST_MAX)));
    }
    out.push_str("\r\n");
}

/// 기록 파일 내용 (UTF-8, BOM 있음 → 윈도우 메모장에서도 한글이 깨지지 않음)
pub fn build(sched_name: &str, folders: &[String], when_now: &str, candidates: &[Candidate], files: &[TrailerFile], locked: &[SkipNote], hide: &[String]) -> (String, Vec<u8>) {
    let note_name = pick_note_name(files);
    let locked_names: std::collections::HashSet<&str> = locked.iter().map(|l| l.path.as_str()).collect();
    // 빠진 파일은 가나다순 (같은 폴더 것끼리 모여 알아보기 쉬움)
    let mut locked: Vec<&SkipNote> = locked.iter().collect();
    locked.sort_by(|a, b| a.path.cmp(&b.path));
    // 이전 백업 읽기: 모두 들어간 백업 중 새것 하나가 기준. 읽을 수 없는 것은 건너뛰고 알림
    let mut unreadable: Vec<String> = Vec::new();
    let mut loaded: Vec<Option<List>> = Vec::new(); // candidates 와 같은 순서, 아직 안 읽었으면 None 자리는 따로 표시
    let mut tried: Vec<bool> = Vec::new();
    let mut base: Option<usize> = None;
    for (i, c) in candidates.iter().take(CANDIDATES_MAX).enumerate() {
        tried.push(false);
        loaded.push(None);
        if !c.complete || base.is_some() {
            continue;
        }
        tried[i] = true;
        match list_of(&c.path) {
            Some(l) => {
                loaded[i] = Some(l);
                base = Some(i);
            }
            None => unreadable.push(when_from_name(&c.file_name)),
        }
    }
    // 빠진 파일이 어느 백업에 들어 있는지 찾으려면 더 읽어야 함 (빠진 파일이 있을 때만)
    if !locked.is_empty() {
        for (i, c) in candidates.iter().take(CANDIDATES_MAX).enumerate() {
            if !tried[i] {
                tried[i] = true;
                loaded[i] = list_of(&c.path);
            }
        }
    }
    let base_list = base.and_then(|i| loaded[i].as_ref());
    let base_when = base.map(|i| when_from_name(&candidates[i].file_name));

    let mut o = String::from("\u{feff}");
    o.push_str(&format!("{HEADER_MARK}\r\n"));
    o.push_str(&format!("{}\r\n", t!("햄순이zip 백업 기록")));
    o.push_str(&format!("{}\r\n", t!("예약: {a0}", a0 = scrub(sched_name, hide))));
    // 백업한 폴더는 이름만 (전체 경로·드라이브 문자는 적지 않음)
    if !folders.is_empty() {
        o.push_str(&format!("{}\r\n", t!("백업한 폴더: {a0}", a0 = folders.join(", "))));
    }
    o.push_str(&format!("{}\r\n", t!("이번 백업: {a0}", a0 = when_now)));
    match &base_when {
        Some(w) => o.push_str(&format!("{}\r\n", t!("비교한 백업: {a0} (마지막으로 모두 들어간 백업)", a0 = w))),
        None => o.push_str(&format!("{}\r\n", t!("비교한 백업이 없어요 (첫 백업이거나 읽을 수 있는 이전 백업이 없어요)"))),
    }
    for u in &unreadable {
        o.push_str(&format!("{}\r\n", t!("읽을 수 없어 건너뛴 이전 백업: {a0}", a0 = u.as_str())));
    }
    o.push_str(&format!("{}\r\n\r\n", t!("이 파일은 예약 백업이 넣었어요. 예약 설정에서 끌 수 있어요")));

    // ① 빠진 파일 (이유와, 그 파일이 들어 있는 예전 백업)
    if !locked.is_empty() {
        o.push_str(&format!("{}\r\n", t!("빠진 파일 {a0}개 (열려 있거나 읽을 수 없어서 이번 백업에 넣지 못했어요)", a0 = locked.len())));
        let names: Vec<String> = locked.iter().map(|l| l.path.clone()).collect();
        let found_in = |n: &str| -> Option<String> {
            candidates.iter().take(CANDIDATES_MAX).enumerate().find(|(i, _)| loaded.get(*i).and_then(|l| l.as_ref()).is_some_and(|l| l.contains_key(n))).map(|(_, c)| when_from_name(&c.file_name))
        };
        for l in locked.iter().take(LIST_MAX) {
            o.push_str(&format!("- {} — {}\r\n", l.path, scrub(&l.reason, hide)));
            let line = match found_in(&l.path) {
                Some(w) => t!("이 파일은 {a0} 백업에 들어 있어요. 그 백업은 남겨 뒀어요", a0 = w.as_str()).to_string(),
                None => t!("이 파일이 들어 있는 예전 백업을 찾지 못했어요").to_string(),
            };
            o.push_str(&format!("    {line}\r\n"));
        }
        if names.len() > LIST_MAX {
            o.push_str(&format!("- {}\r\n", t!("외 {a0}개", a0 = names.len() - LIST_MAX)));
        }
        o.push_str("\r\n");
    }

    // 비교할 백업이 없으면(첫 백업이거나 모두 읽을 수 없음) 머리글에 이미 알렸으므로 여기서 끝
    let Some(bl) = base_list else {
        return (note_name, o.into_bytes());
    };
    let mut added: Vec<String> = Vec::new();
    let mut changed: Vec<(String, Option<(u16, u8, u8, u8, u8, u8)>)> = Vec::new();
    let mut now_names: std::collections::HashSet<&str> = std::collections::HashSet::with_capacity(files.len());
    for f in files {
        now_names.insert(f.name.as_str());
        if locked_names.contains(f.name.as_str()) {
            continue;
        }
        match bl.get(&f.name) {
            None => added.push(f.name.clone()),
            Some(m) => {
                let now = f.modified.and_then(stamp_of);
                let time_differs = matches!((m.stamp, now), (Some(a), Some(b)) if a != b);
                if m.size != f.size || time_differs {
                    changed.push((f.name.clone(), now));
                }
            }
        }
    }
    let mut removed: Vec<String> = bl.keys().filter(|n| !now_names.contains(n.as_str()) && !is_note_name(n)).cloned().collect();
    added.sort();
    changed.sort_by(|a, b| a.0.cmp(&b.0));
    removed.sort();
    let w = base_when.unwrap_or_default();
    if !added.is_empty() {
        o.push_str(&format!("{}\r\n", t!("새로 들어온 파일 {a0}개", a0 = added.len())));
        push_list(&mut o, &added, |_| None);
    }
    if !changed.is_empty() {
        o.push_str(&format!("{}\r\n", t!("바뀐 파일 {a0}개 (크기나 수정 시각이 달라졌어요)", a0 = changed.len())));
        let names: Vec<String> = changed.iter().map(|c| c.0.clone()).collect();
        let times: HashMap<&str, Option<(u16, u8, u8, u8, u8, u8)>> = changed.iter().map(|c| (c.0.as_str(), c.1)).collect();
        push_list(&mut o, &names, |n| Some(t!("수정 시각 {a0}", a0 = fmt_stamp(times.get(n).copied().flatten()).as_str()).to_string()));
    }
    if !removed.is_empty() {
        o.push_str(&format!("{}\r\n", t!("원본에서 사라진 파일 {a0}개 (지워졌거나 옮겨졌어요)", a0 = removed.len())));
        push_list(&mut o, &removed, |_| Some(t!("{a0} 백업에 남아 있어요", a0 = w.as_str()).to_string()));
    }
    (note_name, o.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hz-bnote-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }
    /// (이름, 내용 크기, 수정 시각) 으로 ZIP 하나 만듦
    fn zip_of(path: &std::path::Path, files: &[(&str, usize, SystemTime)]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, size, t) in files {
            let s = crate::platform::system_time_to_stamp(*t);
            let dt = zip::DateTime::from_date_and_time(s.year, s.month, s.day, s.hour, s.minute, s.second).unwrap();
            z.start_file(*n, zip::write::SimpleFileOptions::default().last_modified_time(dt)).unwrap();
            z.write_all(&vec![b'x'; *size]).unwrap();
        }
        z.finish().unwrap();
    }
    fn tf(name: &str, size: u64, t: SystemTime) -> TrailerFile {
        TrailerFile { name: name.into(), size, modified: Some(t) }
    }
    fn text(b: &[u8]) -> String {
        assert_eq!(&b[..3], b"\xEF\xBB\xBF", "UTF-8 BOM");
        String::from_utf8(b[3..].to_vec()).unwrap()
    }
    fn cand(dir: &std::path::Path, name: &str, complete: bool) -> Candidate {
        Candidate { file_name: name.into(), path: dir.join(name), complete }
    }

    #[test]
    fn first_backup_has_no_comparison_and_no_empty_sections() {
        let _l = crate::i18n::lang_lock();
        let (n, b) = build("사진", &["사진".into()], "2026-12-06 09:30", &[], &[tf("사진/a.txt", 3, at(1_700_000_000))], &[], &[]);
        assert_eq!(n, NOTE_NAME);
        let t = text(&b);
        assert!(t.contains("비교한 백업이 없어요"), "{t}");
        assert!(t.contains("백업한 폴더: 사진") && t.contains("이번 백업: 2026-12-06 09:30"), "{t}");
        for h in ["빠진 파일", "새로 들어온", "바뀐 파일", "사라진"] {
            assert!(!t.contains(h), "빈 구역은 적지 않음 ({h}): {t}");
        }
        assert!(t.contains("\r\n"), "윈도우 메모장 줄바꿈");
    }

    #[test]
    fn added_changed_removed_and_locked_are_separate_sections() {
        let _l = crate::i18n::lang_lock();
        let d = tmp("sections");
        zip_of(&d.join("사진 2026-12-05 0900.zip"), &[("사진/same.txt", 10, at(1_700_000_000)), ("사진/big.txt", 10, at(1_700_000_000)), ("사진/time.txt", 10, at(1_700_000_000)), ("사진/gone.txt", 5, at(1_700_000_000)), ("사진/busy.txt", 7, at(1_700_000_000)), (NOTE_NAME, 3, at(1_700_000_000))]);
        let files = [
            tf("사진/same.txt", 10, at(1_700_000_000)),
            tf("사진/big.txt", 99, at(1_700_000_000)),
            tf("사진/time.txt", 10, at(1_700_005_000)),
            tf("사진/new.txt", 1, at(1_700_000_000)),
            tf("사진/busy.txt", 7, at(1_700_000_000)),
        ];
        let locked = [SkipNote::new("사진/busy.txt", "다른 프로그램이 쓰고 있어요")];
        let (_, b) = build("사진", &["사진".into()], "2026-12-06 09:30", &[cand(&d, "사진 2026-12-05 0900.zip", true)], &files, &locked, &[]);
        let t = text(&b);
        let sec = |h: &str| -> String {
            let i = t.find(h).unwrap_or_else(|| panic!("구역 없음 {h}: {t}"));
            t[i..].split("\r\n\r\n").next().unwrap().to_string()
        };
        let miss = sec("빠진 파일 1개");
        assert!(miss.contains("사진/busy.txt — 다른 프로그램이 쓰고 있어요") && miss.contains("2026-12-05 09:00 백업에 들어 있어요. 그 백업은 남겨 뒀어요"), "{miss}");
        let add = sec("새로 들어온 파일 1개");
        assert!(add.contains("사진/new.txt") && !add.contains("busy"), "{add}");
        let ch = sec("바뀐 파일 2개");
        assert!(ch.contains("사진/big.txt") && ch.contains("사진/time.txt") && ch.contains("수정 시각 20"), "{ch}");
        assert!(!ch.contains("same.txt") && !ch.contains("busy"), "그대로인 파일·빠진 파일은 바뀐 파일이 아님: {ch}");
        let rm = sec("원본에서 사라진 파일 1개");
        assert!(rm.contains("사진/gone.txt") && rm.contains("지워졌거나 옮겨졌어요") && rm.contains("2026-12-05 09:00 백업에 남아 있어요"), "{rm}");
        assert!(!rm.contains("busy") && !rm.contains("백업 기록.txt"), "빠진 파일과 지워진 파일은 나눠 적음, 앞 기록 파일은 지워진 파일이 아님: {rm}");
        assert!(t.contains("비교한 백업: 2026-12-05 09:00"), "{t}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unchanged_backup_lists_nothing_and_unreadable_previous_is_skipped() {
        let _l = crate::i18n::lang_lock();
        let d = tmp("corrupt");
        zip_of(&d.join("a 2026-12-04 0900.zip"), &[("a/x.txt", 4, at(1_700_000_000))]);
        std::fs::write(d.join("a 2026-12-05 0900.zip"), b"PK\x03\x04 broken").unwrap();
        let files = [tf("a/x.txt", 4, at(1_700_000_000))];
        let c = [cand(&d, "a 2026-12-05 0900.zip", true), cand(&d, "a 2026-12-04 0900.zip", true)];
        let (_, b) = build("a", &["a".into()], "2026-12-06 09:30", &c, &files, &[], &[]);
        let t = text(&b);
        assert!(t.contains("읽을 수 없어 건너뛴 이전 백업: 2026-12-05 09:00"), "{t}");
        assert!(t.contains("비교한 백업: 2026-12-04 09:00"), "손상된 것 앞의 읽을 수 있는 백업과 비교: {t}");
        assert!(!t.contains("바뀐 파일") && !t.contains("새로 들어온") && !t.contains("사라진"), "{t}");
        // 모두 읽을 수 없으면 비교 없이 알림
        let (_, b2) = build("a", &["a".into()], "2026-12-06 09:30", &[cand(&d, "a 2026-12-05 0900.zip", true)], &files, &[], &[]);
        let t2 = text(&b2);
        assert!(t2.contains("비교한 백업이 없어요") && t2.contains("읽을 수 없어 건너뛴 이전 백업"), "{t2}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn incomplete_previous_backup_is_not_the_comparison_but_locates_the_locked_file() {
        let _l = crate::i18n::lang_lock();
        let d = tmp("incomplete");
        zip_of(&d.join("a 2026-12-04 0900.zip"), &[("a/x.txt", 4, at(1_700_000_000)), ("a/y.txt", 4, at(1_700_000_000))]);
        zip_of(&d.join("a 2026-12-05 0900 (1개 빠짐).zip"), &[("a/x.txt", 4, at(1_700_000_000))]);
        let files = [tf("a/x.txt", 4, at(1_700_000_000)), tf("a/y.txt", 4, at(1_700_000_000))];
        let locked = [SkipNote::new("a/y.txt", "다른 프로그램이 쓰고 있어요")];
        let c = [cand(&d, "a 2026-12-05 0900 (1개 빠짐).zip", false), cand(&d, "a 2026-12-04 0900.zip", true)];
        let (_, b) = build("a", &["a".into()], "2026-12-06 09:30", &c, &files, &locked, &[]);
        let t = text(&b);
        assert!(t.contains("비교한 백업: 2026-12-04 09:00"), "빠짐 표시가 없는 백업이 기준: {t}");
        assert!(t.contains("2026-12-04 09:00 백업에 들어 있어요"), "그 파일이 든 백업을 찾음: {t}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn locked_file_with_no_earlier_copy_says_so_and_long_lists_are_cut() {
        let _l = crate::i18n::lang_lock();
        let locked: Vec<SkipNote> = (0..LIST_MAX + 7).map(|i| SkipNote::new(format!("폴더/하위/파일{i:04}.txt"), "읽는 중 오류가 났어요")).collect();
        let (_, b) = build("a", &["a".into()], "2026-12-06 09:30", &[], &[], &locked, &[]);
        let t = text(&b);
        assert!(t.contains(&format!("빠진 파일 {}개", LIST_MAX + 7)), "{t}");
        assert!(t.contains("이 파일이 들어 있는 예전 백업을 찾지 못했어요"));
        assert!(t.contains("외 7개") && !t.contains(&format!("파일{:04}.txt", LIST_MAX)), "{t}");
        // 같은 폴더의 파일이 여러 개여도 각각 폴더 경로까지 적혀 알아볼 수 있음, 가나다순
        assert!(t.find("파일0000").unwrap() < t.find("파일0001").unwrap());
    }

    #[test]
    fn note_never_carries_full_paths_user_or_pc_names() {
        let _l = crate::i18n::lang_lock();
        let src = PathBuf::from("/home/alice-secret/문서/사진");
        let hide = {
            let mut h = hide_list(std::slice::from_ref(&src));
            h.push("PC-ALICE9".into());
            h.push("alice-secret".into());
            h
        };
        let folders = folder_names(std::slice::from_ref(&src));
        assert_eq!(folders, vec!["사진".to_string()], "머리에는 폴더 이름만");
        let locked = [SkipNote::new("사진/a.txt", "/home/alice-secret/문서/사진/a.txt 를 PC-ALICE9 에서 열 수 없어요 (alice-secret)"), SkipNote::new("사진/b.txt", "Common 오류 pc-alice9")];
        let (_, b) = build("사진", &folders, "2026-12-06 09:30", &[], &[], &locked, &hide);
        let t = text(&b);
        for bad in ["alice-secret", "PC-ALICE9", "pc-alice9", "/home", "문서/사진/a.txt", "C:\\", "Users"] {
            assert!(!t.contains(bad), "{bad} 가 기록에 있어요: {t}");
        }
        assert!(t.contains("사진/a.txt") && t.contains("Common 오류"), "단어 가운데는 지우지 않음: {t}");
        assert!(t.contains("백업한 폴더: 사진"));
        // 단어 가운데는 바꾸지 않음
        assert_eq!(scrub("Computer COM com.", &["COM".into()]), "Computer … ….");
        assert_eq!(scrub("Common", &["COM".into()]), "Common");
    }

    #[test]
    fn note_name_avoids_a_source_file_with_the_same_name() {
        let files = [tf("a/x.txt", 1, at(1_700_000_000)), tf("_햄순이ZIP 백업 기록.TXT", 1, at(1_700_000_000))];
        assert_eq!(pick_note_name(&files), "_햄순이zip 백업 기록 (2).txt");
        let files2 = [tf("_햄순이zip 백업 기록.txt", 1, at(1_700_000_000)), tf("_햄순이zip 백업 기록 (2).txt", 1, at(1_700_000_000))];
        assert_eq!(pick_note_name(&files2), "_햄순이zip 백업 기록 (3).txt");
        assert_eq!(pick_note_name(&[]), NOTE_NAME);
    }

    #[test]
    fn note_text_survives_preview_decoding_with_korean_intact() {
        let _l = crate::i18n::lang_lock();
        let (_, b) = build("사진", &["사진".into()], "2026-12-06 09:30", &[], &[], &[SkipNote::new("사진/한글 이름.txt", "다른 프로그램이 쓰고 있어요")], &[]);
        let t = crate::preview::decode_text(&b);
        assert_eq!(t.encoding, "UTF-8");
        assert!(!t.text.starts_with('\u{feff}') && t.text.contains("햄순이zip 백업 기록") && has_header(&t.text), "{}", t.text);
        assert!(t.text.contains("사진/한글 이름.txt — 다른 프로그램이 쓰고 있어요") && !t.text.contains('\u{FFFD}'));
    }
}
