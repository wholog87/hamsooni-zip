//! 빈 화면·경로 막대·파일 목록 표 (app.rs 에서 그대로 옮김)
use super::menubar::Act;
use super::*;

impl App {

    pub(super) fn empty_state(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let title = t!("압축 파일을 여기로 끌어다 놓아 보세요").to_string();
        let hint = t!("ZIP · 7Z · RAR · TAR · ISO(UDF) · CAB · LZH · ARJ · WIM · DMG · RPM · DEB … 를 열 수 있고, 파일이나 폴더를 놓으면 압축해요").to_string();
        // 글자를 키우거나 창이 작으면 맨 아래 안내 둘째 줄이 창 끝에 잘렸다.
        // 안내가 들어갈 높이를 재서 햄스터 크기와 위 여백을 먼저 줄이고, 그래도 모자라면 스크롤로 끝까지 보이게 한다.
        let avail_h = ui.available_height();
        let w = ui.available_width();
        let gap = ui.spacing().item_spacing.y;
        let body_font = egui::TextStyle::Body.resolve(ui.style());
        let (title_h, hint_h) = ui.fonts_mut(|f| {
            let t = f.layout(title.clone(), egui::FontId::proportional(18.0), egui::Color32::WHITE, w).size().y;
            let h = f.layout(hint.clone(), body_font, egui::Color32::WHITE, w).size().y;
            (t, h)
        });
        let (top, mascot) = empty_state_fit(avail_h, title_h + hint_h + 4.0 * gap);
        let out = egui::ScrollArea::vertical().id_salt("hz-empty-state").auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(top);
                if mascot > 0.0 {
                    widgets::hamster(ui, mascot);
                    ui.add_space(10.0);
                }
                ui.label(RichText::new(&title).size(18.0).strong());
                ui.label(RichText::new(&hint).color(p.subtext));
            });
        });
        // 시험용: 스크롤로 닿아야 하는 만큼 내용이 넘쳤는지
        let overflow = out.content_size.y > out.inner_rect.height() + 0.5;
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("hz-empty-overflow"), overflow));
    }

    pub(super) fn breadcrumb(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let Some(l) = self.listing.clone() else { return };
        let mut goto: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            let can_up = !self.cwd.is_empty() && self.query.trim().is_empty();
            if widgets::named(crate::widgets::add_enabled(ui, can_up, egui::Button::new("⬆")), t!("위 폴더로")).on_hover_text(t!("위 폴더로")).clicked() {
                goto = Some(parent_of(&self.cwd).to_string());
            }
            let root = l.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| t!("압축 파일").into());
            if ui.add(egui::Button::new(RichText::new(format!("📦 {root}")).strong()).frame(false)).clicked() {
                goto = Some(String::new());
            }
            let mut acc = String::new();
            for seg in self.cwd.split('/').filter(|s| !s.is_empty()) {
                ui.label(RichText::new("›").color(p.subtext));
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(seg);
                if ui.add(egui::Button::new(seg).frame(false)).clicked() {
                    goto = Some(acc.clone());
                }
            }
            if !self.query.trim().is_empty() {
                ui.label(RichText::new(t!("— '{a0}' 검색 결과 {a1}개", a0 = self.query.trim(), a1 = self.rows.len())).color(p.subtext));
                if self.content_job.is_some() {
                    ui.spinner();
                    ui.label(RichText::new(t!("내용 찾는 중…")).color(p.subtext));
                } else if let Some(s) = &self.content_status {
                    ui.label(RichText::new(s).color(p.subtext).small());
                    if !self.content_locked.is_empty() && ui.small_button(t!("문서 암호로 찾기…")).clicked() {
                        self.open_content_pw();
                    }
                }
            }
        });
        if let Some(g) = goto {
            self.go_to(&g);
        }
        ui.add_space(4.0);
    }

    pub(super) fn table(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if let Some(l) = self.listing.clone() {
            if l.index_status != hamsooni_zip::model::IndexStatus::Ok || l.salvage {
                salvage_banner(self, ui, p, &l);
            }
        }
        let mut nav: Option<String> = None;
        let mut clicked: Option<(usize, bool, bool)> = None;
        let mut drag_row: Option<usize> = None;
        let mut open_file: Option<String> = None;
        let mut ctx_pick: Option<usize> = None;
        let mut ctx_act: Option<Act> = None;
        let ctx_on = [self.act_enabled(Act::Rename), self.act_enabled(Act::Renumber), self.act_enabled(Act::Delete), self.act_enabled(Act::ExtractSel)];
        let mods = ui.ctx().input(|i| i.modifiers);
        let ui_ctx = ui.ctx().clone();
        let locked = widgets::any_window_open(&ui_ctx);
        let mut sort_click: Option<SortKey> = None;
        let (cur_key, asc) = self.sort;
        let rows = &self.rows;
        let selset = &self.sel;
        let n = rows.len();
        let header = |ui: &mut egui::Ui, label: &str, key: SortKey, click: &mut Option<SortKey>| {
            let arrow = if cur_key == key { if asc { " ▲" } else { " ▼" } } else { "" };
            if ui.add(egui::Button::new(RichText::new(format!("{label}{arrow}")).strong().color(p.subtext)).frame(false)).clicked() {
                *click = Some(key);
            }
        };
        // 칸 너비는 언어·글자 크기에 맞춰 잰다 (es/fr/ru/pt 에서 「파일 폴더」·「수정한 날짜」가 …로 잘렸음)
        let body = egui::TextStyle::Body.resolve(ui.style());
        let tw = |s: String| ui.fonts_mut(|f| f.layout_no_wrap(s, body.clone(), egui::Color32::WHITE).size().x);
        let need_type = [format!("{} ▼", t!("종류")), t!("파일 폴더").to_string(), t!("{a0} 파일", a0 = "DOCX")].into_iter().map(&tw).fold(0.0f32, f32::max);
        let need_date = [format!("{} ▼", t!("수정한 날짜")), "2026-12-31 23:59".to_string()].into_iter().map(&tw).fold(0.0f32, f32::max);
        // 크기 칸도 잰다 (윈도우 Segoe UI 에서 es 「Tamaño ▼」가 86px 칸을 6px 넘어 잘렸음 — 실기)
        let need_size = [format!("{} ▼", t!("크기")), "1023.9 MB".to_string()].into_iter().map(&tw).fold(0.0f32, f32::max);
        let w_size = size_col_width(need_size);
        let (full_date, full_type) = ((need_date + 18.0).clamp(140.0, 200.0), (need_type + 18.0).clamp(110.0, 190.0));
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(6)).show(ui, |ui| {
            // 안쪽 폭으로 계산하고, 숨긴 열은 표에 넣지 않아 불필요한 열 간격으로 크기 칸이 밀려 잘리지 않게 한다
            let inner_w = ui.available_width();
            let gap = ui.spacing().item_spacing.x;
            let scroll_w = 18.0;
            let show_date = inner_w >= 120.0 + w_size + full_date + gap * 2.0 + scroll_w;
            let show_type = inner_w >= 120.0 + w_size + full_date + full_type + gap * 3.0 + scroll_w;
            let fixed_w = w_size + if show_date { full_date } else { 0.0 } + if show_type { full_type } else { 0.0 };
            let gaps = gap * (1 + usize::from(show_date) + usize::from(show_type)) as f32;
            let name_min = (inner_w - fixed_w - gaps - scroll_w).clamp(60.0, 120.0);
            let mut tb = TableBuilder::new(ui);
            if let Some(i) = self.scroll_to_row.take() {
                tb = tb.scroll_to_row(i, None);
            }
            tb = tb
                .id_salt(("tbl", self.table_gen, show_date, show_type))
                .striped(true)
                .sense(Sense::click_and_drag())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::remainder().at_least(name_min).clip(true));
            if show_date {
                tb = tb.column(Column::exact(full_date));
            }
            if show_type {
                tb = tb.column(Column::exact(full_type));
            }
            tb
                .column(Column::exact(w_size))
                .header(28.0, |mut h| {
                    h.col(|ui| header(ui, t!("이름"), SortKey::Name, &mut sort_click));
                    if show_date {
                        h.col(|ui| header(ui, t!("수정한 날짜"), SortKey::Date, &mut sort_click));
                    }
                    if show_type {
                        h.col(|ui| header(ui, t!("종류"), SortKey::Type, &mut sort_click));
                    }
                    h.col(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| header(ui, t!("크기"), SortKey::Size, &mut sort_click));
                    });
                })
                .body(|body| {
                    // rows: 화면에 보이는 행만 그린다 → 수십만 항목도 부드럽게
                    body.rows(28.0, n, |mut row| {
                        let r = &rows[row.index()];
                        row.set_selected(selset.contains(&r.full_path));
                        row.col(|ui| {
                            widgets::file_icon(ui, r.is_dir, &r.ext, &r.name);
                            // 글자 선택(selectable)이 켜져 있으면 이름 위 더블클릭이 '낱말 선택'으로 먹혀 폴더가 안 열린다 → 끈다
                            // 아랍·히브리 이름은 확장자를 옆 칸에 따로 그려, 글자 방향 때문에 .txt 가 왼쪽으로 가지 않게 함
                            widgets::filename_label(ui, &r.name, |s| egui::RichText::new(s), true);
                            if let Some(st) = salvage_status_label(&self.listing, &r.full_path) {
                                let color = match st.as_str() {
                                    s if s == t!("복구 가능") => p.ok,
                                    s if s == t!("손상됨") => p.danger,
                                    _ => p.subtext,
                                };
                                ui.add(egui::Label::new(RichText::new(st).small().color(color)).truncate().selectable(false));
                            }
                        });
                        if show_date {
                            row.col(|ui| {
                                ui.add(egui::Label::new(RichText::new(r.modified.map(|m| m.to_string()).unwrap_or_default()).color(p.subtext)).truncate().selectable(false));
                            });
                        }
                        if show_type {
                            row.col(|ui| {
                                ui.add(egui::Label::new(RichText::new(r.type_label()).color(p.subtext)).truncate().selectable(false));
                            });
                        }
                        row.col(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let Some(s) = r.size {
                                    ui.add(egui::Label::new(human_size(s)).selectable(false));
                                }
                            });
                        });
                        let resp = row.response();
                        // 화면 읽기 프로그램(내레이터 등)이 줄을 '이름, 크기(또는 종류), 날짜'로 읽게
                        let selected = selset.contains(&r.full_path);
                        // 역할은 '목록 항목'(선택됨 표시 포함) → UI 자동화에서 SelectionItem 으로 보임 (단추·토글로 읽히지 않게)
                        let speech = row_speech(r);
                        ui_ctx.accesskit_node_builder(resp.id, |node| {
                            node.set_role(egui::accesskit::Role::ListItem);
                            node.set_label(speech);
                            node.set_selected(selected);
                        });
                        if !locked && resp.clicked() {
                            clicked = Some((row.index(), mods.command, mods.shift));
                        }
                        if !locked && resp.drag_started() {
                            drag_row = Some(row.index());
                        }
                        if !locked && resp.secondary_clicked() {
                            ctx_pick = Some(row.index());
                        }
                        if !locked {
                            resp.context_menu(|ui| {
                                for (a, on) in [Act::Rename, Act::Renumber, Act::Delete, Act::ExtractSel].into_iter().zip(ctx_on) {
                                    if crate::widgets::add_enabled(ui, on, egui::Button::new(a.label(false))).clicked() {
                                        ctx_act = Some(a);
                                        ui.close();
                                    }
                                }
                            });
                        }
                        if !locked && resp.double_clicked() {
                            if r.is_dir {
                                nav = Some(r.full_path.clone());
                            } else {
                                open_file = Some(r.full_path.clone());
                            }
                        }
                    });
                });
        });
        if let Some(k) = sort_click {
            self.sort = if self.sort.0 == k { (k, !self.sort.1) } else { (k, true) };
            diag::record("sort", &[("key", Field::Tag(match k { SortKey::Name => "name", SortKey::Size => "size", SortKey::Date => "date", SortKey::Type => "type" })), ("asc", Field::Tag(if self.sort.1 { "yes" } else { "no" }))]);
            self.rows_dirty = true;
        }
        if let Some((idx, ctrl, shift)) = clicked {
            let keys: Vec<String> = self.rows.iter().map(|r| r.full_path.clone()).collect();
            apply_click(&mut self.sel, &mut self.sel_anchor, &keys, idx, ctrl, shift);
            self.key_anchor = None;
        }
        if let Some(idx) = ctx_pick {
            if let Some(r) = self.rows.get(idx) {
                if !self.sel.contains(&r.full_path) {
                    self.sel.clear();
                    self.sel.insert(r.full_path.clone());
                    self.sel_anchor = Some(idx);
                }
            }
        }
        if let Some(a) = ctx_act {
            self.do_act(&ui_ctx, a);
        }
        if let Some(idx) = drag_row {
            if let Some(r) = self.rows.get(idx) {
                if !self.sel.contains(&r.full_path) {
                    self.sel.clear();
                    self.sel.insert(r.full_path.clone());
                    self.sel_anchor = Some(idx);
                }
                let paths: Vec<String> = self.sel.iter().cloned().collect();
                egui::DragAndDrop::set_payload(ui.ctx(), ArchDrag { paths });
            }
        }
        if let Some(d) = nav {
            self.go_to(&d);
        }
        if let Some(f) = open_file {
            if self.job.is_none() {
                self.preview(&ui.ctx().clone(), f);
            }
        }
    }
}

/// 줄 하나를 소리 내어 읽을 글: 이름, 크기(폴더면 '파일 폴더'), 수정한 날짜
fn row_speech(r: &Row) -> String {
    let mut parts = vec![r.name.clone()];
    match r.size {
        Some(s) if !r.is_dir => parts.push(human_size(s)),
        _ => parts.push(r.type_label()),
    }
    if let Some(m) = r.modified {
        parts.push(m.to_string());
    }
    parts.join(", ")
}

/// 목록 '크기' 칸 너비: 글자 폭 + 여백, 86~150px
pub(crate) fn size_col_width(need: f32) -> f32 {
    (need + 24.0).clamp(86.0, 150.0)
}

#[cfg(test)]
mod size_col_tests {
    use super::size_col_width;
    #[test]
    fn size_column_fits_its_header() {
        // 윈도우에서 잰 es 「Tamaño ▼」 ≈ 74px → 86 칸에 18px 여백이면 잘리지 않아야
        for need in [40.0f32, 68.0, 74.0, 92.0, 120.0] {
            let w = size_col_width(need);
            assert!(w >= need + 12.0 || w == 150.0, "need {need} → {w}");
            assert!(w >= 86.0);
        }
    }
}

fn salvage_status_label(listing: &Option<std::sync::Arc<hamsooni_zip::open::ArchiveListing>>, path: &str) -> Option<String> {
    let l = listing.as_ref()?;
    if l.index_status == hamsooni_zip::model::IndexStatus::Ok && !l.salvage {
        return None;
    }
    let h = l.entries.iter().find(|e| e.path == path).map(|e| e.salvage)?;
    match h {
        hamsooni_zip::model::SalvageHealth::Recoverable => Some(t!("복구 가능").into()),
        hamsooni_zip::model::SalvageHealth::Damaged => Some(t!("손상됨").into()),
        hamsooni_zip::model::SalvageHealth::NeedPassword => Some(t!("암호 필요").into()),
        hamsooni_zip::model::SalvageHealth::Unchecked => None,
    }
}

fn salvage_banner(app: &mut App, ui: &mut egui::Ui, p: &Palette, l: &hamsooni_zip::open::ArchiveListing) {
    use hamsooni_zip::model::IndexStatus;
    let title = match l.index_status {
        IndexStatus::WrapperDamaged => t!("이 압축 파일의 바깥 검사값이 맞지 않아요. 안에 든 항목은 따로 검사해, 맞는 것만 살릴 수 있게 했어요."),
        _ => t!("목차가 손상돼서, 파일을 하나씩 살펴 살릴 수 있는 항목을 찾아 봤어요. 검사값이 맞는 항목만 고를 수 있어요."),
    };
    let mut repair = false;
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.5, p.danger))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t!("목차 손상")).strong().color(p.danger));
                if ui.button(t!("🔧 ZIP 고치기…")).clicked() {
                    repair = true;
                }
            });
            ui.label(RichText::new(title).color(p.subtext));
        });
    ui.add_space(6.0);
    if repair {
        app.start_repair(ui.ctx(), l.path.clone());
    }
}


/// 빈 화면에서 햄스터 위 여백과 햄스터 크기. text_h 는 햄스터 아래 글(제목·안내·간격)이 차지하는 높이.
/// 자리가 넉넉하면 예전 값(위 여백 22%·햄스터 120)과 같고, 모자라면 위 여백 → 햄스터 크기(48까지) → 햄스터 빼기 순으로 줄인다.
/// 그래도 모자라면 스크롤로 보인다.
pub(super) fn empty_state_fit(avail_h: f32, text_h: f32) -> (f32, f32) {
    const MASCOT: f32 = 120.0;
    const MASCOT_MIN: f32 = 48.0;
    const GLUE: f32 = 10.0 + 6.0;
    let room = (avail_h - text_h - GLUE).max(0.0);
    let top_pref = (avail_h * 0.22).max(16.0);
    if room >= top_pref + MASCOT {
        (top_pref, MASCOT)
    } else if room >= MASCOT + 4.0 {
        (room - MASCOT, MASCOT)
    } else if room >= MASCOT_MIN + 4.0 {
        (4.0, (room - 4.0).min(MASCOT))
    } else {
        // 햄스터는 꾸밈이라, 글이 들어갈 자리가 모자라면 먼저 뺀다 (글이 잘리는 것보다 낫다)
        (4.0, 0.0)
    }
}
