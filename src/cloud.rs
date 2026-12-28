//! 클라우드 폴더 알림 — 네트워크는 쓰지 않고, 경로 이름·환경 변수·파일 속성만 본다.
//!

//! - 풀 곳이 OneDrive 같은 동기화 폴더면: 많이 풀면 동기화가 오래 걸리고 다른 기기·클라우드에도 올라간다고 알림
//! - 여는 압축 파일이 '온라인 전용'(내 PC 에 없음)이면: 여는 동안 윈도우가 내려받는다고 알림
//!

//! 확실하지 않으면 말하지 않는다 (흔한 이름 'Box' 같은 것은 보지 않음).
use std::path::Path;

/// FILE_ATTRIBUTE_OFFLINE
pub const ATTR_OFFLINE: u32 = 0x0000_1000;
/// FILE_ATTRIBUTE_RECALL_ON_OPEN
pub const ATTR_RECALL_ON_OPEN: u32 = 0x0004_0000;
/// FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS (OneDrive '온라인 전용')
pub const ATTR_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

/// 속성 값만으로 '내 PC 에 내용이 없음' 판단
pub fn attrs_online_only(attrs: u32) -> bool {
    attrs & (ATTR_OFFLINE | ATTR_RECALL_ON_OPEN | ATTR_RECALL_ON_DATA_ACCESS) != 0
}

/// 파일 내용이 내 PC 에 없는지 (속성만 읽음 — 내려받기를 일으키지 않음). 윈도우 밖에서는 항상 false
pub fn online_only(p: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        std::fs::symlink_metadata(p).is_ok_and(|m| attrs_online_only(m.file_attributes()))
    }
    // 윈도우 밖(박스 시험·화면 시험)에서는 이 환경 변수에 적은 경로만 '온라인 전용'으로 흉내 낸다
    #[cfg(not(windows))]
    {
        std::env::var_os("HZ_FAKE_ONLINE_ONLY").is_some_and(|v| Path::new(&v) == p)
    }
}

/// 경로 조각 이름으로 아는 동기화 폴더 이름
fn known_component(c: &str) -> Option<&'static str> {
    let l = c.to_lowercase();
    if l == "onedrive" || l.starts_with("onedrive - ") {
        Some("OneDrive")
    } else if l == "dropbox" || l.starts_with("dropbox (") {
        Some("Dropbox")
    } else if l == "google drive" || l == "my drive" || l == "내 드라이브" {
        Some("Google Drive")
    } else if l == "iclouddrive" || l == "icloud drive" {
        Some("iCloud Drive")
    } else {
        None
    }
}

fn starts_with_ci(p: &Path, root: &Path) -> bool {
    let (a, b): (Vec<String>, Vec<String>) = (
        p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect(),
        root.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect(),
    );
    !b.is_empty() && a.len() >= b.len() && a[..b.len()] == b[..]
}

/// `dest` 가 클라우드 동기화 폴더 안이면 그 서비스 이름. `env` 는 (이름, 값) — 시험에서 바꿔 넣을 수 있게
pub fn sync_service_with(dest: &Path, env: &[(&str, Option<std::ffi::OsString>)]) -> Option<&'static str> {
    for (k, v) in env {
        if let Some(v) = v.as_ref().filter(|v| !v.is_empty()) {
            if starts_with_ci(dest, Path::new(v)) {
                return Some(if k.starts_with("OneDrive") { "OneDrive" } else { "cloud" });
            }
        }
    }
    dest.components().find_map(|c| known_component(&c.as_os_str().to_string_lossy()))
}

/// 실제 환경 변수(OneDrive·OneDriveConsumer·OneDriveCommercial)를 보고 판단
pub fn sync_service(dest: &Path) -> Option<&'static str> {
    let env: Vec<(&str, Option<std::ffi::OsString>)> = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().map(|k| (*k, std::env::var_os(k))).collect();
    sync_service_with(dest, &env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn attrs() {
        assert!(attrs_online_only(ATTR_RECALL_ON_DATA_ACCESS | 0x20));
        assert!(attrs_online_only(ATTR_OFFLINE));
        assert!(attrs_online_only(ATTR_RECALL_ON_OPEN));
        assert!(!attrs_online_only(0x20 | 0x400 | 0x0008_0000)); // 보관·재분석 지점·항상 이 장치에 유지(PINNED)
    }

    #[test]
    fn sync_folders() {
        let env = [("OneDrive", Some(std::ffi::OsString::from("/home/u/OneDrive - 회사"))), ("OneDriveConsumer", None)];
        assert_eq!(sync_service_with(&PathBuf::from("/home/u/OneDrive - 회사/문서/풀기"), &env), Some("OneDrive"));
        assert_eq!(sync_service_with(&PathBuf::from("/home/u/onedrive - 회사/x"), &env), Some("OneDrive"));
        assert_eq!(sync_service_with(&PathBuf::from("/home/u/OneDrive/사진"), &[]), Some("OneDrive"));
        assert_eq!(sync_service_with(&PathBuf::from("/home/u/Dropbox/a"), &[]), Some("Dropbox"));
        assert_eq!(sync_service_with(&PathBuf::from("/g/내 드라이브/a"), &[]), Some("Google Drive"));
        assert_eq!(sync_service_with(&PathBuf::from("/home/u/iCloudDrive"), &[]), Some("iCloud Drive"));
        assert_eq!(sync_service_with(&PathBuf::from("/home/u/Documents/OneDrive백업"), &[]), None);
        assert_eq!(sync_service_with(&PathBuf::from("/home/u/Box/a"), &[]), None);
        assert_eq!(sync_service_with(&PathBuf::from("/home/u/Desktop"), &env), None);
    }

    #[test]
    fn local_file_is_not_online_only() {
        let p = std::env::temp_dir().join(format!("hz-cloud-{}", std::process::id()));
        std::fs::write(&p, b"x").unwrap();
        assert!(!online_only(&p));
        let _ = std::fs::remove_file(&p);
    }
}
