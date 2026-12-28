//! 왼쪽 "내 PC" 창: 드라이브/폴더 탐색 + 끌어다 놓기(압축 안의 항목 → 여기로 = 그 폴더에 풀기, 여기 파일 → 압축 파일 창으로 = 추가).

use hamsooni_zip::t;
use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, Align, CornerRadius, Layout, Margin, RichText, Sense, Stroke};
use hamsooni_zip::localfs::{self, LocalEntry, Place};
use hamsooni_zip::model::human_size;

use super::App;
use crate::theme::Palette;
use crate::widgets;

/// 압축 파일 안에서 끌고 있는 항목들 (압축 파일 안의 전체 경로)
#[derive(Clone)]
pub struct ArchDrag {
    pub paths: Vec<String>,
}

/// 내 PC 창에서 끌고 있는 항목들
#[derive(Clone)]
pub struct LocalDrag {
    pub paths: Vec<PathBuf>,
}

/// 클릭 규칙(탐색기와 같음): 그냥 클릭=하나만, Ctrl=토글, Shift=범위
pub fn apply_click<K: Ord + Clone>(sel: &mut BTreeSet<K>, anchor: &mut Option<usize>, keys: &[K], idx: usize, ctrl: bool, shift: bool) {
    if idx >= keys.len() {
        return;
    }
    if shift {
        let a = anchor.unwrap_or(idx).min(keys.len() - 1);
        let (lo, hi) = (a.min(idx), a.max(idx));
        if !ctrl {
            sel.clear();
        }
        for k in &keys[lo..=hi] {
            sel.insert(k.clone());
        }
    } else if ctrl {
        if !sel.remove(&keys[idx]) {
            sel.insert(keys[idx].clone());
        }
        *anchor = Some(idx);
    } else {
        sel.clear();
        sel.insert(keys[idx].clone());
        *anchor = Some(idx);
    }
}


/// 화면 읽기 프로그램이 왼쪽 목록 줄을 '이름, 크기(또는 파일 폴더)'로 읽게
fn local_row_speech(r: &localfs::LocalEntry) -> String {
    let mut parts = vec![r.name.clone()];
    if r.is_dir {
        parts.push(t!("파일 폴더").to_string());
    } else {
        parts.push(human_size(r.size));
    }
    if let Some(m) = r.modified {
        parts.push(m.to_string());
    }
    parts.join(", ")
}

impl App {
    pub(super) fn local_go(&mut self, dir: Option<PathBuf>) {
        self.local_dir = dir;
        self.local_sel.clear();
        self.local_anchor = None;
        self.local_dirty = true;
        self.local_scroll_gen += 1;
    }

    fn local_reload(&mut self) {
        self.local_dirty = false;
        self.local_err = None;
        self.local_trunc = false;
        self.local_rows.clear();
        match &self.local_dir {
            None => {
                for (label, path) in localfs::drives() {
                    self.local_rows.push(LocalEntry { name: label, path, is_dir: true, size: 0, modified: None, ext: String::new() });
                }
            }
            Some(d) => match localfs::list_dir(d) {
                Ok((v, t)) => {
                    self.local_rows = v;
                    self.local_trunc = t;
                }
                Err(e) => self.local_err = Some(t!("이 폴더를 읽을 수 없어요: {a0}", a0 = hamsooni_zip::error::io_plain(&e))),
            },
        }
    }

    pub(super) fn local_pane(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.local_dirty {
            self.local_reload();
        }
        let mut go: Option<Option<PathBuf>> = None;
        let mut open_archive: Option<PathBuf> = None;
        let mut extract_to: Option<PathBuf> = None;
        let mut compress_sel = false;
        let mut test_sel: Option<Vec<PathBuf>> = None;
        let ctx = ui.ctx().clone();
        let arch_payload = egui::DragAndDrop::payload::<ArchDrag>(&ctx);

        if ui.available_height() < 400.0 || ui.ctx().content_rect().height() <= 450.0 {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.spacing_mut().button_padding.y = 1.0;
            ui.spacing_mut().interact_size.y = ui.spacing().interact_size.y.min(18.0);
        }
        self.local_place_groups(ui, p, &mut go);
        ui.add_space(2.0);
        // 주소 줄: ⬆ + 빵부스러기
        ui.horizontal_wrapped(|ui| {
            let can_up = self.local_dir.is_some();
            if crate::widgets::named(crate::widgets::add_enabled(ui, can_up, egui::Button::new("⬆")), t!("위 폴더로")).on_hover_text(t!("위 폴더로")).clicked() {
                go = Some(self.local_dir.as_ref().and_then(|d| d.parent().map(|x| x.to_path_buf())));
            }
            if crate::widgets::named(ui.add(egui::Button::new("🔄").frame(false)), t!("새로 고침")).on_hover_text(t!("새로 고침")).clicked() {
                self.local_dirty = true;
            }
            if let Some(d) = &self.local_dir {
                // 폴더가 깊으면 마지막 3개만 보여 줘서 줄이 길어지지 않게 한다 (앞쪽은 '…' 로 줄임)
                let all = localfs::crumbs(d);
                let skip = all.len().saturating_sub(3);
                if skip > 0 {
                    ui.label(RichText::new("…").color(p.subtext));
                }
                for (i, (name, path)) in all.into_iter().enumerate().skip(skip) {
                    if i > 0 {
                        ui.label(RichText::new("›").color(p.subtext));
                    }
                    if ui.add(egui::Button::new(name).frame(false)).clicked() {
                        go = Some(Some(path));
                    }
                }
            } else {
                ui.label(RichText::new(t!("드라이브")).color(p.subtext));
            }
        });
        ui.add_space(4.0);

        let mods = ctx.input(|i| i.modifiers);
        let n = self.local_rows.len();
        let keys: Vec<PathBuf> = if n > 0 { self.local_rows.iter().map(|r| r.path.clone()).collect() } else { Vec::new() };
        let mut clicked: Option<(usize, bool, bool)> = None;
        let mut drag_start: Option<usize> = None;
        let mut hovered_drop: Option<PathBuf> = None;
        let mut released_on: Option<PathBuf> = None;
        let released = ctx.input(|i| i.pointer.any_released());
        // 아래 '선택 압축' 줄(버튼 높이 + 간격 + 목록 테두리 여백)이 잘리지 않게 남겨 둔다
        let chrome = ui.spacing().interact_size.y + ui.spacing().item_spacing.y * 3.0 + 20.0;
        let room = (ui.available_height() - chrome).max(0.0);
        // 남은 칸만 써서 「선택 압축」이 화면 아래로 밀리지 않게 한다
        let list_h = room;
        let frame = egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(4));
        let outer = frame.show(ui, |ui| {
            ui.set_height(list_h);
            ui.set_width(ui.available_width());
            if let Some(e) = &self.local_err {
                ui.label(RichText::new(e).color(p.danger));
            } else if n == 0 {
                ui.label(RichText::new(t!("비어 있어요")).color(p.subtext));
            }
            egui::ScrollArea::vertical().id_salt(("local-scroll", self.local_scroll_gen)).auto_shrink(false).show_rows(ui, 26.0, n, |ui, range| {
                for idx in range {
                    let r = &self.local_rows[idx];
                    let w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 26.0), Sense::click_and_drag());
                    let is_sel = self.local_sel.contains(&r.path);
                    let drop_hot = r.is_dir && arch_payload.is_some() && resp.contains_pointer();
                    if drop_hot {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), p.accent_soft);
                        ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
                        hovered_drop = Some(r.path.clone());
                    } else if is_sel {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), p.accent_soft);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), p.hover);
                    }
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(4.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
                    widgets::file_icon(&mut child, r.is_dir, &r.ext, &r.name);
                    child.add(egui::Label::new(&r.name).truncate().selectable(false).sense(Sense::hover()));
                    if !r.is_dir && rect.width() > 220.0 {
                        child.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(human_size(r.size)).color(p.subtext).size(12.0)).selectable(false));
                        });
                    }
                    // 화면 읽기: 줄 자체에 이름을 붙인다 (옆 Text 칸만 이름 있고 줄 Name 이 비어 있던 문제)
                    let speech = local_row_speech(r);
                    ui.ctx().accesskit_node_builder(resp.id, |node| {
                        node.set_role(egui::accesskit::Role::ListItem);
                        node.set_label(speech);
                        node.set_selected(is_sel);
                    });
                    if resp.clicked() {
                        clicked = Some((idx, mods.command, mods.shift));
                    }
                    if resp.double_clicked() {
                        if r.is_dir {
                            go = Some(Some(r.path.clone()));
                        } else if hamsooni_zip::open::detect_kind(&r.path).is_ok() {
                            open_archive = Some(r.path.clone());
                        }
                    }
                    if resp.drag_started() {
                        drag_start = Some(idx);
                    }
                    if r.is_dir && released && resp.contains_pointer() && arch_payload.is_some() {
                        released_on = Some(r.path.clone());
                    }
                }
            });
        });
        // 목록 빈 곳(또는 파일 위)에 놓으면 지금 보고 있는 폴더에 풀기
        let list_rect = outer.response.rect;
        let pos = ctx.input(|i| i.pointer.latest_pos());
        let over_list = pos.is_some_and(|q| list_rect.contains(q));
        if arch_payload.is_some() && over_list {
            if hovered_drop.is_none() && self.local_dir.is_some() {
                ui.painter().rect_stroke(list_rect, CornerRadius::same(12), Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
            }
            if released && released_on.is_none() {
                released_on = self.local_dir.clone();
            }
        }
        if let Some(dest) = released_on {
            if egui::DragAndDrop::take_payload::<ArchDrag>(&ctx).is_some() {
                extract_to = Some(dest);
            }
        }
        if arch_payload.is_some() {
            let dest_label = hovered_drop.as_ref().or(self.local_dir.as_ref()).map(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.display().to_string()));
            if let Some(l) = dest_label {
                ui.label(RichText::new(t!("놓으면 '{l}' 폴더에 풀려요", l = l)).color(p.accent).strong());
            } else {
                ui.label(RichText::new(t!("폴더 위에 놓아 주세요")).color(p.subtext));
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                let any = !self.local_sel.is_empty();
                if crate::widgets::add_enabled(ui, any && self.job.is_none(), egui::Button::new(t!("📦 선택 압축 ({a0})", a0 = self.local_sel.len()))).on_hover_text(t!("고른 파일·폴더를 새 압축 파일로")).clicked() {
                    compress_sel = true;
                }
                // 고른 것 가운데 압축 파일을 차례로 검사 (풀지 않음)
                let arcs: Vec<PathBuf> = if any { self.local_rows.iter().filter(|r| !r.is_dir && self.local_sel.contains(&r.path) && hamsooni_zip::desktop::EXTS.contains(&r.ext.to_ascii_lowercase().as_str())).map(|r| r.path.clone()).collect() } else { vec![] };
                if !arcs.is_empty() && crate::widgets::add_enabled(ui, self.job.is_none(), egui::Button::new(t!("🔍 검사 ({a0})", a0 = arcs.len()))).on_hover_text(t!("고른 압축 파일이 손상되지 않았는지 차례로 검사해요 (풀지 않아요)")).clicked() {
                    test_sel = Some(arcs);
                }
                if self.local_trunc {
                    ui.label(RichText::new(t!("항목이 너무 많아 일부만 보여요")).color(p.subtext));
                }
            });
        }

        if let Some((idx, ctrl, shift)) = clicked {
            apply_click(&mut self.local_sel, &mut self.local_anchor, &keys, idx, ctrl, shift);
        }
        if let Some(idx) = drag_start {
            if !self.local_sel.contains(&keys[idx]) {
                self.local_sel.clear();
                self.local_sel.insert(keys[idx].clone());
            }
            let paths: Vec<PathBuf> = keys.iter().filter(|k| self.local_sel.contains(*k)).cloned().collect();
            egui::DragAndDrop::set_payload(&ctx, LocalDrag { paths });
        }
        if let Some(g) = go {
            self.local_go(g);
        }
        if let Some(a) = open_archive {
            self.open_path(&ctx, a);
        }
        if let Some(a) = test_sel {
            self.start_batch_test(&ctx, a);
        }
        if let Some(dest) = extract_to {
            self.extract_dragged(&ctx, dest);
        }
        if compress_sel {
            let v: Vec<PathBuf> = keys.iter().filter(|k| self.local_sel.contains(*k)).cloned().collect();
            self.compress_paths(&ctx, v);
        }
    }

    /// 압축 안에서 끌어 온 항목(현재 선택)을 `dest` 에 푼다
    pub(super) fn extract_dragged(&mut self, ctx: &egui::Context, dest: PathBuf) {
        if self.job.is_some() || self.listing.is_none() {
            return;
        }
        let paths: Vec<String> = self.sel.iter().cloned().collect();
        if paths.is_empty() {
            return;
        }
        hamsooni_zip::diag::record("drag_extract", &[("items", hamsooni_zip::diag::Field::Num(paths.len() as u64))]);
        self.extract_here_sel(ctx, Some(dest), Some(paths));
    }

    /// 끌고 있는 동안 커서 옆에 따라다니는 작은 표시
    pub(super) fn drag_ghost(&self, ctx: &egui::Context, p: &Palette) {
        let text = if let Some(d) = egui::DragAndDrop::payload::<ArchDrag>(ctx) {
            t!("📦 {a0}개 항목", a0 = d.paths.len())
        } else if let Some(d) = egui::DragAndDrop::payload::<LocalDrag>(ctx) {
            t!("📎 {a0}개 항목", a0 = d.paths.len())
        } else {
            return;
        };
        let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else { return };
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag-ghost"));
        let painter = ctx.layer_painter(layer);
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(14.0), p.text);
        let rect = egui::Rect::from_min_size(pos + egui::vec2(14.0, 14.0), galley.size() + egui::vec2(16.0, 8.0));
        painter.rect_filled(rect, CornerRadius::same(10), p.card);
        painter.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
        painter.galley(rect.min + egui::vec2(8.0, 4.0), galley, p.text);
    }

    /// 즐겨찾기·내 PC(드라이브) 묶음
    fn local_place_groups(&mut self, ui: &mut egui::Ui, p: &Palette, go: &mut Option<Option<PathBuf>>) {
        let mut changed = false;
        let mut add_folder = false;
        if ui.available_height() < 400.0 || ui.ctx().content_rect().height() <= 450.0 {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.spacing_mut().button_padding.y = 1.0;
            ui.spacing_mut().interact_size.y = ui.spacing().interact_size.y.min(18.0);
        }
        let items = self.settings.fav_list();
        // 짧은 화면(432·400)에서는 기본 세 곳만 바로 보여 주고, 나머지는 「더 보기」 뒤에 둔다
        let preview = if ui.available_height() < 400.0 || ui.ctx().content_rect().height() <= 450.0 {
            3
        } else {
            hamsooni_zip::favplace::PREVIEW
        };
        let shown = if self.fav_more || items.len() <= preview {
            items.len()
        } else {
            preview
        };
        let hidden = items.len().saturating_sub(shown);

        // 짧은 화면(파일 목록이 좁아지는 높이)에서는 사용자가 직접 열기 전까지 두 묶음을 접어 둔다
        let (fav_open, pc_open) = places_open(&self.settings, ui.ctx());
        if self.local_group_header(ui, p, t!("⭐ 즐겨찾기"), fav_open) {
            self.settings.fav_open = !fav_open;
            self.settings.pc_open = pc_open;
            self.settings.places_open_set = true;
            changed = true;
        }
        if fav_open {
            // 내 PC 제목·드라이브 한두 줄·주소 줄·목록이 남게, 즐겨찾기는 이 높이 안에서만 스크롤
            let row = ui.spacing().interact_size.y + 2.0;
            let keep = row * 6.0 + 20.0;
            let need = row * (shown as f32).max(1.0) + 4.0;
            // 내 PC·주소 줄·파일 목록 자리를 남기고, 즐겨찾기는 그 안에서만 스크롤
            let cap = need.min((ui.available_height() - keep).max(row * 3.0));
            egui::ScrollArea::vertical().id_salt("hz-fav-list").max_height(cap).auto_shrink([false, true]).show(ui, |ui| {
                for i in 0..shown {
                    self.local_fav_row(ui, p, i, &items[i], go, &mut changed);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if hidden > 0 && !self.fav_more && ui.small_button(t!("더 보기 ({a0})", a0 = hidden)).clicked() {
                    self.fav_more = true;
                }
                if self.fav_more && items.len() > preview && ui.small_button(t!("접기")).clicked() {
                    self.fav_more = false;
                }
                let can_add = hamsooni_zip::favplace::user_count(&items) < hamsooni_zip::favplace::MAX_USER;
                let r = ui.add_enabled(can_add, egui::Button::new(t!("폴더 넣기")).small());
                if !can_add {
                    r.on_disabled_hover_text(hamsooni_zip::favplace::add_full_msg());
                } else if r.on_hover_text(t!("즐겨찾기에 폴더를 넣어요. 이름은 나중에 바꿀 수 있어요.")).clicked() {
                    add_folder = true;
                }
            });
        }

        if self.local_group_header(ui, p, t!("🖥 내 PC"), pc_open) {
            self.settings.pc_open = !pc_open;
            self.settings.fav_open = fav_open;
            self.settings.places_open_set = true;
            changed = true;
        }
        if pc_open {
            for (label, path) in localfs::drives() {
                let tip = path.display().to_string();
                let r = ui.add(egui::Button::new(format!("💾 {label}")).frame(false).truncate());
                let r = r.on_hover_text(widgets::path_rich(&tip));
                if r.clicked() {
                    *go = Some(Some(path));
                }
            }
        }

        if add_folder {
            if let Some(path) = super::nativedlg::FileDialog::new().set_title(t!("즐겨찾기에 넣을 폴더")).pick_folder() {
                let name = hamsooni_zip::favplace::default_name(&path);
                if hamsooni_zip::favplace::add(self.settings.fav_list_mut(), path, name).is_none() {
                    // 상한: 단추를 막아 두었으므로 여기에는 거의 안 옴
                } else {
                    changed = true;
                }
            }
        }
        if changed {
            self.save_settings();
        }
    }

    fn local_group_header(&self, ui: &mut egui::Ui, _p: &Palette, title: &str, open: bool) -> bool {
        let arrow = if open { "▼" } else { "▶" };
        let r = ui.add(egui::Button::new(RichText::new(format!("{arrow} {title}")).strong()).frame(false));
        r.clicked()
    }

    fn local_fav_row(&mut self, ui: &mut egui::Ui, _p: &Palette, i: usize, item: &hamsooni_zip::favplace::Item, go: &mut Option<Option<PathBuf>>, changed: &mut bool) {
        let name = item.display_name();
        let tip = item.tooltip_path();
        let icon = match item.place {
            Some(Place::Desktop) => "🖥",
            Some(Place::Documents) => "📄",
            Some(Place::Downloads) => "⬇",
            _ => "📁",
        };
        if self.fav_rename == Some(i) {
            let mut buf = self.fav_rename_buf.clone();
            let r = ui.add(egui::TextEdit::singleline(&mut buf).desired_width(ui.available_width()).hint_text(t!("이름")));
            self.fav_rename_buf = buf;
            if r.lost_focus() || ui.input(|inp| inp.key_pressed(egui::Key::Enter)) {
                if ui.input(|inp| inp.key_pressed(egui::Key::Escape)) {
                    self.fav_rename = None;
                } else {
                    hamsooni_zip::favplace::rename(self.settings.fav_list_mut(), i, self.fav_rename_buf.clone());
                    self.fav_rename = None;
                    *changed = true;
                }
            }
            return;
        }
        let r = ui.add(egui::Button::new(format!("{icon} {name}")).frame(false).truncate());
        let r = r.on_hover_text(widgets::path_rich(&tip));
        if r.clicked() {
            if let Some(d) = item.resolved_path() {
                *go = Some(Some(d));
            }
        }
        r.context_menu(|ui| {
            if ui.button(t!("이름 바꾸기")).clicked() {
                self.fav_rename = Some(i);
                self.fav_rename_buf = name.clone();
                ui.close();
            }
            if ui.add_enabled(i > 0, egui::Button::new(t!("위로"))).clicked() {
                hamsooni_zip::favplace::move_up(self.settings.fav_list_mut(), i);
                *changed = true;
                ui.close();
            }
            if ui.add_enabled(i + 1 < self.settings.fav_list().len(), egui::Button::new(t!("아래로"))).clicked() {
                hamsooni_zip::favplace::move_down(self.settings.fav_list_mut(), i);
                *changed = true;
                ui.close();
            }
            if ui.button(t!("빼기")).clicked() {
                hamsooni_zip::favplace::remove(self.settings.fav_list_mut(), i);
                if self.fav_rename == Some(i) {
                    self.fav_rename = None;
                }
                *changed = true;
                ui.close();
            }
        });
    }
}


/// 파일 목록이 좁아지는 짧은 화면 (높이 ≤ 450, 853×432·560×400 등)
pub(super) const PLACES_SHORT_H: f32 = 450.0;

/// 「즐겨찾기」·「내 PC」 묶음을 지금 열어 보일지 (즐겨찾기, 내 PC).
/// 사용자가 직접 열고 접은 적이 있으면 그대로, 아니면 짧은 화면에서는 둘 다 접어 파일 목록 자리를 남긴다
pub(super) fn places_open(s: &hamsooni_zip::settings::Settings, ctx: &egui::Context) -> (bool, bool) {
    if !s.places_open_set && ctx.content_rect().height() <= PLACES_SHORT_H {
        (false, false)
    } else {
        (s.fav_open, s.pc_open)
    }
}

#[cfg(test)]
mod accesskit_tests {
    use super::{local_row_speech, App};
    use crate::theme::Palette;
    use eframe::egui;
    use hamsooni_zip::localfs::LocalEntry;
    use hamsooni_zip::tempdir::TempRoot;
    use std::path::PathBuf;

    fn entry(name: &str, is_dir: bool, size: u64) -> LocalEntry {
        LocalEntry { name: name.into(), path: PathBuf::from(name), is_dir, size, modified: None, ext: String::new() }
    }

    #[test]
    fn local_row_speech_starts_with_the_file_name() {
        let f = local_row_speech(&entry("hello.txt", false, 12));
        assert!(f.starts_with("hello.txt"), "{f}");
        assert!(f.contains(&hamsooni_zip::model::human_size(12)), "{f}");
        let d = local_row_speech(&entry("문서", true, 0));
        assert!(d.starts_with("문서"), "{d}");
        assert!(d.contains("폴더") || d.contains("Folder") || d.contains("folder") || d.split(',').count() >= 2, "{d}");
    }

    /// 왼쪽 목록 줄의 AccessKit 이름에 파일 이름이 있어야 한다 (예전: Custom 줄 Name 이 비고, 이름은 옆 Text 에만 있었음)
    #[test]
    fn local_list_rows_have_accesskit_names() {
        let _g = crate::app::state_tests::env_lock();
        hamsooni_zip::i18n::set_lang("ko");
        let b = std::env::temp_dir().join(format!("hz-local-a11y-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let src = b.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("hello.txt"), b"hi").unwrap();
        std::fs::write(src.join("한글.txt"), "내용".as_bytes()).unwrap();
        std::fs::create_dir_all(src.join("sub")).unwrap();
        let cfg = b.join("cfg");
        std::fs::create_dir_all(&cfg).unwrap();
        std::env::set_var("HZ_CONFIG_DIR", &cfg);

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_ctx(&ctx, TempRoot::at(b.join("tmp")), crate::app::Startup::Paths(vec![PathBuf::from("x")]), 0);
        app.local_go(Some(src));
        let p = Palette::of(false);
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0)));
        let mut out = None;
        for _ in 0..3 {
            if let Some(mut o) = out.take() {
                let o: &mut egui::FullOutput = &mut o;
                o.textures_delta.clear();
            }
            let input = raw.clone();
            out = Some(ctx.run_ui(input, |ui| {
                ui.set_min_size(egui::vec2(800.0, 600.0));
                app.local_pane(ui, &p);
            }));
        }
        let _ = std::fs::remove_dir_all(&b);
        let mut out = out.expect("frame");
        out.textures_delta.clear();
        let u = out.platform_output.accesskit_update.take().expect("접근성 트리");
        let mut list_labels = Vec::new();
        let mut empty_list_items = 0usize;
        for (_, n) in &u.nodes {
            if n.role() != egui::accesskit::Role::ListItem {
                continue;
            }
            let label = n.label().or(n.value()).unwrap_or("");
            if label.is_empty() {
                empty_list_items += 1;
            } else {
                list_labels.push(label.to_string());
            }
        }
        assert!(empty_list_items == 0, "이름 없는 목록 항목 {empty_list_items}개, 있는 이름: {list_labels:?}");
        assert!(list_labels.iter().any(|s| s.contains("hello.txt")), "hello.txt 없음: {list_labels:?}");
        assert!(list_labels.iter().any(|s| s.contains("한글.txt")), "한글.txt 없음: {list_labels:?}");
        assert!(list_labels.iter().any(|s| s.contains("sub")), "sub 없음: {list_labels:?}");
    }

    const LANGS: &[&str] = &["ko", "en", "zh-Hans", "zh-Hant", "ja", "es", "de", "fr", "ru", "pt", "vi", "id"];

    fn list_item_labels(app: &mut App, ctx: &egui::Context, p: &Palette) -> (Vec<String>, usize) {
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0)));
        let mut out = None;
        for _ in 0..3 {
            if let Some(mut o) = out.take() {
                let o: &mut egui::FullOutput = &mut o;
                o.textures_delta.clear();
            }
            let input = raw.clone();
            out = Some(ctx.run_ui(input, |ui| {
                ui.set_min_size(egui::vec2(800.0, 600.0));
                app.local_pane(ui, p);
            }));
        }
        let mut out = out.expect("frame");
        out.textures_delta.clear();
        let u = out.platform_output.accesskit_update.take().expect("접근성 트리");
        let mut list_labels = Vec::new();
        let mut empty_list_items = 0usize;
        for (_, n) in &u.nodes {
            if n.role() != egui::accesskit::Role::ListItem {
                continue;
            }
            let label = n.label().or(n.value()).unwrap_or("");
            if label.is_empty() {
                empty_list_items += 1;
            } else {
                list_labels.push(label.to_string());
            }
        }
        (list_labels, empty_list_items)
    }

    /// 12개 언어에서 왼쪽 목록 줄 이름에 파일 이름이 있고, 폴더 줄은 그 언어의 '폴더' 말이 붙어야 한다
    #[test]
    fn local_list_rows_have_accesskit_names_in_all_12_languages() {
        let _g = crate::app::state_tests::env_lock();
        let b = std::env::temp_dir().join(format!("hz-local-a11y-langs-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let src = b.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("hello.txt"), b"hi").unwrap();
        std::fs::write(src.join("한글.txt"), "내용".as_bytes()).unwrap();
        std::fs::create_dir_all(src.join("sub")).unwrap();
        let cfg = b.join("cfg");
        std::fs::create_dir_all(&cfg).unwrap();
        std::env::set_var("HZ_CONFIG_DIR", &cfg);

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = App::with_ctx(&ctx, TempRoot::at(b.join("tmp")), crate::app::Startup::Paths(vec![PathBuf::from("x")]), 0);
        app.local_go(Some(src));
        let p = Palette::of(false);
        let mut folder_words = std::collections::BTreeSet::new();
        for lang in LANGS {
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            let folder_word = hamsooni_zip::i18n::tr("파일 폴더").to_string();
            assert!(!folder_word.is_empty(), "{lang} 폴더 말이 비어 있음");
            folder_words.insert(folder_word.clone());
            let (list_labels, empty_list_items) = list_item_labels(&mut app, &ctx, &p);
            assert!(empty_list_items == 0, "{lang}: 이름 없는 목록 항목 {empty_list_items}개, 있는 이름: {list_labels:?}");
            assert!(list_labels.iter().any(|s| s.contains("hello.txt")), "{lang}: hello.txt 없음: {list_labels:?}");
            assert!(list_labels.iter().any(|s| s.contains("한글.txt")), "{lang}: 한글.txt 없음: {list_labels:?}");
            assert!(
                list_labels.iter().any(|s| s.contains("sub") && s.contains(&folder_word)),
                "{lang}: sub 줄에 폴더 말({folder_word}) 없음: {list_labels:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&b);
        assert!(folder_words.len() >= 2, "언어가 바뀌어도 폴더 말이 같음: {folder_words:?}");
        hamsooni_zip::i18n::set_lang("ko");
        assert!(folder_words.iter().any(|w| w == "파일 폴더"), "한국어 '파일 폴더' 없음: {folder_words:?}");
    }
}
