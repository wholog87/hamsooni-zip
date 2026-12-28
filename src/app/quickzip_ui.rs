//! 탐색기 「바로 ZIP 압축」의 작은 진행 창: 진행 막대와 취소만 두고, 잘 끝나면 창을 닫는다
use super::*;

/// 처음 창 크기와 가장 작은 크기 (화면 배율을 곱하기 전, 논리 점)
pub(crate) const WINDOW_SIZE: [f32; 2] = [440.0, 230.0];
pub(super) const MIN_SIZE: (f32, f32) = (300.0, 150.0);

/// 작은 진행 창이 떠 있는 동안의 상태 (바로 ZIP 압축으로 켰을 때만 있음)
pub(super) struct QuickRun {
    /// 창에 보일 압축할 항목 이름과 만들 파일 이름
    pub(super) from: String,
    pub(super) to: String,
    /// 잘 끝났고 따로 읽어 줄 안내가 없는지
    pub(super) clean: bool,
    /// 취소 단추를 눌렀거나 창 닫기로 취소하는 중
    pub(super) cancelling: bool,
    /// 창 닫기로 취소했으니 끝나면 창을 닫음
    pub(super) closing: bool,
}

impl QuickRun {
    pub(super) fn new(from: String, to: String) -> Self {
        QuickRun { from, to, clean: false, cancelling: false, closing: false }
    }
}

/// 「이름」 또는 「이름 외 N개」
pub(super) fn from_label(inputs: &[PathBuf]) -> String {
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
    match inputs {
        [] => String::new(),
        [one] => name(one),
        [first, rest @ ..] => t!("{a0} 외 {a1}개", a0 = name(first), a1 = rest.len()),
    }
}

/// 만든 압축 파일에 따로 읽어 줄 것이 없는지 (빠진 파일·건너뛴 것·검사 문제가 있으면 창을 남겨 보여 줌)
pub(super) fn report_is_quiet(r: &CompressReport) -> bool {
    r.locked.is_empty()
        && r.skipped.is_empty()
        && r.dev_excluded.is_empty()
        && r.name_fallbacks == 0
        && !matches!(r.verify, Some(hamsooni_zip::verify::Verify::Failed(_) | hamsooni_zip::verify::Verify::Cancelled))
        && !matches!(r.receipt, Some(Err(_)))
}

/// 지금 단계 이름 (상태 줄과 작은 진행 창이 같은 글)
pub(super) fn job_phase_text(job: &Job) -> String {
    match job.ctl.phase() {
        1 => t!("만든 압축 파일을 검사하는 중…").into(),
        2 => t!("SHA-256 계산하는 중…").into(),
        hamsooni_zip::model::PHASE_SAVE if job.ctl.removable.load(std::sync::atomic::Ordering::Relaxed) => t!("USB로 옮기는 중…").into(),
        hamsooni_zip::model::PHASE_SAVE => t!("저장하는 중…").into(),
        hamsooni_zip::model::PHASE_SALVAGE => t!("살릴 수 있는 항목을 찾는 중…").into(),
        _ => job.label.clone(),
    }
}

impl App {
    /// 창 닫기 단추: 압축 중이면 닫지 않고 취소로 바꾼다 (만들다 만 파일을 남기지 않으려고). 이미 취소 중에 또 누르면 그대로 닫는다.
    /// 돌려주는 값이 true 이면 이번 닫기는 막는다
    pub(super) fn quick_close_requested(&mut self) -> bool {
        let Some(q) = self.quick.as_mut() else { return false };
        let Some(job) = &self.job else { return false };
        if q.closing {
            return false;
        }
        diag::record("quickzip_close_while_running", &[]);
        job.ctl.cancel();
        q.cancelling = true;
        q.closing = true;
        true
    }

    /// 압축이 끝난 뒤 창을 닫아도 되는지. 안내를 읽을 수 있게 남겨야 하면 false
    pub(super) fn quick_should_close(&mut self) -> bool {
        let Some(q) = &self.quick else { return false };
        if self.job.is_some() {
            return false;
        }
        if q.closing {
            return true;
        }
        match &self.notice {
            None => true,
            Some(n) => q.clean && n.kind == NoticeKind::Ok && self.settings.quickzip_close,
        }
    }

    /// 취소했을 때: 만들던 파일이 남지 않았는지 확인한 결과를 이유로 붙인다
    pub(super) fn quick_cancel_reason(&mut self) {
        let left = self.tmp.take_unconfirmed();
        let line = if left > 0 {
            t!("임시 파일이 남았을 수 있어요. 드라이브를 다시 연결하면 지워요")
        } else {
            t!("원본 파일은 읽기만 해서 그대로예요. 덜 만든 압축 파일은 남기지 않았어요.")
        };
        if let Some(n) = self.notice.as_mut() {
            n.lines.push(line.into());
        }
    }

    /// 작은 진행 창 한 화면. 닫아야 하면 닫기 명령을 보낸다
    pub(super) fn quick_frame(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.quick_close_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
            diag::tick();
        } else {
            self.hash_offer = None;
            self.trash_offer = None;
        }
        if self.quick_should_close() {
            self.close_ok = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let p = Palette::of(self.dark);
        egui::Panel::bottom("quick-actions")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 16, top: 0, bottom: 12 }))
            .show(ui, |ui| {
                if let Some(job) = &self.job {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cancelling = self.quick.as_ref().is_some_and(|q| q.cancelling);
                        let label = if cancelling { t!("취소하는 중…") } else { t!("취소") };
                        if ui.add_enabled(!cancelling, widgets::cancel_button(label)).clicked() {
                            diag::record("cancel", &[]);
                            job.ctl.cancel();
                            if let Some(q) = self.quick.as_mut() {
                                q.cancelling = true;
                            }
                        }
                    });
                } else if widgets::dialog_actions(ui, widgets::MainBtn::None, &[], Some(t!("닫기"))).cancel {
                    self.notice = None;
                }
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 16, top: 14, bottom: 8 })).show(ui, |ui| {
            // 글자가 크거나 문구가 길어 내용이 넘치면 창을 화면 안에서 키우고, 그래도 넘치면 굴려 볼 수 있음
            let out = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if self.job.is_some() {
                    self.quick_progress(ui, &p);
                } else {
                    self.notice_card(ui, &p);
                }
            });
            grow_to_fit(ctx, out.content_size.y - out.inner_rect.height());
        });
    }

    /// 입력 이름·만들 파일 이름·진행 막대
    fn quick_progress(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let (from, to) = self.quick.as_ref().map(|q| (q.from.clone(), q.to.clone())).unwrap_or_default();
        let Some(job) = self.job.as_mut() else { return };
        let rate = job_rate(job);
        let job = &*job;
        ui.add(egui::Label::new(RichText::new(job_phase_text(job)).strong().size(15.0).color(p.text)).wrap());
        ui.add_space(6.0);
        let from = t!("압축할 항목: {a0}", a0 = from);
        ui.add(egui::Label::new(RichText::new(&from).color(p.subtext)).wrap());
        let to = t!("만들 파일: {a0}", a0 = to);
        ui.add(egui::Label::new(RichText::new(&to).color(p.subtext)).wrap());
        ui.add_space(10.0);
        let bar = ui.add(egui::ProgressBar::new(bar_fraction(job.ctl.fraction())).desired_width(ui.available_width()).fill(p.accent));
        if ui.is_rect_visible(bar.rect) {
            let rc = bar.rect;
            let r = rc.height() * 0.5;
            wheel::paint(ui.painter(), egui::pos2(rc.right() - r, rc.center().y), r, ui.input(|i| i.time), p);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        if let Some(rate) = rate {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(rate).color(p.subtext)).truncate());
        }
    }
}

/// 내용이 넘치는 만큼 창 높이를 키움 (모니터 높이 안에서만)
fn grow_to_fit(ctx: &egui::Context, hidden: f32) {
    if hidden <= 1.0 {
        return;
    }
    let (inner, monitor) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().monitor_size));
    let Some(inner) = inner else { return };
    let cap = monitor.map_or(f32::MAX, |m| m.y - 40.0);
    let height = (inner.height() + hidden + 2.0).min(cap);
    if height > inner.height() + 1.0 {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(inner.width(), height)));
    }
}
