//! 임시 폴더 관리.
//!

//! * 임시 파일은 **전용 폴더** 안의 `run-<pid>-<번호>` 하위 폴더에만 만든다.
//!   - 일반 모드: `%LOCALAPPDATA%\HamsooniZip\tmp`
//!   - 휴대용 모드: exe 옆에 `hamsooni-zip.portable` 파일이 있으면 `<exe 폴더>\tmp` (그 폴더가 FAT32 이고 시스템 임시 폴더는 아니면 시스템 임시 폴더)
//! * 실행(작업) 폴더에는 잠금 파일(.lock)을 열어 두고 OS 잠금을 건다.
//!   프로세스가 죽거나 강제 종료되면 OS 가 잠금을 풀어 주므로, 다음 시작 때 "잠금이 풀린 run-*" 만 찾아 지운다.
//! * [`TempRun`] 은 RAII: 드롭되면 폴더 전체를 지우고, 비어 있으면 전용 폴더(와 HamsooniZip 폴더)까지 지운다.
//! * 아무 작업도 안 하는 동안에는 디스크에 아무것도 만들지 않는다.
//! * 압축 파일 안의 파일을 '열기'로 꺼낸 임시 파일은 [`TempRun::watch`] 로 처음 크기·수정 시각을 적어 둔다.
//!   사용자가 고쳐 저장했으면 지우지 않는다: 앱은 먼저 물어보고, 그래도 지워질 상황(창 강제 종료 뒤 다음 시작, 드롭)에서는
//!   지우는 대신 '되살린 파일' 폴더로 옮기고 다음에 알려 준다.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

static COUNTER: AtomicU64 = AtomicU64::new(0);
/// 가장 최근 `cleanup_stale` 이 지운 실행 폴더 수 (안내 기록용). `take_last_stale_cleaned` 로 가져간다.
static LAST_STALE: AtomicUsize = AtomicUsize::new(0);

/// 가장 최근 `cleanup_stale` 이 지운 임시 파일의 크기(바이트). 앱이 만든 것만 센다
static LAST_STALE_BYTES: AtomicU64 = AtomicU64::new(0);

/// 시작 때 지운 남은 임시 폴더 수를 가져가고 0 으로 돌린다.
pub fn take_last_stale_cleaned() -> usize {
    LAST_STALE.swap(0, Ordering::Relaxed)
}

/// 시작 때 지운 남은 임시 파일의 크기(바이트)를 가져가고 0 으로 돌린다 (「약 2GB 정리했어요」 안내용).
pub fn take_last_stale_bytes() -> u64 {
    LAST_STALE_BYTES.swap(0, Ordering::Relaxed)
}

/// 파일 하나 또는 폴더 안 전체의 크기. 링크는 따라가지 않고 세지 않는다 (읽을 수 없는 곳은 0)
fn tree_bytes(p: &Path) -> u64 {
    let Ok(m) = fs::symlink_metadata(p) else { return 0 };
    if m.is_file() {
        return m.len();
    }
    if !m.is_dir() {
        return 0;
    }
    let Ok(rd) = fs::read_dir(p) else { return 0 };
    rd.flatten().map(|e| tree_bytes(&e.path())).sum()
}
const LOCK_NAME: &str = ".lock";
const RUN_PREFIX: &str = "run-";
/// 전용 폴더 밖(대상 폴더 옆)에 만든 임시 파일 기록 — 비정상 종료 뒤 다음 시작 때 지우려고
const OUTSIDE_LEDGER: &str = "outside.txt";
/// 분할 덮어쓰기 기록(대상 폴더의 `.hamsooni-split-txn-*.txt`) — 비정상 종료 뒤 다음 시작 때 마무리하려고
const TXN_LEDGER: &str = "split-txn.txt";
/// 지우지 못한(드라이브가 빠져 지웠는지 알 수 없는) 대상 옆 임시 파일 — 드라이브가 돌아오면 지우려고 전용 폴더에 남긴다
const PENDING_LEDGER: &str = "outside-pending.txt";
/// 남은 대상 옆 임시 파일을 지울 때: 이만큼 지난 것만 (아직 쓰는 중인 다른 실행의 파일을 건드리지 않게)
const STALE_AGE: Duration = Duration::from_secs(10 * 60);
/// 열기로 꺼낸 파일들의 처음 상태 (고쳤는지 알려고)
const EDITS: &str = ".edits";
/// 고친 임시 파일을 옮겨 두는 폴더 이름 (문서 폴더 아래)
pub const RESCUE_DIR_NAME: &str = "Hamsooni Zip recovered";

static RESCUED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// 지우지 않고 옮겨 둔(되살린) 파일들을 가져간다 (앱이 알림을 띄우려고)
pub fn take_rescued() -> Vec<PathBuf> {
    RESCUED.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

/// 열기로 꺼낸 파일 하나의 기록
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watched {
    /// 임시 폴더 안의 실제 파일
    pub file: PathBuf,
    /// 압축 파일 안의 경로
    pub entry: String,
    /// 원래 압축 파일
    pub archive: PathBuf,
    size: u64,
    mtime: u128,
}

impl Watched {
    /// 화면 시험용 (기준 값 없이 이름만)
    pub fn sample(file: PathBuf, entry: &str, archive: PathBuf) -> Watched {
        Watched { file, entry: entry.into(), archive, size: 0, mtime: 0 }
    }
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<String> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let b: Option<Vec<u8>> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect();
    String::from_utf8(b?).ok()
}

fn stat(p: &Path) -> Option<(u64, u128)> {
    let m = fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    Some((m.len(), t))
}

fn read_edits(run_dir: &Path) -> Vec<Watched> {
    let Ok(text) = fs::read_to_string(run_dir.join(EDITS)) else { return vec![] };
    let mut out: Vec<Watched> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 5 {
            continue;
        }
        let (Ok(size), Ok(mtime), Some(rel), Some(entry), Some(archive)) = (f[0].parse(), f[1].parse(), unhex(f[2]), unhex(f[3]), unhex(f[4])) else { continue };
        // 실행 폴더 밖을 가리키는 기록은 무시 (조작 방지)
        if rel.split(['/', '\\']).any(|c| c == ".." || c.is_empty()) || Path::new(&rel).is_absolute() {
            continue;
        }
        let w = Watched { file: run_dir.join(&rel), entry, archive: PathBuf::from(archive), size, mtime };
        // 같은 파일이 다시 적혔으면 (다시 넣은 뒤 새 기준) 나중 것만
        out.retain(|o| o.file != w.file);
        out.push(w);
    }
    out
}

fn changed_in(run_dir: &Path) -> Vec<Watched> {
    read_edits(run_dir).into_iter().filter(|w| stat(&w.file).is_some_and(|(sz, t)| sz != w.size || t != w.mtime)).collect()
}

/// 고친 임시 파일을 '되살린 파일' 폴더로 옮긴다. 하나라도 못 옮기면 false (그러면 실행 폴더를 지우지 않음)
fn rescue_changed(run_dir: &Path, rescue: &Path) -> bool {
    let changed = changed_in(run_dir);
    if changed.is_empty() {
        return true;
    }
    if fs::create_dir_all(rescue).is_err() {
        return false;
    }
    // 되살린 파일(암호가 풀린 상태)을 윈도우 검색이 색인하지 않게
    crate::platform::mark_not_content_indexed(rescue);
    let mut all_ok = true;
    for w in changed {
        let name = w.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        let mut dest = rescue.join(&name);
        let mut n = 2;
        while dest.exists() {
            let p = Path::new(&name);
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            dest = rescue.join(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        // 이름만 바꿔 옮기면 잠긴 임시 폴더의 권한을 그대로 들고 오므로, 옮긴 뒤 「되살린 파일」 폴더 권한으로 맞춘다
        let moved = if fs::rename(&w.file, &dest).is_ok() {
            crate::safemove::settle_moved(&dest, &w.file);
            true
        } else {
            crate::safemove::copy_settled(&w.file, &dest).is_ok() && { let _ = fs::remove_file(&w.file); true }
        };
        if moved {
            if let Ok(mut v) = RESCUED.lock() {
                v.push(dest);
            }
        } else {
            all_ok = false;
        }
    }
    all_ok
}

/// 실행 폴더의 기록에 적힌 '대상 옆 임시 파일'을 지운다. 우리 이름 모양(`.hamsooni-*.tmp`)만 지운다.
/// 지웠다고 확인하지 못한 것(드라이브가 빠짐 등)은 전용 폴더의 남은 목록에 옮겨 적고 수를 센다.
fn remove_outside(run_dir: &Path, pending: &Path, unconfirmed: &AtomicUsize) -> u64 {
    let Ok(text) = fs::read_to_string(run_dir.join(OUTSIDE_LEDGER)) else { return 0 };
    let mut left = Vec::new();
    let mut freed = 0u64;
    for line in text.lines() {
        let p = Path::new(line.trim_end());
        if ours(p) {
            let size = tree_bytes(p);
            if crate::safemove::remove_any(p).is_err() {
                left.push(p.to_path_buf());
            } else {
                freed += size;
            }
        }
    }
    if !left.is_empty() {
        unconfirmed.fetch_add(left.len(), Ordering::Relaxed);
        append_lines(pending, &left);
    }
    freed
}

/// 우리가 대상 옆에 만든 임시 파일 이름 모양인 절대 경로인가
fn ours(p: &Path) -> bool {
    p.is_absolute() && p.file_name().and_then(|n| n.to_str()).is_some_and(crate::safemove::is_sibling_temp_name)
}

fn append_lines(file: &Path, paths: &[PathBuf]) {
    use std::io::Write;
    if let Some(d) = file.parent() {
        let _ = fs::create_dir_all(d);
    }
    if let Ok(mut f) = File::options().create(true).append(true).open(file) {
        for p in paths {
            let _ = writeln!(f, "{}", p.display());
        }
        let _ = f.sync_data();
    }
}

/// 이름이 `.hamsooni-<pid>-<번호>.tmp` 이고, 그 pid 가 지금 돌고 있지 않으며, 충분히 오래된 우리 임시 파일인가
fn stale_sibling(p: &Path) -> bool {
    let Some(name) = p.file_name().and_then(|n| n.to_str()) else { return false };
    let Some(pid) = crate::safemove::sibling_temp_pid(name) else { return false };
    if pid == std::process::id() || crate::platform::process_alive(pid) {
        return false;
    }
    fs::symlink_metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age >= STALE_AGE)
}

/// 폴더 안에 남은 우리 임시 파일(다른 실행이 남긴 오래된 것)을 지운다. 이 이름 모양 말고는 건드리지 않는다. 지운 수
pub fn sweep_stale_siblings(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for ent in rd.flatten() {
        let p = ent.path();
        if stale_sibling(&p) && crate::safemove::remove_any(&p).is_ok() {
            n += 1;
        } else if crate::undo::clear_stale_hold(&p, STALE_AGE) {
            // 강제 종료로 남은 「되돌리기」 폴더 (예전엔 압축 파일 옆에 계속 남았음)
            n += 1;
        }
    }
    n
}

/// 앱 전용 폴더와 휴대용 여부.
/// 휴대용(포터블판만): exe 옆에 `hamsooni-zip.portable` 파일이 있으면 exe 폴더, 아니면 `%LOCALAPPDATA%\\HamsooniZip`.
pub fn app_dir() -> (PathBuf, bool) {
    #[cfg(not(feature = "store"))]
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("hamsooni-zip.portable").is_file() {
                return (dir.to_path_buf(), true);
            }
        }
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    (base.join("HamsooniZip"), false)
}

/// 설정·임시 폴더를 쓸 수 없는 이유
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPlaceReason {
    NotDir,
    NotWritable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPlaceIssue {
    pub path: PathBuf,
    pub reason: AppPlaceReason,
}

/// 지정한 폴더를 만들고 시험 파일을 썼다 지울 수 있는지
pub fn probe_path(dir: &Path) -> Option<AppPlaceIssue> {
    if dir.exists() && !dir.is_dir() {
        return Some(AppPlaceIssue { path: dir.to_path_buf(), reason: AppPlaceReason::NotDir });
    }
    if fs::create_dir_all(dir).is_err() {
        return Some(AppPlaceIssue { path: dir.to_path_buf(), reason: AppPlaceReason::NotWritable });
    }
    let marker = dir.join(".hz-write-test");
    let ok = fs::write(&marker, b"ok").and_then(|_| fs::remove_file(&marker)).is_ok();
    if ok {
        None
    } else {
        let _ = fs::remove_file(&marker);
        Some(AppPlaceIssue { path: dir.to_path_buf(), reason: AppPlaceReason::NotWritable })
    }
}

/// 앱 설정 폴더를 쓸 수 있는지. 쓸 수 있으면 None
pub fn probe_app_place() -> Option<AppPlaceIssue> {
    probe_path(&app_dir().0)
}


/// FAT32 휴대용: 한 파일 4GB 한도를 피해 시스템 임시 폴더를 씀
pub fn system_tmp_root() -> PathBuf {
    std::env::temp_dir().join("HamsooniZip").join("tmp")
}

/// 휴대용이고 exe 폴더가 FAT32 이며, 시스템 임시 폴더는 FAT32 가 아니면 시스템 임시 폴더
pub fn temp_dir_for(app: &Path, portable: bool) -> (PathBuf, Option<PathBuf>) {
    let on_app = app.join("tmp");
    if portable && crate::platform::is_fat32(app) {
        let sys = system_tmp_root();
        if !crate::platform::is_fat32(&sys) {
            return (sys, Some(std::env::temp_dir().join("HamsooniZip")));
        }
    }
    if portable {
        (on_app, None)
    } else {
        (on_app, Some(app.to_path_buf()))
    }
}

#[derive(Clone, Debug)]
pub struct TempRoot {
    root: PathBuf,
    /// 고친 임시 파일을 옮겨 둘 곳
    rescue: PathBuf,
    /// 비었을 때 같이 지울 상위 폴더 (예: %LOCALAPPDATA%\HamsooniZip)
    parent_to_prune: Option<PathBuf>,
    /// 이번 작업에서 지웠다고 확인하지 못한 대상 옆 임시 파일 수 (알림에서 「아무 파일도 남기지 않았어요」를 쓸지 정하려고)
    unconfirmed: std::sync::Arc<AtomicUsize>,
}

impl TempRoot {
    /// 테스트·특수 용도: 지정한 폴더를 전용 임시 폴더로 사용
    pub fn at(root: impl Into<PathBuf>) -> Self {
        let root: PathBuf = root.into();
        let rescue = root.parent().unwrap_or(&root).join("rescued");
        TempRoot { root, rescue, parent_to_prune: None, unconfirmed: Default::default() }
    }

    /// 실제 위치 결정 (휴대용 → LOCALAPPDATA → 시스템 임시 폴더 순)
    pub fn locate() -> Self {
        let (app, portable) = app_dir();
        // 되살린 파일은 '문서' 폴더에 (앱 폴더는 완전 제거 때 지워지므로)
        let rescue = crate::localfs::place_path(crate::localfs::Place::Documents).unwrap_or_else(|| app.clone()).join(RESCUE_DIR_NAME);
        let (root, parent_to_prune) = temp_dir_for(&app, portable);
        TempRoot { root, rescue, parent_to_prune, unconfirmed: Default::default() }
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    /// 고친 임시 파일을 옮겨 두는 폴더
    pub fn rescue_dir(&self) -> &Path {
        &self.rescue
    }

    /// 새 작업용 하위 폴더 + 잠금 파일. 반환값이 드롭되면 모두 삭제.
    pub fn new_run(&self) -> io::Result<TempRun> {
        let mut last_err = None;
        for _ in 0..3 {
            let name = format!(
                "{RUN_PREFIX}{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            let dir = self.root.join(name);
            match fs::create_dir_all(&dir).and_then(|_| {
                // 지금 사용자만 읽게 잠금. 인터넷에서 받은 표시는 이 폴더에 쓰는 쪽에서 붙임. 밖으로 보내지 않음.
                crate::platform::restrict_to_current_user(&self.root);
                crate::platform::restrict_to_current_user(&dir);
                // 미리 보기·편집용으로 잠깐 푼(암호 풀린) 파일을 윈도우 검색이 색인하지 않게
                crate::platform::mark_not_content_indexed(&self.root);
                crate::platform::mark_not_content_indexed(&dir);
                let lock = File::options()
                    .write(true)
                    .create_new(true)
                    .open(dir.join(LOCK_NAME))?;
                lock.try_lock().map_err(|e| match e {
                    fs::TryLockError::Error(e) => e,
                    fs::TryLockError::WouldBlock => io::Error::other("lock busy"),
                })?;
                Ok(lock)
            }) {
                Ok(lock) => {
                    return Ok(TempRun {
                        dir,
                        lock: Some(lock),
                        root: self.clone(),
                    })
                }
                Err(e) => {
                    let _ = fs::remove_dir_all(&dir);
                    last_err = Some(e); // 다른 인스턴스가 빈 root 를 지우는 경합일 수 있음 → 재시도
                }
            }
        }
        Err(last_err.unwrap_or_else(|| io::Error::other("temp dir")))
    }

    /// 시작할 때 호출: 이전 실행이 비정상 종료되며 남긴 run-* 폴더 정리.
    /// 아직 살아 있는 다른 인스턴스의 폴더(잠금 중)는 건드리지 않는다. 지운 개수 반환.
    pub fn cleanup_stale(&self) -> usize {
        let Ok(rd) = fs::read_dir(&self.root) else { return 0 };
        let mut removed = 0;
        let mut freed = 0u64;
        for ent in rd.flatten() {
            let name = ent.file_name();
            if !name.to_string_lossy().starts_with(RUN_PREFIX) {
                continue;
            }
            let dir = ent.path();
            if !dir.is_dir() {
                continue;
            }
            match File::options().write(true).open(dir.join(LOCK_NAME)) {
                Ok(lock) => {
                    // try_lock 이 안 되면 살아 있는 실행
                    if lock.try_lock().is_ok() {
                        drop(lock);
                        freed += remove_outside(&dir, &self.root.join(PENDING_LEDGER), &self.unconfirmed);
                        // 강제 종료 전에 사용자가 고친 파일은 지우지 않고 옮겨 둔다 (못 옮기면 폴더째 남김)
                        if !rescue_changed(&dir, &self.rescue) {
                            continue;
                        }
                        let size = tree_bytes(&dir);
                        if fs::remove_dir_all(&dir).is_ok() {
                            removed += 1;
                            freed += size;
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    // 잠금 파일이 없음: 막 만드는 중일 수 있으니 1분 지난 것만 삭제
                    let old = fs::metadata(&dir)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|d| d > Duration::from_secs(60));
                    let size = if old { tree_bytes(&dir) } else { 0 };
                    if old && fs::remove_dir_all(&dir).is_ok() {
                        removed += 1;
                        freed += size;
                    }
                }
                Err(_) => {}
            }
        }
        self.recover_split_txns();
        self.retry_pending();
        self.prune();
        LAST_STALE.store(removed, Ordering::Relaxed);
        LAST_STALE_BYTES.store(freed, Ordering::Relaxed);
        removed
    }

    /// 적혀 있는 분할 덮어쓰기 기록을 마무리한다 (죽은 실행만)
    pub fn recover_split_txns(&self) -> usize {
        let file = self.root.join(TXN_LEDGER);
        let Ok(text) = fs::read_to_string(&file) else { return 0 };
        let mut left = Vec::new();
        let mut n = 0;
        for line in text.lines() {
            let p = Path::new(line.trim_end());
            if p.file_name().and_then(|n| n.to_str()).is_some_and(crate::safemove::is_split_txn_name) {
                if crate::safemove::recover_split_txn(p) {
                    n += 1;
                    continue;
                }
                if p.exists() {
                    left.push(p.to_path_buf());
                }
            }
        }
        let _ = fs::remove_file(&file);
        if !left.is_empty() {
            append_lines(&file, &left);
        }
        n
    }

    /// 지우지 못하고 남겨 둔 대상 옆 임시 파일을 다시 지운다 (시작할 때·쉬는 동안 가끔·작업 전).
    /// 드라이브가 아직 없으면 목록에 남겨 두고, 돌아왔으면 그 파일과 같은 폴더의 오래된 우리 임시 파일을 지운다. 지운 수
    pub fn retry_pending(&self) -> usize {
        let file = self.root.join(PENDING_LEDGER);
        let Ok(text) = fs::read_to_string(&file) else { return 0 };
        let mut left = Vec::new();
        let mut removed = 0;
        let mut swept = std::collections::HashSet::new();
        for line in text.lines() {
            let p = Path::new(line.trim_end());
            if !ours(p) {
                continue;
            }
            if crate::safemove::remove_any(p).is_err() {
                left.push(p.to_path_buf());
                continue;
            }
            removed += 1;
            if let Some(d) = p.parent() {
                if swept.insert(d.to_path_buf()) {
                    removed += sweep_stale_siblings(d);
                }
            }
        }
        if left.is_empty() {
            let _ = fs::remove_file(&file);
            self.prune();
        } else if removed > 0 {
            let _ = fs::remove_file(&file);
            append_lines(&file, &left);
        }
        removed
    }

    /// 지웠다고 확인하지 못한 대상 옆 임시 파일 수를 가져가고 0 으로
    pub fn take_unconfirmed(&self) -> usize {
        self.unconfirmed.swap(0, Ordering::Relaxed)
    }

    /// 남겨 둔 대상 옆 임시 파일이 있는가
    pub fn has_pending(&self) -> bool {
        self.root.join(PENDING_LEDGER).is_file()
    }

    fn prune(&self) {
        // 비어 있을 때만 지워짐 (remove_dir 은 비어 있지 않으면 실패)
        let _ = fs::remove_dir(&self.root);
        if let Some(p) = &self.parent_to_prune {
            let _ = fs::remove_dir(p);
        }
    }
}

pub struct TempRun {
    dir: PathBuf,
    lock: Option<File>,
    root: TempRoot,
}

impl TempRun {
    pub fn path(&self) -> &Path {
        &self.dir
    }
    pub fn join(&self, p: impl AsRef<Path>) -> PathBuf {
        self.dir.join(p)
    }
    /// 임시 실행 폴더 안의 한 단계 이름만 이어 붙인다. `..`·절대 경로·하위 폴더는 거절.
    pub fn join_contained(&self, name: &str) -> std::io::Result<PathBuf> {
        use std::path::Component;
        let err = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "temp path");
        if name.is_empty() || name.contains('\\') || name.contains('/') || name.as_bytes().contains(&0) {
            return Err(err());
        }
        let p = Path::new(name);
        let mut comps = p.components();
        match comps.next() {
            Some(Component::Normal(s)) if comps.next().is_none() && !s.is_empty() => {
                let n = s.to_string_lossy();
                if crate::pathsafe::is_reserved(&n) {
                    return Err(err());
                }
            }
            _ => return Err(err()),
        }
        Ok(self.dir.join(name))
    }
    pub fn contains_file(&self, file: &Path) -> bool {
        let Ok(root) = std::fs::canonicalize(&self.dir) else { return false };
        let Ok(f) = std::fs::canonicalize(file) else { return false };
        f.starts_with(&root)
    }
    /// 전용 폴더 밖에 임시 파일을 만들었다고 기록 (드롭·다음 시작 때 아직 있으면 지움)
    /// '열기'로 꺼낸 파일의 지금 상태(크기·수정 시각)를 기준으로 적어 둔다. 나중에 달라졌으면 '고친 파일'.
    pub fn watch(&self, file: &Path, entry: &str, archive: &Path) {
        use std::io::Write;
        let Ok(rel) = file.strip_prefix(&self.dir) else { return };
        let Some((size, mtime)) = stat(file) else { return };
        let rel = rel.to_string_lossy();
        let arc = std::path::absolute(archive).unwrap_or_else(|_| archive.to_path_buf());
        if let Ok(mut f) = File::options().create(true).append(true).open(self.dir.join(EDITS)) {
            let _ = writeln!(f, "{size}\t{mtime}\t{}\t{}\t{}", hex(&rel), hex(entry), hex(&arc.to_string_lossy()));
            let _ = f.sync_data();
        }
    }

    /// 지켜보는 파일 중 고쳐진 것 (크기나 수정 시각이 달라짐)
    pub fn changed(&self) -> Vec<Watched> {
        changed_in(&self.dir)
    }

    /// 이 파일의 지금 상태를 새 기준으로 (압축에 다시 넣었거나 따로 저장한 뒤)
    pub fn accept(&self, w: &Watched) {
        self.watch(&w.file, &w.entry, &w.archive);
    }

    /// 고친 내용을 버리기로 함: 기록을 지워 드롭될 때 그냥 지워지게
    pub fn forget_edits(&self) {
        let _ = fs::remove_file(self.dir.join(EDITS));
    }

    pub fn note_outside(&self, p: &Path) {
        use std::io::Write;
        let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        if let Ok(mut f) = File::options().create(true).append(true).open(self.dir.join(OUTSIDE_LEDGER)) {
            let _ = writeln!(f, "{}", abs.display());
            let _ = f.sync_data();
        }
    }

    /// 분할 덮어쓰기 기록 파일 위치 (다음 시작 때 마무리하려고)
    pub fn note_split_txn(&self, p: &Path) {
        let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        append_lines(&self.root.root.join(TXN_LEDGER), &[abs]);
    }

    /// 이 기록은 이미 끝났으니 장부에서 뺀다 (성공·작업 안 실패 모두, 비정상 종료 장부는 남김)
    pub fn forget_split_txn(&self, p: &Path) {
        let file = self.root.root.join(TXN_LEDGER);
        let Ok(text) = fs::read_to_string(&file) else { return };
        let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let left: Vec<&str> = text.lines().filter(|l| {
            let q = Path::new(l.trim_end());
            q != Path::new(p) && q != abs.as_path()
        }).collect();
        if left.is_empty() {
            let _ = fs::remove_file(&file);
        } else {
            let _ = fs::write(&file, left.join("\n") + "\n");
        }
    }
}

impl Drop for TempRun {
    fn drop(&mut self) {
        remove_outside(&self.dir, &self.root.root.join(PENDING_LEDGER), &self.root.unconfirmed);
        // 안전망: 묻지 못하고 지워지는 경우에도 고친 파일은 옮겨 둔다. 못 옮기면 폴더를 남겨 다음 시작 때 다시 시도
        if !rescue_changed(&self.dir, &self.root.rescue) {
            drop(self.lock.take());
            return;
        }
        drop(self.lock.take());
        let _ = fs::remove_dir_all(&self.dir);
        self.root.prune();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("hz-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn portable_on_fat32_uses_system_temp() {
        let app = scratch("fat32-portable");
        std::fs::create_dir_all(&app).unwrap();
        // 시스템 임시 폴더는 표시하지 않음
        let _guard = Fat32PathGuard::set(&app);
        let (root, prune) = temp_dir_for(&app, true);
        assert_eq!(root, system_tmp_root(), "{root:?}");
        assert_eq!(prune, Some(std::env::temp_dir().join("HamsooniZip")));
        // 설치된 판은 앱 폴더 유지
        let (root, prune) = temp_dir_for(&app, false);
        assert_eq!(root, app.join("tmp"));
        assert_eq!(prune, Some(app.clone()));
        let _ = fs::remove_dir_all(&app);
    }

    static FAT32_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());
    struct Fat32PathGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
        prev_path: Option<std::ffi::OsString>,
        prev_all: Option<std::ffi::OsString>,
    }
    impl Fat32PathGuard {
        fn set(p: &Path) -> Self {
            let _lock = FAT32_ENV.lock().unwrap_or_else(|e| e.into_inner());
            let prev_path = std::env::var_os("HZ_FAKE_FAT32_PATH");
            let prev_all = std::env::var_os("HZ_FAKE_FAT32");
            std::env::remove_var("HZ_FAKE_FAT32");
            std::env::set_var("HZ_FAKE_FAT32_PATH", p);
            Fat32PathGuard { _lock, prev_path, prev_all }
        }
    }
    impl Drop for Fat32PathGuard {
        fn drop(&mut self) {
            match &self.prev_path {
                Some(v) => std::env::set_var("HZ_FAKE_FAT32_PATH", v),
                None => std::env::remove_var("HZ_FAKE_FAT32_PATH"),
            }
            match &self.prev_all {
                Some(v) => std::env::set_var("HZ_FAKE_FAT32", v),
                None => std::env::remove_var("HZ_FAKE_FAT32"),
            }
        }
    }

    #[test]
    fn run_is_removed_on_drop_and_root_pruned() {
        let base = scratch("drop");
        let root = TempRoot::at(base.join("tmp"));
        {
            let run = root.new_run().unwrap();
            fs::write(run.join("x.bin"), b"hi").unwrap();
            assert!(run.path().is_dir());
        }
        assert!(!base.join("tmp").exists(), "전용 폴더까지 지워져야 함");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn run_dir_is_user_only_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let base = scratch("acl");
        let root = TempRoot::at(base.join("tmp"));
        let run = root.new_run().unwrap();
        let mode = fs::metadata(run.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "임시 폴더는 지금 사용자만 읽게 잠근다");
        drop(run);
        let _ = fs::remove_dir_all(&base);
    }

    /// 되살린 파일(잠긴 임시 폴더에서 옮김)은 「되살린 파일」 폴더 권한·색인 속성으로 맞춤
    #[test]
    fn acl_rescued_files_fit_the_rescue_folder() {
        let base = scratch("acl-rescue");
        let root = TempRoot::at(base.join("tmp"));
        let arc = base.join("a.zip");
        let _ = take_rescued();
        crate::platform::LOOK_LOG.with(|l| l.borrow_mut().clear());
        {
            let run = root.new_run().unwrap();
            let f = run.join("open").join("memo.txt");
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, b"v1").unwrap();
            run.watch(&f, "docs/memo.txt", &arc);
            fs::write(&f, b"v2 edited").unwrap();
        }
        let calls = crate::platform::LOOK_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()));
        assert_eq!(calls, vec![("fit", root.rescue_dir().join("memo.txt"))]);
        let _ = take_rescued();
        let _ = fs::remove_dir_all(&base);
    }

    /// 번: 열기로 꺼낸 파일을 고쳤으면 드롭·다음 시작 정리 때 지우지 않고 옮겨 둔다
    #[test]
    fn edited_preview_files_are_rescued_not_deleted() {
        let base = scratch("edits");
        let root = TempRoot::at(base.join("tmp"));
        let arc = base.join("a.zip");
        // (1) 고치지 않은 파일은 그대로 지워짐
        {
            let run = root.new_run().unwrap();
            let f = run.join("open").join("memo.txt");
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, b"v1").unwrap();
            run.watch(&f, "docs/memo.txt", &arc);
            assert!(run.changed().is_empty());
        }
        assert!(!root.rescue_dir().exists());
        // (2) 고친 파일은 드롭돼도 '되살린 파일' 폴더로
        let _ = take_rescued();
        {
            let run = root.new_run().unwrap();
            let f = run.join("open").join("memo.txt");
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, b"v1").unwrap();
            run.watch(&f, "docs/memo.txt", &arc);
            fs::write(&f, b"v2 edited").unwrap();
            let ch = run.changed();
            assert_eq!(ch.len(), 1);
            assert_eq!(ch[0].entry, "docs/memo.txt");
            assert_eq!(ch[0].archive, std::path::absolute(&arc).unwrap());
        }
        assert_eq!(fs::read(root.rescue_dir().join("memo.txt")).unwrap(), b"v2 edited");
        assert_eq!(take_rescued(), vec![root.rescue_dir().join("memo.txt")]);
        // (3) 다시 넣은 뒤(accept)·버리기(forget)는 지워짐
        {
            let run = root.new_run().unwrap();
            let f = run.join("open").join("b.txt");
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, b"1").unwrap();
            run.watch(&f, "b.txt", &arc);
            fs::write(&f, b"22").unwrap();
            let ch = run.changed();
            run.accept(&ch[0]);
            assert!(run.changed().is_empty());
            fs::write(&f, b"333").unwrap();
            run.forget_edits();
        }
        assert!(!root.rescue_dir().join("b.txt").exists());
        // (4) 강제 종료 흉내: 잠금이 풀린 실행 폴더에 고친 파일 → 다음 시작 정리가 옮겨 둠
        let dead = base.join("tmp").join("run-99999-2-2");
        fs::create_dir_all(dead.join("open")).unwrap();
        fs::write(dead.join(LOCK_NAME), b"").unwrap();
        fs::write(dead.join("open").join("memo.txt"), b"orig").unwrap();
        let (sz, t) = stat(&dead.join("open").join("memo.txt")).unwrap();
        fs::write(dead.join(EDITS), format!("{sz}\t{}\t{}\t{}\t{}\n", t + 1, hex("open/memo.txt"), hex("memo.txt"), hex("x.zip"))).unwrap();
        // 기록 밖을 가리키는 조작된 줄은 무시
        fs::write(dead.join(EDITS), format!("{}1\t1\t{}\t{}\t{}\n", fs::read_to_string(dead.join(EDITS)).unwrap(), hex("../../evil"), hex("e"), hex("x.zip"))).unwrap();
        assert_eq!(root.cleanup_stale(), 1);
        assert!(!dead.exists());
        assert_eq!(fs::read(root.rescue_dir().join("memo (2).txt")).unwrap(), b"orig");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn stale_cleanup_removes_dead_but_keeps_live() {
        let base = scratch("stale");
        let root = TempRoot::at(base.join("tmp"));
        let live = root.new_run().unwrap();
        // 죽은 실행 흉내: 잠금 파일은 있으나 잠금이 풀려 있음
        let dead = base.join("tmp").join("run-99999-1-1");
        fs::create_dir_all(dead.join("out")).unwrap();
        fs::write(dead.join(LOCK_NAME), b"").unwrap();
        fs::write(dead.join("out").join("junk"), b"junk").unwrap();
        assert_eq!(root.cleanup_stale(), 1);
        assert!(!dead.exists());
        assert!(live.path().exists(), "살아 있는 실행은 보존");
        drop(live);
        assert!(!base.join("tmp").exists());
        let _ = fs::remove_dir_all(&base);
    }

    /// 저장 드라이브가 빠진 흉내: 대상 옆 임시 파일이 든 폴더가 사라지면 「지웠다」고 하지 않고(수를 셈),
    /// 남은 목록에 적어 두었다가 폴더가 돌아오면 지운다. 우리 이름 모양 말고는 건드리지 않는다
    #[test]
    fn outside_temp_on_vanished_drive_is_counted_and_removed_on_return() {
        let base = scratch("vanish");
        let root = TempRoot::at(base.join("tmp"));
        let usb = base.join("usb");
        let away = base.join("usb-away");
        fs::create_dir_all(&usb).unwrap();
        fs::write(usb.join("keep.txt"), b"user").unwrap();
        root.take_unconfirmed();
        {
            let run = root.new_run().unwrap();
            let (p, f) = crate::safemove::create_sibling_file(&usb, Some(&run)).unwrap();
            drop(f);
            assert!(p.exists());
            fs::rename(&usb, &away).unwrap();
        }
        assert_eq!(root.take_unconfirmed(), 1, "드라이브가 없으면 지웠다고 할 수 없음");
        assert!(root.has_pending());
        assert_eq!(root.retry_pending(), 0, "아직 없으면 목록에 그대로");
        assert!(root.has_pending());
        fs::rename(&away, &usb).unwrap();
        assert_eq!(root.retry_pending(), 1);
        assert!(!root.has_pending());
        let left: Vec<String> = fs::read_dir(&usb).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec!["keep.txt".to_string()]);
        let _ = fs::remove_dir_all(&base);
    }

    /// 드라이브가 그대로면 지웠다고 확인되어 수를 세지 않는다
    #[test]
    fn outside_temp_removed_normally_is_confirmed() {
        let base = scratch("confirmed");
        let root = TempRoot::at(base.join("tmp"));
        let dir = base.join("dest");
        fs::create_dir_all(&dir).unwrap();
        root.take_unconfirmed();
        {
            let run = root.new_run().unwrap();
            let (_p, f) = crate::safemove::create_sibling_file(&dir, Some(&run)).unwrap();
            drop(f);
        }
        assert_eq!(root.take_unconfirmed(), 0);
        assert!(!root.has_pending());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&base);
    }

    /// 남은 우리 임시 파일 정리: 죽은 실행의 오래된 `.hamsooni-<pid>-<n>.tmp` 만. 살아 있는 실행·새 파일·다른 이름은 그대로
    #[test]
    fn sweep_removes_only_old_temps_of_dead_processes() {
        let base = scratch("sweep");
        fs::create_dir_all(&base).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        let dead = base.join(".hamsooni-2147483600-3.tmp");
        let mine = base.join(format!(".hamsooni-{}-3.tmp", std::process::id()));
        let fresh = base.join(".hamsooni-2147483601-1.tmp");
        let other = base.join("report.tmp");
        let lookalike = base.join(".hamsooni-abc.tmp");
        for p in [&dead, &mine, &fresh, &other, &lookalike] {
            fs::write(p, b"x").unwrap();
        }
        for p in [&dead, &mine, &other, &lookalike] {
            File::options().write(true).open(p).unwrap().set_modified(old).unwrap();
        }
        assert_eq!(sweep_stale_siblings(&base), 1);
        assert!(!dead.exists());
        for p in [&mine, &fresh, &other, &lookalike] {
            assert!(p.exists(), "{p:?} 는 남아야 함");
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn probe_rejects_a_file_and_a_path_under_a_file() {
        let base = std::env::temp_dir().join(format!("hz-probe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let as_file = base.join("not-a-dir");
        fs::write(&as_file, b"x").unwrap();
        let issue = probe_path(&as_file).unwrap();
        assert_eq!(issue.reason, AppPlaceReason::NotDir);
        assert_eq!(issue.path, as_file);

        let blocked = as_file.join("child");
        let issue = probe_path(&blocked).unwrap();
        assert_eq!(issue.reason, AppPlaceReason::NotWritable);

        let ok = base.join("ok");
        assert_eq!(probe_path(&ok), None);
        assert!(ok.is_dir());
        let _ = fs::remove_dir_all(&base);
    }

}
