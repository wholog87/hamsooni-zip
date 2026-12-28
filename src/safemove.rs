//! 결과를 사용자 폴더에 놓는 마지막 단계 — **남의 파일을 망가뜨리지 않기** 위한 규칙.
//!

//! * [`place_unique`]: 절대 덮어쓰지 않는다. 이름이 이미 있으면(작업하는 동안 다른 프로그램·다른 햄순이가
//!   같은 이름을 만들었더라도) `이름 (2)` 처럼 비어 있는 이름을 다시 고른다. 이름 바꾸기는 '없을 때만'
//!   (Windows `MoveFileExW` 덮어쓰기 없음, Linux `renameat2(RENAME_NOREPLACE)`) 이라 검사와 놓기 사이 틈도 없다.
//! * [`move_replace`]: 사용자가 저장 창에서 덮어쓰기를 확인했거나 압축 파일 자체를 고칠 때만.
//!   같은 드라이브면 이름 바꾸기 한 번(원자적), 다른 드라이브면 **대상 옆 임시 이름에 다 복사한 뒤** 바꾼다.
//!   그래서 도중에 강제 종료·전원 꺼짐·디스크 가득 참이 와도 원래 파일은 그대로이고, 최종 이름에 반쪽 파일이 남지 않는다.
//! * 대상 옆 임시 이름은 `.hamsooni-<pid>-<번호>.tmp` 이고 실행 폴더의 기록(`outside.txt`)에 적어 둔다.
//!   프로세스가 죽어도 다음 시작 때 [`crate::tempdir::TempRoot::cleanup_stale`] 이 지운다.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::model::Control;
use crate::tempdir::TempRun;

static SEQ: AtomicU64 = AtomicU64::new(0);
const PREFIX: &str = ".hamsooni-";
const SUFFIX: &str = ".tmp";

/// 우리가 대상 폴더 옆에 만드는 임시 이름인가 (정리할 때 이 모양만 지운다)
pub fn is_sibling_temp_name(name: &str) -> bool {
    name.starts_with(PREFIX) && name.ends_with(SUFFIX) && name.len() > PREFIX.len() + SUFFIX.len()
}

/// `.hamsooni-<pid>-<번호>.tmp` 에서 pid (이 모양이 아니면 None)
pub fn sibling_temp_pid(name: &str) -> Option<u32> {
    let mid = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let (pid, seq) = mid.split_once('-')?;
    if seq.is_empty() || !seq.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    pid.parse().ok()
}

/// 새 임시 이름 (아직 만들지 않음)
pub fn sibling_temp_path(dir: &Path) -> PathBuf {
    dir.join(format!("{PREFIX}{}-{}{SUFFIX}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)))
}

/// 대상 옆에 임시 파일을 **새로** 만든다 (같은 이름이 있으면 다른 번호, 절대 덮어쓰지 않음). 실행 기록에 적는다.
pub fn create_sibling_file(dir: &Path, run: Option<&TempRun>) -> io::Result<(PathBuf, File)> {
    sweep_once(dir);
    for _ in 0..1000 {
        let p = sibling_temp_path(dir);
        match File::options().read(true).write(true).create_new(true).open(&p) {
            Ok(f) => {
                if let Some(r) = run {
                    r.note_outside(&p);
                }
                return Ok((p, f));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("temp name"))
}

/// 이 폴더에 처음 쓸 때 한 번: 전에 빠진 드라이브 등으로 남은 우리 임시 파일(다른 실행의 오래된 것)을 지운다
fn sweep_once(dir: &Path) {
    static SEEN: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let first = SEEN.lock().map(|mut v| {
        let new = !v.iter().any(|d| d == dir);
        if new {
            v.push(dir.to_path_buf());
        }
        new
    });
    if first.unwrap_or(false) {
        recover_split_txns_in(dir);
        crate::tempdir::sweep_stale_siblings(dir);
    }
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// 지운다. 이미 없으면 Ok — 단, 들어 있던 폴더도 안 보이면(드라이브가 빠짐 등) 정말 없는지 알 수 없으므로 Err
pub(crate) fn remove_any(p: &Path) -> io::Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p),
        Ok(_) => fs::remove_file(p),
        Err(e) if e.kind() == io::ErrorKind::NotFound && p.parent().is_none_or(|d| fs::metadata(d).is_ok()) => Ok(()),
        Err(e) => Err(e),
    }
}

/// 윈도우에서 긴 경로(260자 넘음)와 유니코드 이름을 열 수 있게 절대 경로에 `\\?\` 를 붙인다.
/// 이미 붙어 있으면 그대로. 리눅스에서는 받은 경로 그대로.
pub fn prep_fs(path: &Path) -> io::Result<PathBuf> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let abs = std::path::absolute(path)?;
        let mut v: Vec<u16> = abs.as_os_str().encode_wide().collect();
        let starts = |pre: &str| v.len() >= pre.len() && v.iter().zip(pre.encode_utf16()).all(|(a, b)| *a == b);
        if starts(r"\\?\") || starts(r"\\.\") {
        } else if starts(r"\\") {
            let mut n: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
            n.extend_from_slice(&v[2..]);
            v = n;
        } else {
            let mut n: Vec<u16> = r"\\?\".encode_utf16().collect();
            n.extend_from_slice(&v);
            v = n;
        }
        Ok(PathBuf::from(std::ffi::OsString::from_wide(&v)))
    }
    #[cfg(not(windows))]
    {
        Ok(path.to_path_buf())
    }
}

/// 잠깐 잡힌 파일 다시 시도
pub fn retry_busy<T>(f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    retry_when(|e| cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)), f)
}

fn retry_when<T>(busy: impl Fn(&io::Error) -> bool, mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for ms in [50u64, 100, 150, 250, 350, 450, 650] {
        match f() {
            Err(e) if busy(&e) => std::thread::sleep(std::time::Duration::from_millis(ms)),
            r => return r,
        }
    }
    f()
}

/// `to` 가 없을 때만 이름 바꾸기. 있으면 `AlreadyExists` (원래 것은 손대지 않음).
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
        fn wide(p: &Path) -> io::Result<Vec<u16>> {
            use std::os::windows::ffi::OsStrExt;
            let mut v: Vec<u16> = prep_fs(p)?.as_os_str().encode_wide().collect();
            v.push(0);
            Ok(v)
        }
        let (f, t) = (wide(from)?, wide(to)?);
        // SAFETY: 두 버퍼 모두 NUL 로 끝나고 호출 동안 살아 있다. WRITE_THROUGH, 덮어쓰기 없음, 다른 드라이브로 복사 안 함
        let ok = unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), MOVEFILE_WRITE_THROUGH) };
        if ok != 0 {
            sync_parent(to);
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::AlreadyExists && exists(to) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, e));
        }
        Err(e)
    }
    #[cfg(target_os = "linux")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let f = CString::new(from.as_os_str().as_bytes()).map_err(io::Error::other)?;
        let t = CString::new(to.as_os_str().as_bytes()).map_err(io::Error::other)?;
        // SAFETY: NUL 로 끝나는 C 문자열, 동기 호출
        let r = unsafe { libc::renameat2(libc::AT_FDCWD, f.as_ptr(), libc::AT_FDCWD, t.as_ptr(), libc::RENAME_NOREPLACE) };
        if r == 0 {
            sync_parent(to);
            return Ok(());
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            // 파일 시스템이 지원하지 않음 → 검사 후 바꾸기 (개발용 Linux 에서만)
            Some(libc::EINVAL) | Some(libc::ENOSYS) => {
                if exists(to) {
                    return Err(io::Error::from(io::ErrorKind::AlreadyExists));
                }
                fs::rename(from, to)?;
                sync_parent(to);
                Ok(())
            }
            _ => Err(e),
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        if exists(to) {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        fs::rename(from, to)?;
        sync_parent(to);
        Ok(())
    }
}

/// 합쳐 풀기 덮어쓰기: 옛 파일을 잠깐 치워 두는 이름 (BUG-5). 같은 폴더 안이라 같은 드라이브이고,
/// 이름 바꾸기 한 번이라 내용이 복사되지 않는다. 다른 실행이 남은 우리 임시 파일을 치울 때 지우는 이름 모양
/// (`.hamsooni-<pid>-<번호>.tmp`, `.hamsooni-park-…`)과는 다르게 두어, 강제 종료로 남아도 옛 파일이 지워지지 않게 한다.
pub fn is_merge_hold_name(name: &str) -> bool {
    name.starts_with(MERGE_HOLD_PREFIX)
}

const MERGE_HOLD_PREFIX: &str = ".hamsooni-mergehold-";

/// 옛 파일 `here` 를 같은 폴더의 치워 둔 이름으로 옮긴다 (없을 때만, 덮어쓰지 않음). 치워 둔 경로를 돌려준다.
/// 다른 프로그램이 잠근 파일이면 윈도우에서 이름 바꾸기가 실패하고 파일은 그대로 있다.
pub fn hold_aside(here: &Path) -> io::Result<PathBuf> {
    let dir = here.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    for _ in 0..1000 {
        let p = dir.join(format!("{MERGE_HOLD_PREFIX}{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        match rename_noreplace(here, &p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("hold name"))
}

/// 치워 둔 옛 파일을 원래 자리로 되돌린다. 그 사이 원래 자리에 누가 파일을 만들었으면 덮어쓰지 않고 치워 둔 채로 둔다.
pub fn restore_held(held: &Path, original: &Path) -> io::Result<()> {
    rename_noreplace(held, original)
}

/// `from`(파일 또는 폴더)을 `dir` 안 새 임시 이름으로 복사. 만든 경로를 돌려준다. 실패하면 반쪽 복사본을 지운다.
fn copy_to_sibling(from: &Path, dir: &Path, run: Option<&TempRun>) -> io::Result<PathBuf> {
    let md = fs::symlink_metadata(from)?;
    let p = if md.is_dir() {
        let mut made = None;
        for _ in 0..1000 {
            let p = sibling_temp_path(dir);
            match fs::create_dir(&p) {
                Ok(()) => {
                    made = Some(p);
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        let p = made.ok_or_else(|| io::Error::other("temp name"))?;
        if let Some(r) = run {
            r.note_outside(&p);
        }
        let mut res = Ok(());
        for ent in fs::read_dir(from)? {
            let ent = ent?;
            res = copy_recursive(&ent.path(), &p.join(ent.file_name()));
            if res.is_err() {
                break;
            }
        }
        if let Err(e) = res {
            let _ = fs::remove_dir_all(&p);
            return Err(e);
        }
        p
    } else {
        // FAT32 한 파일 한도
        if md.len() > crate::platform::FAT32_MAX_FILE && crate::platform::is_fat32(dir) {
            return Err(io::Error::from(io::ErrorKind::FileTooLarge));
        }
        // 이름을 먼저 '새로 만들기'로 확보한 뒤 그 (우리) 파일 위에 복사 → 시각·속성도 함께 복사됨
        let (p, f) = create_sibling_file(dir, run)?;
        drop(f);
        if let Err(e) = copy_file(from, &p).and_then(|n| failpoint_after_copy(&p, n)).and_then(|_| sync_file_and_credit(&p)) {
            let _ = fs::remove_file(&p);
            return Err(e);
        }
        p
    };
    Ok(p)
}

thread_local! {
    /// 이 작업 스레드에서 다른 드라이브로 옮겨 쓸 때 진행을 알릴 곳 (`with_save_progress`)
    static SAVE_PROGRESS: std::cell::RefCell<Option<Control>> = const { std::cell::RefCell::new(None) };
}

/// `f` 안에서 다른 드라이브로 복사해 옮기면 「저장 위치로 옮기기」 단계로 바꾸고 실제로 디스크에 내려 쓴 만큼 진행을 알린다
pub fn with_save_progress<R>(ctl: &Control, f: impl FnOnce() -> R) -> R {
    SAVE_PROGRESS.with(|c| *c.borrow_mut() = Some(ctl.clone()));
    let r = f();
    SAVE_PROGRESS.with(|c| *c.borrow_mut() = None);
    r
}

/// 복사하는 동안 이만큼 쓸 때마다 디스크에 내려 쓴다 (USB 처럼 느린 곳에서 진행이 실제로 쓴 양을 따라가게)
const SYNC_EVERY: u64 = 32 << 20;

/// 내려 쓰기(fsync) 동안 막대가 끝나 보이지 않게, 파일 크기의 일부를 분모에 남겨 둔다
pub(crate) fn flush_reserve(len: u64) -> u64 {
    if len == 0 {
        1
    } else {
        (len / 32).clamp(len.min(256 * 1024), 16 << 20)
    }
}

fn dest_removable(to: &Path) -> bool {
    to.parent().is_some_and(crate::platform::is_removable_path)
}

/// 저장 위치 옮기기 단계를 시작하거나, 이미 그 단계면 이번 파일(또는 폴더) 크기만 분모에 더함
fn begin_or_extend_save(ctl: &Control, data: u64, to: &Path) {
    let flush = flush_reserve(data);
    if ctl.phase() != crate::model::PHASE_SAVE {
        ctl.begin_phase(crate::model::PHASE_SAVE);
        ctl.set_total(data.saturating_add(flush).max(1));
    } else {
        ctl.add_total(data.saturating_add(flush));
    }
    if dest_removable(to) {
        ctl.removable.store(true, Ordering::Relaxed);
    }
}

fn tree_bytes(from: &Path) -> io::Result<u64> {
    let md = fs::symlink_metadata(from)?;
    if md.is_file() {
        return Ok(md.len());
    }
    if !md.is_dir() {
        return Ok(0);
    }
    let mut n = 0u64;
    for ent in fs::read_dir(from)? {
        n = n.saturating_add(tree_bytes(&ent?.path())?);
    }
    Ok(n)
}

/// 파일 복사 (시각·읽기 전용 속성도). 진행을 알릴 곳이 있으면 쓴 만큼 바로 알리고, 내려 쓰기 몫은 그 뒤에 더한다. 취소되면 멈춘다
fn copy_file(from: &Path, to: &Path) -> io::Result<u64> {
    copy_file_accounted(from, to, true)
}

fn copy_file_accounted(from: &Path, to: &Path, account: bool) -> io::Result<u64> {
    let Some(ctl) = SAVE_PROGRESS.with(|c| c.borrow().clone()) else {
        return fs::copy(from, to);
    };
    let md = fs::metadata(from)?;
    let flush = if account { flush_reserve(md.len()) } else { 0 };
    if account {
        begin_or_extend_save(&ctl, md.len(), to);
    }
    // 앞 파일이 실패해 남은 내려 쓰기 몫이 이번 파일에 섞이지 않게 먼저 비움
    PENDING_FLUSH.with(|c| c.set(0));
    let mut src = File::open(from)?;
    let mut dst = File::options().write(true).create(true).truncate(true).open(to)?;
    let mut buf = vec![0u8; 1 << 20];
    let (mut n, mut since_sync) = (0u64, 0u64);
    loop {
        if ctl.is_cancelled() {
            return Err(crate::error::io_cancelled());
        }
        let k = io::Read::read(&mut src, &mut buf)?;
        if k == 0 {
            break;
        }
        io::Write::write_all(&mut dst, &buf[..k])?;
        throttle_for_test(k);
        n += k as u64;
        since_sync += k as u64;
        ctl.add_done(k as u64);
        if since_sync >= SYNC_EVERY {
            dst.sync_data()?;
            since_sync = 0;
        }
    }
    if flush > 0 {
        ctl.set_step(crate::model::Step::Flush);
    }
    dst.sync_all()?;
    dst.set_modified(md.modified()?)?;
    drop(dst);
    // 내려 쓰기 몫은 부른 쪽이 마지막 내려 쓰기(sync_file_and_credit)를 마친 뒤에 채움 — 그 전에 막대가 가득 차 보이지 않게
    PENDING_FLUSH.with(|c| c.set(flush));
    if md.permissions().readonly() {
        fs::set_permissions(to, md.permissions())?;
    }
    Ok(n)
}

#[cfg(test)]
thread_local! {
    /// 시험용: 마지막 내려 쓰기(sync_file)가 느린 저장 위치 흉내 (ms)
    static SYNC_DELAY_MS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
fn slow_sync_for_test() {
    let ms = SYNC_DELAY_MS.with(|c| c.get());
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}
#[cfg(not(test))]
#[inline(always)]
fn slow_sync_for_test() {}

#[cfg(test)]
thread_local! {
    /// 시험용: 느린 저장 위치 흉내 (1MB 쓸 때마다 이만큼 쉼, ms)
    static THROTTLE_MS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
fn throttle_for_test(k: usize) {
    let ms = THROTTLE_MS.with(|c| c.get());
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms * k as u64 / (1 << 20) as u64));
    }
}
#[cfg(not(test))]
#[inline(always)]
fn throttle_for_test(_k: usize) {}

thread_local! {
    /// `copy_file_accounted` 가 남겨 둔 내려 쓰기 몫 (마지막 내려 쓰기가 끝나야 진행에 더함)
    static PENDING_FLUSH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// 복사한 파일을 마지막으로 내려 쓴 뒤에야 남겨 둔 내려 쓰기 몫을 진행에 더한다 (실패하면 더하지 않음)
fn sync_file_and_credit(p: &Path) -> io::Result<()> {
    let flush = PENDING_FLUSH.with(|c| c.replace(0));
    sync_file(p)?;
    if flush > 0 {
        if let Some(ctl) = SAVE_PROGRESS.with(|c| c.borrow().clone()) {
            ctl.add_done(flush);
        }
    }
    Ok(())
}

/// 다 쓴 파일을 디스크에 확실히 내려 둔다 (이름 바꾸기·검사·옛 파일 지우기 전에 부름)
/// 다른 프로그램(백신 등)이 잠깐 잡고 있어 열 수 없을 때(윈도우 오류 32·33)는 건너뛴다
pub fn sync_file(p: &Path) -> io::Result<()> {
    slow_sync_for_test();
    match File::options().write(true).open(p) {
        Ok(f) => f.sync_all(),
        Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) && cfg!(windows) => Ok(()),
        Err(e) => Err(e),
    }
}

/// 폴더의 이름 바꿈 기록을 디스크에 반영한다. 이미 이름이 바뀐 뒤에는 실패해도 호출 쪽에서 무시한다.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FlushFileBuffers, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            OPEN_EXISTING,
        };
        let mut w: Vec<u16> = prep_fs(dir)?.as_os_str().encode_wide().collect();
        w.push(0);
        // SAFETY: 경로는 NUL 로 끝나고, 연 핸들만 Flush 하고 닫는다
        unsafe {
            let h = CreateFileW(
                w.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            );
            if h == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let ok = FlushFileBuffers(h);
            let e = io::Error::last_os_error();
            CloseHandle(h);
            if ok == 0 { Err(e) } else { Ok(()) }
        }
    }
    #[cfg(not(windows))]
    {
        File::open(dir)?.sync_all()
    }
}

fn sync_parent(path: &Path) {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let _ = sync_dir(dir);
}

fn copy_recursive(from: &Path, to: &Path) -> io::Result<()> {
    copy_tree(from, to, true)
}

fn copy_tree(from: &Path, to: &Path, top: bool) -> io::Result<()> {
    let md = fs::symlink_metadata(from)?;
    if md.is_dir() {
        let (ctl, reserve) = if top {
            let ctl = SAVE_PROGRESS.with(|c| c.borrow().clone());
            let bytes = if ctl.is_some() { tree_bytes(from)? } else { 0 };
            if let Some(c) = ctl.as_ref() {
                begin_or_extend_save(c, bytes, to);
            }
            (ctl, flush_reserve(bytes))
        } else {
            (None, 0)
        };
        fs::create_dir(to)?;
        for ent in fs::read_dir(from)? {
            let ent = ent?;
            copy_tree(&ent.path(), &to.join(ent.file_name()), false)?;
        }
        if let Some(c) = ctl {
            if c.is_cancelled() {
                return Err(crate::error::io_cancelled());
            }
            c.set_step(crate::model::Step::Flush);
            c.add_done(reserve);
        }
        Ok(())
    } else if md.is_file() {
        copy_file_accounted(from, to, top).and_then(|n| failpoint_after_copy(to, n)).and_then(|_| sync_file_and_credit(to))
    } else {
        Ok(()) // 심볼릭 링크 등은 복사하지 않음
    }
}

/// `p` 가 `dir` 안(아래 포함)에 있는가. 경로만 보고 디스크는 읽지 않는다
fn inside(p: &Path, dir: &Path) -> bool {
    match (std::path::absolute(p), std::path::absolute(dir)) {
        (Ok(a), Ok(b)) => a.starts_with(b),
        _ => false,
    }
}

/// 다른 곳(잠긴 임시 폴더 등)에서 이름만 바꿔 옮긴 결과는 권한·「색인 안 함」이 옮기기 전 그대로라,
/// 그 폴더에서 새로 만든 파일처럼 맞춘다: 덮어쓴 자리면 원래 파일 것(`prev`), 새 자리면 폴더 것.
/// 맞추지 못해도 놓은 결과는 그대로 두고 진단 기록에 남긴다 (경로 없음)
fn settle(placed: &Path, from: &Path, dir: &Path, prev: Option<crate::platform::FileLook>) {
    let ok = match prev {
        Some(l) => crate::platform::put_look(placed, &l),
        None if !inside(from, dir) => crate::platform::fit_to_folder(placed),
        None => return,
    };
    if !ok {
        crate::diag::record("place_look", &[("ok", crate::diag::Field::Num(0))]);
    }
}

/// 다른 곳에서 이름만 바꿔 새 자리(없던 이름)로 옮긴 것을 그 폴더에서 만든 것처럼 맞춘다 (바깥 모듈용)
pub fn settle_moved(placed: &Path, from: &Path) {
    let dir = placed.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    settle(placed, from, &dir, None);
}

/// 같은 폴더 안 임시 이름으로 다 쓴 뒤 원래 파일과 바꿔 끼운 경우: 원래 파일에 사용자가 준 권한·색인 상태를 돌려 준다
pub fn settle_replaced(placed: &Path, prev: Option<crate::platform::FileLook>) {
    if let Some(l) = prev {
        if !crate::platform::put_look(placed, &l) {
            crate::diag::record("place_look", &[("ok", crate::diag::Field::Num(0))]);
        }
    }
}

/// 잠긴 임시 폴더의 파일을 사용자가 고른 자리로 복사하고 그 자리 모습으로 맞춘다 (고친 파일 따로 저장·되살린 파일).
/// 복사는 시각·속성(「색인 안 함」 포함)을 그대로 가져가므로: 이미 있던 파일이면 그 파일 것, 새 파일이면 폴더 것으로.
pub fn copy_settled(from: &Path, to: &Path) -> io::Result<u64> {
    let prev = crate::platform::look_of(to);
    let n = fs::copy(from, to)?;
    let dir = to.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    settle(to, from, &dir, prev);
    Ok(n)
}

/// `dir` 안에 `name` 으로 놓되 **절대 덮어쓰지 않는다**: 이미 있으면 `name (2)`… 실제로 놓은 경로를 돌려준다.
/// 다른 드라이브면 대상 폴더 옆 임시 이름에 다 복사한 다음 한 번에 이름을 바꾼다.
pub fn place_unique(from: &Path, dir: &Path, name: &str, is_dir: bool, run: Option<&TempRun>) -> io::Result<PathBuf> {
    let mut src = from.to_path_buf();
    let mut sib: Option<PathBuf> = None;
    let mut last = None;
    for _ in 0..1000 {
        let target = crate::extract::unique_path(dir, name, is_dir);
        match rename_noreplace(&src, &target) {
            Ok(()) => {
                if sib.is_some() {
                    let _ = remove_any(from);
                }
                settle(&target, from, dir, None);
                return Ok(target);
            }
            // 그 사이에 누가 같은 이름을 만들었음 → 다른 이름으로 다시
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            // 다른 드라이브(또는 이름 바꾸기가 막힘) → 대상 옆으로 복사해 두고 다시
            Err(e) if sib.is_none() && e.kind() != io::ErrorKind::NotFound => {
                let t = copy_to_sibling(from, dir, run)?;
                src = t.clone();
                sib = Some(t);
            }
            Err(e) => {
                if let Some(s) = &sib {
                    let _ = remove_any(s);
                }
                return Err(e);
            }
        }
    }
    if let Some(s) = &sib {
        let _ = remove_any(s);
    }
    Err(last.unwrap_or_else(|| io::Error::other("no free name")))
}

/// `to` 자리에 놓기. 없으면 새로, 있으면 **한 번에** 바꾼다(반쪽 상태 없음). 파일 전용.
pub fn move_replace(from: &Path, to: &Path, run: Option<&TempRun>) -> io::Result<()> {
    let dir = match to.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            fs::create_dir_all(p)?;
            p.to_path_buf()
        }
        _ => PathBuf::from("."),
    };
    // 다른 곳이나 옆 임시 이름에서 가져와 덮어쓰면 원래 파일의 권한·색인 상태를 이어 준다
    // (같은 폴더 안에 잡아 둔 원래 파일로 되돌리기 등은 그대로)
    let beside = from.file_name().is_some_and(|n| is_sibling_temp_name(&n.to_string_lossy())) && from.parent().is_some_and(|p| inside(p, &dir) && inside(&dir, p));
    let prev = if inside(from, &dir) && !beside { None } else { crate::platform::look_of(to) };
    if retry_busy(|| fs::rename(from, to)).is_ok() {
        sync_parent(to);
        settle(to, from, &dir, prev);
        return Ok(());
    }
    let t = copy_to_sibling(from, &dir, run)?;
    if let Err(e) = retry_busy(|| fs::rename(&t, to)) {
        let _ = remove_any(&t);
        return Err(e);
    }
    sync_parent(to);
    let _ = fs::remove_file(from);
    settle(to, from, &dir, prev);
    Ok(())
}

/// `to` 가 없을 때만 놓기 (분할 조각처럼 이름을 바꿀 수 없는 경우). 있으면 `AlreadyExists`.
pub fn move_noreplace(from: &Path, to: &Path, run: Option<&TempRun>) -> io::Result<()> {
    let dir = to.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    match rename_noreplace(from, to) {
        Ok(()) => {
            settle(to, from, &dir, None);
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists || e.kind() == io::ErrorKind::NotFound => Err(e),
        Err(_) => {
            let t = copy_to_sibling(from, &dir, run)?;
            if let Err(e) = rename_noreplace(&t, to) {
                let _ = remove_any(&t);
                return Err(e);
            }
            let _ = remove_any(from);
            settle(to, from, &dir, None);
            Ok(())
        }
    }
}

/// 분할 덮어쓰기: 새 조각을 대상 옆 임시 이름에 다 두고 sync 한 뒤, 옛 조각을 잠깐 치우고 새 세트를 놓는다.
/// 실패·취소 시 임시·치워 둔 것을 되돌려 옛 세트는 그대로 둔다. 옛 세트가 더 길면 새 세트가 다 놓인 뒤에만 남은 조각을 지운다.
pub fn replace_split_set(staged: &[PathBuf], dests: &[PathBuf], extras: &[PathBuf], run: Option<&TempRun>) -> io::Result<()> {
    if staged.len() != dests.len() || dests.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "split set"));
    }
    let dir = match dests[0].parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            fs::create_dir_all(p)?;
            p.to_path_buf()
        }
        _ => PathBuf::from("."),
    };
    recover_split_txns_in(&dir);
    let mut txn = SplitTxn::create(&dir, run)?;
    let mut temps: Vec<PathBuf> = Vec::with_capacity(staged.len());
    let rollback = |txn: &mut SplitTxn, temps: &[PathBuf]| {
        txn.rollback(temps);
    };
    let fail = |txn: &mut SplitTxn, temps: &[PathBuf], e: io::Error| -> io::Result<()> {
        let txn_path = txn.path.clone();
        rollback(txn, temps);
        if let Some(r) = run {
            r.forget_split_txn(&txn_path);
        }
        Err(e)
    };
    for (sp, dest) in staged.iter().zip(dests) {
        if cancelled() {
            return fail(&mut txn, &temps, crate::error::io_cancelled());
        }
        match stage_next_to(sp, &dir, run) {
            Ok(t) => {
                txn.add_line(&format!("new\t{}\t{}", t.display(), dest.display()));
                temps.push(t);
            }
            Err(e) => return fail(&mut txn, &temps, e),
        }
    }
    for e in extras {
        txn.add_line(&format!("extra\t{}", e.display()));
    }
    if let Err(e) = txn.set_status("staged") {
        return fail(&mut txn, &temps, e);
    }
    failpoint_split(1, &mut txn, &temps)?;
    // 덮어쓰는 조각은 원래 조각의 권한·색인 상태를 이어 준다 (치우기 전에 읽어 둠)
    let mut prevs: Vec<Option<crate::platform::FileLook>> = staged.iter().zip(dests).map(|(sp, d)| if inside(sp, &dir) { None } else { crate::platform::look_of(d) }).collect();
    let mut parks: Vec<(PathBuf, PathBuf)> = Vec::new();
    for dest in dests {
        if cancelled() {
            return fail(&mut txn, &temps, crate::error::io_cancelled());
        }
        if !exists(dest) {
            continue;
        }
        let park = park_path(&dir);
        if let Err(e) = fs::rename(dest, &park) {
            return fail(&mut txn, &temps, e);
        }
        txn.add_line(&format!("park\t{}\t{}", dest.display(), park.display()));
        parks.push((dest.clone(), park));
    }
    if let Err(e) = txn.set_status("parked") {
        return fail(&mut txn, &temps, e);
    }
    failpoint_split(2, &mut txn, &temps)?;
    pause_split();
    for (i, (tmp, dest)) in temps.iter().zip(dests).enumerate() {
        if cancelled() {
            return fail(&mut txn, &temps, crate::error::io_cancelled());
        }
        if let Err(e) = rename_into_place(tmp, dest) {
            return fail(&mut txn, &temps, e);
        }
        if i == 0 {
            failpoint_split(3, &mut txn, &temps)?;
        }
        pause_split();
    }
    if let Err(e) = txn.set_status("committed") {
        return fail(&mut txn, &temps, e);
    }
    for ((sp, dest), prev) in staged.iter().zip(dests).zip(prevs.iter_mut()) {
        settle(dest, sp, &dir, prev.take());
    }
    for (_, park) in &parks {
        let _ = remove_any(park);
    }
    for e in extras {
        if dests.iter().any(|d| d == e) {
            continue;
        }
        let _ = remove_any(e);
    }
    let txn_path = txn.path.clone();
    txn.finish();
    if let Some(r) = run {
        r.forget_split_txn(&txn_path);
    }
    Ok(())
}

fn cancelled() -> bool {
    SAVE_PROGRESS.with(|c| c.borrow().as_ref().is_some_and(|ctl| ctl.is_cancelled()))
}

fn park_path(dir: &Path) -> PathBuf {
    dir.join(format!(".hamsooni-park-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)))
}

fn txn_path(dir: &Path) -> PathBuf {
    dir.join(format!(".hamsooni-split-txn-{}-{}.txt", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)))
}

/// 분할 작업 기록 파일인가
pub fn is_split_txn_name(name: &str) -> bool {
    name.starts_with(".hamsooni-split-txn-") && name.ends_with(".txt")
}

/// 옛 조각을 잠깐 치워 둔 이름인가
pub fn is_park_name(name: &str) -> bool {
    name.starts_with(".hamsooni-park-")
}

fn rename_into_place(from: &Path, to: &Path) -> io::Result<()> {
    if fs::rename(from, to).is_ok() {
        sync_parent(to);
        return Ok(());
    }
    if exists(to) {
        let _ = fs::remove_file(to);
    }
    fs::rename(from, to)?;
    sync_parent(to);
    Ok(())
}

fn stage_next_to(from: &Path, dir: &Path, run: Option<&TempRun>) -> io::Result<PathBuf> {
    let (p, f) = create_sibling_file(dir, run)?;
    drop(f);
    if fs::rename(from, &p).is_ok() {
        sync_file(&p)?;
        return Ok(p);
    }
    if let Err(e) = copy_file(from, &p).and_then(|_| sync_file_and_credit(&p)) {
        let _ = remove_any(&p);
        return Err(e);
    }
    let _ = fs::remove_file(from);
    Ok(p)
}

struct SplitTxn {
    path: PathBuf,
    lines: Vec<String>,
}

impl SplitTxn {
    fn create(dir: &Path, run: Option<&TempRun>) -> io::Result<SplitTxn> {
        let path = txn_path(dir);
        let t = SplitTxn { path, lines: vec!["v1".to_string(), format!("pid {}", std::process::id()), "status start".to_string()] };
        t.flush()?;
        if let Some(r) = run {
            r.note_split_txn(&t.path);
        }
        Ok(t)
    }
    fn add_line(&mut self, line: &str) {
        self.lines.push(line.to_string());
        let _ = self.flush();
    }
    fn set_status(&mut self, st: &str) -> io::Result<()> {
        if let Some(l) = self.lines.iter_mut().find(|l| l.starts_with("status ")) {
            *l = format!("status {st}");
        } else {
            self.lines.push(format!("status {st}"));
        }
        self.flush()
    }
    fn flush(&self) -> io::Result<()> {
        let mut body = self.lines.join("\n");
        body.push('\n');
        fs::write(&self.path, &body)?;
        sync_file(&self.path)
    }
    fn rollback(&mut self, temps: &[PathBuf]) {
        recover_from_lines(&self.lines, temps);
        let _ = remove_any(&self.path);
        self.lines.clear();
    }
    fn finish(mut self) {
        let _ = remove_any(&self.path);
        self.lines.clear();
    }
}

fn recover_from_lines(lines: &[String], extra_temps: &[PathBuf]) {
    let status = lines.iter().find_map(|l| l.strip_prefix("status ")).unwrap_or("start");
    let mut parks: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut temps: Vec<PathBuf> = extra_temps.to_vec();
    let mut extras: Vec<PathBuf> = Vec::new();
    let mut new_dests: Vec<PathBuf> = Vec::new();
    for l in lines {
        if let Some(rest) = l.strip_prefix("park\t") {
            if let Some((d, p)) = rest.split_once('\t') {
                parks.push((PathBuf::from(d), PathBuf::from(p)));
            }
        } else if let Some(rest) = l.strip_prefix("new\t") {
            let mut it = rest.split('\t');
            let tmp = it.next().unwrap_or("");
            let dest = it.next().unwrap_or("");
            if !tmp.is_empty() {
                let p = PathBuf::from(tmp);
                if !temps.contains(&p) {
                    temps.push(p);
                }
            }
            if !dest.is_empty() {
                new_dests.push(PathBuf::from(dest));
            }
        } else if let Some(rest) = l.strip_prefix("extra\t") {
            extras.push(PathBuf::from(rest));
        }
    }
    if status == "committed" {
        for (_, park) in parks {
            let _ = remove_any(&park);
        }
        for e in extras {
            let _ = remove_any(&e);
        }
        for t in temps {
            if is_sibling_temp_name(t.file_name().and_then(|n| n.to_str()).unwrap_or("")) {
                let _ = remove_any(&t);
            }
        }
        return;
    }
    // 아직 다 안 바꿈: 치워 둔 옛 조각을 되돌리고, 옛 세트에 없던 새 조각·임시 조각만 지움
    for (dest, park) in &parks {
        if exists(park) {
            let _ = rename_into_place(park, dest);
        }
    }
    if status == "parked" {
        for d in &new_dests {
            if parks.iter().any(|(dest, _)| dest == d) {
                continue;
            }
            if exists(d) {
                let _ = remove_any(d);
            }
        }
    }
    for t in temps {
        let name = t.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if is_sibling_temp_name(name) {
            let _ = remove_any(&t);
        }
    }
}

fn txn_pid_from_name(name: &str) -> Option<u32> {
    let mid = name.strip_prefix(".hamsooni-split-txn-")?.strip_suffix(".txt")?;
    mid.split('-').next()?.parse().ok()
}

/// 이 폴더에 남은 분할 덮어쓰기 기록을 마무리한다 (죽은 실행만)
pub fn recover_split_txns_in(dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for ent in rd.flatten() {
        let name = ent.file_name();
        let Some(s) = name.to_str() else { continue };
        if !is_split_txn_name(s) {
            continue;
        }
        let pid = txn_pid_from_name(s).unwrap_or(0);
        if pid == std::process::id() || (pid != 0 && crate::platform::process_alive(pid)) {
            continue;
        }
        if recover_split_txn(&ent.path()) {
            n += 1;
        }
    }
    n
}

/// 기록 파일 하나로 마무리. 처리했으면 true
pub fn recover_split_txn(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else { return false };
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let pid = lines.iter().find_map(|l| l.strip_prefix("pid ").and_then(|s| s.trim().parse::<u32>().ok())).or_else(|| path.file_name().and_then(|n| n.to_str()).and_then(txn_pid_from_name)).unwrap_or(0);
    if pid == std::process::id() || (pid != 0 && crate::platform::process_alive(pid)) {
        return false;
    }
    recover_from_lines(&lines, &[]);
    let _ = remove_any(path);
    true
}

fn failpoint_split(at: u8, txn: &mut SplitTxn, temps: &[PathBuf]) -> io::Result<()> {
    #[cfg(test)]
    {
        if FAIL_SPLIT.with(|c| c.get()) == at {
            FAIL_SPLIT.with(|c| c.set(0));
            txn.rollback(temps);
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
    }
    let _ = (at, txn, temps);
    Ok(())
}

#[cfg(test)]
fn pause_split() {
    if let Ok(ms) = std::env::var("HZ_SPLIT_PAUSE_MS") {
        if let Ok(n) = ms.parse::<u64>() {
            if n > 0 && n <= 60_000 {
                std::thread::sleep(std::time::Duration::from_millis(n));
            }
        }
    }
}
#[cfg(not(test))]
fn pause_split() {}

#[cfg(test)]
thread_local! {
    static FAIL_SPLIT: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// 시험용: 1=임시 조각 준비 뒤, 2=옛 조각 치운 뒤, 3=새 조각 첫 장을 놓은 뒤
#[cfg(test)]
pub fn fail_split_at(at: u8) {
    FAIL_SPLIT.with(|c| c.set(at));
}

#[cfg(test)]
thread_local! {
    static FAIL_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 시험용: 복사가 반쯤 된 상태에서 '디스크 가득 참' 이 난 것처럼
#[cfg(test)]
fn failpoint_after_copy(p: &Path, n: u64) -> io::Result<u64> {
    if FAIL_COPY.with(|c| c.replace(false)) {
        let f = File::options().write(true).open(p)?;
        f.set_len(n / 2)?;
        return Err(io::Error::from(io::ErrorKind::StorageFull));
    }
    Ok(n)
}
#[cfg(not(test))]
#[inline(always)]
fn failpoint_after_copy(_p: &Path, n: u64) -> io::Result<u64> {
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_when_waits_out_short_lock() {
        let busy = |e: &io::Error| e.raw_os_error() == Some(32);
        let mut n = 0;
        let r = retry_when(busy, || {
            n += 1;
            if n < 4 { Err(io::Error::from_raw_os_error(32)) } else { Ok(n) }
        });
        assert_eq!(r.unwrap(), 4);
        let mut m = 0;
        let r: io::Result<()> = retry_when(busy, || {
            m += 1;
            Err(io::Error::from_raw_os_error(32))
        });
        assert!(r.is_err() && m == 8, "{m}");
        let mut k = 0;
        let r: io::Result<()> = retry_when(busy, || {
            k += 1;
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        });
        assert!(r.is_err() && k == 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn fat32_copy_refuses_over_4gib_before_writing() {
        let base = scratch(&std::env::temp_dir(), "fat32");
        let big = base.join("big.bin");
        File::create(&big).unwrap().set_len(crate::platform::FAT32_MAX_FILE + 1).unwrap();
        let usb = base.join("usb");
        fs::create_dir_all(&usb).unwrap();
        std::env::set_var("HZ_FAKE_FAT32", "1");
        let e = copy_to_sibling(&big, &usb, None).unwrap_err();
        let small = base.join("small.bin");
        fs::write(&small, b"ok").unwrap();
        let ok = copy_to_sibling(&small, &usb, None);
        std::env::remove_var("HZ_FAKE_FAT32");
        assert_eq!(e.kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(fs::read(ok.unwrap()).unwrap(), b"ok");
        assert_eq!(fs::read_dir(&usb).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&base);
    }

    fn scratch(base: &Path, name: &str) -> PathBuf {
        let p = base.join(format!("hz-safemove-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }
    #[cfg(target_os = "linux")]
    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| is_sibling_temp_name(n)).collect()
    }

    #[test]
    fn rename_noreplace_never_touches_existing() {
        let d = scratch(&std::env::temp_dir(), "nr");
        fs::write(d.join("a"), b"NEW").unwrap();
        fs::write(d.join("b"), b"OTHER PERSON").unwrap();
        let e = rename_noreplace(&d.join("a"), &d.join("b")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(d.join("b")).unwrap(), b"OTHER PERSON");
        assert_eq!(fs::read(d.join("a")).unwrap(), b"NEW");
        // 폴더도
        fs::create_dir(d.join("da")).unwrap();
        fs::create_dir(d.join("db")).unwrap();
        fs::write(d.join("db").join("keep"), b"k").unwrap();
        assert_eq!(rename_noreplace(&d.join("da"), &d.join("db")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert!(d.join("db").join("keep").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn rename_then_sync_dir_keeps_the_placed_file() {
        let d = scratch(&std::env::temp_dir(), "syncdir");
        fs::write(d.join("a"), b"OK").unwrap();
        rename_noreplace(&d.join("a"), &d.join("b")).unwrap();
        assert_eq!(fs::read(d.join("b")).unwrap(), b"OK");
        assert!(!d.join("a").exists());
        sync_dir(&d).unwrap();
        assert_eq!(fs::read(d.join("b")).unwrap(), b"OK");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn place_unique_picks_free_name_and_keeps_existing() {
        let d = scratch(&std::env::temp_dir(), "pu");
        fs::write(d.join("x.txt"), b"MINE").unwrap();
        fs::write(d.join("src"), b"NEW").unwrap();
        let p = place_unique(&d.join("src"), &d, "x.txt", false, None).unwrap();
        assert_eq!(p, d.join("x (2).txt"));
        assert_eq!(fs::read(d.join("x.txt")).unwrap(), b"MINE");
        assert_eq!(fs::read(&p).unwrap(), b"NEW");
        let _ = fs::remove_dir_all(&d);
    }

    /// dev/shm(tmpfs) 은 다른 장치 → 이름 바꾸기가 안 되어 '대상 옆 복사 후 바꾸기' 경로를 탄다
    #[cfg(target_os = "linux")]
    #[test]
    fn cross_device_replace_is_atomic_even_if_copy_fails() {
        let shm = Path::new("/dev/shm");
        if !shm.is_dir() {
            return;
        }
        let src_dir = scratch(&std::env::temp_dir(), "xd-src");
        let dst_dir = scratch(shm, "xd-dst");
        let src = src_dir.join("new.zip");
        fs::write(&src, vec![7u8; 300_000]).unwrap();
        let target = dst_dir.join("keep.zip");
        fs::write(&target, b"ORIGINAL ARCHIVE").unwrap();
        // 1) 복사 도중 공간 부족 → 원래 파일 그대로, 반쪽 임시 파일 없음, 원본(새 것)도 남음
        FAIL_COPY.with(|c| c.set(true));
        let e = move_replace(&src, &target, None).unwrap_err();
        assert!(crate::error::is_disk_full(&e), "{e:?}");
        assert_eq!(fs::read(&target).unwrap(), b"ORIGINAL ARCHIVE");
        assert!(leftovers(&dst_dir).is_empty(), "{:?}", leftovers(&dst_dir));
        assert!(src.exists());
        // 2) 정상: 한 번에 바뀜
        move_replace(&src, &target, None).unwrap();
        assert_eq!(fs::read(&target).unwrap().len(), 300_000);
        assert!(!src.exists());
        assert!(leftovers(&dst_dir).is_empty());
        // 3) 덮어쓰지 않는 놓기: 다른 장치에서도 '이름 (2)' + 기존 그대로
        fs::write(&src, b"SECOND").unwrap();
        let p = place_unique(&src, &dst_dir, "keep.zip", false, None).unwrap();
        assert_eq!(p, dst_dir.join("keep (2).zip"));
        assert_eq!(fs::read(&target).unwrap().len(), 300_000);
        assert_eq!(fs::read(&p).unwrap(), b"SECOND");
        // 4) 폴더도 다른 장치로, 실패하면 반쪽 폴더 없음
        let sd = src_dir.join("tree");
        fs::create_dir_all(sd.join("sub")).unwrap();
        fs::write(sd.join("sub").join("f"), b"F").unwrap();
        FAIL_COPY.with(|c| c.set(true));
        assert!(place_unique(&sd, &dst_dir, "tree", true, None).is_err());
        assert!(!dst_dir.join("tree").exists());
        assert!(leftovers(&dst_dir).is_empty(), "{:?}", leftovers(&dst_dir));
        let p = place_unique(&sd, &dst_dir, "tree", true, None).unwrap();
        assert_eq!(fs::read(p.join("sub").join("f")).unwrap(), b"F");
        let _ = fs::remove_dir_all(&src_dir);
        let _ = fs::remove_dir_all(&dst_dir);
    }

    #[test]
    fn sync_file_works_on_files_and_reports_missing() {
        let d = std::env::temp_dir().join(format!("hz-sync-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let f = d.join("a.bin");
        fs::write(&f, b"x").unwrap();
        assert!(sync_file(&f).is_ok());
        assert!(sync_file(&d.join("none")).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn prep_fs_keeps_unicode_and_is_identity_off_windows() {
        let p = std::env::temp_dir().join("пользователь").join("사진");
        let got = prep_fs(&p).unwrap();
        if cfg!(windows) {
            let s = got.to_string_lossy();
            assert!(s.contains("пользователь") && s.contains("사진"), "{s}");
        } else {
            assert_eq!(got, p);
        }
    }

    /// 임시 이름에서 pid 읽기: 정확히 `.hamsooni-<pid>-<번호>.tmp` 모양만
    #[test]
    fn sibling_temp_pid_strict() {
        assert_eq!(sibling_temp_pid(".hamsooni-16220-0.tmp"), Some(16220));
        assert_eq!(sibling_temp_pid(".hamsooni-16220-12.tmp"), Some(16220));
        assert_eq!(sibling_temp_pid(".hamsooni-16220.tmp"), None);
        assert_eq!(sibling_temp_pid(".hamsooni-x-1.tmp"), None);
        assert_eq!(sibling_temp_pid(".hamsooni-1-a.tmp"), None);
        assert_eq!(sibling_temp_pid("hamsooni-1-1.tmp"), None);
        assert_eq!(sibling_temp_pid(".hamsooni-1-1.tmp.txt"), None);
    }

    /// 지울 파일이 든 폴더째 안 보이면(드라이브가 빠짐) 「없음 = 지움」으로 치지 않는다
    #[test]
    fn remove_any_reports_unknown_when_folder_is_gone() {
        let base = std::env::temp_dir().join(format!("hz-rmany-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        assert!(remove_any(&base.join("none.tmp")).is_ok(), "폴더는 있고 파일만 없음 = 지워짐");
        assert!(remove_any(&base.join("gone").join("x.tmp")).is_err(), "폴더도 없음 = 알 수 없음");
        let _ = fs::remove_dir_all(&base);
    }


    /// 느린 저장 위치 흉내: 다른 드라이브로 옮겨 쓰는 동안 「저장 위치로 옮기기」 단계로 바뀌고, 진행은 실제로 내려 쓴 만큼만 늘며,
    /// 끝나기 전에는 다 했다고(100%) 보이지 않는 양만큼만 쌓인다. 취소하면 반쪽 파일 없이 멈춘다
    #[test]
    fn slow_destination_copy_reports_written_progress() {
        let base = std::env::temp_dir().join(format!("hz-slowcopy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("usb")).unwrap();
        let src = base.join("big.bin");
        fs::write(&src, vec![7u8; 80 << 20]).unwrap();
        let ctl = Control::new();
        let (c2, s2, d2) = (ctl.clone(), src.clone(), base.join("usb"));
        let h = std::thread::spawn(move || {
            THROTTLE_MS.with(|c| c.set(4));
            with_save_progress(&c2, || copy_to_sibling(&s2, &d2, None))
        });
        let mut seen_phase = false;
        let mut seen_partial = false;
        while !h.is_finished() {
            let (d, t) = (ctl.done.load(Ordering::Relaxed), ctl.total.load(Ordering::Relaxed));
            if ctl.phase() == crate::model::PHASE_SAVE {
                seen_phase = true;
                assert!(d <= t);
                if d > 0 && d < t {
                    seen_partial = true;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let out = h.join().unwrap().unwrap();
        assert!(seen_phase && seen_partial, "옮겨 쓰는 단계와 중간 진행이 보여야 함");
        let (done, total) = (ctl.done.load(Ordering::Relaxed), ctl.total.load(Ordering::Relaxed));
        assert_eq!(done, total, "끝나면 남겨 둔 내려 쓰기 몫까지 채움");
        assert!(total > 80 << 20, "내려 쓰기 몫이 분모에 있어야 함: {total}");
        assert_eq!(fs::metadata(&out).unwrap().len(), 80 << 20);
        // 취소: 반쪽 파일이 남지 않음
        let ctl = Control::new();
        let (c2, s2, d2) = (ctl.clone(), src.clone(), base.join("usb2"));
        fs::create_dir_all(&d2).unwrap();
        let h = std::thread::spawn(move || {
            THROTTLE_MS.with(|c| c.set(4));
            with_save_progress(&c2, || copy_to_sibling(&s2, &d2, None))
        });
        while ctl.done.load(Ordering::Relaxed) == 0 && !h.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        ctl.cancel();
        assert!(h.join().unwrap().is_err());
        assert_eq!(fs::read_dir(base.join("usb2")).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&base);
    }

    /// 32MB 보다 작은 파일도 복사하는 도중에 진행이 늘고, 내려 쓰기가 끝나기 전에는 분모를 다 채우지 않음
    #[test]
    fn small_file_copy_reports_progress_before_flush_finishes() {
        let base = std::env::temp_dir().join(format!("hz-smallcopy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("usb")).unwrap();
        let src = base.join("mid.bin");
        fs::write(&src, vec![3u8; 8 << 20]).unwrap();
        let ctl = Control::new();
        let (c2, s2, d2) = (ctl.clone(), src.clone(), base.join("usb"));
        let h = std::thread::spawn(move || {
            THROTTLE_MS.with(|c| c.set(8));
            with_save_progress(&c2, || copy_to_sibling(&s2, &d2, None))
        });
        let mut seen_partial = false;
        let mut never_full_while_running = true;
        while !h.is_finished() {
            let (d, t) = (ctl.done.load(Ordering::Relaxed), ctl.total.load(Ordering::Relaxed));
            if t > 0 && d > 0 && d < t {
                seen_partial = true;
            }
            if t > 0 && d >= t && !h.is_finished() {
                // 스레드가 막 끝나는 찰나는 허용, 그 전에 오래 100% 이면 안 됨
                if ctl.phase() == crate::model::PHASE_SAVE {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    if !h.is_finished() && ctl.done.load(Ordering::Relaxed) >= ctl.total.load(Ordering::Relaxed) {
                        never_full_while_running = false;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.join().unwrap().unwrap();
        assert!(seen_partial, "작은 파일도 중간에 진행이 보여야 함");
        assert!(never_full_while_running, "끝나기 전에 막대가 가득 차면 안 됨");
        let _ = fs::remove_dir_all(&base);
    }

    /// 마지막 내려 쓰기(sync_file)가 오래 걸려도 그동안 막대가 가득 차 보이면 안 됨 (예전: 복사 안 내려 쓰기 뒤 바로 100%, 그 뒤 sync_file 동안 100%)
    #[test]
    fn bar_is_not_full_while_the_last_sync_runs() {
        let base = std::env::temp_dir().join(format!("hz-lastsync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("usb")).unwrap();
        let src = base.join("mid.bin");
        fs::write(&src, vec![5u8; 3 << 20]).unwrap();
        let ctl = Control::new();
        let (c2, s2, d2) = (ctl.clone(), src.clone(), base.join("usb"));
        let h = std::thread::spawn(move || {
            SYNC_DELAY_MS.with(|c| c.set(300));
            with_save_progress(&c2, || copy_to_sibling(&s2, &d2, None))
        });
        let mut full_while_running = false;
        while !h.is_finished() {
            let (d, t) = (ctl.done.load(Ordering::Relaxed), ctl.total.load(Ordering::Relaxed));
            if t > 0 && d >= t && !h.is_finished() {
                std::thread::sleep(std::time::Duration::from_millis(50));
                if !h.is_finished() && ctl.done.load(Ordering::Relaxed) >= ctl.total.load(Ordering::Relaxed) {
                    full_while_running = true;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let out = h.join().unwrap().unwrap();
        assert!(!full_while_running, "마지막 내려 쓰기 동안 막대가 가득 차면 안 됨");
        let (d, t) = (ctl.done.load(Ordering::Relaxed), ctl.total.load(Ordering::Relaxed));
        assert_eq!(d, t, "끝나면 막대가 가득 차야 함");
        assert_eq!(fs::read(&out).unwrap().len(), 3 << 20);
        let _ = fs::remove_dir_all(&base);
    }

    /// 파일 두 개를 이어서 옮기면 두 번째에서 진행이 0으로 돌아가지 않음
    #[test]
    fn two_file_copy_does_not_reset_progress() {
        let base = std::env::temp_dir().join(format!("hz-twocopy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("usb")).unwrap();
        let a = base.join("a.bin");
        let b = base.join("b.bin");
        fs::write(&a, vec![1u8; 2 << 20]).unwrap();
        fs::write(&b, vec![2u8; 3 << 20]).unwrap();
        let ctl = Control::new();
        with_save_progress(&ctl, || {
            copy_to_sibling(&a, &base.join("usb"), None).unwrap();
            let after_first = ctl.done.load(Ordering::Relaxed);
            assert!(after_first > 0, "첫 파일 뒤에 진행이 있어야 함");
            copy_to_sibling(&b, &base.join("usb"), None).unwrap();
            let done = ctl.done.load(Ordering::Relaxed);
            assert!(done > after_first, "두 번째 파일이 진행을 더해야 함 (0으로 돌아가면 안 됨)");
            assert_eq!(done, ctl.total.load(Ordering::Relaxed));
        });
        let _ = fs::remove_dir_all(&base);
    }

    /// 폴더를 다른 곳으로 복사할 때도 파일 내용 만큼 진행이 쌓임
    #[test]
    fn folder_copy_uses_file_progress() {
        let base = std::env::temp_dir().join(format!("hz-dircopy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src").join("sub")).unwrap();
        fs::create_dir_all(base.join("usb")).unwrap();
        fs::write(base.join("src").join("a.bin"), vec![9u8; 1 << 20]).unwrap();
        fs::write(base.join("src").join("sub").join("b.bin"), vec![8u8; 1 << 20]).unwrap();
        let ctl = Control::new();
        with_save_progress(&ctl, || copy_to_sibling(&base.join("src"), &base.join("usb"), None)).unwrap();
        let (done, total) = (ctl.done.load(Ordering::Relaxed), ctl.total.load(Ordering::Relaxed));
        assert_eq!(done, total);
        assert!(total >= 2 << 20, "폴더 안 파일 크기가 분모에 들어가야 함: {total}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn replace_split_set_failpoints_leave_old_set_intact() {
        let d = scratch(&std::env::temp_dir(), "splitrep");
        let old: Vec<PathBuf> = (1..=4).map(|i| d.join(format!("s.zip.{i:03}"))).collect();
        for (i, p) in old.iter().enumerate() {
            fs::write(p, format!("OLD{i}").repeat(100)).unwrap();
        }
        let old_snap: Vec<(PathBuf, Vec<u8>)> = old.iter().map(|p| (p.clone(), fs::read(p).unwrap())).collect();
        let extras_old = old[3].clone();
        for at in [1u8, 2, 3] {
            for (p, b) in &old_snap {
                fs::write(p, b).unwrap();
            }
            let staged_dir = d.join(format!("st{at}"));
            fs::create_dir_all(&staged_dir).unwrap();
            let dests = old[..3].to_vec(); // new set shorter
            let staged: Vec<PathBuf> = (0..3)
                .map(|i| {
                    let p = staged_dir.join(format!("n{i}"));
                    fs::write(&p, format!("NEW{at}{i}").repeat(80)).unwrap();
                    p
                })
                .collect();
            fail_split_at(at);
            let e = replace_split_set(&staged, &dests, std::slice::from_ref(&extras_old), None).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::Interrupted, "at={at}");
            for (p, b) in &old_snap {
                assert_eq!(fs::read(p).unwrap(), *b, "at={at} old changed: {p:?}");
            }
            // 임시·치워 둔 이름만 남았을 수 있음 → 정리
            recover_split_txns_in(&d);
            for ent in fs::read_dir(&d).unwrap().flatten() {
                let n = ent.file_name().to_string_lossy().into_owned();
                if is_sibling_temp_name(&n) || is_park_name(&n) || is_split_txn_name(&n) {
                    let _ = fs::remove_file(ent.path());
                }
            }
            for (p, b) in &old_snap {
                assert_eq!(fs::read(p).unwrap(), *b, "at={at} after recover");
            }
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn replace_split_set_success_drops_extra_old_parts() {
        let d = scratch(&std::env::temp_dir(), "splitok");
        let old: Vec<PathBuf> = (1..=4).map(|i| d.join(format!("a.7z.{i:03}"))).collect();
        for (i, p) in old.iter().enumerate() {
            fs::write(p, format!("OLD{i}")).unwrap();
        }
        let staged_dir = d.join("st");
        fs::create_dir_all(&staged_dir).unwrap();
        let dests = old[..3].to_vec();
        let staged: Vec<PathBuf> = (0..3)
            .map(|i| {
                let p = staged_dir.join(format!("n{i}"));
                fs::write(&p, format!("NEW{i}")).unwrap();
                p
            })
            .collect();
        replace_split_set(&staged, &dests, std::slice::from_ref(&old[3]), None).unwrap();
        assert_eq!(fs::read(&dests[0]).unwrap(), b"NEW0");
        assert_eq!(fs::read(&dests[1]).unwrap(), b"NEW1");
        assert_eq!(fs::read(&dests[2]).unwrap(), b"NEW2");
        assert!(!old[3].exists(), "남은 옛 조각은 새 세트가 놓인 뒤에만 지움");
        assert!(fs::read_dir(&d).unwrap().flatten().all(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            !is_sibling_temp_name(&n) && !is_park_name(&n) && !is_split_txn_name(&n)
        }));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn recover_split_txn_restores_parked_old_set() {
        let d = scratch(&std::env::temp_dir(), "splittxn");
        let dest = d.join("p.zip.001");
        let dest2 = d.join("p.zip.002");
        let park = d.join(".hamsooni-park-1-1");
        let park2 = d.join(".hamsooni-park-1-2");
        fs::write(&park, b"OLD1").unwrap();
        fs::write(&park2, b"OLD2").unwrap();
        // 새 조각이 일부만 놓임 (섞임 흉내)
        fs::write(&dest, b"NEW1").unwrap();
        let tmp = d.join(".hamsooni-9-9.tmp");
        fs::write(&tmp, b"NEWhalf").unwrap();
        let txn = d.join(".hamsooni-split-txn-1-1.txt");
        fs::write(&txn, format!("v1\npid 999999\nstatus parked\nnew\t{}\t{}\npark\t{}\t{}\npark\t{}\t{}\n", tmp.display(), dest.display(), dest.display(), park.display(), dest2.display(), park2.display())).unwrap();
        assert!(recover_split_txn(&txn));
        assert_eq!(fs::read(&dest).unwrap(), b"OLD1");
        assert_eq!(fs::read(&dest2).unwrap(), b"OLD2");
        assert!(!tmp.exists());
        assert!(!park.exists() && !park2.exists());
        assert!(!txn.exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn recover_split_txn_drops_new_parts_that_had_no_park() {
        let d = scratch(&std::env::temp_dir(), "splittxn2");
        let dest = d.join("p.zip.001");
        let dest2 = d.join("p.zip.002");
        let dest3 = d.join("p.zip.003");
        let park = d.join(".hamsooni-park-9-1");
        let park2 = d.join(".hamsooni-park-9-2");
        fs::write(&park, b"OLD1").unwrap();
        fs::write(&park2, b"OLD2").unwrap();
        fs::write(&dest, b"NEW1").unwrap();
        fs::write(&dest3, b"NEW3").unwrap(); // 새 세트가 더 길어 이미 놓인 추가 조각
        let tmp = d.join(".hamsooni-9-9.tmp");
        fs::write(&tmp, b"NEWhalf").unwrap();
        let txn = d.join(".hamsooni-split-txn-999998-1.txt");
        fs::write(&txn, format!(
            "v1\npid 999998\nstatus parked\nnew\t{}\t{}\nnew\t{}\t{}\nnew\t{}\t{}\npark\t{}\t{}\npark\t{}\t{}\n",
            tmp.display(), dest.display(), d.join(".hamsooni-9-8.tmp").display(), dest2.display(), d.join(".hamsooni-9-7.tmp").display(), dest3.display(),
            dest.display(), park.display(), dest2.display(), park2.display()
        )).unwrap();
        assert!(recover_split_txn(&txn));
        assert_eq!(fs::read(&dest).unwrap(), b"OLD1");
        assert_eq!(fs::read(&dest2).unwrap(), b"OLD2");
        assert!(!dest3.exists(), "옛 세트에 없던 새 조각이 남아 섞이면 안 됨");
        assert!(!tmp.exists());
        assert!(!park.exists() && !park2.exists());
        let _ = fs::remove_dir_all(&d);
    }


    // 잠긴 임시 폴더에서 이름만 바꿔 옮긴 결과가 폴더 권한·「색인 안 함」을 따르게 맞추는지 (부르는 자리 확인, 리눅스에서도 돎)
    fn look_calls() -> Vec<(&'static str, PathBuf)> {
        crate::platform::LOOK_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }

    #[test]
    fn acl_place_from_temp_fits_dest_folder() {
        let d = scratch(&std::env::temp_dir(), "acl-pu");
        let (tmp, dst) = (d.join("locked-temp"), d.join("dest"));
        fs::create_dir_all(&tmp).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(tmp.join("out.zip"), b"Z").unwrap();
        fs::create_dir_all(tmp.join("tree/sub")).unwrap();
        fs::write(tmp.join("tree/sub/f.txt"), b"F").unwrap();
        look_calls();
        let p = place_unique(&tmp.join("out.zip"), &dst, "out.zip", false, None).unwrap();
        let t = place_unique(&tmp.join("tree"), &dst, "tree", true, None).unwrap();
        assert_eq!(look_calls(), vec![("fit", p), ("fit", t)], "임시 폴더에서 옮긴 파일·폴더는 대상 폴더 권한으로 맞춤");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn acl_place_staged_inside_dest_is_left_alone() {
        let d = scratch(&std::env::temp_dir(), "acl-in");
        let stage = d.join(".hamsooni-1-1.tmp");
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join("a.txt"), b"A").unwrap();
        look_calls();
        place_unique(&stage.join("a.txt"), &d, "a.txt", false, None).unwrap();
        assert!(look_calls().is_empty(), "대상 폴더 안에서 만든 것은 이미 폴더 권한을 받음");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn acl_replace_existing_keeps_its_look_new_name_fits() {
        let d = scratch(&std::env::temp_dir(), "acl-mr");
        let (tmp, dst) = (d.join("locked-temp"), d.join("dest"));
        fs::create_dir_all(&tmp).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("old.zip"), b"OLD").unwrap();
        fs::write(tmp.join("a"), b"NEW").unwrap();
        fs::write(tmp.join("b"), b"NEW2").unwrap();
        look_calls();
        move_replace(&tmp.join("a"), &dst.join("old.zip"), None).unwrap();
        move_replace(&tmp.join("b"), &dst.join("fresh.zip"), None).unwrap();
        assert_eq!(look_calls(), vec![("keep", dst.join("old.zip")), ("fit", dst.join("fresh.zip"))]);
        assert_eq!(fs::read(dst.join("old.zip")).unwrap(), b"NEW");
        // 옆 임시 이름에 다 쓴 뒤 바꿔 끼우기(7Z 고치기 등)도 원래 파일 권한을 이어 줌
        let (sib, f) = create_sibling_file(&dst, None).unwrap();
        drop(f);
        fs::write(&sib, b"NEW3").unwrap();
        move_replace(&sib, &dst.join("old.zip"), None).unwrap();
        assert_eq!(look_calls(), vec![("keep", dst.join("old.zip"))]);
        // 같은 폴더 안에 잡아 둔 원래 파일로 되돌리기는 손대지 않음
        let undo = dst.join(".hamsooni-undo-1-1");
        fs::create_dir_all(&undo).unwrap();
        fs::write(undo.join("old.zip"), b"OLD").unwrap();
        move_replace(&undo.join("old.zip"), &dst.join("old.zip"), None).unwrap();
        assert!(look_calls().is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn acl_split_parts_from_temp_fit_or_keep() {
        let d = scratch(&std::env::temp_dir(), "acl-split");
        let (tmp, dst) = (d.join("locked-temp"), d.join("dest"));
        fs::create_dir_all(&tmp).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(tmp.join("p1"), b"1").unwrap();
        fs::write(tmp.join("p2"), b"2").unwrap();
        fs::write(dst.join("a.zip.001"), b"old").unwrap();
        look_calls();
        let dests = [dst.join("a.zip.001"), dst.join("a.zip.002")];
        replace_split_set(&[tmp.join("p1"), tmp.join("p2")], &dests, &[], None).unwrap();
        assert_eq!(look_calls(), vec![("keep", dests[0].clone()), ("fit", dests[1].clone())]);
        fs::write(tmp.join("p3"), b"3").unwrap();
        move_noreplace(&tmp.join("p3"), &dst.join("b.zip.001"), None).unwrap();
        assert_eq!(look_calls(), vec![("fit", dst.join("b.zip.001"))]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn acl_copy_settled_fits_new_and_keeps_existing() {
        let d = scratch(&std::env::temp_dir(), "acl-copy");
        let (tmp, dst) = (d.join("locked-temp"), d.join("dest"));
        fs::create_dir_all(&tmp).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(tmp.join("e.txt"), b"EDITED").unwrap();
        fs::write(dst.join("old.txt"), b"OLD").unwrap();
        look_calls();
        copy_settled(&tmp.join("e.txt"), &dst.join("new.txt")).unwrap();
        copy_settled(&tmp.join("e.txt"), &dst.join("old.txt")).unwrap();
        assert_eq!(look_calls(), vec![("fit", dst.join("new.txt")), ("keep", dst.join("old.txt"))], "고친 파일 따로 저장: 새 파일은 폴더 것, 덮은 파일은 원래 것");
        assert_eq!(fs::read(dst.join("old.txt")).unwrap(), b"EDITED");
        let _ = fs::remove_dir_all(&d);
    }
}
