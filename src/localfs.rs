//! 왼쪽 "내 PC" 창용: 드라이브·즐겨찾는 폴더·폴더 내용을 읽는다 (UI 비의존, 읽기 전용).

use crate::t;
use std::path::{Path, PathBuf};

use crate::browse::natural_cmp;
use crate::model::Stamp;

#[derive(Clone, Debug)]
pub struct LocalEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<Stamp>,
    /// 소문자 확장자
    pub ext: String,
}

/// 한 폴더에 보여 줄 최대 항목 수 (수십만 개짜리 폴더에서도 멈추지 않게)
pub const MAX_ENTRIES: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Desktop,
    Documents,
    Downloads,
    Home,
}

impl Place {
    pub fn label(self) -> &'static str {
        match self {
            Place::Desktop => t!("바탕화면"),
            Place::Documents => t!("문서"),
            Place::Downloads => t!("다운로드"),
            Place::Home => t!("내 폴더"),
        }
    }
}

/// 사용자 폴더 위치 (윈도우: 셸의 알려진 폴더 → 실패하면 `%USERPROFILE%\이름`)
pub fn place_path(p: Place) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let id = match p {
            Place::Desktop => Some(crate::desktop::KnownFolder::Desktop),
            Place::Documents => Some(crate::desktop::KnownFolder::Documents),
            Place::Downloads => Some(crate::desktop::KnownFolder::Downloads),
            Place::Home => None,
        };
        if let Some(id) = id {
            if let Some(d) = crate::desktop::known_folder_path(id) {
                return Some(d);
            }
        }
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
        Some(match p {
            Place::Desktop => home.join("Desktop"),
            Place::Documents => home.join("Documents"),
            Place::Downloads => home.join("Downloads"),
            Place::Home => home,
        })
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        Some(match p {
            Place::Desktop => home.join("Desktop"),
            Place::Documents => home.join("Documents"),
            Place::Downloads => home.join("Downloads"),
            Place::Home => home,
        })
    }
}

/// 드라이브 목록 (윈도우: `C:\` …, 그 밖: `/`)
pub fn drives() -> Vec<(String, PathBuf)> {
    #[cfg(windows)]
    {
        let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        (0..26u32).filter(|i| mask & (1 << i) != 0).map(|i| {
            let l = (b'A' + i as u8) as char;
            (format!("{l}:"), PathBuf::from(format!("{l}:\\")))
        }).collect()
    }
    #[cfg(not(windows))]
    {
        vec![("/".to_string(), PathBuf::from("/"))]
    }
}

fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

#[cfg(windows)]
fn hidden_or_system(md: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    md.file_attributes() & (0x2 | 0x4) != 0 // HIDDEN | SYSTEM
}
#[cfg(not(windows))]
fn hidden_or_system(_md: &std::fs::Metadata) -> bool {
    false
}

/// 폴더 내용: 폴더 먼저, 이름 자연 정렬. 숨김·시스템 항목은 건너뜀(일반 탐색기 기본과 같음). 반환 두 번째 값은 잘렸는지.
pub fn list_dir(dir: &Path) -> std::io::Result<(Vec<LocalEntry>, bool)> {
    let mut v = Vec::new();
    let mut truncated = false;
    for ent in std::fs::read_dir(dir)? {
        let Ok(ent) = ent else { continue };
        if v.len() >= MAX_ENTRIES {
            truncated = true;
            break;
        }
        let Ok(md) = ent.metadata() else { continue };
        if hidden_or_system(&md) {
            continue;
        }
        let ft = md.file_type();
        if ft.is_symlink() && !md.is_dir() {
            continue;
        }
        let name = ent.file_name().to_string_lossy().into_owned();
        let is_dir = md.is_dir();
        v.push(LocalEntry {
            ext: if is_dir { String::new() } else { ext_of(&name) },
            name,
            path: ent.path(),
            is_dir,
            size: if is_dir { 0 } else { md.len() },
            modified: md.modified().ok().map(crate::platform::system_time_to_stamp),
        });
    }
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| natural_cmp(&a.name, &b.name)));
    Ok((v, truncated))
}

/// 경로를 빵부스러기 조각(이름, 거기까지의 경로)으로 나눈다
pub fn crumbs(p: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let mut acc = PathBuf::new();
    for c in p.components() {
        acc.push(c.as_os_str());
        let name = match c {
            std::path::Component::Prefix(pr) => pr.as_os_str().to_string_lossy().into_owned(),
            std::path::Component::RootDir => {
                if let Some(last) = out.last_mut() {
                    last.1 = acc.clone(); // `C:` → `C:\`
                    continue;
                }
                "/".to_string()
            }
            other => other.as_os_str().to_string_lossy().into_owned(),
        };
        out.push((name, acc.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_folders_first_and_sorted() {
        let d = std::env::temp_dir().join(format!("hz-local-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("b-dir")).unwrap();
        std::fs::create_dir_all(d.join("a-dir")).unwrap();
        std::fs::write(d.join("z.txt"), b"1").unwrap();
        std::fs::write(d.join("file10.zip"), b"12").unwrap();
        std::fs::write(d.join("file2.zip"), b"123").unwrap();
        let (v, t) = list_dir(&d).unwrap();
        assert!(!t);
        let names: Vec<_> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a-dir", "b-dir", "file2.zip", "file10.zip", "z.txt"]);
        assert_eq!(v[2].ext, "zip");
        assert_eq!(v[2].size, 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn crumbs_split() {
        let c = crumbs(Path::new("/a/b/c"));
        let names: Vec<_> = c.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(names, ["/", "a", "b", "c"]);
        assert_eq!(c[3].1, PathBuf::from("/a/b/c"));
    }
}
