//! 상태 줄·안내 카드 (app.rs 에서 그대로 옮김). 위쪽 메뉴·도구 막대는 menubar.rs
use super::*;

impl App {
    pub(super) fn statusbar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        egui::Panel::bottom("status")
            .frame(egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).inner_margin(Margin::symmetric(14, 6)))
            .show(ui, |ui| {
                let mut step_line: Option<String> = None;
                ui.horizontal_wrapped(|ui| {
                    if let Some(job) = self.job.as_mut() {
                        // 1초를 넘는 작업의 세부 단계 회색 줄 (0.4초에 한 번까지만 바뀜). 압축·옮기기·내리기도 포함
                        {
                            let now = std::time::Instant::now();
                            step_line = job.step_view.tick(&job.ctl, now.duration_since(job.started), now).map(str::to_string);
                        }
                        let rate = job_rate(job);
                        let job = &*job;
                        // 압축 뒤 검사·SHA-256·저장 위치로 옮기기 단계는 글자를 바꿔 보여 줌
                        ui.label(quickzip_ui::job_phase_text(job));
                        // 진행 막대 + 막대 오른쪽 끝에 고정된 쳇바퀴 (제자리에서 돎, 채움은 왼쪽에서 바퀴 쪽으로 자람)
                        let frac = bar_fraction(job.ctl.fraction());
                        let bar = ui.add(egui::ProgressBar::new(frac).desired_width((ui.available_width() * 0.6).clamp(80.0, 260.0)).fill(p.accent));
                        if ui.is_rect_visible(bar.rect) {
                            let rc = bar.rect;
                            let r = rc.height() * 0.5;
                            let x = rc.right() - r;
                            wheel::paint(ui.painter(), egui::pos2(x, rc.center().y), r, ui.input(|i| i.time), p);
                            // 원래 진행 막대(animate)가 매 프레임 요청하던 다시 그리기를 초당 30번으로
                            ui.ctx().request_repaint_after(Duration::from_millis(33));
                        }
                        if let Some(rate) = rate {
                            ui.label(RichText::new(rate).color(p.subtext));
                        }
                        let paused = job.ctl.is_paused();
                        if ui.button(if paused { t!("계속") } else { t!("잠깐 멈춤") }).on_hover_text(t!("작업을 잠깐 멈췄다가 이어서 해요. 파일 하나를 끝내는 지점에서 멈춰요")).clicked() {
                            job.ctl.set_paused(!paused);
                        }
                        if ui.button(t!("취소")).clicked() {
                            diag::record("cancel", &[]);
                            job.ctl.cancel();
                        }
                    } else if let Some(l) = (!self.easy_on()).then_some(self.listing.as_ref()).flatten() {
                        let name = l.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let st = t!("{a0} · {a1} · 항목 {a2}개 · 파일 크기 {a3}", a0 = name, a1 = l.kind.label(), a2 = l.entries.len(), a3 = human_size(l.file_len));
                        ui.add(egui::Label::new(RichText::new(&st).color(p.subtext)).truncate().sense(egui::Sense::hover())).on_hover_text(&st);
                        if !self.sel.is_empty() {
                            ui.label(RichText::new(t!("선택 {a0}개", a0 = self.sel.len())).color(p.subtext));
                        }
                    } else {
                        ui.label(RichText::new(t!("준비됐어요 🐹")).color(p.subtext));
                    }
                });
                if let Some(s) = step_line {
                    ui.add(egui::Label::new(RichText::new(s).small().color(p.subtext)).truncate());
                }
            });
    }

    pub(super) fn notice_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let Some(n) = &self.notice else { return };
        let (accent, bg) = match n.kind {
            NoticeKind::Ok => (p.ok, p.card),
            NoticeKind::Error => (p.danger, p.card),
            NoticeKind::Info => (p.accent, p.card),
        };
        let mut close = false;
        let mut reveal: Option<PathBuf> = None;
        let mut details = None;
        let mut trash = 0;
        let mut show_hash = false;
        let mut restore = false;
        let mut find_open = false;
        egui::Frame::new().fill(bg).stroke(Stroke::new(1.5, accent)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                if widgets::named(ui.small_button("×"), t!("닫기")).on_hover_text(t!("닫기")).clicked() {
                    close = true;
                }
                if self.setmove.restore_offer.as_deref() == Some(n.title.as_str()) && ui.small_button(t!("되살리기")).clicked() {
                    restore = true;
                }
                if self.hash_offer.is_some() && ui.small_button(t!("SHA-256")).on_hover_text(t!("만든 파일의 SHA-256 을 보고 복사해요")).clicked() {
                    show_hash = true;
                }
                if let Some(d) = &n.details {
                    if ui.small_button(t!("자세히")).clicked() {
                        details = Some(d.clone());
                    }
                }
                if let Some(r) = &n.reveal {
                    if ui.small_button(t!("탐색기에서 보기")).clicked() {
                        reveal = Some(r.clone());
                    }
                }
                if self.indexold_offer.as_deref() == Some(n.title.as_str()) && ui.small_button(t!("압축 속 파일 찾기")).clicked() {
                    find_open = true;
                }
                if batch3::is_receipt_check_notice(&n.title) {
                    let info = batch3::receipt_info_mark(ui);
                    if batch3::OPEN_RECEIPT_INFO.load(std::sync::atomic::Ordering::Relaxed) {
                        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&info));
                    }
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                    let title = if self.notice_repeat > 1 {
                        format!("{}{}", n.title, hamsooni_zip::noticelog::count_suffix(self.notice_repeat, hamsooni_zip::platform::local_now_secs()))
                    } else {
                        n.title.clone()
                    };
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let title = keep_ja_short_last(ui, title, font);
                    ui.add(egui::Label::new(RichText::new(title).strong().color(accent)).wrap());
                });
            });
            for l in &n.lines {
                let font = egui::TextStyle::Body.resolve(ui.style());
                let l = keep_ja_short_last(ui, l.clone(), font);
                ui.add(egui::Label::new(widgets::rich_for_maybe_path(l).color(p.subtext)).wrap());
            }
            // 다 푼 압축 파일을 휴지통으로 (설정을 켰을 때만, 실패 0 일 때만)
            if let Some(parts) = &self.trash_offer {
                let q = if parts.len() > 1 { t!("다 푼 압축 파일(조각 {a0}개 모두)을 휴지통으로 보낼까요?", a0 = parts.len()) } else { t!("다 푼 압축 파일을 휴지통으로 보낼까요?").into() };
                ui.add(egui::Label::new(RichText::new(q).color(p.text)).wrap());
                let a = widgets::dialog_actions(ui, widgets::MainBtn::Danger(t!("🗑 휴지통으로")), &[], Some(t!("그대로 두기")));
                if a.main {
                    trash = 1;
                } else if a.cancel {
                    trash = 2;
                }
            }
        });
        ui.add_space(8.0);
        match trash {
            1 => self.trash_extracted(),
            2 => self.trash_offer = None,
            _ => {}
        }
        if let Some(r) = reveal {
            platform::reveal_in_file_manager(&r);
        }
        if let Some(d) = details {
            self.open_results(d);
        }
        if find_open {
            self.open_tidy_find();
        }
        if show_hash {
            self.hash_view = self.hash_offer.clone();
        }
        if restore {
            let ctx = ui.ctx().clone();
            self.restore_prev(&ctx);
        }
        if close {
            self.notice = None;
            self.notice_repeat = 1;
            self.indexold_offer = None;
            self.trash_offer = None;
            self.hash_offer = None;
            self.setmove.restore_offer = None;
        }
    }

    /// SHA-256 창 (조각마다 한 줄, 복사 단추). 값은 메모리에만
    pub(super) fn hash_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(v) = self.hash_view.take() else { return };
        let mut open = true;
        let mut close = false;
        widgets::dialog(ctx, t!("SHA-256"), 560.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(t!("받는 사람이 같은 값을 얻으면 파일이 중간에 바뀌지 않았다는 뜻이에요")).color(p.subtext)).wrap());
            for (path, h) in &v {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Label::new(RichText::new(&name).strong()).truncate());
                    if ui.small_button(t!("복사")).clicked() {
                        ui.ctx().copy_text(h.clone());
                    }
                });
                ui.add(egui::Label::new(RichText::new(h).monospace().color(p.text)).wrap());
            }
            ui.add_space(6.0);
            let main = if v.len() > 1 { widgets::MainBtn::Primary(t!("모두 복사")) } else { widgets::MainBtn::None };
            let a = widgets::dialog_actions(ui, main, &[], Some(t!("닫기")));
            if a.main {
                let all: String = v.iter().map(|(p, h)| format!("{h}  {}\n", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).collect();
                ui.ctx().copy_text(all);
            }
            close = a.cancel;
        }));
        if open && !close {
            self.hash_view = Some(v);
        }
    }

    /// 방금 다 푼 압축 파일(분할이면 조각 모두)을 휴지통으로. 영구 삭제는 하지 않음
    pub(super) fn trash_extracted(&mut self) {
        let Some(parts) = self.trash_offer.take() else { return };
        // 다 푼 뒤에 다른 곳에서 바뀐 파일(같은 이름으로 새로 받은 파일 등)은 보내지 않는다
        if let (Some(l), Some(old)) = (&self.listing, &self.open_stamp) {
            if l.parts.paths == parts && super::note_toast::stamp(&l.path).is_some_and(|now| now != *old) {
                self.set_notice(Notice { details: None, kind: NoticeKind::Error, title: t!("휴지통으로 보내지 못했어요").into(), lines: vec![t!("이 압축 파일이 다른 곳에서 바뀌었어요. 다시 읽어야 최신 내용이 보여요").into()], reveal: None });
                return;
            }
        }
        // 열린 목록·미리 보기를 먼저 놓아 파일을 잡고 있지 않게
        if self.listing.as_ref().is_some_and(|l| l.parts.paths == parts) {
            self.listing = None;
            self.sel.clear();
            self.pv = None;
        }
        let mut moved = 0;
        let mut failed = vec![];
        for p in &parts {
            match platform::recycle(p) {
                Ok(()) => moved += 1,
                Err(e) => failed.push(format!("• {} — {e}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
            }
        }
        if failed.is_empty() {
            self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("휴지통으로 보냈어요").into(), lines: vec![t!("압축 파일 {a0}개 · 되돌리려면 휴지통에서 복원하세요", a0 = moved)], reveal: None });
        } else {
            let mut lines = vec![t!("{a0}개는 휴지통으로 보냈고, 아래 파일은 그대로예요", a0 = moved)];
            lines.extend(failed);
            self.set_notice(Notice { details: None, kind: NoticeKind::Error, title: t!("휴지통으로 보내지 못했어요").into(), lines, reveal: None });
        }
    }

}

/// 일본어 글에서 마지막 줄에 두세 글자만 남는 것(「した」「した。」「い。」 등)을 줄임.
/// 마지막 줄이 3글자 이하이면 앞 줄 끝 글자들을 내려 마지막 줄이 5글자 이상이 되게 앞에서 줄을 바꿈.
/// 일본어 글자가 없거나 마지막 줄이 길면 그대로 둠
pub(super) fn keep_ja_short_last(ui: &egui::Ui, mut text: String, font: egui::FontId) -> String {
    let ja = text.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c));
    if !ja || text.contains('\n') {
        return text;
    }
    let w = ui.available_width();
    let g = ui.fonts_mut(|f| f.layout(text.clone(), font, egui::Color32::BLACK, w));
    if g.rows.len() < 2 {
        return text;
    }
    let last: String = g.rows.last().map(|r| r.glyphs.iter().map(|c| c.chr).collect()).unwrap_or_default();
    let last = last.trim_end();
    let n = last.chars().count();
    if n == 0 || n > 3 || !text.ends_with(last) {
        return text;
    }
    let mut idx = text.len() - last.len();
    let mut moved = 0;
    while moved < 5 - n && idx > 0 {
        let Some(c) = text[..idx].chars().next_back() else { break };
        if c == '\n' || c == ' ' {
            break;
        }
        idx -= c.len_utf8();
        moved += 1;
    }
    // 다음 줄이 句読点·닫는 괄호로 시작하지 않게
    let bad_start = |c: char| "、。」』）)!?！？".contains(c);
    while idx > 0 && text[idx..].chars().next().is_some_and(bad_start) {
        let c = text[..idx].chars().next_back().unwrap();
        idx -= c.len_utf8();
    }
    if idx > 0 && moved > 0 {
        text.insert(idx, '\n');
    }
    text
}
