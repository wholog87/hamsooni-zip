//! 영상 미리 보기 장면. 윈도우 썸네일만 쓰고, 해독기는 넣지 않는다. 통신 없음.
use std::path::Path;
use std::time::Duration;

use crate::preview::Image;
use crate::t;

/// 이 크기(MB)를 넘으면 묻는다
pub const CONFIRM_MB_DEFAULT: u32 = 500;
/// 이보다 큰 영상은 미리 보지 않음
pub const SIZE_MB_MAX: u32 = 4096;
pub const TIMEOUT_S_DEFAULT: u8 = 3;
pub const TIMEOUT_S_MAX: u8 = 60;

pub fn is_video(name: &str) -> bool {
    let ext = name.rsplit(['/', '\\']).next().unwrap_or(name).rsplit_once('.').map(|(_, e)| e).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "mp4" | "m4v" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "mpg" | "mpeg" | "ts" | "m2ts" | "3gp" | "flv" | "asf")
}

pub fn confirm_bytes(mb: u32) -> u64 {
    u64::from(mb.clamp(1, SIZE_MB_MAX)) << 20
}

pub fn hard_bytes() -> u64 {
    u64::from(SIZE_MB_MAX) << 20
}

pub fn timeout_s(s: u8) -> u8 {
    s.clamp(1, TIMEOUT_S_MAX)
}

/// 파일에서 장면(RGBA)을 만든다. `timeout` 이 지나면 포기한다. 임시 파일은 호출 쪽이 지운다.
pub fn from_file(_path: &Path, _timeout: Duration) -> Result<Image, String> {
    #[cfg(windows)]
    {
        let path = _path.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(from_file_windows(&path));
        });
        match rx.recv_timeout(_timeout) {
            Ok(r) => r,
            Err(_) => Err(t!("영상 장면을 만드는 데 시간이 너무 오래 걸렸어요").into()),
        }
    }
    #[cfg(not(windows))]
    {
        Err(t!("영상 장면은 윈도우에서만 만들 수 있어요").into())
    }
}

#[cfg(windows)]
fn from_file_windows(path: &Path) -> Result<Image, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, BI_RGB};
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::Shell::SHCreateItemFromParsingName;
    use windows_sys::core::GUID;

    const IID: GUID = GUID { data1: 0xBCC18B79, data2: 0xBA16, data3: 0x442F, data4: [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B] };
    const SIIGBF_THUMBNAILONLY: u32 = 0x8;
    const SIIGBF_BIGGERSIZEOK: u32 = 0x1;
    const THUMB_SIDE: u32 = 512;

    #[repr(C)]
    struct Factory {
        vtbl: *const FactoryVtbl,
    }
    #[repr(C)]
    struct FactoryVtbl {
        query_interface: unsafe extern "system" fn(*mut Factory, *const GUID, *mut *mut core::ffi::c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut Factory) -> u32,
        release: unsafe extern "system" fn(*mut Factory) -> u32,
        get_image: unsafe extern "system" fn(*mut Factory, SIZE, u32, *mut windows_sys::Win32::Graphics::Gdi::HBITMAP) -> i32,
    }

    let _ = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    struct Uninit;
    impl Drop for Uninit {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let _u = Uninit;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut factory: *mut Factory = std::ptr::null_mut();
    let hr = unsafe { SHCreateItemFromParsingName(wide.as_ptr(), std::ptr::null_mut(), &IID, &mut factory as *mut _ as *mut _) };
    if hr < 0 || factory.is_null() {
        return Err(t!("이 영상에서 장면을 만들지 못했어요. 연결 프로그램으로 열어 보세요").into());
    }
    struct Release(*mut Factory);
    impl Drop for Release {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { ((*(*self.0).vtbl).release)(self.0) };
            }
        }
    }
    let factory = Release(factory);
    let mut hbm: windows_sys::Win32::Graphics::Gdi::HBITMAP = std::ptr::null_mut();
    let size = SIZE { cx: THUMB_SIDE as i32, cy: THUMB_SIDE as i32 };
    let hr = unsafe { ((*(*factory.0).vtbl).get_image)(factory.0, size, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK, &mut hbm) };
    if hr < 0 || hbm.is_null() {
        return Err(t!("이 영상에서 장면을 만들지 못했어요. 연결 프로그램으로 열어 보세요").into());
    }
    struct Bmp(windows_sys::Win32::Graphics::Gdi::HBITMAP);
    impl Drop for Bmp {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { DeleteObject(self.0) };
            }
        }
    }
    let bmp = Bmp(hbm);

    let mut bm: BITMAP = unsafe { std::mem::zeroed() };
    let n = unsafe { GetObjectW(bmp.0, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _) };
    if n == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return Err(t!("이 영상에서 장면을 만들지 못했어요. 연결 프로그램으로 열어 보세요").into());
    }
    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: bm.bmWidth,
        biHeight: -bm.bmHeight,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..unsafe { std::mem::zeroed() }
    };
    let mut bits = vec![0u8; w as usize * h as usize * 4];
    let hdc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
    if hdc.is_null() {
        return Err(t!("이 영상에서 장면을 만들지 못했어요. 연결 프로그램으로 열어 보세요").into());
    }
    let got = unsafe { GetDIBits(hdc, bmp.0, 0, h, bits.as_mut_ptr() as *mut _, &mut info, DIB_RGB_COLORS) };
    unsafe { DeleteDC(hdc) };
    if got == 0 {
        return Err(t!("이 영상에서 장면을 만들지 못했어요. 연결 프로그램으로 열어 보세요").into());
    }
    for px in bits.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255;
    }
    Ok(Image { width: w, height: h, rgba: bits, orig: (w, h) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn video_exts_and_limits() {
        assert!(is_video("영화.MP4"));
        assert!(is_video(r"a\\b\\c.mkv"));
        assert!(is_video("clip.webm"));
        assert!(!is_video("노래.mp3"));
        assert!(!is_video("사진.jpg"));
        assert_eq!(confirm_bytes(500), 500 << 20);
        assert_eq!(confirm_bytes(0), 1 << 20);
        assert_eq!(confirm_bytes(9_999), u64::from(SIZE_MB_MAX) << 20);
        assert_eq!(hard_bytes(), 4096 << 20);
        assert_eq!(timeout_s(0), 1);
        assert_eq!(timeout_s(3), 3);
        assert_eq!(timeout_s(99), 60);
    }

    #[test]
    fn from_file_times_out_or_explains_on_this_pc() {
        let p = PathBuf::from("no-such-video.mp4");
        let e = match from_file(&p, Duration::from_millis(50)) {
            Err(e) => e,
            Ok(_) => panic!("없는 파일이라 장면을 만들 수 없어야 함"),
        };
        assert!(!e.is_empty());
    }
}
