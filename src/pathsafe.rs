//! 압축 파일 안의 경로 검사. 위험(보안)은 거부, 이식성 문제(윈도우에서 못 쓰는 이름)는 안전하게 바꿔 쓴다.

use crate::t;
use unicode_normalization::UnicodeNormalization;
use crate::limits::Limits;

#[derive(Debug, PartialEq, Eq)]
pub enum PathVerdict {
    /// 안전. `comps` 는 정리된 경로 조각들 (비어 있으면 루트 = 건너뜀). `renamed` 는 이름을 고친 적 있음,
    /// `deep` 은 너무 깊은 안쪽 폴더를 이름 하나로 합쳤음.
    Ok { comps: Vec<String>, renamed: bool, deep: bool },
    /// 거부: 이유
    Reject(String),
}

// 마이크로소프트 문서의 예약 이름 전부: COM0·LPT0, 위 첨자 ¹²³ 번호, 콘솔 장치 CONIN$·CONOUT$ 까지
const RESERVED: [&str; 32] = [
    "CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "COM\u{b9}", "COM\u{b2}", "COM\u{b3}", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    "LPT\u{b9}", "LPT\u{b2}", "LPT\u{b3}", "CONIN$", "CONOUT$",
];

pub(crate) fn is_reserved(comp: &str) -> bool {
    let stem = comp.split('.').next().unwrap_or("").trim_end_matches(' ');
    RESERVED.iter().any(|r| stem.eq_ignore_ascii_case(r))
}

/// 조각 하나를 윈도우에서 안전한 이름으로. 바뀌면 true.
fn fix_component(c: &str) -> (String, bool) {
    let mut changed = false;
    let mut s: String = c
        .chars()
        .map(|ch| {
            if (ch as u32) < 0x20 || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*') || crate::risky::is_invisible(ch) {
                changed = true;
                '_'
            } else {
                ch
            }
        })
        .collect();
    // 끝의 점/공백은 윈도우가 조용히 지워서 이름 충돌을 만들 수 있음
    if s.ends_with('.') || s.ends_with(' ') {
        s.pop();
        s.push('_');
        changed = true;
    }
    if is_reserved(&s) {
        s.insert(0, '_');
        changed = true;
    }
    (s, changed)
}

/// 한 조각이 윈도우 한도(UTF-16 255)를 넘으면 앞부분 + 원래 이름 요약값 + 확장자로 줄인다 (줄인 이름끼리 겹치지 않게)
fn shorten_component(c: &str) -> String {
    const KEEP: usize = 200;
    let h = c.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let ext = c.rfind('.').map(|i| &c[i..]).filter(|e| e.chars().count() <= 16).unwrap_or("");
    let mut head = String::new();
    let mut units = 0;
    for ch in c[..c.len() - ext.len()].chars() {
        units += ch.len_utf16();
        if units > KEEP {
            break;
        }
        head.push(ch);
    }
    format!("{head}~{:08x}{ext}", h as u32)
}

pub fn check_path(raw: &str, limits: &Limits) -> PathVerdict {
    use PathVerdict::*;
    let s = raw.replace('\\', "/");
    // 이미 NFC 인 이름(대부분)은 다시 조합하지 않음 — 결과는 같음
    let s: String = if unicode_normalization::is_nfc_quick(s.chars()) == unicode_normalization::IsNormalized::Yes { s } else { s.nfc().collect() };
    if s.starts_with('/') {
        return Reject(t!("압축 파일 밖의 전체 경로를 가리키는 이름이에요: {raw}", raw = raw));
    }
    // 'C:\x'·'C:/x'·'C:' 는 다른 드라이브로 나가는 경로라 막고, 'Q:A.txt' 처럼 뒤에 이름이 붙으면 ':' 만 바꿔 푼다
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && b.get(2).is_none_or(|&c| c == b'/') {
        return Reject(t!("다른 드라이브(C: 등)를 가리키는 이름이에요: {raw}", raw = raw));
    }
    let mut comps = Vec::new();
    let mut renamed = false;
    for part in s.split('/') {
        match part {
            "" | "." => continue,
            ".." => return Reject(t!("상위 폴더(..)로 나가는 경로예요: {raw}", raw = raw)),
            p => {
                let (mut f, ch) = fix_component(p);
                if f.encode_utf16().count() > 255 {
                    f = shorten_component(&f);
                    renamed = true;
                }
                renamed |= ch;
                comps.push(f);
            }
        }
    }
    // 너무 깊은 폴더: 한도 바로 위까지는 그대로, 그 안쪽은 '_' 로 이어 이름 하나로 (폴더를 끝없이 만들지 않음)
    let deep = comps.len() > limits.max_depth;
    if deep {
        let tail = comps.split_off(limits.max_depth.max(1) - 1).join("_");
        comps.push(if tail.encode_utf16().count() > 255 { shorten_component(&tail) } else { tail });
        renamed = true;
    }
    let units = comps.iter().map(|c| c.encode_utf16().count() + 1).sum::<usize>();
    if units > limits.max_path_units {
        return Reject(t!("경로가 너무 길어요 ({a0}자)", a0 = units));
    }
    Ok { comps, renamed, deep }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rej(s: &str) -> bool {
        matches!(check_path(s, &Limits::default()), PathVerdict::Reject(_))
    }

    #[test]
    fn rejects_traversal_and_absolute() {
        for p in [
            "../evil.txt",
            "a/../../evil.txt",
            "a/b/../../../x",
            "..\\evil.txt",
            "a\\..\\..\\x",
            "/etc/passwd",
            "\\windows\\system32\\x.dll",
            "//server/share/x",
            "C:\\Windows\\x.dll",
            "c:",
            "D:/x",
        ] {
            assert!(rej(p), "should reject {p:?}");
        }
    }

    #[test]
    fn accepts_normal() {
        match check_path("dir\\sub/./file.txt", &Limits::default()) {
            PathVerdict::Ok { comps, renamed, deep } => {
                assert_eq!(comps, ["dir", "sub", "file.txt"]);
                assert!(!renamed && !deep);
            }
            v => panic!("{v:?}"),
        }
        assert_eq!(
            check_path("./", &Limits::default()),
            PathVerdict::Ok { comps: vec![], renamed: false, deep: false }
        );
        // 한글 이름
        assert!(!rej("폴더/햄순이.txt"));
    }

    #[test]
    fn rewrites_windows_unsafe_names() {
        let ok = |s: &str| match check_path(s, &Limits::default()) {
            PathVerdict::Ok { comps, renamed, .. } => (comps.join("/"), renamed),
            v => panic!("{v:?}"),
        };
        assert_eq!(ok("a.txt:evil.exe"), ("a.txt_evil.exe".into(), true)); // ADS 차단
        assert_eq!(ok("CON"), ("_CON".into(), true));
        assert_eq!(ok("dir/nul.txt"), ("dir/_nul.txt".into(), true));
        assert_eq!(ok("x/file."), ("x/file_".into(), true));
        assert_eq!(ok("what?.txt"), ("what_.txt".into(), true));
        // 문서에 있는 나머지 예약 이름도
        for n in ["COM0", "lpt0.txt", "COM\u{b9}", "LPT\u{b3}.log", "CONIN$", "conout$.txt"] {
            assert!(ok(n).1 && ok(n).0.starts_with('_'), "{n}");
        }
        assert_eq!(ok("COM10.txt"), ("COM10.txt".into(), false));
        assert_eq!(ok("invoice\u{202E}fdp.exe"), ("invoice_fdp.exe".into(), true));
        assert_eq!(ok("a\u{200B}b.txt"), ("a_b.txt".into(), true));
    }

    /// 다른 압축 프로그램들이 놓쳤던 경로 모양: 장치·UNC·\\?\ 경로, 점만 있는 이름, 가운데 드라이브 글자, 장치 이름 + 공백
    #[test]
    fn device_unc_and_dot_tricks() {
        for p in ["\\\\?\\C:\\x.dll", "\\\\.\\PhysicalDrive0", "//?/UNC/srv/share/x", "\\\\srv\\share\\x", "\\??\\C:\\x", "/./etc/x", "a/../../x"] {
            assert!(rej(p), "should reject {p:?}");
        }
        let ok = |s: &str| match check_path(s, &Limits::default()) {
            PathVerdict::Ok { comps, renamed, .. } => (comps.join("/"), renamed),
            v => panic!("{s:?}: {v:?}"),
        };
        assert_eq!(ok("a/.../b"), ("a/.._/b".into(), true));
        assert_eq!(ok("a/.. /b"), ("a/.._/b".into(), true));
        assert_eq!(ok("a/C:x/b"), ("a/C_x/b".into(), true));
        assert_eq!(ok("con .txt"), ("_con .txt".into(), true));
        assert_eq!(ok("x/CON.tar.gz"), ("x/_CON.tar.gz".into(), true));
        assert_eq!(ok("a/b.txt::$DATA"), ("a/b.txt__$DATA".into(), true));
        assert_eq!(ok("a/   "), ("a/  _".into(), true));
    }

    /// 윈도우에서 못 쓰는 이름·깊은 폴더는 막지 않고 바꿔 푼다
    #[test]
    fn br125_unusable_names_and_deep_folders_are_renamed_not_refused() {
        let ok = |s: &str, l: &Limits| match check_path(s, l) {
            PathVerdict::Ok { comps, renamed, deep } => (comps, renamed, deep),
            v => panic!("{s:?}: {v:?}"),
        };
        let d = Limits::default();
        assert_eq!(ok("Q:A.txt", &d), (vec!["Q_A.txt".to_string()], true, false));
        assert_eq!(ok("c:evil", &d).0, ["c_evil"]);
        assert_eq!(ok("C:x", &d).0, ["C_x"]);
        assert_eq!(ok("a\0b", &d).0, ["a_b"]);
        let l = Limits { max_depth: 3, ..Limits::default() };
        assert_eq!(ok("a/b/c", &l), (vec!["a".into(), "b".into(), "c".into()], false, false));
        assert_eq!(ok("a/b/c/d/e.txt", &l), (vec!["a".into(), "b".into(), "c_d_e.txt".into()], true, true));
        let long = "x".repeat(2000);
        let (c, r, _) = ok(&long, &d);
        assert!(r && c[0].encode_utf16().count() <= 255, "{}", c[0].len());
        let a = ok(&format!("{}1.txt", "가".repeat(300)), &d).0;
        let b = ok(&format!("{}2.txt", "가".repeat(300)), &d).0;
        assert_ne!(a, b, "줄인 이름이 서로 겹치면 안 돼요");
        assert!(a[0].ends_with(".txt"));
        let deep = vec!["폴더"; 500].join("/") + "/끝.txt";
        let (c, r, dp) = ok(&deep, &d);
        assert!(r && dp && c.len() == d.max_depth && c.iter().all(|x| x.encode_utf16().count() <= 255));
        for p in ["../x", "C:\\x", "C:/x", "/x", "a/../../x"] {
            assert!(rej(p), "탈출은 그대로 막음: {p}");
        }
    }
}
