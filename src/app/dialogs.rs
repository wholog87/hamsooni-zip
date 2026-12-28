//! 암호 입력 창·완전 제거 창 (app.rs 에서 그대로 옮김)
use super::*;

impl App {

    /// 암호 입력 창 (열기/풀기에서 암호가 필요할 때). 틀리면 다시 묻는다.
    pub(super) fn password_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut ask) = self.ask.take() else { return };
        let mut ok = false;
        let mut cancel = false;
        let mut keep_open = true;
        widgets::dialog(ctx, t!("🔒 암호가 필요해요"), 400.0).open(&mut keep_open).show(ctx, |ui| widgets::dialog_fit_body(ui, |ui| {
            ui.label(match ask.what {
                AskFor::Open(_) => t!("이 압축 파일은 목록을 보려면 암호가 필요해요"),
                AskFor::Extract(_) | AskFor::Batch(..) => t!("풀려면 암호가 필요해요"),
                AskFor::Retry | AskFor::Repair(_) => t!("이 작업을 하려면 압축 파일의 암호가 필요해요"),
            });
            if ask.wrong {
                ui.label(RichText::new(t!("암호가 맞지 않아요. 다시 입력해 주세요")).color(p.danger));
            }
            // 여러 압축 파일 풀기
            let mut batch_info = None;
            if let (AskFor::Batch(path, _), Some(b)) = (&ask.what, &self.batch) {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                batch_info = Some((name, b.queue.len(), b.carried_failed));
            }
            if let Some((name, _, carried)) = &batch_info {
                ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                if *carried {
                    ui.label(RichText::new(t!("앞에서 입력한 암호로는 이 파일이 열리지 않아요")).color(p.subtext));
                }
            }
            let r = widgets::pw_field(ui, &mut ask.input.0, t!("암호"), ui.available_width().min(290.0)).on_hover_text(t!("암호는 저장하지 않고, 이번 실행 동안 메모리에만 두었다가 지워요"));
            // lost_focus는 request_focus보다 먼저 읽어야 한다(순서가 바뀌면 Enter가 먹히지 않음)
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            r.request_focus();
            if let Some((_, rest, _)) = &batch_info {
                if *rest > 0 {
                    if let Some(b) = &mut self.batch {
                        widgets::on_off_row(ui, &mut b.keep_pw, t!("남은 압축 파일 {a0}개에도 이 암호 쓰기", a0 = rest));
                    }
                }
            }
            let a = widgets::dialog_actions(ui, widgets::MainBtn::PrimaryIf(t!("확인"), !ask.input.0.is_empty()), &[], Some(t!("취소")));
            if a.main || (enter && !ask.input.0.is_empty()) {
                ok = true;
            }
            cancel = a.cancel;
        }));
        if ok {
            let secret = ask.input.take_secret();
            match ask.what {
                AskFor::Batch(path, mode) => self.answer_batch_pw(ctx, path, mode, secret),
                AskFor::Open(path) => self.open_path_with(ctx, path, Some(secret)),
                AskFor::Retry => {
                    self.session_pw = Some(secret);
                    self.retry_last(ctx);
                }
                AskFor::Extract(dest) => {
                    self.session_pw = Some(secret);
                    let sel = self.last_sel.clone();
                    self.next_merge = self.last_merge.clone();
                    self.extract_here_sel(ctx, dest, sel);
                }
                AskFor::Repair(path) => {
                    self.session_pw = Some(secret.clone());
                    self.start_repair_with(ctx, path, Some(secret));
                }
            }
        } else if keep_open && !cancel {
            self.ask = Some(ask);
        } else if let AskFor::Batch(path, _) = &ask.what {
            self.batch_pw_cancelled(ctx, path);
        }
    }

    /// 암호 입력을 취소하면 이 파일만 건너뛰고 다음 파일로 (끝났을 때 이유가 전부 이것이면 오류가 아니라 「취소했어요」 안내)
    pub(super) fn batch_pw_cancelled(&mut self, ctx: &egui::Context, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(b) = &mut self.batch {
            b.failed.push((name, t!("암호를 입력하지 않아 건너뛰었어요").into()));
        }
        self.batch_next(ctx);
    }

    /// 여러 압축 파일 풀기에서 암호를 받음: 그 파일부터 다시 (남은 파일에 쓸지는 b.keep_pw)
    pub(super) fn answer_batch_pw(&mut self, ctx: &egui::Context, path: PathBuf, mode: hamsooni_zip::extract::Mode, secret: Secret) {
        if let Some(b) = &mut self.batch {
            b.pw = Some(secret);
            b.pw_typed_for = Some(path.clone());
            b.carried_failed = false;
            b.queue.push_front(BatchItem { path, mode });
        }
        self.batch_next(ctx);
    }
}
