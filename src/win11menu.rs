//! 윈도우 11 새 오른쪽 클릭 메뉴(첫 화면) 등록. **설치한 경우만, 사용자가 고를 때만** (기본 꺼짐).
//!

//! 방법: '외부 위치(sparse)' 꾸러미(매니페스트만 있음)로 이 사용자에게만 앱 신원을 주고, 메뉴 글자·동작은 설치 폴더의
//! `hz-shellext.dll` (IExplorerCommand) 이 맡는다. 관리자 권한 없이 등록하는 길은 윈도우가 정한 셋뿐이다 (실기에서 확인
//! 1. **서명된 꾸러미** (믿을 수 있는 코드 서명 인증서) — 빌드 때 `HZ_SHELLEXT_MSIX_SIGNED` 로 넣으면 그걸 쓴다. 이 1.00 빌드에는 없음.
//! 2. **개발자 모드**가 켜진 PC — 매니페스트를 풀어 둔 채 `Add-AppxPackage -Register` (서명 없음).
//! 3. 서명 없는 꾸러미 + `-AllowUnsigned` — 윈도우 11 26300 에서 '서명 없는 꾸러미는 실행 활성화를 담을 수 없음'(0x80073D2B)으로
//!    거절됨 (관리자로 모든 사용자에게 설치할 때만 허용). 그래도 다른 길이 없을 때 한 번 시도하고, 거절되면 쉬운 말로 알린다.
//! - 고전 메뉴(「더 많은 옵션 표시」)·파일 연결은 건드리지 않는다. 끄기 = 꾸러미 등록 해제 + 넣은 파일 지우기.
//! - 포터블 exe 는 등록할 수 없다 (설치 폴더가 '외부 위치'여야 하므로).
//! - 네트워크 없음. PowerShell 은 윈도우에 들어 있는 것만, 이 두 명령에만 쓴다.

use std::path::{Path, PathBuf};

pub const PACKAGE_NAME: &str = "HamsooniZip.ContextMenu";
/// 설치 폴더에 넣는 파일들 (끌 때·완전 제거 때 이것만 지운다)
pub const FILES: &[&str] = &["hz-shellext.dll", "shellext.txt", "hz-logo-44.png", "hz-logo-150.png", "hamsooni-ctx.msix", "AppxManifest.xml"];

/// 등록 방법
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Signed,
    DevMode,
    Unsigned,
}

/// 개발자 모드가 켜져 있는가 (컴퓨터 영역 읽기만)
pub fn dev_mode() -> bool {
    crate::desktop::reg::get_dword(&format!(r"{}SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock", crate::desktop::HKLM), "AllowDevelopmentWithoutDevLicense") == Some(1)
}

/// 이 PC 에서 쓸 등록 방법
pub fn route() -> Route {
    if !SIGNED_MSIX.is_empty() {
        Route::Signed
    } else if dev_mode() {
        Route::DevMode
    } else {
        Route::Unsigned
    }
}

/// 지금 이 PC 에서 켤 수 있을 것으로 보이는가 (서명된 빌드이거나 개발자 모드). 아니면 설치 창에 안내만
pub fn likely_available() -> bool {
    supported() && route() != Route::Unsigned
}

const MSIX: &[u8] = include_bytes!("../assets/shellext/hamsooni-ctx.msix");
const DEV_MANIFEST: &[u8] = include_bytes!("../assets/shellext/AppxManifest-dev.xml");
/// 서명된 꾸러미 (있으면). build.rs 가 HZ_SHELLEXT_MSIX_SIGNED 를 넣음, 없으면 빈 값
const SIGNED_MSIX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hamsooni-ctx-signed.msix"));
const LOGO44: &[u8] = include_bytes!("../assets/shellext/hz-logo-44.png");
const LOGO150: &[u8] = include_bytes!("../assets/shellext/hz-logo-150.png");
/// 윈도우 대상 빌드에서만 들어 있음 (build.rs 가 HZ_SHELLEXT_DLL 을 넣음, 없으면 빈 값)
const DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hz-shellext.dll"));

fn dll_sha256(data: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).into()
}

/// 들어 있는 메뉴 DLL 과 같은 내용인가
pub fn dll_is_ours(data: &[u8]) -> bool {
    dll_sha256(data) == dll_sha256(DLL)
}

/// 디스크의 메뉴 DLL 이 이 실행 파일에 들어 있는 것과 같은가
pub fn dll_file_is_ours(path: &Path) -> bool {
    std::fs::read(path).ok().is_some_and(|b| dll_is_ours(&b))
}

/// 이 exe 에 메뉴 DLL 이 들어 있고 윈도우 11(빌드 22000 이상)인가
pub fn supported() -> bool {
    !DLL.is_empty() && windows_build() >= 22000
}

#[cfg(windows)]
fn windows_build() -> u32 {
    crate::diag::sys::os_build().unwrap_or(0)
}
#[cfg(not(windows))]
fn windows_build() -> u32 {
    0
}

/// 켜져 있는가: 우리 표시(레지스트리) + 설치 폴더에 DLL 이 있는지
pub fn enabled() -> bool {
    crate::desktop::reg::get(crate::desktop::APP_KEY_PUB, "Win11Menu").as_deref() == Some("1")
        && crate::desktop::installed_exe().and_then(|e| e.parent().map(|d| d.join("hz-shellext.dll"))).is_some_and(|p| p.is_file() && dll_file_is_ours(&p))
}

/// 메뉴 글자 파일 (지금 언어). DLL 이 읽는다. DLL 은 언제나 자기 옆의 hamsooni-zip.exe 만 실행한다 (경로를 파일에서 받지 않음)
pub fn strings_file(_exe: &Path) -> String {
    let t = crate::i18n::tr;
    let mut s = String::new();
    s.push_str(&format!("title={}\n", t("햄순이zip")));
    for (k, v) in [("extract-folder", "폴더 만들어 풀기"), ("extract-here", "여기에 풀기"), ("extract-to", "다른 위치에 풀기…"), ("test", "검사"), ("open", "열기"), ("compress", "압축하기…"), ("quickzip", "바로 ZIP 압축"), ("tidy-find", crate::tone::TIDY_FIND_MENU)] {
        s.push_str(&format!("v.{k}={}\n", t(v)));
    }
    s.push_str(&format!("exts={}\n", crate::desktop::ctx_exts().join(",")));
    s
}

/// 파일을 바꿔 쓴다. 대상이 쓰이는 중(dllhost 가 DLL 을 붙잡고 있음)이면 옛 파일 이름을 바꿔 비키게 한 뒤 쓴다.
fn write_replace(p: &Path, data: &[u8]) -> Result<(), String> {
    if std::fs::read(p).ok().as_deref() == Some(data) {
        return Ok(());
    }
    let tmp = p.with_extension("new");
    std::fs::write(&tmp, data).map_err(|e| crate::error::io_plain(&e))?;
    if std::fs::rename(&tmp, p).is_err() {
        let old = p.with_extension(format!("old{}", std::process::id()));
        let _ = std::fs::rename(p, &old);
        std::fs::rename(&tmp, p).map_err(|e| crate::error::io_plain(&e))?;
        let _ = std::fs::remove_file(&old);
    }
    Ok(())
}

/// 설치 폴더에 파일을 놓는다 (켜져 있을 때 업데이트·언어 바꿈에도 부름)
pub fn place_files(dir: &Path, exe: &Path) -> Result<(), String> {
    let dll_path = dir.join("hz-shellext.dll");
    write_replace(&dll_path, DLL)?;
    if !dll_file_is_ours(&dll_path) {
        std::fs::remove_file(&dll_path).ok();
        return Err(crate::t!("오른쪽 클릭 메뉴 파일이 달라서 등록하지 않았어요").into());
    }
    write_replace(&dir.join("shellext.txt"), strings_file(exe).as_bytes())?;
    write_replace(&dir.join("hz-logo-44.png"), LOGO44)?;
    write_replace(&dir.join("hz-logo-150.png"), LOGO150)?;
    match route() {
        Route::Signed => write_replace(&dir.join("hamsooni-ctx.msix"), SIGNED_MSIX)?,
        Route::DevMode => write_replace(&dir.join("AppxManifest.xml"), DEV_MANIFEST)?,
        Route::Unsigned => write_replace(&dir.join("hamsooni-ctx.msix"), MSIX)?,
    }
    Ok(())
}

/// PowerShell 한 줄 실행 (창 없이). 성공이면 Ok
fn powershell(cmd: &str) -> Result<(), String> {
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let ps = sys.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut c = std::process::Command::new(ps);
    c.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", cmd]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = c.output().map_err(|e| crate::error::io_plain(&e))?;
    if out.status.success() {
        Ok(())
    } else {
        let decoded = crate::platform::decode_cmd_output(&out.stderr);
        let msg = decoded.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
        Err(msg)
    }
}

fn ps_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

/// 켜기: 설치된 복사본이 있어야 한다
pub fn enable() -> Result<(), String> {
    if DLL.is_empty() {
        return Err(crate::t!("이 실행 파일에는 윈도우 11 새 메뉴 기능이 들어 있지 않아요").into());
    }
    if windows_build() < 22000 {
        return Err(crate::t!("윈도우 11 에서만 쓸 수 있어요").into());
    }
    let exe = crate::desktop::installed_exe().filter(|e| e.is_file()).ok_or_else(|| crate::t!("설치한 햄순이zip에서만 켤 수 있어요 (포터블 exe 는 새 메뉴에 등록할 수 없어요)").to_string())?;
    let dir = exe.parent().ok_or("?")?.to_path_buf();
    place_files(&dir, &exe)?;
    if !dll_file_is_ours(&dir.join("hz-shellext.dll")) {
        remove_files(&dir);
        return Err(crate::t!("오른쪽 클릭 메뉴 파일이 달라서 등록하지 않았어요").into());
    }
    // 같은 버전이 이미 등록돼 있으면 지우고 다시 (외부 위치가 바뀌었을 수 있음)
    let _ = powershell(&format!("Get-AppxPackage -Name {PACKAGE_NAME} | Remove-AppxPackage"));
    let r = route();
    let cmd = match r {
        Route::Signed => format!("Add-AppxPackage -Path {} -ExternalLocation {}", ps_quote(&dir.join("hamsooni-ctx.msix")), ps_quote(&dir)),
        Route::DevMode => format!("Add-AppxPackage -Register {} -ExternalLocation {}", ps_quote(&dir.join("AppxManifest.xml")), ps_quote(&dir)),
        Route::Unsigned => format!("Add-AppxPackage -Path {} -ExternalLocation {} -AllowUnsigned", ps_quote(&dir.join("hamsooni-ctx.msix")), ps_quote(&dir)),
    };
    if let Err(e) = powershell(&cmd) {
        remove_files(&dir);
        if r == Route::Unsigned {
            return Err(crate::t!("이 PC에서는 윈도우 11 새 메뉴에 넣을 수 없어요. 고전 메뉴(「더 많은 옵션 표시」 안)는 그대로 써요").into());
        }
        return Err(crate::t!("윈도우가 새 메뉴 등록을 거절했어요: {a0}", a0 = e));
    }
    crate::desktop::reg::set(crate::desktop::APP_KEY_PUB, "Win11Menu", "1")?;
    crate::desktop::notify_changed();
    crate::desktop::record_from_current();
    Ok(())
}

fn remove_files(dir: &Path) {
    for f in FILES {
        let p = dir.join(f);
        if p.is_file() && std::fs::remove_file(&p).is_err() {
            // dllhost 가 붙잡고 있으면 이름만 바꿔 두고, 다음 실행 때 치운다
            let _ = std::fs::rename(&p, dir.join(format!("{f}.del")));
        }
    }
    cleanup_leftovers(dir);
}

/// 지난번에 못 지운 `.del`·`.old*` 파일 치우기
pub fn cleanup_leftovers(dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            // write_replace 가 남기는 '<이름>.new' / '<이름>.old<번호>' 와 끄기가 남기는 '<파일>.del'
            let ours = FILES.iter().any(|f| {
                let stem = f.rsplit_once('.').map_or(*f, |(a, _)| a);
                n == format!("{f}.del") || n == format!("{stem}.new") || n.strip_prefix(stem).and_then(|r| r.strip_prefix(".old")).is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
            });
            if ours {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// 끄기: 꾸러미 등록 해제 + 넣은 파일 지우기. 고전 메뉴·파일 연결은 그대로. 지운 것이 있으면 true
pub fn disable() -> bool {
    let marked = crate::desktop::reg::get(crate::desktop::APP_KEY_PUB, "Win11Menu").is_some();
    let dir = crate::desktop::installed_exe().and_then(|e| e.parent().map(Path::to_path_buf)).or_else(crate::desktop::install_dir);
    let had_files = dir.as_ref().is_some_and(|d| d.join("hz-shellext.dll").is_file());
    if !marked && !had_files {
        return false;
    }
    let _ = powershell(&format!("Get-AppxPackage -Name {PACKAGE_NAME} | Remove-AppxPackage"));
    if let Some(d) = dir {
        remove_files(&d);
    }
    crate::desktop::reg::del_value(crate::desktop::APP_KEY_PUB, "Win11Menu");
    crate::desktop::notify_changed();
    crate::desktop::record_from_current();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn msix_is_manifest_only_and_unsigned_identity() {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(MSIX)).unwrap();
        let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
        assert_eq!(names, ["AppxManifest.xml", "AppxBlockMap.xml", "[Content_Types].xml"]);
        let mut m = String::new();
        std::io::Read::read_to_string(&mut z.by_name("AppxManifest.xml").unwrap(), &mut m).unwrap();
        assert!(m.contains("OID.2.25.311729368913984317654407730594956997722=1"));
        assert!(m.contains("<uap10:AllowExternalContent>true"));
        assert!(m.contains("AppListEntry=\"none\""));
        assert!(m.contains("5B1E7A3C-2D4F-4C8B-9A61-7E3D2F1C0A55"));
        // 블록 해시가 맞는지
        let mut bm = String::new();
        std::io::Read::read_to_string(&mut z.by_name("AppxBlockMap.xml").unwrap(), &mut bm).unwrap();
        assert!(bm.contains(&format!("Size=\"{}\"", m.len())));
    }
    #[test]
    fn strings_file_has_all_verbs() {
        let s = strings_file(Path::new(r"C:\x\hamsooni-zip.exe"));
        for k in ["title=", "v.extract-folder=", "v.extract-here=", "v.extract-to=", "v.test=", "v.open=", "v.compress=", "v.quickzip=", "v.tidy-find=", "exts=zip,"] {
            assert!(s.contains(k), "{k}");
        }
    }
    #[test]
    fn leftovers_only_ours() {
        let d = std::env::temp_dir().join(format!("hz-w11-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["hz-shellext.dll.del", "hz-shellext.old123", "hz-logo-44.new", "hz-shellext.oldx", "남의 파일.dll", "hamsooni-zip.exe"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        cleanup_leftovers(&d);
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, ["hamsooni-zip.exe", "hz-shellext.oldx", "남의 파일.dll"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn dev_manifest_has_no_unsigned_oid() {
        let m = std::str::from_utf8(DEV_MANIFEST).unwrap();
        assert!(!m.contains("2.25.311729368913984317654407730594956997722"));
        assert!(m.contains("HamsooniZip.ContextMenu") && m.contains("hz-shellext.dll") && m.contains("fileExplorerContextMenus"));
        assert!(SIGNED_MSIX.is_empty(), "이 빌드에는 서명된 꾸러미가 없어야 함");
    }

    #[test]
    fn embedded_dll_hash_rejects_other_bytes() {
        assert!(dll_is_ours(DLL));
        assert!(!dll_is_ours(b"not-the-dll"));
        let d = std::env::temp_dir().join(format!("hz-dllhash-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("hz-shellext.dll");
        std::fs::write(&p, b"tampered").unwrap();
        assert!(!dll_file_is_ours(&p));
        std::fs::write(&p, DLL).unwrap();
        assert!(dll_file_is_ours(&p));
        std::fs::remove_dir_all(&d).ok();
    }
}
