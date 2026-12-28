//! 화면 읽기 프로그램(내레이터·NVDA)에 넘기는 이름 다듬기.
//! 단추·글자 앞의 그림 글자(이모지·그림 글꼴·사용자 영역 글자)는 화면 읽기에서 「꾸러미」「자물쇠」처럼 읽혀
//! 말이 길어지거나 이상한 이름이 되므로 빼고, 글자만 남긴다. 화살표(→)·말줄임표(…)는 뜻이 있어 남긴다.
//! 그림 글자만 있는 단추(「×」 닫기 등)는 `spoken` 이 빈 문자열을 돌려주므로 부르는 쪽에서 이름을 따로 단다.

/// 화면 읽기에서 뺄 그림 글자인지
pub fn is_icon(c: char) -> bool {
    matches!(c as u32,
        0xE000..=0xF8FF            // 사용자 영역 (그림 글꼴)
        | 0xF0000..=0x10FFFF       // 보충 사용자 영역
        | 0x1F000..=0x1FAFF        // 이모지·그림 문자
        | 0x2600..=0x27BF          // 여러 기호·딩뱃 (☀ ⚙ ⚠ ✂ ✅ ✏ ✔ ✕ ➕ ➖)
        | 0x2B00..=0x2BFF          // ⬆ ⭐ 등
        | 0x25A0..=0x25FF          // ■ □ ▲ ▼ 등 도형
        | 0x23E9..=0x23FA          // ⏩ ⏳ ⏸ 등
        | 0x2139                   // ℹ
        | 0xFE00..=0xFE0F          // 이모지 모양 고르기
        | 0x200D                   // 이모지 잇기
        | 0x20E3                   // 키캡
    )
}

/// 그림 글자를 빼고 빈칸을 하나로 합친 이름
pub fn spoken(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if is_icon(c) {
            space = true;
            continue;
        }
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// 그림 글자가 있어서 바뀌는지 (바뀔 때만 새 문자열을 만들기 위함)
pub fn needs_cleaning(s: &str) -> bool {
    s.chars().any(is_icon) || s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace) || s.contains("  ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_icons_keeps_words_and_arrows() {
        assert_eq!(spoken("🖥 내 PC"), "내 PC");
        assert_eq!(spoken("📦 a.txt 외 2개 압축"), "a.txt 외 2개 압축");
        assert_eq!(spoken("🔁 a.zip → 다른 형식으로 변환"), "a.zip → 다른 형식으로 변환");
        assert_eq!(spoken("⚙ 설정"), "설정");
        assert_eq!(spoken("⚠️ 주의"), "주의");
        assert_eq!(spoken("\u{E001}열기"), "열기");
        assert_eq!(spoken("👨\u{200D}👩 가족"), "가족");
        assert_eq!(spoken("🔒 옛 방식 암호로 잠갔어요…"), "옛 방식 암호로 잠갔어요…");
        assert_eq!(spoken("⬆"), "");
        assert_eq!(spoken("×"), "×");
        assert_eq!(spoken("Привет 世界 こんにちは 안녕"), "Привет 世界 こんにちは 안녕");
    }

    #[test]
    fn needs_cleaning_only_when_needed() {
        assert!(!needs_cleaning("내 PC"));
        assert!(needs_cleaning("🖥 내 PC"));
        assert!(needs_cleaning("a  b"));
    }
}
