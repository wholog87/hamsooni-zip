//! 압축 파일 안에서 이름 바꾸기(F2)와 「번호 맞추기」. 내용은 다시 압축하지 않고 이름만 바꾼다.
use super::*;
use hamsooni_zip::browse::parent_of;
use hamsooni_zip::modify::{bad_leaf_name, Op};

pub(super) enum RenameUi {
    One { path: String, text: String, focus: bool },
    Renumber { items: Vec<(String, String)> },
}

fn leaf(p: &str) -> &str {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or(p)
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") }
}

/// 이름의 첫 숫자 덩어리를 가장 긴 덩어리 폭에 맞춰 앞을 0으로 채운 새 이름들 (바뀌는 것만)
pub(super) fn renumber_plan(paths: &[String]) -> Vec<(String, String)> {
    let runs: Vec<Option<(usize, usize)>> = paths
        .iter()
        .map(|p| {
            let n = leaf(p);
            let s = n.find(|c: char| c.is_ascii_digit())?;
            let len = n[s..].find(|c: char| !c.is_ascii_digit()).unwrap_or(n.len() - s);
            Some((s, len))
        })
        .collect();
    let width = runs.iter().flatten().map(|r| r.1).max().unwrap_or(0);
    let mut out = Vec::new();
    for (p, r) in paths.iter().zip(&runs) {
        let Some((s, len)) = *r else { continue };
        if len >= width {
            continue;
        }
        let n = leaf(p);
        let fixed = format!("{}{}{}", &n[..s], "0".repeat(width - len), &n[s..]);
        out.push((p.trim_end_matches('/').to_string(), join(parent_of(p.trim_end_matches('/')), &fixed)));
    }
    out
}

impl App {
    pub(super) fn rename_begin(&mut self) {
        if self.sel.len() == 1 {
            if let Some(p) = self.sel.iter().next() {
                self.rename_ui = Some(RenameUi::One { path: p.trim_end_matches('/').to_string(), text: leaf(p).to_string(), focus: true });
            }
        }
    }

    pub(super) fn renumber_begin(&mut self) {
        let mut paths: Vec<String> = self.sel.iter().cloned().collect();
        paths.sort();
        let items = renumber_plan(&paths);
        if items.is_empty() {
            self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: t!("바꿀 번호가 없어요").into(), lines: vec![t!("고른 이름들의 번호 자리가 이미 같거나, 번호가 없어요. 이름은 그대로예요").into()], reveal: None });
        } else {
            self.rename_ui = Some(RenameUi::Renumber { items });
        }
    }

    /// 지금 보는 폴더 안에서 새 이름이 이미 쓰이는지 (대소문자 무시)
    fn name_taken(&self, path: &str, new_leaf: &str) -> bool {
        let want = hamsooni_zip::casefold::fold(&join(parent_of(path), new_leaf));
        self.listing.as_ref().is_some_and(|l| l.entries.iter().any(|e| hamsooni_zip::casefold::fold(e.path.trim_end_matches('/')) == want && e.path.trim_end_matches('/') != path))
    }

    pub(super) fn rename_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut st) = self.rename_ui.take() else { return };
        let mut open = true;
        let mut go: Option<Vec<(String, String)>> = None;
        let mut no = false;
        match &mut st {
            RenameUi::One { path, text, focus } => {
                let bad = bad_leaf_name(text);
                let same = text == leaf(path);
                let taken = !bad && !same && self.name_taken(path, text);
                widgets::dialog(ctx, t!("✏ 이름 바꾸기"), 420.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(t!("압축 파일 안의 이름만 바뀌어요. 내용은 그대로예요")).color(p.subtext)).wrap());
                    // 이름 칸: 입력기(IME) 글자는 egui TextEdit 가 그대로 받음
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    if *focus {
                        r.request_focus();
                        *focus = false;
                    }
                    if bad {
                        ui.label(RichText::new(t!("이 이름은 쓸 수 없어요. 비어 있거나 \\ / : * ? \" < > | 가 들어 있어요")).color(p.danger));
                    } else if taken {
                        ui.label(RichText::new(t!("같은 이름이 이미 있어요")).color(p.danger));
                    }
                    let ok = !bad && !taken && !same;
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::PrimaryIf(t!("이름 바꾸기"), ok), &[], Some(t!("취소")));
                    if a.main || (enter && ok) {
                        go = Some(vec![(path.clone(), join(parent_of(path), text))]);
                    }
                    no = a.cancel;
                }));
            }
            RenameUi::Renumber { items } => {
                widgets::dialog(ctx, t!("🔢 번호 맞추기"), 460.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
                    ui.label(t!("이름 속 첫 번호의 자릿수를 맞춰요 ({a0}개). 이렇게 바뀌어요:", a0 = items.len()));
                    for (a, b) in items.iter().take(8) {
                        ui.add(egui::Label::new(RichText::new(format!("  {} → {}", leaf(a), leaf(b))).color(p.subtext)).truncate());
                    }
                    if items.len() > 8 {
                        ui.label(RichText::new(t!("… 외 {a0}개", a0 = items.len() - 8)).color(p.subtext));
                    }
                    let a = widgets::dialog_actions_with(ui, widgets::MainBtn::Primary(t!("이름 바꾸기")), &[], Some(t!("취소")), widgets::DialogActionOpts { focus_cancel: true, ..Default::default() });
                    if a.main {
                        go = Some(items.clone());
                    }
                    no = a.cancel;
                }));
            }
        }
        if let Some(items) = go {
            self.start_modify(ctx, Op::Rename { items });
        } else if open && !no {
            self.rename_ui = Some(st);
        }
    }
}
