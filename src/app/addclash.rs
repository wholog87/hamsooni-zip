//! 압축 파일에 넣을 때 같은 이름이 있으면 덮어쓰기 / 건너뛰기 / 둘 다 두기를 묻는다.
use super::*;
use hamsooni_zip::modify::{AddChoice, AddExisting};
use std::collections::HashMap;

pub(super) struct AddClashAsk {
    pub(super) inputs: Vec<PathBuf>,
    pub(super) prefix: String,
    pub(super) list: Vec<String>,
    pub(super) idx: usize,
    pub(super) each: HashMap<String, AddChoice>,
    pub(super) all: bool,
}

impl App {
    pub(super) fn start_add(&mut self, ctx: &egui::Context, inputs: Vec<PathBuf>, prefix: String) {
        let Some(l) = self.listing.clone() else { return };
        if let Some(r) = self.modify_block_reason() {
            self.error(t!("이 압축 파일은 고칠 수 없어요"), r);
            return;
        }
        let plain = self.modify_plain;
        let clean_info = if !plain { self.settings.clean_opts() } else { hamsooni_zip::cleaninfo::CleanOpts::NONE };
        let o = hamsooni_zip::compress::CompressOptions { method: hamsooni_zip::compress::Method::Deflate, level: hamsooni_zip::compress::Level::Normal, clean_info, fast: self.settings.fast, keep_compressed: self.settings.keep_compressed, ..Default::default() };
        match hamsooni_zip::modify::add_clash_names(&l, &inputs, &prefix, &o, &hamsooni_zip::model::Control::new()) {
            Ok(list) if !list.is_empty() => {
                self.add_ask = Some(AddClashAsk { inputs, prefix, list, idx: 0, each: HashMap::new(), all: false });
            }
            Ok(_) => self.start_modify(ctx, hamsooni_zip::modify::Op::Add { inputs, prefix, existing: AddExisting::Replace }),
            Err(e) => self.error(t!("넣지 못했어요"), e.to_string()),
        }
    }

    pub(super) fn add_clash_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut m) = self.add_ask.take() else { return };
        let n = m.list.len();
        let name = m.list.get(m.idx).cloned().unwrap_or_default();
        let mut pick: Option<AddChoice> = None;
        let mut stop = false;
        let mut open = true;
        widgets::dialog(ctx, t!("같은 이름의 파일이 있어요"), 580.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_body(ui, |ui| {
                ui.label(RichText::new(t!("{a0} / {a1}", a0 = m.idx + 1, a1 = n)).color(p.subtext));
                ui.add(egui::Label::new(RichText::new(&name).strong()).wrap());
                if n - m.idx > 1 {
                    widgets::on_off_row(ui, &mut m.all, t!("남은 {a0}개 모두 똑같이", a0 = n - m.idx));
                }
                let a = widgets::dialog_actions_with(
                    ui,
                    widgets::MainBtn::Primary(t!("둘 다 두기")),
                    &[(t!("건너뛰기"), true), (t!("덮어쓰기"), true)],
                    Some(t!("넣기 그만두기")),
                    widgets::DialogActionOpts {
                        main_hover: Some(t!("새 파일 이름 끝에 (2) 를 붙여요")),
                        extra_hover: &[
                            Some(t!("원래 파일을 그대로 두고 새로 고른 파일은 넣지 않아요")),
                            Some(t!("압축 파일 안의 원래 파일을 새 파일로 바꿔요")),
                        ],
                        ..Default::default()
                    },
                );
                if a.main {
                    pick = Some(AddChoice::KeepBoth);
                } else if a.extra == Some(0) {
                    pick = Some(AddChoice::Skip);
                } else if a.extra == Some(1) {
                    pick = Some(AddChoice::Replace);
                }
                if a.cancel {
                    stop = true;
                }
            })
        });
        if stop || !open {
            return;
        }
        let Some(r) = pick else {
            self.add_ask = Some(m);
            return;
        };
        let existing = if m.all {
            match r {
                AddChoice::KeepBoth => AddExisting::KeepBoth,
                AddChoice::Skip => AddExisting::Skip,
                AddChoice::Replace => AddExisting::Replace,
            }
        } else {
            m.each.insert(name.to_lowercase(), r);
            m.idx += 1;
            if m.idx < n {
                self.add_ask = Some(m);
                return;
            }
            AddExisting::Each(m.each)
        };
        self.start_modify(ctx, hamsooni_zip::modify::Op::Add { inputs: m.inputs, prefix: m.prefix, existing });
    }
}
