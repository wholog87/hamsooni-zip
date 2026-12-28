//! 암호 칸의 눈 단추를 누르고 있는 동안만 주 창을 화면 캡처·녹화에서 뺀다 (SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE).
//! 손을 떼면 다음 프레임에 되돌린다. 창을 늘 빼지는 않는다(사용자의 정상 스크린샷·원격 지원을 막지 않게).
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

static HWND_: AtomicIsize = AtomicIsize::new(0);
/// 지금 캡처에서 빼 둔 상태인가
static EXCLUDED: AtomicBool = AtomicBool::new(false);
/// 이번 프레임에 눈 단추가 눌려 있었는가
static WANTED: AtomicBool = AtomicBool::new(false);

/// 첫 프레임에서 주 창 손잡이를 기억
pub fn remember(_frame: &eframe::Frame) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if HWND_.load(Ordering::Relaxed) != 0 {
            return;
        }
        let Ok(h) = _frame.window_handle() else { return };
        let RawWindowHandle::Win32(w) = h.as_raw() else { return };
        HWND_.store(w.hwnd.get(), Ordering::Relaxed);
    }
}

/// 암호가 보이는(또는 곧 보일) 칸이 있음: 바로 캡처에서 뺌
pub fn want() {
    WANTED.store(true, Ordering::Relaxed);
    if !EXCLUDED.swap(true, Ordering::SeqCst) {
        set(true);
    }
}

/// 프레임 시작: 지난 프레임에 아무 칸도 원하지 않았으면 되돌림
pub fn begin_frame() {
    if !WANTED.swap(false, Ordering::Relaxed) && EXCLUDED.swap(false, Ordering::SeqCst) {
        set(false);
    }
}

#[cfg_attr(not(windows), allow(unused_variables))]
fn set(on: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};
        let h = HWND_.load(Ordering::Relaxed);
        if h == 0 {
            return;
        }
        // SAFETY: 우리 프로세스의 살아 있는 주 창. 실패해도(원격 세션 등) 동작에는 영향 없음
        let _ = unsafe { SetWindowDisplayAffinity(h as _, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_only_while_wanted() {
        begin_frame();
        begin_frame();
        assert!(!EXCLUDED.load(Ordering::SeqCst));
        want();
        assert!(EXCLUDED.load(Ordering::SeqCst), "눈 단추를 누르는 순간 바로 빼요");
        begin_frame();
        assert!(EXCLUDED.load(Ordering::SeqCst), "누르고 있던 프레임 다음까지는 그대로");
        begin_frame();
        assert!(!EXCLUDED.load(Ordering::SeqCst), "손을 떼면 되돌려요");
    }
}
