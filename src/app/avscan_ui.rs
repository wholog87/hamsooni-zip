//! xx: 열린 압축 파일 「 악성코드 검사」 — 설치된 백신(AMSI)에게 메모리에서 보여 주고 파일마다 결과를 보여 준다.
//! 결과는 메모리에만 (목록 복사는 누를 때만). 말투는 늘 평범한 말 (경고·판단이 필요한 화면).
use super::*;
use hamsooni_zip::avscan::{self as av, Outcome, Report};

pub(super) enum AvResult {
    Done(Report),
    Unavailable(String),
    Failed(Error),
}

pub(super) struct AvWin {
    pub archive: String,
    pub report: Report,
    /// 0 모두 · 1 탐지 · 2 건너뜀
    pub filter: u8,
    pub copied: bool,
}

impl App {
    /// 고른 항목이 있으면 그것만, 없으면 전부
    pub(super) fn start_avscan(&mut self, ctx: &egui::Context) {
        let Some(l) = self.listing.clone() else { return };
        let sel: Option<Vec<String>> = (!self.sel.is_empty()).then(|| self.sel.iter().cloned().collect());
        let pw = self.session_or_listing_pw();
        let name = l.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.start(ctx, "avscan", t!("설치된 백신으로 검사하는 중… (풀지 않아요)"), None, move |ctl, tmp| {
            let r = match av::amsi() {
                Err(m) => AvResult::Unavailable(m),
                Ok(engine) => match av::scan_listing(&l, sel.as_deref(), pw.as_ref(), engine, &ctl, &tmp) {
                    Ok(r) => AvResult::Done(r),
                    Err(e) => AvResult::Failed(e),
                },
            };
            Done::AvScanned(name, r)
        });
    }

    pub(super) fn on_avscanned(&mut self, archive: String, r: AvResult) {
        match r {
            AvResult::Done(report) => self.avscan = Some(AvWin { archive, report, filter: 0, copied: false }),
            AvResult::Unavailable(m) => self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: t!("백신 검사를 쓸 수 없어요").into(), lines: vec![m], reveal: None }),
            AvResult::Failed(Error::Cancelled) => self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: t!("검사를 멈췄어요").into(), lines: vec![], reveal: None }),
            AvResult::Failed(Error::PasswordRequired) => self.error(t!("검사하지 못했어요"), t!("암호가 걸린 압축 파일이에요. 먼저 암호를 넣어 연 뒤 검사해 주세요").into()),
            AvResult::Failed(e) => self.error(t!("검사하지 못했어요"), e.to_string()),
        }
    }

    pub(super) fn avscan_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.avscan.is_none() {
            return;
        }
        let mut open = true;
        let mut close = false;
        let mut copy = false;
        widgets::dialog(ctx, t!("악성코드 검사 결과"), 760.0).open(&mut open).show(ctx, |ui| {
            let Some(w) = self.avscan.as_mut() else { return };
            let (det, clean, skip) = (w.report.detected(), w.report.clean(), w.report.skipped());
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    ui.add(egui::Label::new(RichText::new(&w.archive).strong()).wrap());
                    if !w.report.engine.is_empty() {
                        ui.add(egui::Label::new(RichText::new(t!("검사한 백신: {a0}", a0 = w.report.engine)).small().color(p.subtext)).wrap());
                    }
                    ui.add_space(6.0);
                    if det > 0 {
                        ui.add(egui::Label::new(RichText::new(t!("⚠ 백신이 위험하다고 판단한 파일이 {a0}개 있어요. 풀거나 열지 말고 지우는 것을 권해요", a0 = det)).size(16.0).strong().color(p.danger)).wrap());
                    } else if w.report.cancelled {
                        ui.label(RichText::new(t!("검사를 멈췄어요. 멈추기 전까지의 결과예요")).size(16.0).strong());
                    } else if clean == 0 {
                        ui.label(RichText::new(t!("검사한 파일이 없어요")).size(16.0).strong());
                    } else {
                        ui.label(RichText::new(t!("백신이 위험한 파일을 찾지 못했어요")).size(16.0).strong());
                    }
                    ui.add(egui::Label::new(RichText::new(t!("위험 {a0} · 깨끗 {a1} · 건너뜀 {a2}", a0 = det, a1 = clean, a2 = skip)).color(p.subtext)).wrap());
                    ui.add(egui::Label::new(RichText::new(t!("판단은 이 PC 에 설치된 백신이 해요. 백신의 실시간 보호가 꺼져 있으면 아무것도 찾지 못할 수 있어요")).small().color(p.subtext)).wrap());
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut w.filter, 0, t!("모두 ({a0})", a0 = w.report.items.len()));
                        ui.selectable_value(&mut w.filter, 1, t!("위험 ({a0})", a0 = det));
                        ui.selectable_value(&mut w.filter, 2, t!("건너뜀 ({a0})", a0 = skip));
                    });
                    let idx: Vec<usize> = (0..w.report.items.len())
                        .filter(|i| match w.filter {
                            1 => matches!(w.report.items[*i].outcome, Outcome::Detected | Outcome::Blocked),
                            2 => matches!(w.report.items[*i].outcome, Outcome::Skipped(_)),
                            _ => true,
                        })
                        .collect();
                    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
                    egui::ScrollArea::vertical().id_salt("av-rows").max_height(320.0).auto_shrink([false, true]).show_rows(ui, row_h, idx.len(), |ui, range| {
                        for k in range {
                            let it = &w.report.items[idx[k]];
                            let bad = matches!(it.outcome, Outcome::Detected | Outcome::Blocked);
                            let detail = av::outcome_text(&it.outcome);
                            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), row_h), Layout::left_to_right(Align::Center), |ui| {
                                let dw = ui.fonts_mut(|fo| fo.layout_no_wrap(detail.clone(), egui::TextStyle::Small.resolve(ui.style()), egui::Color32::WHITE).size().x) + 12.0;
                                let avail = (ui.available_width() - dw).max(80.0);
                                ui.allocate_ui_with_layout(egui::vec2(avail, row_h - 4.0), Layout::left_to_right(Align::Center), |ui| {
                                    ui.set_width(avail);
                                    let t = if bad { RichText::new(&it.path).strong().color(p.danger) } else { RichText::new(&it.path) };
                                    ui.add(egui::Label::new(t).truncate()).on_hover_text(&it.path);
                                });
                                ui.label(RichText::new(detail).small().color(if bad { p.danger } else { p.subtext }));
                            });
                        }
                    });
                    if w.copied {
                        ui.label(RichText::new(t!("목록을 복사했어요")).small().color(p.subtext));
                    }
                },
                |ui| {
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("목록 복사")), &[], Some(t!("닫기")));
                    copy = a.main;
                    close = a.cancel;
                },
            );
        });
        if copy {
            if let Some(w) = self.avscan.as_mut() {
                ctx.copy_text(av::report_text(&w.report));
                w.copied = true;
            }
        }
        if !open || close {
            self.avscan = None;
        }
    }
}
