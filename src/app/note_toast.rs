//! 한 줄 안내 (창을 막지 않음): 놓은 파일을 받지 못했을 때 · 다른 창이 압축 파일을 바꿨을 때. 몇 초 뒤 저절로 사라진다.
use super::*;
use std::time::{Duration, Instant, SystemTime};

/// 연 압축 파일의 크기·수정 시각 (밖에서 바뀌었는지 보려고)
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

/// 네트워크 위치는 보지 않는다 (연결이 끊기면 창이 멈출 수 있어서). 못 읽으면 None
pub(super) fn stamp(p: &Path) -> Option<Stamp> {
    if hamsooni_zip::platform::is_network_path(p) {
        return None;
    }
    let m = std::fs::metadata(p).ok()?;
    Some(Stamp { len: m.len(), modified: m.modified().ok() })
}

pub(super) struct NoteToast {
    pub text: String,
    until: Instant,
    /// 「다시 읽기」 단추를 같이 보일지 (압축 파일이 밖에서 바뀌었을 때)
    pub reload: bool,
}

/// 놓은 파일을 받지 못한 까닭
pub(super) enum DropWhy {
    /// 압축·풀기 같은 작업이 돌고 있음
    Busy,
    /// 묻는 창·설정 창·첫 실행 안내가 떠 있음
    Dialog,
}

impl App {
    /// 안내를 띄운다 (이전 안내는 바뀜)
    pub(super) fn note(&mut self, ctx: &egui::Context, text: String, secs: u64, reload: bool) {
        self.note_toast = Some(NoteToast { text, until: Instant::now() + Duration::from_secs(secs), reload });
        ctx.request_repaint();
    }

    pub(super) fn note_drop_ignored(&mut self, ctx: &egui::Context, why: DropWhy) {
        let text = match why {
            DropWhy::Busy => t!("지금 작업 중이라 놓은 파일을 받지 못했어요. 끝난 뒤에 다시 놓아 주세요"),
            DropWhy::Dialog => t!("열려 있는 창이 있어서 놓은 파일을 받지 못했어요. 창을 닫고 다시 놓아 주세요"),
        };
        self.note(ctx, text.to_string(), 5, false);
    }

    /// 창으로 돌아왔을 때(초점을 다시 얻을 때)만 연 압축 파일을 한 번 본다. 다른 창·명령줄이 바꿨으면 「다시 읽기」 안내
    pub(super) fn check_outside_change(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.viewport().focused);
        let gained = focused == Some(true) && self.was_focused != Some(true);
        self.was_focused = focused;
        if !gained || self.job.is_some() {
            return;
        }
        let (Some(l), Some(old)) = (&self.listing, &self.open_stamp) else { return };
        // 지워졌거나 읽지 못하면 여기서는 말하지 않는다 (풀기·열기 때 분명한 안내가 나옴)
        let Some(now) = stamp(&l.path) else { return };
        if now != *old {
            self.open_stamp = Some(now);
            self.trash_offer = None;
            self.note(ctx, t!("이 압축 파일이 다른 곳에서 바뀌었어요. 다시 읽어야 최신 내용이 보여요").to_string(), 0, true);
        }
    }

    pub(super) fn note_toast_ui(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(t) = &self.note_toast else { return };
        if t.until.saturating_duration_since(Instant::now()).is_zero() && !t.reload {
            self.note_toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let (mut close, mut reload) = (false, false);
        // 되돌리기 줄(undo)과 겹치지 않게 그 위로
        let lift = if self.undo.is_some() { -64.0 } else { -16.0 };
        egui::Area::new(egui::Id::new("hz-note-toast")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, lift]).order(egui::Order::Foreground).show(ctx, |ui| {
            let w = (ctx.content_rect().width() - 32.0).clamp(240.0, 560.0);
            egui::Frame::popup(ui.style()).fill(p.card).stroke(egui::Stroke::new(1.0, p.border)).show(ui, |ui| {
                ui.set_max_width(w);
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Label::new(t.text.as_str()).wrap());
                    if t.reload && ui.add(widgets::primary_button(t!("다시 읽기"))).clicked() {
                        reload = true;
                    }
                    if widgets::named(ui.small_button("×"), t!("닫기")).on_hover_text(t!("닫기")).clicked() {
                        close = true;
                    }
                });
            });
        });
        if reload && self.job.is_none() {
            self.note_toast = None;
            if let Some(path) = self.listing.as_ref().map(|l| l.path.clone()) {
                let pw = self.session_pw.clone();
                self.reopen_keep(ctx, path, pw);
            }
        } else if close {
            self.note_toast = None;
        }
    }
}
