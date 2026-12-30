//! 바탕화면 바로가기 · 시작 프로그램 · 파일 형식 연결 · 탐색기 오른쪽 클릭 메뉴 · 프로그램 설치(복사본) · 완전 제거.
//! 시작 프로그램·연결·오른쪽 클릭 메뉴는 기본 꺼짐이고, 사용자가 켰을 때만 쓴다.
//!

//! 건드리는 곳은 이것뿐이다 (이 앱이 만든 것만, 전부 사용자 영역 HKCU 와 사용자 폴더)
//!   - 바탕화면(및 시작 메뉴) 폴더의 `햄순이zip.lnk`
//!   - HKCU\Software\Microsoft\Windows\CurrentVersion\Run 의 값 `HamsooniZip` (시작 프로그램)
//!   - HKCU\Software\Classes\HamsooniZip.Archive (+ \Applications\hamsooni-zip.exe), 그리고 각 확장자 키(.zip 등)의
//!     기본값/OpenWithProgids 항목 — 바꾸기 전 원래 기본값을 `HamsooniZip.Prev` 로 적어 두었다가 제거 때 되돌린다.
//!     윈도우나 다른 앱이 이미 여는 확장자는 기본값을 바꾸지 않고 OpenWithProgids·기본 앱(Capabilities) 목록에만 올린다
//!     (`HamsooniZip.Mode` 값으로 표시). 이미 맡은 처리기 판단에 HKLM 은 읽기만 한다.
//!   - HKCU\Software\Classes 아래 `*\shell`·`Directory\shell`·`SystemFileAssociations\.<확장자>\shell` 의 `HamsooniZip` 묶음 메뉴
//!   - HKCU\Software\HamsooniZip (이 앱 설정 표시·기본 앱 Capabilities), HKCU\Software\RegisteredApplications
//!     그리고 설치했을 때 Uninstall\HamsooniZip
//!   - %LOCALAPPDATA%\HamsooniZip (임시·충돌 보고서) / 휴대용 모드의 exe 옆 tmp, crash, hamsooni-zip.portable
//!   - 「전체 설치하기」를 눌렀을 때 %LOCALAPPDATA%\Programs\HamsooniZip 에 exe 복사본
//!

//! HKLM(관리자 영역)과 서비스·드라이버는 쓰지 않는다. 예약 압축의 작업 스케줄러 등록은 schedule.rs 가 따로 맡는다.

use std::path::{Path, PathBuf};

/// reg 경로 앞에 붙이면 컴퓨터 영역(HKLM)을 읽기만 한다
pub(crate) const HKLM: &str = r"HKLM\";
/// 연결 대상 확장자 (점 없이)
pub const EXTS: &[&str] = &[
    "zip", "zipx", "jar", "apk", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst",
    "tzst", "iso", "img", "udf", "dmg", "vhd", "wim", "cab", "lzh", "lha", "arj", "cpio",
    "lz", "lzma", "lz4",
];
/// 분할 조각 확장자 (연결은 기본 꺼짐. 사용자가 연결을 켤 때만 형식별 1/n 아이콘을 씀)
pub const SPLIT_EXTS: &[&str] = &["z01", "z02", "z03", "z04", "z05", "001", "002", "003", "r00", "r01", "r02"];

/// 확장자가 쓰는 형식 아이콘 그룹 이름
pub fn icon_group(ext: &str) -> &'static str {
    let e = ext.to_ascii_lowercase();
    let e = e.as_str();
    if is_zip_span_ext(e) {
        return "zipvol";
    }
    if is_rar_vol_ext(e) {
        return "rarvol";
    }
    if is_numbered_vol_ext(e) {
        return "vol";
    }
    match e {
        "zip" | "zipx" | "jar" | "apk" => "zip",
        "7z" => "7z",
        "rar" => "rar",
        "iso" | "img" | "udf" | "dmg" | "vhd" | "vhdx" | "wim" => "iso",
        "gz" | "tgz" => "gz",
        "xz" | "txz" => "xz",
        "zst" | "tzst" => "zst",
        "tar" | "bz2" | "tbz2" | "lz" | "lzma" | "lz4" | "cpio" => "tar",
        _ => "arc",
    }
}

fn is_zip_span_ext(e: &str) -> bool {
    e.len() >= 3 && e.starts_with('z') && e[1..].bytes().all(|b| b.is_ascii_digit())
}
fn is_rar_vol_ext(e: &str) -> bool {
    e.len() >= 3 && e.starts_with('r') && e[1..].bytes().all(|b| b.is_ascii_digit())
}
fn is_numbered_vol_ext(e: &str) -> bool {
    e.len() >= 3 && e.bytes().all(|b| b.is_ascii_digit())
}

/// `HamsooniZip.zip` 같이 형식 그룹별 ProgID
pub fn prog_id_for(ext: &str) -> String {
    format!("HamsooniZip.{}", icon_group(ext))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnownFolder {
    Desktop,
    Documents,
    Downloads,
    Programs,
    // 압축 파일 정리에서 막을 폴더 (알려진 폴더 API 로 위치를 얻음)
    ProgramFiles,
    ProgramFilesX86,
    ProgramData,
    Windows,
    LocalAppData,
    RoamingAppData,
    LocalAppDataLow,
    UserProfiles,
    Profile,
}

/// 윈도우 셸의 알려진 폴더 경로 (윈도우 전용; 그 밖에서는 None)
pub fn known_folder_path(_k: KnownFolder) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        known::known_folder_kind(_k)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
pub(crate) mod known {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use super::KnownFolder;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

    const FOLDERID_DESKTOP: Guid = Guid(0xB4BF_CC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41]);
    const FOLDERID_DOCUMENTS: Guid = Guid(0xFDD3_9AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7]);
    const FOLDERID_DOWNLOADS: Guid = Guid(0x374D_E290, 0x123F, 0x4565, [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7E]);
    const FOLDERID_PROGRAMS: Guid = Guid(0xA77F_5D77, 0x2E2B, 0x44C3, [0xA6, 0xA2, 0xAB, 0xA6, 0x01, 0x05, 0x4A, 0x51]);
    const FOLDERID_PROGRAM_FILES: Guid = Guid(0x905E_63B6, 0xC1BF, 0x494E, [0xB2, 0x9C, 0x65, 0xB7, 0x32, 0xD3, 0xD2, 0x1A]);
    const FOLDERID_PROGRAM_FILES_X86: Guid = Guid(0x7C5A_40EF, 0xA0FB, 0x4BFC, [0x87, 0x4A, 0xC0, 0xF2, 0xE0, 0xB9, 0xFA, 0x8E]);
    const FOLDERID_PROGRAM_DATA: Guid = Guid(0x62AB_5D82, 0xFDC1, 0x4DC3, [0xA9, 0xDD, 0x07, 0x0D, 0x1D, 0x49, 0x5D, 0x97]);
    const FOLDERID_WINDOWS: Guid = Guid(0xF38B_F404, 0x1D43, 0x42F2, [0x93, 0x05, 0x67, 0xDE, 0x0B, 0x28, 0xFC, 0x23]);
    const FOLDERID_LOCAL_APP_DATA: Guid = Guid(0xF1B3_2785, 0x6FBA, 0x4FCF, [0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91]);
    const FOLDERID_ROAMING_APP_DATA: Guid = Guid(0x3EB6_85DB, 0x65F9, 0x4CF6, [0xA0, 0x3A, 0xE3, 0xEF, 0x65, 0x72, 0x9F, 0x3D]);
    const FOLDERID_LOCAL_APP_DATA_LOW: Guid = Guid(0xA520_A1A4, 0x1780, 0x4FF6, [0xBD, 0x18, 0x16, 0x73, 0x43, 0xC5, 0xAF, 0x16]);
    const FOLDERID_USER_PROFILES: Guid = Guid(0x0762_D272, 0xC50A, 0x4BB0, [0xA3, 0x82, 0x69, 0x7D, 0xCD, 0x72, 0x9B, 0x80]);
    const FOLDERID_PROFILE: Guid = Guid(0x5E6C_858F, 0x0E22, 0x4760, [0x9A, 0xFE, 0xEA, 0x33, 0x17, 0xB6, 0x71, 0x73]);

    pub type Hr = i32;

    pub fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub unsafe fn proc<T>(lib: &str, name: &core::ffi::CStr) -> Option<T> {
        // SAFETY: 호출자가 T 를 해당 함수의 올바른 시그니처로 지정한다
        unsafe {
            let h = LoadLibraryW(w(lib).as_ptr());
            if h.is_null() {
                return None;
            }
            let f = GetProcAddress(h, name.as_ptr() as *const u8)?;
            Some(std::mem::transmute_copy(&f))
        }
    }

    pub fn known_folder_kind(k: KnownFolder) -> Option<PathBuf> {
        unsafe {
            type F = unsafe extern "system" fn(*const Guid, u32, *mut c_void, *mut *mut u16) -> Hr;
            type Free = unsafe extern "system" fn(*mut c_void);
            let f: F = proc("shell32.dll", c"SHGetKnownFolderPath")?;
            let free: Free = proc("ole32.dll", c"CoTaskMemFree")?;
            let mut p: *mut u16 = std::ptr::null_mut();
            let id = match k {
                KnownFolder::Programs => &FOLDERID_PROGRAMS,
                KnownFolder::Desktop => &FOLDERID_DESKTOP,
                KnownFolder::Documents => &FOLDERID_DOCUMENTS,
                KnownFolder::Downloads => &FOLDERID_DOWNLOADS,
                KnownFolder::ProgramFiles => &FOLDERID_PROGRAM_FILES,
                KnownFolder::ProgramFilesX86 => &FOLDERID_PROGRAM_FILES_X86,
                KnownFolder::ProgramData => &FOLDERID_PROGRAM_DATA,
                KnownFolder::Windows => &FOLDERID_WINDOWS,
                KnownFolder::LocalAppData => &FOLDERID_LOCAL_APP_DATA,
                KnownFolder::RoamingAppData => &FOLDERID_ROAMING_APP_DATA,
                KnownFolder::LocalAppDataLow => &FOLDERID_LOCAL_APP_DATA_LOW,
                KnownFolder::UserProfiles => &FOLDERID_USER_PROFILES,
                KnownFolder::Profile => &FOLDERID_PROFILE,
            };
            if f(id, 0, std::ptr::null_mut(), &mut p) < 0 || p.is_null() {
                return None;
            }
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            free(p as *mut c_void);
            Some(PathBuf::from(s))
        }
    }

}

// ───────────────────────── 레지스트리 (HKCU 한정) ─────────────────────────

#[cfg(windows)]
pub(crate) mod reg {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// `HKLM\` 로 시작하면 컴퓨터 영역을 **읽기 전용**으로 연다 (쓰기 함수는 늘 HKCU)
    fn open(path: &str, access: u32) -> Option<HKEY> {
        let (root, rest) = match path.strip_prefix(super::HKLM) {
            Some(r) if access == KEY_READ => (HKEY_LOCAL_MACHINE, r),
            Some(_) => return None,
            None => (HKEY_CURRENT_USER, path),
        };
        let mut h: HKEY = null_mut();
        let p = w(rest);
        let r = unsafe { RegOpenKeyExW(root, p.as_ptr(), 0, access, &mut h) };
        (r == ERROR_SUCCESS).then_some(h)
    }

    /// 키 안 하위 키 이름들 (읽기만)
    pub fn subkeys(path: &str) -> Vec<String> {
        let Some(h) = open(path, KEY_READ) else { return vec![] };
        let mut out = vec![];
        let mut i = 0u32;
        loop {
            let mut buf = vec![0u16; 512];
            let mut len = buf.len() as u32;
            // SAFETY: 버퍼와 길이를 넘김, 나머지는 쓰지 않음
            let r = unsafe { RegEnumKeyExW(h, i, buf.as_mut_ptr(), &mut len, null_mut(), null_mut(), null_mut(), null_mut()) };
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            i += 1;
            if i > 20_000 {
                break;
            }
        }
        unsafe { RegCloseKey(h) };
        out
    }

    /// 키 안 값 이름들 (읽기)
    #[cfg(not(feature = "store"))]
    pub fn value_names(path: &str) -> Vec<String> {
        let Some(h) = open(path, KEY_READ) else { return vec![] };
        let mut out = vec![];
        let mut i = 0u32;
        loop {
            let mut buf = vec![0u16; 16384];
            let mut len = buf.len() as u32;
            let r = unsafe { RegEnumValueW(h, i, buf.as_mut_ptr(), &mut len, null_mut(), null_mut(), null_mut(), null_mut()) };
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            i += 1;
        }
        unsafe { RegCloseKey(h) };
        out
    }

    pub fn get(path: &str, name: &str) -> Option<String> {
        let h = open(path, KEY_READ)?;
        let n = w(name);
        let mut ty = 0u32;
        let mut len = 0u32;
        let r = unsafe { RegQueryValueExW(h, n.as_ptr(), null_mut(), &mut ty, null_mut(), &mut len) };
        let mut out = None;
        if r == ERROR_SUCCESS && (ty == REG_SZ || ty == REG_EXPAND_SZ) {
            let mut buf = vec![0u16; (len as usize).div_ceil(2) + 1];
            let mut len2 = (buf.len() * 2) as u32;
            let r2 = unsafe { RegQueryValueExW(h, n.as_ptr(), null_mut(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut len2) };
            if r2 == ERROR_SUCCESS {
                let chars = (len2 as usize / 2).min(buf.len());
                let end = buf[..chars].iter().position(|&c| c == 0).unwrap_or(chars);
                out = Some(String::from_utf16_lossy(&buf[..end]));
            }
        }
        unsafe { RegCloseKey(h) };
        out
    }

    /// DWORD 값 읽기 (`HKLM\` 로 시작하면 컴퓨터 영역)
    pub fn get_dword(path: &str, name: &str) -> Option<u32> {
        let h = open(path, KEY_READ)?;
        let n = w(name);
        let mut ty = 0u32;
        let mut v = 0u32;
        let mut len = 4u32;
        let r = unsafe { RegQueryValueExW(h, n.as_ptr(), null_mut(), &mut ty, &mut v as *mut u32 as *mut u8, &mut len) };
        unsafe { RegCloseKey(h) };
        (r == ERROR_SUCCESS && ty == REG_DWORD).then_some(v)
    }

    #[cfg(not(feature = "store"))]
    fn settings_write_err() -> String {
        crate::t!("윈도우 설정(파일 연결·메뉴)을 바꾸지 못했어요. 다시 해 보고, 계속되면 진단 기록을 보내 주세요").to_string()
    }

    #[cfg(not(feature = "store"))]
    pub fn set(path: &str, name: &str, value: &str) -> Result<(), String> {
        let mut h: HKEY = null_mut();
        let p = w(path);
        let r = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, p.as_ptr(), 0, null_mut(), 0, KEY_WRITE, null_mut(), &mut h, null_mut()) };
        if r != ERROR_SUCCESS {
            return Err(settings_write_err());
        }
        let n = w(name);
        let v = w(value);
        let r = unsafe { RegSetValueExW(h, n.as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32) };
        unsafe { RegCloseKey(h) };
        if r != ERROR_SUCCESS {
            return Err(settings_write_err());
        }
        Ok(())
    }

    #[cfg(not(feature = "store"))]
    pub fn set_dword(path: &str, name: &str, value: u32) -> Result<(), String> {
        let mut h: HKEY = null_mut();
        let p = w(path);
        let r = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, p.as_ptr(), 0, null_mut(), 0, KEY_WRITE, null_mut(), &mut h, null_mut()) };
        if r != ERROR_SUCCESS {
            return Err(settings_write_err());
        }
        let n = w(name);
        let r = unsafe { RegSetValueExW(h, n.as_ptr(), 0, REG_DWORD, &value as *const u32 as *const u8, 4) };
        unsafe { RegCloseKey(h) };
        if r != ERROR_SUCCESS {
            return Err(settings_write_err());
        }
        Ok(())
    }

    #[cfg(not(feature = "store"))]
    pub fn del_value(path: &str, name: &str) -> bool {
        let Some(h) = open(path, KEY_WRITE) else { return false };
        let n = w(name);
        let r = unsafe { RegDeleteValueW(h, n.as_ptr()) };
        unsafe { RegCloseKey(h) };
        r == ERROR_SUCCESS
    }

    #[cfg(not(feature = "store"))]
    pub fn del_tree(path: &str) -> bool {
        let p = w(path);
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, p.as_ptr()) == ERROR_SUCCESS }
    }

    #[cfg(not(feature = "store"))]
    pub fn exists(path: &str) -> bool {
        match open(path, KEY_READ) {
            Some(h) => {
                unsafe { RegCloseKey(h) };
                true
            }
            None => false,
        }
    }

    /// 값도 하위 키도 없으면 true
    #[cfg(not(feature = "store"))]
    pub fn is_empty(path: &str) -> bool {
        let Some(h) = open(path, KEY_READ) else { return false };
        let (mut subs, mut vals) = (0u32, 0u32);
        let r = unsafe { RegQueryInfoKeyW(h, null_mut(), null_mut(), null_mut(), &mut subs, null_mut(), null_mut(), &mut vals, null_mut(), null_mut(), null_mut(), null_mut()) };
        unsafe { RegCloseKey(h) };
        r == ERROR_SUCCESS && subs == 0 && vals == 0
    }

    #[cfg(not(feature = "store"))]
    pub fn del_key_if_empty(path: &str) -> bool {
        if !is_empty(path) {
            return false;
        }
        let p = w(path);
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, p.as_ptr()) == ERROR_SUCCESS }
    }

    #[cfg(not(feature = "store"))]
    pub fn has_value(path: &str, name: &str) -> bool {
        get(path, name).is_some()
    }
}

/// 윈도우가 아닌 곳(개발용 리눅스)에서는 메모리 속 가짜 레지스트리로 같은 논리를 시험한다
#[cfg(not(windows))]
pub(crate) mod reg {
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    static DB: Mutex<BTreeMap<String, BTreeMap<String, String>>> = Mutex::new(BTreeMap::new());
    fn norm(p: &str) -> String {
        p.to_lowercase()
    }
    pub fn get(path: &str, name: &str) -> Option<String> {
        DB.lock().unwrap_or_else(|e| e.into_inner()).get(&norm(path))?.get(name).cloned()
    }
    /// 하위 키 이름들 (시험용 가짜 레지스트리)
    pub fn subkeys(path: &str) -> Vec<String> {
        let pre = format!("{}\\", norm(path));
        let mut v: Vec<String> = DB.lock().unwrap_or_else(|e| e.into_inner()).keys().filter_map(|k| k.strip_prefix(&pre).map(|r| r.split('\\').next().unwrap_or(r).to_string())).collect();
        v.dedup();
        v
    }
    #[cfg_attr(feature = "store", allow(dead_code))]
    pub fn get_dword(path: &str, name: &str) -> Option<u32> {
        get(path, name)?.parse().ok()
    }
    #[cfg(not(feature = "store"))]
    pub fn set(path: &str, name: &str, value: &str) -> Result<(), String> {
        DB.lock().unwrap_or_else(|e| e.into_inner()).entry(norm(path)).or_default().insert(name.to_string(), value.to_string());
        Ok(())
    }
    #[cfg(not(feature = "store"))]
    pub fn set_dword(path: &str, name: &str, value: u32) -> Result<(), String> {
        set(path, name, &value.to_string())
    }
    #[cfg(not(feature = "store"))]
    pub fn del_value(path: &str, name: &str) -> bool {
        DB.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&norm(path)).is_some_and(|m| m.remove(name).is_some())
    }
    #[cfg(not(feature = "store"))]
    pub fn del_tree(path: &str) -> bool {
        let p = norm(path);
        let mut db = DB.lock().unwrap_or_else(|e| e.into_inner());
        let keys: Vec<String> = db.keys().filter(|k| **k == p || k.starts_with(&format!("{p}\\"))).cloned().collect();
        let any = !keys.is_empty();
        for k in keys {
            db.remove(&k);
        }
        any
    }
    #[cfg(not(feature = "store"))]
    pub fn exists(path: &str) -> bool {
        let p = norm(path);
        DB.lock().unwrap_or_else(|e| e.into_inner()).keys().any(|k| *k == p || k.starts_with(&format!("{p}\\")))
    }
    #[cfg(not(feature = "store"))]
    pub fn is_empty(path: &str) -> bool {
        let p = norm(path);
        let db = DB.lock().unwrap_or_else(|e| e.into_inner());
        let has_sub = db.keys().any(|k| k.starts_with(&format!("{p}\\")));
        let vals = db.get(&p).map(|m| m.len()).unwrap_or(0);
        db.contains_key(&p) && !has_sub && vals == 0
    }
    #[cfg(not(feature = "store"))]
    pub fn del_key_if_empty(path: &str) -> bool {
        if !is_empty(path) {
            return false;
        }
        DB.lock().unwrap_or_else(|e| e.into_inner()).remove(&norm(path)).is_some()
    }
    #[cfg(not(feature = "store"))]
    pub fn has_value(path: &str, name: &str) -> bool {
        get(path, name).is_some()
    }
    #[cfg(not(feature = "store"))]
    pub fn value_names(path: &str) -> Vec<String> {
        DB.lock().unwrap_or_else(|e| e.into_inner()).get(&norm(path)).map(|m| m.keys().cloned().collect()).unwrap_or_default()
    }
    /// 시험용: 가짜 레지스트리 전체 (빈 키 포함)
    #[cfg(all(test, not(feature = "store")))]
    pub fn dump() -> Vec<(String, Vec<(String, String)>)> {
        // 값이 있는 키 + 하위 키도 값도 없는 빈 키 (하위 키가 있는 빈 키는 진짜 레지스트리처럼 부모로만 본다)
        let db = DB.lock().unwrap_or_else(|e| e.into_inner());
        db.iter()
            .filter(|(k, m)| !m.is_empty() || !db.keys().any(|o| o.starts_with(&format!("{k}\\"))))
            .map(|(k, m)| (k.clone(), m.iter().map(|(a, b)| (a.clone(), b.clone())).collect()))
            .collect()
    }
}

/// 설정 › 기본 앱 › 햄순이zip 페이지를 연다 (사용자가 직접 고르도록). 고르는 일은 하지 않는다. 설정 창을 열었으면 true
pub fn open_default_apps() -> bool {
    #[cfg(windows)]
    if std::env::var_os("HZ_NO_ASSOC").is_none() {
        // explorer 에 주소를 넘기면 '?' 뒤가 경로로 풀려 문서 폴더가 열렸음 → ShellExecuteW 로 URI 를 그대로 연다.
        // 윈11 은 햄순이zip 페이지로 바로, 안 되면 기본 앱 첫 화면
        return default_apps_uris().iter().any(|uri| shell_open_uri(uri));
    }
    false
}
pub const DEFAULT_APPS_FALLBACK: &str = "ms-settings:defaultapps";

/// 여는 차례: 이 앱의 기본 앱 페이지, 그다음 기본 앱 첫 화면
pub fn default_apps_uris() -> Vec<String> {
    #[cfg(not(feature = "store"))]
    let own = Some(DEFAULT_APPS_URI.to_string());
    // 스토어판은 RegisteredApplications 에 이름이 없고 꾸러미 앱 ID(AUMID)로 찾는다. 포터블판 이름으로 열면 포터블판 페이지가 열릴 수 있음
    #[cfg(feature = "store")]
    let own = crate::platform::package_family_name().map(|f| store_default_apps_uri(&f));
    own.into_iter().chain([DEFAULT_APPS_FALLBACK.to_string()]).collect()
}

/// 꾸러미 설명서 `<Application Id>` (tools/store/make-store-msix.py)
#[cfg(feature = "store")]
pub const STORE_APP_ID: &str = "HamsooniZip";

#[cfg(feature = "store")]
pub fn store_default_apps_uri(family: &str) -> String {
    format!("ms-settings:defaultapps?registeredAUMID={family}!{STORE_APP_ID}")
}

/// 이 스토어 앱의 AUMID (꾸러미 밖이면 None)
#[cfg(feature = "store")]
pub fn store_aumid() -> Option<String> {
    crate::platform::package_family_name().map(|f| format!("{f}!{STORE_APP_ID}"))
}

/// 윈도우가 지금 이 확장자를 여는 앱의 ID(AppUserModelID). 읽기만 한다
#[cfg(feature = "store")]
pub fn effective_app_id(_ext: &str) -> Option<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_APPID};
        let a: Vec<u16> = format!(".{_ext}").encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = vec![0u16; 512];
        let mut n = buf.len() as u32;
        let hr = unsafe { AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_APPID, a.as_ptr(), std::ptr::null(), buf.as_mut_ptr(), &mut n) };
        if hr != 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end])).filter(|v| !v.trim().is_empty())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 고른 확장자를 (이미 이 앱이 여는 것, 아직 다른 앱·윈도우가 여는 것)으로 나눈다. 이 앱 ID 를 모르면 모두 뒤쪽
#[cfg(feature = "store")]
pub fn split_by_owner<'a>(exts: &[&'a str], ours: Option<&str>, app_id_of: impl Fn(&str) -> Option<String>) -> (Vec<&'a str>, Vec<&'a str>) {
    exts.iter().partition(|e| ours.is_some_and(|o| app_id_of(e).is_some_and(|a| a.trim().eq_ignore_ascii_case(o))))
}

/// URI(ms-settings: 등)를 셸에 그대로 넘겨 연다. 성공하면 true
#[cfg(windows)]
fn shell_open_uri(uri: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (verb, file) = (w("open"), w(uri));
    // 작업 폴더는 주지 않음(null) — 경로로 풀리지 않게
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    r as isize > 32
}
pub const DEFAULT_APPS_URI: &str = "ms-settings:defaultapps?registeredAppUser=HamsooniZip";


/// 등록된 명령(`"C:\\...\\hamsooni-zip.exe" --open "%1"`)에서 exe 경로만
pub fn exe_of_command(cmd: &str) -> Option<PathBuf> {
    let c = cmd.trim();
    let p = match c.strip_prefix('"') {
        Some(r) => r.split('"').next()?,
        None => c.split(" --").next()?.trim(),
    };
    (!p.is_empty()).then(|| PathBuf::from(p))
}

fn fold_exe_text(s: &str) -> String {
    let s = s.trim().trim_matches('"').replace('/', "\\");
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.trim_end_matches('\\').to_ascii_lowercase()
}

fn lexical_exe(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// 비교용으로 실행 파일 경로를 맞춘다 (있으면 실제 위치, 윈도우 경로는 대소문자 무시)
pub fn normalize_exe_path(p: &Path) -> PathBuf {
    let raw = p.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"');
    let p = PathBuf::from(trimmed);
    if let Ok(c) = std::fs::canonicalize(&p) {
        return PathBuf::from(fold_exe_text(&c.to_string_lossy()));
    }
    PathBuf::from(fold_exe_text(&lexical_exe(&p).to_string_lossy()))
}

fn path_is_our_exe(path: &Path, known: &[PathBuf]) -> bool {
    let a = normalize_exe_path(path);
    known.iter().any(|k| normalize_exe_path(k) == a)
}

#[cfg(any(test, debug_assertions))]
thread_local! {
    static TEST_OUR_EXES: std::cell::RefCell<Option<Vec<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

/// 시험용: 이 스레드에서만 우리 실행 파일 경로를 지정한다.
#[cfg(any(test, debug_assertions))]
pub struct TestOurExes;

#[cfg(any(test, debug_assertions))]
impl TestOurExes {
    pub fn set(paths: Vec<PathBuf>) -> Self {
        TEST_OUR_EXES.with(|s| *s.borrow_mut() = Some(paths));
        Self
    }
}

#[cfg(any(test, debug_assertions))]
impl Drop for TestOurExes {
    fn drop(&mut self) {
        TEST_OUR_EXES.with(|s| *s.borrow_mut() = None);
    }
}

fn test_our_exes() -> Option<Vec<PathBuf>> {
    #[cfg(any(test, debug_assertions))]
    {
        TEST_OUR_EXES.with(|s| s.borrow().clone())
    }
    #[cfg(not(any(test, debug_assertions)))]
    {
        None
    }
}

fn known_our_exes() -> Vec<PathBuf> {
    if let Some(v) = test_our_exes() {
        return v;
    }
    let mut v = Vec::new();
    if let Ok(p) = std::env::current_exe() {
        v.push(p);
    }
    #[cfg(not(feature = "store"))]
    {
        if let Some(p) = portable::installed_exe() {
            v.push(p);
        }
        if let Ok(p) = portable::schedule_exe() {
            v.push(p);
        }
    }
    #[cfg(feature = "store")]
    {
        if let Ok(p) = schedule_exe() {
            v.push(p);
        }
    }
    v
}

/// 명령의 실행 파일이 이 앱의 실행 파일과 같은 위치인가 (전체 경로, 끝이 같다고 통과하지 않음)
pub fn command_is_our_exe(cmd: &str) -> bool {
    exe_of_command(cmd).is_some_and(|p| path_is_our_exe(&p, &known_our_exes()))
}

/// 다른 압축 프로그램이 기본으로 걸려 있는 확장자 (첫 실행의 "다른 압축 프로그램 연결 가져오기"용).
/// 사용자가 고른 기본 앱(UserChoice) 또는 사용자 클래스 기본값을 읽기만 한다. 윈도우 기본 압축 폴더·꾸러미 앱(AppX…)은 제외.
pub(crate) fn foreign_default_exts(is_ours: fn(&str) -> bool) -> Vec<String> {
    EXTS.iter()
        .filter(|e| {
            let uc = user_chosen_prog_id(e);
            let cls = reg::get(&format!(r"Software\Classes\.{e}"), "");
            [uc, cls].into_iter().flatten().any(|v| {
                let t = v.trim();
                !t.is_empty() && !is_ours(t) && !t.eq_ignore_ascii_case("CompressedFolder") && !t.starts_with("AppX")
            })
        })
        .map(|e| e.to_string())
        .collect()
}

/// 스토어판의 연결은 AppX… ProgID 라 위에서 이미 빠진다. 포터블판(HamsooniZip.*) 연결은 스토어판에게는 다른 프로그램
#[cfg(feature = "store")]
pub fn foreign_assoc_exts() -> Vec<String> {
    foreign_default_exts(|_| false)
}

/// 사용자가 기본 앱으로 고른 ProgID (읽기만). 윈도우 11 24H2 이후 일부 PC 는 `UserChoiceLatest\ProgId` 를 따르고
/// 옛 `UserChoice` 에는 지난 값이 남을 수 있어 새 자리를 먼저 본다
pub(crate) fn user_chosen_prog_id(ext: &str) -> Option<String> {
    let base = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}");
    [format!(r"{base}\UserChoiceLatest\ProgId"), format!(r"{base}\UserChoice")]
        .iter()
        .find_map(|k| reg::get(k, "ProgId").filter(|v| !v.trim().is_empty()))
}

/// 탐색기에 이 확장자 파일이 어떤 아이콘으로 보이는지 (읽기만 해서 알아낸 것)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconOwner {
    /// 햄순이zip 이 열고 형식별 씨 아이콘이 보임
    Ours,
    /// 햄순이zip 이 열지만 「다른 앱 선택」 목록의 프로그램 항목으로 골라 씨 아이콘이 아님 (포터블판)
    #[cfg_attr(feature = "store", allow(dead_code))]
    OursAppIcon,
    /// 햄순이zip 연결인데 아이콘을 가진 exe 가 그 자리에 없음 (옮겼거나 지움) → 아이콘이 빔 (포터블판)
    #[cfg_attr(feature = "store", allow(dead_code))]
    OursMissingExe,
    /// 윈도우가 이 판에는 맡기지 않는 형식 (스토어판의 .zip 등)
    #[cfg_attr(not(feature = "store"), allow(dead_code))]
    Reserved,
    /// 다른 앱 (보여 줄 이름)
    Other(String),
    /// 여는 앱이 없음
    Nobody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtIcon {
    pub ext: &'static str,
    pub owner: IconOwner,
}

/// `"C:\...\hamsooni-zip.exe",3` 같은 DefaultIcon 값에서 파일 경로
#[cfg_attr(feature = "store", allow(dead_code))]
fn icon_file(v: &str) -> Option<PathBuf> {
    let v = v.trim();
    let p = match v.strip_prefix('"') {
        Some(r) => r.split('"').next()?,
        None => v.rsplit_once(',').map_or(v, |(a, _)| a).trim(),
    };
    (!p.is_empty()).then(|| PathBuf::from(p))
}

/// 포터블판 판단: 윈도우가 실제로 쓰는 ProgID 와 그 ProgID 의 DefaultIcon 으로 나눈다
#[cfg_attr(feature = "store", allow(dead_code))]
pub(crate) fn classify_prog_id(prog: Option<&str>, default_icon: impl Fn(&str) -> Option<String>, file_exists: impl Fn(&Path) -> bool, name: impl Fn() -> Option<String>) -> IconOwner {
    let p = match prog.map(str::trim).filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("Unknown")) {
        Some(p) => p,
        None => return IconOwner::Nobody,
    };
    if p.eq_ignore_ascii_case(r"Applications\hamsooni-zip.exe") || p.eq_ignore_ascii_case("HamsooniZip.Archive") {
        return IconOwner::OursAppIcon;
    }
    if p.len() > 12 && p.get(..12).is_some_and(|h| h.eq_ignore_ascii_case("HamsooniZip.")) {
        return match default_icon(p).as_deref().and_then(icon_file) {
            Some(f) if file_exists(f.as_path()) => IconOwner::Ours,
            _ => IconOwner::OursMissingExe,
        };
    }
    IconOwner::Other(name().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| p.to_string()))
}

/// 스토어판 판단: 윈도우가 이 확장자를 여는 앱 ID 가 이 꾸러미 앱인가
#[cfg_attr(not(feature = "store"), allow(dead_code))]
pub(crate) fn classify_app_id(ext: &str, app_id: Option<&str>, ours: Option<&str>, reserved: &[&str], name: impl Fn() -> Option<String>) -> IconOwner {
    match app_id.map(str::trim).filter(|v| !v.is_empty()) {
        Some(a) if ours.is_some_and(|o| a.eq_ignore_ascii_case(o)) => IconOwner::Ours,
        _ if reserved.contains(&ext) => IconOwner::Reserved,
        Some(a) => IconOwner::Other(name().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| a.to_string())),
        None => IconOwner::Nobody,
    }
}

/// 윈도우가 이 확장자를 여는 앱의 보여 줄 이름 (읽기만)
pub(crate) fn friendly_app_name(_ext: &str) -> Option<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_FRIENDLYAPPNAME};
        let a: Vec<u16> = format!(".{_ext}").encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = vec![0u16; 512];
        let mut n = buf.len() as u32;
        let hr = unsafe { AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_FRIENDLYAPPNAME, a.as_ptr(), std::ptr::null(), buf.as_mut_ptr(), &mut n) };
        if hr != 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end])).filter(|v| !v.trim().is_empty())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 정보 창 안내에 적을 형식: 지금 상태가 「윈도우가 지킴」인 것만 (이미 햄순이zip이 여는 형식은 빼요)
#[cfg_attr(not(feature = "store"), allow(dead_code))]
pub fn store_reserved_now(status: &[ExtIcon]) -> Vec<&'static str> {
    status.iter().filter(|i| i.owner == IconOwner::Reserved).map(|i| i.ext).collect()
}

/// 꾸러미 설명서에 써도 윈도우가 무시하는 예약 확장자 (learn.microsoft.com "Reserved file and URI scheme names", 2025-02-11).
/// tools/store/test_store_check.py 의 RESERVED_IGNORED 와 같아야 한다
#[cfg_attr(not(feature = "store"), allow(dead_code))]
pub const STORE_RESERVED_EXTS: &[&str] = &["zip", "jar", "cab", "vhd"];

/// 스토어판: 형식마다 지금 보이는 아이콘의 주인 (읽기만)
#[cfg(feature = "store")]
pub fn icon_status() -> Vec<ExtIcon> {
    let ours = store_aumid();
    EXTS.iter()
        .copied()
        .map(|e| ExtIcon { ext: e, owner: classify_app_id(e, effective_app_id(e).as_deref(), ours.as_deref(), STORE_RESERVED_EXTS, || friendly_app_name(e)) })
        .collect()
}

#[cfg(not(feature = "store"))]
mod portable;
#[cfg(not(feature = "store"))]
pub use portable::*;

/// 스토어판: 작업 스케줄러가 부를 앱 실행 별칭 (꾸러미 설명서의 별칭과 같은 이름). 꾸러미 안이라 따로 설치·복사하지 않는다.
#[cfg(feature = "store")]
pub const APP_ALIAS: &str = "hamsooni-zip.exe";

#[cfg(feature = "store")]
pub fn schedule_ready() -> bool {
    cfg!(windows)
}

/// 스토어판의 예약 작업 실행 파일: `%LOCALAPPDATA%\Microsoft\WindowsApps\hamsooni-zip.exe` (별칭은 보통 파일처럼 읽히지 않아 있는지 보지 않음)
#[cfg(feature = "store")]
pub fn schedule_exe() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).ok_or_else(|| "LOCALAPPDATA".to_string())?;
    Ok(base.join("Microsoft").join("WindowsApps").join(APP_ALIAS))
}

#[cfg(feature = "store")]
pub fn is_scheduled_exe(cmd: &str) -> bool {
    command_is_our_exe(cmd)
}

/// 윈도우 접근성 「텍스트 크게」 배율 (1.0~2.25). 레지스트리 `TextScaleFactor` 퍼센트. 없거나 읽을 수 없으면 1.0.
pub fn windows_text_scale_factor() -> f32 {
    let pct = reg::get_dword(r"Software\Microsoft\Accessibility", "TextScaleFactor").unwrap_or(100);
    (pct.clamp(100, 225) as f32) / 100.0
}

#[cfg(all(test, not(windows), not(feature = "store")))]
mod text_scale_tests {
    use super::*;

    #[test]
    fn windows_text_scale_factor_reads_percent_and_defaults_to_one() {
        let key = r"Software\Microsoft\Accessibility";
        let prev = reg::get_dword(key, "TextScaleFactor");
        let _ = reg::del_value(key, "TextScaleFactor");
        assert!((windows_text_scale_factor() - 1.0).abs() < 0.001);
        reg::set_dword(key, "TextScaleFactor", 150).unwrap();
        assert!((windows_text_scale_factor() - 1.5).abs() < 0.001);
        reg::set_dword(key, "TextScaleFactor", 225).unwrap();
        assert!((windows_text_scale_factor() - 2.25).abs() < 0.001);
        reg::set_dword(key, "TextScaleFactor", 80).unwrap();
        assert!((windows_text_scale_factor() - 1.0).abs() < 0.001, "100 미만은 1.0");
        match prev {
            Some(v) => { let _ = reg::set_dword(key, "TextScaleFactor", v); }
            None => { let _ = reg::del_value(key, "TextScaleFactor"); }
        }
    }
}

#[cfg(all(test, feature = "store"))]
mod store_tests {
    use super::*;

    /// 스토어판은 꾸러미 앱 ID(AUMID)로 이 앱의 기본 앱 페이지를 열고, 포터블판 등록 이름은 쓰지 않는다
    #[test]
    fn store_default_apps_page_uses_package_aumid() {
        assert_eq!(store_default_apps_uri("HamsooniZip_abc123"), "ms-settings:defaultapps?registeredAUMID=HamsooniZip_abc123!HamsooniZip");
        let uris = default_apps_uris();
        assert_eq!(uris.last().map(String::as_str), Some(DEFAULT_APPS_FALLBACK));
        assert!(uris.iter().all(|u| !u.contains("registeredAppUser")), "{uris:?}");
        let msix = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tools/store/make-store-msix.py")).unwrap();
        assert!(msix.contains(&format!("<Application Id=\"{STORE_APP_ID}\"")), "꾸러미 설명서의 Application Id 와 같아야 해요");
    }

    /// 윈도우가 실제로 이 앱(AUMID)으로 여는 형식만 「이미 햄순이zip」으로 센다
    #[test]
    fn split_by_owner_counts_only_types_windows_opens_with_this_app() {
        let me = "HamsooniZip_abc!HamsooniZip";
        let q = |e: &str| match e {
            "zip" => Some("hamsoonizip_ABC!HamsooniZip".to_string()),
            "7z" => Some("7-Zip.7z".to_string()),
            "rar" => Some("Other_xyz!HamsooniZip".to_string()),
            _ => None,
        };
        assert_eq!(split_by_owner(&["zip", "7z", "rar", "iso"], Some(me), q), (vec!["zip"], vec!["7z", "rar", "iso"]));
        assert_eq!(split_by_owner(&["zip"], None, q), (vec![], vec!["zip"]), "꾸러미 밖이면 이 앱이 연다고 하지 않아요");
    }
}

#[cfg(test)]
mod icon_owner_tests {
    use super::*;

    #[test]
    fn prog_id_owner_splits_seed_app_icon_missing_other_and_none() {
        // 윈도우 레지스트리 이름은 대소문자를 가리지 않으므로 가짜 조회도 같게 (판단 함수는 받은 이름 그대로 조회함)
        let icon = |id: &str| match id.to_ascii_lowercase().as_str() {
            "hamsoonizip.7z" => Some(r#""C:\a\hamsooni-zip.exe",2"#.to_string()),
            "hamsoonizip.rar" => Some(r"C:\gone\hamsooni-zip.exe,3".to_string()),
            _ => None,
        };
        let exists = |p: &Path| p == Path::new(r"C:\a\hamsooni-zip.exe");
        let none = || None;
        assert_eq!(classify_prog_id(Some("hamsoonizip.7z"), icon, exists, none), IconOwner::Ours);
        assert_eq!(classify_prog_id(Some("HamsooniZip.rar"), icon, exists, none), IconOwner::OursMissingExe);
        assert_eq!(classify_prog_id(Some("HamsooniZip.zst"), icon, exists, none), IconOwner::OursMissingExe, "DefaultIcon 이 없으면 아이콘이 비어요");
        assert_eq!(classify_prog_id(Some(r"Applications\Hamsooni-Zip.exe"), icon, exists, none), IconOwner::OursAppIcon);
        assert_eq!(classify_prog_id(Some("HamsooniZip.Archive"), icon, exists, none), IconOwner::OursAppIcon);
        assert_eq!(classify_prog_id(Some("7-Zip.7z"), icon, exists, || Some("7-Zip File Manager".into())), IconOwner::Other("7-Zip File Manager".into()));
        assert_eq!(classify_prog_id(Some("OtherArchiver.rar"), icon, exists, none), IconOwner::Other("OtherArchiver.rar".into()));
        assert_eq!(classify_prog_id(Some("햄순이zip.가나다"), icon, exists, none), IconOwner::Other("햄순이zip.가나다".into()), "글자 경계에서 멈추지 않아요");
        for p in [None, Some(""), Some("Unknown")] {
            assert_eq!(classify_prog_id(p, icon, exists, none), IconOwner::Nobody);
        }
    }

    #[test]
    fn app_id_owner_marks_reserved_types_only_when_not_ours() {
        let me = Some("HamsooniZip_abc!HamsooniZip");
        let none = || None;
        assert_eq!(classify_app_id("7z", Some("hamsoonizip_ABC!HamsooniZip"), me, STORE_RESERVED_EXTS, none), IconOwner::Ours);
        assert_eq!(classify_app_id("zip", Some("CompressedFolder"), me, STORE_RESERVED_EXTS, none), IconOwner::Reserved);
        assert_eq!(classify_app_id("zip", None, me, STORE_RESERVED_EXTS, none), IconOwner::Reserved);
        assert_eq!(classify_app_id("rar", Some("Other_xyz!HamsooniZip"), me, STORE_RESERVED_EXTS, || Some("OtherArchiver".into())), IconOwner::Other("OtherArchiver".into()));
        assert_eq!(classify_app_id("rar", Some("hamsoonizip_ABC!HamsooniZip"), None, STORE_RESERVED_EXTS, none), IconOwner::Other("hamsoonizip_ABC!HamsooniZip".into()), "꾸러미 밖이면 우리 것이라 하지 않아요");
        assert_eq!(classify_app_id("iso", None, me, STORE_RESERVED_EXTS, none), IconOwner::Nobody);
        for e in STORE_RESERVED_EXTS {
            assert!(EXTS.contains(e), "{e}");
        }
    }

    /// 24H2 이후의 새 자리(UserChoiceLatest\ProgId)를 옛 UserChoice 보다 먼저 읽는다
    #[test]
    #[cfg(all(not(windows), not(feature = "store")))] // 가짜 레지스트리에서만. 다른 시험이 지우지 않는 확장자 이름
    fn user_choice_latest_wins_over_stale_user_choice() {
        let base = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.hzlatest";
        let set = |k: &str, v: &str| reg::set(k, "ProgId", v).unwrap();
        set(&format!(r"{base}\UserChoice"), "Old.Tzst");
        assert_eq!(user_chosen_prog_id("hzlatest").as_deref(), Some("Old.Tzst"));
        set(&format!(r"{base}\UserChoiceLatest\ProgId"), "New.Tzst");
        assert_eq!(user_chosen_prog_id("hzlatest").as_deref(), Some("New.Tzst"));
        set(&format!(r"{base}\UserChoiceLatest\ProgId"), " ");
        assert_eq!(user_chosen_prog_id("hzlatest").as_deref(), Some("Old.Tzst"), "빈 새 값은 건너뜀");
        reg::del_tree(base);
    }
}
