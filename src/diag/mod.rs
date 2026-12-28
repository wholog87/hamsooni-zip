//! 크래시 전용 진단.
//!

//! * 평소에는 디스크에 아무것도 쓰지 않는다. 메모리의 작은 링 버퍼(30개)에 "무슨 작업을 했는지"만 남긴다.
//!   기록에는 숫자와 고정 문자열만 넣을 수 있어서(타입으로 강제) 파일 경로·이름이 들어갈 수 없다.
//! * 패닉: 파서·풀기 일꾼은 `catch_worker` 로 잡아 손상된 파일로 보고하고 계속한다. 화면 스레드 패닉은
//!   이유를 알린 뒤 프로세스를 종료한다(치명). 예상 밖 작업 오류, 윈도우 미처리 SEH 예외, 사용자가 누른
//!   '진단 정보 저장'일 때만 `%LOCALAPPDATA%\HamsooniZip\crash`(휴대용: `<exe 폴더>\crash`)에
//!   텍스트 보고서 1개를 쓴다. 최대 5개 보관.
//! * 네트워크 코드 없음. 임시 폴더 정리(tempdir)는 crash 폴더를 건드리지 않는다.

pub mod report;
pub(crate) mod sys;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::thread::ThreadId;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::error::Error;
use crate::limits::Limits;
use crate::model::Control;
use report::{DiskInfo, Entry, OpSnapshot, ReportInput, SysInfo};
pub use report::Field;

pub const RING_CAP: usize = 30;
pub const STALL_SECS: u64 = 60;
const SEH_BUF_CAP: usize = 64 * 1024;

struct Cfg {
    version: String,
    commit: String,
    crash_dir: PathBuf,
    prune_parent: Option<PathBuf>,
    temp_dir: PathBuf,
    sys: SysInfo,
}

struct Op {
    kind: &'static str,
    started: Instant,
    cpu_start: Option<u64>,
    done: std::sync::Arc<std::sync::atomic::AtomicU64>,
    total: std::sync::Arc<std::sync::atomic::AtomicU64>,
    dest: Option<PathBuf>,
    last_done: u64,
    last_change: Instant,
    stall_noted: bool,
}

static START: OnceLock<Instant> = OnceLock::new();
static CFG: OnceLock<Cfg> = OnceLock::new();
static RING: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static OP: Mutex<Option<Op>> = Mutex::new(None);
static LIMITS: Mutex<String> = Mutex::new(String::new());
static STALL: Mutex<Option<String>> = Mutex::new(None);
static SEH_BUF: Mutex<String> = Mutex::new(String::new());
static IN_CRASH: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 크래시 경로용: 이미 잠겨 있으면(= 잠금을 쥔 채 죽는 중) 기다리지 않고 포기
fn try_lock<T>(m: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match m.try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn uptime_ms() -> u64 {
    START.get().map(|s| s.elapsed().as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------- 초기화

/// 프로그램 시작 시 한 번. 폴더 위치만 계산하고 **아무것도 만들지 않는다**.
pub fn init(version: &str) {
    let (app, portable) = crate::tempdir::app_dir();
    // 시험용 HZ_CONFIG_DIR 이 있으면 그 아래 crash 를 쓴다. 실제 사용자 진단 폴더를 더럽히지 않게.
    let app = std::env::var_os("HZ_CONFIG_DIR").map(std::path::PathBuf::from).unwrap_or(app);
    let portable = if std::env::var_os("HZ_CONFIG_DIR").is_some() { false } else { portable };
    let temp_dir = app.join("tmp");
    init_at(version, option_env!("HZ_COMMIT").unwrap_or("unknown"), app.join("crash"), if portable { None } else { Some(app) }, temp_dir);
}

/// 테스트·특수 용도: 위치를 직접 지정
pub fn init_at(version: &str, commit: &str, crash_dir: PathBuf, prune_parent: Option<PathBuf>, temp_dir: PathBuf) {
    START.get_or_init(Instant::now);
    let _ = CFG.set(Cfg { version: version.into(), commit: commit.into(), crash_dir, prune_parent, temp_dir, sys: sys::static_info() });
}

pub fn crash_dir() -> Option<&'static Path> {
    CFG.get().map(|c| c.crash_dir.as_path())
}

/// 이번 실행에서 쓴 그리기 길 (한 줄, 개인 정보 없음)
pub fn write_renderer(line: &str) {
    let line = line.lines().next().unwrap_or("").trim();
    if line.is_empty() || line.len() > 200 || line.contains('/') || line.contains('\\') {
        return;
    }
    let app = std::env::var_os("HZ_CONFIG_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| crate::tempdir::app_dir().0);
    let dir = app.join("diag");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let _ = std::fs::write(dir.join("renderer.txt"), format!("{line}\n"));
}

// ---------------------------------------------------------------- 기록 (메모리만)

/// 동작 기록. 숫자/고정 문자열만 받는다 → 경로·파일명 불가.
pub fn record(kind: &'static str, fields: &[(&'static str, Field)]) {
    let e = Entry { at_ms: uptime_ms(), wall_secs: now_secs(), kind, fields: fields.to_vec() };
    let mut r = lock(&RING);
    if r.len() >= RING_CAP {
        r.remove(0);
    }
    r.push(e);
}

pub fn set_limits(l: &Limits) {
    *lock(&LIMITS) = format!("{l:?}");
}

pub fn ring_len() -> usize {
    lock(&RING).len()
}

pub fn op_begin(kind: &'static str, ctl: &Control, dest: Option<PathBuf>) {
    *lock(&STALL) = None;
    *lock(&OP) = Some(Op {
        kind,
        started: Instant::now(),
        cpu_start: sys::cpu_time_ms(),
        done: ctl.done.clone(),
        total: ctl.total.clone(),
        dest,
        last_done: 0,
        last_change: Instant::now(),
        stall_noted: false,
    });
}

pub fn op_end() {
    *lock(&OP) = None;
}

/// 작업 중에만 UI 가 100ms 마다 부르는 가벼운 검사: 60초 동안 진행이 없으면 메모리에 '정지' 스냅샷을 남긴다.
/// (파일은 쓰지 않음. 이후 크래시하거나 사용자가 '진단 정보 저장'을 누르면 보고서에 포함)
/// 새로 감지했으면 true.
pub fn tick() -> bool {
    let newly = {
        let mut g = lock(&OP);
        let Some(op) = g.as_mut() else { return false };
        let done = op.done.load(Ordering::Relaxed);
        if done != op.last_done {
            op.last_done = done;
            op.last_change = Instant::now();
            op.stall_noted = false;
            false
        } else if !op.stall_noted && op.last_change.elapsed() >= Duration::from_secs(STALL_SECS) {
            op.stall_noted = true;
            true
        } else {
            false
        }
    };
    if newly {
        record("stall_detected", &[("secs", Field::Num(STALL_SECS))]);
        let input = build_input("stall", String::new(), None, None, false);
        *lock(&STALL) = Some(summary_for_stall(&input));
    }
    newly
}

fn summary_for_stall(i: &ReportInput) -> String {
    let mut s = String::new();
    s.push_str(&format!("감지 시각: {}\n", report::fmt_time(i.wall_secs)));
    if let Some(o) = &i.op {
        s.push_str(&format!("작업 {} / 경과 {:.0}초 / 진행 {}B / {}B / 마지막 진행 후 {}초\n", o.kind, o.elapsed_ms as f64 / 1000.0, o.done, o.total, o.secs_since_progress));
    }
    let p = &i.proc;
    s.push_str(&format!(
        "CPU 시간 {:?}ms / 작업 중 CPU {:?}ms / 작업집합 {:?}B / 개인 {:?}B / 스레드 {:?}\n",
        p.cpu_time_ms, p.op_cpu_ms, p.working_set, p.private_bytes, p.threads
    ));
    s
}

pub fn has_stall() -> bool {
    lock(&STALL).is_some()
}

// ---------------------------------------------------------------- 보고서 만들기

fn build_input(reason: &'static str, error: String, location: Option<String>, backtrace: Option<String>, crash_mode: bool) -> ReportInput {
    let cfg = CFG.get();
    // 크래시 중에는 잠금을 기다리지 않는다
    let ring: Vec<Entry> = if crash_mode { try_lock(&RING).map(|g| g.clone()).unwrap_or_default() } else { lock(&RING).clone() };
    let (op_g, limits, stall) = if crash_mode {
        (try_lock(&OP), try_lock(&LIMITS).map(|g| g.clone()).unwrap_or_default(), try_lock(&STALL).and_then(|g| g.clone()))
    } else {
        (Some(lock(&OP)), lock(&LIMITS).clone(), lock(&STALL).clone())
    };
    let mut op_snap = None;
    let mut cpu_start = None;
    let mut dest = None;
    if let Some(g) = &op_g {
        if let Some(op) = g.as_ref() {
            op_snap = Some(OpSnapshot {
                kind: op.kind,
                elapsed_ms: op.started.elapsed().as_millis() as u64,
                done: op.done.load(Ordering::Relaxed),
                total: op.total.load(Ordering::Relaxed),
                secs_since_progress: op.last_change.elapsed().as_secs(),
            });
            cpu_start = op.cpu_start;
            dest = op.dest.clone();
        }
    }
    drop(op_g);
    let mut sys_info = cfg.map(|c| c.sys.clone()).unwrap_or_default();
    let (_, avail) = sys::ram_now();
    sys_info.ram_avail = avail.or(sys_info.ram_avail);
    let disks = DiskInfo {
        temp_free: cfg.and_then(|c| sys::free_disk_near(&c.temp_dir)),
        dest_free: dest.as_deref().and_then(sys::free_disk_near),
    };
    ReportInput {
        version: cfg.map(|c| c.version.clone()).unwrap_or_default(),
        commit: cfg.map(|c| c.commit.clone()).unwrap_or_default(),
        wall_secs: now_secs(),
        reason,
        error,
        location,
        backtrace,
        proc: sys::proc_stats(uptime_ms(), cpu_start),
        sys: sys_info,
        disks,
        op: op_snap,
        ring,
        limits,
        stall,
    }
}

fn write_input(input: &ReportInput, use_seh_buf: bool) -> Option<PathBuf> {
    let cfg = CFG.get()?;
    if use_seh_buf {
        // 미리 확보해 둔 버퍼를 재사용 (재할당 최소화)
        if let Some(mut buf) = try_lock(&SEH_BUF) {
            buf.clear();
            report::format_report_into(&mut buf, input);
            return report::write_report_file_as(&cfg.crash_dir, prefix_for(input), input.wall_secs, std::process::id(), &buf).ok();
        }
    }
    let body = report::format_report(input);
    report::write_report_file_as(&cfg.crash_dir, prefix_for(input), input.wall_secs, std::process::id(), &body).ok()
}

/// 수동 저장본은 manual-*, 처리한 작업 오류는 error-*, 나머지(패닉·SEH)는 crash-*
fn prefix_for(input: &ReportInput) -> &'static str {
    match input.reason {
        "manual" => report::MANUAL_PREFIX,
        "worker-error" | "job-thread-panic" => report::ERROR_PREFIX,
        _ => report::REPORT_PREFIX,
    }
}

/// 예상 밖 작업 오류일 때만 보고서를 쓴다 (사용자 취소·보안 거부·지원 안 함·손상 파일은 제외). 쓴 경로 반환.
pub fn report_worker_error(op: &'static str, err: &Error) -> Option<PathBuf> {
    record("op_error", &[("op", Field::Tag(op)), ("cat", Field::Tag(err.category())), ("os", Field::Num(os_code(err)))]);
    if !err.is_unexpected() {
        return None;
    }
    let msg = match err {
        // 자유 문구(다른 크레이트의 오류 글에는 경로·파일 이름이 섞일 수 있음)는 넣지 않고 종류 + OS 오류 번호만
        Error::Io(e) => format!("io::{:?} os={}", e.kind(), e.raw_os_error().unwrap_or(0)),
        other => other.category().to_string(),
    };
    let input = build_input("worker-error", msg, None, None, false);
    write_input(&input, false)
}

fn os_code(e: &Error) -> u64 {
    match e {
        Error::Io(e) => e.raw_os_error().unwrap_or(0).max(0) as u64,
        _ => 0,
    }
}

/// 작업 스레드가 응답 없이 사라진 경우 등 내부 이상
pub fn report_internal(msg: &str) -> Option<PathBuf> {
    record("internal_error", &[]);
    let input = build_input("internal", report::scrub(msg), None, None, false);
    write_input(&input, false)
}

/// 도움말/정보의 '진단 정보 저장' 버튼
pub fn save_manual() -> std::io::Result<PathBuf> {
    record("diag_saved", &[]);
    let input = build_input("manual", "(사용자가 직접 저장)".into(), None, None, false);
    write_input(&input, false).ok_or_else(|| std::io::Error::other("보고서를 쓸 수 없어요"))
}

/// 저장 전 미리 보기용: 수동 보고서 본문 (파일 이름·경로·사용자/PC 이름 없음)
pub fn manual_text() -> String {
    let input = build_input("manual", "(사용자가 직접 저장)".into(), None, None, false);
    report::format_report(&input)
}

/// 미리 보기에서 확인한 본문을 그대로 저장
pub fn save_manual_text(body: &str) -> std::io::Result<PathBuf> {
    record("diag_saved", &[]);
    let cfg = CFG.get().ok_or_else(|| std::io::Error::other("보고서를 쓸 수 없어요"))?;
    report::write_report_file_as(&cfg.crash_dir, report::MANUAL_PREFIX, now_secs(), std::process::id(), body)
}

// ---------------------------------------------------------------- 기존 보고서 (다음 실행 때 안내)

/// 다음 실행 때 안내 배너를 띄울 기준: 실제 오류/크래시 보고서(crash-*)만 센다. 수동 저장(manual-*)은 제외.
pub fn crash_report_count() -> usize {
    crash_dir().map(|d| report::list_crash_reports(d).len()).unwrap_or(0)
}

/// 「실행 중」 표시와 맞춰 보기용: 충돌 보고서(crash-*) 이름과 수정 시각(초)
pub fn crash_report_times() -> Vec<(String, u64)> {
    let Some(d) = crash_dir() else { return Vec::new() };
    report::list_crash_reports(d)
        .into_iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            let t = std::fs::metadata(&p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
            Some((name, t))
        })
        .collect()
}

/// 안내 합치기용: 지금 있는 실제 충돌 보고서 이름 (이름 순)
pub fn crash_report_sig() -> (usize, String) {
    let Some(d) = crash_dir() else { return (0, String::new()) };
    let names: Vec<String> = report::list_crash_reports(d)
        .into_iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    (names.len(), names.join("|"))
}

pub fn delete_reports() -> usize {
    match CFG.get() {
        Some(c) => report::delete_all(&c.crash_dir, c.prune_parent.as_deref()),
        None => 0,
    }
}

// ---------------------------------------------------------------- 훅

fn panic_text(info: &std::panic::PanicHookInfo<'_>) -> String {
    let raw = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "(메시지 없음)".to_string()
    };
    report::scrub(&raw)
}

fn panic_payload(p: Box<dyn std::any::Any + Send>) -> String {
    let raw = if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "(메시지 없음)".to_string()
    };
    report::scrub(&raw)
}

thread_local! {
    static CATCHING: Cell<bool> = const { Cell::new(false) };
    /// 이 스레드에서 훅이 불린 횟수 (잡힌 패닉이 끝나면 0). 1 이상에서 또 불리면 = 되감는 중의 두 번째 패닉이나
    /// 되감을 수 없는 곳(extern "C")을 지나는 패닉 → Rust 가 곧 말없이 abort 하므로 반드시 이유를 보여 준다.
    static HOOK_DEPTH: Cell<u32> = const { Cell::new(0) };
    /// 이 스레드의 첫 패닉 글 (두 번째 패닉이 나면 원래 이유를 보여 주려고)
    static FIRST_MSG: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

static UI_THREAD: OnceLock<ThreadId> = OnceLock::new();

/// 화면(UI) 스레드로 표시한다. 이 스레드의 패닉은 이유를 알린 뒤 프로세스를 종료한다.
pub fn mark_ui_thread() {
    let _ = UI_THREAD.set(std::thread::current().id());
}

fn is_ui_thread() -> bool {
    UI_THREAD.get().copied() == Some(std::thread::current().id())
}

/// 지금 catch_worker 안에서 도는 작업 수 (프로세스 전체). 그 작업이 띄운 하위 스레드의 패닉은 작업이 잡아 오류로 알리므로
/// 프로그램 충돌(crash-*, 다음 시작 때 「문제가 있었어요」 배지)로 세지 않고 처리한 오류 기록(error-*)으로 남긴다.
static JOBS_CATCHING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 파서·풀기 일꾼용 패닉 잡기. 훅이 치명 보고서로 처리하지 않게 한 뒤, 실패 메시지를 돌려준다.
pub fn catch_worker<F, T>(f: F) -> Result<T, String>
where
    F: FnOnce() -> T,
{
    // 안쪽 catch_worker 가 끝나도 바깥 것은 계속 잡고 있어야 한다 (예전엔 false 로 풀려 가짜 크래시 보고서가 남았음)
    let prev = CATCHING.with(|c| c.replace(true));
    JOBS_CATCHING.fetch_add(1, Ordering::SeqCst);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    JOBS_CATCHING.fetch_sub(1, Ordering::SeqCst);
    CATCHING.with(|c| c.set(prev));
    if r.is_err() {
        // 잡은 패닉은 끝났다: 다음 패닉을 '풀리는 도중의 두 번째 패닉'으로 보지 않게
        HOOK_DEPTH.with(|d| d.set(0));
    }
    r.map_err(panic_payload)
}

/// C/윈도우가 부르는 콜백(extern "C"/"system") 본문용. 그 안에서 패닉이 나면 프로세스가 말없이 끝나므로(되감기 불가)
/// 여기서 잡아 `fallback` 값을 돌려주고, 패닉 글은 두 번째 값으로 돌려준다 (부른 쪽이 오류로 알림).
pub fn ffi_guard<T>(fallback: T, f: impl FnOnce() -> T) -> (T, Option<String>) {
    match catch_worker(f) {
        Ok(v) => (v, None),
        Err(m) => (fallback, Some(m)),
    }
}

#[cfg(test)]
pub(crate) fn catching_now() -> bool {
    CATCHING.with(|c| c.get())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookAction {
    /// catch_worker 가 잡아 오류로 알린다
    Ignore,
    /// 보고서만 쓰고 계속 (화면 밖 스레드)
    Report,
    /// 이유를 보여 주고 끝낸다
    Fatal,
}

/// 패닉 훅이 할 일. '되감는 중 두 번째 패닉'(= Rust 가 곧 abort)은 잡는 중이어도 치명이다.
/// 화면 스레드라도 catch_worker·ffi_guard 가 잡는 중이면 잡힌 쪽이 오류로 알린다 (끌어다 놓기 콜백은 화면 스레드에서 돈다).
fn hook_action(ui_thread: bool, catching: bool, nested: bool) -> HookAction {
    if nested {
        HookAction::Fatal
    } else if catching {
        HookAction::Ignore
    } else if ui_thread {
        HookAction::Fatal
    } else {
        HookAction::Report
    }
}

/// 그래픽 장치를 잃었을 때(절전에서 깨어남·드라이버 재시작·원격 데스크톱 전환) 그리기 쪽에서 나는 패닉 글.
/// 887A0005/0006/0007 은 DXGI_ERROR_DEVICE_REMOVED / DEVICE_HUNG / DEVICE_RESET.
/// "device is lost" 는 wgpu·앱이 "The current device is lost" / "Device is lost" 로 적을 때(가운데 is)에도 걸리게 한다.
const GPU_LOST_MARKS: &[&str] = &[
    "staging buffer",
    "Device lost",
    "device lost",
    "Device is lost",
    "device is lost",
    "DeviceLost",
    "Parent device is lost",
    "DEVICE_REMOVED",
    "DEVICE_HUNG",
    "DEVICE_RESET",
    "887A0005",
    "887A0006",
    "887A0007",
    "Surface is not configured",
    "Err` value: Lost",
];

/// 사용자에게 보여 줄 이유: 알려진 원인이면 쉬운 말을 앞에 붙인다
fn fatal_reason(msg: &str) -> String {
    if GPU_LOST_MARKS.iter().any(|m| msg.contains(m)) {
        format!("{}\n\n({msg})", crate::t!("그래픽 장치가 다시 시작됐어요 (절전에서 깨어남·드라이버 업데이트 등). 햄순이zip을 다시 켜 주세요"))
    } else {
        msg.to_string()
    }
}

/// 치명 오류 안내 글: 무슨 일인지(이유) · 하던 작업과 원본 상태 · 진단 기록 위치
fn fatal_body(reason: &str, job: Option<&crate::runmark::JobInfo>, report: Option<&std::path::Path>) -> String {
    let mut body = crate::t!("프로그램이 갑자기 멈췄어요.\n\n이유:\n{a0}", a0 = reason);
    if let Some(j) = job {
        body.push_str("\n\n");
        body.push_str(&crate::noticelog::unclean_body(&j.kind, &j.archive));
    }
    if let Some(p) = report {
        body.push_str("\n\n");
        body.push_str(&crate::t!("진단 기록을 남겼어요: {a0}", a0 = p.display()));
    }
    body
}

/// 치명 오류 안내 창. 화면 스레드의 메시지 처리와 겹치지 않게 따로 만든 스레드에서 띄우고 닫힐 때까지 기다린다.
fn show_fatal(reason: &str, job: Option<&crate::runmark::JobInfo>, report: Option<&std::path::Path>) {
    if CFG.get().is_some() {
        // 화면 언어 (설정을 못 읽어도 기본값으로)
        let set = crate::settings::Settings::load();
        crate::i18n::set_lang(&crate::settings::effective_lang(&set.lang));
    }
    let body = fatal_body(reason, job, report);
    let b2 = body.clone();
    match std::thread::Builder::new().name("hz-fatal".into()).spawn(move || crate::platform::alert_fatal("햄순이zip", &b2)) {
        Ok(h) => {
            let _ = h.join();
        }
        Err(_) => crate::platform::alert_fatal("햄순이zip", &body),
    }
}

/// 윈도우가 처리되지 않은 예외(접근 위반·스택 넘침 등)로 프로그램을 끝내기 직전에 보여 줄 안내문.
/// 예전에는 보고서만 쓰고 아무 말 없이 창이 사라졌다. 실제 창(seh::notice_thread)과 같은 글을 같은 함수(seh_body)로 만든다
/// (망가진 힙에서도 되게 할당 없이). 운영체제와 상관없이 시험할 수 있게 따로 둠.
pub fn seh_notice_text(code: u32, offset: usize) -> String {
    let mut out = [0u16; 2048];
    let n = seh_body(code, offset, &mut out);
    String::from_utf16_lossy(&out[..n])
}

/// 「프로그램이 갑자기 멈췄어요. 이유: <쉬운 이유> (0x코드, 0x위치)」 를 UTF-16 으로 (할당 없음)
#[cfg_attr(not(windows), allow(dead_code))]
fn seh_body(code: u32, offset: usize, out: &mut [u16]) -> usize {
    let mut hex = [0u8; 10];
    let hexs = hex_code(code, &mut hex);
    let mut off = [0u8; 18];
    let offs = hex_usize(offset, &mut off);
    fill_utf16(out, crate::t!("프로그램이 갑자기 멈췄어요.\n\n이유:\n{a0}"), &[seh_reason(code), "\n(", hexs, ", ", offs, ")"])
}

/// `0x1A2B` 꼴, 앞의 0 없이 (할당 없음)
fn hex_usize(v: usize, out: &mut [u8; 18]) -> &str {
    const D: &[u8; 16] = b"0123456789ABCDEF";
    let mut digits = [0u8; 16];
    let mut n = 0;
    let mut x = v;
    loop {
        digits[n] = D[x & 0xF];
        n += 1;
        x >>= 4;
        if x == 0 {
            break;
        }
    }
    out[0] = b'0';
    out[1] = b'x';
    for i in 0..n {
        out[2 + i] = digits[n - 1 - i];
    }
    std::str::from_utf8(&out[..2 + n]).unwrap_or("0x?")
}

/// 지난번 실행이 작업 도중 갑자기 끝났을 때(메모리 부족으로 인한 강제 종료, 작업 관리자로 끝냄 등) 다음 시작에서 보여 줄 안내.
/// 그런 끝남은 패닉 훅·예외 필터가 불리지 않아 흔적이 임시 폴더(죽은 실행의 run-*)밖에 없다.
/// 크래시 보고서가 이미 있으면 그쪽 안내 배너가 설명하므로 겹치지 않게 한다.
pub fn previous_run_notice(dead_runs: usize, crash_reports: usize) -> Option<String> {
    (dead_runs > 0 && crash_reports == 0).then(|| crate::t!("지난번에 햄순이zip이 작업 도중에 갑자기 끝난 흔적이 있어요. 메모리가 모자랐거나 강제로 끝냈을 수 있어요.").to_string())
}

/// 시험용 (디버그 확인을 켠 빌드에서만 동작, 보통 배포본은 아무것도 안 함):
/// HZ_TEST_CRASH=panic | worker-then-panic | av | overflow | abort | oom 으로 진짜 창에서 멈춤 안내를 확인한다.
pub fn test_crash_from_env() {
    if !cfg!(debug_assertions) {
        return;
    }
    let Ok(kind) = std::env::var("HZ_TEST_CRASH") else { return };
    match kind.as_str() {
        "panic" => panic!("시험용 패닉"),
        "worker-then-panic" => {
            let _ = std::thread::spawn(|| -> () { panic!("시험용 일꾼 패닉") }).join();
            panic!("시험용 화면 패닉")
        }
        // SAFETY: 일부러 접근 위반을 낸다 (시험용)
        "av" => unsafe { std::ptr::write_volatile(std::hint::black_box(std::ptr::null_mut::<u8>()), 1) },
        "overflow" => {
            #[allow(unconditional_recursion)]
            fn f(n: u64) -> u64 {
                let a = [std::hint::black_box(n as u8); 4096];
                f(n.wrapping_add(1)).wrapping_add(a[(n % 4096) as usize] as u64)
            }
            std::hint::black_box(f(1));
        }
        "abort" => std::process::abort(),
        "oom" => {
            let v = vec![1u8; 1usize << 46];
            std::hint::black_box(&v);
        }
        _ => {}
    }
}

/// 패닉 훅 + (윈도우) 미처리 SEH 예외 필터 설치. 설치만으로는 아무것도 쓰지 않는다.
pub fn install_hooks() {
    if let Ok(mut b) = SEH_BUF.lock() {
        b.reserve(SEH_BUF_CAP); // 크래시 중 할당을 줄이기 위해 미리 확보
    }
    std::panic::set_hook(Box::new(|info| {
        let nested = HOOK_DEPTH.with(|d| {
            let n = d.get();
            d.set(n.saturating_add(1));
            n > 0
        });
        let msg = panic_text(info);
        let ui = is_ui_thread();
        match hook_action(ui, CATCHING.with(|c| c.get()), nested) {
            HookAction::Ignore => {
                FIRST_MSG.with(|m| *m.borrow_mut() = Some(msg));
                return; // 일꾼이 잡아 손상된 파일로 보고한다
            }
            HookAction::Report => {
                // 화면 밖 스레드: 보고서만 (화면은 결과가 끊긴 것을 보고 알린다). 치명 표시(IN_CRASH)는 건드리지 않는다
                FIRST_MSG.with(|m| *m.borrow_mut() = Some(msg.clone()));
                let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line()));
                let bt = report::scrub_backtrace(&std::backtrace::Backtrace::force_capture().to_string());
                record("panic", &[]);
                let reason = if JOBS_CATCHING.load(Ordering::SeqCst) > 0 { "job-thread-panic" } else { "panic" };
                let input = build_input(reason, msg, loc, Some(bt), true);
                let _ = write_input(&input, false);
                return;
            }
            HookAction::Fatal => {}
        }
        if IN_CRASH.swap(true, Ordering::SeqCst) {
            return; // 다른 치명 오류를 이미 알리는 중
        }
        // 두 번째 패닉이면 처음 이유를 보여 준다 ("panic in a function that cannot unwind" 같은 글은 도움이 안 됨)
        let shown = if nested { FIRST_MSG.with(|m| m.borrow().clone()).unwrap_or_else(|| msg.clone()) } else { msg.clone() };
        let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line()));
        let bt = report::scrub_backtrace(&std::backtrace::Backtrace::force_capture().to_string());
        record("panic", &[]);
        let detail = if nested { format!("{shown}\n(되감는 중 다시 패닉: {msg})") } else { shown.clone() };
        let input = build_input("panic", detail, loc, Some(bt), true);
        let saved = write_input(&input, false);
        let job = crate::runmark::current_job();
        if saved.is_some() {
            // 보고서가 남았으니 다음 시작 때 '갑자기 꺼짐'으로 또 세지 않게 (못 남겼으면 표시를 둬서 다음에 알린다)
            crate::runmark::forget_current();
        }
        // 이유·하던 작업·기록 위치를 보여 준 뒤 프로세스를 끝낸다 (화면 스레드 패닉 / 되감을 수 없는 패닉)
        show_fatal(&fatal_reason(&shown), job.as_ref(), saved.as_deref());
        std::process::abort();
    }));
    #[cfg(windows)]
    seh::install();
}

/// 윈도우 예외 코드 → 쉬운 이유. 번역된 &'static str 만 돌려준다 (힙이 망가졌을 수 있는 곳에서 할당 없이 쓰려고)
#[cfg_attr(not(windows), allow(dead_code))] // 윈도우 SEH 알림에서만 씀 (시험은 모든 OS 에서)
fn seh_reason(code: u32) -> &'static str {
    match code {
        0xC000_0005 => crate::t!("메모리를 잘못 건드리는 오류가 생겼어요"),
        0xC000_0006 => crate::t!("실행 파일이 있던 드라이브(USB·네트워크)와 연결이 끊겼어요"),
        0xC000_00FD => crate::t!("작업 공간(스택)이 모자랐어요"),
        _ => crate::t!("윈도우가 처리하지 못한 오류가 생겼어요"),
    }
}

/// `0xC0000005` 꼴 (할당 없음)
#[cfg_attr(not(windows), allow(dead_code))] // 윈도우 SEH 알림에서만 씀 (시험은 모든 OS 에서)
fn hex_code(code: u32, out: &mut [u8; 10]) -> &str {
    const D: &[u8; 16] = b"0123456789ABCDEF";
    out[0] = b'0';
    out[1] = b'x';
    for i in 0..8 {
        out[2 + i] = D[((code >> (28 - 4 * i)) & 0xF) as usize];
    }
    std::str::from_utf8(out).unwrap_or("0x????????")
}

/// `template` 의 `{a0}` 자리에 `a0` 조각들을 넣어 UTF-16(NUL 끝)으로 `out` 에 쓴다. 할당 없음, 넘치면 자른다. 쓴 글자 수(NUL 빼고)
#[cfg_attr(not(windows), allow(dead_code))] // 윈도우 SEH 알림에서만 씀 (시험은 모든 OS 에서)
fn fill_utf16(out: &mut [u16], template: &str, a0: &[&str]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let cap = out.len() - 1;
    let mut n = 0;
    let mut put = |s: &str, n: &mut usize| {
        for u in s.encode_utf16() {
            if *n >= cap {
                return;
            }
            out[*n] = u;
            *n += 1;
        }
    };
    let mut rest = template;
    while let Some(i) = rest.find("{a0}") {
        put(&rest[..i], &mut n);
        for part in a0 {
            put(part, &mut n);
        }
        rest = &rest[i + 4..];
    }
    put(rest, &mut n);
    out[n] = 0;
    n
}

#[cfg(windows)]
mod seh {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, AtomicUsize};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{CreateThread, GetThreadId, WaitForSingleObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST};

    static CODE: AtomicU32 = AtomicU32::new(0);
    static ADDR: AtomicUsize = AtomicUsize::new(0);
    static BASE: AtomicUsize = AtomicUsize::new(0);

    pub fn install() {
        // SAFETY: 필터는 'static 함수
        unsafe {
            SetUnhandledExceptionFilter(Some(filter));
        }
    }

    /// 최선 노력. 예전엔 보고서만 쓰고 말없이 꺼졌다 → 이제 이유 창을 먼저 띄운다.
    /// 스택이 넘친 경우(0xC00000FD) 이 스레드에는 남은 스택이 거의 없으므로, 할 일은 모두 새 스레드(1MB 스택)에서 한다.
    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        if IN_CRASH.swap(true, Ordering::SeqCst) || info.is_null() {
            return 1;
        }
        // SAFETY: OS 가 유효한 포인터를 넘김
        let (code, addr) = unsafe {
            let rec = (*info).ExceptionRecord;
            if rec.is_null() { (0u32, 0usize) } else { ((*rec).ExceptionCode as u32, (*rec).ExceptionAddress as usize) }
        };
        CODE.store(code, Ordering::SeqCst);
        ADDR.store(addr, Ordering::SeqCst);
        // SAFETY: null = 현재 exe
        BASE.store(unsafe { GetModuleHandleW(std::ptr::null()) } as usize, Ordering::SeqCst);
        // SAFETY: 시작 함수는 'static, 인자 없음
        let h = unsafe { CreateThread(std::ptr::null(), 1 << 20, Some(notice_thread), std::ptr::null(), 0, std::ptr::null_mut()) };
        if h.is_null() {
            // 스레드를 못 만들면 여기서라도 (스택이 넘친 경우가 아니면 대개 된다)
            unsafe { notice_thread(std::ptr::null_mut()) };
            return 1;
        }
        unsafe {
            wait_notice(h);
            CloseHandle(h);
        }
        1 // EXCEPTION_EXECUTE_HANDLER: 프로세스 종료
    }

    /// 안내 창이 떠 있는 동안은 계속 기다린다. 창 없이 20초가 지나면(힙 잠금 등으로 멈춤) 포기하고 끝낸다.
    unsafe fn wait_notice(h: HANDLE) {
        let tid = unsafe { GetThreadId(h) };
        let mut idle = 0;
        loop {
            if unsafe { WaitForSingleObject(h, 10_000) } == WAIT_OBJECT_0 {
                return;
            }
            if has_window(tid) {
                idle = 0;
            } else {
                idle += 1;
                if idle >= 2 {
                    return;
                }
            }
        }
    }

    unsafe extern "system" fn found_window(_: HWND, l: LPARAM) -> i32 {
        // SAFETY: l 은 has_window 의 bool 주소
        unsafe { *(l as *mut bool) = true };
        0
    }

    fn has_window(tid: u32) -> bool {
        let mut f = false;
        // SAFETY: 콜백은 f 가 사는 동안에만 불린다
        unsafe { EnumThreadWindows(tid, Some(found_window), &mut f as *mut bool as LPARAM) };
        f
    }

    /// 1) 이유 창 (할당 없이 만든 글) 2) 닫으면 보고서 (할당이 필요해 망가진 힙에서는 실패할 수 있지만 안내는 이미 보였다)
    unsafe extern "system" fn notice_thread(_: *mut c_void) -> u32 {
        let code = CODE.load(Ordering::SeqCst);
        let mut body = [0u16; 2048];
        seh_body(code, ADDR.load(Ordering::SeqCst).wrapping_sub(BASE.load(Ordering::SeqCst)), &mut body);
        let mut title = [0u16; 32];
        fill_utf16(&mut title, "햄순이zip", &[]);
        // SAFETY: NUL 로 끝나는 스택 버퍼
        unsafe { MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND) };
        let (addr, base) = (ADDR.load(Ordering::SeqCst), BASE.load(Ordering::SeqCst));
        let msg = format!("처리되지 않은 예외 0x{code:08X} / 주소 0x{addr:X} / exe 기준 주소 0x{base:X} (오프셋 0x{:X})", addr.wrapping_sub(base));
        let input = build_input("seh", msg, None, None, true);
        if write_input(&input, true).is_some() {
            crate::runmark::forget_current();
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_is_bounded_and_fixed_typed() {
        for i in 0..100u64 {
            record("navigate", &[("depth", Field::Num(i))]);
        }
        assert_eq!(ring_len(), RING_CAP);
        let r = lock(&RING);
        assert_eq!(r.last().unwrap().fields[0].1, Field::Num(99));
        assert_eq!(r.first().unwrap().fields[0].1, Field::Num(70));
    }

    #[test]
    fn manual_preview_has_no_personal_names() {
        let t = manual_text();
        assert!(!t.is_empty());
        for var in ["USERNAME", "USER", "COMPUTERNAME", "HOSTNAME", "USERPROFILE", "HOME"] {
            if let Ok(v) = std::env::var(var) {
                if v.len() >= 3 {
                    assert!(!t.contains(&v), "{var} 가 미리 보기에 들어 있음");
                }
            }
        }
    }

    #[test]
    fn hook_action_never_lets_a_fatal_panic_pass_silently() {
        // 화면 스레드(잡는 이 없음), 되감는 중 두 번째 패닉 → 치명(이유 창). 두 번째 패닉은 잡는 중이어도 치명
        assert_eq!(hook_action(true, false, false), HookAction::Fatal);
        assert_eq!(hook_action(true, false, true), HookAction::Fatal);
        assert_eq!(hook_action(true, true, true), HookAction::Fatal);
        // 화면 스레드에서도 잡는 중이면 잡힌 쪽이 알린다 (끌어다 놓기 콜백의 ffi_guard 가 프로세스를 끝내면 안 됨)
        assert_eq!(hook_action(true, true, false), HookAction::Ignore);
        assert_eq!(hook_action(false, true, true), HookAction::Fatal);
        assert_eq!(hook_action(false, false, true), HookAction::Fatal);
        assert_eq!(hook_action(false, true, false), HookAction::Ignore);
        assert_eq!(hook_action(false, false, false), HookAction::Report);
    }

    #[test]
    fn nested_catch_worker_keeps_the_outer_catch() {
        let r = catch_worker(|| {
            assert!(catching_now());
            let inner = catch_worker(|| 1);
            assert_eq!(inner, Ok(1));
            // 예전: 안쪽이 끝나면 false 로 풀려, 바깥 일꾼의 패닉이 가짜 크래시 보고서(다음 실행 때 안내)로 남았음
            assert!(catching_now(), "안쪽 catch_worker 가 끝나도 바깥 것은 잡고 있어야 해요");
            let caught = catch_worker(|| panic!("안쪽 패닉"));
            assert!(caught.is_err());
            assert!(catching_now());
            2
        });
        assert_eq!(r, Ok(2));
        assert!(!catching_now());
    }

    #[test]
    fn ffi_guard_turns_a_panic_into_a_fallback_value() {
        let (v, e) = ffi_guard(-1, || -> i32 { panic!("콜백 안 패닉") });
        assert_eq!(v, -1);
        assert!(e.unwrap().contains("콜백 안 패닉"));
        assert_eq!(ffi_guard(-1, || 7), (7, None));
        // 잡은 뒤에는 다음 패닉을 '두 번째 패닉'으로 보지 않는다
        assert_eq!(HOOK_DEPTH.with(|d| d.get()), 0);
    }

    /// 치명 오류 창: 이유 + 하던 작업(이름·끝나지 않음·원본 상태) + 진단 기록 위치
    #[test]
    fn fatal_dialog_explains_job_and_where_the_report_is() {
        let _g = crate::i18n::lang_lock();
        crate::i18n::set_lang("ko");
        let j = crate::runmark::JobInfo { kind: "extract".into(), archive: "D:/사진.zip".into(), dest: "D:/사진".into() };
        let b = fatal_body("이유 글", Some(&j), Some(std::path::Path::new("C:/hz/crash/crash-1-2.txt")));
        assert!(b.contains("이유 글") && b.contains("압축 파일(사진.zip)을 풀던 중이었어요") && b.contains("압축 파일은 읽기만 해서 그대로예요"), "{b}");
        assert!(b.contains("진단 기록을 남겼어요: C:/hz/crash/crash-1-2.txt"), "{b}");
        let b = fatal_body("이유 글", None, None);
        assert!(!b.contains("진단 기록"), "기록을 못 남겼으면 위치를 말하지 않아요: {b}");
    }

    #[test]
    fn gpu_loss_gets_an_easy_reason() {
        let _g = crate::i18n::lang_lock();
        crate::i18n::set_lang("ko");
        // 목록의 모든 표식이 쉬운 말로 바뀌고, 원래 글도 남는지
        assert!(!super::GPU_LOST_MARKS.is_empty());
        for mark in super::GPU_LOST_MARKS {
            let msg = format!("prefix {mark} suffix");
            let r = fatal_reason(&msg);
            assert!(r.starts_with("그래픽 장치가 다시 시작됐어요"), "표식 {mark:?}: {r}");
            assert!(r.contains(&msg), "원래 글도 남겨야 해요: {r}");
        }
        assert_eq!(fatal_reason("index out of bounds"), "index out of bounds");
        // 실제로 나오는 DXGI·wgpu 글 (0x 접두어, 이름만, "device is lost")
        const REAL: &[&str] = &[
            "Failed to create staging buffer for index data. Index count: 6063",
            "The GPU device instance has been suspended. Use GetDeviceRemovedReason to determine the appropriate action. (0x887A0005)",
            "DXGI_ERROR_DEVICE_REMOVED",
            "DXGI_ERROR_DEVICE_HUNG",
            "DXGI_ERROR_DEVICE_RESET",
            "DXGI_ERROR_DEVICE_HUNG (0x887A0006)",
            "DXGI_ERROR_DEVICE_RESET (0x887A0007)",
            "The current device is lost. Reason: Unknown. Message: Device is lost",
            "wgpu error: Validation Error\nCaused by:\n  In Surface::get_current_texture_view\n    Surface is not configured for presentation",
            "called `Result::unwrap()` on an `Err` value: Lost",
            "Parent device is lost",
            "DeviceLost",
        ];
        for msg in REAL {
            let r = fatal_reason(msg);
            assert!(r.starts_with("그래픽 장치가 다시 시작됐어요"), "실제 글 {msg:?}: {r}");
            assert!(r.contains(msg), "원래 글도 남겨야 해요: {r}");
        }
    }

    #[test]
    fn gpu_loss_reason_is_translated_in_every_language() {
        let _g = crate::i18n::lang_lock();
        assert_eq!(crate::settings::LANGS.len(), 12, "언어가 늘거나 줄면 이 시험과 번역을 같이 봐요");
        crate::i18n::set_lang("ko");
        let ko = fatal_reason("0x887A0005 DXGI_ERROR_DEVICE_REMOVED");
        assert!(ko.starts_with("그래픽 장치가 다시 시작됐어요"), "{ko}");
        assert!(ko.contains("0x887A0005") && ko.contains("DXGI_ERROR_DEVICE_REMOVED"), "{ko}");
        for (lang, _, _) in crate::settings::LANGS {
            crate::i18n::set_lang(lang);
            let r = fatal_reason("0x887A0005 DXGI_ERROR_DEVICE_REMOVED");
            assert!(!r.contains("{a") && !r.trim().is_empty(), "{lang}: {r}");
            assert!(r.contains("0x887A0005") && r.contains("DXGI_ERROR_DEVICE_REMOVED"), "{lang}: {r}");
            if *lang == "ko" {
                assert!(r.starts_with("그래픽 장치가 다시 시작됐어요"), "{r}");
            } else {
                assert_ne!(r, ko, "{lang}: 번역 없음 (한국어 그대로)");
                assert!(!r.contains("그래픽 장치가"), "{lang}: 한국어가 남음: {r}");
            }
        }
        crate::i18n::set_lang("ko");
    }

    /// 그리기 길을 전부 실패했을 때 띄우는 안내도 12개 언어에 이유가 채워져야 해요 (말없이 끝나지 않음).
    #[test]
    fn screen_open_failure_explains_the_reason_in_every_language() {
        let _g = crate::i18n::lang_lock();
        crate::i18n::set_lang("ko");
        let why = "glow: WGL context failed\ndx12: blank first present";
        let ko = crate::t!("화면을 여는 데 실패했어요.\n\n이유:\n{a0}", a0 = why);
        assert!(ko.contains("화면을 여는 데 실패했어요") && ko.contains(why) && !ko.contains("{a0}"), "{ko}");
        for (lang, _, _) in crate::settings::LANGS {
            crate::i18n::set_lang(lang);
            let r = crate::t!("화면을 여는 데 실패했어요.\n\n이유:\n{a0}", a0 = why);
            assert!(r.contains(why) && !r.contains("{a0}") && !r.trim().is_empty(), "{lang}: {r}");
            if *lang != "ko" {
                assert_ne!(r, ko, "{lang}: 번역 없음 (한국어 그대로)");
                assert!(!r.contains("화면을 여는 데 실패했어요"), "{lang}: 한국어가 남음: {r}");
            }
        }
        crate::i18n::set_lang("ko");
    }

    #[test]
    fn seh_notice_text_is_built_without_heap() {
        let _g = crate::i18n::lang_lock();
        crate::i18n::set_lang("ko");
        let mut hex = [0u8; 10];
        assert_eq!(hex_code(0xC000_0005, &mut hex), "0xC0000005");
        assert_eq!(hex_code(0xC000_00FD, &mut hex), "0xC00000FD");
        let mut off = [0u8; 18];
        assert_eq!(hex_usize(0, &mut off), "0x0");
        assert_eq!(hex_usize(0x1A2B, &mut off), "0x1A2B");
        assert_eq!(hex_usize(usize::MAX, &mut off).len(), 2 + 2 * std::mem::size_of::<usize>());
        let t = seh_notice_text(0xC000_00FD, 0x1A2B);
        assert!(t.contains("작업 공간(스택)이 모자랐어요") && t.contains("(0xC00000FD, 0x1A2B)"), "실제 창과 같은 글: {t}");
        let mut out = [0u16; 256];
        let n = fill_utf16(&mut out, "앞{a0}뒤", &[seh_reason(0xC000_00FD), " (", "0xC00000FD", ")"]);
        let s = String::from_utf16(&out[..n]).unwrap();
        assert_eq!(s, "앞작업 공간(스택)이 모자랐어요 (0xC00000FD)뒤");
        assert_eq!(out[n], 0);
        assert_ne!(seh_reason(0xC000_0005), seh_reason(0xE06D_7363));
        assert_ne!(seh_reason(0xC000_0006), seh_reason(0xE06D_7363));
        // 넘치면 잘라도 NUL 로 끝난다
        let mut small = [7u16; 5];
        assert_eq!(fill_utf16(&mut small, "{a0}", &["abcdefgh"]), 4);
        assert_eq!(small, [b'a' as u16, b'b' as u16, b'c' as u16, b'd' as u16, 0]);
    }

    /// 자식 프로세스에서 진짜 훅으로 죽여 보고, 이유가 나왔는지(말없이 꺼지지 않았는지) 확인한다
    #[test]
    fn fatal_panics_always_show_a_reason() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        if let Ok(mode) = std::env::var("HZ_DIAG_CHILD") {
            crash_child(&mode);
            return;
        }
        let exe = std::env::current_exe().unwrap();
        for mode in ["drop-during-unwind", "panic-in-extern-c", "ui-after-background"] {
            let dir = std::env::temp_dir().join(format!("hz-diag-child-{}-{mode}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let out = std::process::Command::new(&exe)
                .args(["diag::tests::fatal_panics_always_show_a_reason", "--exact", "--nocapture", "--test-threads=1"])
                .env("HZ_DIAG_CHILD", mode)
                .env("HZ_DIAG_CHILD_DIR", &dir)
                .env("HZ_CONFIG_DIR", dir.join("cfg"))
                .env_remove("RUST_BACKTRACE")
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{mode}: 자식이 끝까지 살아 있으면 안 돼요");
            assert!(err.contains("햄순이zip: "), "{mode}: 이유 창(시험에서는 stderr)이 없었어요\n{err}");
            assert!(err.contains("첫 번째 이유"), "{mode}: 처음 이유가 보여야 해요\n{err}");
            let reports = report::list_crash_reports(&dir.join("crash"));
            assert!(!reports.is_empty(), "{mode}: 보고서가 남아야 해요");
            let marks = std::fs::read_dir(dir.join("cfg")).map(|r| r.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("hz-running-")).count()).unwrap_or(0);
            assert_eq!(marks, 0, "{mode}: 보고서를 남긴 치명 오류 뒤에는 「실행 중」 표시가 없어야 해요 (다음 시작 때 두 번 알림)");
            let _ = std::fs::remove_dir_all(&dir);
        }
        // 반대로, 화면 스레드에서 ffi_guard 가 잡은 패닉은 프로그램을 끝내면 안 된다 (끌어다 놓기 콜백)
        let dir = std::env::temp_dir().join(format!("hz-diag-child-{}-ui-guard", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = std::process::Command::new(&exe)
            .args(["diag::tests::fatal_panics_always_show_a_reason", "--exact", "--nocapture", "--test-threads=1"])
            .env("HZ_DIAG_CHILD", "ui-thread-ffi-guard")
            .env("HZ_DIAG_CHILD_DIR", &dir)
            .env("HZ_CONFIG_DIR", dir.join("cfg"))
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && !err.contains("햄순이zip: "), "화면 스레드에서 잡은 패닉에 프로그램이 끝났어요\n{err}");
        let _ = std::fs::remove_dir_all(&dir);
        // 잡은 작업 안의 하위 스레드 패닉은 crash-* (배지 숫자) 가 아니라 error-* 로
        let dir = std::env::temp_dir().join(format!("hz-diag-child-{}-job-child", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = std::process::Command::new(&exe)
            .args(["diag::tests::fatal_panics_always_show_a_reason", "--exact", "--nocapture", "--test-threads=1"])
            .env("HZ_DIAG_CHILD", "job-child-thread")
            .env("HZ_DIAG_CHILD_DIR", &dir)
            .env("HZ_CONFIG_DIR", dir.join("cfg"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(report::list_crash_reports(&dir.join("crash")).is_empty(), "잡은 작업의 하위 스레드 패닉을 프로그램 충돌로 셌어요");
        let errs = std::fs::read_dir(dir.join("crash")).map(|r| r.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(report::ERROR_PREFIX)).count()).unwrap_or(0);
        assert_eq!(errs, 1, "진단용 기록(error-*)은 남아야 해요");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn crash_child(mode: &str) {
        let dir = std::path::PathBuf::from(std::env::var("HZ_DIAG_CHILD_DIR").unwrap());
        init_at("test", "test", dir.join("crash"), None, dir.join("tmp"));
        install_hooks();
        // 「실행 중」 표시: 이유 창·보고서 길로 끝나면 지워져야 한다 (abort 라 드롭되지 않음)
        let (m, _) = crate::runmark::begin_at(&dir.join("cfg"), &[], 0);
        std::mem::forget(m);
        struct Boom;
        impl Drop for Boom {
            fn drop(&mut self) {
                panic!("두 번째 패닉");
            }
        }
        extern "C" fn c_callback() -> i32 {
            panic!("첫 번째 이유 (콜백)");
        }
        match mode {
            // 잡는 중(catch_worker)인데 되감는 동안 Drop 이 또 패닉 → Rust 는 abort. 예전 훅은 '잡는 중'이라 말없이 지나갔음
            "drop-during-unwind" => {
                let _ = catch_worker(|| {
                    let _b = Boom;
                    panic!("첫 번째 이유");
                });
            }
            // 잡는 중에 extern "C" 콜백 안에서 패닉 → 되감을 수 없어 abort
            "panic-in-extern-c" => {
                let _ = catch_worker(|| c_callback());
            }
            // 화면 밖 스레드 패닉(보고서만) 뒤 화면 스레드 패닉: 예전엔 첫 번째가 IN_CRASH 를 켜 둬서 두 번째는 말없이 꺼졌음
            "ui-after-background" => {
                let _ = std::thread::spawn(|| panic!("배경 패닉")).join();
                mark_ui_thread();
                panic!("첫 번째 이유 (화면)");
            }
            // 잡은 작업 안에서 띄운 하위 스레드가 패닉 → 작업이 오류로 알린다. 프로그램 충돌로 세면 안 된다
            "job-child-thread" => {
                let r = catch_worker(|| std::thread::scope(|s| s.spawn(|| panic!("하위 스레드 패닉")).join().map_err(|_| ()).unwrap()));
                assert!(r.is_err());
                return;
            }
            // 화면 스레드의 ffi_guard 가 잡으면 살아서 돌아와야 한다
            "ui-thread-ffi-guard" => {
                mark_ui_thread();
                let (v, e) = ffi_guard(-1, || -> i32 { panic!("잡혀야 하는 패닉") });
                assert!(v == -1 && e.is_some());
                return;
            }
            _ => unreachable!(),
        }
        unreachable!("여기까지 오면 안 돼요");
    }

    /// 다른 언어(C·C++·윈도우)가 부르는 함수에서 패닉이 나면 되감을 수 없어 프로세스가 아무 말 없이 끝난다.
    /// 그래서 그런 함수는 모두 ffi_guard 로 감싸야 한다. 새로 추가했는데 감싸지 않았으면 여기서 걸린다.
    #[test]
    fn every_foreign_callback_is_guarded() {
        // 값만 비교·반환하는 아주 짧은 함수 (패닉할 곳이 없음), 그리고 크래시 처리기 자신
        const SIMPLE: &[&str] = &[
            "d_qi", "d_addref", "d_release", "d_get_data_here", "d_query", "d_canonical", "d_set_data", "d_enum", "d_advise", "d_unadvise", "d_enum_advise",
            "s_qi", "s_addref", "s_release", "s_continue", "s_feedback", "proc_", "host_wndproc", "hz_RtlGenRandom", "filter", "found_window", "notice_thread", "c_callback",
        ];
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![root.clone()];
        let mut bad = Vec::new();
        let mut seen = 0;
        while let Some(d) = files.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    files.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                let lines: Vec<&str> = text.lines().collect();
                for (i, l) in lines.iter().enumerate() {
                    let t = l.trim_start();
                    let Some(k) = t.find("extern \"").filter(|_| !t.starts_with("//")) else { continue };
                    let rest = &t[k..];
                    let Some(f) = rest.find(" fn ") else { continue };
                    let name: String = rest[f + 4..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    if name.is_empty() || !t.ends_with('{') {
                        continue;
                    }
                    seen += 1;
                    let indent = &l[..l.len() - t.len()];
                    let end = lines[i + 1..].iter().position(|x| *x == format!("{indent}}}")).map_or(lines.len(), |n| i + 1 + n);
                    let body = lines[i..end].join("\n");
                    if !body.contains("ffi_guard") && !SIMPLE.contains(&name.as_str()) {
                        bad.push(format!("{}:{} {name}", p.display(), i + 1));
                    }
                }
            }
        }
        assert!(seen >= 10, "검사기가 함수를 못 찾았어요 ({seen})");
        assert!(bad.is_empty(), "ffi_guard 로 감싸지 않은 바깥 호출 함수: {bad:?}");
    }

    /// 7-Zip C++ 쪽도 같은 이유로 예외가 extern "C" 밖으로 나가면 안 된다
    #[test]
    fn every_7zip_entry_point_catches_cpp_exceptions() {
        let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/7zip/CPP/7zip/Hz/hz7.cpp")).unwrap();
        let entries: Vec<&str> = src.lines().filter(|l| l.starts_with("extern \"C\"")).collect();
        assert!(entries.len() >= 6, "{entries:?}");
        let mut parts = src.split("\nextern \"C\"").skip(1);
        for e in &entries {
            let body = parts.next().unwrap();
            let body = body.split("\n}\n").next().unwrap();
            assert!(body.contains("HZ7_TRY") && body.contains("HZ7_CATCH"), "예외를 잡지 않는 7-Zip 입구: {e}");
        }
    }

    /// 모니터를 뽑을 때 꺼지던 winit 고침이 실제로 쓰이는지 (판이 바뀌면 [patch] 가 조용히 무시된다)
    #[test]
    fn winit_monitor_patch_is_in_use() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
        let winit = lock.split("[[package]]").find(|b| b.contains("\nname = \"winit\"\n")).expect("winit 이 Cargo.lock 에 없어요");
        assert!(!winit.contains("source ="), "winit 이 vendor/winit 이 아니라 crates.io 에서 와요 (판이 어긋남): {winit}");
        let m = std::fs::read_to_string(root.join("vendor/winit/src/platform_impl/windows/monitor.rs")).unwrap();
        assert!(!m.contains("get_monitor_info(self.0).unwrap()") && !m.contains("self.name().unwrap()"), "모니터 정보 unwrap 이 되살아났어요");
    }
}
