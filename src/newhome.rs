//! 「새 집」 알림 — 무설치판(GitHub exe)은 스스로 업데이트하지 않고 통신도 안 하므로
//! exe 에 박힌 빌드 날짜에서 6개월이 지나면 공식 GitHub 릴리스 페이지를 한 번 들러 보라고 권한다.
//! - Microsoft Store 판(빌드 때 `store` 기능, 또는 실행 중 MSIX 꾸러미 안)은 스토어가 알아서 업데이트하므로 끈다.
//! - 프로그램을 켰을 때·작업이 끝난 뒤에만 계산 (작업 중에는 안 뜸). 처음 실행한 날에는 안 뜸.
//! - PC 시계가 빌드 날짜보다 앞서거나 10년 넘게 뒤면 시계가 틀린 것으로 보고 안 띄움.
//! - 「가볼래요」는 기본 브라우저로 릴리스 페이지를 열기만 함 (프로그램의 네트워크 연결은 그대로 0).
//! - 「다음에」= 30일 뒤에 다시, 「6개월 동안 묻지 않기」= 182일 뒤에 다시 (영원히 끄지 않음).
//!   「가볼래요」를 누른 뒤에도 30일 동안 다시 묻지 않음. 새 빌드는 늘 자기 빌드 날짜부터 6개월을 다시 센다.
//! - 예전 「다시 묻지 않기」(newhome_off=1)는 켤 때 `migrate` 가 「오늘부터 6개월 미룸」으로 바꾼다.

/// 공식 GitHub 릴리스 주소.
pub const RELEASES_URL: &str = "https://github.com/wholog87/hamsooni-zip/releases";

/// 배포 주소가 정해졌는지. 자리 표시가 남아 있으면 「새 집」 카드와 「가볼래요」·링크를 아예 쓰지 않는다
/// (남이 먼저 그 이름을 만들 수 있으므로 자리 표시 주소는 절대 열지 않음).
pub fn url_ready() -> bool {
    !RELEASES_URL.contains("SET-BEFORE-RELEASE")
}

/// 빌드 날짜 (YYYY-MM-DD). build.rs 가 마지막 커밋 날짜로 넣음 (HZ_BUILD_DATE 로 줄 수 있음 → 재현 빌드 그대로)
pub const BUILD_DATE: &str = env!("HZ_BUILD_DATE");

/// 몇 날 뒤에 처음 묻나 (약 6개월)
pub const FIRST_AFTER_DAYS: i64 = 182;
/// 「다음에」를 누르면 며칠 뒤에
pub const LATER_DAYS: i64 = 30;
/// 「6개월 동안 묻지 않기」를 누르면 며칠 뒤에
pub const SNOOZE_DAYS: i64 = 182;
/// 이보다 더 지나면 시계가 틀렸다고 봄 (10년)
pub const CLOCK_SANE_DAYS: i64 = 3653;

/// 1970-01-01 부터 센 날 (그레고리력)
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// "YYYY-MM-DD" → 날 번호
pub fn parse_day(s: &str) -> Option<i64> {
    let mut it = s.trim().split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(2000..=9999).contains(&y) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

pub fn build_day() -> Option<i64> {
    parse_day(BUILD_DATE)
}

/// 오늘 (이 PC 시간대)
pub fn today() -> i64 {
    let (y, m, d) = crate::compress::today();
    days_from_civil(y as i64, m as u32, d as u32)
}

/// 무설치판인가 (스토어판이면 false)
pub fn is_portable() -> bool {
    crate::edition::portable()
}

/// 알림 상태 (설정 파일에 이 PC 것으로만 적힘, 설정 내보내기에는 안 들어감)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// 처음 실행한 날 (0 = 모름)
    pub first_day: i64,
    /// 이 날부터 다시 물어도 됨 (0 = 제한 없음)
    pub next_day: i64,
    /// 예전 판의 「다시 묻지 않기」 (읽기만 함 — 켤 때 `migrate` 로 6개월 미룸으로 바뀜)
    pub off: bool,
}

/// 예전 「다시 묻지 않기」를 「오늘부터 6개월 미룸」으로 (바뀌었으면 true)
pub fn migrate(st: &mut State, today: i64) -> bool {
    if !st.off {
        return false;
    }
    st.off = false;
    st.next_day = st.next_day.max(today + SNOOZE_DAYS);
    true
}

/// 지금 알려도 되나 (순수 함수 — 시험용)
pub fn due(today: i64, build: Option<i64>, st: &State, portable: bool) -> bool {
    let Some(b) = build else { return false };
    portable
        && st.first_day > 0
        && today != st.first_day
        && today >= b
        && today - b <= CLOCK_SANE_DAYS
        && today - b >= FIRST_AFTER_DAYS
        && today >= st.next_day
}

/// 「새 집」 알림 글 (귀여운 말투 / 평범한 말투)
pub fn say_cute(months: i64) -> String {
    crate::t!("햄순이가 이 집에 산 지 {a0}개월 됐어요. 새 집이 나왔나 가볼까요?", a0 = months)
}

pub fn say_plain(months: i64) -> String {
    crate::t!("이 버전은 {a0}개월 전에 만들어졌어요. 새 버전이 나왔는지 확인해 보세요", a0 = months)
}

/// 지금 이 실행에서 알릴까
pub fn due_now(st: &State) -> bool {
    due(today(), build_day(), st, is_portable())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// 가볼래요 (브라우저로 열기)
    Visit,
    /// 다음에 (30일 뒤)
    Later,
    /// 6개월 동안 묻지 않기 (예전 이름 「다시 묻지 않기」— 이제 영원히 끄지 않음)
    Never,
}

/// 고른 뒤의 상태
pub fn apply(st: &State, c: Choice, today: i64) -> State {
    let mut s = *st;
    match c {
        Choice::Visit | Choice::Later => s.next_day = today + LATER_DAYS,
        Choice::Never => {
            s.off = false;
            s.next_day = today + SNOOZE_DAYS;
        }
    }
    s
}

/// 빌드한 지 몇 달 (알림 글에 씀, 6 이상)
pub fn months_since_build(today: i64, build: i64) -> i64 {
    ((today - build) / 30).max(6)
}

/// 기본 브라우저로 릴리스 페이지 열기 (프로그램 자신은 연결하지 않음 — 탐색기/xdg-open 에 주소만 넘김)
pub fn open_releases() {
    if !url_ready() {
        return;
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(RELEASES_URL).spawn();
    }
    #[cfg(not(windows))]
    {
        if std::env::var_os("HZ_NO_BROWSER").is_none() {
            let _ = std::process::Command::new("xdg-open").arg(RELEASES_URL).spawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(first: i64) -> State {
        State { first_day: first, next_day: 0, off: false }
    }

    #[test]
    fn civil_days_known_values() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11017);
        assert_eq!(parse_day("2026-11-17"), Some(days_from_civil(2026, 11, 17)));
        assert_eq!(parse_day("2026-13-01"), None);
        assert_eq!(parse_day("nope"), None);
        assert!(build_day().is_some(), "빌드 날짜가 exe 에 박혀 있어야 함: {BUILD_DATE}");
    }

    #[test]
    fn six_months_after_build_not_before() {
        let b = parse_day("2026-11-17").unwrap();
        let s = st(b);
        assert!(!due(b + 100, Some(b), &s, true));
        assert!(!due(b + FIRST_AFTER_DAYS - 1, Some(b), &s, true));
        assert!(due(b + FIRST_AFTER_DAYS, Some(b), &s, true));
        assert!(due(b + 400, Some(b), &s, true));
    }

    #[test]
    fn store_build_never() {
        let b = 20000;
        assert!(!due(b + 300, Some(b), &st(b), false));
    }

    #[test]
    fn bad_clock_skips() {
        let b = 20000;
        assert!(!due(b - 1, Some(b), &st(b - 10), true), "시계가 빌드보다 앞");
        assert!(!due(b + CLOCK_SANE_DAYS + 1, Some(b), &st(b), true), "10년 넘게 뒤");
        assert!(due(b + CLOCK_SANE_DAYS, Some(b), &st(b), true));
        assert!(!due(b + 300, None, &st(b), true), "빌드 날짜 모름");
    }

    #[test]
    fn never_on_first_run_day_or_unknown_first_day() {
        let b = 20000;
        assert!(!due(b + 300, Some(b), &st(b + 300), true), "처음 실행한 날");
        assert!(due(b + 301, Some(b), &st(b + 300), true), "다음 날부터");
        assert!(!due(b + 300, Some(b), &st(0), true), "처음 실행한 날을 모르면 (옛 설정) 오늘을 첫날로 적고 오늘은 안 뜸");
    }

    #[test]
    fn later_waits_30_days_never_stops() {
        let b = 20000;
        let t = b + 200;
        let s = apply(&st(b), Choice::Later, t);
        assert!(!due(t, Some(b), &s, true));
        assert!(!due(t + LATER_DAYS - 1, Some(b), &s, true));
        assert!(due(t + LATER_DAYS, Some(b), &s, true));
        let v = apply(&st(b), Choice::Visit, t);
        assert!(!due(t + 1, Some(b), &v, true));
    }

    #[test]
    fn snooze_is_six_months_not_forever() {
        let b = 20000;
        let t = b + 200;
        let n = apply(&st(b), Choice::Never, t);
        assert!(!n.off, "영원히 끄지 않음");
        assert!(!due(t + 1, Some(b), &n, true));
        assert!(!due(t + LATER_DAYS, Some(b), &n, true), "「다음에」 30일보다 길게");
        assert!(!due(t + SNOOZE_DAYS - 1, Some(b), &n, true));
        assert!(due(t + SNOOZE_DAYS, Some(b), &n, true), "6개월(182일) 뒤 다시");
        // 다시 미루면 또 6개월
        let n2 = apply(&n, Choice::Never, t + SNOOZE_DAYS);
        assert!(!due(t + SNOOZE_DAYS + 100, Some(b), &n2, true));
        assert!(due(t + 2 * SNOOZE_DAYS, Some(b), &n2, true));
    }

    #[test]
    fn newer_build_counts_from_its_own_date() {
        // 미룬 날이 지났어도 새 빌드는 자기 빌드 날짜부터 6개월이 지나야 알림
        let old_b = 20000;
        let t = old_b + 200;
        let n = apply(&st(old_b), Choice::Never, t);
        let new_b = t + SNOOZE_DAYS + 10; // 미룸이 끝난 뒤에 나온 새 빌드
        assert!(!due(new_b + 1, Some(new_b), &n, true));
        assert!(!due(new_b + FIRST_AFTER_DAYS - 1, Some(new_b), &n, true));
        assert!(due(new_b + FIRST_AFTER_DAYS, Some(new_b), &n, true));
    }

    #[test]
    fn old_never_flag_becomes_six_month_snooze() {
        let b = 20000;
        let t = b + 400;
        let mut s = State { first_day: b, next_day: 0, off: true };
        assert!(migrate(&mut s, t));
        assert!(!s.off);
        assert_eq!(s.next_day, t + SNOOZE_DAYS);
        assert!(!due(t + SNOOZE_DAYS - 1, Some(b), &s, true));
        assert!(due(t + SNOOZE_DAYS, Some(b), &s, true));
        assert!(!migrate(&mut s, t + 1), "두 번 바꾸지 않음");
        // 더 늦은 미룸 날은 그대로 둠
        let mut s2 = State { first_day: b, next_day: t + 999, off: true };
        migrate(&mut s2, t);
        assert_eq!(s2.next_day, t + 999);
    }

    #[test]
    fn release_url_is_official_and_ready() {
        assert_eq!(RELEASES_URL, "https://github.com/wholog87/hamsooni-zip/releases");
        assert!(RELEASES_URL.starts_with("https://github.com/") && RELEASES_URL.ends_with("/releases"));
        assert!(!RELEASES_URL.contains("SET-BEFORE-RELEASE"), "자리 표시 주소가 다시 들어오면 안 돼요");
        // 실제 주소가 정해졌으니 「새 집」 카드·링크를 쓸 수 있음
        assert!(url_ready());
    }

    #[test]
    fn this_dev_build_is_portable() {
        assert!(is_portable(), "개발·무설치 빌드는 무설치판으로 봐야 함");
    }
}
