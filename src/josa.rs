//! 한국어 조사: 앞 낱말의 끝소리(받침)에 따라 이/가, 을/를, 은/는, 과/와, 으로/로를 고른다.
//! 한글 음절은 받침을 그대로 쓰고, 숫자·라틴 글자는 흔한 읽기를 따른다. 판단할 수 없으면 이(가) 쌍을 그대로 둔다.

/// 붙일 조사 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Josa {
    /// 이/가
    Iga,
    /// 을/를
    Eul,
    /// 은/는
    Eun,
    /// 과/와
    Gwa,
    /// 으로/로 (받침 ㄹ 은 로)
    Euro,
}

impl Josa {
    fn dual(self) -> &'static str {
        match self {
            Josa::Iga => "이(가)",
            Josa::Eul => "을(를)",
            Josa::Eun => "은(는)",
            Josa::Gwa => "과(와)",
            Josa::Euro => "으로(로)",
        }
    }
    fn pick(self, b: Batchim) -> &'static str {
        match (self, b) {
            (Josa::Iga, Batchim::None) => "가",
            (Josa::Iga, _) => "이",
            (Josa::Eul, Batchim::None) => "를",
            (Josa::Eul, _) => "을",
            (Josa::Eun, Batchim::None) => "는",
            (Josa::Eun, _) => "은",
            (Josa::Gwa, Batchim::None) => "와",
            (Josa::Gwa, _) => "과",
            (Josa::Euro, Batchim::None | Batchim::Rieul) => "로",
            (Josa::Euro, Batchim::Other) => "으로",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Batchim {
    None,
    Rieul,
    Other,
}

/// `word` 뒤에 붙일 조사. 끝소리를 모르면 `이(가)` 같은 쌍을 돌려준다.
pub fn josa(word: &str, kind: Josa) -> &'static str {
    match batchim(word) {
        Some(b) => kind.pick(b),
        None => kind.dual(),
    }
}

/// 번역문을 채운 뒤, 자리 값 바로 뒤의 `이(가)` 쌍을 끝소리에 맞는 조사로 바꾼다.
pub fn apply_fallbacks(s: &str) -> String {
    const DUALS: &[(&str, Josa)] = &[
        ("으로(로)", Josa::Euro),
        ("로(으로)", Josa::Euro),
        ("이(가)", Josa::Iga),
        ("가(이)", Josa::Iga),
        ("을(를)", Josa::Eul),
        ("를(을)", Josa::Eul),
        ("은(는)", Josa::Eun),
        ("는(은)", Josa::Eun),
        ("과(와)", Josa::Gwa),
        ("와(과)", Josa::Gwa),
    ];
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let mut hit: Option<(usize, &str, Josa)> = None;
        for (d, k) in DUALS {
            if let Some(i) = rest.find(d) {
                if hit.is_none_or(|(j, _, _)| i < j) {
                    hit = Some((i, *d, *k));
                }
            }
        }
        let Some((i, dual, kind)) = hit else {
            out.push_str(rest);
            break;
        };
        let before = &rest[..i];
        let (word, trim_space) = word_before(before);
        let particle = josa(word, kind);
        if trim_space && before.ends_with(' ') {
            out.push_str(&before[..before.len() - 1]);
        } else {
            out.push_str(before);
        }
        out.push_str(particle);
        rest = &rest[i + dual.len()..];
    }
    out
}

fn word_before(before: &str) -> (&str, bool) {
    let t = before.trim_end();
    let trimmed_space = t.len() != before.len();
    const CLOSES: &[char] = &['\'', '"', '’', '”', '」', '』', ')', ']', '}'];
    if let Some(c) = t.chars().last() {
        if CLOSES.contains(&c) {
            let open = match c {
                '\'' => '\'',
                '"' => '"',
                '’' => '‘',
                '”' => '“',
                '」' => '「',
                '』' => '『',
                ')' => '(',
                ']' => '[',
                '}' => '{',
                _ => c,
            };
            if let Some(i) = t[..t.len() - c.len_utf8()].rfind(open) {
                return (&t[i + open.len_utf8()..t.len() - c.len_utf8()], trimmed_space);
            }
        }
    }
    let word = t.rsplit(|c: char| c.is_whitespace()).next().unwrap_or(t);
    (word, trimmed_space)
}

fn batchim(word: &str) -> Option<Batchim> {
    let w = trim_tail(word);
    if w.is_empty() {
        return None;
    }
    if let Some((stem, ext)) = w.rsplit_once('.') {
        if !stem.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
            if let Some(b) = ext_batchim(ext) {
                return Some(b);
            }
            return last_char_batchim(ext);
        }
    }
    last_char_batchim(w)
}

fn trim_tail(s: &str) -> &str {
    s.trim().trim_end_matches(|c: char| {
        matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '>' | '…' | '/' | '\\')
    })
}

fn hangul_batchim(c: char) -> Option<Batchim> {
    let n = c as u32;
    if !(0xAC00..=0xD7A3).contains(&n) {
        return None;
    }
    Some(match (n - 0xAC00) % 28 {
        0 => Batchim::None,
        8 => Batchim::Rieul,
        _ => Batchim::Other,
    })
}

fn last_char_batchim(w: &str) -> Option<Batchim> {
    let c = w.chars().last()?;
    if let Some(b) = hangul_batchim(c) {
        return Some(b);
    }
    if let Some(d) = c.to_digit(10) {
        return Some(digit_batchim(d));
    }
    if c.is_ascii_alphabetic() {
        return Some(letter_batchim(c));
    }
    None
}

fn digit_batchim(d: u32) -> Batchim {
    // 영·일·이·삼·사·오·육·칠·팔·구
    match d {
        0 | 1 | 3 | 6 | 7 | 8 => {
            if matches!(d, 1 | 7 | 8) {
                Batchim::Rieul
            } else {
                Batchim::Other
            }
        }
        _ => Batchim::None,
    }
}

fn letter_batchim(c: char) -> Batchim {
    match c.to_ascii_lowercase() {
        'l' | 'r' => Batchim::Rieul, // 엘, 알
        'm' | 'n' | 's' | 'x' => Batchim::Other, // 엠, 엔, 에스, 엑스
        _ => Batchim::None,
    }
}

fn ext_batchim(ext: &str) -> Option<Batchim> {
    // 흔한 확장자의 우리말 끝소리 (zip → 집, json → 제이슨 …)
    Some(match ext.to_ascii_lowercase().as_str() {
        "zip" | "gz" | "tgz" => Batchim::Other, // 집
        "rar" | "7z" | "exe" | "txt" | "pdf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
        | "log" | "md" | "csv" | "ppt" | "pptx" | "tar" | "xz" | "zst" | "zstd" | "lz4" | "bz2" => {
            Batchim::None
        }
        "json" => Batchim::Other, // 슨
        "xml" | "html" | "htm" | "dll" => Batchim::Rieul, // 엘
        "js" | "css" | "doc" | "docx" | "xls" | "xlsx" => Batchim::Other, // 스
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(word: &str) -> [&'static str; 5] {
        [josa(word, Josa::Iga), josa(word, Josa::Eul), josa(word, Josa::Eun), josa(word, Josa::Gwa), josa(word, Josa::Euro)]
    }

    #[test]
    fn hangul_names_follow_final_consonant() {
        assert_eq!(all("사진"), ["이", "을", "은", "과", "으로"]); // 진 ㄴ
        assert_eq!(all("해바라기"), ["가", "를", "는", "와", "로"]); // 기
        assert_eq!(all("서울"), ["이", "을", "은", "과", "로"]); // 울 ㄹ
        assert_eq!(all("나무"), ["가", "를", "는", "와", "로"]);
    }

    #[test]
    fn zip_extension_reads_as_jip() {
        assert_eq!(josa("사진.zip", Josa::Iga), "이");
        assert_eq!(josa("사진.zip", Josa::Eul), "을");
        assert_eq!(josa("여행 사진.ZIP", Josa::Iga), "이");
        assert_eq!(josa("사진", Josa::Iga), "이");
    }

    #[test]
    fn digits_and_english_use_readings() {
        assert_eq!(josa("사진2", Josa::Iga), "가"); // 이
        assert_eq!(josa("파일3", Josa::Iga), "이"); // 삼
        assert_eq!(josa("1", Josa::Euro), "로"); // 일 ㄹ
        assert_eq!(josa("log.txt", Josa::Iga), "가"); // 텍스트
        assert_eq!(josa("notes.json", Josa::Iga), "이"); // 슨
        assert_eq!(josa("lib.dll", Josa::Euro), "로"); // 엘
        assert_eq!(josa("ABC", Josa::Iga), "가"); // 씨
        assert_eq!(josa("report", Josa::Iga), "가"); // t 티
        assert_eq!(josa("sum", Josa::Iga), "이"); // m 엠
    }

    #[test]
    fn unknown_keeps_dual_form() {
        assert_eq!(josa("", Josa::Iga), "이(가)");
        assert_eq!(josa("…", Josa::Eul), "을(를)");
    }

    #[test]
    fn apply_fallbacks_picks_particle_after_quotes_and_spaces() {
        assert_eq!(
            apply_fallbacks("'사진.zip'이(가) 너무 커서 이 설정으로는 압축할 수 없어요"),
            "'사진.zip'이 너무 커서 이 설정으로는 압축할 수 없어요"
        );
        assert_eq!(
            apply_fallbacks("'사진'이(가) 너무 커서 이 설정으로는 압축할 수 없어요"),
            "'사진'이 너무 커서 이 설정으로는 압축할 수 없어요"
        );
        assert_eq!(apply_fallbacks("'해바라기' 은(는) 열면 실행될 수 있어요"), "'해바라기'는 열면 실행될 수 있어요");
        assert_eq!(apply_fallbacks("「사진.zip」을(를) 읽다 문제가 생겼어요"), "「사진.zip」을 읽다 문제가 생겼어요");
        assert_eq!(apply_fallbacks("다른 예약 「나무」과(와) 시각이 가까워요"), "다른 예약 「나무」와 시각이 가까워요");
        assert_eq!(apply_fallbacks("1.5 MB을(를) 끝까지 풀어 보며 확인했어요"), "1.5 MB를 끝까지 풀어 보며 확인했어요");
    }
}
