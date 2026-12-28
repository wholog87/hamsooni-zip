//! 저장 위치 즐겨찾기 — 저장 위치를 찾을 수 없거나 쓸 수 없을 때 묻는 창, 설정의 즐겨찾기 목록.
use super::*;
use hamsooni_zip::savedest::{self, Problem, SaveDefault};

/// 화면 시험: 설정 창을 이 칸까지 굴리기
/// 「저장 위치」 즐겨찾기 목록 최소 높이
const SAVE_LIST_MIN_H: f32 = 72.0;

pub(super) static SCROLL_TO_SAVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 묻는 창을 닫은 뒤 이어서 할 일
pub(super) enum Resume {
    Normal(PendingCompress),
    Easy(easy::EasyPack),
}

pub(super) struct SaveProblem {
    pub(super) dir: PathBuf,
    pub(super) kind: Problem,
    pub(super) resume: Resume,
    /// 「다시 확인」을 눌렀는데도 그대로인지
    pub(super) again: bool,
    /// 이번 대상이 원본 폴더였는지 (그러면 「이번만 원본과 같은 폴더에」는 숨김)
    pub(super) was_source: bool,
}

/// 창에서 고른 것
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Retry,
    Recreate,
    Other,
    Source,
    Cancel,
}

impl App {
    /// 고른 것 처리 (창·시험 공용). `other` = 「다른 폴더 고르기」에서 고른 폴더 (None = 고르기 취소)
    pub(super) fn save_problem_pick(&mut self, ctx: &egui::Context, pick: Pick, other: Option<PathBuf>) {
        let Some(sp) = self.save_problem.take() else { return };
        let dir = sp.dir.clone();
        match pick {
            Pick::Cancel => match sp.resume {
                Resume::Normal(pc) => self.pending = Some(pc),
                Resume::Easy(pack) => self.easy.pack = Some(pack),
            },
            Pick::Retry => {
                if savedest::check(&dir).is_err() {
                    // 아직 그대로: 같은 창을 「아직 …」으로
                    let kind = savedest::check(&dir).err().unwrap_or(sp.kind);
                    self.save_problem = Some(SaveProblem { kind, again: true, ..sp });
                    return;
                }
                self.resume_save(ctx, sp.resume, None);
            }
            Pick::Recreate => {
                if savedest::recreate(&dir).is_err() {
                    self.save_problem = Some(SaveProblem { again: true, ..sp });
                    return;
                }
                self.resume_save(ctx, sp.resume, None);
            }
            Pick::Other => match other {
                Some(d) => self.resume_save(ctx, sp.resume, Some(SaveDefault::Folder(d))),
                None => self.save_problem = Some(sp),
            },
            Pick::Source => self.resume_save(ctx, sp.resume, Some(SaveDefault::Source)),
        }
    }

    /// 이어서 압축 (이번에만 다른 곳이면 `once`)
    fn resume_save(&mut self, ctx: &egui::Context, resume: Resume, once: Option<SaveDefault>) {
        match resume {
            Resume::Normal(mut pc) => {
                if let Some(o) = once {
                    pc.save_to = o;
                }
                self.start_compress(ctx, pc);
            }
            Resume::Easy(pack) => {
                self.save_once = once;
                self.easy_pack_start(ctx, pack);
            }
        }
    }

    pub(super) fn save_problem_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(sp) = self.save_problem.as_ref() else { return };
        let easy_mode = matches!(sp.resume, Resume::Easy(_));
        let (dir, kind, again, was_source) = (sp.dir.clone(), sp.kind, sp.again, sp.was_source);
        let mut pick = None;
        let mut open = true;
        let title = match kind {
            Problem::Missing => t!("저장 위치를 찾을 수 없어요"),
            Problem::NotWritable => t!("저장 위치에 저장할 수 없어요"),
            Problem::Protected => t!("여기에는 저장할 수 없어요"),
        };
        widgets::dialog(ctx, title, 600.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_body(ui, |ui| {
                let name = savedest::name_of(&self.settings.save_folders, &dir).map(str::to_string);
                if let Some(n) = &name {
                    ui.label(RichText::new(n).strong());
                }
                ui.add(egui::Label::new(widgets::path_rich(dir.display().to_string())).wrap());
                ui.add_space(4.0);
                if kind == Problem::Protected {
                    ui.add(egui::Label::new(t!("윈도우 폴더나 C 드라이브 맨 위예요. 다른 폴더를 골라 주세요.")).wrap());
                } else {
                    let why = match (kind, easy_mode) {
                        (Problem::Missing, true) => t!("폴더가 없어졌거나, USB·네트워크 드라이브가 빠졌어요."),
                        (Problem::Missing, false) => t!("폴더가 지워졌거나 옮겨졌어요. USB·네트워크 드라이브라면 연결이 끊겼을 수 있어요."),
                        (Problem::NotWritable, true) => t!("이 폴더에는 파일을 만들 수 없어요."),
                        _ => t!("폴더는 있지만 파일을 만들 수 없어요 (권한이 없거나 읽기 전용이에요)."),
                    };
                    ui.add(egui::Label::new(why).wrap());
                }
                if again {
                    ui.label(RichText::new(t!("다시 확인했지만 아직 그대로예요")).color(p.danger));
                }
                ui.add_space(6.0);
                let mut extras = Vec::new();
                let mut extra_pick = Vec::new();
                if kind == Problem::Missing && savedest::can_recreate(&dir) {
                    extras.push((t!("같은 자리에 다시 만들기"), true));
                    extra_pick.push(Pick::Recreate);
                }
                let retry = kind != Problem::Protected;
                if retry {
                    extras.push((t!("다른 폴더 고르기…"), true));
                    extra_pick.push(Pick::Other);
                }
                if !was_source {
                    extras.push((t!("이번만 원본과 같은 폴더에"), true));
                    extra_pick.push(Pick::Source);
                }
                let main = if retry {
                    widgets::MainBtn::Primary(t!("다시 확인"))
                } else {
                    widgets::MainBtn::Primary(t!("다른 폴더 고르기…"))
                };
                let retry_tip = t!("드라이브를 다시 꽂았으면 눌러 보세요");
                let a = widgets::dialog_actions_with(
                    ui,
                    main,
                    &extras,
                    Some(t!("취소")),
                    widgets::DialogActionOpts { main_hover: if retry { Some(retry_tip) } else { None }, ..Default::default() },
                );
                if a.main {
                    pick = Some(if retry { Pick::Retry } else { Pick::Other });
                } else if let Some(i) = a.extra {
                    pick = Some(extra_pick[i]);
                } else if a.cancel {
                    pick = Some(Pick::Cancel);
                }
            })
        });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            pick = pick.or(Some(Pick::Cancel));
        }
        if let Some(k) = pick {
            let other = if k == Pick::Other { super::nativedlg::FileDialog::new().set_title(t!("저장 위치 고르기")).pick_folder() } else { None };
            self.save_problem_pick(ctx, k, other);
        }
    }

    /// 설정 창: 「저장 위치」 (기본값 + 즐겨찾기 목록)
    pub(super) fn save_folders_settings(&mut self, ui: &mut egui::Ui, p: &Palette) {
        // 본문 스크롤 밖에서도 창 높이가 화면을 넘지 않게, 남는 칸만 쓴다
        let pad = ui.spacing().window_margin.bottomf();
        // 아래 끝은 화면 끝과, 지금 보이는 칸(나눔 칸 클립)에서 칸 아래 빈칸을 뺀 곳 가운데 위쪽.
        // 화면 끝만 보면 나눔 칸 아래에 「햄순이 생각」 칸이 있을 때 이 칸이 보이는 높이를 넘어 오른쪽 칸이 32점 스크롤되었고,
        // 목록 밖(생각 칸 위)에서 굴린 휠이 다음 클릭 때 오른쪽 칸을 밀어 「원본과 같은 폴더」 대신 「매번 묻기」가 눌렸음 (fr 1100×760)
        let view_bottom = ui.clip_rect().bottom() - crate::widgets::SPLIT_TAIL_PAD;
        let screen_bottom = ui.ctx().content_rect().shrink(12.0).bottom() - pad;
        // 보이는 높이는 스크롤 위치와 무관하게 잰다: 커서 위치로 재면 오른쪽 칸이 굴러 칸 위쪽이 가려질수록 view 가 커지고,
        // 그만큼 칸이 길어져 다시 굴러가는 되먹임이 생겼음 (ko 853 휠에 「원본과 같은 폴더」가 밀려남)
        let vis_top = ui.cursor().top().max(ui.clip_rect().top());
        let view = (screen_bottom.min(view_bottom) - vis_top).max(0.0);
        // 다만 위 고정 줄(제목·기본값·설명) + 목록 최소 높이(72)보다는 작게 하지 않는다: 짧은 화면(853 큰 글꼴)에서
        // 보이는 높이에 맞추면 설명 줄과 즐겨찾기 목록이 칸 밖으로 밀려 굴려도 닿지 않았음 (fb32719 뒤).
        // 이때는 오른쪽 칸이 스크롤되어 닿게 한다. 고정 줄 높이는 지난 화면에서 잰 값
        let fixed_id = ui.id().with("hz-save-fixed-h");
        let (fixed, first): (f32, f32) = ui.ctx().data(|d| d.get_temp(fixed_id)).unwrap_or((0.0, 0.0));
        // 목록은 적어도 첫 칸(이름·경로·단추 줄)이 통째로 들어가게: 72점이면 853 큰 글꼴에서 단추 줄이 목록 칸 밖이라 그려지지 않았음
        let need = if fixed > 0.0 { fixed + SAVE_LIST_MIN_H.max(first + 2.0) } else { 0.0 };
        // 넓은 설정(나눔 칸 안)은 오른쪽 칸이 스크롤되므로 화면 끝에 묶지 않는다. 좁은 설정은 스크롤 밖이라 화면 끝까지만
        let narrow = ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new("hz-settings-narrow"))).unwrap_or(true);
        let limit = if narrow { (screen_bottom - ui.cursor().top()).max(0.0) } else { f32::INFINITY };
        let screen = view.max(need.min(limit));
        let room = ui.available_height();
        // 나눔 칸 안의 available_height 는 오른쪽 스크롤 칸의 보이는 높이다. 거기에 고정 줄 + 목록 최소 높이가 들어가면
        // 그 안에 묶어 목록만 굴러가게 하고(fr 1100 휠), 안 들어가면(853 큰 글꼴) 묶지 않아 오른쪽 칸을 굴려 목록에 닿게 한다.
        // 묶으면 목록이 칸 밖으로 밀려 아예 그려지지 않았음
        let fits = narrow || room - fixed >= SAVE_LIST_MIN_H;
        let cap = (if room.is_finite() && fits { room.min(screen) } else { screen }).max(0.0);
        if cap < 1.0 {
            return;
        }
        let w = ui.available_width();
        let origin = ui.cursor().min;
        let rect = egui::Rect::from_min_size(origin, egui::vec2(w, cap));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_width(w);
        child.set_max_height(cap);
        child.set_clip_rect(rect.intersect(child.clip_rect()));
        let (fixed_now, first_now) = self.save_folders_settings_inner(&mut child, p);
        if (fixed_now - fixed).abs() > 0.5 || (first_now - first).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(fixed_id, (fixed_now, first_now)));
            ui.ctx().request_repaint();
        }
        ui.advance_cursor_after_rect(rect);
    }

    /// 위 고정 줄(제목·기본값·설명) 높이와 즐겨찾기 첫 칸 높이를 돌려준다
    fn save_folders_settings_inner(&mut self, ui: &mut egui::Ui, p: &Palette) -> (f32, f32) {
        let top0 = ui.cursor().top();
        let _head = super::section_head(ui, p, t!("저장 위치"));
        let jump = SCROLL_TO_SAVE.swap(false, std::sync::atomic::Ordering::Relaxed);
        // 기본값 줄은 스크롤 밖에 두어, 즐겨찾기를 내려 봐도 「원본과 같은 폴더」가 가려지지 않게 함
        let src = {
            let s = &mut self.settings;
            let r = ui.horizontal_wrapped(|ui| {
                let r = ui.radio_value(&mut s.save_default, SaveDefault::Source, t!("원본과 같은 폴더"));
                ui.radio_value(&mut s.save_default, SaveDefault::Ask, t!("매번 묻기"));
                r
            }).inner;
            ui.add(egui::Label::new(egui::RichText::new(t!("처음 값은 「원본과 같은 폴더」예요. 같은 이름이 있으면 「이름 (2)」로 만들어요.")).color(p.subtext)).wrap());
            r
        };
        if jump {
            let clip = ui.clip_rect();
            if !clip.contains_rect(src.rect.shrink(1.0)) {
                src.scroll_to_me(Some(egui::Align::TOP));
            }
        }
        let fixed_h = ui.cursor().top() - top0;
        let rest = ui.available_height().max(SAVE_LIST_MIN_H);
        let mut act: Option<(usize, &str)> = None;
        let mut renamed: Option<(usize, String)> = None;
        let mut first_h = 0.0f32;
        let list_out = egui::ScrollArea::vertical()
            .id_salt("hz-save-folders")
            .max_height(rest)
            .min_scrolled_height(rest)
            .auto_shrink([false, false])
            .show(ui, |ui| {
        let s = &mut self.settings;
        let n = s.save_folders.len();
        for (i, f) in s.save_folders.iter().enumerate() {
            let row_top = ui.cursor().top();
            let missing = savedest::check(&f.path).is_err();
            let val = SaveDefault::Folder(f.path.clone());
            let label = if missing { format!("⚠ {}", f.name) } else { f.name.clone() };
            let tip = widgets::path_rich(f.path.display().to_string());
            let selected = s.save_default == val;
            let row_w = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(row_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_width(row_w);
                ui.horizontal(|ui| {
                    let r = ui.radio(selected, "");
                    let w = ui.available_width().max(32.0);
                    let l = ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_max_width(w);
                        ui.add(egui::Label::new(label).wrap().sense(egui::Sense::click())).on_hover_text(tip.clone())
                    }).inner;
                    if r.clicked() || l.clicked() {
                        s.save_default = val;
                    }
                });
            });
            ui.indent(("save_folder", i), |ui| {
            ui.add(egui::Label::new(widgets::path_rich(f.path.display().to_string()).small().color(p.subtext)).wrap());
            if missing {
                ui.add(egui::Label::new(RichText::new(t!("⚠ 지금은 이 폴더를 찾을 수 없거나 저장할 수 없어요. 「위치 바꾸기…」로 고칠 수 있어요")).small().color(p.danger)).wrap());
            }
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("↑").on_hover_text(t!("위로")).clicked() && i > 0 {
                    act = Some((i, "up"));
                }
                if ui.small_button("↓").on_hover_text(t!("아래로")).clicked() && i + 1 < n {
                    act = Some((i, "down"));
                }
                if ui.small_button(t!("이름 바꾸기")).clicked() {
                    act = Some((i, "rename"));
                }
                if ui.small_button(t!("위치 바꾸기…")).clicked() {
                    act = Some((i, "move"));
                }
                if ui.small_button("🗑").on_hover_text(t!("즐겨찾기에서 빼기 (폴더는 지우지 않아요)")).clicked() {
                    act = Some((i, "remove"));
                }
            });
            if let Some((_, buf)) = self.save_rename.as_mut().filter(|(ri, _)| *ri == i) {
                let mut done = false;
                ui.horizontal_wrapped(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(buf).desired_width(200.0).char_limit(40));
                    if ui.button(t!("확인")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        done = true;
                    }
                });
                if done {
                    renamed = Some((i, savedest::clean_name(buf)));
                }
            }
            });
            if i == 0 {
                first_h = ui.cursor().top() - row_top;
            }
        }
        if let Some((i, name)) = renamed {
            if !name.is_empty() {
                s.save_folders[i].name = name;
            }
            self.save_rename = None;
        }
        if let Some((i, a)) = act {
            match a {
                "up" => s.save_folders.swap(i, i - 1),
                "down" => s.save_folders.swap(i, i + 1),
                "rename" => self.save_rename = Some((i, s.save_folders[i].name.clone())),
                "move" => {
                    if let Some(d) = super::nativedlg::FileDialog::new().set_title(t!("저장 위치 고르기")).pick_folder() {
                        match savedest::relocate(&mut s.save_folders, &mut s.save_default, i, d) {
                            Err(savedest::AddErr::Protected) => self.save_note = Some(t!("윈도우 폴더나 C 드라이브 맨 위예요. 다른 폴더를 골라 주세요.").to_string()),
                            Err(_) => self.save_note = Some(t!("이미 즐겨찾기에 있는 폴더예요").to_string()),
                            Ok(()) => {}
                        }
                    }
                }
                _ if !hamsooni_zip::schedule::users_of(&hamsooni_zip::schedule::load(), &s.save_folders[i].path).is_empty() => {
                    // 예약 압축이 쓰는 폴더는 빼지 않고 알림
                    let who = hamsooni_zip::schedule::users_of(&hamsooni_zip::schedule::load(), &s.save_folders[i].path).join(", ");
                    self.save_note = Some(t!("예약 압축 「{a0}」이(가) 이 폴더를 쓰고 있어요. 예약을 먼저 고치거나 지워 주세요", a0 = who));
                }
                _ => {
                    savedest::remove(&mut s.save_folders, &mut s.save_default, i);
                    self.save_rename = None;
                }
            }
        }
        let expert = self.settings.mode == hamsooni_zip::settings::UiMode::Expert;
        let cap = savedest::add_limit(expert);
        let n_folders = self.settings.save_folders.len();
        ui.horizontal_wrapped(|ui| {
            let s = &mut self.settings;
            let full = s.save_folders.len() >= cap;
            if crate::widgets::add_enabled(ui, !full, egui::Button::new(t!("📁 폴더 추가…"))).clicked() {
                if let Some(d) = super::nativedlg::FileDialog::new().set_title(t!("저장 위치 고르기")).pick_folder() {
                    if s.save_folders.len() >= cap {
                        self.save_note = Some(t!("이미 즐겨찾기에 있는 폴더예요").to_string());
                    } else {
                        match savedest::add(&mut s.save_folders, d) {
                            Err(savedest::AddErr::Protected) => self.save_note = Some(t!("윈도우 폴더나 C 드라이브 맨 위예요. 다른 폴더를 골라 주세요.").to_string()),
                            Err(_) => self.save_note = Some(t!("이미 즐겨찾기에 있는 폴더예요").to_string()),
                            Ok(_) => {}
                        }
                    }
                }
            }
            ui.label(RichText::new(format!("{}/{}", s.save_folders.len(), cap)).color(p.subtext));
            if !expert && n_folders > savedest::MAX_BASIC {
                ui.label(RichText::new(t!("상세 모드에서 바꿀 수 있어요")).small().color(p.subtext));
            }
        });
        if let Some(n) = &self.save_note {
            ui.label(RichText::new(n).color(p.danger));
        }
        ui.add(egui::Label::new(RichText::new(t!("즐겨찾기 폴더를 고르면 저장 창 없이 바로 저장해요.\n같은 이름이 있으면 「이름 (2)」로 만들어요.\n폴더가 없거나 쓸 수 없으면 묻고, 다른 곳에 몰래 저장하지 않아요")).color(p.subtext)).wrap());
            });
        // 목록 위에서 굴린 휠은 목록 끝에 닿아도 오른쪽 칸으로 넘기지 않는다: 넘기면 오른쪽 칸이 굴러
        // 「원본과 같은 폴더」 줄이 위로 밀려 가려졌음 (fr 853 보통 글꼴 save_source)
        // 부드러운 휠의 남은 몫도 다음 화면들에서 오른쪽 칸으로 흘러가므로, 그 휠 동작이 끝날 때까지(또는 목록 밖에서 새로 굴릴 때까지) 막는다
        let own_id = egui::Id::new("hz-save-list-wheel-own");
        // 칸이 넘치면 오른쪽 칸 아래 반 잘림 보정이 그리기 범위만 줄이므로, 목록 자리(가려진 아래 몫 포함) 위면 목록 휠로 본다
        let top_clip = ui.clip_rect().top();
        let over = ui.ctx().pointer_hover_pos().is_some_and(|q| list_out.inner_rect.contains(q) && q.y >= top_clip);
        let (left, raw, scrolling) = ui.input(|i| (i.smooth_scroll_delta.y, i.raw.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. })), i.is_scrolling()));
        let mut own: bool = ui.ctx().data(|d| d.get_temp(own_id)).unwrap_or(false);
        if over && left != 0.0 {
            own = true;
        } else if !scrolling || (!over && raw) {
            own = false;
        }
        if own {
            ui.ctx().input_mut(|i| i.smooth_scroll_delta.y = 0.0);
        }
        ui.ctx().data_mut(|d| d.insert_temp(own_id, own));
        (fixed_h, first_h)
    }
}

/// 압축 창의 「저장 위치」 칩 (원본과 같은 폴더 · 즐겨찾기 · 다른 곳…). 바꾸면 true
pub(super) fn save_chips(ui: &mut egui::Ui, p: &Palette, to: &mut SaveDefault, folders: &[savedest::Folder], focus: Option<&mut Option<super::idea::Section>>) -> bool {
    let before = to.clone();
    ui.horizontal_wrapped(|ui| {
        if let Some(f) = focus {
            super::idea::title(ui, p, f, super::idea::Section::Dest);
        } else {
            ui.label(RichText::new(t!("💾 저장 위치")).color(p.subtext));
        }
        if ui.selectable_label(*to == SaveDefault::Source, t!("원본과 같은 폴더")).clicked() {
            *to = SaveDefault::Source;
        }
        for f in folders {
            let on = matches!(to, SaveDefault::Folder(d) if *d == f.path);
            let missing = savedest::check(&f.path).is_err();
            let label = if missing { format!("⚠ {}", f.name) } else { f.name.clone() };
            let hover = if missing { widgets::path_rich(format!("{}\n{}", f.path.display(), t!("지금은 이 폴더를 찾을 수 없거나 저장할 수 없어요"))) } else { widgets::path_rich(f.path.display().to_string()) };
            if ui.selectable_label(on, label).on_hover_text(hover).clicked() {
                *to = SaveDefault::Folder(f.path.clone());
            }
        }
        // 「다른 곳…」 = 이번에는 저장 창으로 고르기 (= 매번 묻기)
        if ui.selectable_label(*to == SaveDefault::Ask, t!("다른 곳…")).on_hover_text(t!("저장 창에서 위치와 이름을 골라요")).clicked() {
            *to = SaveDefault::Ask;
        }
    });
    *to != before
}
