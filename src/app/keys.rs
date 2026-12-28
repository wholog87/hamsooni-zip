//! 키보드만으로 쓰기. 창(대화상자)이 떠 있거나 글 입력 칸에 커서가 있을 때는 아무것도 하지 않는다.
//! - Ctrl+O 열기 · Ctrl+E 풀기 · Ctrl+F 이름 검색 · F1 도움말 · F5 다시 읽기 · Delete 고른 항목 지우기(확인) · Esc 고른 것 풀기 · Space 미리 보기 창
//! - 목록: ↑↓ Home End PageUp PageDown 로 고르기(Shift 로 넓히기) · Enter 폴더 들어가기/파일 열어 보기 · Backspace·Alt+↑ 위 폴더 · Ctrl+A 모두 고르기
//! - 메뉴(menubar.rs): Alt+F/E/V/T/H 또는 F10 으로 열고 ←→ 로 옆 메뉴, ↑↓·Enter 로 고르기
//! - 창: Tab 으로 단추 사이 이동, Enter/Space 누르기, Esc 닫기(widgets::Dialog). 본 창에서 단추에 가 있을 때 Esc 는 목록으로 돌아오기
use super::*;
use egui::{Key, Modifiers};

/// 한 화면(PageUp/PageDown)에 넘길 줄 수
const PAGE: usize = 15;

impl App {
    pub(super) fn keyboard(&mut self, ctx: &egui::Context) {
        if widgets::any_window_open(ctx) || ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) {
            return;
        }
        let busy = self.job.is_some();
        let take = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if take(Key::F1, Modifiers::NONE) {
            self.open_help(None);
            return;
        }
        if !busy && take(Key::O, Modifiers::COMMAND) {
            if let Some(f) = super::nativedlg::FileDialog::new().set_title(t!("압축 파일 열기")).add_filter(t!("모든 압축 파일"), ALL_EXTS).add_filter(t!("모든 파일"), &["*"]).pick_file() {
                self.open_path(ctx, f);
            }
            return;
        }
        if self.undo.is_some() && take(Key::Z, Modifiers::COMMAND) {
            self.undo_now(ctx);
            return;
        }
        if self.listing.is_none() {
            return;
        }
        // +F: 이름 검색 칸으로
        if take(Key::F, Modifiers::COMMAND) {
            self.focus_search = true;
            return;
        }
        if !busy && take(Key::E, Modifiers::COMMAND) {
            self.extract_here(ctx, None);
            return;
        }
        // F5: 다시 읽기 (밖에서 바뀌었을 때)
        if !busy && take(Key::F5, Modifiers::NONE) {
            if let Some(l) = self.listing.clone() {
                self.open_path_with(ctx, l.path.clone(), self.session_pw.clone().or(l.password.clone()));
            }
            return;
        }
        // 단추에 Tab 으로 가 있는 동안은 Enter·화살표를 단추에 맡긴다. Esc 로 단추에서 빠져나와 목록으로
        if let Some(f) = ctx.memory(|m| m.focused()) {
            if take(Key::Escape, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(f));
            }
            return;
        }
        let n = self.rows.len();
        // Delete: 고른 항목 지우기 (확인 창을 거침)
        if take(Key::Delete, Modifiers::NONE) {
            if !busy && !self.sel.is_empty() && self.modify_block_reason().is_none() {
                self.confirm_del = Some(self.sel.iter().cloned().collect());
            }
            return;
        }
        // F2: 고른 항목 하나 이름 바꾸기
        if take(Key::F2, Modifiers::NONE) {
            if !busy && self.sel.len() == 1 && self.modify_block_reason().is_none() {
                self.rename_begin();
            }
            return;
        }
        // Esc: 고른 것 풀기 (창이 없을 때)
        if take(Key::Escape, Modifiers::NONE) {
            self.sel.clear();
            self.sel_anchor = None;
            return;
        }
        if take(Key::A, Modifiers::COMMAND) {
            self.sel = self.rows.iter().map(|r| r.full_path.clone()).collect();
            return;
        }
        if take(Key::Backspace, Modifiers::NONE) || take(Key::ArrowUp, Modifiers::ALT) {
            if !self.cwd.is_empty() && self.query.trim().is_empty() {
                let up = parent_of(&self.cwd).to_string();
                self.go_to(&up);
                self.key_focus_row(0, false);
            }
            return;
        }
        if n == 0 {
            return;
        }
        let cur = self.sel_anchor.filter(|&i| i < n);
        // Shift 는 그 키 눌림에 붙은 값으로 본다 (빠르게 눌렀다 떼면 화면 한 번 사이에 Shift 가 이미 떨어져 있을 수 있음)
        let nav_keys = [Key::ArrowDown, Key::ArrowUp, Key::Home, Key::End, Key::PageDown, Key::PageUp];
        let shift = ctx.input(|i| {
            i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if nav_keys.contains(key) && modifiers.shift))
        });
        let mut target: Option<usize> = None;
        for (k, f) in [
            (Key::ArrowDown, &(|c: Option<usize>| c.map_or(0, |c| (c + 1).min(n - 1))) as &dyn Fn(Option<usize>) -> usize),
            (Key::ArrowUp, &|c: Option<usize>| c.map_or(0, |c| c.saturating_sub(1))),
            (Key::Home, &|_| 0),
            (Key::End, &|_| n - 1),
            (Key::PageDown, &|c: Option<usize>| c.map_or(0, |c| (c + PAGE).min(n - 1))),
            (Key::PageUp, &|c: Option<usize>| c.map_or(0, |c| c.saturating_sub(PAGE))),
        ] {
            if take(k, Modifiers::NONE) || take(k, Modifiers::SHIFT) {
                target = Some(f(cur));
            }
        }
        if let Some(t) = target {
            self.key_focus_row(t, shift);
            return;
        }
        if take(Key::Space, Modifiers::NONE) {
            self.toggle_pane();
            return;
        }
        if take(Key::Enter, Modifiers::NONE) {
            if let Some(r) = cur.and_then(|i| self.rows.get(i)).cloned() {
                if r.is_dir {
                    self.go_to(&r.full_path);
                    self.key_focus_row(0, false);
                } else if !busy {
                    self.preview(ctx, r.full_path.clone());
                }
            }
        }
    }

    /// 키보드로 줄 고르기: Shift 면 기준 줄부터 넓힘(기준은 그대로), 아니면 그 줄 하나만. 화면 밖이면 그 줄까지 굴림
    fn key_focus_row(&mut self, idx: usize, shift: bool) {
        if self.rows_dirty {
            self.rebuild_rows();
        }
        if idx >= self.rows.len() {
            return;
        }
        let keys: Vec<String> = self.rows.iter().map(|r| r.full_path.clone()).collect();
        if shift {
            let anchor = self.key_anchor.or(self.sel_anchor).unwrap_or(idx);
            let mut a = Some(anchor);
            apply_click(&mut self.sel, &mut a, &keys, idx, false, true);
            self.key_anchor = Some(anchor);
        } else {
            apply_click(&mut self.sel, &mut self.sel_anchor, &keys, idx, false, false);
            self.key_anchor = None;
        }
        self.sel_anchor = Some(idx);
        self.scroll_to_row = Some(idx);
    }
}
