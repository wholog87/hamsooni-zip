//! 고친 압축 파일을 10초 안에 되돌리는 알림 줄 (단추 · Ctrl+Z). 원래 파일은 시간이 지나면 휴지통으로 간다.
use super::*;
use hamsooni_zip::undo::{Hold, WINDOW_SECS};
use std::time::{Duration, Instant};

pub(super) struct UndoToast {
    /// 가장 오래된 원본이 앞에 온다. 두 번째 고치기가 첫 원본을 버리지 않는다.
    holds: Vec<Hold>,
    until: Instant,
}

impl Drop for UndoToast {
    fn drop(&mut self) {
        for h in self.holds.drain(..) {
            h.release();
        }
    }
}

impl App {
    pub(super) fn undo_start(&mut self, h: Option<Hold>) {
        let Some(hold) = h else { return };
        let until = Instant::now() + Duration::from_secs(WINDOW_SECS);
        if let Some(t) = &mut self.undo {
            t.holds.push(hold);
            t.until = until;
        } else {
            self.undo = Some(UndoToast { holds: vec![hold], until });
        }
    }

    pub(super) fn undo_now(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.undo.take() else { return };
        if t.holds.is_empty() {
            return;
        }
        let h = t.holds.remove(0);
        let path = h.archive().to_path_buf();
        for extra in t.holds.drain(..) {
            extra.release();
        }
        match h.restore() {
            Ok(()) => {
                self.after_open = Some(Notice { details: None, kind: NoticeKind::Ok, title: t!("되돌렸어요 ↩").into(), lines: vec![t!("바꾸기 전 압축 파일로 되돌렸어요").into()], reveal: None });
                if self.last_open.as_deref() == Some(path.as_path()) {
                    let pw = self.session_pw.clone();
                    self.reopen_keep(ctx, path, pw);
                }
            }
            Err(e) => self.error(t!("되돌리지 못했어요"), e.to_string()),
        }
    }

    pub(super) fn undo_toast(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(t) = &self.undo else { return };
        let left = t.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.undo = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let mut back = false;
        egui::Area::new(egui::Id::new("hz-undo-toast")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -16.0]).order(egui::Order::Foreground).show(ctx, |ui| {
            let w = (ctx.content_rect().width() - 32.0).clamp(240.0, 560.0);
            egui::Frame::popup(ui.style()).fill(p.card).stroke(egui::Stroke::new(1.0, p.border)).show(ui, |ui| {
                ui.set_max_width(w);
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Label::new(t!("압축 파일을 바꿨어요. 원래 파일은 {a0}초 동안 되돌릴 수 있어요", a0 = left.as_secs() + 1)).wrap());
                    widgets::info_mark(ui, t!("원래 파일은 같은 드라이브에 하드 링크로 잠깐 잡아 둬서 복사하지 않아요.\n시간이 지나거나 앱을 닫으면 휴지통으로 보내요.\n하드 링크를 못 만드는 드라이브(FAT·네트워크 등)에서는 되돌릴 수 없어요"));
                    if ui.add(widgets::primary_button(t!("되돌리기 (Ctrl+Z)"))).clicked() {
                        back = true;
                    }
                });
            });
        });
        if back {
            self.undo_now(ctx);
        }
    }
}
