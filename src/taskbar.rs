//! 작업 표시줄 아이콘의 진행 막대 (J): ITaskbarList3. 작업 중엔 초록 막대, 오류면 빨강.
//! 상태가 바뀔 때만 호출하고(프레임마다 비교만), 타이머나 스레드는 쓰지 않는다.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bar {
    None,
    Progress(u16), // 0..=1000
    Error,
}

#[derive(Default)]
pub struct Taskbar {
    last: Option<Bar>,
    #[cfg(windows)]
    com: Option<win::Com>,
}

impl Taskbar {
    pub fn set(&mut self, _frame: &eframe::Frame, bar: Bar) {
        if self.last == Some(bar) {
            return;
        }
        if std::env::var_os("HZ_NO_TASKBAR").is_some() {
            return;
        }
        self.last = Some(bar);
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let Ok(h) = _frame.window_handle() else { return };
            let RawWindowHandle::Win32(w) = h.as_raw() else { return };
            let hwnd = w.hwnd.get() as *mut core::ffi::c_void;
            if self.com.is_none() {
                self.com = win::Com::new();
            }
            if let Some(c) = &self.com {
                c.apply(hwnd, bar);
            }
        }
        #[cfg(not(windows))]
        {}
    }
}

#[cfg(windows)]
mod win {
    use super::Bar;
    use core::ffi::c_void;
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};

    type Hwnd = *mut c_void;
    #[repr(C)]
    struct Vtbl {
        qi: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        hr_init: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        add_tab: usize,
        delete_tab: usize,
        activate_tab: usize,
        set_active_alt: usize,
        mark_fullscreen: usize,
        set_progress_value: unsafe extern "system" fn(*mut c_void, Hwnd, u64, u64) -> HRESULT,
        set_progress_state: unsafe extern "system" fn(*mut c_void, Hwnd, u32) -> HRESULT,
    }

    const CLSID_TASKBARLIST: GUID = GUID::from_u128(0x56FDF344_FD6D_11D0_958A_006097C9A090);
    const IID_ITASKBARLIST3: GUID = GUID::from_u128(0xEA1AFB91_9E28_4B86_90E9_9E9F8A5EEFAF);
    const TBPF_NOPROGRESS: u32 = 0;
    const TBPF_NORMAL: u32 = 2;
    const TBPF_ERROR: u32 = 4;

    pub struct Com(*mut c_void);

    impl Com {
        pub fn new() -> Option<Com> {
            unsafe {
                let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
                let mut p: *mut c_void = std::ptr::null_mut();
                let hr = CoCreateInstance(&CLSID_TASKBARLIST, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_ITASKBARLIST3, &mut p);
                if hr < 0 || p.is_null() {
                    return None;
                }
                let v = &**(p as *mut *const Vtbl);
                if (v.hr_init)(p) < 0 {
                    (v.release)(p);
                    return None;
                }
                Some(Com(p))
            }
        }
        pub fn apply(&self, hwnd: Hwnd, bar: Bar) {
            unsafe {
                let v = &**(self.0 as *mut *const Vtbl);
                match bar {
                    Bar::None => {
                        (v.set_progress_state)(self.0, hwnd, TBPF_NOPROGRESS);
                    }
                    Bar::Progress(n) => {
                        (v.set_progress_state)(self.0, hwnd, TBPF_NORMAL);
                        (v.set_progress_value)(self.0, hwnd, n as u64, 1000);
                    }
                    Bar::Error => {
                        (v.set_progress_state)(self.0, hwnd, TBPF_ERROR);
                        (v.set_progress_value)(self.0, hwnd, 1000, 1000);
                    }
                }
            }
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            unsafe {
                let v = &**(self.0 as *mut *const Vtbl);
                (v.release)(self.0);
            }
        }
    }
}
