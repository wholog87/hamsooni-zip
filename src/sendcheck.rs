//! 보내기 전 점검: 「 보내기 좋게」로 압축하기 전에 이름과 크기만 보고 알릴 것을 모은다.
//! 막지 않고 알리기만 한다. 파일 내용은 읽지 않고, 통신·기록은 없다.
use crate::risky;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// 예상 결과 크기가 이 이상이면 알린다
pub const SIZE_WARN: u64 = 100 << 20;
/// 화면에 이름을 보여 줄 최대 개수 (나머지는 개수만)
pub const NAMES_SHOWN: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// 실행 파일·스크립트·바로 가기 이름 (앞쪽 `NAMES_SHOWN` 개)
    pub runnable: Vec<String>,
    pub runnable_total: usize,
    /// 시간 안에 다 못 살펴봄
    pub partial: bool,
    pub no_password: bool,
    /// 알릴 만큼 클 때의 예상 크기
    pub big: Option<u64>,
}

impl Findings {
    pub fn is_empty(&self) -> bool {
        self.runnable_total == 0 && !self.no_password && self.big.is_none()
    }
}

/// 넣을 파일·폴더 이름만 훑어 실행 파일·스크립트·바로 가기를 센다 (링크는 따라가지 않음, `limit` 넘으면 멈춤)
pub fn scan_names(inputs: &[PathBuf], exclude: &[PathBuf], limit: Duration) -> (Vec<String>, usize, bool) {
    let start = Instant::now();
    let mut shown = Vec::new();
    let mut total = 0usize;
    let mut stack: Vec<PathBuf> = inputs.to_vec();
    while let Some(p) = stack.pop() {
        if start.elapsed() > limit {
            return (shown, total, true);
        }
        if exclude.contains(&p) {
            continue;
        }
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                stack.extend(rd.flatten().map(|e| e.path()));
            }
        } else if m.is_file() {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if risky::is_runnable_name(&name) {
                total += 1;
                if shown.len() < NAMES_SHOWN {
                    shown.push(name);
                }
            }
        }
    }
    (shown, total, false)
}

/// 알릴 것 모으기. `size` 는 예상 결과 크기(모르면 None)
pub fn check(inputs: &[PathBuf], exclude: &[PathBuf], has_password: bool, size: Option<u64>) -> Findings {
    let (runnable, runnable_total, partial) = scan_names(inputs, exclude, Duration::from_millis(1500));
    Findings { runnable, runnable_total, partial, no_password: !has_password, big: size.filter(|s| *s >= SIZE_WARN) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hz-sendcheck-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn finds_runnable_names_and_ignores_plain_files() {
        let d = tmp("names");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        for n in ["보고서.docx", "사진.jpg", "setup.exe", "sub/run.bat", "sub/매크로.docm", "sub/메모.txt", "바로가기.lnk"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        let (shown, total, partial) = scan_names(std::slice::from_ref(&d), &[], Duration::from_secs(5));
        assert_eq!(total, 4, "{shown:?}");
        assert!(!partial);
        assert!(!shown.iter().any(|n| n.ends_with(".txt") || n.ends_with(".jpg") || n.ends_with(".docx")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn excluded_folder_is_not_scanned_and_names_are_capped() {
        let d = tmp("cap");
        std::fs::create_dir_all(d.join("skip")).unwrap();
        std::fs::write(d.join("skip/a.exe"), b"x").unwrap();
        for i in 0..20 {
            std::fs::write(d.join(format!("s{i}.ps1")), b"x").unwrap();
        }
        let (shown, total, _) = scan_names(std::slice::from_ref(&d), &[d.join("skip")], Duration::from_secs(5));
        assert_eq!(total, 20);
        assert_eq!(shown.len(), NAMES_SHOWN);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn findings_follow_password_and_size_rules() {
        let d = tmp("rules");
        std::fs::write(d.join("a.txt"), b"x").unwrap();
        let inputs = [d.join("a.txt")];
        assert!(check(&inputs, &[], true, Some(SIZE_WARN - 1)).is_empty());
        let f = check(&inputs, &[], false, Some(SIZE_WARN));
        assert!(f.no_password && f.big == Some(SIZE_WARN) && f.runnable_total == 0);
        assert!(check(&inputs, &[], true, None).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
