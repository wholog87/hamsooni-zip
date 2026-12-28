//! 코어 수 설정의 화면 문구를 한 곳에 모음. 문구가 정해지면 여기만 고치면 된다
//! (12개 언어 파일은 lang/_keys.txt 끝에 새 줄로 덧붙이고, 도움말 88줄도 같이).
use hamsooni_zip::t;

/// 설정 항목 이름
pub(super) fn title() -> String {
    t!("압축에 쓸 코어 수").to_string()
}

/// 항목 이름에 마우스를 올렸을 때
pub(super) fn hover() -> String {
    t!("코어를 많이 쓸수록 빨라지지만, 압축하는 동안 PC 가 느려질 수 있어요. 결과 파일은 코어 수와 상관없이 같아요").to_string()
}

/// 고를 수 있는 위쪽 끝 표시 (예: 「/ 32개」)
pub(super) fn of_max(cap: usize) -> String {
    t!("/ {a0}개", a0 = cap)
}

/// 33 이상일 때 옆에 붙는 표시 (전문가 모드에서만 보임). 결정: 「실험 기능」
pub(super) fn over_tested() -> String {
    t!("실험 기능").to_string()
}

/// 일반·쉬운 모드인데 설정에 33 이상이 적혀 있을 때 회색 한 줄
pub(super) fn capped(stored: u16) -> String {
    t!("설정에 {a0}개가 적혀 있지만 이 모드에서는 32개까지만 써요", a0 = stored)
}

/// 고르는 칸 아래 늘 보이는 회색 한 줄 — 이 PC 의 논리 코어 수.
/// 일반·쉬운 모드인데 32 개를 넘는 PC 면 「일반 모드는 32개까지」를 덧붙임 (복수형은 번역문의 `{a0|…}`)
pub(super) fn this_pc(cores: usize, expert: bool) -> String {
    let mut s = t!("이 PC: 논리 코어 {a0}개", a0 = cores);
    if !expert && cores > hamsooni_zip::settings::THREADS_TESTED as usize {
        s.push(' ');
        s.push_str(t!("(일반 모드는 32개까지, 그 이상은 상세 모드)"));
    }
    s
}
