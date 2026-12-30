//! 압축 파일 안의 항목을 탐색기·바탕화면으로 끌어내기 (OLE 끌어다 놓기, Windows 전용).
//!

//! 끌기 시작 때는 아무것도 풀지 않는다. 받는 쪽이 실제로 놓아서 데이터(CF_HDROP)를 요청하는 순간에만
//! 선택 항목을 임시 폴더로 풀고(평소와 같은 안전 검사 경로) 그 파일 목록을 건넨다.
//! 임시 폴더는 받는 쪽이 복사를 끝낼 때까지 남겨 두었다가 호출한 쪽이 보관하다 나중에 지운다.
#![allow(unsafe_code)]

use std::path::PathBuf;

use crate::tempdir::TempRun;

/// 풀기 작업: 임시 폴더와 그 안의 파일 경로들, 또는 오류 설명
pub type Stage = Box<dyn FnOnce() -> Result<(Vec<PathBuf>, TempRun), String>>;

pub struct DragOutcome {
    /// 받는 쪽이 복사해 갔다고 답했는가
    pub copied: bool,
    /// 풀면서 만든 임시 폴더 (받는 쪽이 복사를 마칠 때까지 지우면 안 됨)
    pub run: Option<TempRun>,
    /// 풀다가 난 오류
    pub error: Option<String>,
}

#[cfg(not(windows))]
pub fn drag_out(_stage: Stage) -> Option<DragOutcome> {
    None
}

#[cfg(windows)]
pub fn drag_out(stage: Stage) -> Option<DragOutcome> {
    win::drag_out(stage)
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::rc::Rc;
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::{FORMATETC, STGMEDIUM};
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT};
    use windows_sys::Win32::System::Ole::{DoDragDrop, OleInitialize};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows_sys::Win32::UI::Shell::SHCreateStdEnumFmtEtc;

    #[allow(clippy::upper_case_acronyms)]
    type HRESULT = i32;
    const S_OK: HRESULT = 0;
    const E_NOINTERFACE: HRESULT = 0x8000_4002u32 as i32;
    const E_NOTIMPL: HRESULT = 0x8000_4001u32 as i32;
    const E_FAIL: HRESULT = 0x8000_4005u32 as i32;
    const DV_E_FORMATETC: HRESULT = 0x8004_0064u32 as i32;
    const DV_E_TYMED: HRESULT = 0x8004_0069u32 as i32;
    const OLE_E_ADVISENOTSUPPORTED: HRESULT = 0x8004_0003u32 as i32;
    const DATA_S_SAMEFORMATETC: HRESULT = 0x0004_0130;
    const DRAGDROP_S_DROP: HRESULT = 0x0004_0100;
    const DRAGDROP_S_CANCEL: HRESULT = 0x0004_0101;
    const DRAGDROP_S_USEDEFAULTCURSORS: HRESULT = 0x0004_0102;
    const CF_HDROP: u16 = 15;
    const TYMED_HGLOBAL: u32 = 1;
    const DVASPECT_CONTENT: u32 = 1;
    const DATADIR_GET: u32 = 1;
    const MK_LBUTTON: u32 = 1;
    const DROPEFFECT_COPY: u32 = 1;

    const IID_IUNKNOWN: GUID = GUID { data1: 0, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
    const IID_IDATAOBJECT: GUID = GUID { data1: 0x0000010e, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
    const IID_IDROPSOURCE: GUID = GUID { data1: 0x00000121, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };

    fn same(a: &GUID, b: &GUID) -> bool {
        a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
    }

    struct Shared {
        stage: RefCell<Option<Stage>>,
        files: RefCell<Option<Result<Vec<PathBuf>, String>>>,
        run: RefCell<Option<TempRun>>,
    }

    impl Shared {
        fn ensure(&self) -> Result<Vec<PathBuf>, String> {
            if let Some(r) = &*self.files.borrow() {
                return r.clone();
            }
            let f = self.stage.borrow_mut().take();
            // 놓은 곳에 건넬 파일을 푸는 동안은 모래시계 포인터 (큰 파일은 몇 초 걸림)
            // SAFETY: 시스템 기본 포인터를 불러와 지금 포인터로 정할 뿐
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::{LoadCursorW, SetCursor, IDC_WAIT};
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_WAIT));
            }
            let r = match f {
                Some(f) => match f() {
                    Ok((paths, run)) => {
                        *self.run.borrow_mut() = Some(run);
                        Ok(paths.into_iter().map(|p| crate::platform::external_path(&p)).collect())
                    }
                    Err(e) => Err(e),
                },
                None => Err(crate::t!("풀 항목이 없어요").into()),
            };
            *self.files.borrow_mut() = Some(r.clone());
            r
        }
    }

    // ---- IDataObject
    #[repr(C)]
    struct DataVtbl {
        query_interface: unsafe extern "system" fn(*mut DataObj, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut DataObj) -> u32,
        release: unsafe extern "system" fn(*mut DataObj) -> u32,
        get_data: unsafe extern "system" fn(*mut DataObj, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
        get_data_here: unsafe extern "system" fn(*mut DataObj, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
        query_get_data: unsafe extern "system" fn(*mut DataObj, *const FORMATETC) -> HRESULT,
        get_canonical: unsafe extern "system" fn(*mut DataObj, *const FORMATETC, *mut FORMATETC) -> HRESULT,
        set_data: unsafe extern "system" fn(*mut DataObj, *const FORMATETC, *const STGMEDIUM, i32) -> HRESULT,
        enum_format: unsafe extern "system" fn(*mut DataObj, u32, *mut *mut c_void) -> HRESULT,
        d_advise: unsafe extern "system" fn(*mut DataObj, *const FORMATETC, u32, *mut c_void, *mut u32) -> HRESULT,
        d_unadvise: unsafe extern "system" fn(*mut DataObj, u32) -> HRESULT,
        enum_d_advise: unsafe extern "system" fn(*mut DataObj, *mut *mut c_void) -> HRESULT,
    }

    #[repr(C)]
    struct DataObj {
        vtbl: *const DataVtbl,
        refs: Cell<u32>,
        shared: Rc<Shared>,
    }

    fn fmt() -> FORMATETC {
        FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT, lindex: -1, tymed: TYMED_HGLOBAL }
    }

    unsafe extern "system" fn d_qi(this: *mut DataObj, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        unsafe {
            let id = &*iid;
            if same(id, &IID_IUNKNOWN) || same(id, &IID_IDATAOBJECT) {
                d_addref(this);
                *out = this as *mut c_void;
                S_OK
            } else {
                *out = std::ptr::null_mut();
                E_NOINTERFACE
            }
        }
    }
    unsafe extern "system" fn d_addref(this: *mut DataObj) -> u32 {
        unsafe {
            let c = (*this).refs.get() + 1;
            (*this).refs.set(c);
            c
        }
    }
    unsafe extern "system" fn d_release(this: *mut DataObj) -> u32 {
        unsafe {
            let c = (*this).refs.get() - 1;
            (*this).refs.set(c);
            if c == 0 {
                drop(Box::from_raw(this));
            }
            c
        }
    }
    unsafe extern "system" fn d_get_data(this: *mut DataObj, f: *const FORMATETC, m: *mut STGMEDIUM) -> HRESULT {
        // 끌어다 놓는 순간 파일을 꺼낸다(긴 작업). 패닉이 윈도우(OLE)를 지나가면 되감을 수 없어 프로세스가 끝나므로 여기서 잡아 실패로 돌려준다
        crate::diag::ffi_guard(E_FAIL, || unsafe { d_get_data_body(this, f, m) }).0
    }
    unsafe fn d_get_data_body(this: *mut DataObj, f: *const FORMATETC, m: *mut STGMEDIUM) -> HRESULT {
        unsafe {
            let f = &*f;
            if f.cfFormat != CF_HDROP {
                return DV_E_FORMATETC;
            }
            if f.tymed & TYMED_HGLOBAL == 0 {
                return DV_E_TYMED;
            }
            let files = match (*this).shared.ensure() {
                Ok(v) if !v.is_empty() => v,
                _ => return E_FAIL,
            };
            // DROPFILES(20바이트) + 경로들(UTF-16, 각각 널로 끝) + 마지막 널
            let mut wide: Vec<u16> = Vec::new();
            for p in &files {
                wide.extend(p.as_os_str().encode_wide());
                wide.push(0);
            }
            wide.push(0);
            let bytes = 20 + wide.len() * 2;
            let h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes);
            if h.is_null() {
                return E_FAIL;
            }
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return E_FAIL;
            }
            *(p as *mut u32) = 20; // pFiles
            *(p.add(16) as *mut u32) = 1; // fWide
            std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, p.add(20), wide.len() * 2);
            GlobalUnlock(h);
            let m = &mut *m;
            m.tymed = TYMED_HGLOBAL;
            m.u.hGlobal = h;
            m.pUnkForRelease = std::ptr::null_mut();
            S_OK
        }
    }
    unsafe extern "system" fn d_get_data_here(_: *mut DataObj, _: *const FORMATETC, _: *mut STGMEDIUM) -> HRESULT {
        E_NOTIMPL
    }
    unsafe extern "system" fn d_query(_: *mut DataObj, f: *const FORMATETC) -> HRESULT {
        unsafe {
            let f = &*f;
            if f.cfFormat != CF_HDROP {
                DV_E_FORMATETC
            } else if f.tymed & TYMED_HGLOBAL == 0 {
                DV_E_TYMED
            } else {
                S_OK
            }
        }
    }
    unsafe extern "system" fn d_canonical(_: *mut DataObj, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        unsafe {
            (*out).ptd = std::ptr::null_mut();
        }
        DATA_S_SAMEFORMATETC
    }
    unsafe extern "system" fn d_set_data(_: *mut DataObj, _: *const FORMATETC, _: *const STGMEDIUM, _: i32) -> HRESULT {
        E_NOTIMPL
    }
    unsafe extern "system" fn d_enum(_: *mut DataObj, dir: u32, out: *mut *mut c_void) -> HRESULT {
        unsafe {
            if dir != DATADIR_GET {
                return E_NOTIMPL;
            }
            let f = fmt();
            SHCreateStdEnumFmtEtc(1, &f, out as *mut _)
        }
    }
    unsafe extern "system" fn d_advise(_: *mut DataObj, _: *const FORMATETC, _: u32, _: *mut c_void, _: *mut u32) -> HRESULT {
        OLE_E_ADVISENOTSUPPORTED
    }
    unsafe extern "system" fn d_unadvise(_: *mut DataObj, _: u32) -> HRESULT {
        OLE_E_ADVISENOTSUPPORTED
    }
    unsafe extern "system" fn d_enum_advise(_: *mut DataObj, _: *mut *mut c_void) -> HRESULT {
        OLE_E_ADVISENOTSUPPORTED
    }

    static DATA_VTBL: DataVtbl = DataVtbl {
        query_interface: d_qi,
        add_ref: d_addref,
        release: d_release,
        get_data: d_get_data,
        get_data_here: d_get_data_here,
        query_get_data: d_query,
        get_canonical: d_canonical,
        set_data: d_set_data,
        enum_format: d_enum,
        d_advise,
        d_unadvise,
        enum_d_advise: d_enum_advise,
    };

    // ---- IDropSource
    #[repr(C)]
    struct SrcVtbl {
        query_interface: unsafe extern "system" fn(*mut SrcObj, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut SrcObj) -> u32,
        release: unsafe extern "system" fn(*mut SrcObj) -> u32,
        query_continue: unsafe extern "system" fn(*mut SrcObj, i32, u32) -> HRESULT,
        give_feedback: unsafe extern "system" fn(*mut SrcObj, u32) -> HRESULT,
    }
    #[repr(C)]
    struct SrcObj {
        vtbl: *const SrcVtbl,
        refs: Cell<u32>,
    }
    unsafe extern "system" fn s_qi(this: *mut SrcObj, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        unsafe {
            let id = &*iid;
            if same(id, &IID_IUNKNOWN) || same(id, &IID_IDROPSOURCE) {
                s_addref(this);
                *out = this as *mut c_void;
                S_OK
            } else {
                *out = std::ptr::null_mut();
                E_NOINTERFACE
            }
        }
    }
    unsafe extern "system" fn s_addref(this: *mut SrcObj) -> u32 {
        unsafe {
            let c = (*this).refs.get() + 1;
            (*this).refs.set(c);
            c
        }
    }
    unsafe extern "system" fn s_release(this: *mut SrcObj) -> u32 {
        unsafe {
            let c = (*this).refs.get() - 1;
            (*this).refs.set(c);
            if c == 0 {
                drop(Box::from_raw(this));
            }
            c
        }
    }
    unsafe extern "system" fn s_continue(_: *mut SrcObj, esc: i32, keys: u32) -> HRESULT {
        if esc != 0 {
            DRAGDROP_S_CANCEL
        } else if keys & MK_LBUTTON == 0 {
            // 우리 창 위에 도로 놓으면 조용히 취소: 풀지도 않고, 「어떻게 할까요?」·「꺼냈어요」도 띄우지 않는다
            if over_own_window() { DRAGDROP_S_CANCEL } else { DRAGDROP_S_DROP }
        } else {
            S_OK
        }
    }

    /// 마우스 포인터 아래 창이 이 프로그램의 창인가
    fn over_own_window() -> bool {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetCursorPos, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT};
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: 출력 버퍼만 넘기는 조회 함수들
        unsafe {
            if GetCursorPos(&mut pt) == 0 {
                return false;
            }
            let w = WindowFromPoint(pt);
            if w.is_null() {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(GetAncestor(w, GA_ROOT), &mut pid);
            pid == std::process::id()
        }
    }
    unsafe extern "system" fn s_feedback(_: *mut SrcObj, _: u32) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
    static SRC_VTBL: SrcVtbl = SrcVtbl { query_interface: s_qi, add_ref: s_addref, release: s_release, query_continue: s_continue, give_feedback: s_feedback };

    pub fn drag_out(stage: Stage) -> Option<DragOutcome> {
        let shared = Rc::new(Shared { stage: RefCell::new(Some(stage)), files: RefCell::new(None), run: RefCell::new(None) });
        unsafe {
            OleInitialize(std::ptr::null());
            let data = Box::into_raw(Box::new(DataObj { vtbl: &DATA_VTBL, refs: Cell::new(1), shared: shared.clone() }));
            let src = Box::into_raw(Box::new(SrcObj { vtbl: &SRC_VTBL, refs: Cell::new(1) }));
            ReleaseCapture(); // winit 이 쥐고 있는 마우스 캡처를 놓아야 OLE 가 가져갈 수 있음
            let mut effect = 0u32;
            let hr = DoDragDrop(data as *mut c_void, src as *mut c_void, DROPEFFECT_COPY, &mut effect);
            d_release(data);
            s_release(src);
            let copied = hr == DRAGDROP_S_DROP && effect != 0;
            let error = match &*shared.files.borrow() {
                Some(Err(e)) => Some(e.clone()),
                _ => None,
            };
            if hr < 0 && error.is_none() {
                return None;
            }
            let run = shared.run.borrow_mut().take();
            Some(DragOutcome { copied, run, error })
        }
    }
}
