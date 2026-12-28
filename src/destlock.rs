//! 같은 폴더에 합쳐 풀기(같은 이름 덮어쓰기·건너뛰기·둘 다 두기)를 동시에 두 개 이상 하지 않게 하는 잠금 (conc4).
//!
//! 왜: 같은 압축 파일을 같은 폴더에 거의 동시에 두 번 합쳐 풀면(더블클릭 두 번, 창 두 개, 명령줄+창) 두 작업이
//! 서로의 새 파일을 휴지통으로 보내거나, 한쪽이 실패해 되돌리면서 다른 쪽이 놓은 파일까지 치워 파일이 빠질 수 있었다.
//! 고침: 결과를 대상 폴더에 놓는 단계(merge_place)만 한 번에 하나씩. 압축 해제 본문은 그대로 동시에 돈다.
//!
//! 파일을 만들지 않는다(잔여 파일 없음). 윈도우는 이름 있는 뮤텍스(대상 폴더 경로의 해시),
//! 리눅스(개발용)는 대상 폴더 자체에 flock. 프로그램이 갑자기 꺼져도 운영체제가 잠금을 풀어 준다.
//! 잠금을 만들 수 없으면(드문 경우) 예전처럼 잠금 없이 진행한다: 새 실패를 만들지 않기 위해.
use crate::error::Result;
use crate::model::Control;
use std::path::Path;
use std::time::Duration;

/// 기다리는 동안 취소를 확인하는 간격
const POLL: Duration = Duration::from_millis(50);

/// 잡고 있는 동안 같은 대상 폴더의 다른 합쳐 풀기는 기다린다. 버려지면 풀린다 (같은 스레드에서 버려야 함).
pub struct DestLock {
    #[cfg(windows)]
    h: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(not(windows))]
    _f: Option<std::fs::File>,
}

#[cfg(windows)]
fn mutex_name(dest: &Path) -> Vec<u16> {
    use sha2::{Digest, Sha256};
    let p = std::fs::canonicalize(dest).or_else(|_| std::path::absolute(dest)).unwrap_or_else(|_| dest.to_path_buf());
    let key = p.to_string_lossy().to_lowercase();
    let d = Sha256::digest(key.as_bytes());
    let hex: String = d.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("Local\\HamsooniZip-merge-{hex}").encode_utf16().chain([0]).collect()
}

/// `dest` 에 합쳐 놓기 전에 잡는다. 다른 작업이 잡고 있으면 끝날 때까지 기다리고, 그 사이 취소하면 Err(Cancelled).
pub fn lock_dest(dest: &Path, ctl: &Control) -> Result<DestLock> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        let name = mutex_name(dest);
        // SAFETY: name 은 NUL 로 끝나는 UTF-16, 보안 속성 기본값, 처음 소유하지 않음
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if h.is_null() {
            return Ok(DestLock { h });
        }
        loop {
            // SAFETY: h 는 위에서 연 뮤텍스 핸들
            let w = unsafe { WaitForSingleObject(h, POLL.as_millis() as u32) };
            // ABANDONED: 잡고 있던 작업이 갑자기 꺼짐 → 이제 우리 것 (그 작업이 놓다 만 파일은 그대로 있고, 우리는 있는 그대로 합친다)
            if w == WAIT_OBJECT_0 || w == WAIT_ABANDONED {
                return Ok(DestLock { h });
            }
            if let Err(e) = ctl.check() {
                unsafe { CloseHandle(h) };
                return Err(e);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let Ok(f) = std::fs::File::open(dest) else { return Ok(DestLock { _f: None }) };
        loop {
            match f.try_lock() {
                Ok(()) => return Ok(DestLock { _f: Some(f) }),
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(_)) => return Ok(DestLock { _f: None }),
            }
            ctl.check()?;
            std::thread::sleep(POLL);
        }
    }
}

#[cfg(windows)]
impl Drop for DestLock {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::ReleaseMutex;
        if !self.h.is_null() {
            // SAFETY: 같은 스레드에서 잡은 뮤텍스 (DestLock 은 핸들 때문에 다른 스레드로 못 보냄)
            unsafe {
                ReleaseMutex(self.h);
                CloseHandle(self.h);
            }
        }
    }
}
