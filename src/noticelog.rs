//! 긴급하지 않은 안내 기록 (배지·목록). 설정 폴더의 `notices-log.txt` 에 두고, 없으면 빈 목록으로 시작한다.
//! 옛 설정 파일은 그대로 읽는다 (이 파일은 별도).
//!
//! * 같은 안내(`key`)는 한 줄로 합치고 횟수·마지막 시각만 갱신한다.
//! * 목록을 열면 배지를 지운다. 같은 안내가 같은 날 다시 생겨도, 내용이 바뀌거나 긴급하지 않으면 배지를 다시 켜지 않는다.
//! * 한도 20개. 오래된 것부터 버린다.

use std::path::{Path, PathBuf};

use crate::t;

pub const MAX_HISTORY: usize = 20;
pub const FILE_NAME: &str = "notices-log.txt";

/// 기존 상태를 다시 본 것인지, 이번에 새로 생긴 일인지
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 시작할 때 아직 남아 있는 상태 (같은 손상 기록·같은 놓친 예약). 이미 본 것과 같으면 횟수를 늘리지 않는다.
    Existing,
    /// 이번 실행에서 실제로 일어난 일 (임시 파일 정리, 새로 생긴 실패)
    Event,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Info,
    Urgent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// 지난 실행의 실제 충돌 보고서
    Crash { reports: usize },
    /// 비정상 종료가 남긴 임시 폴더를 조용히 지움
    /// 지운 임시 폴더 수와 크기(바이트, 옛 기록은 0)
    Cleanup { folders: usize, bytes: u64 },
    /// 지난 실행이 보고서도 이유 창도 없이 끝남 (강제 종료·메모리 부족 등, 「실행 중」 표시가 남음)
    /// `kind` 은 그때 하던 작업(App::start 의 종류, 없으면 빈 값), `archive`·`dest` 는 그 압축 파일·대상 폴더 경로 (이 PC 설정 폴더에만 저장)
    UncleanExit { exits: usize, kind: String, archive: String, dest: String },
    /// 예약 압축을 놓침
    SchedMissed { id: u32, name: String, due: i64 },
    /// 예약 압축 실패
    SchedFailed { id: u32, name: String, due: i64, start: i64, reason: String },
}

impl Event {
    pub fn key(&self) -> String {
        match self {
            Event::Crash { .. } => "crash".into(),
            Event::Cleanup { .. } => "cleanup".into(),
            Event::UncleanExit { .. } => "unclean-exit".into(),
            Event::SchedMissed { id, .. } => format!("sched-missed:{id}"),
            Event::SchedFailed { id, .. } => format!("sched-failed:{id}"),
        }
    }

    pub fn sig(&self) -> String {
        match self {
            Event::Crash { reports } => format!("n={reports}"),
            Event::Cleanup { .. } => "cleaned".into(),
            // 늘 같은 값: 같은 날 또 생기면 횟수만 늘고, 이미 본 배지를 다시 켜지 않는다 (같은 날 쉬기)
            Event::UncleanExit { .. } => "unclean".into(),
            Event::SchedMissed { due, .. } => format!("due={due}"),
            Event::SchedFailed { due, start, reason, .. } => format!("due={due};start={start};{reason}"),
        }
    }

    pub fn urgency(&self) -> Urgency {
        Urgency::Info
    }

    pub fn title(&self) -> String {
        match self {
            Event::Crash { reports } => t!("지난번 실행 때 문제가 있었어요. 진단 기록 {a0}개가 있어요", a0 = reports),
            Event::Cleanup { .. } => t!("지난번에 남은 임시 파일을 정리했어요").into(),
            Event::UncleanExit { .. } => t!("지난번에 햄순이zip이 갑자기 꺼졌어요").into(),
            Event::SchedMissed { .. } => t!("예약 압축을 놓쳤어요").into(),
            Event::SchedFailed { name, .. } => t!("예약 압축 「{a0}」 실패", a0 = name),
        }
    }

    pub fn body(&self) -> String {
        match self {
            Event::Crash { .. } => t!("폴더를 열면 기록을 볼 수 있어요. 필요 없으면 지워도 돼요").into(),
            Event::Cleanup { folders, bytes } if *bytes > 0 => t!("임시 폴더 {a0}개(약 {a1})를 지웠어요. 원본 파일은 그대로예요", a0 = folders, a1 = crate::model::human_size(*bytes)),
            Event::Cleanup { folders, .. } => t!("임시 폴더 {a0}개를 지웠어요. 원본 파일은 그대로예요", a0 = folders),
            // 원본이 늘 그대로라고는 말하지 않는다: ZIP 빠른 고치기는 파일 끝을 제자리에서 고치고 다음에 열 때 되돌린다
            Event::UncleanExit { kind, archive, .. } => unclean_body(kind, archive),
            Event::SchedMissed { name, due, .. } => {
                format!("{} · {}", name, crate::schedule::stamp_display(*due))
            }
            Event::SchedFailed { name, due, reason, .. } => {
                format!(
                    "{} · {} · {}",
                    name,
                    crate::schedule::stamp_display(*due),
                    crate::i18n::unpack(reason)
                )
            }
        }
    }
}

/// 말없이 끝난 실행 안내 본문: 무엇을 하던 중이었는지 · 끝났는지 · 원본이 안전한지(설계상 참일 때만) · 무엇을 확인할지.
/// 원본이 그대로라고 말하는 것은 원본을 읽기만 하는 작업뿐이다 (압축: 결과를 임시 폴더에 만든 뒤 옮김, 풀기·검사: 압축 파일을 읽기만 함).
/// 고치기는 ZIP 빠른 고치기가 파일 끝을 제자리에서 고치므로 그렇게 말하지 않고 확인을 부탁한다.
pub fn unclean_body(kind: &str, archive: &str) -> String {
    let name = Path::new(archive).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lines: Vec<String> = match (kind, name.is_empty()) {
        ("", _) => vec![t!("그때 하던 작업은 없었어요.").into()],
        // 압축 파일을 읽기만 하는 작업 (열기·미리 보기·해시·바이러스 검사·열어 보기는 임시 폴더에만 꺼냄)
        ("open" | "preview" | "doc_preview" | "open_with" | "hash" | "avscan", _) => vec![t!("압축 파일을 읽기만 하던 중이었어요. 바뀐 파일은 없어요.").into()],
        ("compress" | "sfx" | "convert" | "indexold", false) => vec![
            t!("압축 파일({a0})을 만들던 중이었어요. 끝나지 않았어요.", a0 = name),
            t!("원본 파일은 읽기만 해서 그대로예요. 덜 만든 압축 파일은 남기지 않았어요.").into(),
            t!("필요하면 다시 압축해 주세요.").into(),
        ],
        ("extract", false) => vec![
            t!("압축 파일({a0})을 풀던 중이었어요. 끝나지 않았어요.", a0 = name),
            t!("압축 파일은 읽기만 해서 그대로예요. 풀던 폴더에는 일부 파일만 있을 수 있어요.").into(),
            t!("압축 파일을 열어 다시 풀어 주세요.").into(),
        ],
        ("test", false) => vec![
            t!("압축 파일({a0})을 검사하던 중이었어요. 끝나지 않았어요.", a0 = name),
            t!("검사는 읽기만 해서 압축 파일은 그대로예요. 다시 검사해 주세요.").into(),
        ],
        ("modify" | "repair", false) => vec![
            t!("압축 파일({a0})을 고치던 중이었어요. 끝나지 않았어요.", a0 = name),
            t!("압축 파일을 열어 안의 파일이 맞는지 확인해 주세요.").into(),
        ],
        // 임시 폴더 흔적만 있음 (명령줄·예약 압축 등, 무슨 작업이었는지 모름)
        (crate::runmark::TRACE_KIND, _) => vec![
            t!("지난번에 햄순이zip이 작업 도중에 갑자기 끝난 흔적이 있어요. 메모리가 모자랐거나 강제로 끝냈을 수 있어요.").into(),
            t!("하던 작업이 끝나지 않았을 수 있어요. 결과를 한 번 확인해 주세요.").into(),
        ],
        _ => vec![t!("하던 작업이 끝나지 않았을 수 있어요. 결과를 한 번 확인해 주세요.").into()],
    };
    lines.join("\n")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub event: Event,
    pub sig: String,
    pub count: u32,
    pub first_secs: i64,
    pub last_secs: i64,
    pub unread: bool,
    /// 배지를 마지막으로 켠 로컬 날짜 (YYYYMMDD)
    pub badge_day: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Log {
    pub entries: Vec<Entry>,
}

impl Log {
    pub fn badge(&self) -> bool {
        self.entries.iter().any(|e| e.unread)
    }

    pub fn unread_count(&self) -> usize {
        self.entries.iter().filter(|e| e.unread).count()
    }

    /// 목록을 열었을 때: 배지를 끄고, 항목은 남긴다.
    pub fn mark_seen(&mut self) {
        for e in &mut self.entries {
            e.unread = false;
        }
    }
}

/// 횟수가 2 이상일 때만 붙이는 짧은 꼬리 (예: ` (3번, 마지막 12:05)`)
pub fn count_suffix(count: u32, last_secs: i64) -> String {
    if count <= 1 {
        return String::new();
    }
    let s = crate::platform::local_secs_stamp(last_secs);
    let hm = crate::clockfmt::format_hm_current(s.hour, s.minute);
    format!(" {}", t!("({a0}번, 마지막 {a1})", a0 = count, a1 = hm))
}

pub fn ymd(secs: i64) -> i32 {
    let s = crate::platform::local_secs_stamp(secs);
    s.year as i32 * 10000 + s.month as i32 * 100 + s.day as i32
}

/// 안내를 넣거나 합친다. 배지를 켰으면 true.
pub fn record(log: &mut Log, event: Event, mode: Mode, now: i64) -> bool {
    let today = ymd(now);
    let key = event.key();
    let sig = event.sig();
    let urgent = event.urgency() == Urgency::Urgent;
    if let Some(i) = log.entries.iter().position(|e| e.key == key) {
        let same = log.entries[i].sig == sig;
        if mode == Mode::Existing && same {
            return log.badge();
        }
        let e = &mut log.entries[i];
        e.event = event;
        e.sig = sig;
        e.count = e.count.saturating_add(1);
        e.last_secs = now;
        let raise = urgent || !same || e.unread || e.badge_day != today;
        if raise {
            e.unread = true;
            e.badge_day = today;
        }
        let e = log.entries.remove(i);
        log.entries.insert(0, e);
        return log.badge();
    }
    log.entries.insert(
        0,
        Entry {
            key,
            event,
            sig,
            count: 1,
            first_secs: now,
            last_secs: now,
            unread: true,
            badge_day: today,
        },
    );
    while log.entries.len() > MAX_HISTORY {
        log.entries.pop();
    }
    true
}

/// 설정 파일과 같은 폴더
pub fn file_path() -> PathBuf {
    if let Some(d) = std::env::var_os("HZ_CONFIG_DIR") {
        return PathBuf::from(d).join(FILE_NAME);
    }
    crate::settings::Settings::path().with_file_name(FILE_NAME)
}

pub fn load() -> Log {
    load_from(&file_path())
}

pub fn load_from(path: &Path) -> Log {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Log::default();
    };
    parse(&text)
}

pub fn save(log: &Log) -> std::io::Result<()> {
    save_to(&file_path(), log)
}

pub fn save_to(path: &Path, log: &Log) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("txt.tmp");
    std::fs::write(&tmp, format(log))?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn format(log: &Log) -> String {
    let mut t = String::from("# hamsooni-zip notice log v1\n");
    for e in &log.entries {
        t.push('\n');
        t.push_str(&format!("key={}\n", e.key));
        t.push_str(&format!("sig={}\n", escape(&e.sig)));
        t.push_str(&format!("count={}\n", e.count));
        t.push_str(&format!("first={}\n", e.first_secs));
        t.push_str(&format!("last={}\n", e.last_secs));
        t.push_str(&format!("unread={}\n", u8::from(e.unread)));
        t.push_str(&format!("badge_day={}\n", e.badge_day));
        match &e.event {
            Event::Crash { reports } => {
                t.push_str("kind=crash\n");
                t.push_str(&format!("reports={reports}\n"));
            }
            Event::Cleanup { folders, bytes } => {
                t.push_str("kind=cleanup\n");
                t.push_str(&format!("folders={folders}\n"));
                t.push_str(&format!("bytes={bytes}\n"));
            }
            Event::UncleanExit { exits, kind, archive, dest } => {
                t.push_str("kind=unclean-exit\n");
                t.push_str(&format!("exits={exits}\n"));
                t.push_str(&format!("job={}\n", escape(kind)));
                t.push_str(&format!("archive={}\n", escape(archive)));
                t.push_str(&format!("dest={}\n", escape(dest)));
            }
            Event::SchedMissed { id, name, due } => {
                t.push_str("kind=sched-missed\n");
                t.push_str(&format!("id={id}\n"));
                t.push_str(&format!("name={}\n", escape(name)));
                t.push_str(&format!("due={due}\n"));
            }
            Event::SchedFailed { id, name, due, start, reason } => {
                t.push_str("kind=sched-failed\n");
                t.push_str(&format!("id={id}\n"));
                t.push_str(&format!("name={}\n", escape(name)));
                t.push_str(&format!("due={due}\n"));
                t.push_str(&format!("start={start}\n"));
                t.push_str(&format!("reason={}\n", escape(reason)));
            }
        }
    }
    t
}

pub fn parse(text: &str) -> Log {
    let mut log = Log::default();
    let mut cur: Vec<(String, String)> = Vec::new();
    let flush = |cur: &mut Vec<(String, String)>, log: &mut Log| {
        if cur.is_empty() {
            return;
        }
        if let Some(e) = entry_from(std::mem::take(cur)) {
            log.entries.push(e);
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            if line.is_empty() {
                flush(&mut cur, &mut log);
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        if k == "key" && !cur.is_empty() {
            flush(&mut cur, &mut log);
        }
        cur.push((k.to_string(), v.to_string()));
    }
    flush(&mut cur, &mut log);
    log.entries.truncate(MAX_HISTORY);
    log
}

fn val<'a>(cur: &'a [(String, String)], k: &str) -> Option<&'a str> {
    cur.iter().rev().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
}

fn entry_from(cur: Vec<(String, String)>) -> Option<Entry> {
    let kind = val(&cur, "kind")?;
    let event = match kind {
        "crash" => Event::Crash { reports: val(&cur, "reports")?.parse().ok()? },
        "cleanup" => Event::Cleanup { folders: val(&cur, "folders")?.parse().ok()?, bytes: val(&cur, "bytes").and_then(|b| b.parse().ok()).unwrap_or(0) },
        "unclean-exit" => Event::UncleanExit {
            exits: val(&cur, "exits")?.parse().ok()?,
            kind: unescape(val(&cur, "job").unwrap_or("")),
            archive: unescape(val(&cur, "archive").unwrap_or("")),
            dest: unescape(val(&cur, "dest").unwrap_or("")),
        },
        "sched-missed" => Event::SchedMissed {
            id: val(&cur, "id")?.parse().ok()?,
            name: unescape(val(&cur, "name").unwrap_or("")),
            due: val(&cur, "due")?.parse().ok()?,
        },
        "sched-failed" => Event::SchedFailed {
            id: val(&cur, "id")?.parse().ok()?,
            name: unescape(val(&cur, "name").unwrap_or("")),
            due: val(&cur, "due")?.parse().ok()?,
            start: val(&cur, "start")?.parse().unwrap_or(0),
            reason: unescape(val(&cur, "reason").unwrap_or("")),
        },
        _ => return None,
    };
    let key = val(&cur, "key").unwrap_or("").to_string();
    if key.is_empty() {
        return None;
    }
    let count = val(&cur, "count").and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
    let first_secs = val(&cur, "first").and_then(|s| s.parse().ok()).unwrap_or(0);
    let last_secs = val(&cur, "last").and_then(|s| s.parse().ok()).unwrap_or(first_secs);
    let unread = val(&cur, "unread").is_some_and(|s| s == "1" || s == "true");
    let badge_day = val(&cur, "badge_day").and_then(|s| s.parse().ok()).unwrap_or(0);
    let sig = unescape(val(&cur, "sig").unwrap_or(""));
    Some(Entry { key, event, sig, count, first_secs, last_secs, unread, badge_day })
}

/// 같은 제목의 긴급 안내를 겹치지 않게 합칠 때 쓰는 횟수 갱신.
/// 이미 떠 있는 제목과 같으면 횟수만 늘리고 true.
pub fn bump_if_same(current_title: Option<&str>, new_title: &str, count: &mut u32) -> bool {
    if current_title == Some(new_title) {
        *count = count.saturating_add(1);
        true
    } else {
        *count = 1;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn ev_crash(n: usize) -> Event {
        Event::Crash { reports: n }
    }
    fn ev_clean(n: usize) -> Event {
        Event::Cleanup { folders: n, bytes: 0 }
    }

    // 2026-11-28 12:05 KST ≈ that local civil time as local_now_secs-style value
    fn at(y: i32, mo: u8, d: u8, h: u8, mi: u8) -> i64 {
        crate::platform::days_from_civil(y as i64, mo as i64, d as i64) * 86400 + h as i64 * 3600 + mi as i64 * 60
    }

    #[test]
    fn missing_or_broken_file_is_empty_and_old_settings_still_ok() {
        let dir = std::env::temp_dir().join(format!("hz-nlog-miss-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(load_from(&dir.join(FILE_NAME)), Log::default());
        fs::write(dir.join("settings.txt"), "theme=pink\nfirst_run_done=1\n").unwrap();
        assert_eq!(load_from(&dir.join(FILE_NAME)), Log::default(), "설정만 있는 옛 폴더");
        fs::write(dir.join(FILE_NAME), "this is not a log\n\nkind=unknown\nkey=x\n").unwrap();
        assert!(load_from(&dir.join(FILE_NAME)).entries.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_event_raises_badge_open_list_clears_it() {
        let mut log = Log::default();
        let now = at(2026, 11, 28, 12, 5);
        assert!(record(&mut log, ev_crash(2), Mode::Event, now));
        assert!(log.badge());
        assert_eq!(log.entries[0].count, 1);
        log.mark_seen();
        assert!(!log.badge());
        assert_eq!(log.entries.len(), 1, "목록은 남음");
    }

    #[test]
    fn existing_same_state_does_not_recount_or_rereraise() {
        let mut log = Log::default();
        let now = at(2026, 11, 28, 12, 5);
        record(&mut log, ev_crash(2), Mode::Existing, now);
        log.mark_seen();
        assert!(!record(&mut log, ev_crash(2), Mode::Existing, now + 60));
        assert_eq!(log.entries[0].count, 1);
        assert!(!log.badge());
    }

    #[test]
    fn merge_increments_count_and_last_time() {
        let mut log = Log::default();
        let t0 = at(2026, 11, 28, 10, 0);
        let t1 = at(2026, 11, 28, 12, 5);
        record(&mut log, ev_clean(1), Mode::Event, t0);
        log.mark_seen();
        record(&mut log, ev_clean(1), Mode::Event, t1);
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].count, 2);
        assert_eq!(log.entries[0].last_secs, t1);
        assert!(!log.badge(), "같은 날·같은 내용이면 배지 재점등 없음");
        let s = count_suffix(log.entries[0].count, log.entries[0].last_secs);
        assert!(s.contains("2") && (s.contains("12:05") || s.contains("12:05")), "{s}");
    }

    #[test]
    fn cooldown_same_day_unless_changed_or_next_day() {
        let mut log = Log::default();
        let t0 = at(2026, 11, 28, 9, 0);
        record(&mut log, ev_clean(1), Mode::Event, t0);
        log.mark_seen();
        let t1 = at(2026, 11, 28, 18, 0);
        record(&mut log, ev_clean(3), Mode::Event, t1);
        assert!(!log.badge(), "내용 종류가 같으면 같은 날 배지 없음");
        let t2 = at(2026, 11, 29, 9, 0);
        record(&mut log, ev_clean(1), Mode::Event, t2);
        assert!(log.badge(), "다음 날이면 다시 알려 줌");
        log.mark_seen();
        // 충돌 기록이 늘어남 = 내용이 바뀜 → 같은 날이어도 배지
        record(&mut log, ev_crash(1), Mode::Existing, t2);
        log.mark_seen();
        record(&mut log, ev_crash(2), Mode::Existing, t2 + 10);
        assert!(log.badge(), "진단 기록이 늘면 다시 알려 줌");
        assert_eq!(log.entries.iter().find(|e| e.key == "crash").unwrap().count, 2);
    }

    #[test]
    fn history_cap_keeps_twenty() {
        let mut log = Log::default();
        let t0 = at(2026, 11, 28, 12, 0);
        for i in 0..25u32 {
            let ev = Event::SchedMissed { id: i, name: format!("s{i}"), due: t0 + i as i64 };
            record(&mut log, ev, Mode::Event, t0 + i as i64);
        }
        assert_eq!(log.entries.len(), MAX_HISTORY);
        assert_eq!(log.entries[0].key, "sched-missed:24");
        assert!(log.entries.iter().all(|e| e.key != "sched-missed:0"));
    }

    #[test]
    fn roundtrip_and_unknown_keys_ignored() {
        let mut log = Log::default();
        let now = at(2026, 11, 28, 12, 5);
        record(&mut log, ev_crash(3), Mode::Event, now);
        record(
            &mut log,
            Event::SchedFailed { id: 7, name: "사진\n백업".into(), due: now, start: now + 10, reason: "disk full".into() },
            Mode::Event,
            now,
        );
        let text = format(&log);
        assert!(text.starts_with("# hamsooni-zip notice log v1"));
        let again = parse(&text);
        assert_eq!(again.entries.len(), 2);
        assert_eq!(again.entries[1].event, ev_crash(3));
        match &again.entries[0].event {
            Event::SchedFailed { name, id, .. } => {
                assert_eq!(*id, 7);
                assert_eq!(name, "사진\n백업");
            }
            other => panic!("{other:?}"),
        }
        let dir = std::env::temp_dir().join(format!("hz-nlog-rt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(FILE_NAME);
        save_to(&p, &log).unwrap();
        let loaded = load_from(&p);
        assert_eq!(loaded.entries.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    /// 말없이 끝난 실행: 한 줄로 합치고, 같은 날 이미 본 배지는 다시 켜지 않고, 다음 날엔 다시 켠다. 저장·읽기도 그대로
    #[test]
    fn unclean_exit_dedupes_and_follows_same_day_cooldown() {
        let mut log = Log::default();
        let now = at(2026, 11, 28, 9, 0);
        let ev = |n: usize| Event::UncleanExit { exits: n, kind: "extract".into(), archive: "D:\\사진\n.zip".into(), dest: "D:\\사진".into() };
        assert!(record(&mut log, ev(1), Mode::Event, now));
        log.mark_seen();
        assert!(!record(&mut log, ev(2), Mode::Event, now + 3600), "같은 날 다시 생겨도 배지를 다시 켜지 않아요");
        assert_eq!(log.entries.len(), 1);
        assert_eq!(log.entries[0].count, 2);
        assert!(record(&mut log, ev(1), Mode::Event, now + 86400), "다음 날엔 다시 알려요");
        let again = parse(&format(&log));
        assert_eq!(again.entries[0].event, ev(1));
        assert_eq!(again.entries[0].count, 3);
    }

    /// 안내 본문: 무엇을 하던 중이었는지(이름), 끝나지 않았다는 것, 원본은 읽기만 하는 작업에서만 '그대로'
    #[test]
    fn unclean_body_says_what_was_running_and_only_true_safety_claims() {
        let _g = crate::i18n::lang_lock();
        crate::i18n::set_lang("ko");
        let b = unclean_body("extract", "D:/받은 파일/사진.zip");
        assert!(b.contains("압축 파일(사진.zip)을 풀던 중") && b.contains("끝나지 않았어요") && b.contains("압축 파일은 읽기만 해서 그대로예요"), "{b}");
        assert!(!b.contains("받은 파일"), "본문에는 파일 이름만: {b}");
        let c = unclean_body("compress", "D:/새 압축.zip");
        assert!(c.contains("원본 파일은 읽기만 해서 그대로예요"), "{c}");
        let m = unclean_body("modify", "D:/a.zip");
        assert!(!m.contains("그대로예요"), "제자리에서 고치는 작업은 원본이 그대로라고 말하면 안 돼요: {m}");
        assert!(m.contains("확인해 주세요"));
        assert!(unclean_body("", "").contains("하던 작업은 없었어요"));
        assert!(unclean_body("open", "a.zip").contains("읽기만 하던 중"));
        assert!(!unclean_body("hash", "").contains("그대로예요"));
        let t = unclean_body(crate::runmark::TRACE_KIND, "");
        assert!(t.contains("갑자기 끝난 흔적") && t.contains("확인해 주세요") && !t.contains("그대로예요"), "{t}");
        for k in ["", "open", "compress", "extract", "test", "modify", "repair", "hash"] {
            for line in unclean_body(k, "x.zip").lines() {
                assert!(line.chars().count() <= 60, "짧은 문장으로: {line}");
            }
        }
    }

    #[test]
    fn urgent_same_title_bumps_count_not_stack() {
        let mut n = 0u32;
        assert!(!bump_if_same(None, "손상됐어요", &mut n));
        assert_eq!(n, 1);
        assert!(bump_if_same(Some("손상됐어요"), "손상됐어요", &mut n));
        assert_eq!(n, 2);
        assert!(!bump_if_same(Some("손상됐어요"), "다른 안내", &mut n));
        assert_eq!(n, 1);
    }

    /// 남은 임시 파일을 지웠다는 안내에 지운 크기가 들어가고, 크기 없는 옛 기록도 그대로 읽힘
    #[test]
    fn cleanup_notice_shows_size_and_old_logs_still_parse() {
        let _lang = crate::i18n::lang_lock();
        crate::i18n::set_lang("ko");
        let now = at(2026, 12, 7, 15, 0);
        let mut log = Log::default();
        record(&mut log, Event::Cleanup { folders: 5, bytes: 2_300_000_000 }, Mode::Event, now);
        let again = parse(&format(&log));
        assert_eq!(again.entries[0].event, Event::Cleanup { folders: 5, bytes: 2_300_000_000 });
        let body = again.entries[0].event.body();
        assert!(body.contains("5개") && body.contains("2.1 GB") && body.contains("원본 파일은 그대로예요"), "{body}");
        // 크기를 적지 않은 옛 기록
        let old = format!("# hamsooni-zip notice log v1\n\nkey=cleanup\nsig=cleaned\ncount=1\nfirst={now}\nlast={now}\nunread=0\nbadge_day=0\nkind=cleanup\nfolders=2\n");
        let parsed = parse(&old);
        assert_eq!(parsed.entries.first().map(|e| e.event.clone()), Some(Event::Cleanup { folders: 2, bytes: 0 }), "{parsed:?}");
        assert_eq!(Event::Cleanup { folders: 2, bytes: 0 }.body(), "임시 폴더 2개를 지웠어요. 원본 파일은 그대로예요");
    }
}
