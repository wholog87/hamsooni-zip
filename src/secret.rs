//! 암호 보관: 메모리에만 있고, 버려질 때 0 으로 덮어쓴다. 디버그 출력·로그에는 나오지 않는다.
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use zeroize::Zeroize;

pub struct Secret {
    b: Vec<u8>,
    /// `guard_memory` 로 페이지 고정·충돌 보고 제외를 걸었는가 (버릴 때 풀어 줌)
    guarded: AtomicBool,
}

impl Clone for Secret {
    fn clone(&self) -> Self {
        Secret::from_bytes(&self.b)
    }
}

impl Secret {
    pub fn new(s: &str) -> Self {
        Secret::from_bytes(s.as_bytes())
    }
    pub fn from_bytes(b: &[u8]) -> Self {
        Secret { b: b.to_vec(), guarded: AtomicBool::new(false) }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.b
    }
    /// UTF-8 문자열로 본 값 (7Z/RAR 은 문자열 암호를 받음).
    /// 7: 다 쓰면 0 으로 덮이는 문자열로 돌려줌 (받는 라이브러리 안의 복사본까지는 덮지 못함)
    pub fn as_string(&self) -> zeroize::Zeroizing<String> {
        zeroize::Zeroizing::new(String::from_utf8_lossy(&self.b).into_owned())
    }
    pub fn is_empty(&self) -> bool {
        self.b.is_empty()
    }
}

/// 오래 들고 있는 암호(예약 백업)에만: 페이지 파일로 밀려나지 않게 고정하고, 윈도우 오류 보고(WER)에서 뺀다.
/// 관리자가 켠 전체 덤프(LocalDumps)나 최대 절전 파일까지는 막지 못한다.
pub fn guard_memory(s: &Secret) {
    if s.b.is_empty() || s.guarded.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(windows)]
    win::guard(s.b.as_ptr(), s.b.len());
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.b.zeroize();
        #[cfg(windows)]
        if *self.guarded.get_mut() && self.b.capacity() > 0 {
            win::unguard(self.b.as_ptr(), self.b.capacity());
        }
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::Win32::System::Memory::{VirtualLock, VirtualUnlock};

    type Reg = unsafe extern "system" fn(*const c_void, u32) -> i32;
    type Unreg = unsafe extern "system" fn(*const c_void) -> i32;

    fn k32(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
        let m: Vec<u16> = "kernel32.dll".encode_utf16().chain(Some(0)).collect();
        // SAFETY: kernel32 은 늘 읽혀 있음
        let h = unsafe { GetModuleHandleW(m.as_ptr()) };
        if h.is_null() {
            return None;
        }
        // SAFETY: 이름 끝에 0 이 있음
        unsafe { GetProcAddress(h, name.as_ptr()) }
    }

    pub fn guard(p: *const u8, n: usize) {
        // SAFETY: 살아 있는 Vec 버퍼. 실패해도 동작에는 영향 없음 (보호만 덜 됨)
        unsafe {
            let _ = VirtualLock(p as *mut c_void, n);
            if let Some(f) = k32(b"WerRegisterExcludedMemoryBlock\0") {
                #[allow(clippy::missing_transmute_annotations)]
                let f: Reg = std::mem::transmute(f);
                let _ = f(p.cast(), n as u32);
            }
        }
    }

    pub fn unguard(p: *const u8, n: usize) {
        // SAFETY: guard 와 같은 버퍼 (Drop 에서 해제 전에)
        unsafe {
            if let Some(f) = k32(b"WerUnregisterExcludedMemoryBlock\0") {
                #[allow(clippy::missing_transmute_annotations)]
                let f: Unreg = std::mem::transmute(f);
                let _ = f(p.cast());
            }
            let _ = VirtualUnlock(p as *mut c_void, n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_and_clone_is_independent() {
        let a = Secret::new("hz-secret-1");
        guard_memory(&a);
        let b = a.clone();
        assert_eq!(format!("{a:?}"), "Secret(***)");
        assert_eq!(b.as_bytes(), b"hz-secret-1");
        assert!(!b.guarded.load(Ordering::SeqCst));
        drop(a);
        assert_eq!(b.as_bytes(), b"hz-secret-1");
    }
}
