//! 풀기 결과 창: 항목마다 성공·실패·건너뜀·이름 바뀜과 이유. 상태로 거르기, 목록 복사, 폴더 열기.
//! 가상 목록(보이는 줄만 그림)이라 10만 개도 가볍다. 경로는 메모리에만 두고 디스크에 쓰지 않는다.
use super::*;
use hamsooni_zip::results::{ResultList, Status};
use std::collections::HashSet;
use std::sync::Arc;

pub(super) struct ResultsWin {
    pub list: Arc<ResultList>,
    pub show: HashSet<Status>,
    pub idx: Vec<u32>,
}

impl ResultsWin {
    pub fn new(list: Arc<ResultList>) -> Self {
        // 처음에는 문제 있는 줄(실패·건너뜀·이름 바뀜)이 있으면 그것만, 없으면 전부
        let c = list.counts();
        // 검사 결과는 압축 파일 몇 개뿐이라 늘 전부
        let show: HashSet<Status> = if !list.test && c.failed + c.skipped + c.renamed > 0 { [Status::Failed, Status::Skipped, Status::Renamed].into_iter().collect() } else { Status::ALL.into_iter().collect() };
        let idx = list.filtered(&show);
        ResultsWin { list, show, idx }
    }
}

/// 결과 목록 → 알림에 붙일 요약 줄과 「자세히」 (실패·건너뜀이 있거나 설정을 켰으면)
pub(super) fn attach(n: &mut Notice, list: ResultList, always: bool) -> Option<Arc<ResultList>> {
    let c = list.counts();
    n.lines.insert(0, c.summary());
    if c.problems() || always {
        let a = Arc::new(list);
        n.details = Some(a.clone());
        return Some(a);
    }
    None
}

impl App {
    /// 결과 알림을 띄우고, 설정을 켰으면 결과 창도 바로 연다
    pub(super) fn notice_with_results(&mut self, mut n: Notice, list: ResultList) {
        let always = self.settings.result_details;
        let a = attach(&mut n, list, always);
        self.set_notice(n);
        self.results_win = match (a, always) {
            (Some(a), true) => Some(ResultsWin::new(a)),
            _ => None,
        };
    }

    pub(super) fn open_results(&mut self, list: Arc<ResultList>) {
        self.results_win = Some(ResultsWin::new(list));
    }

    pub(super) fn results_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(w) = &mut self.results_win else { return };
        let mut open = true;
        let mut copy: Option<String> = None;
        let mut reveal: Option<PathBuf> = None;
        let counts = w.list.counts();
        widgets::dialog(ctx, if w.list.test { t!("검사 결과") } else { t!("풀기 결과") }, 700.0).open(&mut open).show(ctx, |ui| {
            let head = if w.list.test { t!("압축 파일 {a0}개 검사: 이상 없음 {a1}개 · 문제 {a2}개", a0 = counts.ok + counts.failed + counts.skipped, a1 = counts.ok, a2 = counts.failed + counts.skipped).to_string() } else { counts.summary() };
            ui.label(RichText::new(head).strong().color(p.text));
            // 상태로 거르기
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t!("보기:")).color(p.subtext));
                for st in Status::ALL {
                    let n = match st {
                        Status::Ok => counts.ok,
                        Status::Failed => counts.failed,
                        Status::Skipped => counts.skipped,
                        Status::Renamed => counts.renamed,
                    };
                    let mut on = w.show.contains(&st);
                    if widgets::check(ui, &mut on, format!("{} ({n})", st.label())).changed() {
                        changed = true;
                        if on {
                            w.show.insert(st);
                        } else {
                            w.show.remove(&st);
                        }
                    }
                }
            });
            if changed {
                w.idx = w.list.filtered(&w.show);
            }
            ui.separator();
            let (_, cap) = widgets::dialog_limits(ui.ctx(), 0.0);
            // 가장 낮은 창(400점)에서도 창 전체가 화면 안에 들도록 아래 한도는 100점
            let h = (cap - 140.0).clamp(100.0, 420.0);
            // 줄마다 두 줄: 위는 이름(압축 파일 안 경로), 아래는 이유 → 둘 다 창 폭을 다 씀 (좁은 칸에서 잘리지 않게)
            let line_h = ui.text_style_height(&egui::TextStyle::Body);
            let row_h = line_h * 2.0 + 10.0;
            let list = w.list.clone();
            let idx = &w.idx;
            ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                if idx.is_empty() {
                    ui.label(RichText::new(t!("보여 줄 항목이 없어요")).color(p.subtext));
                    return;
                }
                egui_extras::TableBuilder::new(ui)
                    .id_salt("results-tbl")
                    .striped(true)
                    .max_scroll_height(h)
                    .min_scrolled_height(h.min(100.0))
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(egui_extras::Column::auto().at_least(70.0))
                    .column(egui_extras::Column::remainder().at_least(160.0).clip(true))
                    .header(line_h + 8.0, |mut hd| {
                        hd.col(|ui| {
                            ui.label(RichText::new(t!("상태")).strong());
                        });
                        hd.col(|ui| {
                            ui.label(RichText::new(format!("{} · {}", t!("이름"), t!("이유"))).strong());
                        });
                    })
                    .body(|body| {
                        body.rows(row_h, idx.len(), |mut row| {
                            let r = &list.rows[idx[row.index()] as usize];
                            let color = match r.status {
                                Status::Ok => p.ok,
                                Status::Failed => p.danger,
                                Status::Skipped => p.subtext,
                                Status::Renamed => p.accent,
                            };
                            row.col(|ui| {
                                ui.label(RichText::new(r.status.label()).color(color));
                            });
                            row.col(|ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.add(egui::Label::new(RichText::new(&r.path).color(p.text)).truncate()).on_hover_text(&r.path);
                                    let why = r.reason();
                                    let why = if why.is_empty() { "—".to_string() } else { why };
                                    ui.add(egui::Label::new(RichText::new(&why).color(p.subtext)).truncate()).on_hover_text(&why);
                                });
                            });
                        });
                    });
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button(t!("목록 복사")).on_hover_text(t!("지금 보이는 줄을 복사해요 (상태·이름·이유)")).clicked() {
                    copy = Some(w.list.to_text(&w.idx));
                }
                if let Some(f) = &w.list.folder {
                    if ui.button(t!("폴더 열기")).clicked() {
                        reveal = Some(f.clone());
                    }
                }
            });
        });
        if let Some(t) = copy {
            ctx.copy_text(t);
        }
        if let Some(f) = reveal {
            if f.is_dir() {
                platform::open_folder(&f);
            } else {
                platform::reveal_in_file_manager(&f);
            }
        }
        if !open {
            self.results_win = None;
        }
    }
}
