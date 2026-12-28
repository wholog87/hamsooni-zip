//! 풀기 전에 '열면 실행되는 파일·속이는 이름' 알려 주기 (이름만 봄, 막지 않음)
use super::*;
use hamsooni_zip::risky::{reveal, RiskKind, RiskReport};

/// 자세히 창에 한 번에 보여 줄 최대 줄 수 (나머지는 개수만)
const MAX_ROWS: usize = 500;

fn kind_label(k: RiskKind) -> String {
    match k {
        RiskKind::Exec => t!("실행 파일").into(),
        RiskKind::Script => t!("스크립트").into(),
        RiskKind::Shortcut => t!("바로가기").into(),
        RiskKind::DoubleExt => t!("확장자가 겹친 이름").into(),
        RiskKind::Spaces => t!("이름 속 긴 빈칸").into(),
        RiskKind::Invisible => t!("보이지 않는 글자").into(),
        RiskKind::Lure => t!("크랙·키젠처럼 보이는 이름").into(),
    }
}

/// 실행되는 파일 줄 (없으면 None)
pub(super) fn runnable_line(r: &RiskReport) -> Option<String> {
    if r.runnable() == 0 {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if r.exec > 0 {
        parts.push(t!("실행 파일 {a0}개", a0 = r.exec));
    }
    if r.script > 0 {
        parts.push(t!("스크립트 {a0}개", a0 = r.script));
    }
    if r.shortcut > 0 {
        parts.push(t!("바로가기 {a0}개", a0 = r.shortcut));
    }
    Some(t!("⚠ 열면 실행되는 파일이 있어요: {a0}", a0 = parts.join(" · ")))
}

/// 속이는 이름 줄들 (종류마다 따로)
pub(super) fn tricky_lines(r: &RiskReport) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if r.double_ext > 0 {
        v.push(t!("⚠ 확장자가 겹친 이름 {a0}개 — 문서인 척하는 프로그램일 수 있어요 (예: 보고서.pdf.exe)", a0 = r.double_ext));
    }
    if r.spaces > 0 {
        v.push(t!("⚠ 이름 속에 빈칸이 길게 이어진 파일 {a0}개 — 진짜 확장자가 안 보일 수 있어요", a0 = r.spaces));
    }
    if r.invisible > 0 {
        v.push(t!("⚠ 이름에 보이지 않는 글자나 글자 방향을 바꾸는 글자가 든 항목 {a0}개 — 보이는 이름과 진짜 이름이 달라요", a0 = r.invisible));
    }
    if r.lure > 0 {
        v.push(t!("⚠ 이름에 크랙·키젠·정품 인증처럼 보이는 낱말이 있어요. 이런 파일은 악성 프로그램이 섞여 있는 경우가 많으니 조심하세요").into());
    }
    v
}

impl App {
    /// 연 압축 파일 이름을 훑어 둔다 (Done::Opened 에서)
    pub(super) fn scan_risk(&mut self, l: &ArchiveListing) {
        let archive_name = l.path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let r = hamsooni_zip::risky::scan_ex(archive_name, &l.entries);
        let prev = self.risk.as_ref().filter(|(p, _)| *p == l.path).map(|(_, old)| old.runnable() + old.lure).unwrap_or(0);
        // 화면 시험(riskydetails)만 열자마자 자세히 창을 띄운다
        self.risk_win = std::mem::take(&mut self.risk_win_next);
        if self.risk.as_ref().is_none_or(|(p, _)| *p != l.path) {
            self.risk_hidden = false;
            self.risk_after_unlock = false;
        }
        if l.password.is_some() && !r.is_empty() && (r.runnable() + r.lure) > prev {
            self.risk_hidden = false;
            self.risk_after_unlock = true;
        }
        self.risk = if r.is_empty() { None } else { Some((l.path.clone(), Arc::new(r))) };
    }

    #[cfg(test)]
    pub(super) fn current_risk_for_test(&self) -> Option<Arc<RiskReport>> {
        self.current_risk()
    }

    fn current_risk(&self) -> Option<Arc<RiskReport>> {
        let l = self.listing.as_ref()?;
        self.risk.as_ref().filter(|(p, _)| *p == l.path).map(|(_, r)| r.clone())
    }

    /// 이어 붙인 ZIP 경고
    pub(super) fn hidden_before_strip(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if !self.listing.as_ref().is_some_and(|l| l.hidden_before) {
            return;
        }
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.5, p.danger)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let mark = ui.fonts_mut(|f| f.layout_no_wrap("ⓘ".into(), egui::TextStyle::Small.resolve(ui.style()), egui::Color32::WHITE).size().x) + ui.spacing().item_spacing.x + 4.0;
                ui.allocate_ui_with_layout(egui::vec2((ui.available_width() - mark).max(32.0), ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.add(egui::Label::new(RichText::new(t!("⚠ 이 ZIP 앞에 다른 압축 파일이 붙어 있어요. 목록에는 뒤쪽 ZIP만 보여요")).color(p.text)).wrap());
                });
                widgets::info_mark(ui, t!("ZIP 두 개를 이어 붙인 파일이에요. 프로그램마다 앞쪽이나 뒤쪽 중 한쪽만 보여 줘요. 앞쪽 내용은 목록에 없고 풀리지도 않아요. 믿을 수 있는 곳에서 받은 파일인지 확인하세요"));
            });
        });
        ui.add_space(6.0);
    }

    /// tgz/txz 바깥 끝 검사값이 틀린 경고 한 줄 (목록·푼 파일은 그대로)
    pub(super) fn outer_trailer_strip(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if !self.listing.as_ref().is_some_and(|l| l.outer_trailer_bad) {
            return;
        }
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.5, p.danger)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(t!("⚠ 바깥 압축의 끝 검사값이 맞지 않아요. 목록과 푼 파일은 그대로 두었어요. 내용이 달라져 있을 수 있어요")).color(p.text)).wrap());
        });
        ui.add_space(6.0);
    }

    /// tar/tgz 등이 중간에 끊겨 읽은 항목만 보일 때의 경고 한 줄
    pub(super) fn stream_cut_strip(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if !self.listing.as_ref().is_some_and(|l| l.stream_cut) {
            return;
        }
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.5, p.danger)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(hamsooni_zip::tarfmt::stream_cut_msg()).color(p.text)).wrap());
        });
        ui.add_space(6.0);
    }

    pub(super) fn entry_cap_strip(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if !self.listing.as_ref().is_some_and(|l| l.entry_cap_hit) {
            return;
        }
        let n = hamsooni_zip::ziprepair::repair_entry_cap();
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.5, p.danger)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(hamsooni_zip::tarfmt::entry_cap_msg(n)).color(p.text)).wrap());
        });
        ui.add_space(6.0);
    }

    /// 목록 위 한 줄 (+ 속이는 이름은 종류마다 한 줄) — 풀기 전에 보인다
    pub(super) fn risk_strip(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.risk_hidden {
            return;
        }
        let Some(r) = self.current_risk() else { return };
        let mut details = false;
        let mut close = false;
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.5, p.danger)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(line) = runnable_line(&r) {
                ui.label(RichText::new(line).color(p.text).strong());
            }
            for line in tricky_lines(&r) {
                ui.label(RichText::new(line).color(p.danger));
            }
            if self.risk_after_unlock {
                ui.label(RichText::new(t!("⚠ 암호를 푼 뒤에 주의할 파일이 더 보였어요. 풀기 전에 한 번 더 확인해 주세요")).color(p.danger).strong());
            }
            ui.label(RichText::new(t!("믿을 수 있는 곳에서 받은 게 아니면 열지 마세요. 풀기는 그대로 할 수 있어요")).color(p.subtext));
            ui.horizontal(|ui| {
                if ui.small_button(t!("자세히…")).clicked() {
                    details = true;
                }
                if widgets::named(ui.small_button("×"), t!("닫기")).on_hover_text(t!("닫기")).clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(6.0);
        if details {
            self.risk_win = true;
        }
        if close {
            self.risk_hidden = true;
        }
    }

    /// 자세히: 어떤 항목이 왜 걸렸는지 (보이지 않는 글자·긴 빈칸은 드러내서 보여 줌)
    pub(super) fn risk_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.risk_win {
            return;
        }
        let Some(r) = self.current_risk() else {
            self.risk_win = false;
            return;
        };
        let mut open = true;
        let mut close = false;
        let mut help = false;
        widgets::dialog(ctx, t!("주의할 파일"), 560.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            if let Some(line) = runnable_line(&r) {
                ui.label(RichText::new(line).strong());
            }
            for line in tricky_lines(&r) {
                ui.label(RichText::new(line).color(p.danger));
            }
            // 설명 줄이기: 긴 설명은 ? 단추(마우스를 올리면) + 도움말
            ui.horizontal(|ui| {
                ui.label(RichText::new(t!("이름만 보고 알려 드려요")).color(p.subtext));
                if widgets::help_mark(ui, t!("도움말")).on_hover_text(t!("파일 내용은 읽지 않아요. 보이지 않는 글자는 [U+202E], 긴 빈칸은 [U+0020×6]처럼 드러내 보여 줘요")).clicked() {
                    help = true;
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                for (path, kinds) in r.items.iter().take(MAX_ROWS) {
                    let tags: Vec<String> = kinds.iter().map(|k| kind_label(*k)).collect();
                    // 이름과 이유는 줄을 나눠 긴 이름에서도 겹치지 않게
                    ui.add(egui::Label::new(RichText::new(reveal(path)).monospace()).wrap());
                    ui.label(RichText::new(format!("   - {}", tags.join(", "))).small().color(p.subtext));
                    ui.add_space(2.0);
                }
                if r.items.len() > MAX_ROWS {
                    ui.label(RichText::new(t!("…그 밖에 {a0}개", a0 = r.items.len() - MAX_ROWS)).color(p.subtext));
                }
            });
            ui.add_space(4.0);
            let a = widgets::dialog_actions(ui, widgets::MainBtn::None, &[], Some(t!("닫기")));
            close = a.cancel;
        }));
        if !open || close {
            self.risk_win = false;
        }
        if help {
            self.open_help(Some("safety"));
        }
    }
}
