//! 찾기·정렬용 로캘 없는 대소문자 접기. 터키어 İ/I/ı/i 도 같게 봄.

/// 로캘에 기대지 않는 대소문자 접기. `İ` 는 `i` 한 글자로, `ı` 도 `i` 로 맞춰 찾기·정렬이 흔들리지 않게 한다.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    fold_into(s, &mut out);
    out
}

/// [`fold`] 결과를 `out` 뒤에 붙인다. 목록 검색처럼 여러 번 부를 때 버퍼를 다시 써서 항목마다 새로 잡지 않게.
pub fn fold_into(s: &str, out: &mut String) {
    if s.is_ascii() {
        // ASCII 는 I·i 모두 i 로, 나머지는 소문자 한 글자 — 아래 일반 경로와 같은 결과
        let start = out.len();
        out.push_str(s);
        out[start..].make_ascii_lowercase();
        return;
    }
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            'İ' | 'I' | 'ı' | 'i' => {
                if c == 'i' && it.peek() == Some(&'\u{0307}') {
                    it.next();
                }
                out.push('i');
            }
            _ => out.extend(c.to_lowercase()),
        }
    }
}

/// 글자 하나. `i` 뒤에 붙는 결합 점(U+0307)은 호출 쪽에서 건너뛴다.
pub fn fold_char(c: char) -> impl Iterator<Item = char> {
    enum It {
        One(Option<char>),
        Lower(std::char::ToLowercase),
    }
    impl Iterator for It {
        type Item = char;
        fn next(&mut self) -> Option<char> {
            match self {
                It::One(c) => c.take(),
                It::Lower(it) => it.next(),
            }
        }
    }
    match c {
        'İ' | 'I' | 'ı' | 'i' => It::One(Some('i')),
        _ => It::Lower(c.to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn turkish_i_forms_fold_to_the_same() {
        assert_eq!(fold("İstanbul"), fold("istanbul"));
        assert_eq!(fold("Istanbul"), fold("ıstanbul"));
        assert_eq!(fold("I"), fold("ı"));
        assert_eq!(fold("İ"), fold("i"));
        // 이미 풀린 İ (i + 결합 점)
        assert_eq!(fold("i\u{0307}stanbul"), fold("istanbul"));
        assert_ne!(fold("İstanbul"), "i\u{0307}stanbul");
        assert!(fold("İstanbul").contains("istan"));
    }

    /// ASCII 지름길이 일반 경로와 같은 결과를 내고, 버퍼 뒤에 이어 붙는지
    #[test]
    fn fold_into_ascii_shortcut_matches_general_rule() {
        let general = |s: &str| -> String { s.chars().flat_map(fold_char).collect() };
        for s in ["", "ABC-xyz_09.TXT", "I i", "Docs/IMG/Photo10.JPG", "~!@#$%^&*()[]{}"] {
            assert_eq!(fold(s), general(s), "{s:?}");
        }
        let mut buf = String::from("앞:");
        fold_into("README.Md", &mut buf);
        assert_eq!(buf, "앞:readme.md");
        buf.clear();
        fold_into("İSTANBUL", &mut buf);
        assert_eq!(buf, "istanbul");
    }

    #[test]
    fn ascii_and_korean_stay_as_lowercase() {
        assert_eq!(fold("ABC-파일.TXT"), "abc-파일.txt");
        assert_eq!(fold("ß"), "ß");
    }

    #[test]
    fn fold_is_locale_independent() {
        // 시스템 로캘이 달라도 같은 결과 (LANG 을 바꿔도 접기는 우리 규칙)
        let a = fold("İIıi File10");
        std::env::set_var("LANG", "tr_TR.UTF-8");
        std::env::set_var("LC_ALL", "tr_TR.UTF-8");
        assert_eq!(fold("İIıi File10"), a);
        std::env::set_var("LANG", "de_DE.UTF-8");
        assert_eq!(fold("İIıi File10"), a);
        assert_eq!(a, "iiii file10");
        // 정렬 비교도 로캘에 기대지 않음
        assert_eq!(fold("Ä").cmp(&fold("ä")), Ordering::Equal);
    }
}
