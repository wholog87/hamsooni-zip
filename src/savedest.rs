//! 저장 위치 즐겨찾기 (설정 「저장 위치」).
//! - 기본값: 원본과 같은 폴더 · 매번 묻기 · 즐겨찾기 폴더 하나. 예전 설정 파일(키 없음)은 매번 묻기를 유지.
//! - 즐겨찾기는 이름 + 폴더 경로. 일반·쉬운 모드는 10개까지 더하고, 상세 모드는 30개까지. 설정 파일·.hzset 에는 경로와 이름만 (통신 없음). 10개를 넘는 항목은 일반·쉬운 모드에서도 지우지 않고 보여 준다.
//! - 저장하기 전에 폴더를 늘 확인한다: 없거나(지워짐·옮겨짐·USB/네트워크 드라이브 빠짐) 쓸 수 없으면
//!   다른 곳에 몰래 저장하지 않고 묻는다(앱의 「저장 위치를 찾을 수 없어요」 창).
use std::path::{Component, Path, PathBuf};

/// 즐겨찾기 절대 상한 (상세 모드, 파싱·가져오기)
pub const MAX: usize = 30;
/// 일반·쉬운 모드에서 새로 더할 수 있는 개수 (이미 있는 초과분은 그대로 둠)
pub const MAX_BASIC: usize = 10;

pub fn add_limit(expert: bool) -> usize {
    if expert { MAX } else { MAX_BASIC }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    pub path: PathBuf,
}

/// 저장 위치 기본값
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Default_ {
    /// 매번 저장 창으로 묻기
    #[default]
    Ask,
    /// 원본과 같은 폴더
    Source,
    /// 즐겨찾기 폴더 (경로로 기억 — 순서를 바꿔도 그대로)
    Folder(PathBuf),
}
pub use Default_ as SaveDefault;

impl Default_ {
    /// 설정 파일 값: ask | source | folder:<경로>
    pub fn key(&self) -> String {
        match self {
            Default_::Ask => "ask".into(),
            Default_::Source => "source".into(),
            Default_::Folder(p) => format!("folder:{}", p.display()),
        }
    }
    pub fn from_key(v: &str) -> Option<Default_> {
        match v {
            "ask" => Some(Default_::Ask),
            "source" => Some(Default_::Source),
            _ => v.strip_prefix("folder:").filter(|p| !p.trim().is_empty()).map(|p| Default_::Folder(PathBuf::from(p))),
        }
    }
}

/// 즐겨찾기 한 줄: 「경로|이름」 (윈도우 경로에는 | 가 들어갈 수 없음)
pub fn encode(f: &Folder) -> String {
    format!("{}|{}", f.path.display(), clean_name(&f.name))
}

pub fn decode(v: &str) -> Option<Folder> {
    let (p, n) = v.split_once('|').unwrap_or((v, ""));
    let p = p.trim();
    if p.is_empty() {
        return None;
    }
    let path = PathBuf::from(p);
    let name = clean_name(n);
    Some(Folder { name: if name.is_empty() { default_name(&path) } else { name }, path })
}

/// 이름: 줄바꿈·숨은 글자 빼고 앞뒤 공백 없이, 40글자까지
pub fn clean_name(n: &str) -> String {
    crate::hzset::clean_text(n).trim().chars().take(40).collect()
}

/// 새 즐겨찾기의 처음 이름 = 폴더 이름 (드라이브 뿌리면 경로)
pub fn default_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| p.display().to_string())
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().trim_end_matches(['\\', '/']).eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
    } else {
        a == b
    }
}

/// 추가 결과
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddErr {
    Full,
    Duplicate,
    /// 시스템 폴더·드라이브 뿌리처럼 저장하면 안 되는 위치
    Protected,
}

/// 즐겨찾기 더하기 (같은 폴더는 한 번만, MAX 개까지 — 화면의 모드 상한은 add_limit)
pub fn add(list: &mut Vec<Folder>, path: PathBuf) -> Result<usize, AddErr> {
    if is_protected(&path) {
        return Err(AddErr::Protected);
    }
    if list.iter().any(|f| same_path(&f.path, &path)) {
        return Err(AddErr::Duplicate);
    }
    if list.len() >= MAX {
        return Err(AddErr::Full);
    }
    list.push(Folder { name: default_name(&path), path });
    Ok(list.len() - 1)
}

/// 즐겨찾기 지우기: 기본값이 그 폴더였으면 「매번 묻기」로
pub fn remove(list: &mut Vec<Folder>, def: &mut Default_, i: usize) {
    if i >= list.len() {
        return;
    }
    let f = list.remove(i);
    if matches!(def, Default_::Folder(p) if same_path(p, &f.path)) {
        *def = Default_::Ask;
    }
}

/// 위치 바꾸기 (기본값이 그 폴더였으면 기본값도 새 위치로)
pub fn relocate(list: &mut [Folder], def: &mut Default_, i: usize, to: PathBuf) -> Result<(), AddErr> {
    if is_protected(&to) {
        return Err(AddErr::Protected);
    }
    if list.iter().enumerate().any(|(j, f)| j != i && same_path(&f.path, &to)) {
        return Err(AddErr::Duplicate);
    }
    let Some(f) = list.get_mut(i) else { return Ok(()) };
    if matches!(def, Default_::Folder(p) if same_path(p, &f.path)) {
        *def = Default_::Folder(to.clone());
    }
    f.path = to;
    Ok(())
}

/// 기본값이 가리키는 즐겨찾기가 목록에 없으면 「매번 묻기」 (손으로 고친 설정 파일 등)
pub fn fix_default(list: &[Folder], def: &mut Default_) {
    if let Default_::Folder(p) = def {
        if !list.iter().any(|f| same_path(&f.path, p)) {
            *def = Default_::Ask;
        }
    }
}

/// 이 경로의 즐겨찾기 이름
pub fn name_of<'a>(list: &'a [Folder], p: &Path) -> Option<&'a str> {
    list.iter().find(|f| same_path(&f.path, p)).map(|f| f.name.as_str())
}

/// 폴더 문제
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// 없음 (지워짐·옮겨짐·드라이브가 빠짐) 또는 폴더가 아닌 파일
    Missing,
    /// 있지만 쓸 수 없음 (권한·읽기 전용 매체)
    NotWritable,
    /// 시스템 폴더·드라이브 뿌리처럼 저장하면 안 되는 위치
    Protected,
}

/// 저장하기 직전 확인: 폴더가 있고 실제로 파일을 만들 수 있는지 (잠깐 만들었다 지움)
pub fn check(dir: &Path) -> Result<(), Problem> {
    if is_protected(dir) {
        return Err(Problem::Protected);
    }
    if !dir.is_dir() {
        return Err(Problem::Missing);
    }
    let probe = dir.join(format!(".hamsooni-write-test-{}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(_) => Err(Problem::NotWritable),
    }
}

fn lexical_normalize(p: &Path) -> PathBuf {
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

fn fold_win(s: &str) -> String {
    let t = s.replace('/', "\\");
    let t = t.strip_prefix(r"\\?\").or_else(|| t.strip_prefix(r"//?/")).unwrap_or(&t);
    t.trim_end_matches('\\').to_ascii_lowercase()
}

fn is_drive_root_text(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn windows_drive_rest(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        Some(s.get(2..).unwrap_or("").trim_start_matches('\\'))
    } else {
        None
    }
}

fn under_windows_system(s: &str) -> bool {
    let Some(rest) = windows_drive_rest(s) else { return false };
    const BAD: &[&str] = &[
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "$recycle.bin",
        "system volume information",
        "recovery",
        "boot",
    ];
    BAD.iter().any(|b| rest == *b || rest.starts_with(&format!("{b}\\")))
}

fn unc_share_root(s: &str) -> bool {
    if !s.starts_with(r"\\") || s.starts_with(r"\\.\") || s.starts_with(r"\??\") {
        return false;
    }
    let rest = s.trim_start_matches('\\');
    rest.split('\\').filter(|p| !p.is_empty()).count() <= 2
}

fn unix_system(path: &Path) -> bool {
    if path == Path::new("/") {
        return true;
    }
    const ROOTS: &[&str] = &["/etc", "/usr", "/bin", "/sbin", "/boot", "/dev", "/proc", "/sys", "/root", "/lib", "/lib64", "/var"];
    ROOTS.iter().any(|r| path == Path::new(r) || path.starts_with(r))
}

fn protected_lex(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return true;
    }
    let raw = path.to_string_lossy();
    if raw.contains('\0') {
        return true;
    }
    let s = fold_win(&raw);
    if s.starts_with(r"\\.\") || s.starts_with(r"\??\") || s.starts_with("//./") {
        return true;
    }
    if crate::pathsafe::is_reserved(&raw) {
        return true;
    }
    if let Some(name) = path.file_name() {
        if crate::pathsafe::is_reserved(&name.to_string_lossy()) {
            return true;
        }
    }
    if is_drive_root_text(&s) {
        return true;
    }
    if under_windows_system(&s) {
        return true;
    }
    if unc_share_root(&s) {
        return true;
    }
    unix_system(&lexical_normalize(path))
}

fn env_system_dir(path: &Path) -> bool {
    const VARS: &[&str] = &["SystemRoot", "windir", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData"];
    VARS.iter().filter_map(|k| std::env::var_os(k).map(PathBuf::from)).any(|base| {
        let b = lexical_normalize(&base);
        same_path(path, &b) || path.starts_with(&b) || lexical_normalize(path).starts_with(&b)
    })
}

/// 시스템 폴더·드라이브 뿌리처럼 저장·예약 위치로 쓰면 안 되는 경로인가.
/// 바로 아래의 일반 하위 폴더(예: `C:\보관`, `\\서버\공유\백업`)는 허용한다.
pub fn is_protected(path: &Path) -> bool {
    let lex = lexical_normalize(path);
    if protected_lex(path) || protected_lex(&lex) || env_system_dir(&lex) || env_system_dir(path) {
        return true;
    }
    if path.exists() {
        if let Ok(real) = std::fs::canonicalize(path) {
            if protected_lex(&real) || env_system_dir(&real) {
                return true;
            }
        }
    }
    false
}

/// 「같은 자리에 다시 만들기」를 보여 줄지: 없는 폴더이고, 바로 위 폴더가 있어서 만들 수 있을 때만
/// (드라이브가 빠진 경우는 위 폴더도 없어서 보이지 않음 — 엉뚱한 곳에 만들지 않게)
pub fn can_recreate(dir: &Path) -> bool {
    !dir.exists() && dir.parent().is_some_and(|p| !p.as_os_str().is_empty() && p.is_dir())
}

/// 같은 자리에 다시 만들기 (바로 위 폴더가 있을 때만, 한 단계만)
pub fn recreate(dir: &Path) -> std::io::Result<()> {
    if !can_recreate(dir) {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "parent folder missing"));
    }
    std::fs::create_dir(dir)
}


/// 예약 칸에 고른 폴더를 넣고, 한도에 여유가 있으면 즐겨찾기에도 넣는다.
/// 즐겨찾기가 바뀌었으면 true. `add_bookmark` 가 false(잠금 등)이면 칸에만 넣는다.
pub fn use_in_schedule(bookmarks: &mut Vec<Folder>, slot: &mut PathBuf, path: PathBuf, expert: bool, add_bookmark: bool) -> bool {
    *slot = path.clone();
    if !add_bookmark {
        return false;
    }
    if bookmarks.iter().any(|f| same_path(&f.path, &path)) {
        return false;
    }
    if bookmarks.len() >= add_limit(expert) {
        return false;
    }
    add(bookmarks, path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hz-savedest-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn keys_and_lines_round_trip() {
        for d in [Default_::Ask, Default_::Source, Default_::Folder(PathBuf::from(r"D:\회사\보관 함"))] {
            assert_eq!(Default_::from_key(&d.key()), Some(d));
        }
        assert_eq!(Default_::from_key("folder:"), None);
        assert_eq!(Default_::from_key("nope"), None);
        let f = Folder { name: "회사 | 보관".into(), path: PathBuf::from(r"\\nas\share\압축") };
        assert_eq!(decode(&encode(&f)), Some(f));
        assert_eq!(decode(if cfg!(windows) { "C:\\보관\\x" } else { "/보관/x" }).unwrap().name, "x");
        assert_eq!(decode(" | 이름"), None);
        assert_eq!(clean_name("a\u{202e}b\nc"), "abc");
    }

    #[test]
    fn add_remove_relocate_cap_and_default() {
        assert_eq!(add_limit(false), MAX_BASIC);
        assert_eq!(add_limit(true), MAX);
        let mut l = vec![];
        for i in 0..MAX {
            assert_eq!(add(&mut l, PathBuf::from(format!("/d/{i}"))), Ok(i));
        }
        assert_eq!(add(&mut l, PathBuf::from("/d/x")), Err(AddErr::Full));
        assert!(l.len() > MAX_BASIC, "파싱 상한은 30, 일반 모드 추가 상한은 10");
        assert_eq!(add(&mut l, PathBuf::from("/d/3")), Err(AddErr::Duplicate));
        let mut def = Default_::Folder(PathBuf::from("/d/3"));
        relocate(&mut l, &mut def, 3, PathBuf::from("/e/3")).unwrap();
        assert_eq!(def, Default_::Folder(PathBuf::from("/e/3")));
        assert_eq!(relocate(&mut l, &mut def, 3, PathBuf::from("/d/4")), Err(AddErr::Duplicate));
        remove(&mut l, &mut def, 3);
        assert_eq!(def, Default_::Ask, "지운 폴더가 기본값이면 매번 묻기로");
        assert_eq!(l.len(), MAX - 1);
        let mut d2 = Default_::Folder(PathBuf::from("/없음"));
        fix_default(&l, &mut d2);
        assert_eq!(d2, Default_::Ask);
    }

    #[test]
    fn check_missing_unwritable_and_recreate() {
        let b = tmp("chk");
        assert_eq!(check(&b), Ok(()));
        let gone = b.join("지워진 폴더");
        assert_eq!(check(&gone), Err(Problem::Missing));
        assert!(can_recreate(&gone));
        // 드라이브가 빠진 것처럼 위 폴더도 없으면 다시 만들지 않음
        let deep = b.join("없는 위").join("폴더");
        assert!(!can_recreate(&deep));
        assert!(recreate(&deep).is_err());
        assert!(!deep.exists() && !b.join("없는 위").exists());
        recreate(&gone).unwrap();
        assert_eq!(check(&gone), Ok(()));
        // 파일은 폴더가 아님
        let file = b.join("파일.txt");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(check(&file), Err(Problem::Missing));
        assert!(!can_recreate(&file));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ro = b.join("읽기 전용");
            std::fs::create_dir(&ro).unwrap();
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
            // root 로 돌리면 권한을 무시하므로 그때는 건너뜀
            let probe = ro.join("p");
            if std::fs::write(&probe, "x").is_err() {
                assert_eq!(check(&ro), Err(Problem::NotWritable));
            } else {
                let _ = std::fs::remove_file(&probe);
            }
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn use_in_schedule_empty_bookmarks_adds_and_uses() {
        let b = tmp("use-empty");
        let folder = b.join("가족 사진");
        std::fs::create_dir(&folder).unwrap();
        let mut bookmarks = Vec::new();
        let mut slot = PathBuf::new();
        assert!(use_in_schedule(&mut bookmarks, &mut slot, folder.clone(), false, true));
        assert_eq!(slot, folder);
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].path, folder);
        assert_eq!(bookmarks[0].name, "가족 사진");
        // 같은 폴더를 다시 고르면 즐겨찾기는 그대로
        assert!(!use_in_schedule(&mut bookmarks, &mut slot, folder.clone(), false, true));
        assert_eq!(bookmarks.len(), 1);
        // 잠겨 있으면 칸에만 넣고 즐겨찾기는 안 늘림
        let other = b.join("문서");
        std::fs::create_dir(&other).unwrap();
        assert!(!use_in_schedule(&mut bookmarks, &mut slot, other.clone(), false, false));
        assert_eq!(slot, other);
        assert_eq!(bookmarks.len(), 1);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn use_in_schedule_keeps_deleted_folder_path_and_respects_limit() {
        let b = tmp("use-gone");
        let gone = b.join("지워진 폴더");
        // 폴더를 만들지 않음 — 없는 경로도 칸에 넣을 수 있어야 함
        let mut bookmarks = Vec::new();
        let mut slot = PathBuf::new();
        assert!(use_in_schedule(&mut bookmarks, &mut slot, gone.clone(), false, true));
        assert_eq!(slot, gone);
        assert_eq!(bookmarks.len(), 1);
        assert!(!gone.exists());
        // 일반 모드 한도(10)에 차 있으면 칸에만 넣음
        let mut full = Vec::new();
        for i in 0..MAX_BASIC {
            full.push(Folder { name: format!("f{i}"), path: b.join(format!("f{i}")) });
        }
        let extra = b.join("하나 더");
        let mut slot = PathBuf::new();
        assert!(!use_in_schedule(&mut full, &mut slot, extra.clone(), false, true));
        assert_eq!(slot, extra);
        assert_eq!(full.len(), MAX_BASIC);
        let _ = std::fs::remove_dir_all(&b);
    }

}
