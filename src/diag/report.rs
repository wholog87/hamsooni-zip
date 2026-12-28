//! 진단 보고서: 데이터 구조 + 텍스트 서식 + 개인정보 제거 + 보관(최대 5개 회전).
//! 이 파일의 함수는 모두 순수/파일시스템만 사용 → Linux 에서 단위 테스트 가능.
//!

//! 개인정보 원칙: 기록(액션)은 `Field::Num`/`Field::Tag(&'static str)` 만 받으므로 파일 경로·이름이 들어갈 수 없다.
//! 오류/패닉 메시지처럼 문자열이 필요한 곳은 `scrub` 를 거쳐 경로·따옴표 안 내용을 지운다.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::platform;

pub const MAX_REPORTS: usize = 5;
pub const REPORT_PREFIX: &str = "crash-";
/// 사용자가 '진단 정보 저장'으로 직접 만든 보고서 (다음 실행 때 "놀랐던 것 같아요" 안내를 띄우지 않는다)
pub const MANUAL_PREFIX: &str = "manual-";
/// 처리한 작업 오류(앱은 멀쩡함)의 보고서. 진단 폴더에는 남지만 다음 실행 때 "놀랐던 것 같아요" 안내는 띄우지 않는다
pub const ERROR_PREFIX: &str = "error-";
pub const REPORT_EXT: &str = "txt";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Num(u64),
    Tag(&'static str),
}

#[derive(Clone, Debug)]
pub struct Entry {
    /// 프로그램 시작 후 경과 ms
    pub at_ms: u64,
    /// 1970-01-01 기준 초 (UTC)
    pub wall_secs: u64,
    pub kind: &'static str,
    pub fields: Vec<(&'static str, Field)>,
}

#[derive(Clone, Debug, Default)]
pub struct ProcStats {
    pub uptime_ms: u64,
    pub cpu_time_ms: Option<u64>,
    /// 현재 작업 시작 이후 쓴 CPU 시간 (작업 중일 때)
    pub op_cpu_ms: Option<u64>,
    pub working_set: Option<u64>,
    pub private_bytes: Option<u64>,
    pub peak_working_set: Option<u64>,
    pub threads: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct SysInfo {
    pub os: String,
    pub ram_total: Option<u64>,
    pub ram_avail: Option<u64>,
    pub cpu_model: String,
    pub cores: usize,
}

#[derive(Clone, Debug, Default)]
pub struct DiskInfo {
    pub temp_free: Option<u64>,
    pub dest_free: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct OpSnapshot {
    pub kind: &'static str,
    pub elapsed_ms: u64,
    pub done: u64,
    pub total: u64,
    pub secs_since_progress: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ReportInput {
    pub version: String,
    pub commit: String,
    pub wall_secs: u64,
    /// "panic" | "worker-error" | "internal" | "seh" | "manual"
    pub reason: &'static str,
    /// 이미 scrub 된 설명
    pub error: String,
    pub location: Option<String>,
    pub backtrace: Option<String>,
    pub proc: ProcStats,
    pub sys: SysInfo,
    pub disks: DiskInfo,
    pub op: Option<OpSnapshot>,
    pub ring: Vec<Entry>,
    pub limits: String,
    pub stall: Option<String>,
}

fn mb(n: u64) -> String {
    format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
}

fn opt_mb(n: Option<u64>) -> String {
    n.map(mb).unwrap_or_else(|| "알 수 없음".into())
}

pub fn fmt_time(wall_secs: u64) -> String {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(wall_secs);
    let s = platform::system_time_to_stamp(t);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} (현지 시각)",
        s.year, s.month, s.day, s.hour, s.minute, s.second
    )
}

/// 파일 이름용 시각: 20261030-140752
pub fn file_stamp(wall_secs: u64) -> String {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(wall_secs);
    let s = platform::system_time_to_stamp(t);
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", s.year, s.month, s.day, s.hour, s.minute, s.second)
}

pub fn format_entry(e: &Entry) -> String {
    let mut line = format!("  [+{:>8.1}s] {}", e.at_ms as f64 / 1000.0, e.kind);
    for (k, v) in &e.fields {
        match v {
            Field::Num(n) => {
                let _ = write!(line, " {k}={n}");
            }
            Field::Tag(t) => {
                let _ = write!(line, " {k}={t}");
            }
        }
    }
    line
}

/// 보고서 본문 만들기 (버퍼를 재사용할 수 있게 &mut String 으로 기록)
pub fn format_report_into(out: &mut String, r: &ReportInput) {
    let _ = writeln!(out, "=== 햄순이zip 진단 보고서 ===");
    let _ = writeln!(out, "(이 파일에는 파일 경로·이름이 들어 있지 않아요. 네트워크로 보내지지 않아요.)");
    let _ = writeln!(out);
    let _ = writeln!(out, "[기본]");
    let _ = writeln!(out, "버전: {}", r.version);
    let _ = writeln!(out, "빌드(commit): {}", r.commit);
    let _ = writeln!(out, "시각: {}", fmt_time(r.wall_secs));
    let _ = writeln!(out, "계기: {}", r.reason);
    let _ = writeln!(out);
    let _ = writeln!(out, "[오류]");
    let _ = writeln!(out, "메시지: {}", if r.error.is_empty() { "(없음)" } else { &r.error });
    if let Some(l) = &r.location {
        let _ = writeln!(out, "발생 위치: {l}");
    }
    match &r.backtrace {
        Some(b) if !b.trim().is_empty() => {
            let _ = writeln!(out, "백트레이스:\n{b}");
        }
        _ => {
            let _ = writeln!(out, "백트레이스: (없음/사용 불가)");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "[프로세스]");
    let p = &r.proc;
    let _ = writeln!(out, "실행 시간: {:.1}초", p.uptime_ms as f64 / 1000.0);
    match p.cpu_time_ms {
        Some(c) => {
            if p.uptime_ms >= 1000 {
                let pct = c as f64 * 100.0 / p.uptime_ms as f64;
                let _ = writeln!(out, "CPU 시간: {:.2}초 (실행 전체 평균 {:.1}%)", c as f64 / 1000.0, pct);
            } else {
                let _ = writeln!(out, "CPU 시간: {:.2}초 (실행 1초 미만이라 평균 생략)", c as f64 / 1000.0);
            }
        }
        None => {
            let _ = writeln!(out, "CPU 시간: 알 수 없음");
        }
    }
    if let (Some(c), Some(op)) = (p.op_cpu_ms, &r.op) {
        let pct = if op.elapsed_ms > 0 { c as f64 * 100.0 / op.elapsed_ms as f64 } else { 0.0 };
        let _ = writeln!(out, "현재 작업 중 CPU: {:.2}초 (작업 평균 {:.1}%)", c as f64 / 1000.0, pct);
    }
    let _ = writeln!(out, "작업 집합(Working set): {}", opt_mb(p.working_set));
    let _ = writeln!(out, "개인 메모리(Private bytes): {}", opt_mb(p.private_bytes));
    let _ = writeln!(out, "최대 작업 집합(Peak): {}", opt_mb(p.peak_working_set));
    let _ = writeln!(
        out,
        "스레드 수: {}",
        p.threads.map(|t| t.to_string()).unwrap_or_else(|| "알 수 없음".into())
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "[시스템]");
    let s = &r.sys;
    let _ = writeln!(out, "OS: {}", if s.os.is_empty() { "알 수 없음" } else { &s.os });
    let _ = writeln!(out, "CPU: {} ({}코어/스레드)", if s.cpu_model.is_empty() { "알 수 없음" } else { &s.cpu_model }, s.cores);
    let _ = writeln!(out, "RAM: 전체 {} / 사용 가능 {}", opt_mb(s.ram_total), opt_mb(s.ram_avail));
    let _ = writeln!(out, "디스크 여유: 임시 폴더 드라이브 {} / 대상 드라이브 {}", opt_mb(r.disks.temp_free), opt_mb(r.disks.dest_free));
    let _ = writeln!(out);
    let _ = writeln!(out, "[현재 작업]");
    match &r.op {
        Some(o) => {
            let pct = if o.total > 0 { o.done as f64 * 100.0 / o.total as f64 } else { 0.0 };
            let _ = writeln!(
                out,
                "종류: {} / 경과 {:.1}초 / 진행 {} / {} ({:.1}%) / 마지막 진행 후 {}초",
                o.kind,
                o.elapsed_ms as f64 / 1000.0,
                mb(o.done),
                mb(o.total),
                pct,
                o.secs_since_progress
            );
        }
        None => {
            let _ = writeln!(out, "(작업 중 아님)");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "[적용 중인 한도]");
    let _ = writeln!(out, "{}", if r.limits.is_empty() { "(기본값)" } else { &r.limits });
    let _ = writeln!(out);
    if let Some(st) = &r.stall {
        let _ = writeln!(out, "[정지 감지 스냅샷 (60초 이상 진행 없음)]");
        let _ = writeln!(out, "{st}");
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "[최근 동작 (오래된 것 → 최근)]");
    if r.ring.is_empty() {
        let _ = writeln!(out, "  (없음)");
    }
    for e in &r.ring {
        let _ = writeln!(out, "{}", format_entry(e));
    }
}

pub fn format_report(r: &ReportInput) -> String {
    let mut s = String::with_capacity(8192);
    format_report_into(&mut s, r);
    s
}

// ---------------------------------------------------------------- 개인정보 제거

fn looks_like_path(tok: &str) -> bool {
    let t = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']'));
    if t.contains('/') || t.contains('\\') {
        return true;
    }
    let b = t.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// 메시지에서 경로처럼 보이는 토큰과 따옴표 안의 내용을 지운다. 길이도 제한.
pub fn scrub(msg: &str) -> String {
    // 1) 따옴표(' " ` ‘’ “”) 안 내용 제거
    let mut stage = String::with_capacity(msg.len());
    let mut quote: Option<char> = None;
    for ch in msg.chars() {
        match quote {
            Some(q) => {
                let close = match q {
                    '‘' => '’',
                    '“' => '”',
                    c => c,
                };
                if ch == close {
                    quote = None;
                    stage.push_str("<…>");
                }
            }
            None => {
                if matches!(ch, '\'' | '"' | '`' | '‘' | '“') {
                    quote = Some(ch);
                } else {
                    stage.push(ch);
                }
            }
        }
    }
    if quote.is_some() {
        stage.push_str("<…>"); // 닫히지 않은 따옴표: 뒤는 버림
    }
    // 2) 경로처럼 생긴 토큰 제거. 경로에 띄어쓰기가 있으면(C:\Users\Kim Minsu\가족 사진.jpg) 뒤 조각도 경로라서
    // 경로가 시작되면 ':' ';' ',' ')' 로 끝나는 낱말(오류 문구의 구분)까지 함께 지운다. 구분이 없으면 끝까지
    let mut cleaned: Vec<&str> = Vec::new();
    let mut in_path = false;
    for t in stage.split_whitespace() {
        if in_path {
            if let Some(p) = [':', ';', ',', ')'].into_iter().find(|p| t.ends_with(*p)) {
                in_path = false;
                cleaned.push(match p {
                    ':' => ":",
                    ';' => ";",
                    ',' => ",",
                    _ => ")",
                });
            }
            continue;
        }
        if looks_like_path(t) {
            if cleaned.last() != Some(&"<경로>") {
                cleaned.push("<경로>");
            }
            if let Some(p) = [':', ';', ',', ')'].into_iter().find(|p| t.ends_with(*p) && !(t.len() == 2 && *p == ':')) {
                // 경로 낱말 자체가 구분으로 끝남: 다음 낱말부터는 보통 문구
                cleaned.push(match p {
                    ':' => ":",
                    ';' => ";",
                    ',' => ",",
                    _ => ")",
                });
            } else {
                in_path = true;
            }
            continue;
        }
        cleaned.push(t);
    }
    let mut s = cleaned.join(" ");
    if s.chars().count() > 300 {
        s = s.chars().take(300).collect::<String>() + "…";
    }
    s
}

/// 백트레이스에서 소스/파일 경로 줄(`at <path>:line`)을 제거하고 함수 이름·주소만 남긴다.
pub fn scrub_backtrace(bt: &str) -> String {
    bt.lines()
        .filter(|l| !l.trim_start().starts_with("at "))
        .map(|l| if looks_like_path(l.trim()) && !l.trim_start().starts_with(|c: char| c.is_ascii_digit()) { "<경로>" } else { l })
        .take(80)
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------- 보관 (최대 5개)

fn has_prefix(name: &str, prefix: &str) -> bool {
    name.starts_with(prefix) && name.ends_with(&format!(".{REPORT_EXT}"))
}

fn is_report_name(name: &str) -> bool {
    has_prefix(name, REPORT_PREFIX) || has_prefix(name, MANUAL_PREFIX) || has_prefix(name, ERROR_PREFIX)
}

/// 진짜 크래시 보고서만 (다음 실행 때 안내 배너의 기준): 패닉·비정상 종료.
/// 수동 저장본·처리한 작업 오류(error-*)는 빼고, 예전 판이 crash-* 로 남긴 작업 오류(계기: worker-error)도 뺀다.
pub fn list_crash_reports(dir: &Path) -> Vec<PathBuf> {
    list_reports(dir)
        .into_iter()
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| has_prefix(n, REPORT_PREFIX)))
        .filter(|p| !handled_error_body(&fs::read_to_string(p).unwrap_or_default()))
        .collect()
}

/// 보고서 본문이 처리한 작업 오류의 것인가 (계기 줄로 판단)
fn handled_error_body(body: &str) -> bool {
    body.lines().any(|l| l.trim_end() == "계기: worker-error")
}

/// 보고서 파일 목록 (crash-*, manual-* 모두. 오래된 것 → 최근, 이름순 = 시각순)
pub fn list_reports(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(is_report_name))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// 최대 `keep` 개만 남기고 가장 오래된 것부터 삭제. 지운 개수 반환.
pub fn rotate(dir: &Path, keep: usize) -> usize {
    // 종류별로 따로 센다: 수동 저장이 쌓여도 진짜 크래시 보고서가 밀려나지 않게
    rotate_kind(dir, keep, REPORT_PREFIX) + rotate_kind(dir, keep, MANUAL_PREFIX) + rotate_kind(dir, keep, ERROR_PREFIX)
}

fn rotate_kind(dir: &Path, keep: usize, prefix: &str) -> usize {
    let v: Vec<PathBuf> = list_reports(dir).into_iter().filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| has_prefix(n, prefix))).collect();
    let mut removed = 0;
    if v.len() > keep {
        for p in &v[..v.len() - keep] {
            if fs::remove_file(p).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// 보고서 한 개 쓰기 + 회전. 같은 초에 여러 개면 번호를 붙인다. 쓴 경로 반환.
pub fn write_report_file(dir: &Path, wall_secs: u64, pid: u32, body: &str) -> std::io::Result<PathBuf> {
    write_report_file_as(dir, REPORT_PREFIX, wall_secs, pid, body)
}

pub fn write_report_file_as(dir: &Path, prefix: &str, wall_secs: u64, pid: u32, body: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let base = format!("{prefix}{}-{pid}", file_stamp(wall_secs));
    let mut path = dir.join(format!("{base}.{REPORT_EXT}"));
    let mut n = 2;
    let mut file = loop {
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => break f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => {
                path = dir.join(format!("{base}~{n}.{REPORT_EXT}"));
                n += 1;
            }
            Err(e) => return Err(e),
        }
    };
    std::io::Write::write_all(&mut file, body.as_bytes())?;
    drop(file);
    rotate(dir, MAX_REPORTS);
    Ok(path)
}

/// 모든 보고서 삭제(사용자가 '삭제'를 눌렀을 때). 폴더가 비면 폴더도 지워 흔적을 남기지 않는다.
pub fn delete_all(dir: &Path, prune_parent: Option<&Path>) -> usize {
    let mut n = 0;
    for p in list_reports(dir) {
        if fs::remove_file(p).is_ok() {
            n += 1;
        }
    }
    let _ = fs::remove_dir(dir);
    if let Some(p) = prune_parent {
        let _ = fs::remove_dir(p);
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ReportInput {
        ReportInput {
            version: "0.1.0".into(),
            commit: "abc1234".into(),
            wall_secs: 1_793_000_000,
            reason: "panic",
            error: "index out of bounds".into(),
            location: Some("src/extract.rs:123".into()),
            backtrace: Some("   0: hamsooni_zip::extract::run\n   1: main".into()),
            proc: ProcStats {
                uptime_ms: 20_000,
                cpu_time_ms: Some(5_000),
                op_cpu_ms: Some(4_000),
                working_set: Some(100 << 20),
                private_bytes: Some(80 << 20),
                peak_working_set: Some(150 << 20),
                threads: Some(9),
            },
            sys: SysInfo { os: "Windows 11 (build 26100)".into(), ram_total: Some(16 << 30), ram_avail: Some(8 << 30), cpu_model: "Test CPU".into(), cores: 8 },
            disks: DiskInfo { temp_free: Some(50 << 30), dest_free: Some(100 << 20) },
            op: Some(OpSnapshot { kind: "extract", elapsed_ms: 10_000, done: 50 << 20, total: 100 << 20, secs_since_progress: 3 }),
            ring: vec![
                Entry { at_ms: 100, wall_secs: 1_793_000_000, kind: "open", fields: vec![("type", Field::Tag("zip")), ("entries", Field::Num(42))] },
                Entry { at_ms: 900, wall_secs: 1_793_000_001, kind: "extract_start", fields: vec![("bytes", Field::Num(1234))] },
            ],
            limits: "Limits { max_total_bytes: 1 }".into(),
            stall: None,
        }
    }

    #[test]
    fn report_contains_all_required_sections() {
        let t = format_report(&sample());
        for needle in [
            "버전: 0.1.0", "빌드(commit): abc1234", "시각:", "계기: panic", "index out of bounds", "src/extract.rs:123",
            "백트레이스", "CPU 시간: 5.00초", "평균 25.0%", "현재 작업 중 CPU", "작업 집합(Working set): 100.0 MB",
            "개인 메모리(Private bytes): 80.0 MB", "최대 작업 집합(Peak): 150.0 MB", "스레드 수: 9", "Windows 11 (build 26100)",
            "Test CPU", "8코어", "전체 16384.0 MB", "사용 가능 8192.0 MB", "임시 폴더 드라이브 51200.0 MB", "대상 드라이브 100.0 MB",
            "종류: extract", "(50.0%)", "마지막 진행 후 3초", "[적용 중인 한도]", "max_total_bytes", "open type=zip entries=42",
            "extract_start bytes=1234",
        ] {
            assert!(t.contains(needle), "missing {needle:?}\n{t}");
        }
        assert!(!t.contains("정지 감지"));
        let mut r = sample();
        r.stall = Some("stall snapshot text".into());
        r.op = None;
        let t = format_report(&r);
        assert!(t.contains("정지 감지") && t.contains("stall snapshot text") && t.contains("(작업 중 아님)"));
    }

    #[test]
    fn missing_values_render_without_panic() {
        let t = format_report(&ReportInput::default());
        assert!(t.contains("알 수 없음") && t.contains("(없음)"));
    }

    #[test]
    fn scrub_removes_paths_and_quoted_names() {
        let m = scrub(r#"failed to open 'C:\Users\홍길동\비밀문서.docx' and "/home/me/a.txt" at D:\x\y.zip, see /tmp/q 파일 `내이름.txt` ok"#);
        for bad in ["홍길동", "비밀문서", "Users", "/home", "a.txt", "y.zip", "/tmp", "내이름"] {
            assert!(!m.contains(bad), "leak {bad:?}: {m}");
        }
        assert!(m.contains("failed to open")); // 경로 뒤 구분이 없으면 끝까지 지우므로 "ok" 는 사라져도 됨
        // 닫히지 않은 따옴표
        assert!(!scrub("oops 'secret name.txt").contains("secret"));
        // 길이 제한
        assert!(scrub(&"x ".repeat(1000)).chars().count() <= 301);
    }

    #[test]
    fn t4_scrub_removes_paths_with_spaces_completely() {
        let cases = [
            (r"failed to open C:\Users\Kim Minsu\Desktop\가족 사진.jpg: access denied", "access denied"),
            (r"error for /home/kim minsu/my secret plan.txt, retrying", "retrying"),
            (r"could not read D:\사진 모음\여름 휴가 2024\바다 풍경.png", ""),
            (r"unpack C:\a b\c d.txt; then (C:\e f\g h.doc) end", "end"),
        ];
        for (msg, keep) in cases {
            let m = scrub(msg);
            for leak in ["Minsu", "가족", "사진", "secret", "plan", "모음", "휴가", "바다", "풍경", "c d", "g h"] {
                assert!(!m.contains(leak), "{leak} 남음: {m}");
            }
            assert!(m.contains("<경로>") && m.contains(keep), "{m}");
        }
        // 경로가 없는 문구는 그대로
        assert_eq!(scrub("out of memory: 12 bytes"), "out of memory: 12 bytes");
    }

    #[test]
    fn scrub_backtrace_drops_source_paths() {
        let bt = "   0: hamsooni_zip::run\n             at /home/user/src/lib.rs:10\n   1: main\n             at C:\\Users\\me\\x.rs:3";
        let s = scrub_backtrace(bt);
        assert!(s.contains("hamsooni_zip::run") && s.contains("main"));
        assert!(!s.contains("/home") && !s.contains("Users") && !s.contains("lib.rs"));
    }

    #[test]
    fn rotation_keeps_only_five_newest() {
        let dir = std::env::temp_dir().join(format!("hz-rot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut paths = Vec::new();
        for i in 0..8u64 {
            let p = write_report_file(&dir, 1_793_000_000 + i * 10, 1, &format!("report {i}")).unwrap();
            paths.push(p);
        }
        let left = list_reports(&dir);
        assert_eq!(left.len(), MAX_REPORTS);
        // 가장 오래된 3개가 지워지고 최근 5개 남음
        for p in &paths[..3] {
            assert!(!p.exists());
        }
        for p in &paths[3..] {
            assert!(p.exists());
        }
        assert_eq!(fs::read_to_string(paths.last().unwrap()).unwrap(), "report 7");
        // 다른 파일은 건드리지 않음
        fs::write(dir.join("notes.txt"), "keep").unwrap();
        rotate(&dir, 1);
        assert!(dir.join("notes.txt").exists());
        assert_eq!(list_reports(&dir).len(), 1);
        // 전체 삭제 → 폴더도 사라짐(남은 다른 파일이 없다면)
        fs::remove_file(dir.join("notes.txt")).unwrap();
        assert_eq!(delete_all(&dir, None), 1);
        assert!(!dir.exists());
    }

    #[test]
    fn same_second_reports_do_not_collide() {
        let dir = std::env::temp_dir().join(format!("hz-same-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for _ in 0..3 {
            write_report_file(&dir, 1_793_000_000, 7, "x").unwrap();
        }
        assert_eq!(list_reports(&dir).len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    /// 다음 실행 안내(「놀랐던 것 같아요」)는 진짜 크래시만: 처리한 작업 오류(error-*·예전 판의 crash-* 계기 worker-error)·수동 저장은 세지 않는다
    #[test]
    fn banner_counts_only_real_crashes() {
        let dir = std::env::temp_dir().join(format!("hz-diag-banner-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        write_report_file_as(&dir, REPORT_PREFIX, 1_793_000_000, 1, "계기: panic\n").unwrap();
        write_report_file_as(&dir, REPORT_PREFIX, 1_793_000_001, 1, "계기: worker-error\n").unwrap();
        write_report_file_as(&dir, ERROR_PREFIX, 1_793_000_002, 1, "계기: worker-error\n").unwrap();
        write_report_file_as(&dir, MANUAL_PREFIX, 1_793_000_003, 1, "계기: manual\n").unwrap();
        assert_eq!(list_crash_reports(&dir).len(), 1);
        assert_eq!(list_reports(&dir).len(), 4, "진단 폴더에는 모두 남음");
        assert_eq!(delete_all(&dir, None), 4);
        assert!(!dir.exists());
    }

}
