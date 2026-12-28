//! 「압축 파일 정보 지우기」 (기본 꺼짐). 압축 파일 자체에 붙는 정보만 줄인다. 파일 내용은 바꾸지 않는다.
//!

//! 켜면 (압축하기·파일 추가·변환에서)
//! - 시각: ZIP 의 세계 표준시 칸(0x5455·NTFS)을 넣지 않고 현지 시각(2초 단위)만 → 연·만든 시각, 시간대 단서 없음.
//!   7Z·TAR 는 원래 수정 시각(세계 표준시)만 넣으므로 바뀌는 것 없음.
//! - 폴더 안의 보조 파일(Thumbs.db, desktop.ini, ~$문서, .~lock.이름#, .DS_Store, ._이름) 빼기. 직접 고른 파일은 빼지 않음.
//! - 파일 추가: 원래 ZIP 의 주석을 지움 (만든 사람·PC 이름이 들어 있을 수 있음).
//! - 사진(JPEG·PNG·HEIC) 위치 정보(GPS) 찾기 → 알리기만 (사진은 바꾸지 않음).
//! - 지우지 않는 것(문서 작성자, 동영상·PDF 안의 정보 등)은 완료 안내에 그대로 말한다.
use std::io::Read;
use std::path::Path;

/// 무엇을 지울지 (사용자가 고름). 「압축 파일 정보 지우기」를 켜면 처음에는 모두 켜짐.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CleanOpts {
    /// (a) 운영체제 보조 파일 빼기 (Thumbs.db·desktop.ini·~$·.~lock#)
    pub side: bool,
    /// (b) 압축 파일의 시각 정보: 연 시각·만든 시각·시간대 칸 넣지 않기
    pub time: bool,
    /// (c) 압축 파일 주석·덧붙은 정보 지우기 (파일 넣기에서 원래 ZIP 주석)
    pub comment: bool,
    /// (d) 사진 위치(GPS) 지우기 (사본만, 원본은 그대로)
    pub gps: bool,
}

impl CleanOpts {
    pub const ALL: CleanOpts = CleanOpts { side: true, time: true, comment: true, gps: true };
    pub const NONE: CleanOpts = CleanOpts { side: false, time: false, comment: false, gps: false };
    pub fn any(self) -> bool {
        self.side || self.time || self.comment || self.gps
    }
    /// `side,time,comment,gps` / `all` / `none` (빈 글은 none). 모르는 낱말이면 None
    pub fn parse(s: &str) -> Option<CleanOpts> {
        let mut o = CleanOpts::NONE;
        for w in s.split([',', ' ']).map(str::trim).filter(|w| !w.is_empty()) {
            match w.to_ascii_lowercase().as_str() {
                "all" => o = CleanOpts::ALL,
                "none" => o = CleanOpts::NONE,
                "side" => o.side = true,
                "time" => o.time = true,
                "comment" => o.comment = true,
                "gps" => o.gps = true,
                _ => return None,
            }
        }
        Some(o)
    }
    pub fn to_list(self) -> String {
        let mut v = Vec::new();
        if self.side {
            v.push("side");
        }
        if self.time {
            v.push("time");
        }
        if self.comment {
            v.push("comment");
        }
        if self.gps {
            v.push("gps");
        }
        if v.is_empty() {
            "none".into()
        } else {
            v.join(",")
        }
    }
}

/// 정보 지우기 결과 (완료 안내·명령줄에 그대로)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CleanTally {
    /// 뺀 보조 파일 수
    pub side_skipped: u64,
    /// 원래 ZIP 주석을 지웠음 (파일 넣기)
    pub comment_removed: bool,
    /// 위치 정보를 지운 사진 수 (사본만)
    pub gps_removed: u64,
    /// 위치 정보를 못 지운 사진: 형식 (HEIC·WebP·RAW 등)
    pub gps_kept_format: u64,
    /// 위치 정보를 못 지운 사진: 64MB 보다 큼
    pub gps_kept_big: u64,
    /// 위치 정보를 못 지운 사진: 안전하게 고칠 수 없는 모양이라 원본 그대로
    pub gps_kept_unsafe: u64,
    /// 위치 지우기를 끈 채 위치 정보가 있는 사진 (알리기만)
    pub gps_found: u64,
    /// 위치 정보를 확인하지 못한 사진 (위치 지우기를 끈 경우)
    pub photos_unchecked: u64,
    /// 이 기능이 보지 않는, 안에 정보가 있을 수 있는 파일 (문서·PDF·동영상 등)
    pub inner_unchecked: u64,
}

impl CleanTally {
    pub fn gps_not_removed(&self) -> u64 {
        self.gps_kept_format + self.gps_kept_big + self.gps_kept_unsafe
    }
}

/// 운영체제·프로그램이 몰래 만드는 보조 파일인지 (이름만 보고)
pub fn is_side_file(name: &str) -> bool {
    let n = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let l = n.to_lowercase();
    matches!(l.as_str(), "thumbs.db" | "ehthumbs.db" | "ehthumbs_vista.db" | "desktop.ini" | ".ds_store")
        || n.starts_with("~$")
        || (n.starts_with(".~lock.") && n.ends_with('#'))
        || (n.starts_with("._") && n.len() > 2)
}

/// 사진 위치 정보 확인 결과
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gps {
    /// 확인했고 위치 정보 있음
    Found,
    /// 확인했고 없음
    None,
    /// 확인할 수 없었음 (형식을 모름·읽기 실패·앞부분에 정보 없음)
    Unknown,
}

/// 위치 정보를 찾아볼 사진인지 (확장자)
pub fn is_photo(name: &str) -> bool {
    is_strippable_photo(name) || is_other_photo(name)
}

/// 위치 지우기를 하는 사진 (JPEG·PNG, 실제로는 파일 앞 바이트로 다시 확인)
pub fn is_strippable_photo(name: &str) -> bool {
    let l = name.to_lowercase();
    [".jpg", ".jpeg", ".jpe", ".jfif", ".png"].iter().any(|e| l.ends_with(e))
}

/// 위치를 찾아 알리기만 하고 고치지 않는 사진 (HEIC·WebP·AVIF·TIFF·RAW)
pub fn is_other_photo(name: &str) -> bool {
    let l = name.to_lowercase();
    let ext = l.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    matches!(ext, "heic" | "heif" | "avif" | "webp" | "tif" | "tiff" | "dng" | "cr2" | "cr3" | "nef" | "nrw" | "arw" | "raf" | "orf" | "rw2" | "pef" | "srw")
}

/// 이 기능이 확인도, 지우지도 않는데 안에 개인 정보가 있을 수 있는 형식인지 (완료 안내에서 숫자로 알림)
pub fn may_hold_inner_info(name: &str) -> bool {
    let l = name.to_lowercase();
    let ext = l.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    matches!(
        ext,
        "doc" | "docx" | "docm" | "xls" | "xlsx" | "xlsm" | "ppt" | "pptx" | "pptm" | "odt" | "ods" | "odp" | "hwp" | "hwpx" | "pdf" | "rtf"
            | "mp4" | "mov" | "m4v" | "avi" | "mkv" | "3gp" | "wmv" | "webm" | "mp3" | "m4a" | "flac" | "wav"
            | "gif" | "psd"
            | "zip" | "7z" | "rar" | "eml" | "msg"
    )
}

/// 사진 앞부분(최대 1MB)에서 위치 정보를 찾는다. 사진은 바꾸지 않는다.
pub fn photo_gps(path: &Path) -> Gps {
    let mut head = Vec::new();
    match std::fs::File::open(path).and_then(|f| f.take(1 << 20).read_to_end(&mut head)) {
        Ok(_) => gps_in_bytes(&head),
        Err(_) => Gps::Unknown,
    }
}

/// 바이트에서 EXIF(TIFF) GPS 위도·경도 또는 XMP GPS 를 찾는다
pub fn gps_in_bytes(b: &[u8]) -> Gps {
    let is_jpeg = b.starts_with(&[0xFF, 0xD8, 0xFF]);
    let is_png = b.starts_with(b"\x89PNG\r\n\x1a\n");
    let is_heif = b.len() >= 12 && &b[4..8] == b"ftyp" && [b"heic", b"heix", b"mif1", b"msf1", b"heim", b"heis", b"hevc", b"avif"].iter().any(|t| &b[8..12] == *t);
    let is_webp = b.len() >= 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP";
    // TIFF·대부분의 RAW(DNG·NEF·CR2·ARW…)는 파일 자체가 TIFF
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        return match tiff_has_gps(b) {
            Some(true) => Gps::Found,
            Some(false) => Gps::None,
            None => Gps::Unknown,
        };
    }
    if is_webp {
        // WebP 의 EXIF 청크는 TIFF 가 바로 (가끔 'Exif\0\0' 이 붙음)
        for i in find_all(b, b"EXIF") {
            let t = &b[(i + 8).min(b.len())..];
            let t = t.strip_prefix(b"Exif\0\0").unwrap_or(t);
            if tiff_has_gps(t) == Some(true) {
                return Gps::Found;
            }
        }
        if !find_all(b, b"exif:GPSLatitude").is_empty() {
            return Gps::Found;
        }
        // EXIF·XMP 는 그림 뒤(파일 끝)에 있을 수 있음: VP8X 머리에 있다고 적혔는데 앞부분에서 못 봤으면 '확인 못 함'
        let flags = if &b[12..16.min(b.len())] == b"VP8X" { b.get(20).copied().unwrap_or(0) } else { 0 };
        return if flags & 0x0C != 0 && find_all(b, b"EXIF").is_empty() { Gps::Unknown } else { Gps::None };
    }
    if !(is_jpeg || is_png || is_heif) {
        return Gps::Unknown;
    }
    let mut saw_exif = false;
    // EXIF: JPEG APP1·HEIC Exif 항목은 "Exif\0\0" 다음 TIFF, PNG eXIf 청크는 TIFF 가 바로
    let mut tiffs: Vec<usize> = find_all(b, b"Exif\0\0").into_iter().map(|i| i + 6).collect();
    if is_png {
        tiffs.extend(find_all(b, b"eXIf").into_iter().map(|i| i + 4));
    }
    for t in tiffs {
        match tiff_has_gps(&b[t.min(b.len())..]) {
            Some(true) => return Gps::Found,
            Some(false) => saw_exif = true,
            None => {}
        }
    }
    // XMP (사진 편집 프로그램이 위치를 XMP 로만 적기도 함)
    for key in [&b"exif:GPSLatitude"[..], b"exif:GPSLongitude", b"GPSLatitude=\"", b"<exif:GPSLatitude>"] {
        if !find_all(b, key).is_empty() {
            return Gps::Found;
        }
    }
    // JPEG·PNG 는 정보가 앞부분에 있으므로 못 찾으면 없음. HEIC 는 EXIF 를 앞에서 못 봤으면 '확인 못 함'
    if is_heif && !saw_exif {
        return Gps::Unknown;
    }
    Gps::None
}

fn find_all(h: &[u8], n: &[u8]) -> Vec<usize> {
    let mut v = Vec::new();
    if n.is_empty() || h.len() < n.len() {
        return v;
    }
    let mut i = 0;
    while i + n.len() <= h.len() {
        if &h[i..i + n.len()] == n {
            v.push(i);
            if v.len() > 64 {
                break;
            }
        }
        i += 1;
    }
    v
}

/// TIFF(EXIF) 안에 0 이 아닌 GPS 위도나 경도가 있으면 Some(true), EXIF 는 맞는데 없으면 Some(false), TIFF 가 아니면 None
fn tiff_has_gps(t: &[u8]) -> Option<bool> {
    if t.len() < 8 {
        return None;
    }
    let le = match &t[..4] {
        [b'I', b'I', 42, 0] => true,
        [b'M', b'M', 0, 42] => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> { t.get(o..o + 2).map(|s| if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) }) };
    let u32_at = |o: usize| -> Option<u32> { t.get(o..o + 4).map(|s| if le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) }) };
    let ifd0 = u32_at(4)? as usize;
    let n = u16_at(ifd0)? as usize;
    let mut gps_ifd = None;
    for k in 0..n.min(512) {
        let e = ifd0 + 2 + k * 12;
        if u16_at(e)? == 0x8825 {
            gps_ifd = Some(u32_at(e + 8)? as usize);
        }
    }
    let Some(g) = gps_ifd else { return Some(false) };
    let Some(gn) = u16_at(g) else { return Some(false) };
    for k in 0..(gn as usize).min(64) {
        let e = g + 2 + k * 12;
        let (Some(tag), Some(typ), Some(cnt)) = (u16_at(e), u16_at(e + 2), u32_at(e + 4)) else { break };
        // 2 = 위도, 4 = 경도: RATIONAL(5) 3개 (도·분·초). 값이 하나라도 0 이 아니면 위치가 있다고 본다
        if (tag == 2 || tag == 4) && typ == 5 && cnt == 3 {
            let Some(off) = u32_at(e + 8) else { continue };
            let off = off as usize;
            for r in 0..3 {
                if u32_at(off + r * 8).is_some_and(|num| num != 0) {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_files() {
        for n in ["Thumbs.db", "a/b/THUMBS.DB", "desktop.ini", "x/Desktop.ini", "~$보고서.docx", ".~lock.보고서.odt#", ".DS_Store", "dir/._사진.jpg"] {
            assert!(is_side_file(n), "{n}");
        }
        for n in ["thumbs.dbx", "my desktop.ini.txt", "a~$b.docx", ".~lock.odt", "._", "보고서.docx", "_thumbs.db"] {
            assert!(!is_side_file(n), "{n}");
        }
    }
}
