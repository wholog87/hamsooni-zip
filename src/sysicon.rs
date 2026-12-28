//! 윈도우 파일 아이콘 (M): 확장자별 시스템 아이콘을 한 번만 받아 메모리에 둔다.
//! - SHGetFileInfoW + SHGFI_USEFILEATTRIBUTES: 실제 파일을 열지 않고 "확장자 → 연결된 아이콘"만 묻는다.
//! - 화면에 보이는 줄에서만 불리고(표가 보이는 줄만 그림), 결과는 확장자당 한 장(16 또는 32px)으로 캐시.
//! - 못 받으면 None → 기존 배지로 그린다. 분할 조각은 늘 배지(1/n 표시 유지).
use eframe::egui;
use std::cell::RefCell;
use std::collections::HashMap;

/// 캐시 상한 (넘으면 비우고 다시 채움: 확장자 하나당 4KB 안쪽)
const CAP: usize = 400;

thread_local! {
    static CACHE: RefCell<HashMap<(String, bool), Option<egui::TextureHandle>>> = RefCell::new(HashMap::new());
}

/// 확장자(소문자) 또는 폴더의 아이콘. ext 는 압축 안 이름에서 왔을 수 있으므로 짧은 영숫자만 받는다.
pub fn get(ctx: &egui::Context, is_dir: bool, ext: &str) -> Option<egui::TextureHandle> {
    if std::env::var_os("HZ_NO_SYSICON").is_some() {
        return None;
    }
    let key = if is_dir {
        String::from("/dir")
    } else {
        if ext.len() > 16 || !ext.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return None;
        }
        ext.to_ascii_lowercase()
    };
    let large = ctx.pixels_per_point() > 1.3;
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(v) = c.get(&(key.clone(), large)) {
            return v.clone();
        }
        if c.len() >= CAP {
            c.clear();
        }
        let tex = load(&key, is_dir, large).map(|img| ctx.load_texture(format!("sysicon-{key}-{large}"), img, egui::TextureOptions::LINEAR));
        c.insert((key, large), tex.clone());
        tex
    })
}

#[cfg(windows)]
fn load(key: &str, is_dir: bool, large: bool) -> Option<egui::ColorImage> {
    use std::sync::Once;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::Shell::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

    static COM: Once = Once::new();
    COM.call_once(|| unsafe {
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32); // 이미 초기화돼 있으면 그대로
    });
    let name = if is_dir { "folder".to_string() } else if key.is_empty() { "file".to_string() } else { format!("file.{key}") };
    let wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let attr = if is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let flags = SHGFI_ICON | SHGFI_USEFILEATTRIBUTES | if large { SHGFI_LARGEICON } else { SHGFI_SMALLICON };
    let ok = unsafe { SHGetFileInfoW(wname.as_ptr(), attr, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, flags) };
    if ok == 0 || info.hIcon.is_null() {
        return None;
    }
    let hicon = info.hIcon;
    let mut ii: ICONINFO = unsafe { std::mem::zeroed() };
    let out = unsafe {
        if GetIconInfo(hicon, &mut ii) == 0 {
            None
        } else {
            let r = to_rgba(ii.hbmColor, ii.hbmMask);
            if !ii.hbmColor.is_null() {
                DeleteObject(ii.hbmColor as _);
            }
            if !ii.hbmMask.is_null() {
                DeleteObject(ii.hbmMask as _);
            }
            r
        }
    };
    unsafe { DestroyIcon(hicon) };
    out
}

#[cfg(windows)]
unsafe fn to_rgba(color: windows_sys::Win32::Graphics::Gdi::HBITMAP, mask: windows_sys::Win32::Graphics::Gdi::HBITMAP) -> Option<egui::ColorImage> {
    use windows_sys::Win32::Graphics::Gdi::*;
    if color.is_null() {
        return None; // 흑백 아이콘은 배지로
    }
    let mut bm: BITMAP = std::mem::zeroed();
    if GetObjectW(color as _, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _) == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight);
    if !(1..=256).contains(&w) || !(1..=256).contains(&h) {
        return None;
    }
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    if dc.is_null() {
        return None;
    }
    let read = |hbm: HBITMAP| -> Option<Vec<u8>> {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // 위에서 아래로
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let n = GetDIBits(dc, hbm, 0, h as u32, buf.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
        (n == h).then_some(buf)
    };
    let px = read(color);
    let mk = if mask.is_null() { None } else { read(mask) };
    DeleteDC(dc);
    let mut px = px?;
    let has_alpha = px.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        p.swap(0, 2); // BGRA → RGBA
        if !has_alpha {
            // 옛 아이콘: 마스크가 흰색이면 투명
            let transparent = mk.as_ref().is_some_and(|m| m[i * 4] != 0);
            p[3] = if transparent { 0 } else { 255 };
        }
    }
    Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px))
}

#[cfg(not(windows))]
fn load(_key: &str, _is_dir: bool, _large: bool) -> Option<egui::ColorImage> {
    None
}
