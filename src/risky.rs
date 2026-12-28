//! 풀기 전에 '열면 위험할 수 있는 파일' 알려 주기 — 이름만 본다 (내용은 읽지 않음).
//!

//! - 실행 파일·스크립트·바로 가기 개수
//! - 따로 경고: 확장자 겹치기(보고서.pdf.exe), 이름 속 긴 빈칸, 보이지 않는 글자·글자 방향 바꾸는 글자
//!

//! 막지는 않는다. 알려 주기만 한다 (풀기는 그대로 된다).
use crate::model::EntryInfo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiskKind {
    /// .exe .msi .scr …
    Exec,
    /// .bat .cmd .ps1 .vbs .js …
    Script,
    /// .lnk .url …
    Shortcut,
    /// 보고서.pdf.exe 처럼 문서인 척하는 이름
    DoubleExt,
    /// 이름 안에 빈칸이 길게 이어짐 (진짜 확장자를 화면 밖으로 밀어냄)
    Spaces,
    /// 보이지 않는 글자·글자 방향을 바꾸는 글자 (U+202E 등)
    Invisible,
    /// 크랙·키젠·정품 인증처럼 보이는 이름
    Lure,
}

impl RiskKind {
    /// CLI·진단에 쓰는 짧은 이름 (번역 안 함)
    pub fn tag(self) -> &'static str {
        match self {
            RiskKind::Exec => "exec",
            RiskKind::Script => "script",
            RiskKind::Shortcut => "shortcut",
            RiskKind::DoubleExt => "double_ext",
            RiskKind::Spaces => "spaces",
            RiskKind::Invisible => "invisible",
            RiskKind::Lure => "lure",
        }
    }
}

const EXEC: &[&str] = &["exe", "com", "scr", "pif", "msi", "msp", "mst", "cpl", "jar", "appx", "appxbundle", "msix", "msixbundle", "application", "gadget", "dll", "sys", "chm"];
const SCRIPT: &[&str] = &["bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "wsc", "hta", "reg", "msc", "sct", "inf", "docm", "xlsm", "pptm", "dotm", "xltm", "potm"];
const SHORTCUT: &[&str] = &["lnk", "url", "scf", "website", "appref-ms", "settingcontent-ms", "library-ms", "search-ms", "desktop"];
/// 겹친 확장자 앞쪽이 이것이면 '문서인 척'으로 본다
const LOOKS_SAFE: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "hwp", "hwpx", "txt", "rtf", "csv", "odt", "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "mp3", "wav", "mp4", "avi", "mkv", "mov", "wmv", "zip", "rar", "7z", "html", "htm",
];
/// 이만큼 이상 빈칸이 이어지면 경고
pub const SPACE_RUN: usize = 4;

/// 바로 열기 금지와 풀기 전 경고가 같은 확장자 목록을 쓴다.
pub fn is_runnable_name(name: &str) -> bool {
    let clean: String = name.chars().filter(|c| !is_invisible(*c)).collect();
    ext_of(&clean).is_some_and(|e| EXEC.contains(&e.as_str()) || SCRIPT.contains(&e.as_str()) || SHORTCUT.contains(&e.as_str()))
}

fn looks_like_lure(s: &str) -> bool {
    const WORDS: &[&str] = &[
        "crack", "keygen", "keygens", "warez", "nulled", "serialkey", "serial-key", "serial_key",
        "크랙", "키젠", "키겐", "정품", "활성화",
    ];
    if s.is_ascii() {
        // 열 때마다 항목 전체를 보므로 ASCII 이름은 소문자 사본을 만들지 않고 찾는다 (한글 낱말은 ASCII 이름에 있을 수 없음)
        let b = s.as_bytes();
        return WORDS.iter().filter(|w| w.is_ascii()).any(|w| b.windows(w.len()).any(|win| win.eq_ignore_ascii_case(w.as_bytes())));
    }
    let low = s.to_lowercase();
    WORDS.iter().any(|w| low.contains(w))
}

/// 보이지 않거나 글자 방향을 바꾸는 글자 (이모지에 쓰는 ZWJ·ZWNJ 는 흔해서 뺌 — 확실하지 않으면 말하지 않기)
pub fn is_invisible(c: char) -> bool {
    matches!(c as u32,
        0x00..=0x1F | 0x7F | 0x00AD | 0x061C | 0x180E | 0x200B | 0x200E | 0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x2069 | 0xFEFF)
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\u{00A0}' || c == '\u{3000}' || ('\u{2000}'..='\u{200A}').contains(&c)
}

fn ext_of(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some(ext.trim_end_matches(|c: char| is_space(c) || c == '.').to_ascii_lowercase())
}

/// 이름(마지막 조각) 하나를 본다
pub fn check_name(name: &str) -> Vec<RiskKind> {
    let mut v = Vec::new();
    let clean: std::borrow::Cow<'_, str> = if name.chars().any(is_invisible) { name.chars().filter(|c| !is_invisible(*c)).collect::<String>().into() } else { name.into() };
    let ext = ext_of(&clean);
    let class = ext.as_deref().and_then(|e| {
        if EXEC.contains(&e) {
            Some(RiskKind::Exec)
        } else if SCRIPT.contains(&e) {
            Some(RiskKind::Script)
        } else if SHORTCUT.contains(&e) {
            Some(RiskKind::Shortcut)
        } else {
            None
        }
    });
    if let Some(k) = class {
        v.push(k);
        // 보고서.pdf.exe · 사진.jpg .scr
        if let Some((stem, _)) = clean.rsplit_once('.') {
            let stem = stem.trim_end_matches(is_space);
            if let Some(prev) = ext_of(stem) {
                if LOOKS_SAFE.contains(&prev.as_str()) {
                    v.push(RiskKind::DoubleExt);
                }
            }
        }
    }
    let mut run = 0usize;
    let mut long = false;
    for c in name.chars() {
        if is_space(c) {
            run += 1;
            long |= run >= SPACE_RUN;
        } else {
            run = 0;
        }
    }
    if long {
        v.push(RiskKind::Spaces);
    }
    if name.chars().any(is_invisible) {
        v.push(RiskKind::Invisible);
    }
    if looks_like_lure(name) {
        v.push(RiskKind::Lure);
    }
    v
}

/// 화면·CLI 에 보여 줄 이름: 보이지 않는 글자는 [U+202E], 긴 빈칸은 [U+0020×N] 으로 드러낸다 (어느 글꼴에도 있는 글자만 씀)
pub fn reveal(name: &str) -> String {
    let mut out = String::new();
    let mut spaces = 0usize;
    let flush = |out: &mut String, n: &mut usize| {
        if *n >= SPACE_RUN {
            out.push_str(&format!("[U+0020×{n}]"));
        } else {
            out.extend(std::iter::repeat_n(' ', *n));
        }
        *n = 0;
    };
    for c in name.chars() {
        if is_space(c) {
            spaces += 1;
            continue;
        }
        flush(&mut out, &mut spaces);
        if is_invisible(c) {
            out.push_str(&format!("[U+{:04X}]", c as u32));
        } else {
            out.push(c);
        }
    }
    flush(&mut out, &mut spaces);
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RiskReport {
    pub exec: usize,
    pub script: usize,
    pub shortcut: usize,
    pub double_ext: usize,
    pub spaces: usize,
    pub invisible: usize,
    pub lure: usize,
    /// (압축 안 경로, 해당하는 것) — 경로 순서 그대로
    pub items: Vec<(String, Vec<RiskKind>)>,
}

impl RiskReport {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// 실행할 수 있는 것 (실행 파일+스크립트+바로 가기)
    pub fn runnable(&self) -> usize {
        self.exec + self.script + self.shortcut
    }
    /// 이름이 속이려는 것 같은 것 (겹친 확장자·긴 빈칸·보이지 않는 글자·크랙 위장)
    pub fn tricky(&self) -> usize {
        self.items.iter().filter(|(_, k)| k.iter().any(|k| matches!(k, RiskKind::DoubleExt | RiskKind::Spaces | RiskKind::Invisible | RiskKind::Lure))).count()
    }
    /// CLI 한 줄 (쉬운 영어 키=값, 0 이면 빠짐 없이 모두 적음)
    pub fn cli_line(&self) -> String {
        format!("warn_risky exec={} script={} shortcut={} double_ext={} spaces={} invisible={} lure={}", self.exec, self.script, self.shortcut, self.double_ext, self.spaces, self.invisible, self.lure)
    }
}

/// 파일 이름만 본다 (폴더 이름의 보이지 않는 글자도 경고 — 경로 어디에 있어도 화면을 속일 수 있음)
pub fn scan(entries: &[EntryInfo]) -> RiskReport {
    scan_ex("", entries)
}

/// 압축 파일 이름과 안쪽 항목을 함께 본다 (ISO·IMG 안 파일도 같은 목록)
pub fn scan_ex(archive_name: &str, entries: &[EntryInfo]) -> RiskReport {
    let mut r = RiskReport::default();
    if looks_like_lure(archive_name) {
        r.lure += 1;
        r.items.push((archive_name.to_string(), vec![RiskKind::Lure]));
    }
    for e in entries {
        let name = e.path.rsplit('/').next().unwrap_or(&e.path);
        let mut kinds = if e.is_dir() {
            check_name(name).into_iter().filter(|k| matches!(k, RiskKind::Spaces | RiskKind::Invisible | RiskKind::Lure)).collect()
        } else {
            check_name(name)
        };
        if !kinds.contains(&RiskKind::Invisible) && e.path.chars().any(is_invisible) && !e.is_dir() {
            kinds.push(RiskKind::Invisible);
        }
        if kinds.is_empty() {
            continue;
        }
        for k in &kinds {
            match k {
                RiskKind::Exec => r.exec += 1,
                RiskKind::Script => r.script += 1,
                RiskKind::Shortcut => r.shortcut += 1,
                RiskKind::DoubleExt => r.double_ext += 1,
                RiskKind::Spaces => r.spaces += 1,
                RiskKind::Invisible => r.invisible += 1,
                RiskKind::Lure => r.lure += 1,
            }
        }
        r.items.push((e.path.clone(), kinds));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use RiskKind::*;

    #[test]
    fn names() {
        assert_eq!(check_name("setup.exe"), vec![Exec]);
        assert_eq!(check_name("SETUP.EXE"), vec![Exec]);
        assert_eq!(check_name("run.ps1"), vec![Script]);
        assert_eq!(check_name("홈페이지.url"), vec![Shortcut]);
        assert_eq!(check_name("보고서.pdf.exe"), vec![Exec, DoubleExt]);
        assert_eq!(check_name("사진.jpg      .scr"), vec![Exec, DoubleExt, Spaces]);
        assert_eq!(check_name("invoice\u{202E}fdp.exe"), vec![Exec, Invisible]);
        assert_eq!(check_name("archive.tar.gz"), Vec::<RiskKind>::new());
        assert_eq!(check_name("notes.txt"), Vec::<RiskKind>::new());
        assert_eq!(check_name("a  b.txt"), Vec::<RiskKind>::new());
        assert_eq!(check_name("a     b.txt"), vec![Spaces]);
        // 이모지 ZWJ 는 흔하니 말하지 않는다
        assert_eq!(check_name("👩\u{200D}💻.png"), Vec::<RiskKind>::new());
        assert_eq!(check_name(".exe"), Vec::<RiskKind>::new());
        assert_eq!(check_name("v1.2.exe"), vec![Exec]);
        assert_eq!(check_name("helper.dll"), vec![Exec]);
        assert_eq!(check_name("guide.chm"), vec![Exec]);
        assert_eq!(check_name("macro.docm"), vec![Script]);
        assert!(check_name("app-crack.exe").contains(&Lure));
        assert!(check_name("키젠.zip").contains(&Lure));
        assert!(is_runnable_name("photo.jpg.scr"));
        assert!(is_runnable_name("a.psd1"));
        assert!(is_runnable_name("a.library-ms"));
        assert!(is_runnable_name("payload.dll"));
        assert!(!is_runnable_name("notes.txt"));
    }

    /// 낚시 낱말 찾기: ASCII 지름길도 대소문자를 가리지 않고, ASCII 가 아닌 이름은 예전처럼 소문자로 바꿔 찾음
    #[test]
    fn lure_words_ascii_shortcut_and_unicode_path() {
        assert!(check_name("APP-CRACK.exe").contains(&Lure));
        assert!(check_name("my_SerialKey.txt").contains(&Lure));
        assert!(!check_name("crac.txt").contains(&Lure));
        assert!(!check_name("cra").contains(&Lure));
        // 켈빈 기호(K)는 소문자로 바꾸면 k — 예전과 같게 찾음
        assert!(check_name("\u{212A}eygen.zip").contains(&Lure));
        assert!(check_name("정품인증.txt").contains(&Lure));
        assert!(check_name("NULLED 사진.png").contains(&Lure));
        // 보이지 않는 글자가 없으면 이름을 그대로 써도 결과가 같음
        assert_eq!(check_name("a\u{202E}b.pdf.exe"), vec![Exec, DoubleExt, Invisible]);
    }

    #[test]
    fn reveal_shows_hidden() {
        assert_eq!(reveal("a\u{202E}b"), "a[U+202E]b");
        assert_eq!(reveal("x.jpg      .scr"), "x.jpg[U+0020×6].scr");
        assert_eq!(reveal("a b"), "a b");
    }

    #[test]
    fn report_counts() {
        use crate::model::{EntryInfo, EntryKind, SalvageHealth};
        let mk = |p: &str, dir: bool| EntryInfo { path: p.into(), kind: if dir { EntryKind::Dir } else { EntryKind::File }, size: 1, compressed: 1, modified: None, encrypted: false, weak_crypto: false, attrs: 0, crc32: None, salvage: SalvageHealth::Unchecked };
        let r = scan(&[mk("a/setup.exe", false), mk("a/b.pdf.exe", false), mk("c.lnk", false), mk("d.txt", false), mk("bin", true), mk("x\u{202E}y", true)]);
        assert_eq!((r.exec, r.script, r.shortcut, r.double_ext, r.invisible), (2, 0, 1, 1, 1));
        assert_eq!(r.runnable(), 3);
        assert_eq!(r.tricky(), 2);
        assert_eq!(r.items.len(), 4);
        assert!(r.cli_line().starts_with("warn_risky exec=2 "));
    }

    #[test]
    fn iso_inner_and_archive_lure() {
        use crate::model::{EntryInfo, EntryKind, SalvageHealth};
        let mk = |p: &str, dir: bool| EntryInfo { path: p.into(), kind: if dir { EntryKind::Dir } else { EntryKind::File }, size: 1, compressed: 1, modified: None, encrypted: false, weak_crypto: false, attrs: 0, crc32: None, salvage: SalvageHealth::Unchecked };
        let r = scan_ex("정품키젠.zip", &[mk("CD/SETUP.EXE", false), mk("readme.txt", false)]);
        assert!(r.exec >= 1);
        assert!(r.lure >= 1);
        assert!(is_runnable_name("CD/SETUP.EXE"));
    }
}
