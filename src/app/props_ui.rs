//! 열어 둔 압축 파일의 정보 창(개수·크기·주석)과 이름 목록 복사.
use super::*;
use hamsooni_zip::model::human_size;
use hamsooni_zip::props;

impl App {
    pub(super) fn props_open(&mut self) {
        if let Some(l) = &self.listing {
            self.props_win = Some(props::collect(l));
        }
    }

    pub(super) fn copy_list(&mut self, ctx: &egui::Context) {
        let Some(l) = &self.listing else { return };
        let only = if self.sel.is_empty() { None } else { Some(&self.sel) };
        let text = props::list_text(&l.entries, only);
        let n = text.lines().count();
        ctx.copy_text(text);
        self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("이름 목록을 복사했어요").into(), lines: vec![t!("{a0}줄이에요. 붙여넣기로 쓸 수 있어요", a0 = n)], reveal: None });
    }

    pub(super) fn props_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(l) = self.listing.clone() else { return };
        let Some(pr) = self.props_win.take() else { return };
        let mut open = true;
        let mut close = false;
        widgets::dialog(ctx, t!("압축 파일 정보"), 480.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            let name = l.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = l.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
            egui::Grid::new("props_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    ui.label(RichText::new(k).color(p.subtext));
                    ui.add(egui::Label::new(v).wrap());
                    ui.end_row();
                };
                row(ui, t!("이름"), name);
                ui.label(RichText::new(t!("위치")).color(p.subtext));
                ui.add(egui::Label::new(widgets::path_rich(dir)).wrap());
                ui.end_row();
                row(ui, t!("형식"), l.kind.label().to_string());
                row(ui, t!("들어 있는 것"), t!("파일 {a0}개 · 폴더 {a1}개", a0 = pr.files, a1 = pr.folders));
                row(ui, t!("풀었을 때 크기"), human_size(pr.unpacked));
                row(ui, t!("압축 파일 크기"), human_size(pr.packed));
                if pr.encrypted > 0 {
                    row(ui, t!("암호"), t!("암호로 잠긴 파일 {a0}개", a0 = pr.encrypted));
                }
            });
            if pr.unknown_size > 0 {
                ui.add(egui::Label::new(RichText::new(t!("크기를 모르는 파일 {a0}개는 뺀 크기예요", a0 = pr.unknown_size)).small().color(p.subtext)).wrap());
            }
            ui.add_space(4.0);
            ui.label(RichText::new(t!("주석")).color(p.subtext));
            match &pr.comment {
                Some(c) => {
                    egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                        ui.add(egui::Label::new(c.as_str()).wrap());
                    });
                }
                None => {
                    ui.label(RichText::new(t!("주석이 없어요")).color(p.subtext));
                }
            }
            let a = widgets::dialog_actions(ui, widgets::MainBtn::None, &[], Some(t!("닫기")));
            close = a.cancel;
        }));
        if open && !close {
            self.props_win = Some(pr);
        }
    }
}
