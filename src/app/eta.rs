//! 남은 시간 가늠 (오래된 PC·하드디스크에서 기다리는 사람을 위해).
//! 이 PC 에서 실제로 잰 처리 속도(부드럽게 평균)로만 계산하고, 처음 몇 초는 「계산 중…」.

use hamsooni_zip::t;
use std::time::Instant;

/// 처음 이만큼은 속도가 흔들려서 남은 시간을 보여 주지 않음
const WARMUP_SECS: f64 = 3.0;
/// 속도를 다시 재는 간격
const SAMPLE_SECS: f64 = 0.5;

#[derive(Clone, Debug)]
pub(crate) struct Eta {
    start: Instant,
    last_t: f64,
    last_done: f64,
    rate: Option<f64>,
}

impl Default for Eta {
    fn default() -> Self {
        Self::new()
    }
}

impl Eta {
    pub(crate) fn new() -> Self {
        Eta { start: Instant::now(), last_t: 0.0, last_done: 0.0, rate: None }
    }

    /// 화면 시험용: `secs` 초 전에 시작해 초당 `rate` 로 하고 있는 것처럼
    pub(crate) fn fake(secs: f64, rate: f64) -> Self {
        let start = Instant::now().checked_sub(std::time::Duration::from_secs_f64(secs)).unwrap_or_else(Instant::now);
        Eta { start, last_t: secs, last_done: rate * secs, rate: Some(rate) }
    }

    pub(crate) fn elapsed(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// 지금까지 `done` 만큼 했을 때 속도를 고침 (매 화면 불러도 됨)
    pub(crate) fn feed(&mut self, done: u64) {
        self.feed_at(self.elapsed(), done);
    }

    fn feed_at(&mut self, t: f64, done: u64) {
        let dt = t - self.last_t;
        if dt < SAMPLE_SECS {
            return;
        }
        let d = done as f64;
        let inst = ((d - self.last_done) / dt).max(0.0);
        // 지수 평균 (갑자기 빨라지거나 느려져도 숫자가 크게 튀지 않게). 처음 값은 전체 평균
        self.rate = Some(match self.rate {
            None => if t > 0.0 { d / t } else { inst },
            Some(r) => r * 0.7 + inst * 0.3,
        });
        self.last_t = t;
        self.last_done = d;
    }

    /// 남은 초 (아직 모르면 None)
    pub(crate) fn remaining_secs(&self, done: u64, total: u64) -> Option<f64> {
        self.remaining_at(self.elapsed(), done, total)
    }

    fn remaining_at(&self, t: f64, done: u64, total: u64) -> Option<f64> {
        if t < WARMUP_SECS || done == 0 || total == 0 {
            return None;
        }
        let r = self.rate.filter(|r| *r > 0.0)?;
        Some(total.saturating_sub(done) as f64 / r)
    }

    /// 「0:42 지남 · 약 3분 남았어요」 (total 을 모르면 지난 시간만)
    pub(crate) fn line(&mut self, done: u64, total: u64) -> String {
        self.feed(done);
        let el = t!("{a0} 지남", a0 = clock(self.elapsed()));
        if total == 0 {
            return el;
        }
        format!("{el} · {}", left_text(self.remaining_secs(done, total)))
    }
}

/// 「m:ss」 (한 시간 넘으면 「h:mm:ss」)
pub(crate) fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// 대충 말한 남은 시간 (초는 5초 단위, 분은 올림, 두 시간 넘으면 시간)
pub(crate) fn left_text(rem: Option<f64>) -> String {
    match rem {
        None => t!("계산 중…").to_string(),
        Some(s) if s < 60.0 => t!("약 {a0}초 남았어요", a0 = (((s / 5.0).ceil() as u64) * 5).max(5)),
        Some(s) if s < 7200.0 => t!("약 {a0}분 남았어요", a0 = (s / 60.0).ceil() as u64),
        Some(s) => t!("약 {a0}시간 남았어요", a0 = (s / 3600.0).round() as u64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmup_then_steady_rate_gives_close_estimate() {
        let mut e = Eta::new();
        // 초당 10개씩, 1000개
        for i in 1..=20 {
            let t = i as f64 * 0.5;
            e.feed_at(t, (t * 10.0) as u64);
            if t < WARMUP_SECS {
                assert!(e.remaining_at(t, (t * 10.0) as u64, 1000).is_none(), "처음 몇 초는 계산 중");
            }
        }
        let rem = e.remaining_at(10.0, 100, 1000).unwrap();
        assert!((rem - 90.0).abs() < 5.0, "{rem}");
        // 속도가 반으로 떨어지면 남은 시간이 점점 늘어남 (한 번에 튀지 않음)
        let mut d = 100.0;
        let mut prev = rem;
        for i in 1..=10 {
            d += 2.5;
            let t = 10.0 + i as f64 * 0.5;
            e.feed_at(t, d as u64);
            let r = e.remaining_at(t, d as u64, 1000).unwrap();
            assert!((r - prev).abs() < 30.0, "크게 튀지 않음 {prev} -> {r}");
            prev = r;
        }
        assert!(prev > 120.0 && prev < 200.0, "{prev}");
    }

    #[test]
    fn texts() {
        let _lang = crate::app::state_tests::env_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        hamsooni_zip::i18n::set_lang("ko");
        assert_eq!(clock(65.0), "1:05");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(left_text(None), "계산 중…");
        assert_eq!(left_text(Some(12.0)), "약 15초 남았어요");
        assert_eq!(left_text(Some(61.0)), "약 2분 남았어요");
        assert_eq!(left_text(Some(3.0 * 3600.0)), "약 3시간 남았어요");
    }
}
