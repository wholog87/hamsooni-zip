//! 도움말 줄 나누기: 한 줄에 문장이 여러 개 붙은 긴 글을, 읽기 쉽게 짧은 문단으로 나눈다.
//! 번역 파일의 줄 수와 짜임은 그대로 두고 화면에 그릴 때만 나눈다 (12개 언어 모두 같은 규칙).
//! - 앞머리(「이름 제안:」처럼 짧은 이름 뒤 콜론)는 따로 한 줄 (굵게)
//! - 문장 끝(. 。 ! ? ！ ？)에서 새 문단. 괄호·따옴표 안과 약어(e.g. 등)·숫자 뒤 점은 나누지 않는다
//! - 「• 」 줄에서 ` · ` 로 이어 붙인 짧은 항목(단축키 목록)은 항목마다 한 줄

/// 줄 하나를 그릴 조각들
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Piece {
    /// 앞머리 (굵게, 단독 줄)
    Head(String),
    /// 문장 하나
    Sentence(String),
    /// 목록 항목 하나 (• 줄을 쪼갠 것)
    Item(String),
}

/// 이 길이(글자 수)보다 짧은 줄은 나누지 않는다
pub const SPLIT_MIN_CHARS: usize = 60;
/// 앞머리로 볼 수 있는 가장 긴 이름
const HEAD_MAX_CHARS: usize = 26;

/// 괄호·따옴표가 열고 닫히는 깊이 변화. 독일어 „…“ 는 “ 가 닫는 쪽이라, 앞에 „ 가 열려 있으면 닫는 것으로 본다
fn depth_delta(c: char, german_open: &mut i32) -> i32 {
    match c {
        '(' | '[' | '「' | '『' | '（' | '【' | '«' => 1,
        ')' | ']' | '」' | '』' | '）' | '】' | '»' | '”' => -1,
        '„' => {
            *german_open += 1;
            1
        }
        '“' if *german_open > 0 => {
            *german_open -= 1;
            -1
        }
        '“' => 1,
        _ => 0,
    }
}

/// 점 앞 낱말이 약어인가 (e.g. · i.e. · etc. · vs. · No. 처럼 문장 끝이 아닌 점)
fn abbreviation_before(prefix: &str) -> bool {
    let word: String = prefix.chars().rev().take_while(|c| !c.is_whitespace()).collect::<Vec<_>>().into_iter().rev().collect();
    let w = word.trim_start_matches(['(', '[', '「', '“', '"']).to_lowercase();
    // 숫자 뒤 점(1. 2.), 한 글자 낱말(예: A.), 확장자 같은 점이 낱말 안에 있는 경우
    if w.chars().next_back().is_some_and(|c| c.is_ascii_digit()) {
        return true;
    }
    matches!(w.as_str(), "e.g" | "i.e" | "etc" | "vs" | "no" | "ex" | "approx" | "ca" | "p" | "pp" | "inc" | "dr" | "mr" | "ms" | "z.b" | "d.h" | "u.a" | "usw" | "bzw" | "ggf" | "p.ex" | "p.ej" | "ej" | "bsp" | "t.ex" | "и т.д" | "т.е" | "т.д" | "напр" | "dll" | "dsb" | "yg" | "tsb")
        || w.chars().count() == 1 && w.chars().all(|c| c.is_ascii_alphabetic())
}

/// 문장으로 나눈다 (괄호·따옴표 밖의 문장 끝에서)
pub fn split_sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut german = 0i32;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        depth = (depth + depth_delta(c, &mut german)).max(0);
        let cjk_end = matches!(c, '。' | '！' | '？');
        let latin_end = matches!(c, '.' | '!' | '?');
        if depth == 0 && (cjk_end || latin_end) {
            // 이어지는 같은 끝 기호(…. ?!)를 같이 묶는다
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], '.' | '!' | '?' | '。' | '！' | '？') {
                j += 1;
            }
            // 닫는 따옴표·괄호가 바로 붙으면 그것까지 문장에 넣는다
            while j < chars.len() && matches!(chars[j], '」' | '』' | ')' | '）' | '”' | '“' | '»' | '"') {
                j += 1;
            }
            let at_end = j >= chars.len();
            let next_space = !at_end && chars[j].is_whitespace();
            let ok = if cjk_end { true } else { at_end || next_space };
            if ok && latin_end && c == '.' {
                let prefix: String = chars[start..i].iter().collect();
                if abbreviation_before(&prefix) {
                    i += 1;
                    continue;
                }
            }
            if ok {
                let s: String = chars[start..j].iter().collect::<String>().trim().to_string();
                if !s.is_empty() {
                    out.push(s);
                }
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                start = j;
                i = j;
                continue;
            }
        }
        i += 1;
    }
    if start < chars.len() {
        let s: String = chars[start..].iter().collect::<String>().trim().to_string();
        if !s.is_empty() {
            out.push(s);
        }
    }
    out
}

/// 앞머리(짧은 이름 + 콜론)를 떼어 낸다. 콜론은 괄호 밖에서 처음 나오는 「: 」·「：」
fn split_head(line: &str) -> Option<(String, String)> {
    let mut depth = 0i32;
    let mut german = 0i32;
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    for (k, &(bi, c)) in chars.iter().enumerate() {
        depth = (depth + depth_delta(c, &mut german)).max(0);
        if depth != 0 {
            continue;
        }
        let colon = c == ':' && chars.get(k + 1).is_some_and(|&(_, n)| n == ' ') || c == '：';
        if colon {
            let head = line[..bi].trim();
            let rest = line[bi + c.len_utf8()..].trim();
            let n = head.chars().count();
            let bad = head.is_empty() || n > HEAD_MAX_CHARS || rest.is_empty() || head.contains(['.', '。', '/', '\\', '`', '•']) || head.starts_with('-');
            return if bad { None } else { Some((head.to_string(), rest.to_string())) };
        }
        // 첫 콜론이 너무 멀면 앞머리가 아니다
        if k > HEAD_MAX_CHARS + 2 {
            return None;
        }
    }
    None
}

/// 도움말 본문 한 줄 → 그릴 조각들. 짧은 줄·명령(`…`)이 든 줄·빈 줄은 문장 하나로 그대로.
pub fn pieces(line: &str) -> Vec<Piece> {
    let line = line.trim();
    if line.is_empty() {
        return vec![];
    }
    if line.contains('`') || line.chars().count() < SPLIT_MIN_CHARS {
        return vec![Piece::Sentence(line.to_string())];
    }
    if let Some(rest) = line.strip_prefix("• ") {
        // 짧은 항목을 ` · ` 로 이어 붙인 목록은 항목마다 한 줄
        let mut out = Vec::new();
        let (head, body) = match split_head(rest) {
            Some((h, b)) => (Some(h), b),
            None => (None, rest.to_string()),
        };
        if let Some(h) = head {
            out.push(Piece::Head(format!("• {h}")));
        }
        for sent in split_sentences(&body) {
            let parts: Vec<&str> = sent.split(" · ").collect();
            if parts.len() >= 3 && parts.iter().all(|p| p.chars().count() <= 60) {
                out.extend(parts.into_iter().map(|p| Piece::Item(p.trim().to_string())));
            } else {
                out.push(Piece::Sentence(sent));
            }
        }
        if out.len() == 1 {
            if let Some(Piece::Sentence(s)) = out.pop() {
                return vec![Piece::Sentence(format!("• {s}"))];
            }
        }
        return out;
    }
    let mut out = Vec::new();
    let body = match split_head(line) {
        Some((h, b)) if b.chars().count() >= 30 => {
            out.push(Piece::Head(h));
            b
        }
        _ => line.to_string(),
    };
    out.extend(split_sentences(&body).into_iter().map(Piece::Sentence));
    out
}

/// 읽기 쉬운 도움말 한 덩어리 (요약 / 주요 내용 / 상세 설명 / 예)
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadableBlock {
    /// `제목:` 줄이 있으면 그 이름 (없으면 항목 제목을 그대로 씀)
    pub heading: Option<String>,
    pub summary: String,
    pub points: Vec<String>,
    pub details: String,
    pub example: String,
}

fn push_para(dst: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if !dst.is_empty() {
        dst.push('\n');
    }
    dst.push_str(text);
}

/// 본문에 `요약:` 이 있으면 읽기 쉬운 형식으로 나눈다. 없으면 `None` (다른 언어·나머지 항목은 예전 그대로).
pub fn parse_readable(body: &str) -> Option<Vec<ReadableBlock>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Field {
        None,
        Summary,
        Points,
        Details,
        Example,
    }
    let mut blocks: Vec<ReadableBlock> = Vec::new();
    let mut cur = ReadableBlock::default();
    let mut field = Field::None;
    let mut seen = false;
    let flush = |blocks: &mut Vec<ReadableBlock>, cur: &mut ReadableBlock, field: &mut Field| {
        let empty = cur.heading.is_none()
            && cur.summary.is_empty()
            && cur.points.is_empty()
            && cur.details.is_empty()
            && cur.example.is_empty();
        if !empty {
            blocks.push(std::mem::take(cur));
        }
        *field = Field::None;
    };
    for raw in body.lines() {
        let t = raw.trim();
        let heading = t.strip_prefix("제목:").or_else(|| t.strip_prefix("## "));
        if let Some(h) = heading {
            flush(&mut blocks, &mut cur, &mut field);
            cur.heading = Some(h.trim().to_string());
            continue;
        }
        if let Some(rest) = t.strip_prefix("요약:") {
            seen = true;
            field = Field::Summary;
            push_para(&mut cur.summary, rest);
            continue;
        }
        if let Some(rest) = t.strip_prefix("주요 내용:") {
            field = Field::Points;
            let rest = rest.trim();
            if let Some(item) = rest.strip_prefix("• ") {
                cur.points.push(item.trim().to_string());
            } else if !rest.is_empty() {
                cur.points.push(rest.to_string());
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("상세 설명:") {
            field = Field::Details;
            push_para(&mut cur.details, rest);
            continue;
        }
        if let Some(rest) = t.strip_prefix("예:") {
            field = Field::Example;
            push_para(&mut cur.example, rest);
            continue;
        }
        match field {
            Field::None => {
                // 머리글 앞에 남은 일반 줄은 상세로 모아 두어 글이 빠지지 않게 한다
                if !t.is_empty() {
                    push_para(&mut cur.details, t);
                }
            }
            Field::Summary => push_para(&mut cur.summary, t),
            Field::Points => {
                if let Some(item) = t.strip_prefix("• ") {
                    cur.points.push(item.trim().to_string());
                } else if !t.is_empty() {
                    if let Some(last) = cur.points.last_mut() {
                        last.push(' ');
                        last.push_str(t);
                    } else {
                        cur.points.push(t.to_string());
                    }
                }
            }
            Field::Details => push_para(&mut cur.details, t),
            Field::Example => push_para(&mut cur.example, t),
        }
    }
    flush(&mut blocks, &mut cur, &mut field);
    if seen {
        Some(blocks)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str) -> Piece {
        Piece::Sentence(t.to_string())
    }

    #[test]
    fn splits_korean_sentences_but_not_inside_brackets() {
        let p = pieces("「풀기」는 압축 파일이 있는 폴더에 바로 풀고, 「다른 위치에 풀기」는 폴더를 골라서 풀어요. 목록에서 몇 개만 골라 풀 수 있어요(예: 한 개. 두 개). 끝이에요.");
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(matches!(&p[1], Piece::Sentence(t) if t.ends_with("두 개).")));
    }

    #[test]
    fn head_is_split_when_short_and_followed_by_long_text() {
        let p = pieces("이름 제안: 여러 개를 골랐거나 새 폴더처럼 이름이 별 뜻이 없으면 압축 설정 창 위쪽에 이름 하나를 보여 줘요. 누를 때만 써요.");
        assert_eq!(p[0], Piece::Head("이름 제안".into()));
        assert_eq!(p.len(), 3, "{p:?}");
    }

    #[test]
    fn keeps_abbreviations_numbers_and_file_names_together() {
        let p = pieces("Use a name such as report.docx (e.g. a short one) and open it. Then press OK to see items 1. and 2. here at the end.");
        assert_eq!(p.len(), 2, "{p:?}");
    }

    #[test]
    fn german_and_french_quotes_do_not_swallow_the_rest() {
        let p = pieces("Der Modus „Einfach“ zeigt nur große Schaltflächen und eine Ablagefläche zum Hineinziehen. Das Ergebnis liegt neben dem Original. Mehr gibt es dort nicht.");
        assert_eq!(p.len(), 3, "{p:?}");
        let f = pieces("Le mode « Simple » montre seulement deux gros boutons et une zone de dépôt pour tout glisser. Le résultat est enregistré à côté de l’original.");
        assert_eq!(f.len(), 2, "{f:?}");
    }

    #[test]
    fn short_lines_and_commands_stay_whole() {
        assert_eq!(pieces("짧은 줄이에요. 둘째 문장."), vec![s("짧은 줄이에요. 둘째 문장.")]);
        let c = "명령줄은 `hamsooni-zip t a.zip` 처럼 쓰고 끝나요. 또 다른 문장이 길게 이어지면서 이 줄은 예순 글자를 훌쩍 넘어요.";
        assert_eq!(pieces(c), vec![s(c)]);
    }

    #[test]
    fn dot_separated_shortcut_bullets_become_items() {
        let p = pieces("• Ctrl+O 압축 파일 열기 · Ctrl+E 풀기 · F1 도움말 · F5 다시 읽기 · Ctrl+A 모두 고르기 · Esc 고른 것 풀기");
        assert_eq!(p.len(), 6, "{p:?}");
        assert!(p.iter().all(|x| matches!(x, Piece::Item(_))));
    }

    #[test]
    fn no_text_is_lost() {
        let line = "새 압축 파일의 기본 이름: 파일 하나는 확장자를 뺀 이름(보고서.docx → 보고서.zip), 폴더 하나는 폴더 이름이에요. 켜면 「여행 사진 2026-11-16.zip」처럼 붙고, 고른 것을 기억해요(바로 ZIP 압축에도 적용).";
        let joined: String = pieces(line)
            .into_iter()
            .map(|p| match p {
                Piece::Head(t) | Piece::Sentence(t) | Piece::Item(t) => t,
            })
            .collect::<Vec<_>>()
            .join(" ");
        let norm = |x: &str| x.replace([' ', ':'], "");
        assert_eq!(norm(&joined), norm(line));
    }

    #[test]
    fn parse_readable_splits_summary_points_details_and_example() {
        let body = "\
## 압축하기
요약: 한 줄 요약이에요.
주요 내용:
• 첫 항목이에요.
• 둘째 항목이에요.
상세 설명:
자세한 설명이에요. 둘째 문장이에요.
예: 여행 사진 폴더를 끌어다 놓아요.
";
        let blocks = parse_readable(body).expect("readable");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].heading.as_deref(), Some("압축하기"));
        assert_eq!(blocks[0].summary, "한 줄 요약이에요.");
        assert_eq!(
            blocks[0].points,
            vec!["첫 항목이에요.".to_string(), "둘째 항목이에요.".to_string()]
        );
        assert!(blocks[0].details.contains("자세한 설명이에요."));
        assert_eq!(blocks[0].example, "여행 사진 폴더를 끌어다 놓아요.");
    }

    #[test]
    fn parse_readable_is_none_without_summary_marker() {
        assert_eq!(
            parse_readable("보통 도움말 문장이에요. 둘째 줄이에요."),
            None
        );
    }

    fn compact_help(s: &str) -> String {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != '•')
            .collect()
    }

    fn help_section(text: &str, id: &str) -> String {
        let mut out = String::new();
        let mut in_sec = false;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix('@') {
                let sid = rest.split(' ').next().unwrap_or("");
                if in_sec {
                    break;
                }
                in_sec = sid == id;
                continue;
            }
            if in_sec {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(line);
            }
        }
        out
    }

    #[test]
    fn korean_readable_sections_keep_every_original_fact() {
        let text = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/help/ko.txt"));
        const ORIG_START: &str = r#"압축 파일을 창에 끌어다 놓거나 「열기」를 누르면 안에 든 목록이 보여요.
「풀기」는 압축 파일이 있는 폴더에 바로 풀고, 「다른 위치에 풀기」는 폴더를 골라서 풀어요.
목록에서 몇 개만 골라 「선택 항목 풀기」를 누르거나, 바깥(바탕화면·탐색기)으로 끌어내도 돼요.
파일이나 폴더를 끌어다 놓으면 압축 설정 창이 열려요. 형식·강도·암호·나누기를 고르고 저장 위치를 정하면 끝이에요.
왼쪽 「내 PC」 창에서 파일을 골라 압축하거나, 압축 파일을 그 창의 폴더 위로 끌어다 놓아 풀 수도 있어요.
새 압축 파일의 기본 이름: 파일 하나는 확장자를 뺀 이름(보고서.docx → 보고서.zip), 폴더 하나는 폴더 이름, 여러 개는 들어 있는 폴더 이름이에요. 압축 설정 창의 「이름에 오늘 날짜 붙이기」를 켜면 「여행 사진 2026-11-16.zip」처럼 붙고, 고른 것을 기억해요(바로 ZIP 압축에도 적용).
이름 제안: 여러 개를 골랐거나 「새 폴더」·「다운로드」·숫자뿐인 폴더처럼 이름이 별 뜻이 없으면, 압축 설정 창 위쪽에 「이런 이름은 어때요?」와 함께 이름 하나를 보여 줘요(예: 제주여행_사진_2019-03). 파일 이름·종류·날짜만 보고 지어요. 누를 때만 쓰고, 저장 창에서 얼마든지 고칠 수 있어요. 「정보 지우기」에서 시각을 지우면 날짜 조각은 빼요. 설정의 「이름 제안」을 끄면 제안을 보지 않아요.
모드: 「쉬운 모드」는 큰 [압축하기]·[풀기] 단추와 끌어다 놓는 칸만 보여요. 결과는 원본 옆(안 되면 바탕화면)에 같은 이름이 있으면 (2)를 붙여 저장하고, 끝까지 확인한 뒤에만 「잘 끝났어요」라고 알려요. 「일반 모드」는 지금까지의 화면이에요. 보기 메뉴나 설정에서 바꿀 수 있고, 어느 모드든 같은 엔진과 같은 안전 검사를 써요(안전 검사는 끌 수 없어요).
아이콘에 끌어다 놓기: 햄순이zip 아이콘이나 바탕화면 바로 가기에 압축 파일을 끌어다 놓으면 원본 옆에 자동 폴더 풀기로 풀어요(쉬운 모드는 바로, 일반 모드는 한 번 물어봐요). 압축 파일이 아닌 것을 놓으면 압축할지 물어요. 압축 파일을 두 번 눌러 열면 예전처럼 목록이 보여요.
"#;
        const ORIG_PW: &str = r#"압축 설정 창에서 「암호 걸기」를 켜고 암호를 입력하면 AES-256 으로 암호화해요. 암호를 잊으면 햄순이zip도, 만든 사람도 풀 수 없어요.
기본적으로 암호를 두 번 입력해서 오타를 막아요. 설정에서 「암호 두 번 확인」을 끄면 한 번만 입력해요. 암호 칸 옆 눈 모양을 누르고 있는 동안만 보여요. 길이 제한은 없지만 길고 복잡할수록 안전해요.
암호는 어디에도 저장하거나 기록하지 않아요. 열 때 입력한 암호는 이번 실행 동안만 메모리에 두었다가 지워요. 가능한 범위에서 0으로 덮어 지우지만, 입력 칸이나 압축 라이브러리 안에 잠깐 생기는 복사본까지 모두 지운다고 장담할 수는 없어요.
명령줄에서 --password 로 넣은 암호는 같은 PC 의 다른 프로그램(작업 관리자 등)에서 보일 수 있어요. 명령줄 암호는 시험·자동화에만 쓰고, 평소에는 창에서 입력하세요.
대신 --password-stdin 을 쓰면 표준 입력에서 한 줄을 읽어요(예: PowerShell 에서 $암호 | hamsooni-zip x 파일.zip 폴더 --password-stdin). 값 없이 --password 만 쓰거나 --password - 로 쓰면, 콘솔에 연결돼 있을 때 화면에 보이지 않게 묻고 아니면 표준 입력에서 한 줄을 읽어요.
「나누기」로 메일용(메일 서비스에 따라 한 조각 9 MB 또는 13 MB)·10 MB·100 MB·USB 4 GB(FAT32, 한 조각 4095 MB) 또는 원하는 크기로 나눌 수 있어요. 메일용은 메일 서비스를 골라요: 네이버처럼 일반 첨부가 파일 하나 10 MB까지인 메일은 한 조각 9 MB, 지메일·아웃룩은 한 조각 13 MB(메일은 첨부를 약 1.37배로 부풀려요. 아웃룩은 보통 20 MB, 지메일은 보통 25 MB라서 둘 다 들어가요). 마지막에 고른 것을 기억하고, 고른 적이 없으면 화면 언어가 한국어일 때 9 MB, 아니면 13 MB예요. 풀 때는 아무 조각이나 열면 나머지를 찾아서 함께 풀어요. 나누기 전에 「최대 몇 개」로 나뉠지 계산해서 5개 이상이면 먼저 물어봐요(엔터는 [취소]). 끝나면 실제 개수를 알려 주고, 메일용이면 메일 몇 통인지도 알려 줘요. 메일용은 일반(저용량) 첨부 이메일용이에요. 네이버·Gmail·Outlook 같은 대용량 첨부(링크로 보내기)를 쓰면 나누지 않아도 돼요.
나누는 동안에는 잠깐 압축본 크기만큼 디스크를 더 써요.
조각이 하나라도 빠지면 빠진 조각의 이름(예: 사진.z01)을 알려 드려요. 모든 조각을 한 폴더에 모은 뒤 다시 열어 주세요.
여러 압축 파일을 한꺼번에 풀 때 암호를 한 번 입력하면, 「남은 압축 파일에도 이 암호 쓰기」(기본 켜짐)로 나머지에도 먼저 써 봐요. 맞지 않는 파일에서만 다시 물어요. 끄면 파일마다 물어요. 암호는 이번 작업 동안 메모리에만 있어요.
📮 보내기 좋게: 압축 설정 창에서 한 번 누르면 Deflate ZIP + 압축 파일 정보 지우기 + 메일용 나누기(나눈 조각은 압축 프로그램이 필요해요. 조각 크기는 고른 메일 서비스에 따라 9 MB 또는 13 MB)로 맞추고, 다시 누르면 나누기를 꺼요. 왼쪽 「나누기」의 메일용, 💡 칸의 「📮 메일로 보내기」와 같은 상태예요. 형식·나누기 등을 직접 바꾸면 표시만 꺼지고 고른 값은 그대로예요. 다른 조각 크기는 「나누기」의 「직접」에 적어요. 명령줄: --send 또는 --send=MB. 일반 모드의 압축 설정 창 오른쪽 「햄순이 생각 💡」 칸은 접었다 펼칠 수 있고, 지금 고른 형식의 장단점과 추천, 목적 버튼(📮 메일로 보내기 · 📦 용량 확보 · ⚡ 빠르게 · 💾 USB용)을 보여 줘요. 목적 버튼은 왼쪽 값만 바꾸고 안전 검사는 그대로예요. 압축을 시작하기 전에 점검 창이 떠서, 실행 파일·스크립트가 들어 있는지, 암호가 없는지, 예상 크기가 100 MB 이상인지를 알려요. 이름과 크기만 이 PC 안에서 보고 기록하지 않으며, 막지 않고 「그래도 보내기」나 「설정으로 돌아가기」를 고를 수 있어요.
"#;
        const ORIG_TIDY: &str = r#"도구 메뉴의 「압축 파일 정리」는 다운로드·바탕화면·문서(더한 폴더)에 쌓인 압축 파일을 찾아, 안에 무엇이 들었는지 한 줄로 알려 줘요. 「찾기 시작」을 눌러야만 찾고, 저절로 지우는 일은 없어요.
이름과 크기만 봐요: 압축 파일 안의 목록(이름·크기·날짜)만 읽고 문서 내용은 읽지 않아요. 암호는 묻지 않아요.
「풀어 둔 폴더가 있어요」는 엄격하게: 같은 폴더 옆에 모든 파일이 같은 경로·같은 크기로 있을 때만 붙여요. 휴지통으로 보낼 때는 보내기 직전에 폴더 쪽 파일의 CRC32 를 하나씩 계산해 압축 파일의 기록과 대조하고, 하나라도 다르면 그대로 둬요. CRC32 가 같으면 「같아요」라고 보여 주는데, 우연히 같을 확률이 아주 낮은 검사값이지 암호학적 증명은 아니에요. 검사값이 없는 형식(TAR·RAR·암호 ZIP AES 등)은 「풀어 둔 폴더가 있는 것 같아요 (직접 확인해 주세요)」만 알려 줘요.
휴지통으로만 보내요: 고른 것만, 확인 창을 거쳐 휴지통으로 보내요. 영구 삭제 단추는 없어요. 휴지통이 없는 드라이브(USB 등)는 확인 창에 빨간 줄로 알려 주고, 윈도우의 영구 삭제 경고에서 취소하면 지우지 않아요. 윈도우·프로그램 폴더는 찾지 않고, 프로그램 폴더처럼 보이는 곳의 파일은 한 번 더 경고해요. 예약 압축이 만든 이름 모양이면 「예약 백업(예약 이름)」으로 표시하고, 고르면 한 번 더 알려요(찾는 동안 이름만 비교하며 따로 기록하지 않고, 묶어 지우는 쪽에는 넣지 않아요).
아무것도 남기지 않아요: 찾은 목록과 검사값은 메모리에만 있고 창을 닫으면 사라져요. 진단 정보에는 개수와 시간만 남아요. 클라우드에만 있는(내려받지 않은) 파일은 열지 않고 「클라우드에만 있어요」로 보여 줘요.
압축 파일 속 파일 이름으로 찾기: 다 찾은 뒤 위쪽 찾기 칸에 낱말을 넣으면 찾은 압축 파일들 안에서 파일 이름을 찾아요. 대소문자는 가리지 않고, 낱말을 여러 개 넣으면 모두 들어간 것만, 「*.pdf」처럼 쓰면 그 모양의 파일 이름만 찾아요. 두 번 누르면 그 압축 파일을 열고 그 파일을 골라 둬요. 압축 파일 안의 압축 파일 속은 보지 않고, 이름까지 암호인 것과 클라우드에만 있는 것은 건너뛰어요. 결과는 1,000개까지 보여 주고 어디에도 저장하지 않아요.
찾은 파일과 두 압축 파일 비교 결과에는 줄마다 파일 종류 아이콘·이름(크게)·폴더(작게)가 보이고, 「위치로 가기」(단추, 줄 두 번 누르기, ↑↓ 로 고른 뒤 Enter)를 누르면 그 압축 파일을 본 창에 열고 그 폴더로 가서 그 파일을 골라 둬요. 비교에서 양쪽에 다 있는 파일은 「왼쪽에서 보기」·「오른쪽에서 보기」 중에서 골라요. 메뉴 도구 › 압축 속 파일 찾기 로 바로 찾을 수도 있어요. 탐색기는 저절로 열리지 않아요. 필요하면 줄을 오른쪽 클릭해 「탐색기에서 폴더 열기」를 골라요(비교 창은 이름 옆 📂 단추도 있어요).
네트워크 폴더(NAS·서버): 「+ 네트워크 폴더」에 \\서버\공유 주소나 연결된 드라이브를 넣으면 서버에 쌓인 백업 압축 파일도 찾아요. 읽기만 하고, 링크는 따라가지 않으며, 연결이 끊긴 곳은 건너뛰고 개수를 알려 줘요. 네트워크 폴더에는 휴지통이 없어서, 확인 창에 지울 개수를 직접 숫자로 입력했을 때만, 그리고 지우기 직전에 풀린 폴더와 CRC 가 모두 맞는 것만 영구히 지워요(기본은 그대로 둠). 맨 위 형식 줄(ZIP·7Z·RAR…)을 누르면 그 형식만 보이고, 오래 걸리는 찾기·판정·비교에는 지난 시간과 이 PC 에서 잰 속도로 가늠한 남은 시간이 나와요. 기본으로는 설정 › 압축 파일 정리의 「NAS·서버 폴더 지우기 막기」가 켜져 있어서 네트워크 폴더의 파일은 찾고 보기만 해요(지우기를 누르면 안내만 나와요). 서버 전체나 공유 맨 위를 고르면 찾기 전에 한 번 물어보고, 네트워크는 하나씩 천천히 읽어요. 상세 모드에서는 폴더 깊이·최대 개수·네트워크 읽기 속도·파일 하나 검사 제한 시간을 바꿀 수 있어요(다른 모드는 기본값으로 찾고, 바꿔 둔 값은 그대로 두었다가 상세 모드에서 다시 써요).
"#;

        for (id, orig, heading) in [
            ("start", ORIG_START, Some(("압축하기", "풀기"))),
            ("pwsplit", ORIG_PW, None),
            ("tidy", ORIG_TIDY, None),
        ] {
            let body = help_section(text, id);
            let blocks =
                parse_readable(&body).unwrap_or_else(|| panic!("{id} 읽기 쉬운 형식이어야 해요"));
            if let Some((a, b)) = heading {
                assert_eq!(blocks.len(), 2, "{id}");
                assert_eq!(blocks[0].heading.as_deref(), Some(a));
                assert_eq!(blocks[1].heading.as_deref(), Some(b));
            } else {
                assert_eq!(blocks.len(), 1, "{id}");
            }
            for block in &blocks {
                assert!(!block.summary.is_empty(), "{id} 요약");
                assert!(block.points.len() >= 3, "{id} 주요 내용");
                assert!(!block.details.is_empty(), "{id} 상세 설명");
                assert!(!block.example.is_empty(), "{id} 예");
            }
            let joined = compact_help(&body);
            for line in orig.lines().filter(|l| !l.is_empty()) {
                assert!(
                    joined.contains(&compact_help(line)),
                    "{id} 빠진 사실: {line}"
                );
            }
        }
    }
}
