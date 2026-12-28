//! 예약 압축 한 달 달력: 날마다 성공(●)·실패(×)·놓침(▲)을 작게 표시하고, 날짜를 누르면 그 날의 기록을 보여 준다.
//! 이 PC 의 schedule-log.txt 를 읽기만 하며 새 파일은 만들지 않는다.
use super::*;
use egui::{pos2, vec2};
use hamsooni_zip::schedule::{self as sch, LogRec, Schedule, Status};

pub(super) struct CalUi {
    pub name: String,
    pub year: i32,
    pub month: u32,
    pub sel: Option<u32>,
    pub recs: Vec<LogRec>,
    pub sched: Option<Schedule>,
}

impl CalUi {
    pub(super) fn open(s: &Schedule, now: i64) -> CalUi {
        let st = hamsooni_zip::platform::local_secs_stamp(now);
        CalUi { name: s.name.clone(), year: st.year as i32, month: st.month as u32, sel: Some(st.day as u32), recs: sch::read_log(s.id), sched: Some(s.clone()) }
    }

    fn step(&mut self, d: i32) {
        let m = self.month as i32 - 1 + d;
        self.year += m.div_euclid(12);
        self.month = (m.rem_euclid(12) + 1) as u32;
        self.sel = None;
    }

    fn day_key(&self, d: u32) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, d)
    }

    /// 그 날의 (성공, 실패, 놓침, 확인 필요) 횟수. 늦게 실행도 성공으로 센다
    fn counts(&self, d: u32) -> (usize, usize, usize, usize) {
        let k = self.day_key(d);
        let mut c = (0, 0, 0, 0);
        for r in self.recs.iter().filter(|r| r.day() == k) {
            match r.status {
                Status::Normal | Status::Late => c.0 += 1,
                Status::Failed => c.1 += 1,
                Status::Missed => c.2 += 1,
                Status::Check => c.3 += 1,
            }
        }
        c
    }
}

fn mark(ui: &egui::Ui, center: egui::Pos2, kind: u8, color: egui::Color32, hollow: bool) {
    let p = ui.painter();
    let r = 3.5;
    match kind {
        0 if hollow => {
            p.circle_stroke(center, r, Stroke::new(1.2, color));
        }
        0 => {
            p.circle_filled(center, r, color);
        }
        1 => {
            let s = Stroke::new(1.8, color);
            p.line_segment([center + vec2(-r, -r), center + vec2(r, r)], s);
            p.line_segment([center + vec2(-r, r), center + vec2(r, -r)], s);
        }
        3 => {
            // 마름모: 확인 필요
            p.add(egui::Shape::convex_polygon(vec![center + vec2(0.0, -r - 0.5), center + vec2(r + 0.5, 0.0), center + vec2(0.0, r + 0.5), center + vec2(-r - 0.5, 0.0)], color, Stroke::NONE));
        }
        _ => {
            p.add(egui::Shape::convex_polygon(vec![center + vec2(0.0, -r - 0.5), center + vec2(r + 0.5, r), center + vec2(-r - 0.5, r)], color, Stroke::NONE));
        }
    }
}

impl App {
    pub(super) fn sched_cal_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut cal) = self.sched.cal.take() else { return };
        let now = hamsooni_zip::platform::local_now_secs();
        let today = hamsooni_zip::platform::local_secs_stamp(now);
        let (first, days) = sch::month_layout(cal.year, cal.month);
        let mut open = true;
        let mut pick: Option<u32> = None;
        let mut step = 0;
        widgets::dialog(ctx, t!("📅 예약 달력"), 440.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            let h_id = ui.id().with("sched-cal-body-h");
            if let Some(h) = ui.ctx().data(|d| d.get_temp::<f32>(h_id)) {
                ui.set_min_height(h);
                ui.set_max_height(h);
            }
            ui.add(egui::Label::new(RichText::new(&cal.name).strong()).truncate());
            ui.horizontal(|ui| {
                if widgets::named(ui.button("◀"), t!("이전 달")).on_hover_text(t!("이전 달")).clicked() {
                    step = -1;
                }
                ui.label(RichText::new(t!("{a0}년 {a1}월", a0 = cal.year, a1 = cal.month)).strong());
                if widgets::named(ui.button("▶"), t!("다음 달")).on_hover_text(t!("다음 달")).clicked() {
                    step = 1;
                }
            });
            let gap = 3.0;
            let cell_w = ((ui.available_width() - gap * 6.0) / 7.0).floor().max(34.0);
            let names = [t!("월"), t!("화"), t!("수"), t!("목"), t!("금"), t!("토"), t!("일")];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for n in names {
                    let (r, _) = ui.allocate_exact_size(vec2(cell_w, 18.0), Sense::hover());
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n, egui::TextStyle::Small.resolve(ui.style()), p.subtext);
                }
            });
            let weeks = (first as u32 + days as u32).div_ceil(7);
            for w in 0..weeks {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for c in 0..7u32 {
                        let idx = w * 7 + c;
                        let (rect, resp) = ui.allocate_exact_size(vec2(cell_w, 40.0), Sense::click());
                        if idx < first as u32 || idx >= first as u32 + days as u32 {
                            continue;
                        }
                        let d = idx - first as u32 + 1;
                        let is_today = (today.year as i32, today.month as u32, today.day as u32) == (cal.year, cal.month, d);
                        let selected = cal.sel == Some(d);
                        let fill = if selected { p.accent_soft } else if resp.hovered() { p.hover } else { p.button };
                        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
                        if is_today {
                            ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
                        }
                        ui.painter().text(rect.center_top() + vec2(0.0, 5.0), egui::Align2::CENTER_TOP, d.to_string(), egui::TextStyle::Body.resolve(ui.style()), p.text);
                        let (ok, bad, miss, chk) = cal.counts(d);
                        let future = (cal.year, cal.month, d) > (today.year as i32, today.month as u32, today.day as u32);
                        let upcoming = future && cal.sched.as_ref().is_some_and(|s| sch::fires_on(s, cal.year, cal.month, d));
                        let marks: Vec<(u8, egui::Color32, bool)> = [(0u8, ok > 0, p.ok), (1, bad > 0, p.danger), (2, miss > 0, egui::Color32::from_rgb(214, 140, 20)), (3, chk > 0, egui::Color32::from_rgb(214, 140, 20))]
                            .into_iter()
                            .filter(|m| m.1)
                            .map(|m| (m.0, m.2, false))
                            .chain(upcoming.then_some((0u8, p.subtext, true)))
                            .collect();
                        let n = marks.len() as f32;
                        for (i, (k, col, hollow)) in marks.into_iter().enumerate() {
                            mark(ui, pos2(rect.center().x + (i as f32 - (n - 1.0) / 2.0) * 12.0, rect.bottom() - 9.0), k, col, hollow);
                        }
                        let speech = format!("{} {}", t!("{a0}년 {a1}월", a0 = cal.year, a1 = cal.month), d);
                        widgets::named(resp.clone(), &speech);
                        if resp.clicked() {
                            pick = Some(d);
                        }
                    }
                });
                ui.add_space(gap - 3.0);
            }
            ui.horizontal_wrapped(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                mark(ui, r.center(), 0, p.ok, false);
                ui.label(RichText::new(Status::Normal.text()).small().color(p.subtext));
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                mark(ui, r.center(), 1, p.danger, false);
                ui.label(RichText::new(Status::Failed.text()).small().color(p.subtext));
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                mark(ui, r.center(), 2, egui::Color32::from_rgb(214, 140, 20), false);
                ui.label(RichText::new(Status::Missed.text()).small().color(p.subtext));
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                mark(ui, r.center(), 3, egui::Color32::from_rgb(214, 140, 20), false);
                ui.label(RichText::new(Status::Check.text()).small().color(p.subtext));
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                mark(ui, r.center(), 0, p.subtext, true);
                ui.label(RichText::new(t!("예정")).small().color(p.subtext));
            });
            ui.separator();
            if let Some(d) = cal.sel {
                let k = cal.day_key(d);
                ui.label(RichText::new(&k).strong());
                if let Some(s) = cal.sched.as_ref() {
                    let planned = sch::due_on_day(s, cal.year, cal.month, d);
                    if planned.len() > 1 {
                        let list = planned.iter().map(|&t| {
                            let st = hamsooni_zip::platform::local_secs_stamp(t);
                            hamsooni_zip::clockfmt::format_hm_current(st.hour, st.minute)
                        }).collect::<Vec<_>>().join(", ");
                        ui.add(egui::Label::new(RichText::new(t!("예정 시각: {a0}", a0 = list)).color(p.subtext)).wrap());
                    }
                }
                let recs: Vec<_> = cal.recs.iter().filter(|r| r.day() == k).collect();
                if recs.is_empty() {
                    ui.label(RichText::new(t!("이 날은 기록이 없어요")).color(p.subtext));
                    ui.add(egui::Label::new(RichText::new(t!("기록은 이 PC 의 schedule-log.txt 에서 읽기만 해요. 새 파일은 만들지 않아요")).small().color(p.subtext)).wrap());
                } else {
                    // 기록이 길면 달력·범례는 두고 기록만 스크롤. 마지막 줄이 잘리지 않게.
                    // 남은 높이로 매 화면 다시 재면 창이 조금씩 커지므로, 처음 자리를 기억한다.
                    let rec_id = ui.id().with("sched-cal-rec-h");
                    let want = ui.available_height().clamp(48.0, 160.0);
                    let rec_h = match ui.ctx().data(|d| d.get_temp::<f32>(rec_id)) {
                        Some(h) => h,
                        None if want >= 64.0 => {
                            ui.ctx().data_mut(|d| d.insert_temp(rec_id, want));
                            want
                        }
                        None => want,
                    };
                    egui::ScrollArea::vertical()
                        .id_salt("sched-cal-recs")
                        .max_height(rec_h)
                        .min_scrolled_height(rec_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for r in recs {
                                let col = if matches!(r.status, Status::Failed | Status::Missed) { p.danger } else if r.status == Status::Check { egui::Color32::from_rgb(214, 140, 20) } else { p.text };
                                let line = if r.detail.is_empty() { format!("{} · {}", &r.start[11..], r.status.text()) } else { format!("{} · {} — {}", &r.start[11..], r.status.text(), hamsooni_zip::i18n::unpack(&r.detail)) };
                                ui.add(egui::Label::new(RichText::new(line).color(col)).wrap());
                            }
                            ui.add(egui::Label::new(RichText::new(t!("기록은 이 PC 의 schedule-log.txt 에서 읽기만 해요. 새 파일은 만들지 않아요")).small().color(p.subtext)).wrap());
                        });
                }
            } else {
                ui.label(RichText::new(t!("날짜를 누르면 그 날의 기록이 보여요")).color(p.subtext));
                ui.add(egui::Label::new(RichText::new(t!("기록은 이 PC 의 schedule-log.txt 에서 읽기만 해요. 새 파일은 만들지 않아요")).small().color(p.subtext)).wrap());
            }
            let h = ui.min_rect().height();
            if ui.ctx().data(|d| d.get_temp::<f32>(h_id)).is_none() && h > 160.0 {
                ui.ctx().data_mut(|d| d.insert_temp(h_id, h));
            }
        }));
        if step != 0 {
            cal.step(step);
        }
        if let Some(d) = pick {
            cal.sel = Some(d);
        }
        if open {
            self.sched.cal = Some(cal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(day: &str, status: Status) -> LogRec {
        LogRec { id: 1, status, due: Some(format!("{day} 21:00")), start: format!("{day} 21:00"), detail: String::new() }
    }

    #[test]
    fn counts_per_day_and_month_steps_wrap_the_year() {
        let s = Schedule::new(1, "a".into(), "b".into(), 0);
        let mut c = CalUi::open(&s, 1_700_000_000);
        c.year = 2026;
        c.month = 12;
        c.recs = vec![rec("2026-12-05", Status::Normal), rec("2026-12-05", Status::Late), rec("2026-12-05", Status::Failed), rec("2026-12-06", Status::Missed), rec("2026-11-05", Status::Failed)];
        assert_eq!(c.counts(5), (2, 1, 0, 0));
        assert_eq!(c.counts(6), (0, 0, 1, 0));
        assert_eq!(c.counts(7), (0, 0, 0, 0));
        c.step(1);
        assert_eq!((c.year, c.month), (2027, 1));
        c.step(-2);
        assert_eq!((c.year, c.month), (2026, 11));
        assert_eq!(c.counts(5), (0, 1, 0, 0));
    }
}
