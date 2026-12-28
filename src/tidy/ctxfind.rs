//! 탐색기 「이 폴더에서 해바라기씨 찾기」의 시작 폴더 검사.
//! 윈도우 폴더·휴지통·시스템 복구 폴더는 안내만 하고 찾지 않는다. 프로그램 폴더·드라이브 맨 위·네트워크 공유 맨 위는 한 번 묻는다.
use super::is_server_root;
use super::protect::{norm, ProtectSet, Reason};
use std::path::Path;

/// 한 번 물어보고 찾는 넓은 위치
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wide {
    Programs,
    DriveRoot,
    ServerRoot,
}

/// 우클릭으로 고른 폴더를 바로 찾을지
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Ready,
    /// 윈도우 폴더·$Recycle.Bin·System Volume Information 등
    RefuseWindows,
    Ask(Wide),
}

/// 드라이브 맨 위인가 (`C:\`, `D:`). 알려진 폴더가 아니라 경로 모양으로 본다.
pub fn is_volume_root(p: &Path) -> bool {
    let n = norm(p);
    let t = n.trim_end_matches('/');
    let b = t.as_bytes();
    b.len() == 2 && b[1] == b':' && b[0].is_ascii_alphabetic()
}

/// `$Recycle.Bin` 또는 `System Volume Information` 아래(또는 그 폴더 자체)인가
fn is_named_system(p: &Path) -> bool {
    norm(p)
        .trim_start_matches('/')
        .split('/')
        .any(|s| matches!(s, "$recycle.bin" | "system volume information"))
}

/// 우클릭 찾기를 이 폴더에서 시작해도 되는가
pub fn start_kind(p: &Path, protect: &ProtectSet) -> Start {
    if is_named_system(p) {
        return Start::RefuseWindows;
    }
    match protect.blocked_real(p) {
        Some(Reason::Windows) | Some(Reason::System) => Start::RefuseWindows,
        Some(Reason::Programs) => Start::Ask(Wide::Programs),
        Some(Reason::DriveRoot) => Start::Ask(Wide::DriveRoot),
        _ if is_volume_root(p) => Start::Ask(Wide::DriveRoot),
        _ if is_server_root(p) => Start::Ask(Wide::ServerRoot),
        _ => Start::Ready,
    }
}

/// 확인한 넓은 위치 안을 찾을 때, 이 막기 이유를 그대로 적용할지
pub fn still_blocked(reason: Option<Reason>, wide: Option<Wide>) -> bool {
    match reason {
        None => false,
        Some(Reason::Programs) if wide == Some(Wide::Programs) => false,
        Some(Reason::DriveRoot) if wide == Some(Wide::DriveRoot) => false,
        Some(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_with_windows(win: &Path) -> ProtectSet {
        let mut s = ProtectSet::new();
        s.add(win, Reason::Windows);
        s
    }

    /// 대소문자·슬래시·끝 점·빈칸으로 윈도우 폴더를 비켜 가지 못하게
    #[test]
    fn refuses_windows_and_named_system_in_many_spellings() {
        let win = Path::new(r"C:\Windows");
        let p = set_with_windows(win);
        let cases = [
            r"C:\Windows",
            r"c:\windows",
            r"C:/Windows/System32",
            r"C:\WINDOWS\Fonts",
            r"C:\Windows.\System32",
            r"C:\Windows. . \",
            r"C:\Windows ",
        ];
        for c in cases {
            assert_eq!(start_kind(Path::new(c), &p), Start::RefuseWindows, "{c}");
        }
        for c in [
            r"C:\$Recycle.Bin",
            r"d:\$recycle.bin\S-1-5-18",
            r"E:\System Volume Information",
            r"e:\SYSTEM VOLUME INFORMATION\a",
        ] {
            assert_eq!(
                start_kind(Path::new(c), &ProtectSet::new()),
                Start::RefuseWindows,
                "{c}"
            );
        }
    }

    #[test]
    fn program_files_and_drive_roots_ask_once() {
        let mut p = ProtectSet::new();
        p.add(Path::new(r"C:\Program Files"), Reason::Programs);
        p.add(Path::new(r"C:\Program Files (x86)"), Reason::Programs);
        p.set_system_drive(Path::new(r"C:\"));
        assert_eq!(
            start_kind(Path::new(r"C:\Program Files"), &p),
            Start::Ask(Wide::Programs)
        );
        assert_eq!(
            start_kind(Path::new(r"C:\Program Files\Foo"), &p),
            Start::Ask(Wide::Programs)
        );
        assert_eq!(
            start_kind(Path::new(r"C:\"), &p),
            Start::Ask(Wide::DriveRoot)
        );
        assert_eq!(
            start_kind(Path::new(r"D:\"), &p),
            Start::Ask(Wide::DriveRoot)
        );
        assert_eq!(
            start_kind(Path::new(r"D:"), &p),
            Start::Ask(Wide::DriveRoot)
        );
    }

    #[test]
    fn ordinary_folder_is_ready() {
        let p = set_with_windows(Path::new(r"C:\Windows"));
        assert_eq!(
            start_kind(Path::new(r"C:\Users\me\Downloads"), &p),
            Start::Ready
        );
    }

    #[test]
    fn symlink_into_windows_is_refused() {
        let b = std::env::temp_dir().join(format!("hz-ctxfind-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        let win = b.join("Windows");
        let link = b.join("not-windows");
        std::fs::create_dir_all(&win).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&win, &link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&win, &link).unwrap();
        let p = set_with_windows(&win);
        assert_eq!(
            start_kind(&link, &p),
            Start::RefuseWindows,
            "실제 위치가 윈도우 폴더면 거절"
        );
        let _ = std::fs::remove_dir_all(&b);
        let _ = std::fs::remove_file(&link);
    }

    #[test]
    fn eight_dot_three_name_uses_long_form_when_expandable() {
        let w = set_with_windows(Path::new(r"C:\Windows"));
        assert_eq!(
            start_kind(Path::new(r"C:\Windows\SysWOW64"), &w),
            Start::RefuseWindows
        );
        // 윈도우에서 짧은 이름이 실제로 있으면 긴 이름으로 풀어 프로그램 폴더로 본다.
        // 리눅스에는 8.3 이 없어 그대로 두면 Ready 이다.
        let mut p = ProtectSet::new();
        p.add(Path::new(r"C:\Program Files"), Reason::Programs);
        let kind = start_kind(Path::new(r"C:\Progra~1"), &p);
        #[cfg(windows)]
        {
            if Path::new(r"C:\Progra~1").exists() {
                assert_eq!(kind, Start::Ask(Wide::Programs));
            }
        }
        #[cfg(not(windows))]
        {
            assert_eq!(kind, Start::Ready);
        }
    }
}
