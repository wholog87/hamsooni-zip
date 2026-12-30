//! 연결 프로그램으로 열기. 윈도우 기본 앱은 바꾸지 않고, 이 프로그램만 기억한다. 통신 없음.
use std::path::{Path, PathBuf};
use crate::t;

/// 파일 이름에서 확장자 (점 없이, 소문자). 없으면 빈 문자열.
pub fn ext_of(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// 형식별 연결 (이 프로그램 설정에만 저장).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Override {
    pub ext: String,
    pub app: PathBuf,
}

impl Override {
    pub fn encode(self: &Override) -> String {
        format!("{}|{}", self.ext, self.app.display())
    }
    pub fn decode(s: &str) -> Option<Override> {
        let (ext, app) = s.split_once('|')?;
        let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
        if ext.is_empty() || app.is_empty() || ext.chars().any(|c| !c.is_ascii_alphanumeric()) {
            return None;
        }
        let app = PathBuf::from(app);
        if !path_is_safe(&app) {
            return None;
        }
        Some(Override { ext, app })
    }
}

pub fn lookup<'a>(list: &'a [Override], ext: &str) -> Option<&'a Path> {
    let e = ext.trim_start_matches('.').to_ascii_lowercase();
    list.iter().find(|o| o.ext == e).map(|o| o.app.as_path())
}

pub fn set(list: &mut Vec<Override>, ext: &str, app: PathBuf) {
    let e = ext.trim_start_matches('.').to_ascii_lowercase();
    if e.is_empty() || !path_is_safe(&app) {
        return;
    }
    if let Some(o) = list.iter_mut().find(|o| o.ext == e) {
        o.app = app;
    } else {
        list.push(Override { ext: e, app });
    }
}

pub fn reset(list: &mut Vec<Override>, ext: Option<&str>) {
    if let Some(e) = ext {
        let e = e.trim_start_matches('.').to_ascii_lowercase();
        list.retain(|o| o.ext != e);
    } else {
        list.clear();
    }
}

/// 여러 파일에 쓸 프로그램. 형식별 지정이 모두 같고, 없으면 마지막에 고른 프로그램.
pub fn pick_app<'a>(list: &'a [Override], last: &'a Path, files: &[PathBuf]) -> Option<&'a Path> {
    if files.is_empty() {
        return None;
    }
    let apps: Vec<Option<&Path>> = files.iter().map(|f| lookup(list, &ext_of(&f.to_string_lossy()))).collect();
    if apps.iter().all(|a| a.is_some()) {
        let first = apps[0];
        if apps.iter().all(|a| *a == first) {
            return first;
        }
    }
    if !last.as_os_str().is_empty() {
        return Some(last);
    }
    None
}

/// 고른 프로그램으로 파일을 연다. 연결을 등록하거나 바꾸지 않음.
/// 연결 프로그램 경로가 쓸 만한지 (`..`·장치 경로·예약 이름은 거절). 일반 프로그램은 허용.
pub fn path_is_safe(app: &Path) -> bool {
    use std::path::Component;
    if app.as_os_str().is_empty() {
        return false;
    }
    let raw = app.to_string_lossy();
    if raw.contains('\0') {
        return false;
    }
    let s = raw.replace('/', "\\").to_ascii_lowercase();
    if s.starts_with(r"\\.\") || s.starts_with(r"\??\") || s.starts_with("//./") {
        return false;
    }
    if crate::pathsafe::is_reserved(&raw) {
        return false;
    }
    if let Some(name) = app.file_name() {
        if crate::pathsafe::is_reserved(&name.to_string_lossy()) {
            return false;
        }
    }
    let unified = PathBuf::from(raw.replace('\\', "/"));
    for c in unified.components() {
        if matches!(c, Component::ParentDir) {
            return false;
        }
    }
    true
}

pub fn command(app: &Path, files: &[PathBuf]) -> Option<std::process::Command> {
    if !path_is_safe(app) || files.is_empty() {
        return None;
    }
    let mut c = std::process::Command::new(app);
    for f in files {
        c.arg(crate::platform::external_path(f));
    }
    Some(c)
}

pub fn launch(app: &Path, files: &[PathBuf]) -> Result<(), String> {
    match command(app, files) {
        Some(mut c) => c.spawn().map(|_| ()).map_err(|e| e.to_string()),
        None => Err(t!("열 프로그램이나 파일이 없어요").into()),
    }
}

/// 윈도우 「연결 프로그램 선택」 창. 「항상 이 앱 사용」은 숨겨 기본 앱을 바꾸지 않음.
#[cfg(windows)]
pub fn windows_dialog(file: &Path) -> Result<(), String> {
    dialog_inner(file)
}

#[cfg(windows)]
fn dialog_inner(file: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    #[repr(C)]
    struct OpenAsInfo {
        file: *const u16,
        class: *const u16,
        flags: u32,
    }
    const OAIF_EXEC: u32 = 0x4;
    const OAIF_HIDE_REGISTRATION: u32 = 0x20;
    #[link(name = "shell32")]
    extern "system" {
        fn SHOpenWithDialog(hwnd: *mut core::ffi::c_void, info: *const OpenAsInfo) -> i32;
    }
    let real = crate::platform::external_path(file);
    let wide: Vec<u16> = real.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let info = OpenAsInfo { file: wide.as_ptr(), class: std::ptr::null(), flags: OAIF_EXEC | OAIF_HIDE_REGISTRATION };
    let hr = unsafe { SHOpenWithDialog(std::ptr::null_mut(), &info) };
    if hr >= 0 {
        Ok(())
    } else {
        Err(t!("연결 프로그램 창을 열지 못했어요").into())
    }
}

/// 음악 파일 확장자 (영상은 넣지 않음).
pub fn is_music(name: &str) -> bool {
    const MUSIC: [&str; 14] = ["mp3", "flac", "wav", "m4a", "aac", "ogg", "oga", "opus", "wma", "aiff", "aif", "alac", "mid", "midi"];
    // 단추 상태 확인에서 줄마다 불리므로 소문자 사본을 만들지 않음 ([`ext_of`] 와 같은 규칙)
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match leaf.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => MUSIC.iter().any(|m| ext.eq_ignore_ascii_case(m)),
        _ => false,
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// 이 PC의 음악 앱. 윈도우 기본 연결은 읽기만 하고 바꾸지 않음.
pub fn music_app() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(p) = windows_music_app() {
            return Some(p);
        }
    }
    for name in ["mpv", "vlc", "rhythmbox", "audacious", "clementine", "strawberry", "totem"] {
        if let Some(p) = find_in_path(name) {
            return Some(p);
        }
        #[cfg(windows)]
        {
            let exe = format!("{name}.exe");
            if let Some(p) = find_in_path(&exe) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(windows)]
fn windows_music_app() -> Option<PathBuf> {
    for root in [std::env::var_os("ProgramFiles"), std::env::var_os("ProgramFiles(x86)"), std::env::var_os("ProgramW6432")]
        .into_iter()
        .flatten()
    {
        let p = PathBuf::from(root).join("Windows Media Player").join("wmplayer.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    assoc_executable(".mp3")
}

/// 해당 확장자의 기본 실행 파일만 조회한다. 연결을 쓰거나 바꾸지 않음.
#[cfg(windows)]
fn assoc_executable(ext: &str) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    const ASSOCSTR_EXECUTABLE: u32 = 2;
    #[link(name = "shlwapi")]
    extern "system" {
        fn AssocQueryStringW(flags: u32, kind: u32, assoc: *const u16, extra: *const u16, out: *mut u16, out_len: *mut u32) -> i32;
    }
    let assoc: Vec<u16> = std::ffi::OsStr::new(ext).encode_wide().chain(std::iter::once(0)).collect();
    let mut n = 0u32;
    let _hr = unsafe { AssocQueryStringW(0, ASSOCSTR_EXECUTABLE, assoc.as_ptr(), std::ptr::null(), std::ptr::null_mut(), &mut n) };
    // S_FALSE (1) = 크기만 알려 줌, S_OK = 0
    if n == 0 {
        return None;
    }
    let mut buf = vec![0u16; n as usize];
    let hr = unsafe { AssocQueryStringW(0, ASSOCSTR_EXECUTABLE, assoc.as_ptr(), std::ptr::null(), buf.as_mut_ptr(), &mut n) };
    if hr < 0 {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..n.saturating_sub(1) as usize]);
    let p = PathBuf::from(s.trim_end_matches('\0'));
    if p.as_os_str().is_empty() { None } else { Some(p) }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn ext_and_override_round_trip() {
        assert_eq!(ext_of("노래.MP3"), "mp3");
        assert_eq!(ext_of("a/b/c.JPEG"), "jpeg");
        assert_eq!(ext_of("README"), "");
        assert_eq!(ext_of(".gitignore"), "");
        let mut list = vec![];
        set(&mut list, "mp3", PathBuf::from(r"C:\Apps\player.exe"));
        set(&mut list, ".MP3", PathBuf::from(r"C:\Apps\other.exe"));
        assert_eq!(lookup(&list, "mp3").unwrap(), Path::new(r"C:\Apps\other.exe"));
        let s = list[0].encode();
        assert_eq!(Override::decode(&s).unwrap(), list[0]);
        assert!(Override::decode("bad").is_none());
        reset(&mut list, Some("mp3"));
        assert!(list.is_empty());
    }

    #[test]
    fn pick_app_uses_same_override_or_last() {
        let mut list = vec![];
        set(&mut list, "png", PathBuf::from("img.exe"));
        set(&mut list, "jpg", PathBuf::from("img.exe"));
        set(&mut list, "mp3", PathBuf::from("music.exe"));
        let last = PathBuf::from("last.exe");
        let same = [PathBuf::from("a.png"), PathBuf::from("b.jpg")];
        assert_eq!(pick_app(&list, &last, &same), Some(Path::new("img.exe")));
        let mixed = [PathBuf::from("a.png"), PathBuf::from("b.mp3")];
        assert_eq!(pick_app(&list, &last, &mixed), Some(Path::new("last.exe")));
        let none: [PathBuf; 0] = [];
        assert!(pick_app(&list, &last, &none).is_none());
        let unknown = [PathBuf::from("x.txt")];
        assert_eq!(pick_app(&list, &last, &unknown), Some(Path::new("last.exe")));
        assert!(pick_app(&list, Path::new(""), &unknown).is_none());
    }

    #[test]
    fn command_does_not_register_anything() {
        let app = PathBuf::from("player.exe");
        let files = [PathBuf::from("a.mp3"), PathBuf::from("b.mp3")];
        let c = command(&app, &files).unwrap();
        let args: Vec<_> = std::iter::once(c.get_program()).chain(c.get_args()).collect();
        assert_eq!(args, ["player.exe", "a.mp3", "b.mp3"]);
        assert!(command(Path::new(""), &files).is_none());
    }

    #[test]
    fn music_exts_exclude_video() {
        assert!(is_music("노래.MP3"));
        assert!(is_music(r"a\b\c.Flac"));
        assert!(is_music("clip.m4a"));
        assert!(!is_music("clip.mp4"));
        assert!(!is_music("movie.mkv"));
        assert!(!is_music("photo.jpg"));
        assert!(!is_music("README"));
        // 소문자 사본 없이 봐도 확장자 규칙은 그대로
        assert!(!is_music(".mp3"));
        assert!(!is_music("song."));
        assert!(is_music("dir.v2/x.MiDi"));
        assert!(!is_music("music.mp3/readme"));
        for n in ["a.MP3", "b.wav", "c.Ogg", "d.txt", "e", ".flac", "f.ｍｐ3"] {
            assert_eq!(is_music(n), matches!(ext_of(n).as_str(), "mp3" | "flac" | "wav" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wma" | "aiff" | "aif" | "alac" | "mid" | "midi"), "{n}");
        }
    }
}
