//! 포터블판(GitHub)에서만 쓰는 설치·등록 기능: 시작 프로그램, 파일 연결, 바로가기, 오른쪽 클릭 메뉴, 설치(복사본), 위치가 바뀐 exe, 완전 제거.
//! 스토어판은 이 파일을 아예 넣지 않는다 (`store` 기능). 스토어는 설치·제거·연결을 꾸러미 설명서와 윈도우 설정이 맡는다.

use super::*;
use std::path::{Path, PathBuf};

mod intent;
pub use intent::{DesktopDrift, accept_current, drift_check, fix_drift, record_from_current};

/// 형식 그룹 → DefaultIcon 인덱스 (0=프로그램, 1=zip …). `build.rs` 리소스 순서와 같아야 한다.
const ICON_GROUPS: &[(&str, i32)] = &[
    ("zip", 1),
    ("7z", 2),
    ("rar", 3),
    ("iso", 4),
    ("tar", 5),
    ("arc", 6),
    ("zipvol", 7),
    ("sevenvol", 8),
    ("rarvol", 9),
    ("vol", 10),
    ("gz", 11),
    ("xz", 12),
    ("zst", 13),
];


/// 연결을 켰을 때 확장자 키에 남기는 표시: "default"(기본 프로그램으로 걸었음) / "openwith"(열기 방법 목록에만)
const MODE: &str = "HamsooniZip.Mode";
const PREV: &str = "HamsooniZip.Prev";
/// 이 앱 자신의 설정 키 (윈도우 11 새 메뉴 켬 표시 등)
pub(crate) const APP_KEY_PUB: &str = r"Software\HamsooniZip";
const APP_KEY: &str = r"Software\Classes\Applications\hamsooni-zip.exe";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "HamsooniZip";
pub const PROG_ID: &str = "HamsooniZip.Archive";
pub const LNK_NAME: &str = "햄순이zip.lnk";
fn all_prog_ids() -> Vec<String> {
    let mut v = vec![PROG_ID.to_string()];
    v.extend(ICON_GROUPS.iter().map(|(g, _)| format!("HamsooniZip.{g}")));
    v
}

fn is_our_prog_id(s: &str) -> bool {
    let s = s.trim();
    s.eq_ignore_ascii_case(PROG_ID) || s.starts_with("HamsooniZip.")
}

fn format_label(group: &str) -> String {
    match group {
        "zip" => crate::t!("햄순이zip ZIP 압축 파일").into(),
        "7z" => crate::t!("햄순이zip 7Z 압축 파일").into(),
        "rar" => crate::t!("햄순이zip RAR 압축 파일").into(),
        "iso" => crate::t!("햄순이zip 디스크 이미지").into(),
        "tar" => crate::t!("햄순이zip TAR 압축 파일").into(),
        "zipvol" => crate::t!("햄순이zip ZIP 분할 조각").into(),
        "sevenvol" => crate::t!("햄순이zip 7Z 분할 조각").into(),
        "rarvol" => crate::t!("햄순이zip RAR 분할 조각").into(),
        "vol" => crate::t!("햄순이zip 분할 조각").into(),
        "gz" => crate::t!("햄순이zip GZ 압축 파일").into(),
        "xz" => crate::t!("햄순이zip XZ 압축 파일").into(),
        "zst" => crate::t!("햄순이zip ZST 압축 파일").into(),
        _ => crate::t!("햄순이zip 압축 파일").into(),
    }
}

fn write_one_prog_id(id: &str, label: &str, exe: &Path, icon_index: i32, cmd: &str) -> Result<(), String> {
    let pk = format!(r"Software\Classes\{id}");
    reg::set(&pk, "", label)?;
    reg::set(&format!(r"{pk}\DefaultIcon"), "", &format!("{},{icon_index}", quoted(exe)))?;
    reg::set(&format!(r"{pk}\shell\open\command"), "", cmd)?;
    Ok(())
}

fn write_all_prog_ids(exe: &Path, cmd: &str) -> Result<(), String> {
    write_one_prog_id(PROG_ID, crate::t!("햄순이zip 압축 파일"), exe, 0, cmd)?;
    for (g, idx) in ICON_GROUPS {
        write_one_prog_id(&format!("HamsooniZip.{g}"), &format_label(g), exe, *idx, cmd)?;
    }
    Ok(())
}

fn delete_all_prog_ids() {
    for id in all_prog_ids() {
        reg::del_tree(&format!(r"Software\Classes\{id}"));
    }
}

fn del_our_open_with(ow: &str) -> bool {
    let mut any = false;
    for id in all_prog_ids() {
        if reg::del_value(ow, &id) {
            any = true;
        }
    }
    any
}

static EXE_OVERRIDE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// 등록 항목(바로가기·연결·메뉴·시작)이 가리킬 exe 를 바꾼다 — 설치하기 직후 설치된 복사본을 가리키게 할 때만 씀
pub fn set_exe_override(p: Option<PathBuf>) {
    *EXE_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = p;
}

fn exe() -> Result<PathBuf, String> {
    if let Some(p) = EXE_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Ok(p);
    }
    std::env::current_exe().map_err(|e| crate::t!("햄순이zip 실행 파일의 위치를 알 수 없어요: {a0}", a0 = crate::error::io_plain(&e)))
}

fn quoted(p: &Path) -> String {
    format!("\"{}\"", p.display())
}

// ───────────────────────── 시작 프로그램 ─────────────────────────

/// 로그인할 때 햄순이zip 을 자동으로 여는 항목이 있는가
pub fn startup_enabled() -> bool {
    reg::has_value(RUN_KEY, RUN_VALUE)
}

/// 켜면 HKCU Run 에 항목 하나를 쓰고, 끄면 지운다. (관리자 권한·작업 스케줄러·서비스는 쓰지 않음)
pub fn set_startup(on: bool) -> Result<(), String> {
    if on {
        reg::set(RUN_KEY, RUN_VALUE, &quoted(&exe()?))
    } else {
        reg::del_value(RUN_KEY, RUN_VALUE);
        Ok(())
    }
}

// ───────────────────────── 파일 형식 연결 ─────────────────────────

fn ext_key(ext: &str) -> String {
    format!(r"Software\Classes\.{ext}")
}

/// 햄순이zip 연결을 켜 둔 확장자들 (기본 프로그램으로 건 것 + 열기 방법 목록에만 올린 것)
pub fn associated_exts() -> Vec<String> {
    EXTS.iter()
        .filter(|e| {
            let k = ext_key(e);
            reg::get(&k, "").as_deref().is_some_and(is_our_prog_id) || reg::has_value(&k, MODE)
        })
        .map(|e| e.to_string())
        .collect()
}

fn user_choice_key(ext: &str) -> String {
    format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}\UserChoice")
}

/// 이 확장자를 이미 맡은 프로그램(사용자가 고른 기본 앱, 윈도우 기본 압축 폴더·디스크 이미지 등 내장 처리기
/// 다른 앱이 걸어 둔 기본값/열기 방법)이 있는가. 있으면 햄순이zip 은 기본값을 바꾸지 않는다 —
/// 바꾸면 윈도우가 '알 수 없는 형식'으로 보고 아이콘이 하얗게 비고 "어떻게 열까요?" 창이 뜬다.
pub fn has_existing_handler(ext: &str) -> bool {
    let k = ext_key(ext);
    let foreign = |v: Option<String>| v.is_some_and(|v| !v.trim().is_empty() && !is_our_prog_id(&v));
    let foreign_names = |path: &str| reg::value_names(path).into_iter().any(|n| !n.trim().is_empty() && !is_our_prog_id(&n));
    user_chosen_prog_id(ext).is_some()
        || foreign(reg::get(&k, ""))
        || foreign(reg::get(&k, PREV))
        || foreign(reg::get(&format!("{HKLM}{k}"), ""))
        || foreign_names(&format!(r"{k}\OpenWithProgids"))
        || foreign_names(&format!(r"{HKLM}{k}\OpenWithProgids"))
        || foreign_names(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}\OpenWithProgids"))
}

pub fn foreign_assoc_exts() -> Vec<String> {
    foreign_default_exts(is_our_prog_id)
}

/// 형식마다 지금 탐색기에 보이는 아이콘의 주인 (읽기만: 윈도우가 실제로 쓰는 ProgID 와 그 DefaultIcon)
pub fn icon_status() -> Vec<ExtIcon> {
    EXTS.iter()
        .copied()
        .map(|e| {
            let prog = effective_prog_id(e);
            let owner = classify_prog_id(prog.as_deref(), |id| reg::get(&format!(r"Software\Classes\{id}\DefaultIcon"), ""), |f| f.is_file(), || friendly_app_name(e));
            ExtIcon { ext: e, owner }
        })
        .collect()
}

pub fn all_assoc_exts() -> Vec<&'static str> {
    let mut v = EXTS.to_vec();
    for e in SPLIT_EXTS {
        if !v.contains(e) {
            v.push(*e);
        }
    }
    v
}

/// 연결 결과: 기본 프로그램으로 건 확장자 / 이미 맡은 프로그램이 있어 '열기 방법'·'기본 앱' 목록에만 올린 확장자
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AssocReport {
    pub set_default: Vec<String>,
    pub open_with_only: Vec<String>,
}

impl AssocReport {
    pub fn total(&self) -> usize {
        self.set_default.len() + self.open_with_only.len()
    }
}

/// 윈도우가 실제로 이 확장자를 무엇으로 여는지 (ProgID). 윈도우가 아니면 사용자 기본값을 그대로 돌려준다
#[cfg(windows)]
fn effective_prog_id(ext: &str) -> Option<String> {
    use windows_sys::Win32::UI::Shell::AssocQueryStringW;
    let a: Vec<u16> = format!(".{ext}").encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = vec![0u16; 512];
    let mut n = buf.len() as u32;
    // ASSOCF_VERIFY(0x40), ASSOCSTR_PROGID(20)
    let hr = unsafe { AssocQueryStringW(0x40 as _, 20 as _, a.as_ptr(), std::ptr::null(), buf.as_mut_ptr(), &mut n) };
    if hr != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}
/// 리눅스 시험용 흉내: 실제 윈도우 11 에서 확인한 규칙
/// - UserChoice 가 있으면 그것
/// - 윈도우 내장/다른 처리기가 있는데 사용자 선택(UserChoice)이 없을 때 HKCU 에 기본값을 걸거나 OpenWithProgids 에
///   새 항목을 더하면 '알 수 없음'(하얀 아이콘, "어떻게 열까요?")
#[cfg(not(windows))]
fn effective_prog_id(ext: &str) -> Option<String> {
    if test_hooks::refused(ext) {
        return Some("Unknown".into());
    }
    let k = ext_key(ext);
    if let Some(uc) = user_chosen_prog_id(ext) {
        return Some(uc);
    }
    let machine = reg::get(&format!("{HKLM}{k}"), "").filter(|v| !v.is_empty());
    let ours_in_open_with = reg::value_names(&format!(r"{k}\OpenWithProgids")).iter().any(|n| is_our_prog_id(n));
    let user = reg::get(&k, "").filter(|v| !v.is_empty());
    match (user, machine) {
        (Some(u), Some(_)) if is_our_prog_id(&u) => Some("Unknown".into()),
        (Some(u), _) => Some(u),
        (None, Some(_)) if ours_in_open_with => Some("Unknown".into()),
        (None, Some(m)) => Some(m),
        (None, None) => Some("Unknown".into()),
    }
}

fn is_unknown(p: &Option<String>) -> bool {
    p.as_deref().is_none_or(|v| v.trim().is_empty() || v.eq_ignore_ascii_case("Unknown"))
}

fn has_user_choice(ext: &str) -> bool {
    user_chosen_prog_id(ext).is_some()
}

/// '열기 방법'(OpenWithProgids)에 우리 ProgID 를 더해도 되는가.
/// 윈도우 11 은 처리기가 이미 있는데 사용자 선택(UserChoice)이 없는 확장자에 새 항목이 생기면
/// 그 형식을 '알 수 없음'으로 바꿔 아이콘이 하얗게 빈다 (실기에서 확인). 그런 형식은 기본 앱 목록에만 올린다.
fn open_with_is_safe(ext: &str) -> bool {
    !has_existing_handler(ext) || has_user_choice(ext)
}

/// 우리 ProgID 를 OpenWithProgids 에 더하거나(안전할 때) 빼고(안전하지 않을 때 — 예전 판이 남긴 것 정리)
fn sync_open_with(ext: &str) -> Result<(), String> {
    let ow = format!(r"{}\OpenWithProgids", ext_key(ext));
    if open_with_is_safe(ext) {
        reg::set(&ow, &prog_id_for(ext), "")?;
    } else {
        del_our_open_with(&ow);
        reg::del_key_if_empty(&ow);
        // 정리하고 남은 빈 확장자 키도 지운다 (빈 키는 아무 뜻이 없지만, 끄기 전후 레지스트리를 똑같이)
        reg::del_key_if_empty(&ext_key(ext));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) mod test_hooks {
    use std::sync::Mutex;
    /// 시험용: 윈도우가 사용자 기본값을 무시하고 '알 수 없음'으로 보는 확장자
    pub static REFUSE: Mutex<Vec<String>> = Mutex::new(Vec::new());
    pub fn refused(ext: &str) -> bool {
        REFUSE.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|e| e == ext)
    }
}

/// 우리가 걸어 둔 기본값을 원래대로 (PREV) 되돌린다
fn restore_prev_default(k: &str) {
    if reg::get(k, "").as_deref().is_some_and(is_our_prog_id) {
        match reg::get(k, PREV) {
            Some(p) if !p.is_empty() => {
                let _ = reg::set(k, "", &p);
            }
            _ => {
                reg::del_value(k, "");
            }
        }
    }
    reg::del_value(k, PREV);
}

/// 파일 형식 연결을 켠다.
/// - 아직 아무 프로그램도 맡지 않은 확장자: 햄순이zip 을 기본 프로그램으로 (원래 값은 PREV 에 기록)
/// - 이미 맡은 프로그램이 있는 확장자: 기본값은 그대로 두고 '열기 방법'(OpenWithProgids)과 '기본 앱' 목록에만 올린다.
///   예전 판이 이런 확장자에 기본값을 걸어 둔 경우도 여기서 원래대로 되돌린다 (하얀 아이콘 고침).
/// - 걸고 나서 윈도우가 받아들이지 않으면(실제 결과가 우리 ProgID 가 아니면) 그 확장자도 되돌린다 — 아이콘이 비는 일이 없게.
pub fn associate(exts: &[&str]) -> Result<AssocReport, String> {
    let exe = exe()?;
    let cmd = open_cmd(&exe);
    write_all_prog_ids(&exe, &cmd)?;
    // "연결 프로그램" 목록과 설정 › 기본 앱 목록에도 보이게
    write_capabilities(&exe)?;
    let before: Vec<Option<String>> = exts.iter().map(|e| effective_prog_id(e)).collect();
    let mut rep = AssocReport::default();
    let mut tried = vec![];
    for e in exts {
        let k = ext_key(e);
        let pid = prog_id_for(e);
        if has_existing_handler(e) {
            restore_prev_default(&k);
            sync_open_with(e)?;
            reg::set(&k, MODE, "openwith")?;
            continue;
        }
        let cur = reg::get(&k, "");
        if !cur.as_deref().is_some_and(is_our_prog_id) && !reg::has_value(&k, PREV) {
            // 원래 기본값 기록 (없었으면 빈 문자열)
            reg::set(&k, PREV, cur.as_deref().unwrap_or(""))?;
        }
        reg::set(&k, "", &pid)?;
        reg::set(&format!(r"{k}\OpenWithProgids"), &pid, "")?;
        reg::set(&k, MODE, "default")?;
        tried.push(*e);
    }
    notify_assoc_changed();
    // 확인: 기본으로 건 형식은 실제로 우리 것이어야 하고, 어떤 형식도 원래 보이던 처리기를 잃고 '알 수 없음'이 되면 안 된다
    let mut reverted = false;
    for (e, was) in exts.iter().zip(before) {
        let now = effective_prog_id(e);
        let k = ext_key(e);
        if tried.contains(e) {
            if now.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&prog_id_for(e))) {
                rep.set_default.push(e.to_string());
                continue;
            }
            restore_prev_default(&k);
            reg::set(&k, MODE, "openwith")?;
            reverted = true;
        } else if is_unknown(&now) && !is_unknown(&was) {
            let ow = format!(r"{k}\OpenWithProgids");
            del_our_open_with(&ow);
            reg::del_key_if_empty(&ow);
            reverted = true;
        }
        rep.open_with_only.push(e.to_string());
    }
    if reverted {
        notify_assoc_changed();
        // 되돌린 뒤에도 비어 있으면 열기 방법 항목까지 뺀다 (원래 처리기가 보이게)
        for e in exts {
            if rep.open_with_only.iter().any(|x| x == e) && is_unknown(&effective_prog_id(e)) && has_existing_handler(e) {
                let ow = format!(r"{}\OpenWithProgids", ext_key(e));
                del_our_open_with(&ow);
                reg::del_key_if_empty(&ow);
            }
        }
        notify_assoc_changed();
    }
    if assoc_command_wrong() {
        let cmd = open_cmd(&exe);
        write_all_prog_ids(&exe, &cmd)?;
        write_capabilities(&exe)?;
        if assoc_command_wrong() {
            return Err(crate::t!("파일 연결이 다른 프로그램을 가리켜요").into());
        }
    }
    record_from_current();
    Ok(rep)
}


/// 사용자가 '기본 앱'에서 햄순이zip 을 골라 둔 확장자의 UserChoice 를 지운다 (윈도우가 원래 처리기로 돌아감).
/// ProgID 를 지우기 전에 불러야 아이콘이 비지 않는다. 지우지 못한 것이 남으면 false
fn release_our_user_choices() -> bool {
    let mut all = true;
    for e in all_assoc_exts() {
        let uc = user_choice_key(e);
        let latest = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{e}\UserChoiceLatest");
        let ours = |k: &str| reg::get(k, "ProgId").as_deref().is_some_and(is_our_prog_id);
        let latest_id = format!(r"{latest}\ProgId");
        if ours(&uc) {
            reg::del_tree(&uc);
        }
        if ours(&latest_id) {
            reg::del_tree(&latest);
        }
        if ours(&uc) || ours(&latest_id) {
            all = false;
        }
    }
    all
}

/// 이 앱이 만든 연결만 되돌린다 (원래 기본값 복원). 되돌린 확장자 수.
/// 설치해 둔 상태면 설치가 만든 '열기 방법'·'기본 앱' 등록은 남긴다 (연결을 켜기 전 상태 그대로).
pub fn unassociate() -> usize {
    let installed = is_installed();
    let mut n = 0;
    for e in all_assoc_exts() {
        let k = ext_key(e);
        let mut touched = false;
        if reg::get(&k, "").as_deref().is_some_and(is_our_prog_id) || reg::has_value(&k, PREV) {
            restore_prev_default(&k);
            touched = true;
        }
        if reg::del_value(&k, MODE) {
            touched = true;
        }
        let ow = format!(r"{k}\OpenWithProgids");
        if !installed && del_our_open_with(&ow) {
            touched = true;
        }
        reg::del_key_if_empty(&ow);
        reg::del_key_if_empty(&k);
        if touched {
            n += 1;
        }
    }
    let released = release_our_user_choices();
    if !installed && released {
        delete_all_prog_ids();
        reg::del_tree(APP_KEY);
        reg::del_value(REG_APPS, "HamsooniZip");
        reg::del_tree(CAP_KEY);
        reg::del_key_if_empty(r"Software\HamsooniZip");
        reg::del_key_if_empty(REG_APPS);
    }
    notify_assoc_changed();
    record_from_current();
    n
}

#[cfg(windows)]
fn notify_assoc_changed() {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let name: Vec<u16> = "shell32.dll\0".encode_utf16().collect();
        let h = LoadLibraryW(name.as_ptr());
        if h.is_null() {
            return;
        }
        if let Some(f) = GetProcAddress(h, c"SHChangeNotify".as_ptr() as *const u8) {
            let f: unsafe extern "system" fn(i32, u32, *const core::ffi::c_void, *const core::ffi::c_void) = std::mem::transmute(f);
            f(0x0800_0000, 0, std::ptr::null(), std::ptr::null()); // SHCNE_ASSOCCHANGED
        }
    }
}
#[cfg(not(windows))]
fn notify_assoc_changed() {}

/// 탐색기에 연결·메뉴가 바뀌었다고 알림
pub(crate) fn notify_changed() {
    notify_assoc_changed();
}

// ───────────────────────── 바로가기 (.lnk) ─────────────────────────

#[cfg(windows)]
mod shell {
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use super::super::known::{proc, w, Guid, Hr};

    const CLSID_SHELL_LINK: Guid = Guid(0x0002_1401, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IID_SHELL_LINK_W: Guid = Guid(0x0002_14F9, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IID_PERSIST_FILE: Guid = Guid(0x0000_010B, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    type Fp = usize;

    #[repr(C)]
    struct LinkVtbl {
        qi: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hr,
        add_ref: Fp,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_path: Fp,
        get_id_list: Fp,
        set_id_list: Fp,
        get_description: Fp,
        set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> Hr,
        get_working_dir: Fp,
        set_working_dir: unsafe extern "system" fn(*mut c_void, *const u16) -> Hr,
        get_arguments: Fp,
        set_arguments: unsafe extern "system" fn(*mut c_void, *const u16) -> Hr,
        get_hotkey: Fp,
        set_hotkey: Fp,
        get_show_cmd: Fp,
        set_show_cmd: Fp,
        get_icon_location: Fp,
        set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> Hr,
        set_relative_path: Fp,
        resolve: Fp,
        set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> Hr,
    }

    #[repr(C)]
    struct FileVtbl {
        qi: Fp,
        add_ref: Fp,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_class_id: Fp,
        is_dirty: Fp,
        load: Fp,
        save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> Hr,
        save_completed: Fp,
        get_cur_file: Fp,
    }

    pub fn known_folder(programs: bool) -> Option<PathBuf> {
        super::super::known::known_folder_kind(if programs { super::KnownFolder::Programs } else { super::KnownFolder::Desktop })
    }

    pub fn create_link(lnk: &Path, target: &Path, desc: &str) -> Result<(), String> {
        unsafe {
            type CoInit = unsafe extern "system" fn(*mut c_void, u32) -> Hr;
            type CoUninit = unsafe extern "system" fn();
            type CoCreate = unsafe extern "system" fn(*const Guid, *mut c_void, u32, *const Guid, *mut *mut c_void) -> Hr;
            let init: CoInit = proc("ole32.dll", c"CoInitializeEx").ok_or_else(|| crate::t!("바로가기를 만들지 못했어요. 다시 해 보고, 계속되면 진단 기록을 보내 주세요").to_string())?;
            let uninit: CoUninit = proc("ole32.dll", c"CoUninitialize").ok_or_else(|| crate::t!("바로가기를 만들지 못했어요. 다시 해 보고, 계속되면 진단 기록을 보내 주세요").to_string())?;
            let create: CoCreate = proc("ole32.dll", c"CoCreateInstance").ok_or_else(|| crate::t!("바로가기를 만들지 못했어요. 다시 해 보고, 계속되면 진단 기록을 보내 주세요").to_string())?;
            let hr0 = init(std::ptr::null_mut(), 2);
            let need_uninit = hr0 >= 0; // S_OK / S_FALSE 면 짝을 맞춰 해제
            let r = (|| -> Result<(), String> {
                let mut link: *mut c_void = std::ptr::null_mut();
                let hr = create(&CLSID_SHELL_LINK, std::ptr::null_mut(), 1, &IID_SHELL_LINK_W, &mut link);
                if hr < 0 || link.is_null() {
                    return Err(crate::t!("바로가기를 만들지 못했어요. 다시 해 보고, 계속되면 진단 기록을 보내 주세요").to_string());
                }
                let vt = *(link as *mut *const LinkVtbl);
                let v = &*vt;
                let tw = w(&target.to_string_lossy());
                let dir = target.parent().map(|p| w(&p.to_string_lossy())).unwrap_or_else(|| w(""));
                let dw = w(desc);
                let args = w("");
                let mut res: Result<(), String> = Ok(());
                if (v.set_path)(link, tw.as_ptr()) < 0 {
                    res = Err(crate::t!("바로가기를 만들지 못했어요. 다시 해 보고, 계속되면 진단 기록을 보내 주세요").to_string());
                } else {
                    (v.set_working_dir)(link, dir.as_ptr());
                    (v.set_description)(link, dw.as_ptr());
                    (v.set_arguments)(link, args.as_ptr());
                    (v.set_icon_location)(link, tw.as_ptr(), 0);
                    let mut pf: *mut c_void = std::ptr::null_mut();
                    if (v.qi)(link, &IID_PERSIST_FILE, &mut pf) < 0 || pf.is_null() {
                        res = Err(crate::t!("바로가기를 만들지 못했어요. 다시 해 보고, 계속되면 진단 기록을 보내 주세요").to_string());
                    } else {
                        let fvt = &*(*(pf as *mut *const FileVtbl));
                        let lw = w(&lnk.to_string_lossy());
                        let hr = (fvt.save)(pf, lw.as_ptr(), 1);
                        if hr < 0 {
                            res = Err(crate::t!("바로가기를 만들지 못했어요. 다시 해 보고, 계속되면 진단 기록을 보내 주세요").to_string());
                        }
                        (fvt.release)(pf);
                    }
                }
                (v.release)(link);
                res
            })();
            if need_uninit {
                uninit();
            }
            r
        }
    }
}

fn shortcut_dirs() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let mut v = Vec::new();
        if let Some(d) = shell::known_folder(false) {
            v.push(d);
        }
        if let Some(d) = shell::known_folder(true) {
            v.push(d);
        }
        v
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HZ_FAKE_DESKTOP").map(|d| vec![PathBuf::from(d)]).unwrap_or_default()
    }
}

/// 바탕화면에 바로가기를 만든다. 만든 경로를 돌려준다.
pub fn create_desktop_shortcut() -> Result<PathBuf, String> {
    let exe = exe()?;
    let dir = shortcut_dirs().into_iter().next().ok_or_else(|| crate::t!("바탕화면 폴더를 찾을 수 없어요").to_string())?;
    let lnk = dir.join(LNK_NAME);
    #[cfg(windows)]
    shell::create_link(&lnk, &exe, crate::t!("햄순이zip - 압축 도구"))?;
    #[cfg(not(windows))]
    std::fs::write(&lnk, format!("fake-lnk {}", exe.display())).map_err(|e| e.to_string())?;
    Ok(lnk)
}

/// 이 앱이 만든 바로가기(바탕화면·시작 메뉴)가 있으면 그 경로들
pub fn existing_shortcuts() -> Vec<PathBuf> {
    shortcut_dirs().into_iter().map(|d| d.join(LNK_NAME)).filter(|p| p.is_file() && is_ours(p)).collect()
}

/// .lnk 안에 우리 exe 파일 이름이 들어 있는지 (UTF-16 또는 ANSI) — 같은 이름의 남의 파일을 지우지 않으려는 확인
fn is_ours(p: &Path) -> bool {
    let Ok(b) = std::fs::read(p) else { return false };
    if b.len() > 64 * 1024 {
        return false;
    }
    let needle = "hamsooni-zip.exe";
    let ansi = needle.as_bytes();
    let wide: Vec<u8> = needle.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let low: Vec<u8> = b.iter().map(|x| x.to_ascii_lowercase()).collect();
    low.windows(ansi.len()).any(|w| w == ansi) || low.windows(wide.len()).any(|w| w == &wide[..])
}

pub fn remove_shortcuts() -> Vec<PathBuf> {
    let mut gone = Vec::new();
    for p in existing_shortcuts() {
        if std::fs::remove_file(&p).is_ok() {
            gone.push(p);
        }
    }
    gone
}

// ───────────────────────── 탐색기 오른쪽 클릭 메뉴 (정적 레지스트리 항목, DLL·상주 없음) ─────────────────────────

const CTX_PREFIX: &str = "HamsooniZip.";
/// 오른쪽 클릭 메뉴를 붙일 압축 파일 확장자 (연결 대상 + 분할 첫 조각)
pub fn ctx_exts() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = EXTS.to_vec();
    v.extend(["001", "002", "003", "z01", "z02", "z03", "r00", "r01"]);
    v
}

/// 하위 메뉴 항목: (키 이름 끝, 메뉴 글자, 인자, 여러 개 선택 지원, 위에 구분선)
type SubVerb = (&'static str, &'static str, &'static str, bool, bool);
/// 하위 메뉴 키 이름은 글자 순서대로 메뉴에 나오므로 앞에 번호를 붙인다
const FILE_VERBS: &[SubVerb] = &[
    ("1Compress", "압축하기…", "compress", true, false),
    ("2QuickZip", "바로 ZIP 압축", "quickzip", true, false),
];
const DIR_VERBS: &[SubVerb] = &[
    ("1Compress", "압축하기…", "compress", true, false),
    ("2QuickZip", "바로 ZIP 압축", "quickzip", true, false),
    ("3TidyFind", crate::tone::TIDY_FIND_MENU, "tidy-find", true, true),
];
const BG_VERBS: &[SubVerb] = &[
    ("1TidyFind", crate::tone::TIDY_FIND_MENU, "tidy-find", false, false),
];
const ARCH_VERBS: &[SubVerb] = &[
    ("1ExtractFolder", "폴더 만들어 풀기", "extract-folder", true, false),
    ("2ExtractHere", "여기에 풀기", "extract-here", true, false),
    ("3ExtractTo", "다른 위치에 풀기…", "extract-to", true, false),
    ("4Test", "검사", "test", true, false),
    ("5Open", "열기", "open", false, false),
    ("6Compress", "압축하기…", "compress", true, true),
    ("7QuickZip", "바로 ZIP 압축", "quickzip", true, false),
];
/// 한 겹으로 묶는 메뉴 이름 (가장 위 항목의 키 이름)
const CTX_ROOT: &str = "HamsooniZip";
const CTX_TITLE: &str = "햄순이zip";

/// (묶음 메뉴 키, 하위 항목들, 명령 자리 표시 %1 또는 %V)
fn ctx_menus() -> Vec<(String, &'static [SubVerb], &'static str)> {
    let mut v: Vec<(String, &'static [SubVerb], &'static str)> = Vec::new();
    v.push((format!(r"Software\Classes\*\shell\{CTX_ROOT}"), FILE_VERBS, "%1"));
    v.push((format!(r"Software\Classes\Directory\shell\{CTX_ROOT}"), DIR_VERBS, "%1"));
    v.push((format!(r"Software\Classes\Directory\Background\shell\{CTX_ROOT}"), BG_VERBS, "%V"));
    for e in ctx_exts() {
        v.push((format!(r"Software\Classes\SystemFileAssociations\.{e}\shell\{CTX_ROOT}"), ARCH_VERBS, "%1"));
    }
    v
}

/// 예전(펼쳐진 항목) 방식으로 등록했던 키들. 옮겨 가기·지우기 때 같이 정리한다
fn legacy_ctx_keys() -> Vec<String> {
    let mut v = Vec::new();
    for base in [r"Software\Classes\*\shell", r"Software\Classes\Directory\shell"] {
        for id in ["Compress", "QuickZip"] {
            v.push(format!(r"{base}\{CTX_PREFIX}{id}"));
        }
    }
    for e in ctx_exts() {
        for id in ["ExtractHere", "ExtractFolder", "Open"] {
            v.push(format!(r"Software\Classes\SystemFileAssociations\.{e}\shell\{CTX_PREFIX}{id}"));
        }
    }
    v
}

/// 탐색기 오른쪽 클릭 메뉴가 켜져 있는가
pub fn context_menu_enabled() -> bool {
    reg::exists(&format!(r"Software\Classes\*\shell\{CTX_ROOT}")) || reg::exists(&format!(r"Software\Classes\SystemFileAssociations\.zip\shell\{CTX_ROOT}"))
}

/// 메뉴 항목을 등록한다 (HKCU 한정): '햄순이zip' 하나 아래에 하위 메뉴로 묶는다. 등록한 하위 항목 수
pub fn enable_context_menu() -> Result<usize, String> {
    let exe = exe()?;
    let icon = format!("{},0", quoted(&exe));
    for k in legacy_ctx_keys() {
        reg::del_tree(&k);
    }
    let mut n = 0;
    for (key, subs, place) in ctx_menus() {
        // 예전 번호의 하위 항목이 남아 겹쳐 보이지 않게 우리 묶음 키를 통째로 다시 만든다
        reg::del_tree(&key);
        reg::set(&key, "MUIVerb", crate::i18n::tr(CTX_TITLE))?;
        reg::set(&key, "Icon", &icon)?;
        reg::set(&key, "SubCommands", "")?;
        reg::set(&key, "MultiSelectModel", "Player")?;
        for (id, label, arg, multi, sep) in subs {
            let sk = format!(r"{key}\shell\{id}");
            reg::set(&sk, "", crate::i18n::tr(label))?;
            reg::set(&sk, "Icon", &icon)?;
            if *multi {
                reg::set(&sk, "MultiSelectModel", "Player")?;
            }
            if *sep {
                reg::set_dword(&sk, "CommandFlags", 0x40)?;
            }
            reg::set(&format!(r"{sk}\command"), "", &format!("{} --ctx {arg} \"{place}\"", quoted(&exe)))?;
            n += 1;
        }
    }
    notify_assoc_changed();
    record_from_current();
    Ok(n)
}

/// 이 앱이 등록한 메뉴 항목만 지운다 (남의 항목은 건드리지 않음, 비어 버린 상위 키만 정리). 예전 방식 키도 같이 지운다
pub fn disable_context_menu() -> usize {
    let mut n = 0;
    for (key, subs, _) in ctx_menus() {
        if reg::del_tree(&key) {
            n += subs.len();
        }
    }
    for k in legacy_ctx_keys() {
        if reg::del_tree(&k) {
            n += 1;
        }
    }
    for base in [r"Software\Classes\*\shell", r"Software\Classes\Directory\shell", r"Software\Classes\Directory\Background\shell"] {
        reg::del_key_if_empty(base);
    }
    reg::del_key_if_empty(r"Software\Classes\Directory\Background");
    for e in ctx_exts() {
        let k = format!(r"Software\Classes\SystemFileAssociations\.{e}");
        reg::del_key_if_empty(&format!(r"{k}\shell"));
        reg::del_key_if_empty(&k);
    }
    reg::del_key_if_empty(r"Software\Classes\SystemFileAssociations");
    notify_assoc_changed();
    record_from_current();
    n
}

// ───────────────────────── 설치하기 (사용자 영역에 복사 + 설치된 앱/기본 앱 목록 등록) ─────────────────────────

pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\HamsooniZip";
const CAP_KEY: &str = r"Software\HamsooniZip\Capabilities";
const REG_APPS: &str = r"Software\RegisteredApplications";

pub fn install_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Programs").join("HamsooniZip"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HZ_FAKE_LOCALAPPDATA").map(|l| PathBuf::from(l).join("Programs").join("HamsooniZip"))
    }
}

pub fn installed_exe() -> Option<PathBuf> {
    reg::get(UNINSTALL_KEY, "InstallLocation").map(|d| PathBuf::from(d).join("hamsooni-zip.exe"))
}

/// 설치(등록)되어 있는가
pub fn is_installed() -> bool {
    reg::get(UNINSTALL_KEY, "DisplayName").is_some()
}

/// 지금 실행 중인 exe 가 설치된 복사본인가
pub fn running_installed_copy() -> bool {
    match (installed_exe(), std::env::current_exe()) {
        (Some(a), Ok(b)) => same_path(&a, &b),
        _ => false,
    }
}

/// 시작 프로그램처럼 오래 가리켜야 하는 곳에 어울리지 않는 자리
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Downloads,
    Temp,
}

/// exe 가 「다운로드」나 임시 폴더 안에 있는가 (정리하다 지워지기 쉬운 자리). 경로 글자만 보고, 아무것도 읽거나 쓰지 않는다
pub fn unstable_location(exe: &Path) -> Option<Place> {
    let s = exe.to_string_lossy().to_lowercase();
    let under = |d: Option<PathBuf>| d.is_some_and(|d| !d.as_os_str().is_empty() && s.starts_with(&d.to_string_lossy().to_lowercase()));
    let parts: Vec<&str> = s.split(['/', '\\']).collect();
    let dirs = &parts[..parts.len().saturating_sub(1)];
    if under(known_folder_path(KnownFolder::Downloads)) || dirs.contains(&"downloads") {
        return Some(Place::Downloads);
    }
    if under(Some(std::env::temp_dir())) || dirs.iter().any(|d| matches!(*d, "temp" | "tmp" | "inetcache")) {
        return Some(Place::Temp);
    }
    None
}

use super::exe_of_command;


/// 프로그램을 옮겨서 등록된 곳이 비어 버린 항목들
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Moved {
    pub assoc: bool,
    pub startup: bool,
    pub installed_missing: bool,
    /// 등록돼 있던 옛 위치 (보여 주기용)
    pub old: Option<PathBuf>,
}


/// 우리 연결·메뉴·시작 프로그램 명령이 다른 실행 파일을 가리키면 true
pub fn assoc_command_wrong() -> bool {
    !foreign_assoc_commands().is_empty()
}

fn command_exe_is_ours(cmd: &str) -> bool {
    super::command_is_our_exe(cmd)
}

fn foreign_assoc_commands() -> Vec<String> {
    let mut bad = Vec::new();
    let mut check = |cmd: Option<String>| {
        if let Some(c) = cmd {
            if !c.trim().is_empty() && !command_exe_is_ours(&c) {
                bad.push(c);
            }
        }
    };
    for id in all_prog_ids() {
        check(reg::get(&format!(r"Software\Classes\{id}\shell\open\command"), ""));
    }
    check(reg::get(&format!(r"{APP_KEY}\shell\open\command"), ""));
    if context_menu_enabled() {
        for (key, subs, _) in ctx_menus() {
            for (id, _, _, _, _) in subs {
                check(reg::get(&format!(r"{key}\shell\{id}\command"), ""));
            }
        }
    }
    if startup_enabled() {
        check(reg::get(RUN_KEY, RUN_VALUE));
    }
    bad
}

/// 켤 때 한 번: 파일 연결·시작 프로그램이 가리키는 exe 가 사라졌는데 지금 다른 곳의 exe 가 실행 중인가.
/// 레지스트리만 읽고 파일 존재만 본다 (인터넷·외부 프로그램 없음)
pub fn moved_check() -> Option<Moved> {
    let cur = std::env::current_exe().ok()?;
    let gone = |p: &Path| !same_path(p, &cur) && !p.exists();
    let mut m = Moved::default();
    if !associated_exts().is_empty() {
        if let Some(p) = reg::get(&format!(r"Software\Classes\{PROG_ID}\shell\open\command"), "").and_then(|c| exe_of_command(&c)).filter(|p| gone(p)) {
            m.assoc = true;
            m.old = Some(p);
        }
    }
    if startup_enabled() {
        if let Some(p) = reg::get(RUN_KEY, RUN_VALUE).and_then(|c| exe_of_command(&c)).filter(|p| gone(p)) {
            m.startup = true;
            m.old.get_or_insert(p);
        }
    }
    if is_installed() && !installed_exe().is_some_and(|e| e.is_file()) && !running_installed_copy() {
        m.installed_missing = true;
        m.old.get_or_insert_with(|| installed_exe().unwrap_or_default());
    }
    (m.assoc || m.startup || m.installed_missing).then_some(m)
}

/// 「지금 위치로 고치기」: 설치한 복사본이 사라졌으면 다시 설치하고, 아니면 켜 둔 연결·시작·바로가기·메뉴를 지금 exe 로 다시 쓴다.
/// 새로 켜는 것은 없고, 켜 두었던 것만 같은 모양으로 다시 쓴다
pub fn fix_moved(m: &Moved) -> Result<Vec<String>, String> {
    if m.installed_missing {
        return install().map(|r| r.lines);
    }
    set_exe_override(None);
    let before = status();
    let mut lines = Vec::new();
    if !before.shortcuts.is_empty() {
        let _ = remove_shortcuts();
        create_desktop_shortcut()?;
        lines.push(crate::t!("바로가기를 지금 위치로 고쳤어요").to_string());
    }
    if before.startup {
        set_startup(true)?;
        lines.push(crate::t!("시작 프로그램 항목을 지금 위치로 고쳤어요").to_string());
    }
    if !before.assoc.is_empty() {
        let v: Vec<&str> = before.assoc.iter().map(String::as_str).collect();
        associate(&v)?;
        lines.push(crate::t!("파일 연결을 지금 위치로 고쳤어요").to_string());
    }
    if before.context_menu {
        enable_context_menu()?;
        lines.push(crate::t!("오른쪽 클릭 메뉴를 지금 위치로 고쳤어요").to_string());
    }
    notify_assoc_changed();
    Ok(lines)
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

fn today_yyyymmdd() -> String {
    let t = std::time::SystemTime::now();
    let s = crate::platform::system_time_to_stamp(t);
    format!("{:04}{:02}{:02}", s.year, s.month, s.day)
}

/// 두 번 눌러 열기(파일 연결)는 `--open` 을 붙인다. 아이콘·바로 가기에 끌어다 놓은 파일은 인자만 오므로
/// 둘을 나눌 수 있다 (놓으면 바로 풀기, 두 번 누르면 열어 보기)
pub fn open_cmd(exe: &Path) -> String {
    format!("{} --open \"%1\"", quoted(exe))
}

fn write_capabilities(exe: &Path) -> Result<(), String> {
    let cmd = open_cmd(exe);
    write_all_prog_ids(exe, &cmd)?;
    reg::set(APP_KEY, "FriendlyAppName", "햄순이zip")?;
    reg::set(&format!(r"{APP_KEY}\shell\open\command"), "", &cmd)?;
    reg::set(CAP_KEY, "ApplicationName", "햄순이zip")?;
    reg::set(CAP_KEY, "ApplicationDescription", crate::t!("압축 도구 — ZIP·7Z·RAR 등 풀기, ZIP·7Z 만들기"))?;
    reg::set(CAP_KEY, "ApplicationIcon", &format!("{},0", quoted(exe)))?;
    for e in EXTS {
        reg::set(&format!(r"{CAP_KEY}\FileAssociations"), &format!(".{e}"), &prog_id_for(e))?;
        // "연결 프로그램 › 다른 앱 선택" 목록용. OpenWithProgids 와 달리 윈도우의 기본 처리기를 흔들지 않는다
        reg::set(&format!(r"{APP_KEY}\SupportedTypes"), &format!(".{e}"), "")?;
    }
    reg::set(REG_APPS, "HamsooniZip", CAP_KEY)?;
    Ok(())
}

#[derive(Debug, Default)]
pub struct InstallReport {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub lines: Vec<String>,
}

/// 현재 exe 를 `%LOCALAPPDATA%\Programs\HamsooniZip` 에 복사하고, '설치된 앱'(Uninstall)·'기본 앱'(Capabilities) 목록에 등록한다.
/// 관리자 권한·서비스·상주 없음. 이미 켜 둔 바로가기/연결/메뉴/시작 항목은 설치된 복사본을 가리키도록 다시 쓴다.
pub fn install() -> Result<InstallReport, String> {
    let src = std::env::current_exe().map_err(|e| crate::t!("햄순이zip 실행 파일의 위치를 알 수 없어요: {a0}", a0 = crate::error::io_plain(&e)))?;
    let dir = install_dir().ok_or_else(|| crate::t!("설치할 위치를 찾을 수 없어요").to_string())?;
    let dst = dir.join("hamsooni-zip.exe");
    let mut rep = InstallReport { dir: dir.clone(), exe: dst.clone(), lines: vec![] };
    let before = status();
    let ctx_before = context_menu_enabled();
    if !same_path(&src, &dst) {
        std::fs::create_dir_all(&dir).map_err(|e| crate::t!("설치 폴더를 만들 수 없어요: {a0}", a0 = crate::error::io_plain(&e)))?;
        let tmp = dir.join("hamsooni-zip.exe.new");
        std::fs::copy(&src, &tmp).map_err(|e| crate::t!("프로그램을 설치 폴더로 복사하지 못했어요: {a0}", a0 = crate::error::io_plain(&e)))?;
        // 이미 설치된 복사본이 실행 중이면 덮어쓸 수 없음 → 오류 안내
        if let Err(e) = std::fs::rename(&tmp, &dst) {
            let _ = std::fs::remove_file(&tmp);
            return Err(crate::t!("설치된 햄순이zip을 바꾸지 못했어요. 설치된 햄순이zip 창을 모두 닫고 다시 해 주세요 ({a0})", a0 = crate::error::io_plain(&e)));
        }
        rep.lines.push(crate::t!("복사: {a0}", a0 = dst.display()));
    }
    let size_kb = std::fs::metadata(&dst).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    let q = quoted(&dst);
    reg::set(UNINSTALL_KEY, "DisplayName", "햄순이zip")?;
    reg::set(UNINSTALL_KEY, "DisplayVersion", env!("HZ_VERSION"))?;
    reg::set_dword(UNINSTALL_KEY, "HamsooniBuild", my_build().1)?;
    reg::set(UNINSTALL_KEY, "Publisher", "햄순이zip")?;
    reg::set(UNINSTALL_KEY, "DisplayIcon", &format!("{q},0"))?;
    reg::set(UNINSTALL_KEY, "InstallLocation", &dir.to_string_lossy())?;
    reg::set(UNINSTALL_KEY, "InstallDate", &today_yyyymmdd())?;
    reg::set(UNINSTALL_KEY, "UninstallString", &format!("{q} --uninstall-gui"))?;
    // 조용한 제거는 물을 수 없으니 되돌릴 수 없는 쪽(설정 지우기)을 고르지 않는다 — 설정 파일·보관본만 남김
    reg::set(UNINSTALL_KEY, "QuietUninstallString", &format!("{q} --uninstall --delete-exe --keep-settings"))?;
    reg::set_dword(UNINSTALL_KEY, "EstimatedSize", size_kb)?;
    reg::set_dword(UNINSTALL_KEY, "NoModify", 1)?;
    reg::set_dword(UNINSTALL_KEY, "NoRepair", 1)?;
    write_capabilities(&dst)?;
    // 앱 목록 "열기 방법" 후보에도 (기본 프로그램은 바꾸지 않음. 윈도우가 이미 여는 형식은 기본 앱 목록에만)
    for e in all_assoc_exts() {
        let _ = sync_open_with(e);
    }
    rep.lines.push(crate::t!("등록: 설정 › 앱 › 설치된 앱 (햄순이zip)").into());
    rep.lines.push(crate::t!("등록: 설정 › 기본 앱 (햄순이zip, 지원 확장자 포함)").into());
    // 이미 켜 둔 항목은 설치된 복사본을 가리키게
    set_exe_override(Some(dst.clone()));
    if !before.shortcuts.is_empty() {
        let _ = remove_shortcuts();
        let _ = create_desktop_shortcut();
    }
    if before.startup {
        let _ = set_startup(true);
    }
    if !before.assoc.is_empty() {
        let v: Vec<&str> = before.assoc.iter().map(String::as_str).collect();
        let _ = associate(&v);
    }
    if ctx_before {
        let _ = enable_context_menu();
    }
    // 새 메뉴가 켜져 있으면 DLL·글자 파일도 새 것으로 (꾸러미 등록은 그대로)
    if crate::win11menu::enabled() {
        let _ = crate::win11menu::place_files(&dir, &dst);
    }
    set_exe_override(None);
    notify_assoc_changed();
    Ok(rep)
}

// ───────────────────────── 업데이트 ─────────────────────────

/// 이 exe 의 (버전, 빌드 번호)
pub fn my_build() -> (String, u32) {
    (env!("HZ_VERSION").to_string(), env!("HZ_BUILD").parse().unwrap_or(0))
}

/// 설치된 복사본의 (버전, 빌드 번호). 빌드 번호를 적지 않던 옛 설치(까지)는 0
/// 레지스트리 기록과 설치 폴더의 exe 가 다르면(예전 판이 남긴 기록 위에 exe 만 바뀜) exe 에 적힌 버전을 믿고 빌드 번호는 모름(0)으로
pub fn installed_build() -> Option<(String, u32)> {
    let reg_v = reg::get(UNINSTALL_KEY, "DisplayVersion");
    let exe_v = installed_exe().filter(|e| e.is_file()).and_then(|e| std::fs::read(e).ok()).and_then(|b| exe_product_version(&b));
    match (exe_v, reg_v) {
        (Some(e), Some(r)) if e != r => Some((e, 0)),
        (Some(e), None) => Some((e, 0)),
        (_, Some(r)) => Some((r, reg::get_dword(UNINSTALL_KEY, "HamsooniBuild").unwrap_or(0))),
        (None, None) => None,
    }
}

/// exe 의 버전 정보(VERSIONINFO)에 적힌 ProductVersion 글자. 없으면 None (DLL 을 더 쓰지 않고 바이트에서 찾음)
pub fn exe_product_version(bytes: &[u8]) -> Option<String> {
    let key: Vec<u8> = "ProductVersion\0".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let at = bytes.windows(key.len()).position(|w| w == key.as_slice())?;
    let mut i = at + key.len();
    i = (i + 3) & !3;
    let mut out = Vec::new();
    while i + 1 < bytes.len() && out.len() < 64 {
        let c = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        if c == 0 {
            break;
        }
        out.push(c);
        i += 2;
    }
    let v = String::from_utf16(&out).ok()?;
    (!v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.')).then_some(v)
}

/// "1.00" 같은 버전을 숫자 묶음으로 비교, 같으면 빌드 번호로
pub fn compare_builds(a: &(String, u32), b: &(String, u32)) -> std::cmp::Ordering {
    let nums = |s: &str| s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    nums(&a.0).cmp(&nums(&b.0)).then(a.1.cmp(&b.1))
}

/// 시험 모드(마우스·화면 점검·연결 안 함)에서는 업데이트 안내를 띄우지 않음
pub fn skip_update_offer_in_test(mouse: bool, audit: bool, no_assoc: bool) -> bool {
    mouse || audit || no_assoc
}

/// 설치된 복사본이 있고 지금 이 exe 가 그것이 아니면, 이 exe 가 (새것/같음/옛것)인지. 없으면 None
pub fn update_offer() -> Option<std::cmp::Ordering> {
    if skip_update_offer_in_test(
        std::env::var_os("HZ_UI_MOUSE").is_some(),
        std::env::var_os("HZ_UI_AUDIT").is_some(),
        std::env::var_os("HZ_NO_ASSOC").is_some(),
    ) {
        return None;
    }
    if !is_installed() || running_installed_copy() {
        return None;
    }
    if !installed_exe().is_some_and(|e| e.is_file()) {
        return None;
    }
    Some(compare_builds(&my_build(), &installed_build()?))
}

/// 버전 표시 "1.00 (빌드 312)"
pub fn build_label(b: &(String, u32)) -> String {
    if b.1 == 0 { b.0.clone() } else { crate::t!("{a0} (빌드 {a1})", a0 = b.0, a1 = b.1) }
}

/// 설치된 복사본을 지금 이 exe 로 바꾼다. 설정·파일 연결·메뉴는 그대로(같은 자리). 네트워크·관리자 권한 없음.
/// 옛것으로 바꾸는 것은 `allow_downgrade` 일 때만. 실패하면 원래 exe 를 되돌린다.
/// 설치된 옛 창이 열려 있어도 됨: 실행 중인 exe 는 이름을 바꿀 수 있으므로 옆으로 옮겨 두고(다음 실행 때 지움) 새 것을 놓는다.
pub fn update(allow_downgrade: bool) -> Result<InstallReport, String> {
    let dst = installed_exe().filter(|e| e.is_file()).ok_or_else(|| crate::t!("설치된 햄순이zip을 찾을 수 없어요").to_string())?;
    // 설치 위치가 기본 위치가 아니면(직접 옮긴 경우) 손대지 않음
    if !install_dir().is_some_and(|d| same_path(&d.join("hamsooni-zip.exe"), &dst)) {
        return Err(crate::t!("설치된 햄순이zip이 기본 위치에 있지 않아 바꾸지 않았어요: {a0}", a0 = dst.display()));
    }
    let me = std::env::current_exe().map_err(|e| crate::error::io_plain(&e))?;
    if same_path(&me, &dst) {
        return Err(crate::t!("지금 실행 중인 것이 설치된 햄순이zip이에요").into());
    }
    if let Some(inst) = installed_build() {
        if compare_builds(&my_build(), &inst) == std::cmp::Ordering::Less && !allow_downgrade {
            return Err(crate::t!("설치된 햄순이zip({a0})이 이것({a1})보다 새 버전이라 바꾸지 않았어요", a0 = build_label(&inst), a1 = build_label(&my_build())));
        }
    }
    let old = dst.with_file_name(format!("hamsooni-zip.exe.old{}", std::process::id()));
    std::fs::rename(&dst, &old).map_err(|e| crate::t!("설치된 햄순이zip을 옮기지 못했어요: {a0}", a0 = crate::error::io_plain(&e)))?;
    match install() {
        Ok(mut r) => {
            if std::fs::remove_file(&old).is_err() {
                r.lines.push(crate::t!("열려 있는 예전 햄순이zip 창은 그대로 써도 돼요. 닫은 뒤 다음 실행 때 예전 파일을 정리해요").into());
            }
            Ok(r)
        }
        Err(e) => {
            // 되돌리기: 새로 놓다 만 것을 치우고 원래 것을 제자리로
            let _ = std::fs::remove_file(&dst);
            let _ = std::fs::remove_file(dst.with_file_name("hamsooni-zip.exe.new"));
            if let Err(e2) = std::fs::rename(&old, &dst) {
                return Err(format!("{e} / {}", crate::t!("원래 파일을 되돌리지 못했어요: {a0} — {a1}", a0 = old.display(), a1 = crate::error::io_plain(&e2))));
            }
            Err(e)
        }
    }
}

/// 지난 업데이트가 남긴 예전 exe(설치 폴더의 hamsooni-zip.exe.old<번호>)를 지운다. 쓰는 중이면 그대로 둠
pub fn cleanup_update_leftovers() {
    let Some(dir) = installed_exe().and_then(|e| e.parent().map(Path::to_path_buf)) else { return };
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.strip_prefix("hamsooni-zip.exe.old").is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// 전체/부분/포터블 설치에서 고른 항목만 적용한다. 파일 연결은 여기서 켜지 않는다.
#[derive(Clone, Copy, Debug, Default)]
pub struct InstallChoices {
    pub program: bool,
    pub shortcut: bool,
    pub context_menu: bool,
    /// 윈도우 11 새 메뉴(첫 화면)에도 (기본 꺼짐, 설치할 때만)
    pub win11_menu: bool,
}

pub fn apply_install(c: InstallChoices) -> Result<InstallReport, String> {
    let mut rep = InstallReport { dir: PathBuf::new(), exe: PathBuf::new(), lines: vec![] };
    if c.program {
        rep = install()?;
    } else if let Ok(cur) = exe() {
        rep.exe = cur;
    }
    if c.program {
        if let Some(t) = installed_exe() {
            set_exe_override(Some(t));
        }
    }
    if c.shortcut {
        match create_desktop_shortcut() {
            Ok(p) => rep.lines.push(crate::t!("바로가기: {a0}", a0 = p.display())),
            Err(e) => {
                set_exe_override(None);
                return Err(e);
            }
        }
    }
    if c.context_menu {
        match enable_context_menu() {
            Ok(n) => rep.lines.push(crate::t!("탐색기 오른쪽 클릭 메뉴를 켰어요 ({a0})", a0 = n)),
            Err(e) => {
                set_exe_override(None);
                return Err(e);
            }
        }
    }
    set_exe_override(None);
    if c.win11_menu {
        // 실패해도 나머지 설치는 그대로 두고 이유만 알린다 (서명 없는 꾸러미를 윈도우가 거절하는 경우 등)
        match crate::win11menu::enable() {
            Ok(()) => rep.lines.push(crate::t!("윈도우 11 새 오른쪽 클릭 메뉴에도 넣었어요").into()),
            Err(e) => rep.lines.push(crate::t!("윈도우 11 새 메뉴에는 넣지 못했어요: {a0} (고전 메뉴 '더 많은 옵션 표시'에는 그대로 있어요)", a0 = e)),
        }
    }
    if !c.program && !c.shortcut && !c.context_menu {
        rep.lines.push(crate::t!("무설치(포터블): 등록한 항목이 없어요. 이 실행 파일만으로 쓸 수 있어요").into());
    }
    notify_assoc_changed();
    Ok(rep)
}

/// 설치 등록(설치된 앱·기본 앱 목록)만 지운다. 복사된 파일/폴더는 `complete_removal` 이 지움
pub fn unregister_install() -> bool {
    let mut any = reg::del_tree(UNINSTALL_KEY);
    // 파일 형식 연결이 따로 켜져 있으면 그 연결이 쓰는 ProgID·'기본 앱' 등록은 남긴다 (연결 해제는 unassociate 가 처리)
    let assoc_on = !associated_exts().is_empty();
    if !assoc_on {
        if reg::del_value(REG_APPS, "HamsooniZip") {
            any = true;
        }
        if reg::del_tree(r"Software\HamsooniZip") {
            any = true;
        }
    }
    for e in all_assoc_exts() {
        let k = ext_key(e);
        let ow = format!(r"{k}\OpenWithProgids");
        let ours_on = reg::get(&k, "").as_deref().is_some_and(is_our_prog_id) || reg::has_value(&k, MODE);
        if !ours_on && del_our_open_with(&ow) {
            any = true;
        }
        reg::del_key_if_empty(&ow);
        reg::del_key_if_empty(&k);
    }
    if !assoc_on && release_our_user_choices() {
        delete_all_prog_ids();
        reg::del_tree(APP_KEY);
    }
    notify_assoc_changed();
    any
}

// ───────────────────────── 현재 상태 / 완전 제거 ─────────────────────────

#[derive(Debug, Default, Clone)]
pub struct Status {
    pub shortcuts: Vec<PathBuf>,
    pub startup: bool,
    pub assoc: Vec<String>,
    pub context_menu: bool,
    pub installed: Option<PathBuf>,
}

pub fn status() -> Status {
    Status {
        shortcuts: existing_shortcuts(),
        startup: startup_enabled(),
        assoc: associated_exts(),
        context_menu: context_menu_enabled(),
        installed: if is_installed() { installed_exe().or_else(|| Some(PathBuf::new())) } else { None },
    }
}

#[derive(Debug, Default)]
pub struct RemovalReport {
    pub lines: Vec<String>,
    pub exe_delete: Option<String>,
}

/// 설치 폴더에서 설치가 넣은 파일만 지우고, 폴더가 비면 폴더도 지운다. 다른 파일이 있으면 남기고 알린다.
fn remove_install_files(d: &Path, lines: &mut Vec<String>) {
    crate::win11menu::cleanup_leftovers(d);
    for name in ["hamsooni-zip.exe", "hamsooni-zip.exe.new"].iter().chain(crate::win11menu::FILES.iter()) {
        let f = d.join(name);
        if std::fs::symlink_metadata(&f).is_ok_and(|m| m.is_file()) {
            match std::fs::remove_file(&f) {
                Ok(()) => lines.push(crate::t!("지웠어요: 설치된 프로그램 ({a0})", a0 = f.display())),
                Err(e) => lines.push(crate::t!("못 지웠어요: {a0} ({a1}) — {a2}", a0 = crate::t!("설치된 프로그램"), a1 = f.display(), a2 = crate::error::io_plain(&e))),
            }
        }
    }
    if d.is_dir() && std::fs::remove_dir(d).is_err() {
        lines.push(crate::t!("남겨 뒀어요: 설치 폴더에 다른 파일이 있어요 ({a0})", a0 = d.display()));
    }
}

/// 심볼릭 링크·정션은 따라가지 않고 링크만 지운다. 일반 폴더는 내용과 함께 지운다.
fn remove_path_nofollow(p: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(p) {
        // 링크(심볼릭 링크·정션)는 따라가지 않고 링크만 지운다. symlink_metadata 의 파일 종류는 「링크」 하나뿐이라
        // is_symlink() && is_dir() 는 늘 거짓이었고, 윈도우의 폴더 링크는 remove_file 로 지워지지 않아(접근 거부) 따로 본다.
        Ok(m) if m.is_symlink() => remove_link_only(p, &m),
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
        Ok(_) => std::fs::remove_file(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// 링크 하나만 지움. 윈도우의 폴더 링크·정션은 remove_dir, 그 밖은 remove_file (둘 다 가리키는 곳은 건드리지 않음)
fn remove_link_only(p: &Path, _m: &std::fs::Metadata) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if _m.file_type().is_symlink_dir() {
            return std::fs::remove_dir(p);
        }
    }
    std::fs::remove_file(p)
}

/// 지우기 결과를 사실대로 한 줄로 만든다: 지웠으면 ok 줄, 못 지웠으면 「못 지웠어요」 줄(이유 포함).
/// (예전에는 결과를 버리고 「지웠어요」를 늘 적었다: 윈도우 폴더 링크가 남아도 지웠다고 나옴)
fn removal_line(res: std::io::Result<()>, ok: String, p: &Path) -> String {
    match res {
        Ok(()) => ok,
        Err(e) => crate::t!("못 지웠어요: {a0} ({a1}) — {a2}", a0 = crate::t!("앱 폴더(임시·충돌 보고서)"), a1 = p.display(), a2 = crate::error::io_plain(&e)),
    }
}

fn remove_dir_quiet(p: &Path, lines: &mut Vec<String>, label: &str) {
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() || m.is_symlink()) {
        match remove_path_nofollow(p) {
            Ok(()) => lines.push(crate::t!("지웠어요: {a0} ({a1})", a0 = label, a1 = p.display())),
            Err(e) => lines.push(crate::t!("못 지웠어요: {a0} ({a1}) — {a2}", a0 = label, a1 = p.display(), a2 = crate::error::io_plain(&e))),
        }
    }
}

/// 이 앱이 만든 흔적을 전부 지운다. `delete_exe` 가 참이면 마지막에 exe 자신도 지우도록 예약한다.
/// (호출한 쪽은 곧 종료해야 한다)
/// `keep_settings` 가 참이면 설정 파일과 보관된 이전 설정은 남긴다 (다시 설치할 때 그대로).
pub fn complete_removal(delete_exe: bool, keep_settings: bool) -> RemovalReport {
    let mut r = RemovalReport::default();
    for p in remove_shortcuts() {
        r.lines.push(crate::t!("지웠어요: 바로가기 {a0}", a0 = p.display()));
    }
    if startup_enabled() {
        let _ = set_startup(false);
        r.lines.push(crate::t!("지웠어요: 시작 프로그램 항목").into());
    }
    // 예약 압축 작업(작업 스케줄러)도 모두 지움
    let (sn, sbad) = crate::schedule::remove_all();
    // 설정 잠금 기록도 (암호를 잊었을 때 길은 초기화·다시 설치뿐)
    let _ = crate::lock::remove();
    if sn > 0 {
        r.lines.push(crate::t!("지웠어요: 예약 압축 작업 {a0}개", a0 = sn));
    }
    for b in sbad {
        r.lines.push(crate::t!("지우지 못했어요: 예약 압축 작업 {a0}", a0 = b));
    }
    let n = unassociate();
    if n > 0 {
        r.lines.push(crate::t!("되돌렸어요: 파일 형식 연결 {a0}개 (원래 기본 프로그램 복원)", a0 = n));
    }
    if context_menu_enabled() {
        let m = disable_context_menu();
        r.lines.push(crate::t!("지웠어요: 탐색기 오른쪽 클릭 메뉴 항목 {a0}개", a0 = m));
    } else {
        disable_context_menu(); // 일부만 남은 경우까지 정리
    }
    if crate::win11menu::disable() {
        r.lines.push(crate::t!("지웠어요: 윈도우 11 새 메뉴 항목").into());
    }
    let was_installed = is_installed();
    let install_loc = installed_exe().and_then(|e| e.parent().map(Path::to_path_buf));
    if unregister_install() && was_installed {
        r.lines.push(crate::t!("지웠어요: 설치된 앱·기본 앱 목록 등록").into());
    }
    // 앱 폴더
    let (app, portable) = crate::tempdir::app_dir();
    if portable {
        // 휴대용: exe 옆 폴더는 사용자 폴더(USB·다운로드 등)일 수 있어 같은 이름의 남의 tmp·crash 폴더를 통째로 지우지 않는다.
        // 우리가 만든 것(run-* 작업 폴더, 진단 보고서 파일)만 지우고 빈 폴더만 치운다.
        let tmp = app.join("tmp");
        if std::fs::symlink_metadata(&tmp).is_ok_and(|m| m.is_symlink()) {
            let ok = crate::t!("지웠어요: 임시 폴더(포터블) ({a0})", a0 = tmp.display());
            r.lines.push(removal_line(remove_path_nofollow(&tmp), ok, &tmp));
        } else if tmp.is_dir() {
            let n = crate::tempdir::TempRoot::locate().cleanup_stale();
            let _ = std::fs::remove_dir(&tmp);
            if n > 0 || !tmp.exists() {
                r.lines.push(crate::t!("지웠어요: 임시 폴더(포터블) ({a0})", a0 = tmp.display()));
            }
        }
        let crash = app.join("crash");
        if std::fs::symlink_metadata(&crash).is_ok_and(|m| m.is_symlink()) {
            let ok = crate::t!("지웠어요: 충돌 보고서 {a0}개(포터블) ({a1})", a0 = 0, a1 = crash.display());
            r.lines.push(removal_line(remove_path_nofollow(&crash), ok, &crash));
        } else if crash.is_dir() {
            let n = crate::diag::report::delete_all(&crash, None);
            if n > 0 || !crash.exists() {
                r.lines.push(crate::t!("지웠어요: 충돌 보고서 {a0}개(포터블) ({a1})", a0 = n, a1 = crash.display()));
            }
        }
        let st = app.join("hamsooni-zip.settings");
        if keep_settings {
            if st.is_file() {
                r.lines.push(crate::t!("남겨 뒀어요: 설정 파일 ({a0})", a0 = st.display()));
            }
        } else {
            if st.is_file() && std::fs::remove_file(&st).is_ok() {
                r.lines.push(crate::t!("지웠어요: 설정 파일(포터블)").into());
            }
            let _ = std::fs::remove_file(crate::hzset::backup_path());
        }
        let marker = app.join("hamsooni-zip.portable");
        if marker.is_file() && std::fs::remove_file(&marker).is_ok() {
            r.lines.push(crate::t!("지웠어요: 포터블 표시 파일").into());
        }
    } else if keep_settings {
        // 설정 파일·보관본만 남기고 나머지(임시·충돌 보고서)는 지운다
        let keep = [crate::settings::Settings::path(), crate::hzset::backup_path()];
        let mut failed: Vec<String> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&app) {
            for e in rd.flatten() {
                let p = e.path();
                if keep.iter().any(|k| same_path(k, &p)) {
                    continue;
                }
                if let Err(e) = remove_path_nofollow(&p) {
                    failed.push(removal_line(Err(e), String::new(), &p));
                }
            }
        }
        if failed.is_empty() {
            r.lines.push(crate::t!("지웠어요: 임시 폴더와 충돌 보고서 ({a0})", a0 = app.display()));
        } else {
            r.lines.append(&mut failed);
        }
        r.lines.push(crate::t!("남겨 뒀어요: 설정 파일 ({a0})", a0 = app.display()));
    } else {
        remove_dir_quiet(&app, &mut r.lines, crate::t!("앱 폴더(임시·충돌 보고서)"));
    }
    // 설치된 복사본이 있으면 그 폴더도 지운다 (실행 중인 복사본이면 아래 예약 삭제가 처리)
    let mut extra_dir: Option<PathBuf> = None;
    if let Some(d) = install_loc.or_else(install_dir).filter(|d| d.is_dir()) {
        let me = std::env::current_exe().ok();
        let running_inside = me.as_ref().is_some_and(|m| m.starts_with(&d));
        // 설치 폴더 위치는 레지스트리 값이라 믿지 않는다: 우리가 넣은 파일만 지우고, 폴더는 비었을 때만 치운다
        // (값이 잘못돼 남의 폴더를 가리켜도 다른 파일은 그대로)
        if running_inside {
            extra_dir = Some(d);
        } else {
            remove_install_files(&d, &mut r.lines);
            if install_dir().is_some_and(|x| same_path(&x, &d)) {
                if let Some(parent) = d.parent() {
                    let _ = std::fs::remove_dir(parent); // Programs 가 비었으면
                }
            }
        }
    }
    if delete_exe || extra_dir.is_some() {
        r.exe_delete = Some(schedule_self_delete(extra_dir));
    }
    if r.lines.is_empty() {
        r.lines.push(crate::t!("지울 흔적이 없었어요 (이미 깨끗해요)").into());
    }
    r
}

/// exe 를 지우도록 예약: ① 숨긴 cmd 가 몇 초 뒤(우리가 종료된 뒤)에 지움 ② 실패하면 다음 재부팅 때 지우도록 윈도우에 요청
fn schedule_self_delete(_extra_dir: Option<PathBuf>) -> String {
    let Ok(exe) = exe() else { return crate::t!("실행 파일 위치를 몰라 지우지 못했어요").into() };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // 프로그램이 아직 떠 있으면 지워지지 않으므로 1초마다 최대 2분까지 다시 시도하고, 지워지면 바로 끝낸다
        let p = exe.display();
        let tail = match &_extra_dir {
            // 비었을 때만 지워짐 (/s 없이) — 설치 폴더에 남의 파일이 있으면 그대로 둔다
            Some(d) => format!("del /f /q \"{}\" 2>nul & rd \"{}\" 2>nul & ", d.join("hamsooni-zip.exe.new").display(), d.display()),
            None => String::new(),
        };
        let cmd = format!("for /l %i in (1,1,120) do @(del /f /q \"{p}\" 2>nul & if exist \"{p}\" (ping 127.0.0.1 -n 2 >nul) else ({tail}exit /b 0))");
        let spawned = std::process::Command::new("cmd.exe")
            .raw_arg("/D /C")
            .raw_arg(format!("\"{cmd}\""))
            .creation_flags(0x0800_0000 | 0x0000_0008) // CREATE_NO_WINDOW | DETACHED_PROCESS
            .spawn();
        match spawned {
            Ok(_) => crate::t!("프로그램이 끝나면 곧 스스로 지워져요 ({a0})", a0 = exe.display()),
            Err(_) => {
                use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
                let w: Vec<u16> = exe.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
                let ok = unsafe { MoveFileExW(w.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) } != 0;
                if ok {
                    crate::t!("다음에 윈도우를 다시 시작할 때 지워지도록 예약했어요").into()
                } else {
                    crate::t!("exe 는 직접 지워 주세요: {a0}", a0 = exe.display())
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        crate::t!("exe 는 직접 지워 주세요: {a0}", a0 = exe.display())
    }
}

/// 예약을 만들 수 있는가: 「전체 설치하기」로 설치한 복사본이 있을 때만
pub fn schedule_ready() -> bool {
    is_installed()
}

/// 예약 작업이 부를 실행 파일: 설치된 복사본
pub fn schedule_exe() -> Result<PathBuf, String> {
    installed_exe().filter(|e| e.is_file()).ok_or_else(|| crate::t!("「전체 설치하기」로 설치한 뒤에만 예약할 수 있어요").to_string())
}

/// 작업이 가리키는 파일이 설치된 복사본인가 (전체 경로가 같아야 함)
pub fn is_scheduled_exe(cmd: &str) -> bool {
    super::command_is_our_exe(cmd)
}


#[cfg(test)]
mod tests {
    use super::*;
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// 설치 폴더(레지스트리 값)를 믿지 않음 — 우리 exe 만 지우고 남의 파일·폴더는 남긴다
    #[test]
    fn removal_keeps_foreign_files_in_install_dir() {
        let d = std::env::temp_dir().join(format!("hz-rmtest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("내 폴더")).unwrap();
        std::fs::write(d.join("hamsooni-zip.exe"), b"x").unwrap();
        std::fs::write(d.join("내 문서.txt"), b"keep").unwrap();
        std::fs::write(d.join("내 폴더").join("사진.jpg"), b"keep").unwrap();
        let mut lines = vec![];
        remove_install_files(&d, &mut lines);
        assert!(!d.join("hamsooni-zip.exe").exists());
        assert_eq!(std::fs::read(d.join("내 문서.txt")).unwrap(), b"keep");
        assert_eq!(std::fs::read(d.join("내 폴더").join("사진.jpg")).unwrap(), b"keep");
        assert!(lines.iter().any(|l| l.contains("남겨 뒀어요")));
        // 우리 파일만 있으면 폴더까지 지움
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("hamsooni-zip.exe"), b"x").unwrap();
        remove_install_files(&d, &mut vec![]);
        assert!(!d.exists());
    }

    /// 설치 폴더에 우리 exe 이름인 심볼릭 링크가 있어도, 링크가 가리키는 바깥 파일은 지우지 않는다
    #[test]
    fn removal_does_not_follow_symlink_named_like_our_exe() {
        let d = std::env::temp_dir().join(format!("hz-rmlink-{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("hz-rmlink-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_file(&outside);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(&outside, b"keep-secret").unwrap();
        let link = d.join("hamsooni-zip.exe");
        let made = {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&outside, &link).is_ok()
            }
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_file(&outside, &link).is_ok()
            }
        };
        if !made {
            let _ = std::fs::remove_dir_all(&d);
            let _ = std::fs::remove_file(&outside);
            #[cfg(unix)]
            panic!("리눅스에서 심볼릭 링크를 만들지 못했어요");
            #[cfg(not(unix))]
            return;
        }
        let mut lines = vec![];
        remove_install_files(&d, &mut lines);
        assert_eq!(std::fs::read(&outside).unwrap(), b"keep-secret");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_file(&outside);
    }

    /// 앱 폴더 안의 심볼릭 링크 하위 항목을 지울 때, 링크만 지우고 가리키는 바깥 폴더는 그대로 둔다
    #[test]
    fn remove_path_nofollow_deletes_link_not_target() {
        let d = std::env::temp_dir().join(format!("hz-rmnf-{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("hz-rmnf-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), b"keep").unwrap();
        let link = d.join("tmp");
        let made = {
            #[cfg(unix)]
            { std::os::unix::fs::symlink(&outside, &link).is_ok() }
            #[cfg(windows)]
            { std::os::windows::fs::symlink_dir(&outside, &link).is_ok() }
        };
        if !made {
            let _ = std::fs::remove_dir_all(&d);
            let _ = std::fs::remove_dir_all(&outside);
            #[cfg(unix)]
            panic!("리눅스에서 심볼릭 링크를 만들지 못했어요");
            #[cfg(not(unix))]
            return;
        }
        remove_path_nofollow(&link).unwrap();
        assert!(std::fs::symlink_metadata(&link).is_err());
        assert_eq!(std::fs::read(outside.join("keep.txt")).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
    }


    #[cfg(not(windows))]
    fn snapshot() -> Vec<(String, Vec<(String, String)>)> {
        reg::dump()
    }

    #[cfg(not(windows))]
    fn clean_all() {
        for e in all_assoc_exts() {
            reg::del_tree(&ext_key(e));
            reg::del_tree(&format!("{HKLM}{}", ext_key(e)));
            reg::del_tree(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{e}"));
        }
        reg::del_tree(UNINSTALL_KEY);
        reg::del_tree(r"Software\HamsooniZip");
        reg::del_tree(REG_APPS);
        reg::del_tree(APP_KEY);
        delete_all_prog_ids();
        test_hooks::REFUSE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// 윈도우가 이미 여는 형식(사용자 선택·윈도우 내장·다른 앱) 은 기본값을 건드리지 않고 '열기 방법'에만
    /// 아무도 안 여는 형식만 기본 프로그램으로. 끄면 레지스트리가 켜기 전과 **완전히 같아야** 한다.
    #[test]
    #[cfg(not(windows))] // 가짜 레지스트리에서만 (진짜 HKCU 는 건드리지 않음)
    fn associate_never_takes_over_existing_handlers_and_off_restores_exactly() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        // 윈도우 11 같은 상태: 사용자가 .zip 을 압축 폴더로 골라 둠, .cab 도, .7z/.iso 는 윈도우 내장, .rar 는 다른 앱이 열기 방법에만
        reg::set(&user_choice_key("zip"), "ProgId", "CompressedFolder").unwrap();
        reg::set(&user_choice_key("cab"), "ProgId", "CABFolder").unwrap();
        reg::set(&format!("{HKLM}{}", ext_key("7z")), "", "ArchiveFolder").unwrap();
        reg::set(&format!(r"{HKLM}{}\OpenWithProgids", ext_key("7z")), "ArchiveFolder", "").unwrap();
        reg::set(&format!("{HKLM}{}", ext_key("iso")), "", "Windows.IsoFile").unwrap();
        reg::set(&format!(r"{}\OpenWithProgids", ext_key("rar")), "Other.Rar", "").unwrap();
        reg::set(&ext_key("lzh"), "", "Foo.Lzh").unwrap();
        let before = snapshot();

        let rep = associate(&["zip", "cab", "7z", "iso", "rar", "lzh", "lz4", "arj"]).unwrap();
        assert_eq!(rep.set_default, vec!["lz4".to_string(), "arj".to_string()]);
        assert_eq!(rep.open_with_only, ["zip", "cab", "7z", "iso", "rar", "lzh"].map(String::from).to_vec());
        assert_eq!(rep.total(), 8);
        // 이미 맡은 형식: 기본값 그대로, 열기 방법 목록에만 우리 ProgID
        assert!(reg::get(&ext_key("zip"), "").is_none());
        assert!(reg::get(&ext_key("7z"), "").is_none(), "윈도우 내장 처리기를 가리면 아이콘이 하얗게 비어요");
        assert!(reg::get(&ext_key("iso"), "").is_none());
        assert_eq!(reg::get(&ext_key("lzh"), "").as_deref(), Some("Foo.Lzh"));
        assert!(reg::get(&ext_key("7z"), PREV).is_none());
        // 사용자 선택이 없는 윈도우 내장 형식은 OpenWithProgids 에도 넣지 않는다 (넣으면 윈도우가 '알 수 없음'으로 바꿈)
        assert!(!reg::has_value(&format!(r"{}\OpenWithProgids", ext_key("7z")), &prog_id_for("7z")));
        assert!(!reg::has_value(&format!(r"{}\OpenWithProgids", ext_key("iso")), &prog_id_for("iso")));
        // 사용자가 고른 형식(UserChoice 가 이김)은 열기 방법 목록에 올려도 안전
        assert!(reg::has_value(&format!(r"{}\OpenWithProgids", ext_key("zip")), &prog_id_for("zip")));
        assert!(reg::has_value(&format!(r"{APP_KEY}\SupportedTypes"), ".7z"));
        // 어떤 형식도 원래 보이던 처리기를 잃지 않음 (하얀 아이콘 없음)
        for e in ["zip", "cab", "7z", "iso", "lzh", "lz4", "arj"] {
            assert!(!is_unknown(&effective_prog_id(e)), "{e} 아이콘이 비면 안 돼요: {:?}", effective_prog_id(e));
        }
        assert_eq!(effective_prog_id("7z").as_deref(), Some("ArchiveFolder"));
        assert_eq!(effective_prog_id("lz4").as_deref(), Some("HamsooniZip.tar"));
        assert_eq!(reg::get(&user_choice_key("zip"), "ProgId").as_deref(), Some("CompressedFolder"));
        // 아무도 안 여는 형식은 기본 프로그램으로
        assert_eq!(reg::get(&ext_key("lz4"), "").as_deref(), Some("HamsooniZip.tar"));
        assert_eq!(reg::get(&ext_key("lz4"), PREV).as_deref(), Some(""));
        // 설정 › 기본 앱 에서 고를 수 있게 등록
        assert_eq!(reg::get(REG_APPS, "HamsooniZip").as_deref(), Some(CAP_KEY));
        assert_eq!(reg::get(&format!(r"{CAP_KEY}\FileAssociations"), ".7z").as_deref(), Some("HamsooniZip.7z"));
        // 상태 표시는 켠 형식 모두
        assert_eq!(associated_exts().len(), 8);
        // 다시 켜도 같은 결과 (기록 덮어쓰기 없음)
        assert_eq!(associate(&["zip", "cab", "7z", "iso", "rar", "lzh", "lz4", "arj"]).unwrap(), rep);

        unassociate();
        assert!(associated_exts().is_empty());
        assert_eq!(snapshot(), before, "연결 해제 후 레지스트리가 켜기 전과 같아야 해요");
        clean_all();
    }

    /// 예전 판이 윈도우 내장 형식에 기본값을 걸어 아이콘이 하얘진 PC: 다시 켜면 고쳐지고, 끄면 원래대로
    #[test]
    #[cfg(not(windows))] // 가짜 레지스트리에서만 (진짜 HKCU 는 건드리지 않음)
    fn associate_repairs_old_blank_icon_state() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        reg::set(&format!("{HKLM}{}", ext_key("7z")), "", "ArchiveFolder").unwrap();
        let before = snapshot();
        // 예전 판이 남긴 상태
        reg::set(&ext_key("7z"), PREV, "").unwrap();
        reg::set(&ext_key("7z"), "", "HamsooniZip.7z").unwrap();
        reg::set(&format!(r"{}\OpenWithProgids", ext_key("7z")), "HamsooniZip.7z", "").unwrap();
        assert_eq!(effective_prog_id("7z").as_deref(), Some("Unknown"), "예전 판 상태 = 하얀 아이콘");
        let rep = associate(&["7z"]).unwrap();
        assert_eq!(rep.open_with_only, vec!["7z".to_string()]);
        assert!(reg::get(&ext_key("7z"), "").is_none());
        assert!(!reg::has_value(&format!(r"{}\OpenWithProgids", ext_key("7z")), "HamsooniZip.7z"));
        assert_eq!(effective_prog_id("7z").as_deref(), Some("ArchiveFolder"), "다시 켜면 고쳐져요");
        // 설치 경로의 정리도 빈 키를 남기지 않음
        reg::set(&format!(r"{}\OpenWithProgids", ext_key("rar")), "HamsooniZip.rar", "").unwrap();
        reg::set(&format!("{HKLM}{}", ext_key("rar")), "", "ArchiveFolder").unwrap();
        sync_open_with("rar").unwrap();
        assert!(!reg::exists(&ext_key("rar")), "빈 .rar 키가 남으면 안 돼요");
        reg::del_tree(&format!("{HKLM}{}", ext_key("rar")));
        assert!(reg::get(&ext_key("7z"), PREV).is_none());
        unassociate();
        assert_eq!(snapshot(), before);
        // 켜지 않고 예전 상태에서 바로 끄기만 해도 원래대로
        reg::set(&ext_key("7z"), PREV, "").unwrap();
        reg::set(&ext_key("7z"), "", "HamsooniZip.7z").unwrap();
        unassociate();
        assert_eq!(snapshot(), before);
        clean_all();
    }

    /// 걸었는데 윈도우가 받아들이지 않으면(실제 연결이 우리 ProgID 가 아님) 그 형식은 되돌리고 '기본 앱'에서 고르게
    #[test]
    #[cfg(not(windows))] // 가짜 레지스트리에서만 (진짜 HKCU 는 건드리지 않음)
    fn associate_rolls_back_when_windows_refuses() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        let before = snapshot();
        test_hooks::REFUSE.lock().unwrap_or_else(|e| e.into_inner()).push("lz".into());
        let rep = associate(&["lz", "lz4"]).unwrap();
        assert_eq!(rep.set_default, vec!["lz4".to_string()]);
        assert_eq!(rep.open_with_only, vec!["lz".to_string()]);
        assert!(reg::get(&ext_key("lz"), "").is_none(), "받아들여지지 않은 기본값은 남기지 않아요");
        assert!(reg::get(&ext_key("lz"), PREV).is_none());
        unassociate();
        assert_eq!(snapshot(), before);
        clean_all();
    }

    /// 설치해 둔 상태에서 연결을 켰다 끄면, 설치가 만든 열기 방법·기본 앱 등록은 그대로 남는다
    #[test]
    #[cfg(not(windows))] // 가짜 레지스트리에서만 (진짜 HKCU 는 건드리지 않음)
    fn assoc_off_keeps_install_registration() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        reg::set(&format!("{HKLM}{}", ext_key("7z")), "", "ArchiveFolder").unwrap();
        reg::set(UNINSTALL_KEY, "DisplayName", "햄순이zip").unwrap();
        let exe = exe().unwrap();
        write_all_prog_ids(&exe, "x").unwrap();
        write_capabilities(&exe).unwrap();
        for e in all_assoc_exts() {
            sync_open_with(e).unwrap();
        }
        assert_eq!(effective_prog_id("7z").as_deref(), Some("ArchiveFolder"), "설치만 해도 하얀 아이콘이 되면 안 돼요");
        let before = snapshot();
        associate(EXTS).unwrap();
        unassociate();
        let after = snapshot();
        for (a, b) in before.iter().zip(after.iter()) {
            assert_eq!(a, b);
        }
        assert_eq!(after, before);
        // 설치 등록을 지우면(연결 꺼짐) 우리 것은 모두 사라짐
        assert!(unregister_install());
        assert!(!reg::exists(&ext_key("lz4")));
        assert!(!reg::exists(&ext_key("7z")));
        assert!(!reg::exists(&format!(r"Software\Classes\{}", prog_id_for("7z"))));
        clean_all();
    }

    /// 사용자가 '기본 앱'에서 햄순이zip 을 골라 둔 뒤 연결을 끄면, 그 선택을 풀어 윈도우 원래 처리기로 (아이콘이 비지 않게)
    #[test]
    #[cfg(not(windows))] // 가짜 레지스트리에서만 (진짜 HKCU 는 건드리지 않음)
    fn assoc_off_releases_user_choice_pointing_to_us() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        reg::set(&format!("{HKLM}{}", ext_key("7z")), "", "ArchiveFolder").unwrap();
        associate(&["7z"]).unwrap();
        reg::set(&user_choice_key("7z"), "ProgId", "HamsooniZip.7z").unwrap();
        unassociate();
        assert!(reg::get(&user_choice_key("7z"), "ProgId").is_none());
        assert!(!reg::exists(&format!(r"Software\Classes\{}", prog_id_for("7z"))));
        clean_all();
    }

    #[cfg(not(windows))]
    fn latest_key(ext: &str) -> String {
        format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}\UserChoiceLatest")
    }

    /// 윈도우 11 24H2 이후: 사용자가 고른 앱이 `UserChoiceLatest\ProgId` 에만 있어도 다른 앱 선택으로 보고 빼앗지 않는다
    #[test]
    #[cfg(not(windows))] // 가짜 레지스트리에서만 (진짜 HKCU 는 건드리지 않음)
    fn user_choice_latest_counts_as_users_pick() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        reg::set(&latest_key("7z"), "Hash", "h").unwrap();
        reg::set(&format!(r"{}\ProgId", latest_key("7z")), "ProgId", "7-Zip.7z").unwrap();
        let before = snapshot();
        assert_eq!(foreign_assoc_exts(), vec!["7z".to_string()], "다른 압축 프로그램 연결 가져오기에 보여야 해요");
        let rep = associate(&["7z"]).unwrap();
        assert_eq!(rep.open_with_only, vec!["7z".to_string()]);
        assert!(rep.set_default.is_empty(), "사용자가 고른 7-Zip 을 가리면 안 돼요");
        assert!(reg::get(&ext_key("7z"), "").is_none());
        assert_eq!(effective_prog_id("7z").as_deref(), Some("7-Zip.7z"));
        assert_eq!(icon_status().into_iter().find(|i| i.ext == "7z").map(|i| i.owner), Some(IconOwner::Other("7-Zip.7z".into())));
        unassociate();
        assert_eq!(snapshot(), before);
        clean_all();
    }

    /// 24H2 이후 「기본 앱」에서 햄순이zip 을 고르면 `UserChoiceLatest` 에 남는다. 연결을 끄면 그것도 풀어야 ProgID 를 지워도 아이콘이 비지 않는다.
    /// 다른 앱을 가리키는 옛 `UserChoice` 는 건드리지 않는다
    #[test]
    #[cfg(not(windows))] // 가짜 레지스트리에서만 (진짜 HKCU 는 건드리지 않음)
    fn assoc_off_releases_user_choice_latest_pointing_to_us() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        reg::set(&format!("{HKLM}{}", ext_key("7z")), "", "ArchiveFolder").unwrap();
        associate(&["7z"]).unwrap();
        reg::set(&user_choice_key("7z"), "ProgId", "ArchiveFolder").unwrap();
        reg::set(&latest_key("7z"), "Hash", "h").unwrap();
        reg::set(&format!(r"{}\ProgId", latest_key("7z")), "ProgId", "HamsooniZip.7z").unwrap();
        assert_eq!(icon_status().into_iter().find(|i| i.ext == "7z").map(|i| i.owner), Some(IconOwner::Ours));
        unassociate();
        assert!(!reg::exists(&latest_key("7z")), "우리를 가리키는 UserChoiceLatest 가 남으면 ProgID 를 지운 뒤 아이콘이 비어요");
        assert_eq!(reg::get(&user_choice_key("7z"), "ProgId").as_deref(), Some("ArchiveFolder"), "다른 앱을 가리키는 선택은 그대로");
        assert!(!reg::exists(&format!(r"Software\Classes\{}", prog_id_for("7z"))));
        clean_all();
    }

    /// 형식별 아이콘 상태는 읽기만 하고, 씨 아이콘·앱 아이콘·exe 없음·다른 앱·없음을 나눈다
    #[test]
    #[cfg(not(windows))] // 가짜 레지스트리에서만 (진짜 HKCU 는 건드리지 않음)
    fn icon_status_reads_without_writing() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        associate(&["lz4", "gz"]).unwrap();
        reg::set(&user_choice_key("rar"), "ProgId", r"Applications\hamsooni-zip.exe").unwrap();
        reg::set(&user_choice_key("cab"), "ProgId", "CABFolder").unwrap();
        reg::set(&format!(r"Software\Classes\{}\DefaultIcon", prog_id_for("gz")), "", r#""C:\gone\hamsooni-zip.exe",11"#).unwrap();
        let before = snapshot();
        let st = icon_status();
        assert_eq!(snapshot(), before, "상태 보기는 레지스트리를 바꾸지 않아요");
        let of = |e: &str| st.iter().find(|i| i.ext == e).map(|i| i.owner.clone());
        assert_eq!(st.len(), EXTS.len());
        assert_eq!(of("lz4"), Some(IconOwner::Ours));
        assert_eq!(of("gz"), Some(IconOwner::OursMissingExe));
        assert_eq!(of("rar"), Some(IconOwner::OursAppIcon));
        assert_eq!(of("cab"), Some(IconOwner::Other("CABFolder".into())));
        assert_eq!(of("arj"), Some(IconOwner::Nobody));
        clean_all();
    }

    #[test]
    fn ctx_verbs_all_parse_and_keys_sorted() {
        for (_, _, arg, _, _) in ARCH_VERBS.iter().chain(FILE_VERBS).chain(DIR_VERBS).chain(BG_VERBS) {
            let v = crate::ctxmenu::Verb::parse(arg).unwrap_or_else(|| panic!("{arg}"));
            assert_eq!(v.name(), *arg);
        }
        let keys: Vec<&str> = ARCH_VERBS.iter().map(|v| v.0).collect();
        let mut s = keys.clone();
        s.sort();
        assert_eq!(keys, s);
    }

    /// 지우기에 실패하면 「지웠어요」가 아니라 「못 지웠어요」와 이유를 적는다 (결과를 버리고 늘 성공으로 적던 버그)
    #[test]
    fn removal_line_tells_the_truth_when_removal_fails() {
        let p = Path::new("/x/tmp");
        let ok = "지웠어요: 가짜".to_string();
        assert_eq!(removal_line(Ok(()), ok.clone(), p), ok);
        let bad = removal_line(Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)), ok.clone(), p);
        assert!(!bad.contains(&ok), "{bad}");
        assert!(bad.contains("/x/tmp"), "어느 경로인지 적어야 해요: {bad}");
    }

    /// 끝맺기 코드에서 지우기 결과를 버리는 줄(let _ = remove_path_nofollow)이 다시 생기지 않게 지킨다
    #[test]
    fn complete_removal_never_discards_remove_results() {
        let src = include_str!("portable.rs");
        let live = src.split("#[cfg(test)]").next().unwrap();
        assert!(!live.contains("let _ = remove_path_nofollow("), "지우기 결과를 버리면 실패해도 「지웠어요」로 보여요");
    }

    /// 파일 링크·끊어진 링크·일반 폴더도 같은 길로 (링크는 링크만, 가리키는 파일은 그대로, 일반 폴더는 내용째)
    #[cfg(unix)]
    #[test]
    fn remove_path_nofollow_handles_file_links_dangling_links_and_plain_dirs() {
        let d = std::env::temp_dir().join(format!("hz-rmnf2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("plain/in")).unwrap();
        std::fs::write(d.join("plain/in/x.txt"), b"x").unwrap();
        std::fs::write(d.join("real.txt"), b"keep").unwrap();
        std::os::unix::fs::symlink(d.join("real.txt"), d.join("file-link")).unwrap();
        std::os::unix::fs::symlink(d.join("nothing-here"), d.join("dangling")).unwrap();
        remove_path_nofollow(&d.join("file-link")).unwrap();
        remove_path_nofollow(&d.join("dangling")).unwrap();
        remove_path_nofollow(&d.join("plain")).unwrap();
        remove_path_nofollow(&d.join("already-gone")).unwrap();
        assert!(std::fs::symlink_metadata(d.join("file-link")).is_err());
        assert!(std::fs::symlink_metadata(d.join("dangling")).is_err());
        assert!(!d.join("plain").exists());
        assert_eq!(std::fs::read(d.join("real.txt")).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// (윈도우): 정션(mklink /J)은 링크만 지우고 가리키는 폴더 안은 그대로 (심볼릭 링크 시험은 위, 권한이 없으면 건너뜀)
    #[cfg(windows)]
    #[test]
    fn remove_path_nofollow_removes_junction_not_target() {
        let d = std::env::temp_dir().join(format!("hz-rmnf-j-{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("hz-rmnf-j-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), b"keep").unwrap();
        let link = d.join("junction");
        let ok = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&outside).output().map(|o| o.status.success()).unwrap_or(false);
        assert!(ok, "mklink /J 실패");
        remove_path_nofollow(&link).unwrap();
        assert!(std::fs::symlink_metadata(&link).is_err(), "정션이 남았어요");
        assert_eq!(std::fs::read(outside.join("keep.txt")).unwrap(), b"keep", "가리키는 폴더 안이 지워졌어요");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn context_menu_register_and_clean() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reg::set(r"Software\Classes\*\shell\Other\command", "", "x.exe").unwrap();
        // 예전(펼쳐진) 방식 키가 남아 있어도 켤 때·끌 때 같이 정리돼야 함
        reg::set(r"Software\Classes\*\shell\HamsooniZip.Compress\command", "", "old.exe").unwrap();
        reg::set(r"Software\Classes\SystemFileAssociations\.zip\shell\HamsooniZip.ExtractHere\command", "", "old.exe").unwrap();
        // 이전 배치(3Open 등)의 번호 키가 남아 있어도 새 배치로 바뀌어야 함
        reg::set(r"Software\Classes\SystemFileAssociations\.zip\shell\HamsooniZip\shell\3Open\command", "", "old.exe").unwrap();
        let n = enable_context_menu().unwrap();
        assert!(!reg::exists(r"Software\Classes\SystemFileAssociations\.zip\shell\HamsooniZip\shell\3Open"), "옛 번호 키 정리");
        assert_eq!(n, FILE_VERBS.len() + DIR_VERBS.len() + BG_VERBS.len() + ctx_exts().len() * ARCH_VERBS.len());
        assert!(context_menu_enabled());
        assert!(!reg::exists(r"Software\Classes\*\shell\HamsooniZip.Compress"), "예전 키 정리");
        assert!(!reg::exists(r"Software\Classes\SystemFileAssociations\.zip\shell\HamsooniZip.ExtractHere"));
        let top = r"Software\Classes\SystemFileAssociations\.zip\shell\HamsooniZip";
        assert_eq!(reg::get(top, "MUIVerb").as_deref(), Some("햄순이zip"));
        assert_eq!(reg::get(top, "SubCommands").as_deref(), Some(""));
        assert!(reg::get(top, "Icon").is_some());
        let cmd = reg::get(&format!(r"{top}\shell\1ExtractFolder\command"), "").unwrap();
        assert!(cmd.contains("--ctx extract-folder") && cmd.ends_with("\"%1\""), "{cmd}");
        let to = reg::get(&format!(r"{top}\shell\3ExtractTo\command"), "").unwrap();
        assert!(to.contains("--ctx extract-to"), "{to}");
        assert_eq!(reg::get(top, "MultiSelectModel").as_deref(), Some("Player"));
        assert_eq!(reg::get(r"Software\Classes\Directory\shell\HamsooniZip\shell\1Compress", "MultiSelectModel").as_deref(), Some("Player"));
        assert_eq!(reg::get(r"Software\Classes\Directory\shell\HamsooniZip\shell\2QuickZip\command", "").map(|c| c.contains("--ctx quickzip")), Some(true));
        let tidy = reg::get(r"Software\Classes\Directory\shell\HamsooniZip\shell\3TidyFind\command", "").unwrap();
        assert!(tidy.contains("--ctx tidy-find") && tidy.ends_with("\"%1\""), "{tidy}");
        let bg = reg::get(r"Software\Classes\Directory\Background\shell\HamsooniZip\shell\1TidyFind\command", "").unwrap();
        assert!(bg.contains("--ctx tidy-find") && bg.ends_with("\"%V\""), "{bg}");
        assert!(!reg::exists(r"Software\Classes\Drive\shell\HamsooniZip"));
        assert!(!reg::exists(r"Software\Classes\*\shell\HamsooniZip\shell\3TidyFind"));
        assert!(disable_context_menu() >= n);
        assert!(!context_menu_enabled());
        assert!(!reg::exists(r"Software\Classes\SystemFileAssociations"));
        assert!(!reg::exists(r"Software\Classes\Directory\shell"));
        assert!(!reg::exists(r"Software\Classes\Directory\Background"));
        assert!(reg::exists(r"Software\Classes\*\shell\Other"), "남의 메뉴 항목은 그대로");
        // 켜지 않은 채 예전 키만 있을 때도 끄면 지워짐
        reg::set(r"Software\Classes\Directory\shell\HamsooniZip.QuickZip\command", "", "old.exe").unwrap();
        disable_context_menu();
        assert!(!reg::exists(r"Software\Classes\Directory\shell"));
        reg::del_tree(r"Software\Classes\*\shell\Other");
        reg::del_key_if_empty(r"Software\Classes\*\shell");
    }

    #[test]
    fn install_registration_roundtrip() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let exe = Path::new(r"C:\x\hamsooni-zip.exe");
        write_capabilities(exe).unwrap();
        assert_eq!(reg::get(REG_APPS, "HamsooniZip").as_deref(), Some(CAP_KEY));
        assert_eq!(reg::get(&format!(r"{CAP_KEY}\FileAssociations"), ".zip").as_deref(), Some("HamsooniZip.zip"));
        assert!(reg::get(&format!(r"{CAP_KEY}\FileAssociations"), ".iso").is_some());
        assert!(unregister_install());
        assert!(reg::get(REG_APPS, "HamsooniZip").is_none());
        assert!(!reg::exists(r"Software\HamsooniZip"));
        assert!(!reg::exists(&format!(r"Software\Classes\{PROG_ID}")));
        assert!(!reg::exists(&format!(r"Software\Classes\{}", prog_id_for("zip"))));
    }

    #[test]
    fn build_compare() {
        use std::cmp::Ordering::*;
        let b = |v: &str, n: u32| (v.to_string(), n);
        assert_eq!(compare_builds(&b("1.00", 5), &b("1.00", 0)), Greater);
        assert_eq!(compare_builds(&b("1.00", 5), &b("1.00", 5)), Equal);
        assert_eq!(compare_builds(&b("1.00", 900), &b("1.01", 1)), Less);
        assert_eq!(compare_builds(&b("1.10", 1), &b("1.09", 999)), Greater);
        assert_eq!(compare_builds(&b("2.00", 0), &b("1.99", 9)), Greater);
    }

    /// 시험 실행 스위치(HZ_NO_ASSOC 등)가 켜진 셸에서도 비교 결과만 보도록 잠깐 끄고 되돌림
    fn offer_without_test_switches() -> Option<std::cmp::Ordering> {
        const KEYS: [&str; 3] = ["HZ_UI_MOUSE", "HZ_UI_AUDIT", "HZ_NO_ASSOC"];
        let saved: Vec<_> = KEYS.iter().map(|k| (k, std::env::var_os(k))).collect();
        KEYS.iter().for_each(|k| std::env::remove_var(k));
        let r = update_offer();
        for (k, v) in saved {
            if let Some(v) = v {
                std::env::set_var(k, v);
            }
        }
        r
    }

    /// 업데이트 — 옛것으로는 묻지 않으면 안 바꿈, 실패하면 되돌림, 지난 찌꺼기 정리
    #[test]
    fn update_in_place_with_rollback() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("hz-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::env::set_var("HZ_FAKE_LOCALAPPDATA", &root);
        let dir = install_dir().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let dst = dir.join("hamsooni-zip.exe");
        std::fs::write(&dst, b"old exe").unwrap();
        let (v, mine) = my_build();
        reg::set(UNINSTALL_KEY, "DisplayName", "햄순이zip").unwrap();
        reg::set(UNINSTALL_KEY, "DisplayVersion", &v).unwrap();
        reg::set(UNINSTALL_KEY, "InstallLocation", &dir.to_string_lossy()).unwrap();
        // 설치된 것이 더 새것 → 묻지 않으면 거절, 파일 그대로
        reg::set_dword(UNINSTALL_KEY, "HamsooniBuild", mine + 1).unwrap();
        assert_eq!(offer_without_test_switches(), Some(std::cmp::Ordering::Less));
        assert!(update(false).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"old exe");
        // 빌드 번호가 없던 옛 설치 → 새것으로 봄
        reg::del_value(UNINSTALL_KEY, "HamsooniBuild");
        assert_eq!(installed_build().unwrap().1, 0);
        if mine > 0 {
            assert_eq!(offer_without_test_switches(), Some(std::cmp::Ordering::Greater));
        }
        // 실패(복사할 자리 막힘) → 원래 exe 되돌림, 찌꺼기 없음
        std::fs::create_dir_all(dir.join("hamsooni-zip.exe.new").join("막힘")).unwrap();
        assert!(update(true).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"old exe");
        let names = || std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert!(!names().iter().any(|n| n.contains(".old")), "{:?}", names());
        std::fs::remove_dir_all(dir.join("hamsooni-zip.exe.new")).unwrap();
        // 성공 → 같은 자리에 이 exe, 빌드 번호 기록, 예전 파일 없음
        let r = update(false).unwrap();
        assert!(same_path(&r.exe, &dst));
        assert_eq!(std::fs::metadata(&dst).unwrap().len(), std::fs::metadata(std::env::current_exe().unwrap()).unwrap().len());
        assert_eq!(installed_build(), Some(my_build()));
        assert_eq!(offer_without_test_switches(), Some(std::cmp::Ordering::Equal));
        assert!(!names().iter().any(|n| n.contains(".old") || n.ends_with(".new")), "{:?}", names());
        // 지난 업데이트 찌꺼기 정리: 우리 이름 꼴만
        std::fs::write(dir.join("hamsooni-zip.exe.old123"), b"x").unwrap();
        std::fs::write(dir.join("hamsooni-zip.exe.oldx"), b"keep").unwrap();
        std::fs::write(dir.join("메모.txt"), b"keep").unwrap();
        cleanup_update_leftovers();
        let n = names();
        assert!(!n.contains(&"hamsooni-zip.exe.old123".to_string()));
        assert!(n.contains(&"hamsooni-zip.exe.oldx".to_string()) && n.contains(&"메모.txt".to_string()));
        // 기본 위치가 아닌 설치는 손대지 않음
        reg::set(UNINSTALL_KEY, "InstallLocation", &root.join("다른곳").to_string_lossy()).unwrap();
        std::fs::create_dir_all(root.join("다른곳")).unwrap();
        std::fs::write(root.join("다른곳").join("hamsooni-zip.exe"), b"other").unwrap();
        assert!(update(true).is_err());
        assert_eq!(std::fs::read(root.join("다른곳").join("hamsooni-zip.exe")).unwrap(), b"other");
        set_exe_override(None);
        unregister_install();
        reg::del_tree(UNINSTALL_KEY);
        std::env::remove_var("HZ_FAKE_LOCALAPPDATA");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[cfg(not(windows))]
    fn moved_exe_is_noticed_and_registrations_are_rewritten_only_for_what_was_on() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clean_all();
        reg::del_value(RUN_KEY, RUN_VALUE);
        assert!(moved_check().is_none(), "아무것도 안 켰으면 묻지 않음");
        assert_eq!(exe_of_command("\"C:\\a b\\hamsooni-zip.exe\" --open \"%1\"").unwrap(), PathBuf::from("C:\\a b\\hamsooni-zip.exe"));
        assert_eq!(exe_of_command("D:\\x\\hz.exe --open").unwrap(), PathBuf::from("D:\\x\\hz.exe"));
        // 켜 둔 연결·시작이 사라진 옛 위치를 가리킴
        let me = std::env::current_exe().unwrap();
        associate(&["zip"]).unwrap();
        set_startup(true).unwrap();
        assert!(moved_check().is_none(), "지금 exe 를 가리키면 묻지 않음");
        let gone = std::env::temp_dir().join("hz-gone-dir").join("hamsooni-zip.exe");
        reg::set(&format!(r"Software\Classes\{PROG_ID}\shell\open\command"), "", &open_cmd(&gone)).unwrap();
        reg::set(RUN_KEY, RUN_VALUE, &quoted(&gone)).unwrap();
        let m = moved_check().expect("옛 위치를 알아봐야 해요");
        assert!(m.assoc && m.startup && !m.installed_missing);
        assert_eq!(m.old.as_deref(), Some(gone.as_path()));
        // 옛 위치에 파일이 아직 있으면 옮긴 것이 아님
        std::fs::create_dir_all(gone.parent().unwrap()).unwrap();
        std::fs::write(&gone, b"x").unwrap();
        assert!(moved_check().is_none());
        std::fs::remove_dir_all(gone.parent().unwrap()).unwrap();
        // 고치기: 켜 둔 것만 지금 exe 로
        let lines = fix_moved(&m).unwrap();
        assert!(lines.len() == 2, "{lines:?}");
        assert_eq!(exe_of_command(&reg::get(RUN_KEY, RUN_VALUE).unwrap()).unwrap(), me);
        assert_eq!(exe_of_command(&reg::get(&format!(r"Software\Classes\{PROG_ID}\shell\open\command"), "").unwrap()).unwrap(), me);
        assert!(moved_check().is_none());
        assert!(!context_menu_enabled() && existing_shortcuts().is_empty(), "켜지 않았던 것은 새로 켜지지 않음");
        set_startup(false).unwrap();
        unassociate();
        clean_all();
    }

    #[test]
    fn exe_in_downloads_or_temp_is_flagged_but_normal_places_are_not() {
        let p = |s: &str| unstable_location(Path::new(s));
        assert_eq!(p(r"C:\Users\kim\Downloads\hamsooni-zip.exe"), Some(Place::Downloads));
        assert_eq!(p("/home/kim/Downloads/x/hamsooni-zip.exe"), Some(Place::Downloads));
        assert_eq!(p(r"C:\Users\kim\AppData\Local\Temp\Temp1_hz.zip\hamsooni-zip.exe"), Some(Place::Temp));
        assert_eq!(p(r"C:\Users\kim\AppData\Local\Programs\HamsooniZip\hamsooni-zip.exe"), None);
        assert_eq!(p(r"D:\도구\hamsooni-zip.exe"), None);
        assert_eq!(p(r"C:\Users\kim\Downloads"), None, "마지막 이름은 파일 이름이라 폴더로 보지 않음");
    }

    #[test]
    fn startup_toggle() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!startup_enabled());
        set_startup(true).unwrap();
        assert!(startup_enabled());
        set_startup(false).unwrap();
        assert!(!startup_enabled());
    }

    #[test]
    fn test_modes_skip_update_offer() {
        assert!(!skip_update_offer_in_test(false, false, false));
        assert!(skip_update_offer_in_test(true, false, false));
        assert!(skip_update_offer_in_test(false, true, false));
        assert!(skip_update_offer_in_test(false, false, true));
    }
}

#[cfg(test)]
mod open_cmd_tests {
    /// 두 번 눌러 열기는 `--open` 으로 등록 (아이콘에 놓은 파일과 구별)
    #[test]
    fn association_command_marks_double_click() {
        let c = super::open_cmd(std::path::Path::new(r"C:\Program Files\햄순이\hamsooni-zip.exe"));
        assert_eq!(c, "\"C:\\Program Files\\햄순이\\hamsooni-zip.exe\" --open \"%1\"");
    }

    /// 설치된 exe 의 버전 정보에서 ProductVersion 읽기 (레지스트리에 예전 판 기록이 남아도 실제 exe 버전을 보임)
    #[test]
    fn product_version_from_exe_bytes() {
        let mut b = vec![0u8; 3];
        let w = |s: &str| s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        b.extend(w("ProductVersion\0"));
        while !b.len().is_multiple_of(4) {
            b.push(0);
        }
        b.extend(w("1.00\0"));
        assert_eq!(crate::desktop::exe_product_version(&b).as_deref(), Some("1.00"));
        assert_eq!(crate::desktop::exe_product_version(b"no version here"), None);
    }

}
