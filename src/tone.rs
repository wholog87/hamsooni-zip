//! plan2 「햄순이 말투」: 기다리는 순간·잘 끝났을 때·아무것도 없을 때만 귀여운 말. 판단이 필요한 곳(경고·확인·오류·암호
//! 명령줄·영수증·진단)은 늘 평범한 말이라 이 모듈을 거치지 않는다. 귀여운 말 아래에는 늘 사실 한 줄을 따로 보여 준다.
//! 설정에서 「햄순이 말투」를 끄면 모두 평범한 말. 화면 읽기 프로그램에는 늘 평범한 말(`plain`)을 읽어 준다.
use crate::t;
use std::sync::atomic::{AtomicBool, Ordering};

static CUTE: AtomicBool = AtomicBool::new(true);

pub fn set_cute(on: bool) {
    CUTE.store(on, Ordering::Relaxed);
}

pub fn cute() -> bool {
    CUTE.load(Ordering::Relaxed)
}

/// 말투가 바뀌는 순간
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moment {
    /// 정리: 찾는 중
    TidySearching,
    /// 정리: 다 찾음 (개수, 크기 글자)
    TidyFound(usize, String),
    /// 정리: 하나도 없음
    TidyEmpty,
    /// 압축 속 파일 찾기: 찾는 중
    Searching,
    /// 압축 속 파일 찾기: 찾음 (개수)
    Found(usize),
    /// 압축 속 파일 찾기: 없음
    SearchEmpty,
    /// 두 압축 비교: 비교 중
    Comparing,
    /// 두 압축 비교: 같음
    CompareSame,
    /// 결과 크기 가늠하는 중
    Estimating,
    /// 지난 실행의 진단 기록 알림 (개수). 전에는 말투를 꺼도 늘 「햄순이가 놀랐던 것 같아요」
    PriorReports(usize),
    /// 「새 집」 알림 (빌드한 지 몇 달). 귀여운 집 비유가 어색한 언어(NEWHOME_PLAIN_LANGS)는 두 말투 모두 평범한 말. 포터블판에만 있음
    #[cfg(not(feature = "store"))]
    NewHome(i64),
    /// 예약 압축이 예정 시각에 돌지 않았을 때 (창 머리글)
    ScheduleMissed,
    /// 예약 압축 실패 알림 제목 (예약 이름)
    ScheduleFailed(String),
}

/// 「새 집」 안내를 두 말투 모두 같게 쓰는 언어. 둘 다 1659(평범한 「새 집」 문장)를 쓰고,
/// 1660(버전 안내)을 1659에 복사하지 않는다. (2026-12-06: 복사했다가 러시아어 이름 Хамсуни가 빠짐)
pub const NEWHOME_PLAIN_LANGS: &[&str] = &["de", "ru"];

/// 귀여운 말에만 나오는 낱말 (시험 #17: 평범한 말·경고·오류에는 없어야 함)
pub const CUTE_WORDS: &[&str] = &["햄순이가", "해바라기씨", "볼주머니", "두 집"];

/// 탐색기 오른쪽 클릭 메뉴 「이 폴더에서 해바라기씨 찾기」. 귀여운 낱말은 이 파일에만 둔다(시험 #17).
/// 번역 열쇠는 이 한국어 원문 그대로라, 메뉴 글자 파일에서 i18n::tr 로 바꾼다.
pub const TIDY_FIND_MENU: &str = "이 폴더에서 해바라기씨 찾기";
/// 「해바라기씨」 낱말 그대로 (시험 입력 등 tone.rs 밖에서 이 낱말이 필요할 때 씀)
pub const SUNFLOWER_SEED: &str = "해바라기씨";

/// 경고·확인·실패 순간은 말투와 상관없이 늘 평범한 말
fn always_plain(m: &Moment) -> bool {
    matches!(m, Moment::PriorReports(_) | Moment::ScheduleFailed(_))
}

/// 지금 말투로
pub fn say(m: &Moment) -> String {
    if cute() && !always_plain(m) {
        cute_text(m)
    } else {
        plain(m)
    }
}

/// 압축영수증이 다를 때의 제목. 변조 경고라 말투와 상관없이 늘 사실만.
pub fn receipt_differs_title() -> String {
    t!("압축영수증과 달라요 (파일이 바뀌었어요)").into()
}

pub fn is_receipt_differs_title(title: &str) -> bool {
    title == t!("햄순이가 집 안에 수상한 변화를 감지했어요.")
        || title == t!("압축영수증과 달라요 (파일이 바뀌었어요)")
}

pub fn cute_text(m: &Moment) -> String {
    match m {
        Moment::TidySearching => t!("햄순이가 숨겨둔 해바라기씨를 찾고 있어요…").into(),
        Moment::TidyFound(n, size) => t!("해바라기씨 {a0}개를 찾았어요! 모두 {a1}예요", a0 = n, a1 = size),
        Moment::TidyEmpty => t!("숨겨둔 해바라기씨가 없네요. 깔끔해요!").into(),
        Moment::Searching => t!("햄순이가 볼주머니를 뒤지고 있어요…").into(),
        Moment::Found(n) => t!("볼주머니에서 {a0}개를 꺼냈어요!", a0 = n),
        Moment::SearchEmpty => t!("어느 압축 파일에도 없어요").into(),
        Moment::Comparing => t!("햄순이가 두 집을 번갈아 살펴보고 있어요…").into(),
        Moment::CompareSame => t!("두 압축 파일의 내용이 같아요").into(),
        Moment::Estimating => t!("크기를 가늠하는 중…").into(),
        Moment::PriorReports(n) => t!("지난번에 햄순이가 놀랐던 것 같아요. 진단 기록 {a0}개가 있어요", a0 = n),
        #[cfg(not(feature = "store"))]
        Moment::NewHome(m) => crate::newhome::say_cute(*m),
        Moment::ScheduleMissed => t!("예정된 시각에 햄순이가 잠들어 있었어요. 지금 압축할까요?").into(),
        Moment::ScheduleFailed(n) => t!("햄순이가 「{a0}」 예약 압축을 못 했어요", a0 = n),
    }
}

/// 평범한 말 (말투를 껐을 때·화면 읽기 프로그램)
pub fn plain(m: &Moment) -> String {
    match m {
        Moment::TidySearching => t!("압축 파일을 찾는 중…").into(),
        Moment::TidyFound(n, size) => t!("압축 파일 {a0}개를 찾았어요 · 모두 {a1}", a0 = n, a1 = size),
        Moment::TidyEmpty => t!("압축 파일이 없어요").into(),
        Moment::Searching => t!("압축 파일 속에서 찾는 중…").into(),
        Moment::Found(n) => t!("{a0}개 찾았어요", a0 = n),
        Moment::SearchEmpty => t!("어느 압축 파일에도 없어요").into(),
        Moment::Comparing => t!("두 압축 파일을 비교하는 중…").into(),
        Moment::CompareSame => t!("두 압축 파일의 내용이 같아요").into(),
        Moment::Estimating => t!("크기를 가늠하는 중…").into(),
        Moment::PriorReports(n) => t!("지난번 실행 때 문제가 있었어요. 진단 기록 {a0}개가 있어요", a0 = n),
        #[cfg(not(feature = "store"))]
        Moment::NewHome(m) => {
            if NEWHOME_PLAIN_LANGS.contains(&crate::i18n::lang()) {
                crate::newhome::say_cute(*m)
            } else {
                crate::newhome::say_plain(*m)
            }
        }
        Moment::ScheduleMissed => t!("예정 시각에 실행되지 않았어요. 지금 실행할까요?").into(),
        Moment::ScheduleFailed(n) => t!("예약 압축 「{a0}」 실패", a0 = n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 언어·말투는 프로그램 전체 값이라 겹치지 않게 — 언어를 바꾸는 다른 시험과 같은 잠금(crate::i18n::lang_lock)을 씀

    fn is_new_home(_m: &Moment) -> bool {
        #[cfg(not(feature = "store"))]
        {
            matches!(_m, Moment::NewHome(_))
        }
        #[cfg(feature = "store")]
        {
            false
        }
    }

    fn all() -> Vec<Moment> {
        vec![Moment::TidySearching, Moment::TidyFound(3, "1 MB".into()), Moment::TidyEmpty, Moment::Searching, Moment::Found(2), Moment::SearchEmpty, Moment::Comparing, Moment::CompareSame, Moment::Estimating, Moment::PriorReports(2), #[cfg(not(feature = "store"))] Moment::NewHome(6), Moment::ScheduleMissed, Moment::ScheduleFailed("백업".into())]
    }

    /// 12개 언어 모두 — 모든 순간의 두 말투가 번역돼 있고(한국어 원문이 그대로 나오지 않음), 원래 다르게 쓴 순간은 언어마다도 다름
    /// 말투를 끄면 `say` 가 평범한 말. 한국어 원문 기준 귀여운 말에만 있는 낱말이 평범한 말 번역에 그대로 섞이지 않음(햄스터 이름 'Hamsooni' 포함).
    #[test]
    fn tone_all_languages() {
        let _g = crate::i18n::lang_lock();
        let langs: Vec<&str> = std::iter::once("ko").chain(crate::i18n::FILES.iter().map(|(c, _)| *c)).collect();
        assert_eq!(langs.len(), 12);
        for l in &langs {
            crate::i18n::set_lang(l);
            for m in all() {
                crate::i18n::set_lang("ko");
                let (kc, kp) = (cute_text(&m), plain(&m));
                crate::i18n::set_lang(l);
                let (c, p) = (cute_text(&m), plain(&m));
                assert!(!c.is_empty() && !p.is_empty(), "{l} {m:?}");
                if *l != "ko" {
                    assert!(c != kc && p != kp, "{l} {m:?}: 번역 없음");
                }
                if is_new_home(&m) && NEWHOME_PLAIN_LANGS.contains(l) {
                    assert_eq!(c, p, "{l}: 「새 집」은 이 언어에서 늘 평범한 말");
                } else {
                    assert_eq!(kc == kp, c == p, "{l} {m:?}: 귀여운 말/평범한 말 구분이 언어마다 다름");
                }
                if kc != kp {
                    assert!(!p.contains("Hamsooni") && !p.contains("햄순이"), "{l} {m:?}: 평범한 말에 햄스터 이름 — {p}");
                }
                set_cute(false);
                assert_eq!(say(&m), p, "{l}: 말투 끄면 평범한 말");
                set_cute(true);
                if always_plain(&m) {
                    assert_eq!(say(&m), p, "{l} {m:?}: 경고·실패는 늘 평범한 말");
                } else {
                    assert_eq!(say(&m), c);
                }
            }
        }
        crate::i18n::set_lang("ko");
    }

    /// 기본은 귀여운 말투 켬, 이름 제안 켬, 영수증 끔, 코어 수 자동
    #[test]
    fn defaults() {
        let s = crate::settings::Settings::default();
        assert!(s.cute_tone && s.name_suggest && s.receipt == 0 && s.threads == 0);
    }

    /// 시험 #17: 말투를 끄면 귀여운 낱말이 어디에도 없음. 귀여운 낱말은 이 파일 밖 코드에 쓰지 않음(경고·확인·오류에 섞이지 않게)
    #[test]
    fn plain_tone_has_no_cute_words() {
        let _g = crate::i18n::lang_lock();
        for m in all() {
            let p = plain(&m);
            assert!(CUTE_WORDS.iter().all(|w| !p.contains(w)), "{p}");
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("tone.rs") && !p.ends_with("newhome.rs") {
                    // 주석은 화면에 나오지 않으므로 빼고 봄
                    let s: String = std::fs::read_to_string(&p).unwrap().lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| l.split(" // ").next().unwrap_or(l)).collect::<Vec<_>>().join("\n");
                    for w in ["해바라기씨", "볼주머니", "두 집을", "햄순이가"] {
                        assert!(!s.contains(w), "{} 에 '{w}' — 귀여운 말은 tone.rs 에서만 (「새 집」 글은 포터블 전용이라 newhome.rs 에 있음)", p.display());
                    }
                }
            }
        }
        // 영어 번역도 평범한 말에는 귀여운 낱말이 없음
        crate::i18n::set_lang("en");
        for m in all() {
            let p = plain(&m).to_lowercase();
            assert!(!p.contains("sunflower") && !p.contains("cheek") && !p.contains("burrow"), "{p}");
        }
        crate::i18n::set_lang("ko");
    }
}
