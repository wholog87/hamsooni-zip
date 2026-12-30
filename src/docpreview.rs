//! 문서 미리 보기 도우미. 상세 모드, 기본 꺼짐. 별도 프로세스. 통신 없음.
//! 이미 깔린 미리 보기만 부르고, 매크로·실행 문서는 열지 않는다.
use std::path::Path;
use std::process::{Child, Command};

use crate::t;

/// 미리 보기를 허용하는 정적 문서 (매크로 형식은 제외). hwp 는 한글 처리기가 32비트라 이 창에서 못 불러서 뺌.
pub fn is_doc(name: &str) -> bool {
    let ext = crate::openwith::ext_of(name);
    matches!(ext.as_str(), "pdf" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "hwpx" | "xps" | "oxps" | "rtf")
}

pub fn spawn_host(file: &Path) -> Result<Child, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let real = crate::platform::external_path(file);
    Command::new(exe).arg("--preview-host").arg(real).spawn().map_err(|e| e.to_string())
}

/// `--preview-host` 진입. 끝나면 종료 코드.
pub fn run_host(_file: &Path) -> i32 {
    #[cfg(windows)]
    {
        run_host_windows(_file)
    }
    #[cfg(not(windows))]
    {
        eprintln!("{}", t!("문서 미리 보기는 윈도우에서만 쓸 수 있어요"));
        1
    }
}

#[cfg(windows)]
fn run_host_windows(file: &Path) -> i32 {
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, LoadCursorW, MessageBoxW, RegisterClassW,
        ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, IDC_ARROW, MB_ICONINFORMATION, MB_OK, MSG, SW_SHOW, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn msg_box(body: &str) {
        let t = wide(t!("문서 미리 보기"));
        let b = wide(body);
        unsafe { MessageBoxW(std::ptr::null_mut(), b.as_ptr(), t.as_ptr(), MB_OK | MB_ICONINFORMATION) };
    }

    if !file.is_file() {
        msg_box(t!("이 문서를 미리 볼 프로그램이 없어요. 연결 프로그램으로 열어 보세요"));
        return 2;
    }
    if lookup_handler_clsid(file).is_none() {
        msg_box(t!("이 문서를 미리 볼 프로그램이 없어요. 연결 프로그램으로 열어 보세요"));
        return 2;
    }

    let _ = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    struct Uninit;
    impl Drop for Uninit {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let _u = Uninit;

    let class = wide("HamsooniZipPreviewHost");
    let wnd = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(host_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: std::ptr::null_mut(),
        hIcon: std::ptr::null_mut(),
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
    };
    unsafe { RegisterClassW(&wnd) };
    let title = wide(t!("문서 미리 보기"));
    let hwnd = unsafe {
        CreateWindowExW(0, class.as_ptr(), title.as_ptr(), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 900, 700, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null())
    };
    if hwnd.is_null() {
        msg_box(t!("이 문서를 미리 볼 프로그램이 없어요. 연결 프로그램으로 열어 보세요"));
        return 2;
    }

    match attach_handler(hwnd, file) {
        Ok(h) => unsafe { HOST.0 = h },
        Err(_) => {
            msg_box(t!("이 문서를 미리 볼 프로그램이 없어요. 연결 프로그램으로 열어 보세요"));
            unsafe { DestroyWindow(hwnd) };
            return 2;
        }
    }
    unsafe { ShowWindow(hwnd, SW_SHOW) };
    let mut msg = MSG { hwnd: std::ptr::null_mut(), message: 0, wParam: 0, lParam: 0, time: 0, pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 } };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    detach_handler();
    0
}

#[cfg(windows)]
static mut HOST: HandlerSlot = HandlerSlot(std::ptr::null_mut());

#[cfg(windows)]
struct HandlerSlot(*mut Handler);

#[cfg(windows)]
unsafe impl Send for HandlerSlot {}

#[cfg(windows)]
#[repr(C)]
struct Handler {
    vtbl: *const HandlerVtbl,
}
#[cfg(windows)]
#[repr(C)]
struct HandlerVtbl {
    query_interface: unsafe extern "system" fn(*mut Handler, *const windows_sys::core::GUID, *mut *mut core::ffi::c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut Handler) -> u32,
    release: unsafe extern "system" fn(*mut Handler) -> u32,
    set_window: unsafe extern "system" fn(*mut Handler, windows_sys::Win32::Foundation::HWND, *const windows_sys::Win32::Foundation::RECT) -> i32,
    set_rect: unsafe extern "system" fn(*mut Handler, *const windows_sys::Win32::Foundation::RECT) -> i32,
    do_preview: unsafe extern "system" fn(*mut Handler) -> i32,
    unload: unsafe extern "system" fn(*mut Handler) -> i32,
    set_focus: unsafe extern "system" fn(*mut Handler) -> i32,
    query_focus: unsafe extern "system" fn(*mut Handler, *mut windows_sys::Win32::Foundation::HWND) -> i32,
    translate_accelerator: unsafe extern "system" fn(*mut Handler, *const core::ffi::c_void) -> i32,
}

#[cfg(windows)]
unsafe extern "system" fn host_wndproc(hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, w: windows_sys::Win32::Foundation::WPARAM, l: windows_sys::Win32::Foundation::LPARAM) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, GetClientRect, PostQuitMessage, WM_DESTROY, WM_SIZE};
    if msg == WM_SIZE {
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetClientRect(hwnd, &mut rc) };
        let p = unsafe { HOST.0 };
        if !p.is_null() {
            unsafe { ((*(*p).vtbl).set_rect)(p, &rc) };
        }
    }
    if msg == WM_DESTROY {
        detach_handler();
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

#[cfg(windows)]
fn detach_handler() {
    unsafe {
        let p = HOST.0;
        HOST.0 = std::ptr::null_mut();
        if !p.is_null() {
            ((*(*p).vtbl).unload)(p);
            ((*(*p).vtbl).release)(p);
        }
    }
}

/// IPreviewHandler 번호. 레지스트리 shellex 열쇠 이름도 이 값이다
#[cfg(any(windows, test))]
const IID_PREVIEW_HANDLER: u128 = 0x8895b1c6_b41f_4c1c_a562_0d564250836f;
/// IInitializeWithFile 번호
#[cfg(any(windows, test))]
const IID_INIT_WITH_FILE: u128 = 0xb7d14566_0509_4cce_a71f_0a554233bd9b;

/// 처리기 열쇠 이름: `<뿌리>\shellex\{IPreviewHandler}`
#[cfg(any(windows, test))]
fn shellex_key(root: &str) -> String {
    let g = IID_PREVIEW_HANDLER;
    format!("{root}\\shellex\\{{{:08x}-{:04x}-{:04x}-{:04x}-{:012x}}}", (g >> 96) as u32, (g >> 80) as u16, (g >> 64) as u16, (g >> 48) as u16, g & 0xffff_ffff_ffff)
}

/// 처리기 열쇠를 보는 순서. 윈도우 연결 배열처럼 구체적인 곳부터: 확장자 열쇠, 그 값이 가리키는 ProgID, SystemFileAssociations
#[cfg(any(windows, test))]
fn shellex_keys(ext: &str, progid: Option<&str>) -> Vec<String> {
    let mut v = vec![shellex_key(&format!(".{ext}"))];
    if let Some(p) = progid.map(str::trim).filter(|p| !p.is_empty()) {
        v.push(shellex_key(p));
    }
    v.push(shellex_key(&format!("SystemFileAssociations\\.{ext}")));
    v
}

#[cfg(windows)]
fn reg_default(sub: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ};
    let key: Vec<u16> = sub.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = [0u16; 260];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { crate::regquery::query_value(HKEY_CLASSES_ROOT, key.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
    if r != 0 {
        return None;
    }
    let n = (size as usize / 2).saturating_sub(1).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]).trim().to_string())
}

#[cfg(windows)]
fn lookup_handler_clsid(file: &Path) -> Option<String> {
    let ext = crate::openwith::ext_of(&file.to_string_lossy());
    if ext.is_empty() {
        return None;
    }
    let progid = reg_default(&format!(".{ext}"));
    shellex_keys(&ext, progid.as_deref()).iter().filter_map(|k| reg_default(k)).find(|s| s.len() >= 38 && s.starts_with('{'))
}

#[cfg(windows)]
fn parse_guid(s: &str) -> Option<windows_sys::core::GUID> {
    let s = s.trim().trim_matches('{').trim_end_matches('}');
    let mut p = s.split('-');
    let a = u32::from_str_radix(p.next()?, 16).ok()?;
    let b = u16::from_str_radix(p.next()?, 16).ok()?;
    let c = u16::from_str_radix(p.next()?, 16).ok()?;
    let d = p.next()?;
    let rest = p.next()?;
    if d.len() != 4 || rest.len() != 12 {
        return None;
    }
    let mut data4 = [0u8; 8];
    data4[0] = u8::from_str_radix(&d[0..2], 16).ok()?;
    data4[1] = u8::from_str_radix(&d[2..4], 16).ok()?;
    for i in 0..6 {
        data4[2 + i] = u8::from_str_radix(&rest[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(windows_sys::core::GUID { data1: a, data2: b, data3: c, data4 })
}

#[cfg(windows)]
fn attach_handler(hwnd: windows_sys::Win32::Foundation::HWND, file: &Path) -> Result<*mut Handler, ()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_LOCAL_SERVER, CLSCTX_INPROC_SERVER};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
    use windows_sys::core::GUID;

    const IID_HANDLER: GUID = GUID::from_u128(IID_PREVIEW_HANDLER);
    const IID_INIT_FILE: GUID = GUID::from_u128(IID_INIT_WITH_FILE);

    #[repr(C)]
    struct InitFile {
        vtbl: *const InitFileVtbl,
    }
    #[repr(C)]
    struct InitFileVtbl {
        query_interface: unsafe extern "system" fn(*mut InitFile, *const GUID, *mut *mut core::ffi::c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut InitFile) -> u32,
        release: unsafe extern "system" fn(*mut InitFile) -> u32,
        initialize: unsafe extern "system" fn(*mut InitFile, *const u16, u32) -> i32,
    }

    let clsid = parse_guid(&lookup_handler_clsid(file).ok_or(())?).ok_or(())?;
    let mut handler: *mut Handler = std::ptr::null_mut();
    let mut hr = unsafe { CoCreateInstance(&clsid, std::ptr::null_mut(), CLSCTX_LOCAL_SERVER, &IID_HANDLER, &mut handler as *mut _ as *mut _) };
    if hr < 0 || handler.is_null() {
        hr = unsafe { CoCreateInstance(&clsid, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_HANDLER, &mut handler as *mut _ as *mut _) };
    }
    if hr < 0 || handler.is_null() {
        return Err(());
    }
    // 파일로 초기화
    let mut init: *mut InitFile = std::ptr::null_mut();
    let qi = unsafe { ((*(*handler).vtbl).query_interface)(handler, &IID_INIT_FILE, &mut init as *mut _ as *mut _) };
    if qi >= 0 && !init.is_null() {
        let wide: Vec<u16> = file.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        const STGM_READ: u32 = 0;
        let ir = unsafe { ((*(*init).vtbl).initialize)(init, wide.as_ptr(), STGM_READ) };
        unsafe { ((*(*init).vtbl).release)(init) };
        if ir < 0 {
            unsafe { ((*(*handler).vtbl).release)(handler) };
            return Err(());
        }
    } else {
        unsafe { ((*(*handler).vtbl).release)(handler) };
        return Err(());
    }
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetClientRect(hwnd, &mut rc) };
    if unsafe { ((*(*handler).vtbl).set_window)(handler, hwnd, &rc) } < 0 {
        unsafe { ((*(*handler).vtbl).release)(handler) };
        return Err(());
    }
    if unsafe { ((*(*handler).vtbl).do_preview)(handler) } < 0 {
        unsafe { ((*(*handler).vtbl).unload)(handler) };
        unsafe { ((*(*handler).vtbl).release)(handler) };
        return Err(());
    }
    Ok(handler)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_static_docs_not_macros() {
        assert!(is_doc("보고서.PDF"));
        assert!(is_doc("a/b/c.docx"));
        assert!(is_doc("표.XLSX"));
        assert!(is_doc("발표.pptx"));
        assert!(is_doc("한글.hwpx"));
        assert!(!is_doc("매크로.docm"));
        assert!(!is_doc("매크로.xlsm"));
        assert!(!is_doc("old.doc"));
        assert!(!is_doc("clip.mp4"));
        assert!(!is_doc("사진.jpg"));
        assert!(!is_doc("run.exe"));
    }

    #[test]
    fn registry_key_and_interface_ids_are_the_standard_ones() {
        assert_eq!(shellex_key(".docx"), r".docx\shellex\{8895b1c6-b41f-4c1c-a562-0d564250836f}");
        assert_eq!(IID_PREVIEW_HANDLER, 0x8895b1c6_b41f_4c1c_a562_0d564250836f);
        assert_eq!(IID_INIT_WITH_FILE, 0xb7d14566_0509_4cce_a71f_0a554233bd9b);
    }

    #[test]
    fn handler_keys_go_from_extension_to_progid_to_system_associations() {
        const H: &str = r"\shellex\{8895b1c6-b41f-4c1c-a562-0d564250836f}";
        assert_eq!(
            shellex_keys("hwp", Some("Hwp.Document.120")),
            vec![format!(".hwp{H}"), format!("Hwp.Document.120{H}"), format!("SystemFileAssociations\\.hwp{H}")]
        );
        assert_eq!(shellex_keys("hwp", None), vec![format!(".hwp{H}"), format!("SystemFileAssociations\\.hwp{H}")]);
        assert_eq!(shellex_keys("hwp", Some("  ")).len(), 2, "빈 ProgID 는 건너뜀");
    }
}
