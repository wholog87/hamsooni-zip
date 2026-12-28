//! 「실행 중」 표시 — 말없이 끝난 실행(메모리 할당 실패·힙 손상·끼어든 DLL·작업 관리자 강제 종료 등)을 다음 시작 때 알아채려고.
//!
//! * 창을 띄우는 실행만 설정 폴더(HZ_CONFIG_DIR 우선)에 `hz-running-<pid>-<시각>.mark` 를 만들고 OS 잠금을 건 채 열어 둔다.
//!   내용은 pid 와 시작 시각뿐 (파일 이름·경로 같은 개인 정보 없음).
//! * 정상 종료, 이유 창을 띄우고 보고서까지 남긴 치명 오류, 윈도우 종료·로그오프(WM_ENDSESSION) 때 지운다.
//! * 다음 시작 때 잠금이 풀린(= 그 프로세스가 이미 없는) 표시만 '갑자기 꺼짐'으로 센다.
//!   살아 있는 다른 창의 표시는 잠겨 있어 건드리지 않는다 (창 두 개).
//! * 윈도우 종료·로그오프 때는 지우는 대신 `ended=session` 을 적어 둔다 (그 실행이 남긴 임시 폴더 흔적으로 잘못 알리지 않게).
//! * 임시 폴더의 죽은 실행 흔적(run-*, `diag::previous_run_notice`)은 이 표시가 없는 실행(명령줄·예약 압축 등)의 대비책으로
//!   같은 알림 하나로 합친다 (따로 창을 띄우지 않음).
//! * 같은 pid 의 충돌 보고서가 그 실행 시작 뒤에 있으면 이미 보고서 안내가 있으니 세지 않는다.

use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PREFIX: &str = "hz-running-";
const EXT: &str = ".mark";

/// 지금 실행의 표시 (잠금을 건 열린 파일). 치명 오류·세션 종료·작업 시작/끝에서 쓴다.
struct Cur {
    path: PathBuf,
    file: File,
    pid: u32,
    start: u64,
}
static CURRENT: Mutex<Option<Cur>> = Mutex::new(None);
/// 시작 때 찾은 '말없이 끝난 지난 실행' (수, 가장 최근 실행이 하던 작업)
static UNCLEAN: Mutex<Option<Unclean>> = Mutex::new(None);

/// 지금 실행의 표시. 드롭되면(정상 종료) 지운다.
pub struct RunMark {
    path: PathBuf,
    _file: File,
}

impl Drop for RunMark {
    fn drop(&mut self) {
        let mut g = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref().is_some_and(|c| c.path == self.path) {
            g.take();
        }
        drop(g);
        let _ = fs::remove_file(&self.path);
    }
}

/// 그때 하던 작업 (표시 파일에 적는 최소 정보: 작업 종류와 압축 파일·대상 폴더 경로. 암호·파일 내용은 적지 않는다.
/// 표시 파일은 이 PC 의 설정 폴더에만 있다)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobInfo {
    /// "compress" "extract" "modify" "test" … (App::start 의 kind)
    pub kind: String,
    pub archive: String,
    pub dest: String,
}

/// 남아 있던 표시 하나
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stale {
    pub pid: u32,
    pub start_secs: u64,
    pub job: Option<JobInfo>,
    /// 윈도우 종료·로그오프로 끝난 실행 (갑자기 꺼짐 아님)
    pub session_end: bool,
}

/// 임시 폴더 흔적만 있을 때의 작업 종류 (무슨 작업이었는지 모름)
pub const TRACE_KIND: &str = "trace";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unclean {
    pub exits: usize,
    pub job: Option<JobInfo>,
}

/// 설정 파일과 같은 폴더
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("HZ_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    let p = crate::settings::Settings::path();
    p.parent().map(Path::to_path_buf).unwrap_or(p)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 한 줄 값으로 (줄바꿈이 든 이름이 다음 칸을 흉내 내지 못하게)
fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

fn content(pid: u32, start: u64, job: Option<&JobInfo>) -> String {
    let mut t = format!("pid={pid}\nstart={start}\n");
    if let Some(j) = job {
        t.push_str(&format!("kind={}\narchive={}\ndest={}\n", one_line(&j.kind), one_line(&j.archive), one_line(&j.dest)));
    }
    t
}

fn parse(text: &str) -> (Option<u32>, Option<u64>, Option<JobInfo>) {
    let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(str::to_string);
    let pid = field("pid=").and_then(|v| v.trim().parse().ok());
    let start = field("start=").and_then(|v| v.trim().parse().ok());
    let job = field("kind=").filter(|k| !k.is_empty()).map(|kind| JobInfo { kind, archive: field("archive=").unwrap_or_default(), dest: field("dest=").unwrap_or_default() });
    (pid, start, job)
}

/// 남은(잠금이 풀린) 표시를 모아 지운다. 살아 있는 다른 실행의 표시는 그대로 둔다.
pub fn collect_stale(dir: &Path) -> Vec<Stale> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if !(name.starts_with(PREFIX) && name.ends_with(EXT)) {
            continue;
        }
        let path = ent.path();
        let Ok(mut f) = File::options().read(true).write(true).open(&path) else { continue };
        if f.try_lock().is_err() {
            continue; // 살아 있는 다른 창
        }
        let mut text = String::new();
        let _ = Read::by_ref(&mut f).take(8192).read_to_string(&mut text);
        drop(f);
        // 막 만들어져 아직 잠그기 전인 다른 창의 표시일 수 있다 (내용은 잠근 뒤에 쓴다) → 1분 지난 빈 표시만 센다
        let young = ent.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_none_or(|a| a.as_secs() < 60);
        if text.is_empty() && young {
            continue;
        }
        let (pid, start, job) = parse(&text);
        let start_secs = start.or_else(|| ent.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())).unwrap_or(0);
        if fs::remove_file(&path).is_ok() {
            let session_end = text.lines().any(|l| l.trim() == "ended=session");
            out.push(Stale { pid: pid.unwrap_or(0), start_secs, job, session_end });
        }
    }
    out
}

/// 보고서 이름(`crash-<시각>-<pid>….txt`)과 수정 시각으로, 그 실행이 이미 보고서를 남겼는지
pub fn covered_by_report(s: &Stale, reports: &[(String, u64)]) -> bool {
    let tag = format!("-{}", s.pid);
    reports.iter().any(|(name, mtime)| {
        let stem = name.rsplit_once('.').map_or(name.as_str(), |(a, _)| a);
        (stem.ends_with(&tag) || stem.contains(&format!("{tag}-"))) && *mtime + 1 >= s.start_secs
    })
}

/// 보고서가 없는 남은 표시 → 안내할 내용 (가장 최근 실행이 하던 작업)
pub fn summarize(stale: &[Stale], reports: &[(String, u64)]) -> Option<Unclean> {
    let left: Vec<&Stale> = stale.iter().filter(|s| !s.session_end && !covered_by_report(s, reports)).collect();
    let last = left.iter().max_by_key(|s| s.start_secs)?;
    Some(Unclean { exits: left.len(), job: last.job.clone() })
}

/// 창을 띄울 때 한 번: 지난 실행의 남은 표시를 모으고, 이번 실행의 표시를 만든다.
/// 표시를 못 만들면(읽기 전용 USB 등) 이번 실행은 알아채지 못할 뿐 동작은 그대로 — 알림 없이 넘어간다.
/// `dead_runs`: 임시 폴더 정리가 찾은 죽은 실행 흔적 수 (TempRoot::cleanup_stale).
pub fn begin_at(dir: &Path, reports: &[(String, u64)], dead_runs: usize) -> (Option<RunMark>, Option<Unclean>) {
    let stale = collect_stale(dir);
    let unclean = summarize(&stale, reports).or_else(|| {
        // 표시 없는 실행(명령줄·예약 압축)이 작업 도중 끝난 흔적. 로그오프로 끝난 창의 흔적이면 알리지 않는다
        let by_session = stale.iter().any(|s| s.session_end);
        (!by_session && crate::diag::previous_run_notice(dead_runs, reports.len()).is_some())
            .then(|| Unclean { exits: 1, job: Some(JobInfo { kind: TRACE_KIND.into(), ..JobInfo::default() }) })
    });
    let pid = std::process::id();
    let start = now_secs();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let path = dir.join(format!("{PREFIX}{pid}-{start}{nanos:09}{EXT}"));
    let made = (|| -> std::io::Result<File> {
        fs::create_dir_all(dir)?;
        let mut f = File::options().read(true).write(true).create_new(true).open(&path)?;
        f.try_lock().map_err(std::io::Error::other)?;
        f.write_all(content(pid, start, None).as_bytes())?;
        Ok(f)
    })();
    match made {
        Ok(file) => {
            if let Ok(shared) = file.try_clone() {
                *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cur { path: path.clone(), file: shared, pid, start });
            }
            (Some(RunMark { path, _file: file }), unclean)
        }
        Err(_) => {
            let _ = fs::remove_file(&path);
            (None, unclean)
        }
    }
}

/// 실제 실행용: 설정 폴더 + 진단 폴더의 충돌 보고서
pub fn begin(dead_runs: usize) -> Option<RunMark> {
    let (m, u) = begin_at(&dir(), &crate::diag::crash_report_times(), dead_runs);
    stash_unclean(u);
    m
}

/// 시작 때 찾은 결과를 알림 기록 쪽(App 시작)에 넘길 자리에 둔다 (시험도 이 길로 같은 경로를 탄다)
pub fn stash_unclean(u: Option<Unclean>) {
    *UNCLEAN.lock().unwrap_or_else(|e| e.into_inner()) = u;
}

/// 시작 때 찾은 '말없이 끝난 지난 실행'을 가져간다 (한 번만)
pub fn take_unclean() -> Option<Unclean> {
    UNCLEAN.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn rewrite(job: Option<&JobInfo>) {
    let mut g = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(c) = g.as_mut() else { return };
    let text = content(c.pid, c.start, job);
    write_cur(c, &text);
}

fn write_cur(c: &mut Cur, text: &str) {
    // 못 쓰면 다음에 작업 정보 없이 '갑자기 꺼짐'만 알린다 (작업은 그대로 진행)
    let _ = c.file.set_len(0).and_then(|_| c.file.rewind()).and_then(|_| c.file.write_all(text.as_bytes()));
}

/// 작업을 시작할 때: 표시에 작업 종류와 압축 파일·대상 폴더를 적는다
pub fn job_begin(kind: &str, archive: Option<&Path>, dest: Option<&Path>) {
    let s = |p: Option<&Path>| p.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    rewrite(Some(&JobInfo { kind: kind.to_string(), archive: s(archive), dest: s(dest) }));
}

/// 작업이 끝났을 때 (성공·실패·취소 모두)
pub fn job_end() {
    rewrite(None);
}

/// 윈도우 종료·로그오프(WM_ENDSESSION): 표시에 `ended=session` 을 적는다. 잠금은 프로세스가 끝날 때 풀린다.
/// 다음 시작 때 '갑자기 꺼짐'으로 세지 않고, 그 실행이 남긴 임시 폴더 흔적으로도 알리지 않는다.
/// (화면 스레드의 창 프로시저에서 불리므로 잠금은 try 만)
pub fn session_ending() {
    let mut g = match CURRENT.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return,
    };
    if let Some(c) = g.as_mut() {
        let text = format!("{}ended=session\n", content(c.pid, c.start, None));
        write_cur(c, &text);
    }
}

/// 이유 창·보고서로 이미 알린 치명 오류: 다음 시작 때 '갑자기 꺼짐'으로 세지 않게 표시를 지운다.
/// (열린 핸들이 있어도 지울 수 있다: 윈도우 std 는 FILE_SHARE_DELETE 로 연다)
pub fn forget_current() {
    let cur = match CURRENT.try_lock() {
        Ok(mut g) => g.take(),
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner().take(),
        Err(std::sync::TryLockError::WouldBlock) => None,
    };
    if let Some(c) = cur {
        drop(c.file);
        let _ = fs::remove_file(c.path);
    }
}

/// 치명 오류 창에 덧붙일 '그때 하던 작업' (없으면 None)
pub fn current_job() -> Option<JobInfo> {
    let g = CURRENT.try_lock().ok()?;
    let c = g.as_ref()?;
    let mut f = c.file.try_clone().ok()?;
    let mut text = String::new();
    f.rewind().ok()?;
    f.take(8192).read_to_string(&mut text).ok()?;
    parse(&text).2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CURRENT 는 프로세스 전역 — 이 모듈 시험끼리 겹치지 않게
    static T: Mutex<()> = Mutex::new(());
    fn lock() -> std::sync::MutexGuard<'static, ()> {
        T.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hz-runmark-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn count(d: &Path) -> usize {
        fs::read_dir(d).unwrap().count()
    }

    #[test]
    fn normal_exit_leaves_nothing_and_next_start_is_quiet() {
        let _g = lock();
        let d = tmp("normal");
        let (m, u) = begin_at(&d, &[], 0);
        assert_eq!(u, None);
        assert!(m.is_some());
        assert_eq!(count(&d), 1);
        job_begin("extract", Some(Path::new("/x/사진.zip")), Some(Path::new("/x")));
        job_end();
        drop(m);
        assert_eq!(count(&d), 0, "정상 종료 뒤에는 표시가 없어야 해요");
        let (m2, u2) = begin_at(&d, &[], 0);
        assert_eq!(u2, None);
        drop(m2);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn killed_run_is_counted_once_with_its_job() {
        let _g = lock();
        let d = tmp("killed");
        // 강제 종료를 흉내: 작업 중에 표시만 남고 잠금은 풀린 상태
        fs::write(d.join(format!("{PREFIX}4242-1{EXT}")), "pid=4242\nstart=100\nkind=extract\narchive=D:\\사진.zip\ndest=D:\\사진\n").unwrap();
        let (m, u) = begin_at(&d, &[], 0);
        let u = u.expect("갑자기 꺼진 실행을 찾아야 해요");
        assert_eq!(u.exits, 1);
        assert_eq!(u.job, Some(JobInfo { kind: "extract".into(), archive: "D:\\사진.zip".into(), dest: "D:\\사진".into() }));
        drop(m);
        let (m, u) = begin_at(&d, &[], 0);
        assert_eq!(u, None, "한 번 센 표시는 지워져 다시 세지 않아요");
        drop(m);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn running_job_is_written_into_the_mark_and_cleared_after() {
        let _g = lock();
        let d = tmp("job");
        let (m, _) = begin_at(&d, &[], 0);
        job_begin("compress", Some(Path::new("/home/a/새\n이름.zip")), None);
        assert_eq!(current_job().map(|j| j.kind), Some("compress".into()));
        let f = fs::read_dir(&d).unwrap().next().unwrap().unwrap().path();
        let text = fs::read_to_string(&f).unwrap();
        assert!(text.contains("archive=/home/a/새 이름.zip"), "줄바꿈이 든 이름은 한 줄로: {text}");
        assert!(!text.to_lowercase().contains("password"));
        job_end();
        assert_eq!(current_job(), None);
        assert!(!fs::read_to_string(&f).unwrap().contains("kind="));
        drop(m);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn second_window_does_not_false_alarm() {
        let _g = lock();
        let d = tmp("two");
        let (first, u1) = begin_at(&d, &[], 0);
        assert_eq!(u1, None);
        let (second, u2) = begin_at(&d, &[], 0);
        assert_eq!(u2, None, "살아 있는 첫 창의 표시를 '갑자기 꺼짐'으로 세면 안 돼요");
        assert_eq!(count(&d), 2);
        drop(second);
        drop(first);
        assert_eq!(count(&d), 0);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn mark_being_created_by_another_window_is_left_alone() {
        let _g = lock();
        let d = tmp("young");
        fs::write(d.join(format!("{PREFIX}999-1{EXT}")), "").unwrap();
        let (m, u) = begin_at(&d, &[], 0);
        assert_eq!(u, None);
        assert_eq!(count(&d), 2, "막 만들어진 빈 표시는 지우지 않아요");
        drop(m);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn reported_crash_is_not_counted_twice() {
        let _g = lock();
        let d = tmp("reported");
        fs::write(d.join(format!("{PREFIX}777-1{EXT}")), "pid=777\nstart=1000\n").unwrap();
        fs::write(d.join(format!("{PREFIX}778-1{EXT}")), "pid=778\nstart=1000\n").unwrap();
        // 777 은 시작 뒤 보고서가 있음, 778 은 옛 보고서뿐
        let reports = vec![("crash-20261128-120000-777.txt".to_string(), 1005), ("crash-20261101-090000-778.txt".to_string(), 10)];
        let (m, u) = begin_at(&d, &reports, 0);
        assert_eq!(u.map(|u| u.exits), Some(1));
        drop(m);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn forget_current_removes_the_mark_for_reported_or_session_end() {
        let _g = lock();
        let d = tmp("forget");
        let (m, _) = begin_at(&d, &[], 0);
        forget_current();
        assert_eq!(count(&d), 0, "치명 오류 보고 뒤·윈도우 종료 때는 표시가 없어야 해요");
        drop(m);
        let (m, u) = begin_at(&d, &[], 0);
        assert_eq!(u, None);
        drop(m);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn session_end_is_not_a_sudden_exit_and_hides_its_temp_trace() {
        let _g = lock();
        let d = tmp("session");
        let (m, _) = begin_at(&d, &[], 0);
        job_begin("extract", Some(Path::new("/x/a.zip")), None);
        session_ending();
        let f = fs::read_dir(&d).unwrap().next().unwrap().unwrap().path();
        assert!(fs::read_to_string(&f).unwrap().contains("ended=session"));
        // 로그오프로 프로세스가 끝남: 잠금만 풀리고 표시는 남는다 (드롭 없이 흉내)
        let saved = fs::read(&f).unwrap();
        drop(m);
        fs::write(&f, saved).unwrap();
        let (m, u) = begin_at(&d, &[], 2);
        assert_eq!(u, None, "윈도우 종료·로그오프는 '갑자기 꺼짐'이 아니고, 그 실행의 임시 폴더 흔적으로도 알리지 않아요");
        drop(m);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn temp_trace_without_a_mark_becomes_the_same_single_notice() {
        let _g = lock();
        let d = tmp("trace");
        // 명령줄·예약 압축처럼 표시 없는 실행이 작업 도중 끝나 임시 폴더 흔적만 남음
        let (m, u) = begin_at(&d, &[], 3);
        let u = u.expect("임시 폴더 흔적도 알려야 해요");
        assert_eq!((u.exits, u.job.map(|j| j.kind)), (1, Some(TRACE_KIND.to_string())), "흔적 여러 개여도 알림은 하나");
        drop(m);
        // 충돌 보고서가 있으면 그쪽 안내가 있으니 겹치지 않음
        let (m, u) = begin_at(&d, &[("crash-1-77.txt".into(), 1)], 1);
        assert_eq!(u, None);
        drop(m);
        // 창이 작업 도중 죽어 표시와 임시 폴더 흔적이 둘 다 남으면: 표시 쪽(하던 작업 포함) 하나만
        fs::write(d.join(format!("{PREFIX}4243-1{EXT}")), "pid=4243\nstart=100\nkind=compress\narchive=/a/b.zip\ndest=\n").unwrap();
        let (m, u) = begin_at(&d, &[], 1);
        let u = u.unwrap();
        assert_eq!((u.exits, u.job.map(|j| j.kind)), (1, Some("compress".to_string())));
        drop(m);
        let _ = fs::remove_dir_all(&d);
    }
}
