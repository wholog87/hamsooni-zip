//! 압축 파일 안 미리 보기.
//!

//! - 그림(jpg·png·gif·bmp·webp)과 글(txt·md·log·csv·json·ini 등), 영상 장면(윈도우 썸네일). 그 밖의 파일은 보여 주지 않는다.
//! - 내용은 **메모리에만** 푼다 (`ExtractOptions::capture`, 검사 모드라 디스크에 아무것도 쓰지 않음). 실행하지 않는다.
//! - 64MB 넘는 항목은 사용자가 '그래도 보기'를 눌러야 풀고, 그때도 [`HARD_CAP`] 까지만.
//! - 풀기와 같은 안전 검사(경로·한도·암호)를 그대로 거친다.

use crate::error::{Error, Result};
use crate::extract::{extract_listing, Capture, ExtractOptions};
use crate::model::Control;
use crate::open::ArchiveListing;
use crate::secret::Secret;
use crate::tempdir::TempRoot;

/// 이보다 크면 바로 풀지 않고 물어본다
pub const AUTO_CAP: u64 = 64 << 20;
/// '그래도 보기'를 눌러도 이보다 큰 항목은 미리 보지 않는다 (메모리 보호)
pub const HARD_CAP: u64 = 512 << 20;
/// 글은 앞부분만 화면에 (아주 긴 로그도 창이 멈추지 않게)
pub const TEXT_SHOW: usize = 256 << 10;
/// 그림은 이 크기 안으로 줄여서 보여 준다
pub const IMG_MAX_SIDE: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Text,
    Video,
    Document,
}

/// 이름(확장자)만 보고 미리 볼 수 있는 종류인지
pub fn kind_of(name: &str) -> Option<Kind> {
    let ext = name.rsplit('/').next()?.rsplit_once('.')?.1.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "jfif" | "png" | "gif" | "bmp" | "webp" => Some(Kind::Image),
        "txt" | "text" | "md" | "markdown" | "log" | "csv" | "tsv" | "json" | "ini" | "cfg" | "conf" | "xml" | "yaml" | "yml" | "nfo" | "srt" => Some(Kind::Text),
        _ if crate::videothumb::is_video(name) => Some(Kind::Video),
        _ if crate::docpreview::is_doc(name) || crate::doctext::is_supported(name) => Some(Kind::Document),
        _ => None,
    }
}

/// 항목 하나를 메모리로 푼다. `cap` 보다 많이 나오면 멈춘다.
pub fn read_entry(listing: &ArchiveListing, entry: &str, pw: Option<Secret>, cap: u64, ctl: &Control, tmp: &TempRoot) -> Result<Vec<u8>> {
    let cap = cap.min(HARD_CAP);
    let buf: Capture = Default::default();
    let mut opts = ExtractOptions { test_only: true, select: Some(vec![entry.to_string()]), password: pw, capture: Some(buf.clone()), ..Default::default() };
    opts.limits.max_entry_bytes = cap;
    opts.limits.max_total_bytes = cap;
    opts.limits.allow_big = true;
    opts.limits.allow_ratio = true;
    opts.limits.allow_many = true;
    let dest = std::env::temp_dir();
    extract_listing(listing, &dest, &opts, ctl, tmp)?;
    let v = std::mem::take(&mut *buf.lock().unwrap_or_else(|e| e.into_inner()));
    Ok(v)
}

/// 글 꼴 판단 결과
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    /// "UTF-8", "UTF-16", "CP949" …
    pub encoding: &'static str,
    /// 앞부분만 보여 주는지
    pub truncated: bool,
}

/// 바이트 → 글. BOM → UTF-16 모양 → UTF-8 → 이름과 같은 자동 글자 고르기.
pub fn decode_text(b: &[u8]) -> Text {
    let (s, enc): (String, &'static str) = if let Some(r) = b.strip_prefix(b"\xEF\xBB\xBF") {
        (String::from_utf8_lossy(r).into_owned(), "UTF-8")
    } else if b.starts_with(b"\xFF\xFE") {
        (encoding_rs::UTF_16LE.decode_without_bom_handling(&b[2..]).0.into_owned(), "UTF-16")
    } else if b.starts_with(b"\xFE\xFF") {
        (encoding_rs::UTF_16BE.decode_without_bom_handling(&b[2..]).0.into_owned(), "UTF-16")
    } else if let Some(le) = utf16_guess(b) {
        let e = if le { encoding_rs::UTF_16LE } else { encoding_rs::UTF_16BE };
        (e.decode_without_bom_handling(b).0.into_owned(), "UTF-16")
    } else {
        // 끝에서 잘린 UTF-8 한 글자는 봐줌
        let cut = b.len().min(TEXT_SHOW * 4);
        match std::str::from_utf8(&b[..cut]) {
            Ok(s) => (s.to_string(), "UTF-8"),
            Err(e) if e.error_len().is_none() => (String::from_utf8_lossy(&b[..e.valid_up_to()]).into_owned(), "UTF-8"),
            Err(_) => {
                // 압축 안 이름과 같은 자동 고르기. 글 내용은 서유럽이면 윈도우 방식(CP1252)을 씀
                let enc = crate::zipname::resolve_auto(&[&b[..cut]], crate::zipname::system_default());
                let enc = if enc == crate::zipname::NameEncoding::Western {
                    crate::zipname::NameEncoding::WesternWin
                } else {
                    enc
                };
                (enc.decode(&b[..cut]), enc.preview_label())
            }
        }
    };
    let s = s.replace('\0', "\u{FFFD}");
    let truncated = s.len() > TEXT_SHOW || b.len() > TEXT_SHOW * 4;
    let text = if s.len() > TEXT_SHOW {
        let mut end = TEXT_SHOW;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s[..end].to_string()
    } else {
        s
    };
    Text { text, encoding: enc, truncated }
}

/// BOM 없는 UTF-16: 앞부분에서 한쪽 바이트 자리에만 0 이 많으면 (영문·숫자가 섞인 글)
fn utf16_guess(b: &[u8]) -> Option<bool> {
    let n = b.len().min(4096) & !1;
    if n < 4 {
        return None;
    }
    let (mut even0, mut odd0) = (0usize, 0usize);
    for i in (0..n).step_by(2) {
        even0 += (b[i] == 0) as usize;
        odd0 += (b[i + 1] == 0) as usize;
    }
    let half = n / 2;
    if odd0 * 10 >= half * 3 && even0 * 20 < half {
        Some(true)
    } else if even0 * 10 >= half * 3 && odd0 * 20 < half {
        Some(false)
    } else {
        None
    }
}

/// 화면에 올릴 그림 (RGBA, 줄였을 수 있음)
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// 원래 크기
    pub orig: (u32, u32),
}

/// 그림 풀기 (메모리 한도 있음). 첫 장면만 (움직이는 GIF·WebP 도).
pub fn decode_image(b: &[u8]) -> Result<Image> {
    use image::ImageReader;
    let mut r = ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().map_err(Error::Io)?;
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(30_000);
    lim.max_image_height = Some(30_000);
    lim.max_alloc = Some(512 << 20);
    r.limits(lim);
    let img = r.decode().map_err(|e| Error::Format(crate::t!("그림을 읽을 수 없어요: {a0}", a0 = e)))?;
    let orig = (img.width(), img.height());
    let img = if orig.0 > IMG_MAX_SIDE || orig.1 > IMG_MAX_SIDE { img.thumbnail(IMG_MAX_SIDE, IMG_MAX_SIDE) } else { img };
    let rgba = img.to_rgba8();
    Ok(Image { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw(), orig })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(kind_of("a/b/사진.JPG"), Some(Kind::Image));
        assert_eq!(kind_of("메모.txt"), Some(Kind::Text));
        assert_eq!(kind_of("설정.ini"), Some(Kind::Text));
        assert_eq!(kind_of("clip.MP4"), Some(Kind::Video));
        assert_eq!(kind_of("문서.pdf"), Some(Kind::Document));
        assert_eq!(kind_of("보고서.hwp"), Some(Kind::Document));
        assert_eq!(kind_of("표.XLSX"), Some(Kind::Document));
        assert_eq!(kind_of("setup.exe"), None);
        assert_eq!(kind_of("매크로.docm"), None);
        assert_eq!(kind_of("폴더.txt/파일"), None);
        assert_eq!(kind_of("noext"), None);
    }

    #[test]
    fn text_encodings() {
        assert_eq!(decode_text("안녕 hello".as_bytes()).encoding, "UTF-8");
        let (cp, _, _) = encoding_rs::EUC_KR.encode("한글 메모장 파일입니다");
        let t = decode_text(&cp);
        assert_eq!((t.text.as_str(), t.encoding), ("한글 메모장 파일입니다", "CP949"));
        let mut le = vec![0xFF, 0xFE];
        le.extend("메모 note".encode_utf16().flat_map(|u| u.to_le_bytes()));
        assert_eq!(decode_text(&le).text, "메모 note");
        let no_bom: Vec<u8> = "Hello, 세계 log line 1\r\n".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let t = decode_text(&no_bom);
        assert_eq!((t.text.as_str(), t.encoding), ("Hello, 세계 log line 1\r\n", "UTF-16"));
        let be: Vec<u8> = "plain ascii text".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        assert_eq!(decode_text(&be).text, "plain ascii text");
        assert_eq!(decode_text(b"caf\xe9 cr\xe8me \xff\xfe\xfd").encoding, "Windows-1252");
        let (ja, _, _) = encoding_rs::SHIFT_JIS.encode("こんにちは 報告書");
        let t = decode_text(&ja);
        assert_eq!((t.text.as_str(), t.encoding), ("こんにちは 報告書", "Shift_JIS"));
        let (zh, _, _) = encoding_rs::GBK.encode("会议记录（最终版）");
        let t = decode_text(&zh);
        assert_eq!((t.text.as_str(), t.encoding), ("会议记录（最终版）", "GBK"));
        let big = "가".repeat(TEXT_SHOW);
        let t = decode_text(big.as_bytes());
        assert!(t.truncated && t.text.len() <= TEXT_SHOW && t.text.chars().all(|c| c == '가'));
    }

    #[test]
    fn image_decode_and_shrink() {
        let img = image::RgbaImage::from_pixel(3000, 10, image::Rgba([1, 2, 3, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let d = decode_image(&png).unwrap();
        assert_eq!(d.orig, (3000, 10));
        assert!(d.width <= IMG_MAX_SIDE && d.rgba.len() == (d.width * d.height * 4) as usize);
        assert!(decode_image(b"not an image at all").is_err());
    }
}
