//! 화면 문구 번역. 원문(한국어) 문장이 곧 열쇠(gettext 방식)이고, 언어마다 `lang/<코드>.txt` 한 파일.
//! 원문은 `lang/_keys.txt` 에 한 번만 두고, 언어 파일은 같은 줄 순서로 번역만 적는다 (exe 크기 절약).
//! 줄바꿈은 `\n`, 역슬래시는 `\\`. 원문이 바뀌면 `python3 tools/i18n/sync.py` 로 다시 맞춘다.
//! 번역이 없으면 원문(한국어)을 그대로 보여 준다. 명령줄(CLI)은 언어를 바꾸지 않으므로 늘 한국어.
//! exe 에는 텍스트 파일만 들어간다(글꼴은 넣지 않음 — 윈도우 글꼴을 빌려 씀).
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::RwLock;

/// 원문 목록 (한 줄에 하나). build.rs 가 `lang/` 에서 옮겨 오고, 스토어판(`store` 기능)이면 포터블 전용 원문(`lang/_store_drop.txt`)을 뺀다
pub const KEYS: &str = include_str!(concat!(env!("OUT_DIR"), "/lang/_keys.txt"));

/// (코드, 번역 — KEYS 와 같은 줄 순서). 한국어는 원문이라 파일이 없다.
pub const FILES: &[(&str, &str)] = &[
    ("en", include_str!(concat!(env!("OUT_DIR"), "/lang/en.txt"))),
    ("zh-Hans", include_str!(concat!(env!("OUT_DIR"), "/lang/zh-Hans.txt"))),
    ("zh-Hant", include_str!(concat!(env!("OUT_DIR"), "/lang/zh-Hant.txt"))),
    ("ja", include_str!(concat!(env!("OUT_DIR"), "/lang/ja.txt"))),
    ("es", include_str!(concat!(env!("OUT_DIR"), "/lang/es.txt"))),
    ("de", include_str!(concat!(env!("OUT_DIR"), "/lang/de.txt"))),
    ("fr", include_str!(concat!(env!("OUT_DIR"), "/lang/fr.txt"))),
    ("ru", include_str!(concat!(env!("OUT_DIR"), "/lang/ru.txt"))),
    ("pt", include_str!(concat!(env!("OUT_DIR"), "/lang/pt.txt"))),
    ("vi", include_str!(concat!(env!("OUT_DIR"), "/lang/vi.txt"))),
    ("id", include_str!(concat!(env!("OUT_DIR"), "/lang/id.txt"))),
];

struct State {
    code: &'static str,
    map: HashMap<&'static str, &'static str>,
}

static STATE: RwLock<Option<State>> = RwLock::new(None);

/// 시험이 동시에 화면 언어·말투·설정 위치 같은 프로세스 전역 값을 바꾸지 않게 하는 하나뿐인 잠금
/// (lib 시험 실행 파일 안에서 하나뿐. 앱 시험은 app::state_tests::env_lock, tests/ 는 파일마다 자기 잠금 — 실행 파일(프로세스)이 달라 서로 겹치지 않음).
/// 같은 스레드가 이미 잡고 있으면 다시 잡지 않고 통과해 겹쳐 잡아 멈추지 않고, poison 돼도 이어서 돈다. 시험 전용이라 제품 exe 에는 없음.
#[cfg(test)]
pub fn lang_lock() -> LangLock {
    static M: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let held = LANG_LOCK_DEPTH.with(|d| {
        let n = d.get();
        d.set(n + 1);
        n > 0
    });
    let guard = if held { None } else { Some(M.lock().unwrap_or_else(|e| e.into_inner())) };
    LangLock { _guard: guard }
}

#[cfg(test)]
thread_local! {
    static LANG_LOCK_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// `lang_lock` 이 돌려주는 것 — 놓으면 잠금이 풀림 (가장 바깥 것을 놓을 때만 실제로 풂, 다른 스레드로 못 넘김)
#[cfg(test)]
pub struct LangLock {
    _guard: Option<std::sync::MutexGuard<'static, ()>>,
}

#[cfg(test)]
impl Drop for LangLock {
    fn drop(&mut self) {
        LANG_LOCK_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

fn unescape(s: &'static str) -> &'static str {
    if !s.contains('\\') {
        return s;
    }
    // 언어를 바꿀 때만 한 번 (작은 문장들이라 메모리 영향 없음). \n 줄바꿈, \t 탭, \\ 역슬래시
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(o) => { out.push('\\'); out.push(o); } // 옛 파일의 홀수 역슬래시도 열쇠와 맞게 남김
            None => out.push('\\'),
        }
    }
    Box::leak(out.into_boxed_str())
}

fn lines(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty())
}

/// 번역 파일 → (원문, 번역) 목록. 빈 번역은 건너뜀(원문으로 보임)
pub fn parse(text: &'static str) -> Vec<(&'static str, &'static str)> {
    lines(KEYS).zip(lines(text)).filter(|(_, v)| *v != "-").map(|(k, v)| (unescape(k), unescape(v))).collect()
}

/// 지금 쓰는 언어 바꾸기 ("ko" 또는 모르는 코드면 원문)
pub fn set_lang(code: &str) {
    let mut st = STATE.write().unwrap_or_else(|e| e.into_inner());
    if st.as_ref().is_some_and(|s| s.code == code) {
        return;
    }
    *st = FILES.iter().find(|(c, _)| *c == code).map(|(c, text)| State { code: c, map: parse(text).into_iter().collect() });
}

/// 지금 언어 코드 ("ko" = 원문)
pub fn lang() -> &'static str {
    STATE.read().ok().and_then(|s| s.as_ref().map(|s| s.code)).unwrap_or("ko")
}

/// 원문 → 번역 (없으면 원문)
pub fn tr(s: &'static str) -> &'static str {
    match STATE.read() {
        Ok(g) => g.as_ref().and_then(|st| st.map.get(s).copied()).unwrap_or(s),
        Err(_) => s,
    }
}

/// 화면 언어와 상관없이 정한 언어(`code`)로 옮긴 문구 (파일에 적는 글처럼 언어를 따로 고를 때). 없으면 원문
pub fn tr_in(code: &str, key: &'static str) -> String {
    let Some((_, text)) = FILES.iter().find(|(c, _)| *c == code) else { return key.to_string() };
    lines(KEYS)
        .zip(lines(text))
        .find(|(k, v)| *v != "-" && unescape(k) == key)
        .map_or_else(|| key.to_string(), |(_, v)| unescape(v).to_string())
}

/// `{이름}` 자리를 값으로 채운다
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let code = lang();
    let mut out = if code == "en" { en_singular(template, args) } else { template.to_string() };
    for (k, v) in args {
        let val = v.to_string();
        if out.contains(&format!("{{{k}|")) {
            out = plural_forms(&out, k, &val, code);
        }
        out = out.replace(&format!("{{{k}}}"), &val);
    }
    if code == "ko" {
        out = crate::josa::apply_fallbacks(&out);
    }
    out
}

/// 번역문 안의 `{이름|형태1|형태2|형태3}` → 값에 맞는 낱말 하나 (수는 따로 `{이름}` 으로 씀).
/// 러시아어는 1 / 2~4 / 5~ 세 형태(21 → 1형태, 12~14 → 3형태), 프랑스어는 0·1 이 단수, 나머지는 1 만 단수.
/// 값이 수가 아니면 마지막 형태(많을 때). 형태가 모자라면 있는 마지막 것을 씀.
pub fn plural_forms(template: &str, key: &str, value: &str, code: &str) -> String {
    let open = format!("{{{key}|");
    let n: Option<u64> = value.trim().parse().ok();
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(pos) = rest.find(&open) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + open.len()..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[pos..]);
            return out;
        };
        let forms: Vec<&str> = after[..end].split('|').collect();
        out.push_str(forms[plural_index(n, forms.len(), code)]);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// 형태 고르기 (0 = 하나일 때)
pub fn plural_index(n: Option<u64>, forms: usize, code: &str) -> usize {
    let last = forms.saturating_sub(1);
    let Some(n) = n else { return last };
    let i = match code {
        "ru" => {
            let (m10, m100) = (n % 10, n % 100);
            if m10 == 1 && m100 != 11 {
                0
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                1
            } else {
                2
            }
        }
        "fr" => usize::from(n > 1),
        _ => usize::from(n != 1),
    };
    i.min(last)
}

/// 영어에서 값이 1 이면 「1 files」 → 「1 file」 (뒤의 were/are/have 도 맞춤). 다른 언어는 그대로
const EN_PLURALS: &[(&str, &str)] = &[
    ("archives", "archive"), ("items", "item"), ("files", "file"), ("parts", "part"), ("photos", "photo"), ("links", "link"),
    ("formats", "format"), ("folders", "folder"), ("documents", "document"), ("years", "year"), ("videos", "video"), ("songs", "song"),
    ("results", "result"), ("programs", "program"), ("months", "month"), ("levels", "level"), ("groups", "group"),
    ("extensions", "extension"), ("days", "day"), ("characters", "character"), ("bytes", "byte"), ("entries", "entry"),
    ("pieces", "piece"), ("names", "name"), ("errors", "error"), ("copies", "copy"), ("problems", "problem"), ("reports", "report"),
];
const EN_ADJ: &[&str] = &[
    "password-protected", "cloud-only", "already-compressed", "other", "identical", "damaged", "executable", "shortcut", "script",
    "developer", "diagnostic", "crash", "more", "renamed", "skipped", "failed", "moved", "edited", "dropped", "larger", "new", "Mac",
    "hidden", "risky", "locked", "duplicate", "extracted", "selected", "unreadable", "empty", "big", "old", "original", "split",
];

pub fn en_singular(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = template.to_string();
    for (k, v) in args {
        if v.to_string() != "1" {
            continue;
        }
        let ph = format!("{{{k}}} ");
        let mut from = 0;
        while let Some(pos) = out[from..].find(&ph).map(|p| p + from) {
            let start = pos + ph.len();
            let rest = &out[start..];
            let words: Vec<&str> = rest.split(' ').take(7).collect();
            let mut new_rest: Option<String> = None;
            for (wi, w) in words.iter().enumerate().take(3) {
                let core = w.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '-');
                if let Some((_, one)) = EN_PLURALS.iter().find(|(many, _)| *many == core) {
                    let mut ws: Vec<String> = words.iter().map(|x| x.to_string()).collect();
                    ws[wi] = format!("{one}{}", &w[core.len()..]);
                    // 같은 마디 안의 동사 (were → was …), 쉼표·마침표를 넘지 않음
                    if !w[core.len()..].contains([',', '.', '(', ')']) {
                        for x in ws.iter_mut().skip(wi + 1).take(3) {
                            let c = x.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_string();
                            let to = match c.as_str() { "were" => "was", "are" => "is", "have" => "has", "weren't" => "wasn't", "aren't" => "isn't", "don't" => "doesn't", "exist" => "exists", "open" => "opens", _ => "" };
                            if !to.is_empty() {
                                *x = format!("{to}{}", &x[c.len()..]);
                                break;
                            }
                            // 동사 앞에는 부사 하나까지만 (그 밖의 말이 나오면 다른 마디)
                            if !matches!(c.as_str(), "already" | "now" | "all" | "still" | "also") {
                                break;
                            }
                        }
                    }
                    let tail: String = rest.split(' ').skip(words.len()).map(|x| format!(" {x}")).collect();
                    new_rest = Some(ws.join(" ") + &tail);
                    break;
                }
                if !EN_ADJ.contains(&core) {
                    break;
                }
            }
            if let Some(r) = new_rest {
                out = format!("{}{}", &out[..start], r);
            }
            from = start;
        }
    }
    out
}

/// `t!("원문")` → &'static str, `t!("원문 {n}", n = 값)` → String
#[macro_export]
macro_rules! t {
    ($s:literal) => {
        $crate::i18n::tr($s)
    };
    ($s:literal, $($k:ident = $v:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($s), &[$((stringify!($k), &$v as &dyn ::std::fmt::Display)),+])
    };
}

/// 나중에 보여줄 문장으로 저장. 인자 없으면 원문 열쇠 그대로(옛 기록과 같음).
/// 인자가 있으면 `@t\t열쇠\t이름=값…`. 줄바꿈·탭은 띄어쓰기로 바꿈.
pub fn pack(key: &str, args: &[(&str, &str)]) -> String {
    let key = key.replace(['\t', '\n', '\r'], " ");
    if args.is_empty() {
        return key;
    }
    let mut out = String::from("@t\t");
    out.push_str(&key);
    for (k, v) in args {
        out.push('\t');
        out.push_str(k);
        out.push('=');
        out.push_str(&v.replace(['\t', '\n', '\r'], " "));
    }
    out
}

/// 여러 저장 문장을 ` · ` 로 이어 보여 주려고 저장 (`@j\t` + `\x1f` 구분)
pub fn join_packed(parts: &[String]) -> String {
    if parts.len() <= 1 {
        return parts.first().cloned().unwrap_or_default();
    }
    let mut out = String::from("@j\t");
    out.push_str(&parts.iter().map(|p| p.replace('\u{1f}', " ")).collect::<Vec<_>>().join("\u{1f}"));
    out
}

/// 지금 언어로 보여 줌. `@t`/`@j` 는 풀고, 원문 열쇠와 같으면 번역, 그 밖(옛 번역문·경로)은 그대로.
pub fn unpack(stored: &str) -> String {
    if let Some(rest) = stored.strip_prefix("@j\t") {
        return rest.split('\u{1f}').map(unpack).collect::<Vec<_>>().join(" · ");
    }
    if let Some(rest) = stored.strip_prefix("@t\t") {
        let mut it = rest.split('\t');
        let key = it.next().unwrap_or("");
        let mut unpacked: Vec<(String, String)> = Vec::new();
        for p in it {
            if let Some((k, v)) = p.split_once('=') {
                unpacked.push((k.to_string(), unpack(v)));
            }
        }
        let tmpl = tr_s(key);
        let args: Vec<(&str, &dyn Display)> = unpacked.iter().map(|(k, v)| (k.as_str(), v as &dyn Display)).collect();
        return fill(&tmpl, &args);
    }
    tr_s(stored)
}

/// 원문 열쇠이면 지금 언어로, 아니면 그대로 (`tr` 과 같으나 정적 수명이 필요 없음)
pub fn tr_s(s: &str) -> String {
    match STATE.read() {
        Ok(g) => g.as_ref().and_then(|st| st.map.get(s).copied()).unwrap_or(s).to_string(),
        Err(_) => s.to_string(),
    }
}

/// 저장용: `tp!("원문")` / `tp!("원문 {n}", n = 값)`
#[macro_export]
macro_rules! tp {
    ($s:literal) => {
        $crate::i18n::pack($s, &[])
    };
    ($s:literal, $($k:ident = $v:expr),+ $(,)?) => {{
        let args = [$((stringify!($k), ($v).to_string())),+];
        $crate::i18n::pack($s, &args.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>())
    }};
}

/// 번역 문장의 `<<강조>>` 표를 떼고, 보여줄 글과 강조 구간(바이트 범위)을 돌려준다.
/// 표가 없으면(번역이 표를 빠뜨린 경우) 문장 전체를 강조한다.
/// 첫 문장만 강조하는 폴백은 쓰지 않는다: 이 경고는 많은 언어에서 영구 삭제 뜻이 둘째 문장에 있다.
pub fn split_emph(s: &str) -> (String, Vec<(usize, usize)>) {
    let mut out = String::new();
    let mut spans = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("<<") {
        let Some(j) = rest[i + 2..].find(">>") else { break };
        out.push_str(&rest[..i]);
        let start = out.len();
        out.push_str(&rest[i + 2..i + 2 + j]);
        spans.push((start, out.len()));
        rest = &rest[i + 2 + j + 2..];
    }
    out.push_str(rest);
    if spans.is_empty() && !out.is_empty() {
        spans.push((0, out.len()));
    }
    (out, spans)
}

/// `<<강조>>` 표만 떼고 문장 글자는 그대로 둔다.
pub fn strip_emph(s: &str) -> String {
    split_emph(s).0
}

/// `<<강조>>` 표 안의 글자. 표가 없으면 빈 목록(문장 전체 폴백은 넣지 않음).
pub fn emph_inners(s: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("<<") {
        let Some(j) = rest[i + 2..].find(">>") else { break };
        v.push(rest[i + 2..i + 2 + j].to_string());
        rest = &rest[i + 2 + j + 2..];
    }
    v
}

#[cfg(test)]
mod tests {
    /// 모든 언어 파일의 줄 수가 원문 목록과 같아야 함 (sync.py 를 돌렸는지)
    #[test]
    fn every_language_has_every_line() {
        let n = super::lines(super::KEYS).count();
        assert!(n > 100);
        for (code, text) in super::FILES {
            assert_eq!(super::lines(text).count(), n, "{code}: 줄 수가 원문과 다름 — tools/i18n/sync.py");
            assert!(!text.lines().any(|l| l == "-"), "{code}: 번역 안 된 줄(-)이 있음");
        }
    }

    use super::*;

    fn placeholders(s: &str) -> Vec<String> {
        // `{a0|форма|…}` 는 복수 형태 — 자리 이름만 보고, 같은 자리가 여러 번 나와도 하나로
        let mut v: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(a, _)| a.split('|').next().unwrap_or("").to_string())).collect();
        v.sort();
        v.dedup();
        v
    }

    /// 모든 언어 파일: 형식이 맞고, 원문의 {자리}가 번역에도 똑같이 있고, 영어 이름은 늘 Hamsooni Zip
    #[test]
    fn every_language_file_is_consistent() {
        let en: Vec<_> = parse(FILES[0].1);
        assert!(en.len() > 100, "영어 파일이 비어 있음");
        let mut bad = Vec::new();
        for (code, text) in FILES {
            let entries = parse(text);
            for (k, v) in &entries {
                if placeholders(k) != placeholders(v) {
                    bad.push(format!("{code}: 자리 다름: {k} → {v}"));
                }
                for wrong in ["Hamster Zip", "Hamster Soft", "Hamster Archiver"] {
                    if v.contains(wrong) {
                        bad.push(format!("{code}: 잘못된 이름 {wrong}"));
                    }
                }
            }
            // 영어에 있는 원문은 모든 언어에 있어야 함
            for (k, _) in &en {
                if !entries.iter().any(|(kk, _)| kk == k) {
                    bad.push(format!("{code}: 번역 없음: {k}"));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    }

    #[test]
    fn switch_and_fill() {
        let _lang = lang_lock();
        set_lang("en");
        assert_eq!(lang(), "en");
        set_lang("ko");
        assert_eq!(tr("없는 문장"), "없는 문장");
        assert_eq!(fill("{n}개", &[("n", &3)]), "3개");
    }

    #[test]
    fn english_one_is_singular() {
        let f = |t: &str, n: u32| fill(&en_singular(t, &[("a0", &n)]), &[("a0", &n)]);
        assert_eq!(f("✅ Test passed: all {a0} files were fully test-extracted", 1), "✅ Test passed: all 1 file was fully test-extracted");
        assert_eq!(f("✅ Test passed: all {a0} files were fully test-extracted", 2), "✅ Test passed: all 2 files were fully test-extracted");
        assert_eq!(f("Left out {a0} damaged items (reasons are in the results list).", 1), "Left out 1 damaged item (reasons are in the results list).");
        assert_eq!(f("{a0} password-protected files, others", 1), "1 password-protected file, others");
        assert_eq!(f("📦 {a0} items", 1), "📦 1 item");
        assert_eq!(f("{a0} of {a0} archives", 1), "1 of 1 archive");
        assert_eq!(f("{a0} photos", 0), "0 photos");
        assert_eq!(f("{a0} formats are already opened by Windows.", 1), "1 format is already opened by Windows.");
        assert_eq!(f("{a0} min", 1), "1 min");
        assert_eq!(f("{a0} extensions now open with Hamsooni Zip", 1), "1 extension now opens with Hamsooni Zip");
    }

    #[test]
    fn pack_unpack_translates_at_display_and_keeps_old_text() {
        let _lang = lang_lock();
        let key = "디스크 공간이 모자라요";
        assert_eq!(pack(key, &[]), key);
        let packed = pack("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", &[("a0", "E:")]);
        assert!(packed.starts_with("@t\t"), "{packed}");
        assert!(packed.contains("a0=E:"), "{packed}");
        set_lang("ko");
        assert_eq!(unpack(key), key);
        assert_eq!(unpack(&packed), "저장 위치(E:)가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요");
        set_lang("de");
        let de = unpack(key);
        assert_ne!(de, key, "독일어로 번역돼야 함");
        assert!(!de.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)), "번역에 한글이 남음: {de}");
        let de2 = unpack(&packed);
        assert!(de2.contains("E:"), "{de2}");
        assert!(!de2.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)), "인자 문장에 한글이 남음: {de2}");
        // 이미 독일어로 저장된 옛 문장은 그대로
        assert_eq!(unpack(&de), de);
        // 번역 목록에 없는 옛 한글 문장(경로·사용자 글)은 그대로
        assert_eq!(unpack("저장 폴더를 찾을 수 없어요 (USB가 빠졌나요?)"), "저장 폴더를 찾을 수 없어요 (USB가 빠졌나요?)");
        let joined = join_packed(&[pack(key, &[]), packed]);
        let shown = unpack(&joined);
        assert!(shown.contains(" · "), "{shown}");
        set_lang("ko");
    }

    fn has_hangul(s: &str) -> bool {
        s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
    }

    /// 언어 파일에서 \ 다음에 n, t, \ 가 아니면 열쇠가 안 맞아 원문(한글)이 남는다
    #[test]
    fn lang_files_use_double_backslash_for_a_backslash() {
        let mut bad = Vec::new();
        let mut check = |name: &str, text: &str| {
            for (i, line) in text.lines().enumerate() {
                let b = line.as_bytes();
                let mut j = 0;
                while j < b.len() {
                    if b[j] == b'\\' {
                        if j + 1 >= b.len() || !matches!(b[j + 1], b'n' | b't' | b'\\') {
                            bad.push(format!("{}:{}: 홀수 역슬래시", name, i + 1));
                            break;
                        }
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
            }
        };
        check("_keys", KEYS);
        for (code, text) in FILES {
            check(code, text);
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn keys_with_a_backslash_still_translate() {
        let _lang = lang_lock();
        set_lang("en");
        // 스토어판은 lang/_store_drop.txt 에서 포터블 전용 안내를 빼므로 그 열쇠는 포터블에서만 확인
        #[cfg(not(feature = "store"))]
        {
            let a = crate::t!("• 임시 폴더와 충돌 보고서 (%LOCALAPPDATA%\\HamsooniZip, 포터블이면 exe 옆 폴더)");
            assert!(!has_hangul(a), "제거 안내가 한글로 남음: {a}");
            assert!(a.contains("Temporary") && a.contains("%LOCALAPPDATA%\\HamsooniZip"), "{a}");
        }
        let b = crate::t!("이 이름은 쓸 수 없어요. 비어 있거나 \\ / : * ? \" < > | 가 들어 있어요");
        assert!(!has_hangul(b), "이름 오류가 한글로 남음: {b}");
        assert!(b.contains('\\'), "{b}");
        set_lang("ko");
    }

    #[test]
    fn split_emph_strips_markers_and_keeps_span() {
        let (plain, spans) = super::split_emph("덮어쓰면 원래 파일이 <<영구히 지워지므로>> 덮어쓰기는 할 수 없어요");
        assert_eq!(plain, "덮어쓰면 원래 파일이 영구히 지워지므로 덮어쓰기는 할 수 없어요");
        assert_eq!(spans, vec![(30, 55)]);
        assert_eq!(&plain[spans[0].0..spans[0].1], "영구히 지워지므로");
        assert_eq!(super::strip_emph("앞 <<중간>> 뒤"), "앞 중간 뒤");
    }

    #[test]
    fn split_emph_without_markers_emphasizes_the_whole_string() {
        let s = "이 폴더에는 휴지통이 없어요. 덮어쓰면 원래 파일이 영구히 지워지므로 덮어쓰기는 할 수 없어요";
        let (plain, spans) = super::split_emph(s);
        assert_eq!(plain, s);
        assert_eq!(spans, vec![(0, s.len())]);
    }

    #[test]
    fn permadelete_warn_has_emphasis_markers_in_every_language() {
        let key = super::lines(super::KEYS)
            .find(|l| l.contains("영구히 지워지므로"))
            .expect("경고 원문이 _keys.txt 에 있어야 해요");
        assert!(key.contains("<<영구히 지워지므로>>"), "원문에 <<강조>> 표가 있어야 해요: {key}");
        assert_eq!(
            super::strip_emph(key),
            "이 폴더에는 휴지통이 없어요. 덮어쓰면 원래 파일이 영구히 지워지므로 덮어쓰기는 할 수 없어요"
        );
        let (plain, spans) = super::split_emph(key);
        assert_eq!(spans.len(), 1);
        assert_eq!(&plain[spans[0].0..spans[0].1], "영구히 지워지므로");
        let mut bad = Vec::new();
        for (code, text) in super::FILES {
            let entries = super::parse(text);
            let Some((_, v)) = entries.iter().find(|(k, _)| *k == key) else {
                bad.push(format!("{code}: 번역 없음"));
                continue;
            };
            if !v.contains("<<") || !v.contains(">>") {
                bad.push(format!("{code}: <<강조>> 표 없음: {v}"));
                continue;
            }
            let (plain, spans) = super::split_emph(v);
            if spans.len() != 1 {
                bad.push(format!("{code}: 강조 구간 {spans:?}: {v}"));
            }
            if plain.contains("<<") || plain.contains(">>") {
                bad.push(format!("{code}: 표를 뗀 뒤에 표가 남음: {plain}"));
            }
            if placeholders(key) != placeholders(v) {
                bad.push(format!("{code}: 자리 다름"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn permadelete_emph_span_equals_marked_text_exactly() {
        let key = super::lines(super::KEYS)
            .find(|l| l.contains("<<영구히 지워지므로>>"))
            .expect("경고 원문에 <<강조>> 표가 있어야 해요");
        let want_ko = super::emph_inners(key);
        assert_eq!(want_ko, vec!["영구히 지워지므로".to_string()]);
        let (plain, spans) = super::split_emph(key);
        assert_eq!(spans.len(), 1);
        assert_eq!(&plain[spans[0].0..spans[0].1], "영구히 지워지므로");
        assert_eq!(&plain[spans[0].0..spans[0].1], want_ko[0]);
        let mut bad = Vec::new();
        for (code, text) in super::FILES {
            let entries = super::parse(text);
            let Some((_, v)) = entries.iter().find(|(k, _)| *k == key) else {
                bad.push(format!("{code}: 번역 없음"));
                continue;
            };
            let inners = super::emph_inners(v);
            if inners.is_empty() {
                bad.push(format!("{code}: <<강조>> 표 없음: {v}"));
                continue;
            }
            let (plain, spans) = super::split_emph(v);
            if spans.len() != inners.len() {
                bad.push(format!("{code}: 구간 수 {spans:?} ≠ {inners:?}"));
                continue;
            }
            for ((s, e), want) in spans.iter().zip(&inners) {
                let got = &plain[*s..*e];
                if got != *want {
                    bad.push(format!("{code}: 강조 구간이 표와 다름: {got:?} ≠ {want:?}"));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

}
