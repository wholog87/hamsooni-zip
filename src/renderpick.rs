//! 화면 그리기 순서
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Dx12,
    Warp,
    Glow,
}

impl Pick {
    pub fn as_str(self) -> &'static str {
        match self {
            Pick::Dx12 => "dx12",
            Pick::Warp => "warp",
            Pick::Glow => "glow",
        }
    }
}

/// `HZ_RENDERER=dx12|warp|glow` (대소문자·앞뒤 공백 무시). 다른 값은 없음으로 본다.
pub fn parse_env(s: &str) -> Option<Pick> {
    match s.trim().to_ascii_lowercase().as_str() {
        "dx12" => Some(Pick::Dx12),
        "warp" => Some(Pick::Warp),
        "glow" => Some(Pick::Glow),
        _ => None,
    }
}

pub fn from_env() -> Option<Pick> {
    std::env::var("HZ_RENDERER").ok().as_deref().and_then(parse_env)
}

/// 윈도우 기본 순서: DX12(장치) → WARP → OpenGL. 다른 체계는 OpenGL만.
/// `HZ_RENDERER`가 있으면 그 길만 쓴다. 윈도우가 아니면 dx12·warp는 OpenGL로 본다.
pub fn order(forced: Option<Pick>, windows: bool) -> Vec<Pick> {
    match (forced, windows) {
        (Some(p), true) => vec![p],
        (Some(_), false) => vec![Pick::Glow],
        (None, true) => vec![Pick::Dx12, Pick::Warp, Pick::Glow],
        (None, false) => vec![Pick::Glow],
    }
}

/// 실제로 해 볼 순서: DX12 는 먼저 주 화면 어댑터 하나만(참), 안 열리면 모든 어댑터로(거짓). 나머지는 그대로.
pub fn attempts(order: &[Pick]) -> Vec<(Pick, bool)> {
    let mut v = Vec::new();
    for &p in order {
        if p == Pick::Dx12 {
            v.push((p, true));
        }
        v.push((p, false));
    }
    v
}

static FORCED: AtomicBool = AtomicBool::new(false);
static BLANK: AtomicBool = AtomicBool::new(false);
static OK: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicU8 = AtomicU8::new(0);

pub fn arm(forced: bool) {
    FORCED.store(forced, Ordering::Relaxed);
    BLANK.store(false, Ordering::Relaxed);
    OK.store(false, Ordering::Relaxed);
    FRAMES.store(0, Ordering::Relaxed);
}

pub fn forced() -> bool {
    FORCED.load(Ordering::Relaxed)
}

pub fn blank_fallback_requested() -> bool {
    BLANK.swap(false, Ordering::Relaxed)
}

pub fn maybe_blank_fallback(frame: &eframe::Frame, ctx: &eframe::egui::Context) {
    if forced() {
        return;
    }
    #[cfg(windows)]
    win::check(frame, ctx);
    #[cfg(not(windows))]
    {
        let _ = (frame, ctx);
    }
}

pub fn log_presented(cc: &eframe::CreationContext<'_>) {
    hamsooni_zip::diag::write_renderer(&presented_line(cc));
}

fn presented_line(cc: &eframe::CreationContext<'_>) -> String {
    #[cfg(windows)]
    if let Some(rs) = cc.wgpu_render_state.as_ref() {
        let cpu = rs.adapter.get_info().device_type == wgpu::DeviceType::Cpu;
        return format!("backend={}", if cpu { "warp" } else { "dx12" });
    }
    let _ = cc;
    "backend=glow".to_string()
}

#[cfg(windows)]
mod win {
    use super::{BLANK, FORCED, FRAMES, OK};
    use eframe::egui;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
        ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows_sys::Win32::Graphics::Gdi::HDC;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
    #[link(name = "user32")]
    extern "system" {
        fn PrintWindow(hwnd: HWND, hdcblt: HDC, nflags: u32) -> i32;
    }

    const PW_RENDERFULLCONTENT: u32 = 2;

    pub fn check(frame: &eframe::Frame, ctx: &eframe::egui::Context) {
        if FORCED.load(Ordering::Relaxed) || OK.load(Ordering::Relaxed) {
            return;
        }
        if std::env::var_os("HZ_UI_MOUSE").is_some() || std::env::var_os("HZ_UI_AUDIT").is_some() {
            return;
        }
        let n = FRAMES.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        if n < 8 {
            ctx.request_repaint();
            return;
        }
        let Ok(h) = frame.window_handle() else { return };
        let RawWindowHandle::Win32(w) = h.as_raw() else { return };
        let hwnd = w.hwnd.get() as HWND;
        match client_span(hwnd) {
            Some(0) => {
                // 픽셀을 읽지 못하면 다음 길로 넘기지 않는다
            }
            Some(span) if span <= 3 => {
                BLANK.store(true, Ordering::Relaxed);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(_) => OK.store(true, Ordering::Relaxed),
            None => {}
        }
    }

    /// 고객 영역 샘플의 (최댓값-최솟값). 읽지 못하면 None, 유효 픽셀이 너무 적으면 Some(0)이 아니라 None.
    fn client_span(hwnd: HWND) -> Option<u8> {
        unsafe {
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetClientRect(hwnd, &mut rc) == 0 {
                return None;
            }
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            if w < 64 || h < 64 {
                return None;
            }
            let hdc = GetDC(hwnd);
            if hdc.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(hdc);
            if mem.is_null() {
                ReleaseDC(hwnd, hdc);
                return None;
            }
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            if bmp.is_null() {
                DeleteDC(mem);
                ReleaseDC(hwnd, hdc);
                return None;
            }
            let old = SelectObject(mem, bmp as HGDIOBJ);
            let ok = PrintWindow(hwnd, mem, PW_RENDERFULLCONTENT) != 0;
            let mut span = None;
            if ok {
                let mut info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        biSizeImage: 0,
                        biXPelsPerMeter: 0,
                        biYPelsPerMeter: 0,
                        biClrUsed: 0,
                        biClrImportant: 0,
                    },
                    bmiColors: [Default::default()],
                };
                let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
                let got = GetDIBits(mem, bmp, 0, h as u32, buf.as_mut_ptr() as *mut _, &mut info, DIB_RGB_COLORS);
                if got != 0 {
                    let mut minv = 255u8;
                    let mut maxv = 0u8;
                    let mut n = 0u32;
                    for iy in 0..8 {
                        for ix in 0..12 {
                            let x = ((w as i64 * ix as i64 + w as i64 / 2) / 12) as i32;
                            let y = ((h as i64 * iy as i64 + h as i64 / 2) / 8) as i32;
                            if x < 0 || y < 0 || x >= w || y >= h {
                                continue;
                            }
                            let i = ((y as usize) * (w as usize) + (x as usize)) * 4;
                            let b = buf[i];
                            let g = buf[i + 1];
                            let r = buf[i + 2];
                            let v = r.max(g).max(b);
                            minv = minv.min(v);
                            maxv = maxv.max(v);
                            n += 1;
                        }
                    }
                    if n >= 20 {
                        span = Some(maxv.saturating_sub(minv));
                    }
                }
            }
            SelectObject(mem, old);
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(mem);
            ReleaseDC(hwnd, hdc);
            span
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_env_accepts_known_values() {
        assert_eq!(parse_env("dx12"), Some(Pick::Dx12));
        assert_eq!(parse_env("DX12"), Some(Pick::Dx12));
        assert_eq!(parse_env(" dx12 "), Some(Pick::Dx12));
        assert_eq!(parse_env("warp"), Some(Pick::Warp));
        assert_eq!(parse_env("WARP"), Some(Pick::Warp));
        assert_eq!(parse_env("glow"), Some(Pick::Glow));
        assert_eq!(parse_env("Glow"), Some(Pick::Glow));
    }

    #[test]
    fn parse_env_rejects_unknown() {
        assert_eq!(parse_env(""), None);
        assert_eq!(parse_env("gl"), None);
        assert_eq!(parse_env("vulkan"), None);
        assert_eq!(parse_env("dx11"), None);
        assert_eq!(parse_env("wgpu"), None);
    }

    #[test]
    fn windows_default_order_is_dx12_then_warp_then_glow() {
        assert_eq!(order(None, true), vec![Pick::Dx12, Pick::Warp, Pick::Glow]);
    }

    #[test]
    fn non_windows_default_is_glow_only() {
        assert_eq!(order(None, false), vec![Pick::Glow]);
    }

    #[test]
    fn env_forces_one_pick_on_windows() {
        assert_eq!(order(Some(Pick::Dx12), true), vec![Pick::Dx12]);
        assert_eq!(order(Some(Pick::Warp), true), vec![Pick::Warp]);
        assert_eq!(order(Some(Pick::Glow), true), vec![Pick::Glow]);
    }

    #[test]
    fn env_dx12_or_warp_becomes_glow_off_windows() {
        assert_eq!(order(Some(Pick::Dx12), false), vec![Pick::Glow]);
        assert_eq!(order(Some(Pick::Warp), false), vec![Pick::Glow]);
        assert_eq!(order(Some(Pick::Glow), false), vec![Pick::Glow]);
    }

    // (순서 유지): DX12 는 주 화면 어댑터 하나 → 모든 어댑터 → WARP → OpenGL
    #[test]
    fn attempts_try_first_adapter_then_all_then_warp_then_glow() {
        assert_eq!(
            attempts(&order(None, true)),
            vec![(Pick::Dx12, true), (Pick::Dx12, false), (Pick::Warp, false), (Pick::Glow, false)]
        );
        assert_eq!(attempts(&order(Some(Pick::Dx12), true)), vec![(Pick::Dx12, true), (Pick::Dx12, false)]);
        assert_eq!(attempts(&order(Some(Pick::Warp), true)), vec![(Pick::Warp, false)]);
        assert_eq!(attempts(&order(None, false)), vec![(Pick::Glow, false)]);
    }
}
