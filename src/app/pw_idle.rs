//! 「이번 실행 동안 기억」한 암호를 15분 동안 쓰지 않으면 잊는다.
//! 쓰는 중(작업 중)에는 지우지 않고, 마우스·키보드 입력이 있으면 시간을 다시 센다.
use super::*;
use std::time::{Duration, Instant};

pub(super) const PW_IDLE: Duration = Duration::from_secs(15 * 60);

impl App {
    fn holds_pw(&self) -> bool {
        self.session_pw.is_some() || self.listing.as_ref().is_some_and(|l| l.password.is_some())
    }

    /// 매 프레임: 입력이 있으면 시간 초기화, 오래 쓰지 않았으면 암호를 지우고 알림
    pub(super) fn pw_idle_tick(&mut self, ctx: &egui::Context, now: Instant) {
        let active = ctx.input(|i| !i.events.is_empty() || i.pointer.any_down()) || self.job.is_some();
        if active || !self.holds_pw() {
            self.pw_last_use = now;
        }
        if !self.holds_pw() {
            return;
        }
        let idle = now.saturating_duration_since(self.pw_last_use);
        if idle < PW_IDLE {
            ctx.request_repaint_after(PW_IDLE - idle);
            return;
        }
        self.session_pw = None;
        // 목록을 다른 곳(미리 보기 등)도 쥐고 있으면 지금은 못 지움 → 알리지 않고 5초 뒤 다시 시도 (지웠다고 거짓으로 알리지 않음)
        if let Some(l) = self.listing.as_mut() {
            if l.password.is_some() {
                match std::sync::Arc::get_mut(l) {
                    Some(a) => a.password = None,
                    None => {
                        ctx.request_repaint_after(Duration::from_secs(5));
                        return;
                    }
                }
            }
        }
        self.pw_last_use = now;
        self.set_notice(Notice {
            details: None,
            kind: NoticeKind::Info,
            title: t!("기억한 암호를 지웠어요").into(),
            lines: vec![t!("15분 동안 쓰지 않아서 이번 실행 동안 기억한 암호를 지웠어요. 다시 열거나 풀 때 암호를 넣어 주세요").into()],
            reveal: None,
        });
    }
}
