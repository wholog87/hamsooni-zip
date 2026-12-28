//! 종류 나누기 표(확장자 → 종류)와 이름 모양 추측 — 표로만 두어 고치기 쉽게 (기획서 '한 줄 요약')
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Photo,
    Video,
    Music,
    Doc,
    Program,
    Archive,
    Code,
    Other,
}

pub const TABLE: &[(Kind, &[&str])] = &[
    (Kind::Photo, &["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "tif", "tiff", "raw", "cr2", "nef", "arw", "dng"]),
    (Kind::Video, &["mp4", "mov", "mkv", "avi", "wmv", "webm", "m4v", "ts", "flv"]),
    (Kind::Music, &["mp3", "flac", "wav", "m4a", "aac", "ogg", "wma"]),
    (Kind::Doc, &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "hwp", "hwpx", "txt", "rtf", "csv", "odt", "md"]),
    (Kind::Program, &["exe", "msi", "dll", "bat", "cmd", "ps1", "apk"]),
    (Kind::Archive, &["zip", "7z", "rar", "tar", "gz", "xz", "zst", "iso"]),
    (Kind::Code, &["c", "h", "cpp", "rs", "py", "js", "java", "cs", "go", "html", "css", "json", "xml", "yml"]),
];

/// 확장자로 종류 (대소문자 무시). `.ts` 는 영상(전송 스트림)으로 본다 — 표 순서대로 먼저 맞는 것
pub fn kind_of(name: &str) -> Kind {
    let base = name.rsplit('/').next().unwrap_or(name);
    let Some((stem, ext)) = base.rsplit_once('.') else { return Kind::Other };
    if stem.is_empty() {
        return Kind::Other;
    }
    let ext = ext.to_ascii_lowercase();
    TABLE.iter().find(|(_, exts)| exts.contains(&ext.as_str())).map(|(k, _)| *k).unwrap_or(Kind::Other)
}

/// 이름 모양으로 짐작한 것 (화면에는 늘 '~로 보여요')
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guess {
    CameraPhotos,
    Screenshots,
    Installer,
    DevProject,
}

fn is_camera_name(base: &str) -> bool {
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
    let up = stem.to_ascii_uppercase();
    let digits_after = |p: &str| up.strip_prefix(p).is_some_and(|r| r.len() >= 3 && r.chars().take_while(|c| c.is_ascii_digit()).count() >= 3);
    if digits_after("IMG_") || digits_after("IMG") || digits_after("DSC_") || digits_after("DSCN") || digits_after("DSCF") || digits_after("DSC") || digits_after("PXL_") {
        return true;
    }
    // 20190312_142233 (연월일_시분초)
    let b = stem.as_bytes();
    b.len() >= 15 && b[..8].iter().all(u8::is_ascii_digit) && (b[8] == b'_' || b[8] == b'-') && b[9..15].iter().all(u8::is_ascii_digit)
}

fn is_screenshot_name(base: &str) -> bool {
    let l = base.to_lowercase();
    l.contains("screenshot") || l.contains("스크린샷") || l.contains("화면 캡처") || l.contains("screen shot")
}

/// 파일 경로들(폴더·맥 보조 파일 뺀 것)로 추측. 절반 이상 맞을 때만
pub fn guess(paths: &[&str]) -> Option<Guess> {
    let base = |p: &&str| p.rsplit('/').next().unwrap_or(p).to_string();
    let depth = |p: &str| p.matches('/').count();
    // 개발 프로젝트: .git 폴더 또는 package.json · Cargo.toml · *.sln (얕은 곳)
    if paths.iter().any(|p| p.split('/').any(|c| c == ".git") || (depth(p) <= 1 && { let b = base(p).to_lowercase(); b == "package.json" || b == "cargo.toml" || b.ends_with(".sln") })) {
        return Some(Guess::DevProject);
    }
    // 프로그램 설치 파일: 맨 위(또는 맨 위 폴더 하나 바로 아래)에 setup.exe · install.exe · *.msi
    if paths.iter().any(|p| depth(p) <= 1 && { let b = base(p).to_lowercase(); b == "setup.exe" || b == "install.exe" || b.ends_with(".msi") }) {
        return Some(Guess::Installer);
    }
    let photos: Vec<String> = paths.iter().filter(|p| kind_of(p) == Kind::Photo).map(base).collect();
    if photos.len() >= 2 {
        let half = photos.len().div_ceil(2);
        if photos.iter().filter(|b| is_screenshot_name(b)).count() >= half {
            return Some(Guess::Screenshots);
        }
        if photos.iter().filter(|b| is_camera_name(b)).count() >= half {
            return Some(Guess::CameraPhotos);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_guesses() {
        assert_eq!(kind_of("a/B.JPG"), Kind::Photo);
        assert_eq!(kind_of("x.ts"), Kind::Video);
        assert_eq!(kind_of("보고서.hwpx"), Kind::Doc);
        assert_eq!(kind_of(".gitignore"), Kind::Other);
        assert_eq!(kind_of("README"), Kind::Other);
        assert_eq!(guess(&["IMG_0001.jpg", "IMG_0002.JPG", "놀이.jpg"]), Some(Guess::CameraPhotos));
        assert_eq!(guess(&["20190312_142233.jpg", "20190313_101010.jpg"]), Some(Guess::CameraPhotos));
        assert_eq!(guess(&["스크린샷 2024-01-01.png", "Screenshot 1.png", "a.png"]), Some(Guess::Screenshots));
        assert_eq!(guess(&["tool/setup.exe", "tool/readme.txt"]), Some(Guess::Installer));
        assert_eq!(guess(&["app/.git/HEAD", "app/src/main.rs"]), Some(Guess::DevProject));
        assert_eq!(guess(&["web/package.json"]), Some(Guess::DevProject));
        assert_eq!(guess(&["a.jpg", "b.jpg", "IMG_1.jpg"]), None, "IMG_1 은 숫자 3개 미만");
        assert_eq!(guess(&["deep/a/b/setup.exe"]), None);
    }
}
