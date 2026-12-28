//! 프로그램·창 아이콘과 앱 안쪽 왼쪽 위 로고.
//! 픽셀은 `assets/icons/*.rgba`(무압축 RGBA) 로 넣어, 실행 파일 크기를 크게 불리지는 않게 한다.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

const LOGO32: &[u8] = include_bytes!("../assets/icons/logo32.rgba");
const LOGO128: &[u8] = include_bytes!("../assets/icons/logo128.rgba");
const APP128: &[u8] = include_bytes!("../assets/icons/app128.rgba");

fn load(ctx: &egui::Context, id: &'static str, rgba: &[u8], n: usize) -> TextureHandle {
    // data_mut 안에서 load_texture 를 부르면 Context 쓰기 잠금이 겹쳐 10초 후 패닉한다.
    let key = egui::Id::new(id);
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return t;
    }
    let img = ColorImage::from_rgba_unmultiplied([n, n], rgba);
    let t = ctx.load_texture(id, img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    t
}

/// 정보 창 숨은 그림 — 햄순이 사진 (WebP 800×600, 사진 정보 없음). MIT 에 들어가지 않음 (assets/easter/README.md)
pub const HAMSOONI_PHOTO: &[u8] = include_bytes!("../assets/easter/hamsooni.webp");

/// 햄순이 사진을 풀어 그림으로 (처음 열 때만, 실패하면 None — 그럼 아무것도 띄우지 않음)
pub fn photo_image() -> Option<ColorImage> {
    let img = image::load_from_memory_with_format(HAMSOONI_PHOTO, image::ImageFormat::WebP).ok()?.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

/// 화면 픽셀이 작으면 32×, 아니면 128× 로고. LINEAR 로 150% DPI 에서도 부드럽게.
pub fn texture(ctx: &egui::Context, small: bool) -> (TextureHandle, usize) {
    if small {
        (load(ctx, "hz-logo32", LOGO32, 32), 32)
    } else {
        (load(ctx, "hz-logo128", LOGO128, 128), 128)
    }
}

/// 창·작업 표시줄용 프로그램 아이콘 (128×128 RGBA).
pub fn window_icon() -> (Vec<u8>, u32, u32) {
    (APP128.to_vec(), 128, 128)
}

/// 예전 호출 호환: 배율은 무시하고 프로그램 아이콘을 돌려준다.
pub fn icon_rgba(_scale: u32) -> (Vec<u8>, u32, u32) {
    window_icon()
}

#[cfg(test)]
mod tests {
    /// 로고 바깥(둥근 타일 밖)은 완전 투명하고, 반투명 가장자리에 회색·흰 매트가 섞이지 않아야 한다
    /// (예전 그림은 타일 둘레에 밝은 반투명 판이 구워져 있어 테마 색이 다르면 네모 테두리로 보였음)
    #[test]
    fn hamsooni_photo_decodes_small_and_without_metadata() {
        let img = super::photo_image().expect("decode");
        assert_eq!(img.size, [800, 600]);
        assert!(super::HAMSOONI_PHOTO.len() < 100 * 1024, "{}", super::HAMSOONI_PHOTO.len());
        // RIFF/WEBP 안에 그림 조각(VP8) 하나뿐: EXIF·XMP·ICCP 조각 없음
        let d = super::HAMSOONI_PHOTO;
        assert_eq!(&d[..4], b"RIFF");
        assert_eq!(&d[8..12], b"WEBP");
        let mut i = 12;
        let mut chunks = vec![];
        while i + 8 <= d.len() {
            let n = u32::from_le_bytes([d[i + 4], d[i + 5], d[i + 6], d[i + 7]]) as usize;
            chunks.push(d[i..i + 4].to_vec());
            i += 8 + n + (n & 1);
        }
        assert_eq!(chunks, vec![b"VP8 ".to_vec()]);
        for bad in [&b"Exif"[..], b"EXIF", b"XMP", b"ICCP", b"samsung", b"SM-S"] {
            assert!(!d.windows(bad.len()).any(|w| w.eq_ignore_ascii_case(bad)), "{:?}", std::str::from_utf8(bad));
        }
    }

    #[test]
    fn logos_have_clean_transparent_rounded_edges() {
        for (name, rgba, n, ring) in [("logo32", super::LOGO32, 32usize, 1usize), ("logo128", super::LOGO128, 128, 3), ("app128", super::APP128, 128, 3)] {
            assert_eq!(rgba.len(), n * n * 4, "{name}");
            let px = |x: usize, y: usize| &rgba[(y * n + x) * 4..(y * n + x) * 4 + 4];
            for i in 0..n {
                for k in 0..ring {
                    for (x, y) in [(i, k), (i, n - 1 - k), (k, i), (n - 1 - k, i)] {
                        assert_eq!(px(x, y)[3], 0, "{name} 바깥 테두리 ({x},{y}) 가 투명하지 않아요");
                    }
                }
            }
            for y in 0..n {
                for x in 0..n {
                    let p = px(x, y);
                    if p[3] > 0 && p[3] < 255 {
                        let grey = p[0].abs_diff(p[1]) < 12 && p[1].abs_diff(p[2]) < 12;
                        assert!(!grey, "{name} ({x},{y}) 반투명 가장자리가 회색/흰 매트예요: {p:?}");
                    }
                }
            }
        }
    }
}
