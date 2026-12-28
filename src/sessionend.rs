//! 윈도우 종료·다시 시작·로그오프로 창이 끝날 때: 「실행 중」 표시에 `ended=session` 을 적어 다음 시작 때 '갑자기 꺼짐'으로 세지 않게 한다
//! (그 실행이 남긴 임시 폴더 흔적으로도 알리지 않음).
//! winit 은 WM_ENDSESSION 을 알려 주지 않아 주 창의 창 함수를 한 번 감싼다 (다른 메시지는 그대로 넘김).

/// 첫 프레임에서 한 번 (두 번째부터는 아무것도 안 함)
pub fn install_once(_frame: &eframe::Frame) {
    #[cfg(windows)]
    win::install(_frame);
}

/// 이 메시지가 '세션이 정말 끝남'인지 (WM_QUERYENDSESSION 은 묻기만 하고, 취소될 수 있어 지우지 않는다)
#[cfg_attr(not(windows), allow(dead_code))]
pub fn ends_session(msg: u32, wparam: usize) -> bool {
    const WM_ENDSESSION: u32 = 0x0016;
    msg == WM_ENDSESSION && wparam != 0
}

#[cfg(windows)]
mod win {
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CallWindowProcW, DefWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC};

    static DONE: AtomicBool = AtomicBool::new(false);
    static OLD: AtomicIsize = AtomicIsize::new(0);

    pub fn install(frame: &eframe::Frame) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if DONE.load(Ordering::Relaxed) {
            return;
        }
        let Ok(h) = frame.window_handle() else { return };
        let RawWindowHandle::Win32(w) = h.as_raw() else { return };
        DONE.store(true, Ordering::Relaxed);
        let hwnd = w.hwnd.get() as HWND;
        // SAFETY: 우리 프로세스의 살아 있는 주 창. 예전 창 함수는 OLD 에 두고 모든 메시지를 그쪽으로 넘긴다
        let old = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc_ as *const () as usize as isize) };
        OLD.store(old, Ordering::SeqCst);
    }

    unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if super::ends_session(m, w) {
            let _ = hamsooni_zip::diag::ffi_guard((), hamsooni_zip::runmark::session_ending);
        }
        let old = OLD.load(Ordering::SeqCst);
        if old == 0 {
            return unsafe { DefWindowProcW(h, m, w, l) };
        }
        // SAFETY: SetWindowLongPtrW 가 돌려준 원래 창 함수
        unsafe { CallWindowProcW(Some(std::mem::transmute::<isize, unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>(old)), h, m, w, l) }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_real_session_end_clears_the_mark() {
        assert!(super::ends_session(0x0016, 1));
        assert!(!super::ends_session(0x0016, 0), "종료가 취소된 경우엔 지우지 않아요");
        assert!(!super::ends_session(0x0011, 1), "WM_QUERYENDSESSION 은 묻기만 해요");
    }
}
