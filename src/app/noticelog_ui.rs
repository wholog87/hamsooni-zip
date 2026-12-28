//! 왼쪽 위 햄순이 아이콘의 「!」 배지와 「최근 중요 안내」 목록.
use super::*;
use hamsooni_zip::noticelog::{self, Event, Mode};

impl App {
    /// 켤 때: 저장된 안내를 읽고, 이번 시작에서 알아챈 비긴급 안내를 넣는다. 팝업은 띄우지 않는다.
    pub(super) fn notice_log_startup(&mut self) {
        let ui_shot = std::env::var_os("HZ_UI_SHOW").is_some()
            || std::env::var_os("HZ_UI_AUDIT").is_some()
            || std::env::var_os("HZ_UI_MOUSE").is_some();
        if !ui_shot {
            self.notice_log = noticelog::load();
        }
        let now = hamsooni_zip::platform::local_now_secs();
        if self.prior_reports > 0 {
            noticelog::record(&mut self.notice_log, Event::Crash { reports: self.prior_reports }, Mode::Existing, now);
        }
        let cleaned = hamsooni_zip::tempdir::take_last_stale_cleaned();
        let cleaned_bytes = hamsooni_zip::tempdir::take_last_stale_bytes();
        // 단위 시험끼리 프로세스 전역 값을 뺏지 않게, 임시 폴더 정리는 실제 실행에서만 기록
        if cleaned > 0 && !ui_shot && !cfg!(test) {
            noticelog::record(&mut self.notice_log, Event::Cleanup { folders: cleaned, bytes: cleaned_bytes }, Mode::Event, now);
        }
        // 지난 실행이 보고서·이유 창 없이 끝났음 (「실행 중」 표시가 남음). 팝업 없이 배지 한 줄로만
        if let Some(u) = hamsooni_zip::runmark::take_unclean().filter(|_| !ui_shot) {
            let j = u.job.unwrap_or_default();
            noticelog::record(&mut self.notice_log, Event::UncleanExit { exits: u.exits, kind: j.kind, archive: j.archive, dest: j.dest }, Mode::Event, now);
        }
        for (id, due) in &self.sched.missed {
            if let Some(s) = self.sched.list.iter().find(|s| s.id == *id) {
                noticelog::record(
                    &mut self.notice_log,
                    Event::SchedMissed { id: *id, name: s.name.clone(), due: *due },
                    Mode::Existing,
                    now,
                );
            }
        }
        for f in &self.sched.failed {
            noticelog::record(
                &mut self.notice_log,
                Event::SchedFailed { id: f.id, name: f.name.clone(), due: f.due, start: f.start, reason: f.reason.clone() },
                Mode::Existing,
                now,
            );
        }
        if !ui_shot {
            let _ = noticelog::save(&self.notice_log);
            // 실제 사용에서는 예약 놓침·실패 창을 띄우지 않고 배지로만 알린다.
            self.sched.missed.clear();
            self.sched.failed_quiet = true;
        }
    }

    /// 햄순이 아이콘 + 배지. 누르면 목록이 열린다.
    pub(super) fn notice_badge_icon(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let badge = self.notice_log.badge() && !self.notice_list_open;
        let name = if badge { t!("새 안내가 있어요") } else { t!("최근 중요 안내") };
        // 배지가 아이콘 밖으로 조금 나가도 메뉴 줄에 잘리지 않게 자리를 더 잡는다
        let icon = 20.0;
        let pad = 7.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(icon + pad, icon + 2.0), egui::Sense::click());
        let ham = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.top() + 2.0), egui::vec2(icon, icon));
        {
            let ppp = ui.ctx().pixels_per_point();
            let px = (icon * ppp).round().max(1.0);
            let (tex, _n) = crate::mascot::texture(ui.ctx(), px < 40.0);
            let pts = px / ppp;
            let snapped = egui::pos2((ham.min.x * ppp).round() / ppp, (ham.min.y * ppp).round() / ppp);
            let draw = egui::Rect::from_min_size(snapped, egui::vec2(pts, pts));
            ui.painter().image(tex.id(), draw, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        if badge {
            let c = egui::pos2(ham.right() - 1.0, ham.top() + 2.0);
            ui.painter().circle_filled(c, 6.0, p.danger);
            ui.painter().text(c, egui::Align2::CENTER_CENTER, "!", egui::FontId::proportional(9.0), egui::Color32::WHITE);
        }
        let r = widgets::named(resp, name).on_hover_text(name);
        if r.clicked() {
            self.open_notice_list();
        }
    }

    pub(super) fn open_notice_list(&mut self) {
        self.notice_list_open = true;
        self.notice_log.mark_seen();
        if std::env::var_os("HZ_UI_SHOW").is_none() && std::env::var_os("HZ_UI_AUDIT").is_none() {
            let _ = noticelog::save(&self.notice_log);
        }
    }

    /// 「최근 중요 안내」 창
    pub(super) fn notice_list_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.notice_list_open {
            return;
        }
        let mut open = true;
        let mut close = false;
        let mut act: Option<NoticeAct> = None;
        let win_w = ctx.content_rect().width();
        let width = (win_w - 24.0).clamp(280.0, 520.0);
        widgets::dialog(ctx, t!("최근 중요 안내"), width).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    if self.notice_log.entries.is_empty() {
                        egui::Frame::new()
                            .fill(p.bg)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(egui::CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(14, 18))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(egui::Label::new(RichText::new(t!("아직 안내가 없어요")).color(p.subtext)).wrap());
                            });
                        return;
                    }
                    for (i, e) in self.notice_log.entries.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(8.0);
                        }
                        let when = hamsooni_zip::schedule::stamp_display(e.last_secs);
                        let title = format!("{}{}", e.event.title(), noticelog::count_suffix(e.count, e.last_secs));
                        let has_actions = match &e.event {
                            Event::Crash { .. } | Event::SchedMissed { .. } | Event::SchedFailed { .. } => true,
                            Event::UncleanExit { kind, archive, dest, .. } => {
                                let arc = std::path::Path::new(archive);
                                let open_arc = matches!(kind.as_str(), "extract" | "test" | "modify" | "repair") && arc.is_file();
                                let folder = if !dest.is_empty() { Some(std::path::PathBuf::from(dest)) } else { arc.parent().map(|p| p.to_path_buf()) };
                                let open_dir = folder.is_some_and(|f| !kind.is_empty() && f.is_dir());
                                open_arc || open_dir
                            }
                            Event::Cleanup { .. } => false,
                        };
                        egui::Frame::new()
                            .fill(p.bg)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(egui::CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let wide = ui.available_width() >= 360.0;
                                if wide {
                                    egui::Sides::new().shrink_left().show(
                                        ui,
                                        |ui| {
                                            ui.add(egui::Label::new(RichText::new(&title).strong()).wrap());
                                        },
                                        |ui| {
                                            ui.label(RichText::new(&when).small().color(p.subtext));
                                        },
                                    );
                                } else {
                                    ui.add(egui::Label::new(RichText::new(&title).strong()).wrap());
                                    ui.add(egui::Label::new(RichText::new(&when).small().color(p.subtext)).wrap());
                                }
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(RichText::new(e.event.body()).color(p.text)).wrap());
                                if has_actions {
                                    ui.add_space(6.0);
                                    let line_w = ui.available_width();
                                    let (line_rect, _) = ui.allocate_exact_size(egui::vec2(line_w, 1.0), egui::Sense::hover());
                                    let mix = |a: egui::Color32, b: egui::Color32| -> egui::Color32 {
                                        let ch = |x: u8, y: u8| ((x as f32 * 0.25) + (y as f32 * 0.75)).round().clamp(0.0, 255.0) as u8;
                                        egui::Color32::from_rgba_unmultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), 255)
                                    };
                                    ui.painter().hline(line_rect.x_range(), line_rect.center().y, egui::Stroke::new(1.0, mix(p.bg, p.border)));
                                    ui.add_space(6.0);
                                    ui.horizontal_wrapped(|ui| match &e.event {
                                        Event::Crash { .. } => {
                                            if ui.small_button(t!("폴더 열기")).clicked() {
                                                act = Some(NoticeAct::OpenCrash);
                                            }
                                            if ui.small_button(RichText::new(t!("삭제")).color(p.danger)).clicked() {
                                                act = Some(NoticeAct::DeleteCrash);
                                            }
                                        }
                                        Event::SchedMissed { id, due, .. } => {
                                            if ui.add(widgets::primary_button(t!("▶ 지금 실행"))).clicked() {
                                                act = Some(NoticeAct::RunMissed { id: *id, due: *due });
                                            }
                                            if ui.button(t!("이번엔 건너뛰기")).clicked() {
                                                act = Some(NoticeAct::SkipMissed { id: *id, due: *due });
                                            }
                                        }
                                        Event::SchedFailed { id, .. } => {
                                            if ui.add(widgets::primary_button(t!("▶ 지금 다시 하기"))).clicked() {
                                                act = Some(NoticeAct::RetryFailed { id: *id });
                                            }
                                            if ui.button(t!("예약 압축 보기…")).clicked() {
                                                act = Some(NoticeAct::OpenSchedules { id: *id });
                                            }
                                        }
                                        Event::UncleanExit { kind, archive, dest, .. } => {
                                            // 다음에 할 일: 읽기만 하던 압축 파일은 열어서 다시, 만들던·풀던 곳은 폴더 열기
                                            let arc = std::path::Path::new(archive);
                                            if matches!(kind.as_str(), "extract" | "test" | "modify" | "repair") && arc.is_file() && ui.small_button(t!("압축 파일 열기")).clicked() {
                                                act = Some(NoticeAct::OpenArchive(arc.to_path_buf()));
                                            }
                                            let folder = if !dest.is_empty() { Some(std::path::PathBuf::from(dest)) } else { arc.parent().map(|p| p.to_path_buf()) };
                                            if let Some(f) = folder.filter(|f| !kind.is_empty() && f.is_dir()) {
                                                if ui.small_button(t!("폴더 열기")).clicked() {
                                                    act = Some(NoticeAct::OpenFolder(f));
                                                }
                                            }
                                        }
                                        Event::Cleanup { .. } => {}
                                    });
                                }
                            });
                    }
                },
                |ui| {
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::None, &[], Some(t!("닫기")));
                    close = a.cancel;
                },
            );
        });
        if !open || close {
            self.notice_list_open = false;
        }
        match act {
            // 압축 파일을 여는 일만 화면 맥락(ctx)이 필요하다
            Some(NoticeAct::OpenArchive(p)) => {
                self.notice_list_open = false;
                self.open_path(ctx, p);
            }
            Some(a) => self.do_notice_act(a),
            None => {}
        }
    }

    pub(super) fn do_notice_act(&mut self, act: NoticeAct) {
        match act {
            NoticeAct::OpenCrash => {
                if let Some(d) = diag::crash_dir() {
                    platform::open_folder(d);
                }
            }
            NoticeAct::DeleteCrash => {
                diag::delete_reports();
                self.prior_reports = 0;
                self.notice_log.entries.retain(|e| e.key != "crash");
                if std::env::var_os("HZ_UI_SHOW").is_none() {
                    let _ = noticelog::save(&self.notice_log);
                }
            }
            NoticeAct::RunMissed { id, due } => self.notice_run_missed(id, due),
            NoticeAct::SkipMissed { id, due } => self.notice_skip_missed(id, due),
            NoticeAct::RetryFailed { id } => {
                self.sched_retry_failed(id);
                if self.sched.failed.iter().all(|f| f.id != id) {
                    self.notice_log.entries.retain(|e| e.key != format!("sched-failed:{id}"));
                    hamsooni_zip::schedule::mark_seen(id);
                    if std::env::var_os("HZ_UI_SHOW").is_none() {
                        let _ = noticelog::save(&self.notice_log);
                    }
                }
            }
            NoticeAct::OpenSchedules { id } => {
                // 실패 안내에서 예약 목록을 열면 그 실패는 봤음으로 (다음 실행에 다시 안 뜸, 목록의 빨간 상태는 그대로)
                hamsooni_zip::schedule::mark_seen(id);
                self.sched.failed.retain(|f| f.id != id);
                self.notice_list_open = false;
                self.open_schedules();
            }
            NoticeAct::OpenArchive(_) => {} // 목록 창 쪽에서 처리 (ctx 필요)
            NoticeAct::OpenFolder(d) => platform::open_folder(&d),
        }
    }

    /// 같은 제목의 긴급 안내가 이어지면 창을 겹치지 않고 횟수만 늘린다.
    pub(super) fn set_notice(&mut self, n: Notice) {
        let blocked = self.trash_offer.is_some() || self.hash_offer.is_some() || self.setmove.restore_offer.is_some();
        let same = !blocked && self.notice.as_ref().is_some_and(|c| c.title == n.title && c.kind == n.kind);
        if same {
            self.notice_repeat = self.notice_repeat.saturating_add(1);
        } else {
            self.notice_repeat = 1;
        }
        self.notice = Some(n);
    }
}

pub(super) enum NoticeAct {
    OpenCrash,
    DeleteCrash,
    RunMissed { id: u32, due: i64 },
    SkipMissed { id: u32, due: i64 },
    RetryFailed { id: u32 },
    OpenSchedules { id: u32 },
    OpenArchive(std::path::PathBuf),
    OpenFolder(std::path::PathBuf),
}
