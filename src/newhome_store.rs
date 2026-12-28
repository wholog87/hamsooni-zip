//! 스토어판: 「새 집」 알림은 없다 (스토어가 업데이트한다). 설정 파일 모양을 맞추려고 상태 값만 남긴다.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub first_day: i64,
    pub next_day: i64,
    pub off: bool,
}
