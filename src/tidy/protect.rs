//! 「압축 파일 정리」 — 시스템·프로그램 폴더 보호 (기획서 '시스템·프로그램 파일 보호')
//!

//! 1단계 막기: 윈도우·설치된 프로그램·ProgramData·AppData·「프로그램 제거」 목록의 InstallLocation·시스템 폴더
//! 다른 사용자 폴더·SYSTEM 속성 파일 → 목록에 안 나오고 지울 수 없음. 지우기 직전에도 한 번 더 본다(이중 잠금).
//! 2단계 경고: .exe 와 .dll 이 함께 있는 하위 폴더(프로그램 폴더로 보임) → 묶음 정리에서 빼고, 직접 고르면 경고 창.
//!

//! 위치는 알려진 폴더 API(+ 같은 뜻의 환경 변수)로 얻고, 폴더 '이름'으로 판단하지 않는다(시스템 폴더 이름 몇 개만 예외).
//! 경로는 정규화(대소문자·\\?\ 접두어·끝 구분자·짧은 8.3 이름·'..')한 뒤 비교한다.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// %SystemRoot%
    Windows,
    /// Program Files · Program Files (x86) · ProgramData
    Programs,
    /// AppData (Local · Roaming · LocalLow)
    AppData,
    /// 「프로그램 제거」 목록의 설치 위치
    Installed,
    /// $Recycle.Bin · System Volume Information · Recovery · $WinREAgent
    System,
    /// 시스템 드라이브의 루트 자체
    DriveRoot,
    /// C:\Users\다른이름
    OtherUser,
    /// SYSTEM 속성 파일
    SystemAttr,
}

/// FILE_ATTRIBUTE_SYSTEM
pub const ATTR_SYSTEM: u32 = 0x4;

/// 비교용 정규화: '/' 구분, 소문자, NFC, 접두어·끝 구분자 없음, '.'·'..' 정리
pub fn norm(p: &Path) -> String {
    let long = long_name(p);
    let mut s = long.to_string_lossy().replace('\\', "/");
    for pre in ["//?/UNC/", "//?/unc/"] {
        if let Some(r) = s.strip_prefix(pre) {
            s = format!("//{r}");
        }
    }
    for pre in ["//?/", "//./"] {
        if let Some(r) = s.strip_prefix(pre) {
            s = r.to_string();
        }
    }
    use unicode_normalization::UnicodeNormalization;
    let s: String = s.nfc().collect::<String>().to_lowercase();
    let unc = s.starts_with("//");
    let abs = s.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in s.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                // 드라이브 이름(c:)은 넘어가지 않는다
                if parts.last().is_some_and(|l| !l.ends_with(':')) {
                    parts.pop();
                }
            }
            x => {
                // 윈도우는 이름 끝의 점·빈칸을 무시한다 ('C:\Windows.\' = 'C:\Windows') — 끝 점으로 막는 곳을 비켜 가지 못하게
                let t = x.trim_end_matches(['.', ' ']);
                if !t.is_empty() {
                    parts.push(t);
                }
            }
        }
    }
    let body = parts.join("/");
    if unc {
        format!("//{body}")
    } else if abs {
        format!("/{body}")
    } else {
        body
    }
}

/// 짧은 8.3 이름(PROGRA~1 등)을 긴 이름으로 (윈도우에서 '~' 가 있고 실제로 있을 때만)
fn long_name(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if p.to_string_lossy().contains('~') {
            use std::os::windows::ffi::{OsStrExt, OsStringExt};
            use windows_sys::Win32::Storage::FileSystem::GetLongPathNameW;
            let glpn = |q: &Path| -> Option<PathBuf> {
                let w: Vec<u16> = q.as_os_str().encode_wide().chain([0]).collect();
                let mut buf = vec![0u16; 32_768];
                // SAFETY: NUL 로 끝나는 입력, 버퍼 길이 전달
                let n = unsafe { GetLongPathNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
                (n > 0 && n < buf.len()).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
            };
            if let Some(l) = glpn(p) {
                return l;
            }
            // 실기: 아직 없는 파일(C:\PROGRA~1\없는\x.zip)은 통째로는 못 바꿈 → 있는 가장 가까운 위쪽 폴더만 긴 이름으로
            let mut rest: Vec<&std::ffi::OsStr> = Vec::new();
            let mut cur = p;
            while let (Some(name), Some(parent)) = (cur.file_name(), cur.parent()) {
                rest.push(name);
                cur = parent;
                if let Some(mut l) = glpn(cur) {
                    for r in rest.iter().rev() {
                        l.push(r);
                    }
                    return l;
                }
            }
        }
    }
    p.to_path_buf()
}

fn under(p: &str, root: &str) -> bool {
    !root.is_empty() && (p == root || (p.starts_with(root) && p.as_bytes().get(root.len()) == Some(&b'/')))
}

/// 막을 폴더 모음 (찾기를 시작할 때 한 번 만들어 메모리에만 둠)
#[derive(Clone, Debug, Default)]
pub struct ProtectSet {
    rules: Vec<(String, Reason)>,
    users_root: Option<String>,
    me: Option<String>,
    system_drive: Option<String>,
}

const SYSTEM_NAMES: &[&str] = &["$recycle.bin", "system volume information", "$winreagent", "config.msi", "$windows.~bt", "$windows.~ws", "$getcurrent", "$sysreset", "$windows.~ls"];

/// 드라이브 바로 아래에 있으면 윈도우·설치·드라이버·복구용인 폴더 (설치 캐시·이전 윈도우·제조사 복구 파일)
const DRIVE_TOP_NAMES: &[&str] = &["recovery", "boot", "efi", "msocache", "windows.old", "perflogs", "swsetup", "esd", "intel", "amd", "nvidia", "drivers", "onedrivetemp", "$windows.~bt", "msi"];

impl ProtectSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, p: &Path, r: Reason) {
        let n = norm(p);
        // 너무 넓은 값(드라이브 루트·빈 값)은 그 이유로 따로 다룬다 — 막는 쪽으로
        if n.is_empty() {
            return;
        }
        if !self.rules.iter().any(|(x, _)| *x == n) {
            self.rules.push((n, r));
        }
    }

    pub fn set_users(&mut self, users_root: &Path, me: &Path) {
        self.users_root = Some(norm(users_root));
        self.me = Some(norm(me));
    }

    pub fn set_system_drive(&mut self, root: &Path) {
        self.system_drive = Some(norm(root));
    }

    /// 경로만 보고 막을지 (폴더·파일 모두)
    pub fn blocked(&self, p: &Path) -> Option<Reason> {
        let n = norm(p);
        for (root, r) in &self.rules {
            if under(&n, root) {
                return Some(*r);
            }
        }
        let segs: Vec<&str> = n.trim_start_matches('/').split('/').collect();
        if segs.iter().any(|s| SYSTEM_NAMES.contains(s)) {
            return Some(Reason::System);
        }
        // 드라이브 바로 아래 Recovery·MSOCache·Windows.old·드라이버 설치 폴더 등 (c:/recovery …)
        if segs.len() >= 2 && segs[0].ends_with(':') && DRIVE_TOP_NAMES.contains(&segs[1]) {
            return Some(Reason::System);
        }
        if self.system_drive.as_ref().is_some_and(|d| n == *d) {
            return Some(Reason::DriveRoot);
        }
        if let (Some(u), Some(me)) = (&self.users_root, &self.me) {
            if under(&n, u) && n != *u && !under(&n, me) {
                return Some(Reason::OtherUser);
            }
        }
        None
    }

    /// 경로 + 실제 위치: 바로 가기 링크·정션(폴더 연결)이 막는 곳을 가리키면 그것도 막음.
    /// 아직 없는 경로는 있는 가장 가까운 위쪽 폴더의 실제 위치로 본다
    pub fn blocked_real(&self, p: &Path) -> Option<Reason> {
        if let Some(r) = self.blocked(p) {
            return Some(r);
        }
        let mut rest: Vec<std::ffi::OsString> = Vec::new();
        let mut cur = p.to_path_buf();
        loop {
            if let Ok(c) = std::fs::canonicalize(&cur) {
                let mut real = c;
                for r in rest.iter().rev() {
                    real.push(r);
                }
                return self.blocked(&real);
            }
            match (cur.file_name().map(|n| n.to_os_string()), cur.parent().map(Path::to_path_buf)) {
                (Some(n), Some(par)) => {
                    rest.push(n);
                    cur = par;
                }
                _ => return None,
            }
        }
    }

    /// 파일: 경로 + 속성 (SYSTEM 속성이면 막음) + 시스템 드라이브 루트에 바로 놓인 파일
    pub fn blocked_file(&self, p: &Path, attrs: u32) -> Option<Reason> {
        if let Some(r) = self.blocked(p) {
            return Some(r);
        }
        if let Some(d) = &self.system_drive {
            let n = norm(p);
            if under(&n, d) && !n[d.len() + 1..].contains('/') {
                return Some(Reason::DriveRoot);
            }
        }
        (attrs & ATTR_SYSTEM != 0).then_some(Reason::SystemAttr)
    }

    /// 지금 이 PC 의 막을 폴더 (윈도우 밖에서는 레지스트리(시험용 가짜)만)
    pub fn from_system() -> Self {
        let mut s = Self::new();
        use crate::desktop::{known_folder_path as kf, KnownFolder as K};
        let mut add_opt = |p: Option<PathBuf>, r: Reason| {
            if let Some(p) = p.filter(|p| !p.as_os_str().is_empty()) {
                s.add(&p, r);
            }
        };
        for (k, r) in [(K::Windows, Reason::Windows), (K::ProgramFiles, Reason::Programs), (K::ProgramFilesX86, Reason::Programs), (K::ProgramData, Reason::Programs), (K::LocalAppData, Reason::AppData), (K::RoamingAppData, Reason::AppData), (K::LocalAppDataLow, Reason::AppData)] {
            add_opt(kf(k), r);
        }
        // 같은 뜻의 환경 변수도 더함 (알려진 폴더를 못 얻었을 때 대비 — 더 막는 쪽)
        #[cfg(windows)]
        for (k, r) in [("SystemRoot", Reason::Windows), ("windir", Reason::Windows), ("ProgramFiles", Reason::Programs), ("ProgramFiles(x86)", Reason::Programs), ("ProgramW6432", Reason::Programs), ("ProgramData", Reason::Programs), ("LOCALAPPDATA", Reason::AppData), ("APPDATA", Reason::AppData)] {
            add_opt(std::env::var_os(k).map(PathBuf::from), r);
        }
        #[cfg(windows)]
        if let Some(l) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            if let Some(p) = l.parent() {
                add_opt(Some(p.join("LocalLow")), Reason::AppData);
            }
        }
        for p in install_locations() {
            s.add(&p, Reason::Installed);
        }
        #[cfg(windows)]
        {
            let me = kf(K::Profile).or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
            let users = kf(K::UserProfiles).or_else(|| me.as_ref().and_then(|m| m.parent().map(Path::to_path_buf)));
            if let (Some(u), Some(m)) = (users, me) {
                s.set_users(&u, &m);
            }
            if let Some(w) = kf(K::Windows).or_else(|| std::env::var_os("SystemRoot").map(PathBuf::from)) {
                if let Some(std::path::Component::Prefix(pre)) = w.components().next() {
                    s.set_system_drive(Path::new(&format!("{}\\", pre.as_os_str().to_string_lossy())));
                }
            }
        }
        s
    }
}

/// 「프로그램 제거」 목록(HKLM·HKLM 32비트·HKCU)의 InstallLocation 값들 (읽기만)
pub fn install_locations() -> Vec<PathBuf> {
    use crate::desktop::reg;
    const UN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    const UN32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut out = Vec::new();
    for base in [format!("{}{UN}", crate::desktop::HKLM), format!("{}{UN32}", crate::desktop::HKLM), UN.to_string()] {
        for k in reg::subkeys(&base) {
            if let Some(v) = reg::get(&format!("{base}\\{k}"), "InstallLocation") {
                let v = v.trim().trim_matches('"').trim();
                if !v.is_empty() {
                    out.push(PathBuf::from(v));
                }
            }
        }
    }
    out
}

/// 2단계 경고: 이 폴더가 프로그램 폴더로 보이는지 (.exe 와 .dll 이 함께 있음). 찾기 대상 폴더의 최상위는 보지 않는다
pub fn looks_program_dir(dir: &Path, scan_root: &Path) -> bool {
    if norm(dir) == norm(scan_root) {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    let (mut exe, mut dll) = (false, false);
    for e in rd.flatten().take(50_000) {
        let n = e.file_name().to_string_lossy().to_lowercase();
        exe |= n.ends_with(".exe");
        dll |= n.ends_with(".dll");
        if exe && dll {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(norm(Path::new(r"\\?\C:\Program Files\")), "c:/program files");
        assert_eq!(norm(Path::new(r"C:\PROGRAM FILES\App\..\x.zip")), "c:/program files/x.zip");
        assert_eq!(norm(Path::new(r"c:/Users/me/./Downloads//a.zip")), "c:/users/me/downloads/a.zip");
        assert_eq!(norm(Path::new(r"\\?\UNC\srv\share\a")), "//srv/share/a");
        assert_eq!(norm(Path::new(r"C:\..\..\Windows")), "c:/windows");
        assert_eq!(norm(Path::new("/home/u/")), "/home/u");
    }

    fn set() -> ProtectSet {
        let mut s = ProtectSet::new();
        s.add(Path::new(r"C:\Windows"), Reason::Windows);
        s.add(Path::new(r"C:\Program Files"), Reason::Programs);
        s.add(Path::new(r"C:\Program Files (x86)"), Reason::Programs);
        s.add(Path::new(r"C:\ProgramData"), Reason::Programs);
        s.add(Path::new(r"C:\Users\me\AppData\Local"), Reason::AppData);
        s.add(Path::new(r"C:\Users\me\AppData\Roaming"), Reason::AppData);
        s.add(Path::new(r"D:\Games\Star"), Reason::Installed);
        s.set_users(Path::new(r"C:\Users"), Path::new(r"C:\Users\me"));
        s.set_system_drive(Path::new(r"C:\"));
        s
    }

    /// 시험 #7 (보호 부분): 막을 곳 아래는 대소문자·접두어·'..'·끝 구분자를 바꿔도 막힘, 내 폴더는 안 막힘
    #[test]
    fn blocks_system_and_program_places() {
        let s = set();
        let b = |p: &str| s.blocked(Path::new(p));
        assert_eq!(b(r"C:\Windows\Installer\x.zip"), Some(Reason::Windows));
        assert_eq!(b(r"\\?\c:\windows\temp\a.7z"), Some(Reason::Windows));
        assert_eq!(b(r"C:\Program Files\Game\data.zip"), Some(Reason::Programs));
        assert_eq!(b(r"c:\program files (x86)\x\y.zip"), Some(Reason::Programs));
        assert_eq!(b(r"C:\ProgramData\pkg.zip"), Some(Reason::Programs));
        assert_eq!(b(r"C:\Users\me\AppData\Local\Temp\a.zip"), Some(Reason::AppData));
        assert_eq!(b(r"C:\Users\me\Downloads\..\AppData\Roaming\a.zip"), Some(Reason::AppData));
        assert_eq!(b(r"D:\Games\Star\pak\lang.zip"), Some(Reason::Installed));
        assert_eq!(b(r"D:\$RECYCLE.BIN\S-1\a.zip"), Some(Reason::System));
        assert_eq!(b(r"E:\System Volume Information\a.zip"), Some(Reason::System));
        assert_eq!(b(r"C:\Recovery\a.zip"), Some(Reason::System));
        assert_eq!(s.blocked_file(Path::new(r"C:\a.zip"), 0), Some(Reason::DriveRoot));
        assert_eq!(s.blocked_file(Path::new(r"D:\a.zip"), 0), None);
        assert_eq!(b(r"C:\"), Some(Reason::DriveRoot));
        assert_eq!(b(r"C:\Users\other\Downloads\a.zip"), Some(Reason::OtherUser));
        assert_eq!(b(r"C:\Users\Public\a.zip"), Some(Reason::OtherUser));
        // 막지 않는 곳
        assert_eq!(b(r"C:\Users\me\Downloads\a.zip"), None);
        assert_eq!(b(r"C:\Users\me\Desktop\Program Files\a.zip"), None, "이름만 같은 폴더는 막지 않음(위치로 판단)");
        assert_eq!(b(r"C:\Windows2\a.zip"), None);
        assert_eq!(b(r"D:\자료\a.zip"), None);
        assert_eq!(b(r"C:\Users"), None);
        assert_eq!(s.blocked_file(Path::new(r"C:\Users\me\Downloads\a.zip"), ATTR_SYSTEM), Some(Reason::SystemAttr));
    }

    /// 윈도우가 같은 곳으로 읽는 여러 모양 — 끝의 점·빈칸, \\?\\ · \\.\\ 접두어, 대소문자, '..', 구분자 섞임 — 모두 막힘
    #[test]
    fn same_place_in_every_spelling_is_blocked() {
        let s = set();
        let b = |p: &str| s.blocked(Path::new(p));
        for p in [
            r"C:\Windows.\System32\a.zip",
            r"C:\Windows \System32\a.zip",
            r"C:\Windows. . \a.zip",
            r"C:\WINDOWS\system32\a.zip",
            r"\\?\C:\Windows\System32\a.zip",
            r"\\.\C:\Windows\a.zip",
            r"C:/Windows/System32/../SysWOW64/a.zip",
            r"C:\Users\me\Downloads\..\..\..\Windows\a.zip",
            r"c:\windows\\\a.zip",
        ] {
            assert_eq!(b(p), Some(Reason::Windows), "{p}");
        }
        for p in [r"C:\Program Files.\x.zip", r"\\?\c:\program files (x86) \x.zip", r"C:\ProgramData.\Package Cache\x.zip"] {
            assert_eq!(b(p), Some(Reason::Programs), "{p}");
        }
        assert_eq!(b(r"C:\Users\me\AppData\Local.\Temp\a.zip"), Some(Reason::AppData));
        assert_eq!(b(r"D:\Games\Star.\pak\a.zip"), Some(Reason::Installed));
        assert_eq!(b(r"C:\Users\Other.\Downloads\a.zip"), Some(Reason::OtherUser));
        assert_eq!(s.blocked_file(Path::new(r"C:\.\a.zip"), 0), Some(Reason::DriveRoot));
        // 내 폴더는 끝 점을 붙여도 내 폴더
        assert_eq!(b(r"C:\Users\me\Downloads.\a.zip"), None);
    }

    /// 드라이브 바로 아래 설치·복구·드라이버 폴더 (어느 드라이브든), 시스템 이름 폴더는 어디에 있든
    #[test]
    fn drive_top_install_and_recovery_folders() {
        let s = set();
        let b = |p: &str| s.blocked(Path::new(p));
        for p in [r"C:\MSOCache\All Users\x.zip", r"C:\Windows.old\a.zip", r"D:\Recovery\a.zip", r"C:\NVIDIA\DisplayDriver\a.zip", r"C:\AMD\Chipset\a.zip", r"C:\Intel\x.zip", r"C:\SWSetup\sp1.zip", r"C:\ESD\Windows\a.zip", r"C:\Drivers\a.zip", r"E:\$GetCurrent\a.zip", r"D:\$SysReset\a.zip", r"C:\$Windows.~BT\a.zip", r"C:\PerfLogs\a.zip", r"C:\Boot\a.zip", r"C:\EFI\a.zip", r"D:\자료\$RECYCLE.BIN\a.zip"] {
            assert_eq!(b(p), Some(Reason::System), "{p}");
        }
        // 드라이브 바로 아래가 아니면 이름만 같은 사용자 폴더 — 막지 않음
        for p in [r"C:\Users\me\Downloads\NVIDIA\a.zip", r"D:\자료\Drivers\a.zip", r"C:\Users\me\Documents\Recovery\a.zip"] {
            assert_eq!(b(p), None, "{p}");
        }
    }

    /// 링크·정션이 막는 곳을 가리키면 실제 위치로 막힘 (리눅스 심볼릭 링크로 시험, 윈도우 정션은 실기에서 확인)
    #[cfg(unix)]
    #[test]
    fn links_into_protected_places_are_blocked() {
        let b = std::env::temp_dir().join(format!("hz-protect-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        let prog = b.join("Program Files");
        std::fs::create_dir_all(prog.join("Game")).unwrap();
        std::fs::write(prog.join("Game/data.zip"), b"PK").unwrap();
        let mine = b.join("me/Downloads");
        std::fs::create_dir_all(&mine).unwrap();
        std::os::unix::fs::symlink(prog.join("Game"), mine.join("게임 바로가기")).unwrap();
        std::os::unix::fs::symlink(&prog, b.join("me/pf")).unwrap();
        let mut s = ProtectSet::new();
        s.add(&prog, Reason::Programs);
        let link = mine.join("게임 바로가기");
        assert_eq!(s.blocked(&link.join("data.zip")), None, "글자만 보면 내 폴더");
        assert_eq!(s.blocked_real(&link.join("data.zip")), Some(Reason::Programs));
        assert_eq!(s.blocked_real(&link), Some(Reason::Programs));
        assert_eq!(s.blocked_real(&b.join("me/pf/새 폴더/없는 파일.zip")), Some(Reason::Programs), "아직 없는 경로도 위쪽 실제 위치로");
        assert_eq!(s.blocked_real(&mine.join("a.zip")), None);
        let _ = std::fs::remove_dir_all(&b);
    }

    /// 시험 #7 (레지스트리 부분): 「프로그램 제거」 목록의 InstallLocation 을 읽어 막음 (시험용 가짜 레지스트리)
    #[cfg(not(feature = "store"))]
    #[test]
    fn reads_install_locations() {
        use crate::desktop::reg;
        let base = format!("{}SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", crate::desktop::HKLM);
        reg::set(&format!("{base}\\HzTestGame"), "InstallLocation", "\"/tmp/hz-protect-game\"").unwrap();
        reg::set(&format!("{base}\\HzTestEmpty"), "InstallLocation", "  ").unwrap();
        let v = install_locations();
        assert!(v.contains(&PathBuf::from("/tmp/hz-protect-game")), "{v:?}");
        assert!(!v.iter().any(|p| p.as_os_str().is_empty()));
        let s = ProtectSet::from_system();
        assert_eq!(s.blocked(Path::new("/tmp/hz-protect-game/data/a.zip")), Some(Reason::Installed));
        reg::del_tree(&format!("{base}\\HzTestGame"));
        reg::del_tree(&format!("{base}\\HzTestEmpty"));
    }

    /// 시험 #8 (판별 부분): .exe + .dll 있는 하위 폴더는 프로그램 폴더로 봄, 찾기 대상 최상위는 보지 않음
    #[test]
    fn program_dir_detection() {
        let b = std::env::temp_dir().join(format!("hz-protect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        let game = b.join("게임");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("Game.EXE"), "x").unwrap();
        std::fs::write(game.join("engine.dll"), "x").unwrap();
        std::fs::write(b.join("setup.exe"), "x").unwrap();
        std::fs::write(b.join("a.dll"), "x").unwrap();
        let only_exe = b.join("도구");
        std::fs::create_dir_all(&only_exe).unwrap();
        std::fs::write(only_exe.join("tool.exe"), "x").unwrap();
        assert!(looks_program_dir(&game, &b));
        assert!(!looks_program_dir(&b, &b), "최상위(다운로드 바로 아래)는 보지 않음");
        assert!(!looks_program_dir(&only_exe, &b));
        let _ = std::fs::remove_dir_all(&b);
    }
}
