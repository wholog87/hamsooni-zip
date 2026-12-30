//! 첫 실행 안내(N), 테마(O), 설정·암호 두 번 확인(Q), 도움말, 진단 미리 보기(P).
use super::*;
use hamsooni_zip::settings::{Brightness, ThemeColor, LANGS};

/// 첫 실행 창의 확장자 묶음: (이름, 확장자들)
pub(super) const ASSOC_GROUPS: &[(&str, &[&str])] = &[
    ("ZIP", &["zip"]),
    ("7Z", &["7z"]),
    ("RAR", &["rar"]),
    ("TAR · GZ · XZ · ZST", &["tar", "tgz", "gz", "bz2", "tbz2", "xz", "txz", "zst", "tzst"]),
    ("ISO", &["iso"]),
];

pub(super) struct FirstRun {
    pub(super) step: u8,
    pub(super) assoc: Vec<bool>,
    pub(super) imported: Option<usize>,
    /// 「쉬운 모드 / 일반 모드 / 상세 모드」를 물을지 — 설정 파일이 아직 없는 진짜 첫 실행만 (시험하던 설치는 일반 모드 그대로)
    pub(super) ask_mode: bool,
    /// 시안(첫 실행 모드 따로 한 단계): 모드를 물을 때 언어(0단계) 다음에 모드 고르기를 따로 한 쪽으로 보여 주는 중인지.
    /// fr.step 번호(0 언어·1 테마·2 파일 연결·3 이용 조건)는 그대로 두고 0단계 안의 둘째 쪽으로 다룬다
    pub(super) mode_page: bool,
}

impl FirstRun {
    pub(super) fn new() -> Self {
        FirstRun { step: 0, assoc: vec![false; ASSOC_GROUPS.len()], imported: None, ask_mode: !hamsooni_zip::settings::Settings::path().exists(), mode_page: false }
    }
}

const STEPS: [&str; 4] = ["언어", "테마", "파일 연결", "이용 조건"];
/// 모드를 물을 때(설정 파일이 없는 진짜 첫 실행) 보이는 단계: 모드 고르기를 따로 한 단계로
const STEPS_WITH_MODE: [&str; 5] = ["언어", "모드", "테마", "파일 연결", "이용 조건"];

/// 짧은 단계 줄: 「2/5 모드」
pub(super) fn step_row_short(shown: usize, names: &[String]) -> String {
    format!("{}/{} {}", shown + 1, names.len(), names.get(shown).map(String::as_str).unwrap_or(""))
}

/// 단계 이름들을 「›」로 이어 한 줄에 다 넣을 수 있는지 (굵은 본문 글꼴, 지금 칸 폭 기준)
pub(super) fn step_row_fits(ui: &egui::Ui, names: &[String]) -> bool {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let gap = ui.spacing().item_spacing.x;
    let (words, sep) = ui.fonts_mut(|f| {
        let w: f32 = names.iter().map(|n| f.layout_no_wrap(n.clone(), font.clone(), egui::Color32::WHITE).size().x).sum();
        (w, f.layout_no_wrap("›".into(), font.clone(), egui::Color32::WHITE).size().x)
    });
    let n = names.len() as f32;
    // 굵게 그리면 조금 넓어져 여유 4%
    let total = words * 1.04 + sep * (n - 1.0).max(0.0) + gap * (2.0 * n - 2.0).max(0.0);
    total <= ui.available_width()
}

impl FirstRun {
    /// 단계 줄에 보일 이름들
    pub(super) fn steps(&self) -> &'static [&'static str] {
        if self.ask_mode { &STEPS_WITH_MODE } else { &STEPS }
    }
    /// 단계 줄에서 지금 단계 자리 (0부터)
    pub(super) fn shown_index(&self) -> usize {
        let i = self.step as usize;
        if self.ask_mode && (i > 0 || self.mode_page) { i + 1 } else { i }
    }
    /// 「다음」: 모드를 물을 때 언어 쪽 다음은 모드 쪽
    pub(super) fn go_next(&mut self) {
        if self.ask_mode && self.step == 0 && !self.mode_page {
            self.mode_page = true;
        } else {
            self.step += 1;
            self.mode_page = false;
        }
    }
    /// 「이전」: 테마 앞은 (모드를 물을 때) 모드 쪽, 모드 쪽 앞은 언어 쪽
    pub(super) fn go_back(&mut self) {
        if self.step == 0 {
            self.mode_page = false;
        } else {
            self.step -= 1;
            self.mode_page = self.ask_mode && self.step == 0;
        }
    }
}

pub(super) fn dark_for(b: Brightness, system_dark: bool) -> bool {
    match b {
        Brightness::System => system_dark,
        Brightness::Light => false,
        Brightness::Dark => true,
    }
}

/// 짧은 화면(높이 ≤ 410)에서 쓰는 작은 테마 카드 높이. 색 띠와 이름을 한 줄에 둔다 (B안, 사용자 승인)
pub(super) const SWATCH_COMPACT_H: f32 = 32.0;

/// 짧은 화면인지 (설정 창 테마 카드를 작게 그림). 560×400 같은 최소 창에서 큰 카드(58점)는 본문 칸 아래에 걸려 테두리가 잘렸음
pub(super) fn swatch_compact(ctx: &egui::Context) -> bool {
    ctx.content_rect().height() <= 410.0
}

fn swatch(ui: &mut egui::Ui, t: ThemeColor, dark: bool, selected: bool) -> egui::Response {
    let p = Palette::of_theme(t, dark);
    let name = hamsooni_zip::i18n::tr(t.label());
    let compact = swatch_compact(ui.ctx());
    let font = egui::FontId::proportional(12.0);
    let (rect, resp) = if compact {
        let name_w = ui.fonts_mut(|f| f.layout_no_wrap(name.to_string(), font.clone(), p.text).size().x);
        ui.allocate_exact_size(egui::vec2((name_w + 40.0).max(86.0), SWATCH_COMPACT_H), Sense::click())
    } else {
        ui.allocate_exact_size(egui::vec2(86.0, 58.0), Sense::click())
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), p.bg);
    if compact {
        // 작은 카드: 왼쪽에 색 띠(강조색), 오른쪽에 이름 한 줄
        let pill = egui::Rect::from_center_size(egui::pos2(rect.min.x + 18.0, rect.center().y), egui::vec2(16.0, 10.0));
        painter.rect_filled(pill, CornerRadius::same(5), p.accent);
        painter.text(egui::pos2(rect.min.x + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, name, font, p.text);
    } else {
        let card = egui::Rect::from_min_max(rect.min + egui::vec2(8.0, 8.0), egui::pos2(rect.max.x - 8.0, rect.min.y + 30.0));
        painter.rect_filled(card, CornerRadius::same(6), p.card);
        let pill = egui::Rect::from_min_size(card.min + egui::vec2(6.0, 6.0), egui::vec2(32.0, 10.0));
        painter.rect_filled(pill, CornerRadius::same(5), p.accent);
        painter.text(egui::pos2(rect.center().x, rect.max.y - 13.0), egui::Align2::CENTER_CENTER, name, font, p.text);
    }
    let cur = Palette::get(ui);
    let stroke = if selected { Stroke::new(2.5, cur.accent) } else if resp.hovered() { Stroke::new(1.5, cur.accent) } else { Stroke::new(1.0, cur.border) };
    painter.rect_stroke(rect, CornerRadius::same(10), stroke, egui::StrokeKind::Inside);
    // 색 견본은 글자를 직접 그리므로, 화면 읽기에 색 이름과 선택 상태를 따로 단다. 보이는 모양은 그대로.
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, name));
    resp
}

/// 설명 창을 거쳐 끌 「지우기 막기」 줄
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DelAllow {
    Net,
    Usb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(super) enum SettingsPage {
    #[default]
    Theme,
    Password,
    Extract,
    Compress,
    Save,
    Schedule,
    Language,
    Tone,
    Tidy,
    Install,
    Lock,
    Manage,
}

impl SettingsPage {
    const ALL: [SettingsPage; 12] = [
        SettingsPage::Theme,
        SettingsPage::Password,
        SettingsPage::Extract,
        SettingsPage::Compress,
        SettingsPage::Save,
        SettingsPage::Schedule,
        SettingsPage::Language,
        SettingsPage::Tone,
        SettingsPage::Tidy,
        SettingsPage::Install,
        SettingsPage::Lock,
        SettingsPage::Manage,
    ];

    fn next(self) -> Self {
        let i = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    fn prev(self) -> Self {
        let i = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

impl App {
    pub(super) fn save_settings(&mut self) {
        if self.setmove.no_save {
            return; // 모두 지운 뒤에는 이번 실행 동안 다시 만들지 않음
        }
        let _ = self.settings.save(); // 실패해도 작업은 계속 (다음 실행에 다시 물을 뿐)
        hamsooni_zip::expert::apply(self.settings.mode, self.settings.expert_tune);
        hamsooni_zip::lock::reseal_disk(); // 설정 잠금 도장 (잠금이 없으면 아무것도 안 함)
    }

    pub(super) fn apply_imported(&mut self, ctx: &egui::Context, s: hamsooni_zip::settings::Settings) {
        self.settings = s;
        theme::set_font_size(self.settings.font_size);
        hamsooni_zip::limits::set_keep_mac_files(self.settings.keep_mac_files);
        hamsooni_zip::expert::apply(self.settings.mode, self.settings.expert_tune);
        hamsooni_zip::tone::set_cute(self.settings.cute_tone);
        hamsooni_zip::zippar::set_user_threads(self.settings.threads_in_use() as usize);
        self.method = self.settings.zip_method_in_use();
        let lang = hamsooni_zip::settings::effective_lang(&self.settings.lang);
        hamsooni_zip::i18n::set_lang(&lang);
        theme::install_fonts_for(ctx, &lang);
        self.apply_theme(ctx);
        self.save_settings();
    }

    /// 테마 색·밝기를 바꾼 뒤 화면에 반영
    pub(super) fn apply_theme(&mut self, ctx: &egui::Context) {
        theme::set_color(self.settings.theme);
        self.dark = dark_for(self.settings.brightness, self.sys_dark);
        theme::apply(ctx, self.dark);
    }

    /// plan2: 첫 실행에서 한 번 고르는 말투 (귀여운 말이 미리 골라져 있고, 건너뛰거나 닫아도 귀여운 말 그대로). 설정과 같은 토글.
    fn tone_picker(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.label(RichText::new(t!("말투")).strong());
        // 첫 실행 창은 좁고 모서리가 둥글어, 줄 너비를 조금 줄여 스위치가 잘리지 않게 함
        ui.scope(|ui| {
            let inset = (ui.available_width() - 12.0).max(80.0);
            ui.set_max_width(inset);
            if widgets::on_off_row(ui, &mut self.settings.cute_tone, t!("햄순이 말투")).on_hover_text(t!("켜면 기다릴 때나 다 끝났을 때 햄순이 말투로 보여 줘요. 경고·확인·오류는 평범한 말이에요")).changed() {
                hamsooni_zip::tone::set_cute(self.settings.cute_tone);
            }
        });
        let ex = if self.settings.cute_tone { hamsooni_zip::tone::cute_text(&hamsooni_zip::tone::Moment::TidySearching) } else { hamsooni_zip::tone::plain(&hamsooni_zip::tone::Moment::TidySearching) };
        ui.add(egui::Label::new(RichText::new(t!("예: {a0}", a0 = ex)).color(p.subtext)).wrap());
    }

    fn theme_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            for t in ThemeColor::ALL {
                let r = swatch(ui, t, self.dark, self.settings.theme == t);
                self.idea_theme_color(&r, t);
                if r.clicked() && self.settings.theme != t {
                    self.settings.theme = t;
                    self.apply_theme(ctx);
                    diag::record("theme_color", &[("color", Field::Tag(t.key()))]);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (b, label) in [(Brightness::System, t!("윈도우 설정 따라")), (Brightness::Light, t!("밝게")), (Brightness::Dark, t!("어둡게"))] {
                let r = ui.selectable_label(self.settings.brightness == b, label);
                self.idea_brightness(&r, b);
                if r.clicked() && self.settings.brightness != b {
                    self.settings.brightness = b;
                    self.apply_theme(ctx);
                }
            }
        });
    }

    /// 언어: 펼침 목록 (언어가 늘어도 창 크기는 그대로). 맨 위 「시스템 언어 (기본)」
    /// 목록은 단추 아래(자리 없으면 위)에만 열고, 화면 왼쪽으로 나가지 않게 함. 아래가 더 있으면 스크롤 막대가 보여요.
    fn lang_picker(&mut self, ui: &mut egui::Ui, _p: &Palette) {
        use hamsooni_zip::settings::{detect_lang, lang_label, LANG_SYSTEM};
        let sys = detect_lang();
        let sys_text = t!("시스템 언어 (기본) · {a0}", a0 = lang_label(&sys));
        let cur = if self.settings.lang == LANG_SYSTEM { sys_text.clone() } else { lang_label(&self.settings.lang).to_string() };
        let before = self.settings.lang.clone();
        let width = ui.available_width().clamp(200.0, 300.0);
        let btn_h = ui.spacing().interact_size.y;
        let button = ui.add_sized(egui::vec2(width, btn_h), egui::Button::new(&cur));
        let popup_id = button.id.with("popup");
        if self.lang_combo_open > 0 {
            // 화면 시험용: 다음 프레임부터 펼친 채로 (창의 첫 크기 재기 프레임 때문에 몇 번 반복)
            self.lang_combo_open -= 1;
            egui::Popup::open_id(ui.ctx(), popup_id);
        }
        let screen = ui.ctx().content_rect();
        // 자리는 대화상자가 아니라 앱 창을 기준으로 잰다
        let win = ui.ctx().memory(|m| m.area_rect(ui.layer_id().id)).unwrap_or(screen);
        let limit = win.intersect(screen);
        let margin = 12.0;
        let chrome = 32.0;
        let below = (screen.bottom() - button.rect.bottom() - margin).max(0.0);
        let above = (button.rect.top() - screen.top() - margin).max(0.0);
        // 아래를 먼저. 아래에 서너 줄도 안 들어가고 위가 더 넓을 때만 위로 연다.
        let open_above = below < 110.0 && above > below + 8.0;
        let avail = if open_above { above } else { below };
        // 테두리·그림자를 빼 둬야 마지막 크기가 자리를 넘기지 않음 (넘기면 위로 밀림·마지막 줄이 잘림)
        // 자리가 부족하면 80점으로 부풀리지 않음
        let max_h = {
            let fit = (avail - chrome).min(screen.height() * 0.72);
            if fit >= 80.0 { fit.min(360.0) } else { fit.max(24.0) }
        };
        // 보이는 높이를 줄 높이에 맞춰 마지막 줄이 반만 보이지 않게 한다
        let row_h = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let max_h = if row_h > 1.0 && max_h >= row_h * 2.0 {
            (max_h / row_h).floor() * row_h
        } else {
            max_h
        };
        let align = if open_above { egui::RectAlign::TOP_START } else { egui::RectAlign::BOTTOM_START };
        // 목록 너비는 단추 너비가 아니라 가장 긴 줄에 맞춤 (화면·창 안으로 제한)
        let body_font = egui::TextStyle::Body.resolve(ui.style());
        let measure = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), body_font.clone(), egui::Color32::WHITE).size().x);
        let mut longest = measure(&sys_text);
        for (_, name, ready) in LANGS {
            let label = if *ready { name.to_string() } else { t!("{name} (준비 중)", name = name) };
            longest = longest.max(measure(&label));
        }
        let bar_pad = 8.0 + 16.0 + 16.0;
        let room_right = (limit.right() - button.rect.left() - 8.0).max(160.0);
        let cap_w = room_right.min(screen.width() - 16.0).min(limit.width() - 16.0);
        let popup_w = (longest + bar_pad).max(button.rect.width()).max(220.0).min(cap_w.max(160.0));
        egui::Popup::from_toggle_button_response(&button)
            .id(popup_id)
            .align(align)
            .align_alternatives(&[egui::RectAlign::BOTTOM_START, egui::RectAlign::TOP_START])
            .gap(2.0)
            .width(popup_w)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
            .show(|ui| {
                ui.set_min_width(popup_w);
                ui.set_max_width(popup_w);
                ui.allocate_exact_size(egui::vec2(popup_w, 0.0), egui::Sense::hover());
                let mut scroll = egui::style::ScrollStyle::solid();
                scroll.foreground_color = true;
                scroll.bar_width = 8.0;
                ui.style_mut().spacing.scroll = scroll;
                // 너비를 긴 줄에 맞췄으면 줄여 쓰지 않음. 화면 한도에 걸린 때만 줄바꿈
                ui.style_mut().wrap_mode = Some(if longest + bar_pad > popup_w + 1.0 {
                    egui::TextWrapMode::Wrap
                } else {
                    egui::TextWrapMode::Extend
                });
                let bar = ui.spacing().scroll.allocated_width();
                let inner_w = (popup_w - bar - 8.0).max(160.0);
                // 「시스템 언어」와 구분선은 스크롤 밖에 고정하고, 스크롤 칸에는 언어 줄만 둔다.
                // 칸 높이는 줄 높이 배수로 어림하지 않고, 실제로 그려진 줄 사각형이 칸 안에
                // 완전히 들거나 완전히 빠지도록 맞춘다.
                ui.selectable_value(&mut self.settings.lang, LANG_SYSTEM.to_string(), sys_text);
                ui.separator();
                let head_h = ui.min_rect().height();
                let scroll_cap = (max_h - head_h).max(ui.spacing().interact_size.y);
                let view_id = popup_id.with("lang-scroll-view");
                let sig = (ui.ctx().pixels_per_point(), scroll_cap, ui.ctx().content_rect().size());
                let stored: Option<(f32, f32, egui::Vec2, f32)> = ui.ctx().data(|d| d.get_temp(view_id));
                let view_h = match stored {
                    Some((ppp, cap, size, vh)) if (ppp - sig.0).abs() < 0.01 && (cap - sig.1).abs() < 0.5 && (size - sig.2).abs().max_elem() < 0.5 => vh.min(scroll_cap),
                    _ => scroll_cap,
                };
                let outer_clip = ui.clip_rect();
                let mut rows: Vec<egui::Rect> = Vec::new();
                let out = egui::ScrollArea::vertical()
                    .id_salt("hz-lang-rows")
                    .max_height(view_h)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        ui.set_min_width(inner_w);
                        ui.set_width(inner_w);
                        for (code, name, ready) in LANGS {
                            let label = if *ready { name.to_string() } else { t!("{name} (준비 중)", name = name) };
                            let resp = ui.add_enabled_ui(*ready, |ui| {
                                ui.selectable_value(&mut self.settings.lang, code.to_string(), label)
                            });
                            rows.push(resp.inner.rect);
                        }
                    });
                let ppp = ui.ctx().pixels_per_point().max(0.5);
                let eps = 0.6 / ppp;
                let vp = out.inner_rect.intersect(outer_clip).intersect(ui.ctx().content_rect());
                let mut next_h = view_h;
                let mut cut_bottom = None;
                for r in &rows {
                    if r.top() < vp.bottom() - eps && r.bottom() > vp.bottom() + eps {
                        cut_bottom = Some(cut_bottom.map_or(r.top(), |t: f32| t.min(r.top())));
                    }
                }
                if let Some(t) = cut_bottom {
                    let shrink = (vp.bottom() - t).max(0.0);
                    next_h = (view_h - shrink).max(rows.first().map(|r| r.height()).unwrap_or(24.0));
                }
                let mut st = out.state;
                let mut snapped = false;
                if st.offset.y > eps {
                    let mut cut_top = None;
                    for r in &rows {
                        if r.top() < vp.top() - eps && r.bottom() > vp.top() + eps {
                            cut_top = Some(r.bottom());
                        }
                    }
                    if let Some(b) = cut_top {
                        st.offset.y += (b - vp.top()).max(0.0);
                        snapped = true;
                    }
                }
                if snapped {
                    st.store(ui.ctx(), out.id);
                }
                let changed = (next_h - view_h).abs() > eps || snapped;
                ui.ctx().data_mut(|d| d.insert_temp(view_id, (sig.0, sig.1, sig.2, next_h)));
                if changed {
                    ui.ctx().request_discard("language rows partial");
                }
            });
        if self.settings.lang != before {
            // 바로 바꾼다 (다시 시작할 필요 없음)
            let lang = hamsooni_zip::settings::effective_lang(&self.settings.lang);
            hamsooni_zip::i18n::set_lang(&lang);
            theme::install_fonts_for(ui.ctx(), &lang);
        }
    }

    // ---------------------------------------------------------------- 첫 실행 안내 (N)

    pub(super) fn first_run_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut fr) = self.first_run.take() else { return };
        let mut finish = false;
        let mut next = false;
        let mut back = false;
        let mut skip = false;
        let step = fr.step;
        let steps = fr.steps();
        let shown = fr.shown_index();
        let title = t!("햄순이zip 시작하기 ({a0}/{a1})", a0 = shown + 1, a1 = steps.len());
        let dlg = widgets::dialog(ctx, title, 520.0);
        let (esc, enter) = (dlg.esc_pressed(), dlg.enter_pressed());
        dlg.show(ctx, |ui| widgets::dialog_fit_footer(ui, |ui| {
            // 단계 줄이 한 줄에 다 들어가면 「언어 › 모드 › …」, 안 들어가면(작은 화면·긴 언어) 「2/5 모드」처럼 짧게
            let names: Vec<String> = steps.iter().map(|s| hamsooni_zip::i18n::tr(s).to_string()).collect();
            if step_row_fits(ui, &names) {
                ui.horizontal(|ui| {
                    for (i, s) in names.iter().enumerate() {
                        let on = i == shown;
                        ui.add(egui::Label::new(RichText::new(s).color(if on { p.accent } else { p.subtext }).strong()).extend());
                        if i + 1 < names.len() {
                            ui.label(RichText::new("›").color(p.subtext));
                        }
                    }
                });
            } else {
                ui.add(egui::Label::new(RichText::new(step_row_short(shown, &names)).color(p.accent).strong()).extend());
            }
            ui.add_space(6.0);
            match fr.step {
                // 시안: 모드 고르기는 언어 다음 따로 한 단계 (작은 화면에서 언어와 모드 카드를 한 쪽에 몰지 않음)
                0 if fr.mode_page => self.first_mode_pick(ui, p),
                0 => {
                    ui.label(RichText::new(t!("언어")).strong());
                    self.lang_picker(ui, p);
                }
                1 => {
                    ui.label(RichText::new(t!("테마")).strong());
                    self.theme_picker(ui, ctx);
                    ui.add_space(4.0);
                    self.tone_picker(ui, p);
                    ui.add_space(4.0);
                    self.toolbar_style_picker(ui, p);
                }
                2 => self.first_run_assoc_step(ui, p, &mut fr),
                _ => {
                    ui.label(RichText::new(t!("이용 조건 요약")).strong());
                    ui.label(t!("무료로 쓰고 나눌 수 있어요. 광고·네트워크·백그라운드 프로그램이 없어요."));
                    ui.label(t!("7-Zip 엔진(LGPL) 등 오픈소스를 함께 써요."));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(t!("이용 조건 전문")).clicked() {
                            self.terms_open = true;
                        }
                        if ui.button(t!("오픈소스 고지")).clicked() {
                            self.license_open = true;
                        }
                    });
                }
            }
        }, |ui| {
            // 「이전」은 왼쪽, 「다음」·「확인」은 오른쪽. 건너뛰기는 다음 왼쪽에
            let last = shown + 1 == steps.len();
            ui.horizontal(|ui| {
                if shown > 0 && ui.button(t!("이전")).clicked() {
                    back = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(widgets::primary_button(if last { t!("확인") } else { t!("다음") })).clicked() {
                        if last { finish = true } else { next = true }
                    }
                    if !last && ui.button(t!("모두 건너뛰기")).clicked() {
                        skip = true;
                        finish = true;
                    }
                    if !last && ui.button(t!("건너뛰기")).clicked() {
                        next = true;
                        skip = step == 2;
                    }
                });
            });
        }));
        // Esc = 모두 건너뛰기, Enter = 다음(마지막은 확인)
        if esc {
            skip = true;
            finish = true;
        } else if enter {
            if shown + 1 == steps.len() { finish = true } else { next = true }
        }
        if skip {
            // 건너뛰면 파일 연결은 하나도 바꾸지 않음
            fr.assoc.iter_mut().for_each(|a| *a = false);
        }
        if back {
            fr.go_back();
        }
        if next {
            // 모드 쪽을 넘기면 고른 모드를 바로 저장
            if fr.ask_mode && fr.mode_page {
                self.save_settings();
            }
            fr.go_next();
        }
        if finish {
            self.settings.first_run_done = true;
            self.newhome_first_run_done();
            self.save_settings();
            let exts: Vec<&str> = ASSOC_GROUPS.iter().zip(&fr.assoc).filter(|(_, on)| **on).flat_map(|((_, e), _)| e.iter().copied()).collect();
            diag::record("first_run_done", &[("assoc_groups", Field::Num(fr.assoc.iter().filter(|a| **a).count() as u64))]);
            self.first_run_assoc_finish(&exts);
        } else {
            self.first_run = Some(fr);
        }
    }

    /// 첫 실행 모드 카드. 설정·보기 메뉴와 같은 이름 세 개, 위에 햄스터 그림. 모드 이름만 굵게
    fn first_mode_pick(&mut self, ui: &mut egui::Ui, p: &Palette) {
        use hamsooni_zip::settings::UiMode;
        let choices = [
            (UiMode::Easy, t!("쉬운 모드"), t!("큰 [압축하기]·[풀기] 단추만 보여요"), widgets::ModeKind::Easy),
            (UiMode::Normal, t!("일반 모드"), t!("압축 파일 속 목록과 모든 기능이 보여요"), widgets::ModeKind::Normal),
            (UiMode::Expert, t!("상세 모드"), t!("상세 설정이 더 보여요"), widgets::ModeKind::Expert),
        ];
        let screen_h = ui.ctx().content_rect().height();
        // 432·400 같은 짧은 화면에서는 안내 한 줄을 숨겨 카드 자리를 남긴다
        let short = screen_h <= 440.0;
        let gap = if short { 8.0 } else { 12.0 };
        let pad = if short { 8.0 } else { 12.0 };
        let avail = ui.available_width();
        let min_card = 140.0;
        let cols = if avail >= min_card * 3.0 + gap * 2.0 {
            3
        } else if avail >= min_card * 2.0 + gap {
            2
        } else {
            1
        };
        let w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).max(80.0);
        let wrap_w = (w - pad * 2.0).max(40.0);
        let font = egui::TextStyle::Body.resolve(ui.style());
        let line_gap = ui.spacing().item_spacing.y;
        let mut text_h: f32 = 0.0;
        for &(_, head, sub, _) in &choices {
            let a = ui.painter().layout(head.to_string(), font.clone(), p.text, wrap_w);
            let b = ui.painter().layout(sub.to_string(), font.clone(), p.text, wrap_w);
            text_h = text_h.max(a.size().y + b.size().y + line_gap);
        }
        let rows = choices.len().div_ceil(cols);
        // 짧은 화면에서는 그림을 먼저 줄이거나 숨겨, 글자가 잘리지 않게 한다
        // 창 안 남은 높이(available_height)는 내용에 맞춰져 그림이 항상 0이 되므로, 화면 높이로 자리를 계산한다
        let hint_h = if short { 0.0 } else { 22.0 };
        let above = 190.0; // 제목 줄·단계·언어·「어떻게 쓸까요?」
        let footer = 118.0; // 구분선·바닥 단추·아래 여백
        let for_cards = (screen_h - above - footer - hint_h).max(64.0);
        let row_budget = ((for_cards - gap * (rows as f32 - 1.0)).max(0.0) / rows as f32).max(0.0);
        let pic_gap = 4.0;
        // 첫 프레임에서 글자 높이가 0이면 그림이 커져 창이 줄어들 수 있어, 제목+설명 최소 높이를 쓴다
        let text_for_pic = text_h.max(56.0);
        let pic_cap = (row_budget - pad * 2.0 - text_for_pic - pic_gap)
            .min(wrap_w)
            .min(80.0);
        // 432·400처럼 높이가 빠듯한 화면에서는 그림을 숨겨, 이름과 설명이 잘리지 않게 한다
        let pic = if short || pic_cap < 28.0 { 0.0 } else { pic_cap.floor() };
        let pic_block = if pic > 0.0 { pic + pic_gap } else { 0.0 };
        let h = (text_h + pad * 2.0 + pic_block).max(64.0);
        // 질문 줄 「어떻게 쓸까요?」는 카드가 다 들어가는 높이에서만.
        // 지금 보이는 본문 칸(스크롤 칸 클립) 아래까지 남은 높이가 질문 줄 + 카드 줄들보다 작으면 숨겨 카드 자리를 남긴다.
        // 숨기면 대화상자가 줄어도 남은 높이도 같이 줄어 다시 나타나지 않음 (깜빡이지 않음)
        let question = t!("어떻게 쓸까요?");
        let q_h = ui.painter().layout_no_wrap(question.to_string(), font.clone(), p.text).size().y + ui.spacing().item_spacing.y;
        let cards_h = h * rows as f32 + gap * (rows as f32 - 1.0).max(0.0);
        let room = ui.clip_rect().bottom() - ui.cursor().top();
        if room >= q_h + cards_h {
            ui.label(RichText::new(question).strong());
        }
        for row in 0..rows {
            ui.allocate_ui_with_layout(
                egui::vec2(avail, h),
                Layout::left_to_right(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for col in 0..cols {
                        let i = row * cols + col;
                        if i >= choices.len() {
                            break;
                        }
                        let (v, head, sub, kind) = choices[i];
                        let on = self.settings.mode == v;
                        let fill = if on { p.accent } else { p.card };
                        let border = if on { p.accent } else { p.border };
                        let color = if on { p.on_accent() } else { p.text };
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
                        ui.painter().rect(rect, CornerRadius::same(12), fill, Stroke::new(1.0, border), egui::StrokeKind::Inside);
                        let galley_head = ui.painter().layout(head.to_string(), font.clone(), color, wrap_w);
                        let galley_sub = ui.painter().layout(sub.to_string(), font.clone(), color, wrap_w);
                        let mut y = rect.top() + pad;
                        if pic > 0.0 {
                            let pic_sz = egui::vec2(pic, pic);
                            let pic_rect = egui::Rect::from_min_size(
                                egui::pos2(rect.left() + (w - pic) * 0.5, y),
                                pic_sz,
                            );
                            if let Some(tex) = widgets::mode_card_texture(ui.ctx(), kind) {
                                egui::Image::new(&tex)
                                    .fit_to_exact_size(pic_sz)
                                    .paint_at(ui, pic_rect);
                            }
                            y += pic + pic_gap;
                        }
                        let head_pos = egui::pos2(rect.left() + pad, y);
                        let sub_pos = egui::pos2(rect.left() + pad, y + galley_head.size().y + line_gap);
                        let px = 1.0 / ui.ctx().pixels_per_point().max(0.5);
                        for d in [egui::vec2(0.0, 0.0), egui::vec2(px, 0.0), egui::vec2(0.0, px), egui::vec2(px, px)] {
                            ui.painter().galley(head_pos + d, galley_head.clone(), color);
                        }
                        ui.painter().galley(sub_pos, galley_sub, color);
                        let resp = widgets::named(resp, head);
                        if resp.clicked() {
                            self.settings.mode = v;
                        }
                    }
                },
            );
            if row + 1 < rows {
                ui.add_space(gap);
            }
        }
        if !short {
            ui.label(RichText::new(t!("나중에 보기 메뉴나 설정에서 언제든 바꿀 수 있어요")).color(p.subtext));
        }
    }

    // ---------------------------------------------------------------- 설정 (O·Q·N 다시 바꾸기)


    /// 「NAS·서버 폴더 지우기 막기」·「USB 지우기 막기」를 끄기 전 설명 창. 취소·Esc·닫기는 그대로(막기 켜짐), 「지우기 켜기」만 바꿈.
    /// 잠겨 있으면 바꾸지 않고 닫음
    pub(super) fn del_allow_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(kind) = self.del_allow_ask else { return };
        if self.lock_on(hamsooni_zip::lock::Scope::NetDelete) {
            self.del_allow_ask = None;
            return;
        }
        let (title, line, info) = match kind {
            DelAllow::Net => (
                t!("NAS·서버 폴더 지우기를 켤까요?").to_string(),
                t!("SMB 공유 주소({a0})와 연결된 네트워크 드라이브만 NAS·서버로 알아봐요. 휴지통이 없어서 지우면 영구 삭제돼요", a0 = r"\\NAS\backup"),
                t!("iSCSI로 붙인 디스크는 이 PC 디스크로 보여서 NAS로 알아보지 못해요 (휴지통이 있으면 휴지통으로, 없으면 「USB 지우기 막기」를 따라요). 클라우드는 동기화 폴더의 온라인 전용 파일만 알아보고, 그런 파일은 지우지 않아요. 지울 때마다 개수를 직접 입력하고, 풀린 폴더와 내용이 같은 것만 지워요").to_string(),
            ),
            DelAllow::Usb => (
                t!("USB 지우기를 켤까요?").to_string(),
                t!("USB처럼 휴지통이 없는 이 PC 드라이브만 해당돼요. 휴지통이 없어서 지우면 영구 삭제돼요").to_string(),
                t!("네트워크 드라이브는 「NAS·서버 폴더 지우기 막기」를 따르고, 클라우드에만 있는 파일은 지우지 않아요. 지울 때마다 개수를 직접 입력하고, 풀린 폴더와 내용이 같은 것만 지워요").to_string(),
            ),
        };
        let mut open = true;
        let mut done: Option<bool> = None;
        // 본문 + 아래 단추 줄 (단추를 본문 안에 두면 짧은 창도 화면 높이만큼 빈 칸이 남음)
        widgets::dialog(ctx, title, 520.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_fit_footer(
                ui,
                |ui| {
                    ui.horizontal_top(|ui| {
                        ui.add(egui::Label::new(RichText::new(line).color(p.danger).strong()).wrap());
                        widgets::info_mark(ui, &info);
                    });
                },
                |ui| {
                    let a = widgets::dialog_actions_with(ui, widgets::MainBtn::Primary(t!("지우기 켜기")), &[], Some(t!("취소")), widgets::DialogActionOpts { focus_cancel: true, ..Default::default() });
                    if a.main {
                        done = Some(true);
                    } else if a.cancel {
                        done = Some(false);
                    }
                },
            )
        });
        if done == Some(true) {
            match kind {
                DelAllow::Net => self.settings.net_delete_block = false,
                DelAllow::Usb => self.settings.usb_delete_block = false,
            }
        }
        if done.is_some() || !open {
            self.del_allow_ask = None;
        }
    }

    pub(super) fn settings_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let before = self.settings.clone();
        let mut help_clean = false;
        let mut help_clean_receipt = false;
        self.apply_settings_jumps();
        // 본문과 「햄순이 생각」이 같은 쪽을 그리도록 바꾼 쪽은 다음 프레임 시작에 적용한다
        let pending_page = egui::Id::new("hz-settings-pending-page");
        if let Some(next) = ctx.data(|d| d.get_temp::<SettingsPage>(pending_page)) {
            self.settings_page = next;
            ctx.data_mut(|d| d.remove::<SettingsPage>(pending_page));
        }
        // 옆 목록 폭: 가장 긴 이름이 들어가게 (168 고정이면 긴 언어가 「…」로 줄었음).
        // 본문 칸 폭은 그대로 두고 창을 그만큼 넓힌다. 화면이 좁아 넓힐 수 없으면 넓힌 만큼만 (본문 칸은 줄이지 않음)
        let nav_w = {
            let style = ctx.style_of(ctx.theme());
            let font = egui::TextStyle::Button.resolve(&style);
            let widest = self.settings_nav_labels().into_iter().map(|(_, l)| ctx.fonts_mut(|f| f.layout_no_wrap(l, font.clone(), egui::Color32::WHITE).size().x)).fold(0.0, f32::max);
            // 창은 700 까지만 (설정 창이 너무 넓어지지 않게)
            let grow = (widest + style.spacing.button_padding.x * 2.0 + 18.0 - 168.0).clamp(0.0, 60.0);
            let (dw, _) = widgets::dialog_limits(ctx, 640.0 + grow);
            168.0 + (dw - 640.0).clamp(0.0, grow)
        };
        widgets::dialog(ctx, t!("설정"), 640.0 + (nav_w - 168.0)).open(&mut open).show(ctx, |ui| {
            self.lock_top_bar(ui, p);
            self.settings_mode_row(ui, p);
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            let pages = self.settings_nav_labels();
            // 최소 창(560)에서는 옆 목록(168)과 모드 단추가 한 줄 최소 폭을 키워 창이 화면 밖으로 나간다.
            let narrow = ui.available_width() < 500.0 || ui.ctx().content_rect().width() <= 560.0;
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("hz-settings-narrow"), narrow));
            let idea_id = ui.id().with("hz-settings-idea-h");
            let idea_now: f32 = ui.ctx().data(|d| d.get_temp(idea_id)).unwrap_or(if self.settings_idea_open(ui.ctx()) { 108.0 } else { 20.0 });
            let idea_h = idea_now;
            if narrow {
                // 좁은 설정 화면(560)에서는 「햄순이 생각」 칸을 숨긴다: 칸을 붙이면 본문 칸이 47점까지 줄어
                // 테마 카드가 반만 보였음. 본문은 배치와 같은 반 잘림 숨기기 구조(dialog_capped·dialog_body)
                widgets::dialog_capped(ui, |ui| {
                    // 긴 언어의 페이지 목록이 기본값 줄을 밀어내지 않게, 남는 칸을 먼저 남겨 둔다
                    let reserve = if self.settings_page == SettingsPage::Save { 128.0 } else { 72.0 };
                    let nav_room = (ui.available_height() - reserve).max(28.0);
                    // 접힌 목록은 탭 줄 단위로만 자른다 (560 에서 아래 탭 줄이 반만 보였음).
                    // 탭 한 줄 높이 = 단추 글자 높이 + 위아래 여백, 최소 interact_size; 줄 사이는 item_spacing.y
                    let tab_h = (ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y).max(ui.spacing().interact_size.y);
                    let gap = ui.spacing().item_spacing.y;
                    let rows = ((nav_room + gap) / (tab_h + gap)).floor().max(1.0);
                    let nav_cap = rows * (tab_h + gap) - gap;
                    egui::ScrollArea::vertical()
                        .id_salt("hz-settings-nav-narrow")
                        .max_height(nav_cap)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for (page, label) in &pages {
                                    if ui.selectable_label(self.settings_page == *page, label).clicked() {
                                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("hz-settings-pending-page"), *page));
                                        ui.ctx().request_repaint();
                                    }
                                }
                            });
                        });
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                    if self.settings_page == SettingsPage::Save {
                        ui.push_id(self.settings_page, |ui| {
                            self.settings_page_body(ui, ctx, p, &mut help_clean, &mut help_clean_receipt);
                        });
                    } else {
                        widgets::dialog_body(ui, |ui| {
                            ui.push_id(self.settings_page, |ui| {
                                self.settings_page_body(ui, ctx, p, &mut help_clean, &mut help_clean_receipt);
                            });
                        });
                    }
                });
            } else {


                widgets::dialog_split_scroll_reserve(ui, nav_w, self.settings_page, idea_h, |ui, right| {
                    if !right {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        if ui.ctx().content_rect().height() <= 450.0 {
                            // 짧은 화면: 목록 여섯 칸이 보이는 칸 높이에 들어가게 줄 높이(눌리는 칸 최소 높이)를 줄임.
                            // 한국어 글꼴처럼 글자가 높으면 줄이 30 이라 다섯 칸에서 멈췄음. 글자+위아래 여백 2 보다는 낮추지 않음
                            ui.spacing_mut().button_padding.y = 2.0;
                            let room: f32 = ui.ctx().data(|d| d.get_temp(egui::Id::new("hz-split-room"))).unwrap_or(f32::INFINITY);
                            let min_row = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
                            let row = ((room - 5.0 * ui.spacing().item_spacing.y) / 6.0).floor().max(min_row);
                            if row.is_finite() {
                                let h = &mut ui.spacing_mut().interact_size.y;
                                *h = h.min(row);
                            }
                        }
                        let mut nav_focus = false;
                        for (page, label) in &pages {
                            let on = self.settings_page == *page;
                            let r = ui.add(egui::Button::selectable(on, label).min_size(egui::vec2(ui.available_width(), 0.0)).truncate());
                            if on {
                                let clip = ui.clip_rect();
                                if !clip.contains_rect(r.rect.shrink(1.0)) {
                                    r.scroll_to_me(Some(egui::Align::Center));
                                }
                            }
                            if r.has_focus() {
                                nav_focus = true;
                            }
                            if r.clicked() {
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("hz-settings-pending-page"), *page));
                                ui.ctx().request_repaint();
                            }
                        }
                        if nav_focus {
                            if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("hz-settings-pending-page"), self.settings_page.next()));
                                ui.ctx().request_repaint();
                            }
                            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("hz-settings-pending-page"), self.settings_page.prev()));
                                ui.ctx().request_repaint();
                            }
                        }
                    } else {
                        ui.push_id(self.settings_page, |ui| {
                            self.settings_page_body(ui, ctx, p, &mut help_clean, &mut help_clean_receipt);
                        });
                    }
                });
                // 나눔 칸 아래 줄 간격은 dialog_split_scroll_reserve 의 창 아래 여백(chrome 28 = 여백 16 + 간격 8 + 4)에 이미 들어 있어
                // 칸 높이에는 「햄순이 생각」 칸 자체(선 + 제목 줄)만 센다
                let y0 = ui.min_rect().bottom() + ui.spacing().item_spacing.y;
                self.settings_idea_footer(ui, p);
                // 접힌 칸은 실제 제목 줄 높이만큼만 남긴다 (36 최소값이 853 에서 왼쪽 목록 한 칸을 밀어냈음)
                let used = (ui.min_rect().bottom() - y0).max(0.0);
                ui.ctx().data_mut(|d| d.insert_temp(idea_id, used));
                if (idea_h - used).abs() > 0.5 {
                    ui.ctx().request_discard("settings footer height");
                }
            }
        });
        if help_clean {
            self.open_help(Some(HELP_CLEAN));
        }
        if help_clean_receipt {
            self.open_help(Some(HELP_RECEIPT));
        }
        if self.settings != before {
            self.save_settings();
        }
        if !open {
            self.settings_open = false;
            self.setmove.prev_read = false;
        }
    }

    pub(super) fn settings_nav_labels(&self) -> Vec<(SettingsPage, String)> {
        SettingsPage::ALL
            .into_iter()
            .map(|page| {
                let label: String = match page {
                    SettingsPage::Theme => t!("테마").into(),
                    SettingsPage::Password => t!("암호").into(),
                    SettingsPage::Extract => t!("풀기").into(),
                    SettingsPage::Compress => t!("압축").into(),
                    SettingsPage::Save => t!("저장 위치").into(),
                    SettingsPage::Schedule => t!("⏰ 예약 압축").into(),
                    SettingsPage::Language => t!("언어").into(),
                    SettingsPage::Tone => t!("말투").into(),
                    SettingsPage::Tidy => t!("압축 파일 정리").into(),
                    SettingsPage::Install => self.install_section_title().into(),
                    SettingsPage::Lock => t!("🔒 설정 잠금").into(),
                    SettingsPage::Manage => t!("설정 관리").into(),
                };
                (page, label)
            })
            .collect()
    }

    fn settings_mode_row(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let mut pick = None;
        use hamsooni_zip::settings::UiMode;
        let cur = self.settings.mode;
        let locked = self.lock_on(hamsooni_zip::lock::Scope::Mode);
        // 글자 왼쪽에 작은 햄스터: 쉬운=공갈젖꼭지 아기, 일반=보통, 상세=안경·학사모
        let cap = crate::widgets::dialog_inner_width(ui);
        ui.set_max_width(ui.available_width().min(cap));
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(ui.available_width().min(cap));
            // 좁은 창에서는 간격을 조금 줄여, 짧은 이름 세 개가 한 줄에 남게 한다.
            ui.spacing_mut().item_spacing.x = if ui.available_width().min(cap) <= 560.0 { 4.0 } else { 6.0 };
            ui.label(RichText::new(t!("모드")).strong());
            if locked {
                lock_tag(ui, p, true);
            }
            // 이 줄에서만 짧은 이름(반복되는 「모드」 없이). 도움말·안내·첫 실행은 전체 이름을 쓴다.
            for (v, label, full, kind) in [
                (UiMode::Easy, t!("쉬운"), t!("쉬운 모드"), widgets::ModeKind::Easy),
                (UiMode::Normal, t!("일반"), t!("일반 모드"), widgets::ModeKind::Normal),
                (UiMode::Expert, t!("상세"), t!("상세 모드"), widgets::ModeKind::Expert),
            ] {
                let r = widgets::mode_choice(ui, p, cur == v, label, kind).on_hover_text(full);
                self.idea_mode(&r, v);
                if r.clicked() && cur != v {
                    pick = Some(v);
                }
            }
        });
        if let Some(v) = pick {
            self.set_mode(v);
        }
        if self.settings.mode == hamsooni_zip::settings::UiMode::Expert {
            ui.add(egui::Label::new(RichText::new(t!("⚠ 상세 설정이 더 보여요. 잘 모르면 일반 모드를 쓰세요")).color(p.accent)).wrap())
                .on_hover_text(t!("압축 창에 엔진 설정, 코어 수(이 PC 논리 코어까지), 자동 풀기 exe, 명령줄 미리 보기가 더 보여요"));
        } else if !(crate::theme::font_scale() > 1.5 && ui.ctx().content_rect().height() <= 560.0) {
            // 글자가 1.5배보다 크게(윈도우 225% 등) 커진 작은 창(800×500)에서는 이 안내 한 줄이 본문 칸을 한 줄보다 낮게 눌러, 줄바꿈된 설정 줄이 굴려도 다 보이지 않았음.
            // 같은 말은 「햄순이 생각」의 모드 설명에 있음.
            ui.label(RichText::new(t!("어느 모드든 안전 검사는 똑같이 해요")).color(p.subtext));
            parked_mode_notes(ui, p, &self.settings);
        }
    }

    fn apply_settings_jumps(&mut self) {
        if self.settings_jump_tidy {
            self.settings_page = SettingsPage::Tidy;
        }
        if self.lang_combo_open > 0 {
            self.settings_page = SettingsPage::Language;
        }
        if super::savefolder::SCROLL_TO_SAVE.load(std::sync::atomic::Ordering::Relaxed) {
            self.settings_page = SettingsPage::Save;
        }
        if SCROLL_TO_THREADS.load(std::sync::atomic::Ordering::Relaxed) {
            self.settings_page = SettingsPage::Compress;
        }
    }

    fn settings_page_body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette, help_clean: &mut bool, help_clean_receipt: &mut bool) {
        match self.settings_page {
            SettingsPage::Theme => {
                super::section_head(ui, p, t!("테마"));
                self.theme_picker(ui, ctx);
                ui.add_space(6.0);
                super::section_head(ui, p, t!("글자 크기"));
                ui.horizontal_wrapped(|ui| {
                    for (v, label) in [(0u8, t!("작게")), (1, t!("보통")), (2, t!("크게"))] {
                        let r = ui.selectable_label(self.settings.font_size == v, label);
                        self.idea_font(&r, v);
                        if r.clicked() && self.settings.font_size != v {
                            self.settings.font_size = v;
                            theme::set_font_size(v);
                            theme::apply(ctx, self.dark);
                        }
                    }
                });
            }
            SettingsPage::Password => {
                super::section_head(ui, p, t!("암호"));
                {
                    let hint = t!("기본은 켜져 있어요. 암호를 두 번 입력해 오타를 막아요. 암호 칸 옆 눈 모양을 누르고 있는 동안만 보여요");
                    let r = widgets::on_off_row(ui, &mut self.settings.pw_confirm, t!("암호 두 번 확인")).on_hover_text(hint);
                    self.idea_plain(&r, t!("암호 두 번 확인"), hint);
                }
            }
            SettingsPage::Extract => {
                super::section_head(ui, p, t!("풀기"));
                if widgets::on_off_row(ui, &mut self.settings.keep_mac_files, t!("맥 전용 보조 파일도 풀기 (__MACOSX, ._이름, .DS_Store)")).changed() {
                    hamsooni_zip::limits::set_keep_mac_files(self.settings.keep_mac_files);
                }
                widgets::on_off_row(ui, &mut self.settings.result_details, t!("풀기 결과 자세히 보기")).on_hover_text(t!("풀고 나면 파일마다 성공·실패·건너뜀과 이유를 보여 줘요"));
                ui.horizontal_top(|ui| {
                    let w = (ui.available_width() - 28.0).max(80.0);
                    ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        widgets::on_off_row(ui, &mut self.settings.trash_after_extract, t!("다 푼 압축 파일을 휴지통으로 보낼지 묻기"));
                    });
                    widgets::info_mark(ui, t!("하나도 빠짐없이 풀렸을 때만 물어요.\n지우지 않고 휴지통으로 보내요 (분할 조각 모두).\n휴지통이 없는 드라이브에서는 묻지 않아요"));
                });
                widgets::on_off_row(ui, &mut self.settings.open_after_extract, t!("풀고 나면 폴더 열기")).on_hover_text(t!("기본은 켜져 있어요.\n다 풀면 풀린 폴더를 탐색기로 열어요.\n여러 개를 한 번에 풀면 창은 하나만 열려요.\n끄면 열지 않아요 (결과 창의 「폴더 열기」는 쓸 수 있어요)"));
            }
            SettingsPage::Compress => {
                super::section_head(ui, p, t!("압축"));
                if clean_picker(ui, p, &mut self.settings.clean_info, &mut self.settings.clean_items) {
                    *help_clean = true;
                }
                fast_picker(ui, p, &mut self.settings.fast);
                let expert = self.settings.mode == hamsooni_zip::settings::UiMode::Expert;
                if ui.add_enabled_ui(self.settings.fast, |ui| threads_picker(ui, p, &mut self.settings.threads, expert, &mut self.thread_warn, true)).inner {
                    hamsooni_zip::zippar::set_user_threads(self.settings.threads_in_use() as usize);
                }
                let rl = self.lock_on(hamsooni_zip::lock::Scope::Receipt);
                if ui.add_enabled_ui(!rl, |ui| receipt_picker(ui, p, &mut self.settings.receipt, false, false, &mut None, true)).inner {
                    *help_clean_receipt = true;
                }
                lock_tag(ui, p, rl);
                widgets::on_off_row(ui, &mut self.settings.verify_after, t!("압축한 뒤 검사하기")).on_hover_text(t!("만든 파일을 끝까지 풀어 보며 확인하고 SHA-256 도 계산해요. ZIP 은 1 GB에 몇 초 더 걸려요"));
                keep_picker(ui, p, &mut self.settings.keep_compressed);
                widgets::on_off_row(ui, &mut self.settings.quickzip_close, t!("바로 압축이 끝나면 창 닫기")).on_hover_text(t!("기본은 켜져 있어요.\n탐색기에서 「바로 ZIP 압축」을 누르면 작은 진행 창이 떠요. 잘 끝나면 이 창을 닫고 프로그램도 끝내요.\n실패하거나 취소했을 때, 또 알려 줄 내용이 있을 때는 창을 남기고 이유를 보여 줘요. 끄면 잘 끝나도 완료 안내와 닫기 단추를 보여 줘요"));
            }
            SettingsPage::Save => {
                let bl = self.lock_on(hamsooni_zip::lock::Scope::Bookmarks);
                ui.add_enabled_ui(!bl, |ui| self.save_folders_settings(ui, p));
                lock_tag(ui, p, bl);
            }
            SettingsPage::Schedule => {
                super::section_head(ui, p, t!("⏰ 예약 압축"));
                {
                    let n = hamsooni_zip::schedule::load().len();
                    let can = n > 0 || hamsooni_zip::schedule::available();
                    ui.horizontal_wrapped(|ui| {
                        let r = crate::widgets::add_enabled(ui, can, egui::Button::new(t!("예약 압축…")));
                        if r.clicked() {
                            self.open_schedules();
                        }
                        if !can {
                            r.on_disabled_hover_text(super::seam::sched_install_first());
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(t!("예약 {a0}개", a0 = n)).color(p.subtext)).wrap());
                    if !can {
                        super::seam::sched_install_note(ui, p);
                    }
                }
                if self.settings.mode != hamsooni_zip::settings::UiMode::Expert {
                    let mut on = self.settings.sched_ok_notify;
                    if widgets::on_off_row(ui, &mut on, t!("예약이 성공해도 알려 주기")).on_hover_text(t!("기본은 꺼져 있어요. 실패 알림은 띄워요.")).changed() {
                        self.settings.set_sched_ok_notify(on);
                    }
                }
                lock_tag(ui, p, self.lock_on(hamsooni_zip::lock::Scope::Schedules));
            }
            SettingsPage::Language => {
                super::section_head(ui, p, t!("언어"));
                self.lang_picker(ui, p);
            }
            SettingsPage::Tone => {
                super::section_head(ui, p, t!("말투"));
                if widgets::on_off_row(ui, &mut self.settings.cute_tone, t!("햄순이 말투")).on_hover_text(t!("켜면 기다릴 때나 다 끝났을 때 햄순이 말투로 보여 줘요. 경고·확인·오류는 평범한 말이에요")).changed() {
                    hamsooni_zip::tone::set_cute(self.settings.cute_tone);
                }
                ui.add_space(6.0);
                self.toolbar_style_picker(ui, p);
                widgets::on_off_row(ui, &mut self.settings.name_suggest, t!("이름 제안")).on_hover_text(t!("압축할 때 「이런 이름은 어때요?」를 보여 줘요"));
            }
            SettingsPage::Tidy => {
                let head = super::section_head(ui, p, t!("압축 파일 정리"));
                if self.settings_jump_tidy {
                    head.scroll_to_me(Some(Align::TOP));
                    self.settings_jump_tidy = false;
                }
                let nl = self.lock_on(hamsooni_zip::lock::Scope::NetDelete);
                // 막기를 끄는 쪽(지우기 켜기)은 설명 창에서 「지우기 켜기」를 눌러야만 바뀜. 다시 막는 쪽은 바로
                ui.add_enabled_ui(!nl, |ui| {
                    let mut v = self.settings.net_delete_block;
                    if widgets::on_off_row(ui, &mut v, t!("NAS·서버 폴더 지우기 막기")).changed() {
                        if v {
                            self.settings.net_delete_block = true;
                        } else {
                            self.del_allow_ask = Some(DelAllow::Net);
                        }
                    }
                });
                ui.add(egui::Label::new(RichText::new(t!("켜 두면 NAS·서버 폴더의 압축 파일은 찾고 보기만 해요. 끄면 지울 때마다 영구 삭제 확인을 거쳐요")).color(p.subtext)).wrap());
                ui.add_space(4.0);
                // USB 지우기 막기: 잠금 범위는 NAS 줄과 같음 (NetDelete)
                ui.add_enabled_ui(!nl, |ui| {
                    let mut v = self.settings.usb_delete_block;
                    if widgets::on_off_row(ui, &mut v, t!("USB 지우기 막기")).changed() {
                        if v {
                            self.settings.usb_delete_block = true;
                        } else {
                            self.del_allow_ask = Some(DelAllow::Usb);
                        }
                    }
                });
                ui.add(egui::Label::new(RichText::new(t!("켜 두면 USB처럼 휴지통이 없는 드라이브의 압축 파일은 찾고 보기만 해요. 끄면 지울 때마다 영구 삭제 확인을 거쳐요")).color(p.subtext)).wrap());
                lock_tag(ui, p, nl);
                if self.settings.mode == hamsooni_zip::settings::UiMode::Expert {
                    ui.add_space(4.0);
                    let tl = self.lock_on(hamsooni_zip::lock::Scope::TidyTune);
                    tidy_tune_picker(ui, p, &mut self.settings.tidy_tune, !tl);
                    lock_tag(ui, p, tl);
                    ui.add_space(6.0);
                    super::section_head(ui, p, t!("추가 세부 조정"));
                    let el = self.lock_on(hamsooni_zip::lock::Scope::ExpertTune);
                    expert_tune_picker(ui, p, &mut self.settings.expert_tune, &mut self.settings.sched_ok_notify, !el);
                    lock_tag(ui, p, el);
                }
            }
            SettingsPage::Install => {
                super::section_head(ui, p, self.install_section_title());
                let al = self.lock_on(hamsooni_zip::lock::Scope::Assoc);
                ui.add_enabled_ui(!al, |ui| self.settings_install_row(ui));
                lock_tag(ui, p, al);
                ui.add_space(4.0);
                ui.label(RichText::new(t!("형식별 연결 프로그램")).strong());
                ui.label(RichText::new(t!("윈도우 기본 앱은 바꾸지 않아요. 「항상 이 앱 사용」은 쓰지 않아요")).color(p.subtext).small());
                let mut reset_ext: Option<String> = None;
                let mut reset_all = false;
                ui.add_enabled_ui(!al, |ui| {
                    if self.settings.open_with.is_empty() {
                        ui.label(RichText::new(t!("없음")).color(p.subtext).small());
                    } else {
                        for o in &self.settings.open_with {
                            ui.horizontal(|ui| {
                                ui.label(format!(".{} → {}", o.ext, o.app.display()));
                                if ui.small_button(t!("이 형식 지우기")).clicked() {
                                    reset_ext = Some(o.ext.clone());
                                }
                            });
                        }
                        if ui.button(t!("형식별 연결 모두 지우기")).clicked() {
                            reset_all = true;
                        }
                    }
                });
                if let Some(e) = reset_ext {
                    hamsooni_zip::openwith::reset(&mut self.settings.open_with, Some(&e));
                }
                if reset_all {
                    hamsooni_zip::openwith::reset(&mut self.settings.open_with, None);
                }
            }
            SettingsPage::Lock => {
                self.lock_section(ui, p);
            }
            SettingsPage::Manage => {
                self.setmove_section(ui, p);
            }
        }
    }

    // ---------------------------------------------------------------- 도움말

    pub(super) fn help_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.help_open {
            return;
        }
        let mut open = true;
        let secs = help_sections();
        let topic = self.help_topic;
        let detail_open = std::env::var_os("HZ_UI_HELP_DETAIL").is_some();
        widgets::dialog(ctx, t!("도움말"), 600.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            let body_size = ui.style().text_styles.get(&egui::TextStyle::Body).map(|f| f.size).unwrap_or(14.0);
            let title_size = body_size * HELP_READABLE_TITLE_FACTOR;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.help_tab, 0, t!("도움말"));
                ui.selectable_value(&mut self.help_tab, 1, t!("업데이트 내역"));
            });
            if let Some(n) = mt_notice() {
                ui.label(RichText::new(n).color(p.subtext).italics());
            }
            ui.separator();
            if self.help_tab == 1 {
                if let Some((_, _, body)) = secs.iter().find(|(id, _, _)| *id == "updates") {
                    for line in body.lines() {
                        ui.label(RichText::new(line).color(p.text));
                    }
                }
                return;
            }
            for (id, title, body) in secs.iter().filter(|(id, _, _)| *id != "updates") {
                if let Some(blocks) = hamsooni_zip::helpfmt::parse_readable(body) {
                    for (bi, block) in blocks.iter().enumerate() {
                        let heading = block.heading.as_deref().unwrap_or(*title);
                        let block_topic = Self::readable_block_topic(block.heading.as_deref());
                        let want = Self::topic_wants(topic, *id, block_topic);
                        let header = help_collapsing_fake_bold(ui, ("help", *id, bi), heading, title_size, p.text, want.then_some(true), false, |ui| {
                            Self::help_body_readable(ui, p, block, (*id, bi), detail_open);
                        });
                        if want {
                            // 바로 그 자리로: 움직이는 스크롤 중에 창 높이 고정(dialog-body-lock)·반 잘림 재기가 일어나면 마지막 줄이 반만 남아요.
                            ui.scroll_to_rect_animation(header.rect, Some(Align::TOP), egui::style::ScrollAnimation::none());
                        }
                    }
                } else {
                    let want = topic == Some(*id);
                    let header = help_collapsing_fake_bold(ui, ("help", *id), title, title_size, p.text, want.then_some(true), false, |ui| {
                        help_body(ui, p, body);
                    });
                    if want {
                        ui.scroll_to_rect_animation(header.rect, Some(Align::TOP), egui::style::ScrollAnimation::none());
                    }
                }
            }
        }));
        self.help_topic = None;
        if !open {
            self.help_open = false;
        }
    }

    pub(super) fn open_help(&mut self, topic: Option<&'static str>) {
        self.help_open = true;
        self.help_tab = 0;
        self.help_topic = topic;
    }

    /// 설정 항목을 누르면 해당 도움말 항목으로 여는 연결. 시안 1단계에서는 자리만 두고, 아직 연결하지 않아요.
    #[allow(dead_code)]
    pub(super) fn help_topic_for_setting(_setting_id: &str) -> Option<&'static str> {
        None
    }

    fn readable_block_topic(heading: Option<&str>) -> Option<&'static str> {
        match heading {
            Some("압축하기") => Some("compress"),
            Some("풀기") => Some("extract"),
            _ => None,
        }
    }

    fn topic_wants(topic: Option<&str>, section_id: &str, block_topic: Option<&str>) -> bool {
        let Some(t) = topic else { return false };
        t == section_id || block_topic == Some(t)
    }

    /// 읽기 쉬운 시안 본문: 짧은 제목, 더 넓은 줄 간격, 「상세 설명」은 눌러야 펼쳐져요
    fn help_body_readable(ui: &mut egui::Ui, p: &Palette, block: &hamsooni_zip::helpfmt::ReadableBlock, salt: (&str, usize), detail_open: bool) {
        let body_size = ui.style().text_styles.get(&egui::TextStyle::Body).map(|f| f.size).unwrap_or(14.0);
        let line_height = (body_size * HELP_READABLE_LINE_FACTOR).round();
        let head = |ui: &mut egui::Ui, title: &str| {
            fake_bold_label(ui, title, body_size, p.text);
        };
        let body_label = |ui: &mut egui::Ui, text: &str| {
            ui.add(egui::Label::new(RichText::new(text).color(p.text).line_height(Some(line_height))).wrap());
        };
        head(ui, "요약");
        ui.add_space(HELP_READABLE_HEAD_GAP);
        body_label(ui, &block.summary);
        ui.add_space(HELP_READABLE_BLOCK_GAP);
        head(ui, "주요 내용");
        ui.add_space(HELP_READABLE_HEAD_GAP);
        for (i, item) in block.points.iter().enumerate() {
            if i > 0 {
                ui.add_space(8.0);
            }
            body_label(ui, &format!("• {item}"));
        }
        ui.add_space(HELP_READABLE_BLOCK_GAP);
        let _ = help_collapsing_fake_bold(ui, ("help-detail", salt.0, salt.1), "상세 설명", body_size, p.text, detail_open.then_some(true), false, |ui| {
            help_body(ui, p, &block.details);
        });
        if !block.example.is_empty() {
            ui.add_space(HELP_READABLE_BLOCK_GAP);
            head(ui, "예");
            ui.add_space(HELP_READABLE_HEAD_GAP);
            body_label(ui, &block.example);
        }
    }

    // ---------------------------------------------------------------- 진단 미리 보기 (P)

    pub(super) fn diag_preview_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(text) = self.diag_preview.take() else { return };
        let mut open = true;
        let mut save = false;
        let mut close = false;
        widgets::dialog(ctx, t!("진단 정보 미리 보기"), 600.0).open(&mut open).show(ctx, |ui| widgets::dialog_scroll_footer(ui, |ui| {
            ui.label(RichText::new(hamsooni_zip::i18n::tr(DIAG_PRIVACY)).color(p.text));
            ui.label(RichText::new(t!("파일 이름·경로·사용자 이름·PC 이름은 들어 있지 않아요. 진단 파일은 이메일로만 받아요.")).color(p.subtext));
            ui.add_space(4.0);
            let mut shown = text.as_str();
            egui::Frame::new().fill(p.button).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut shown).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                });
            });
        }, |ui| {
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("저장")), &[], Some(t!("취소")));
            save = a.main;
            close = a.cancel;
        }));
        if save {
            match diag::save_manual_text(&text) {
                Ok(path) => {
                    self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("진단 정보를 저장했어요").into(), lines: vec![], reveal: Some(path) });
                    self.prior_reports = diag::crash_report_count();
                }
                Err(e) => self.error(t!("진단 정보를 저장하지 못했어요"), e.to_string()),
            }
        } else if open && !close {
            self.diag_preview = Some(text);
        }
    }

    pub(super) fn begin_diag_preview(&mut self, ctx: &egui::Context) {
        let mut text = diag::manual_text();
        let ppp = ctx.pixels_per_point();
        let scr = ctx.input(|i| i.viewport().monitor_size).map(|m| format!("{:.0}x{:.0}", m.x * ppp, m.y * ppp)).unwrap_or_else(|| t!("알 수 없음").into());
        text.push_str(&t!("\n[화면]\n배율: {a0}% / 모니터: {scr}\n", a0 = format!("{:.0}", ppp * 100.0), scr = scr));
        self.diag_preview = Some(text);
    }
}

/// 「추천」 작은 배지
pub(super) fn recommend_badge(ui: &mut egui::Ui, p: &Palette) {
    let text = egui::WidgetText::from(RichText::new(t!("추천")).size(11.0).strong().color(p.on_accent()));
    let galley = text.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(galley.size() + egui::vec2(12.0, 4.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), p.accent);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, p.on_accent());
}


pub(super) const DIAG_PRIVACY: &str = "보내 주신 진단 파일은 오류 원인을 찾고 고치는 데만 쓰고, 확인이 끝나면 바로 지워요. 다른 곳에 쓰거나 남에게 넘기지 않아요.";

pub(super) const HELP_SECURE: &str = "secure";

/// 「이미 압축된 파일은 그대로 담기」 켜기/끄기 줄 + 한 줄 설명
pub(super) fn keep_picker(ui: &mut egui::Ui, _p: &Palette, on: &mut bool) {
    widgets::on_off_row(ui, on, t!("이미 압축된 파일은 그대로 담기")).on_hover_text(t!("사진·동영상·압축 파일처럼 더 줄지 않는 파일은 압축하지 않고 넣어서 빨라져요"));
}

/// 「여러 코어로 만들기」 켜기/끄기 줄 + 한 줄 설명 (설정·압축 창 같이 씀)
pub(super) fn fast_picker(ui: &mut egui::Ui, _p: &Palette, on: &mut bool) {
    widgets::on_off_row(ui, on, t!("여러 코어로 만들기")).on_hover_text(t!("ZIP·7Z 를 만들 때 여러 파일을 동시에 압축해요. 끄면 코어 하나만 써요"));
}
/// 화면 시험용: 압축 창을 압축영수증 줄까지 내림
pub(super) static SCROLL_TO_RECEIPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 화면 시험용: 압축영수증 ⓘ 설명을 연다
pub(super) static OPEN_RECEIPT_INFO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 화면 시험용: 설정 창을 코어 수 줄까지 내림
pub(super) static SCROLL_TO_THREADS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// yy: 「압축에 쓸 코어 수」 = 자동(코어−1, 최대 8) 또는 1~상한. 상한은 일반·쉬운 모드 32(시험한 수), 전문가 모드는 이 PC 의 논리 코어 수.
/// 설정에 상한보다 큰 값이 적혀 있어도 건드리지 않고(사용자가 직접 바꿀 때만 바뀜) 쓸 때만 줄인다. 바꿨으면 true
pub(super) fn threads_picker(ui: &mut egui::Ui, p: &Palette, n: &mut u16, expert: bool, warn: &mut Option<(u16, u16)>, seek: bool) -> bool {
    use hamsooni_zip::settings::{thread_change, ThreadChange, THREADS_TESTED};
    use hamsooni_zip::zippar::{auto_threads, logical_cores};
    // 설정 창만 이 줄로 스크롤한다. 압축 설정 창이 같은 함수를 쓰면 깃발을 먼저 써 버려
    // 작은 화면·큰 글씨에서 라디오가 설정 본문 아래로 잘렸다.
    if seek && SCROLL_TO_THREADS.swap(false, std::sync::atomic::Ordering::Relaxed) {
        ui.scroll_to_cursor(Some(egui::Align::Min));
    }
    let before = *n;
    let cores = logical_cores();
    let cap = if expert { cores } else { cores.min(THREADS_TESTED as usize) };
    let apply = |n: &mut u16, warn: &mut Option<(u16, u16)>, want: u16| {
        match thread_change(*n, want, expert) {
            ThreadChange::Keep => {}
            ThreadChange::Apply(v) => {
                *n = v;
                *warn = None;
            }
            ThreadChange::Warn { from, to } => *warn = Some((from, to)),
        }
    };
    ui.label(super::core_text::title()).on_hover_text(super::core_text::hover());
    if let Some((from, to)) = *warn {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(18.0);
            ui.add(egui::Label::new(RichText::new(t!("상세에서 정한 {a0}개가 바뀌어요", a0 = from)).color(p.accent)).wrap());
        });
        let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("바꾸기")), &[], Some(t!("그대로 두기")));
        if a.main {
            *n = to;
            *warn = None;
        } else if a.cancel {
            *warn = None;
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.add_space(18.0);
        if ui.radio(*n == 0, t!("자동 ({a0}개)", a0 = auto_threads())).clicked() {
            apply(n, warn, 0);
        }
        if ui.radio(*n != 0, t!("직접 정하기")).clicked() && *n == 0 {
            apply(n, warn, auto_threads() as u16);
        }
        if *n != 0 {
            // 숫자와 「/ N개」는 라디오와 같은 줄에 두면(큰 글씨·긴 언어) 라디오 글과 겹친다. 다음 줄에 둔다.
            widgets::wrap_for(ui, 10_000.0);
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                let over = !expert && (*n as usize) > cap;
                if over {
                    // 32를 넘는 값은 칸에 그대로 보여 주고, 줄여 보여서 만지자마자 덮이지 않게 함
                    ui.label(RichText::new(t!("{a0}개", a0 = *n)).strong());
                    ui.label(RichText::new(super::core_text::of_max(cap)).color(p.subtext));
                } else {
                    let mut v = (*n as usize).clamp(1, cap);
                    ui.add(egui::DragValue::new(&mut v).range(1..=cap));
                    ui.label(RichText::new(super::core_text::of_max(cap)).color(p.subtext));
                    if v > THREADS_TESTED as usize {
                        ui.label(RichText::new(super::core_text::over_tested()).small().strong().color(p.accent));
                    }
                    if v != *n as usize {
                        apply(n, warn, v as u16);
                    }
                }
            });
        }
    });
    // 이 PC 의 논리 코어 수 (모든 모드)
    ui.horizontal(|ui| {
        ui.add_space(18.0);
        ui.add(egui::Label::new(RichText::new(super::core_text::this_pc(cores, expert)).color(p.subtext)).wrap());
    });
    if *n > THREADS_TESTED && !expert && warn.is_none() {
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.add(egui::Label::new(RichText::new(super::core_text::capped(*n)).color(p.subtext)).wrap());
        });
    }
    *n != before
}



pub(super) const HELP_CLEAN: &str = "cleaninfo";
pub(super) const HELP_RECEIPT: &str = "faq";

/// 압축영수증 ⓘ 설명. 말투와 상관없이 해요체(앱 화면 규칙). 예전 합니다체 열쇠는 번역 목록에만 남아 있고 화면에는 쓰지 않음
pub(super) struct ReceiptInfo {
    summary: String,
    what_h: String,
    what: [&'static str; 4],
    how_h: String,
    how: [&'static str; 2],
    use_h: String,
    uses: [&'static str; 3],
    ex_h: String,
    ex: [&'static str; 3],
    warn_h: String,
    warn: [&'static str; 3],
}

pub(super) fn receipt_info() -> ReceiptInfo {
    ReceiptInfo {
        summary: t!("파일이 바뀌었는지 지문으로 확인해요").into(),
        what_h: t!("압축영수증이란").into(),
        what: [
            t!("압축영수증은 압축 파일의 지문(SHA-256)을 적어 둔 종이예요."),
            t!("파일이 한 글자만 바뀌어도 지문이 완전히 달라져요."),
            t!("압축영수증은 읽기 전용으로 저장돼요."),
            t!("압축 파일과 다른 곳(메일·휴대폰)에 따로 두면, 둘 다 바꿔치기하는 것도 알아챌 수 있어요."),
        ],
        how_h: t!("확인하는 방법").into(),
        how: [
            t!("확인하면 파일을 처음부터 다시 읽어 지문을 새로 계산하고 압축영수증과 비교해요."),
            t!("같으면 만든 때 그대로예요."),
        ],
        use_h: t!("사용법").into(),
        uses: [
            t!("압축영수증과 압축 파일을 함께 끌어다 놓아요."),
            t!("또는 압축 파일을 먼저 열고, 압축영수증을 끌어다 놓아요."),
            t!("압축영수증만 놓으면 같은 폴더에서 이름이 맞는 파일을 찾아요."),
        ],
        ex_h: t!("예) 배포할 때").into(),
        ex: [
            t!("프로그램을 배포할 때, 처음 올린 곳에 압축 파일과 압축영수증을 함께 올려요."),
            t!("누가 퍼 가서 바이러스를 넣거나 내용을 바꾸면, 크기가 같아도 지문이 달라져요."),
            t!("받은 사람이 처음 올린 곳의 압축영수증으로 확인하면 바뀐 걸 알 수 있어요."),
        ],
        warn_h: t!("주의").into(),
        warn: [
            t!("압축영수증은 처음 올린 곳에서 받으세요. 퍼 간 곳에 붙은 압축영수증은 조작한 파일에 맞게 바뀌었을 수 있어요."),
            t!("압축영수증은 바뀐 걸 알려 주지만, 바뀌는 것 자체를 막지는 못해요."),
            t!("지문이 같다는 건 만든 때 그대로라는 뜻이에요. 원래 파일이 안전하다는 뜻은 아니에요."),
        ],
    }
}

pub(super) fn receipt_info_text() -> String {
    let i = receipt_info();
    let mut s = String::new();
    let push = |s: &mut String, line: &str| {
        if !s.is_empty() {
            s.push('\n');
        }
        s.push_str(line);
    };
    push(&mut s, &i.summary);
    push(&mut s, "");
    push(&mut s, &i.what_h);
    for l in i.what { push(&mut s, l); }
    push(&mut s, "");
    push(&mut s, &i.how_h);
    for l in i.how { push(&mut s, l); }
    push(&mut s, "");
    push(&mut s, &i.use_h);
    for l in i.uses { push(&mut s, l); }
    push(&mut s, "");
    push(&mut s, &i.ex_h);
    for l in i.ex { push(&mut s, l); }
    push(&mut s, "");
    push(&mut s, &i.warn_h);
    for l in i.warn { push(&mut s, l); }
    s
}

fn receipt_chevron(ui: &mut egui::Ui, open: bool, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    let c = rect.center();
    let pts = if open {
        [c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 3.5)]
    } else {
        [c + egui::vec2(-2.0, -4.0), c + egui::vec2(-2.0, 4.0), c + egui::vec2(3.5, 0.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts.to_vec(), p.subtext, egui::Stroke::NONE));
}

/// 접으면 true 가 열린 상태. 작은 팝업에서만 접고, 사용법은 기본으로 연다.
fn receipt_info_header(ui: &mut egui::Ui, p: &Palette, title: &str, font: &egui::FontId, collapse: bool, salt: &str, default_open: bool) -> bool {
    ui.add_space(if collapse { 6.0 } else { 8.0 });
    let id = ui.id().with(salt);
    let mut open = if collapse { ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(default_open) } else { true };
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if collapse {
            receipt_chevron(ui, open, p);
        }
        ui.add(egui::Label::new(RichText::new(title).font(font.clone()).color(p.accent)).wrap());
    });
    if collapse {
        let r = ui.interact(row.response.rect, id.with("hit"), egui::Sense::click());
        if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if r.clicked() {
            open = !open;
            ui.ctx().data_mut(|d| d.insert_temp(id, open));
        }
    }
    ui.add_space(4.0);
    let rect = ui.available_rect_before_wrap();
    let y = ui.cursor().top();
    ui.painter().hline(rect.x_range(), y, egui::Stroke::new(1.0, p.border));
    ui.add_space(if collapse { 4.0 } else { 6.0 });
    open
}

fn receipt_info_lines(ui: &mut egui::Ui, p: &Palette, lines: &[&str], preview: bool) {
    let shown: &[&str] = if preview { lines.get(..1.min(lines.len())).unwrap_or(&[]) } else { lines };
    for (i, line) in shown.iter().enumerate() {
        if i > 0 {
            ui.add_space(3.0);
        }
        let col = if preview { p.subtext } else { p.text };
        // 작은 팝업에서도 말줄임 대신 줄바꿈. 길면 바깥 ScrollArea 가 담당.
        if preview {
            ui.indent("receipt-preview-pad", |ui| {
                ui.add(egui::Label::new(RichText::new(*line).color(col)).wrap());
            });
        } else {
            ui.add(egui::Label::new(RichText::new(*line).color(col)).wrap());
        }
    }
}

fn receipt_info_use_row(ui: &mut egui::Ui, p: &Palette, kind: u8, text: &str) {
    egui::Frame::new()
        .fill(p.stripe)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.set_min_height(22.0);
                match kind {
                    0 => {
                        // 파일+영수증 (기존 배지)
                        widgets::file_icon(ui, false, "zip", "a.zip");
                        widgets::file_icon(ui, false, "txt", "a.txt");
                    }
                    1 => {
                        // 연 압축 파일
                        widgets::file_icon(ui, true, "", "");
                    }
                    _ => {
                        widgets::file_icon(ui, false, "txt", "a.txt");
                    }
                }
                ui.add(egui::Label::new(RichText::new(text).color(p.text)).wrap());
            });
        });
}

/// 압축영수증 ⓘ 본문: 머리 한 줄, 굵은 절 제목, 짧은 줄, 사용법 카드, 부드러운 주의 상자
pub(super) fn receipt_info_body(ui: &mut egui::Ui) {
    let p = Palette::get(ui);
    let i = receipt_info();
    let body = egui::TextStyle::Body.resolve(ui.style());
    // 이 글꼴에는 굵은 모양이 없어서, 제목·머리 줄은 강조색 + 조금 큰 크기로 구분한다
    let lead = egui::FontId::new((body.size * 1.22).clamp(body.size + 2.0, body.size + 6.0), body.family.clone());
    let head = egui::FontId::new((body.size * 1.14).clamp(body.size + 1.5, body.size + 4.0), body.family);
    let max_h: f32 = ui.ctx().data(|d| d.get_temp(egui::Id::new("info-mark-max-h"))).unwrap_or(400.0);
    // 910×512 처럼 팝업이 짧으면 절을 접고, 사용법만 기본으로 연다
    let collapse = max_h < 300.0;
    ui.add(egui::Label::new(RichText::new(&i.summary).font(lead).color(p.accent)).wrap());

    if receipt_info_header(ui, &p, &i.what_h, &head, collapse, "what", false) {
        receipt_info_lines(ui, &p, &i.what, false);
    } else {
        receipt_info_lines(ui, &p, &i.what, true);
    }

    if receipt_info_header(ui, &p, &i.how_h, &head, collapse, "how", false) {
        receipt_info_lines(ui, &p, &i.how, false);
    } else {
        receipt_info_lines(ui, &p, &i.how, true);
    }

    if receipt_info_header(ui, &p, &i.use_h, &head, collapse, "use", true) {
        for (k, line) in i.uses.iter().enumerate() {
            if k > 0 {
                ui.add_space(5.0);
            }
            receipt_info_use_row(ui, &p, k as u8, line);
        }
    } else {
        receipt_info_lines(ui, &p, &i.uses, true);
    }

    if receipt_info_header(ui, &p, &i.ex_h, &head, collapse, "ex", false) {
        receipt_info_lines(ui, &p, &i.ex, false);
    } else {
        receipt_info_lines(ui, &p, &i.ex, true);
    }

    ui.add_space(10.0);
    let fill = widgets::soft_warn_fill(&p);
    let stroke = widgets::soft_warn_stroke(&p);
    let warn_id = ui.id().with("warn");
    let mut warn_open = if collapse { ui.ctx().data(|d| d.get_temp::<bool>(warn_id)).unwrap_or(false) } else { true };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, stroke))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            let row = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if collapse {
                    receipt_chevron(ui, warn_open, &p);
                }
                ui.add(egui::Label::new(RichText::new(&i.warn_h).font(head.clone()).color(p.accent)).wrap());
            });
            if collapse {
                let r = ui.interact(row.response.rect, warn_id.with("hit"), egui::Sense::click());
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if r.clicked() {
                    warn_open = !warn_open;
                    ui.ctx().data_mut(|d| d.insert_temp(warn_id, warn_open));
                }
            }
            ui.add_space(6.0);
            receipt_info_lines(ui, &p, &i.warn, collapse && !warn_open);
        });
    ui.add_space(4.0);
    if std::env::var_os("HZ_UI_RECEIPT_SCROLL").is_some() {
        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
    }
}

pub(super) fn receipt_info_mark(ui: &mut egui::Ui) -> egui::Response {
    widgets::info_mark_long_ui(ui, &receipt_info_text(), "receipt-info", receipt_info_body)
}

pub(super) fn is_receipt_check_notice(title: &str) -> bool {
    title == t!("압축영수증과 같아요")
        || hamsooni_zip::tone::is_receipt_differs_title(title)
        || title == t!("압축영수증 옆에 압축 파일이 없어요")
        || title == t!("읽을 수 없는 압축영수증이에요")
        || title == t!("압축영수증과 맞춰 보지 못했어요")
}

/// plan2 5: 「압축영수증」 고르기 (설정·압축 창). 0 끔·1 요약만·2 파일 목록·3 파일별 SHA-256. 도움말을 눌렀으면 true
pub(super) fn receipt_picker(ui: &mut egui::Ui, p: &Palette, level: &mut u8, names_hidden: bool, pw_locked: bool, ask: &mut Option<u8>, settings_note: bool) -> bool {
    let help = false;
    // 한 번만 내린다. load 로 남겨 두면 매 프레임 영수증 줄로 돌아가,
    // 같은 프로세스의 다음 시험이 메모·코어 수 줄에 휠로 닿지 못한다.
    if SCROLL_TO_RECEIPT.swap(false, std::sync::atomic::Ordering::Relaxed) {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    ui.horizontal(|ui| {
        ui.label(t!("압축영수증")).on_hover_text(t!("압축 파일 옆에 「이름.압축영수증.txt」를 만들어요: 만든 때·크기·SHA-256·형식·개수. PC 이름·전체 경로·암호는 적지 않아요. 내 기록용이에요"));
        let info = receipt_info_mark(ui);
        if OPEN_RECEIPT_INFO.load(std::sync::atomic::Ordering::Relaxed) {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&info));
        }
    });
    // 암호를 걸었으면 2·3 은 막혀 있어 실제로는 요약(1)으로 만든다 — 화면도 1 로 보이고, 2·3 을 누르면 경고 확인 창
    let shown = if pw_locked && *level >= 2 { 1 } else { *level };
    ui.horizontal_wrapped(|ui| {
        ui.add_space(18.0);
        for (v, label) in [(0u8, t!("만들지 않기")), (1, t!("요약만")), (2, t!("파일 목록 포함")), (3, t!("파일별 SHA-256 포함 (느려요)"))] {
            if ui.radio(shown == v, label).clicked() && shown != v {
                if pw_locked && v >= 2 {
                    *ask = Some(v);
                } else {
                    *level = v;
                }
            }
        }
    });
    if pw_locked && *level >= 2 {
        ui.add(egui::Label::new(RichText::new(t!("암호를 걸어서 압축영수증은 요약만 만들어요 (파일 목록·파일별 SHA-256은 막아 두었어요)")).color(p.subtext)).wrap());
    } else if settings_note && *level >= 2 {
        ui.add(egui::Label::new(RichText::new(t!("암호를 건 압축에서는 요약만 만들어요")).color(p.subtext)).wrap());
    } else if names_hidden && *level >= 2 {
        ui.add(egui::Label::new(RichText::new(t!("⚠ 압축영수증에는 파일 이름이 그대로 적혀요. 압축 파일과 함께 보내지 마세요")).color(p.danger)).wrap());
    }
    help
}

/// 암호 압축에 압축영수증 「파일 목록」·「파일별 SHA-256」을 켜려 할 때의 경고 (꾸밈 없이, 실행은 [그래도 적기], 취소는 회색). 켰으면 Some(true), 취소 Some(false)
pub(super) fn receipt_pw_confirm(ctx: &egui::Context, p: &Palette, v: u8) -> Option<bool> {
    let mut out = None;
    let mut open = true;
    widgets::dialog(ctx, t!("암호 압축의 압축영수증에 자세한 내용을 적을까요?"), 440.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
        ui.label(if v == 3 { t!("파일별 SHA-256 포함 (느려요)") } else { t!("파일 목록 포함") });
        ui.add(egui::Label::new(t!("압축영수증은 암호 없이 누구나 읽을 수 있는 글자 파일이에요.")).wrap());
        ui.add(egui::Label::new(t!("파일 이름이나 파일별 SHA-256만 있어도 압축 안에 어떤 파일이 들었는지 짐작할 수 있어요.")).wrap());
        ui.add(egui::Label::new(RichText::new(t!("압축영수증을 압축 파일과 함께 보내지 마세요.")).color(p.danger)).wrap());
        ui.add_space(6.0);
        let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("그래도 적기")), &[], Some(t!("취소")));
        if a.main {
            out = Some(true);
        }
        if a.cancel {
            out = Some(false);
        }
    }));
    if !open {
        out = Some(false);
    }
    out
}

/// 「압축 파일 정보 지우기」 고르기 (설정·압축 창 같이 씀): 큰 체크 하나(기본 꺼짐) + 켜면 지울 것 네 가지.
/// 켤 때 아무것도 안 골라져 있으면 모두 켬. 도움말 단추를 눌렀으면 true.
pub(super) fn clean_picker(ui: &mut egui::Ui, _p: &Palette, on: &mut bool, items: &mut hamsooni_zip::cleaninfo::CleanOpts) -> bool {
    let mut help = false;
    ui.horizontal(|ui| {
        let help_w = 28.0;
        let w = (ui.available_width() - help_w).max(80.0);
        ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            if widgets::on_off_row(ui, on, t!("압축 파일 정보 지우기")).on_hover_text(t!("켜면 보조 파일·시각·주석·사진 위치 중 지울 것을 골라요")).changed() && *on && !items.any() {
                *items = hamsooni_zip::cleaninfo::CleanOpts::ALL;
            }
        });
        if widgets::help_mark(ui, t!("도움말: 압축 파일 정보 지우기")).on_hover_text(t!("도움말: 압축 파일 정보 지우기")).clicked() {
            help = true;
        }
    });
    if !*on {
        return help;
    }
    ui.indent("clean_items", |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let rows: [(&mut bool, String, String); 4] = [
            (&mut items.side, t!("보조 파일 빼기").into(), t!("Thumbs.db·desktop.ini·~$·.~lock# 처럼 저절로 생긴 파일을 넣지 않아요").into()),
            (&mut items.time, t!("시각 정보 줄이기").into(), t!("수정 시각만 넣고 연 시각·만든 시각·시간대는 넣지 않아요").into()),
            (&mut items.comment, t!("주석·덧붙은 정보 지우기").into(), t!("파일을 넣을 때 원래 압축 파일의 주석(만든 사람·PC 이름 등)을 지워요").into()),
            (&mut items.gps, t!("사진 위치(GPS) 지우기").into(), t!("JPEG·PNG 의 위치만 사본에서 지우고, 원본 사진은 그대로 둬요").into()),
        ];
        for (v, name, desc) in rows {
            widgets::check(ui, v, name).on_hover_text(desc);
            ui.add_space(2.0);
        }
    });
    help
}




/// egui `strong()`은 이 앱에서 색만 바뀌고 굵은 글꼴이 없어요. 모드 카드와 같이 같은 글자를 가로로 한 픽셀 겹쳐 그려요.
/// 겹친 글자는 그물로 그려, 반 걸림·맞춤 검사가 글자 자리를 두 번 세지 않게 해요.
fn paint_fake_bold_offset(ui: &egui::Ui, pos: egui::Pos2, galley: std::sync::Arc<egui::Galley>, color: egui::Color32) {
    let px = 1.0 / ui.ctx().pixels_per_point().max(0.5);
    let shape = egui::Shape::galley(pos + egui::vec2(px, 0.0), galley, color);
    let prims = ui.ctx().tessellate(
        vec![egui::epaint::ClippedShape { clip_rect: ui.clip_rect(), shape }],
        ui.ctx().pixels_per_point(),
    );
    let painter = ui.painter();
    for prim in prims {
        if let egui::epaint::Primitive::Mesh(mesh) = prim.primitive {
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}

fn fake_bold_label(ui: &mut egui::Ui, text: &str, size: f32, color: egui::Color32) -> egui::Response {
    let resp = ui.label(RichText::new(text).size(size).color(color));
    let galley = egui::WidgetText::from(RichText::new(text).size(size).color(color))
        .into_galley(ui, Some(egui::TextWrapMode::Wrap), resp.rect.width().max(16.0), egui::TextStyle::Body);
    paint_fake_bold_offset(ui, resp.rect.min, galley, color);
    resp
}

fn help_collapsing_fake_bold(
    ui: &mut egui::Ui,
    id_salt: impl egui::AsIdSalt,
    title: &str,
    title_size: f32,
    color: egui::Color32,
    open: Option<bool>,
    default_open: bool,
    add_body: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    // 접기 머리글은 egui 가 줄바꿈 없이(Extend) 그려서, 긴 제목(도움말 de 「Mit mehreren Kernen …」)이
    // 칸 오른쪽 끝을 넘었어요. 제목이 한 줄로 칸 안에 들어가지 않으면 머리글을 직접 그려 칸 안에서 줄바꿈해요.
    {
        let avail = ui.available_rect_before_wrap();
        let text_x = avail.left() + ui.spacing().indent;
        let wrap_w = (avail.right() - text_x).max(16.0);
        let one = egui::WidgetText::from(RichText::new(title).size(title_size).color(color))
            .into_galley(ui, Some(egui::TextWrapMode::Extend), wrap_w, egui::TextStyle::Button);
        if one.size().x > wrap_w + 0.5 {
            return help_collapsing_wrapped(ui, id_salt, title, title_size, color, open, default_open, add_body);
        }
    }
    let r = egui::CollapsingHeader::new(RichText::new(title).size(title_size).color(color))
        .id_salt(id_salt)
        .default_open(default_open)
        .open(open)
        .show(ui, add_body);
    let header = &r.header_response;
    let text_x = header.rect.left() + ui.spacing().indent;
    let wrap_w = (header.rect.right() - text_x).max(16.0);
    let galley = egui::WidgetText::from(RichText::new(title).size(title_size).color(color))
        .into_galley(ui, Some(egui::TextWrapMode::Extend), wrap_w, egui::TextStyle::Button);
    let text_pos = egui::pos2(text_x, header.rect.center().y - galley.size().y / 2.0);
    paint_fake_bold_offset(ui, text_pos, galley, color);
    r.header_response
}

/// 제목이 칸보다 긴 도움말 접기 머리글. 펼침 단추는 그대로 두고, 제목은 칸 안에서 줄바꿈해 굵게 그려요.
#[allow(clippy::too_many_arguments)]
fn help_collapsing_wrapped(
    ui: &mut egui::Ui,
    id_salt: impl egui::AsIdSalt,
    title: &str,
    title_size: f32,
    color: egui::Color32,
    open: Option<bool>,
    default_open: bool,
    add_body: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let id = ui.make_persistent_id(id_salt);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, default_open);
    if let Some(o) = open {
        state.set_open(o);
    }
    let title_cell = std::cell::Cell::new(egui::Rect::NOTHING);
    let title_clicked = std::cell::Cell::new(false);
    let header = state.show_header(ui, |ui| {
        let wrap_w = ui.available_width().max(16.0);
        let galley = egui::WidgetText::from(RichText::new(title).size(title_size).color(color))
            .into_galley(ui, Some(egui::TextWrapMode::Wrap), wrap_w, egui::TextStyle::Button);
        let pad = ui.spacing().button_padding.y;
        let size = egui::vec2(galley.size().x, (galley.size().y + 2.0 * pad).max(ui.spacing().interact_size.y));
        let (rect, tresp) = ui.allocate_exact_size(size, egui::Sense::click());
        title_clicked.set(tresp.clicked());
        let text_pos = egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(text_pos, galley.clone(), color);
        paint_fake_bold_offset(ui, text_pos, galley, color);
        title_cell.set(rect);
        rect
    });
    let (_, head, _) = header.body(add_body);
    if title_clicked.get() && open.is_none() {
        let mut st = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, default_open);
        st.set_open(!st.is_open());
        st.store(ui.ctx());
    }
    let _ = title_cell;
    head.response
}

/// 도움말 본문 그리기: 줄마다 문단 사이를 띄우고, 한 줄에 붙은 긴 글은 문장마다 나눠 보여 준다 (hamsooni_zip::helpfmt)
fn help_body(ui: &mut egui::Ui, p: &Palette, body: &str) {
    use hamsooni_zip::helpfmt::{pieces, Piece};
    let body_size = ui.style().text_styles.get(&egui::TextStyle::Body).map(|f| f.size).unwrap_or(14.0);
    let mut first = true;
    for line in body.lines() {
        let ps = pieces(line);
        if ps.is_empty() {
            continue;
        }
        if !first {
            ui.add_space(HELP_PARA_GAP);
        }
        first = false;
        for (k, piece) in ps.iter().enumerate() {
            if k > 0 {
                ui.add_space(match piece {
                    Piece::Item(_) => 1.0,
                    _ => HELP_SENTENCE_GAP,
                });
            }
            match piece {
                Piece::Head(h) => {
                    fake_bold_label(ui, h, body_size, p.text);
                }
                Piece::Sentence(t) | Piece::Item(t) => {
                    let label = if t.contains('`') { egui::Label::new(code_line(ui, p, t)) } else { egui::Label::new(RichText::new(t).color(p.text)) };
                    if matches!(piece, Piece::Item(_)) {
                        ui.horizontal_top(|ui| {
                            ui.add_space(14.0);
                            ui.add(label.wrap());
                        });
                    } else {
                        ui.add(label.wrap());
                    }
                }
            }
        }
    }
}

/// 도움말: 줄(문단) 사이 / 한 문단 안 문장 사이 띄우기 (논리 점)
const HELP_PARA_GAP: f32 = 12.0;
const HELP_SENTENCE_GAP: f32 = 4.0;
const HELP_READABLE_LINE_FACTOR: f32 = 1.5;
const HELP_READABLE_TITLE_FACTOR: f32 = 1.12;
const HELP_READABLE_HEAD_GAP: f32 = 6.0;
const HELP_READABLE_BLOCK_GAP: f32 = 16.0;

/// 도움말 파일 (언어별). 없는 언어는 영어로.
const HELP_FILES: &[(&str, &str)] = &[
    ("ko", include_str!(concat!(env!("OUT_DIR"), "/help/ko.txt"))),
    ("en", include_str!(concat!(env!("OUT_DIR"), "/help/en.txt"))),
    ("zh-Hans", include_str!(concat!(env!("OUT_DIR"), "/help/zh-Hans.txt"))),
    ("zh-Hant", include_str!(concat!(env!("OUT_DIR"), "/help/zh-Hant.txt"))),
    ("ja", include_str!(concat!(env!("OUT_DIR"), "/help/ja.txt"))),
    ("es", include_str!(concat!(env!("OUT_DIR"), "/help/es.txt"))),
    ("de", include_str!(concat!(env!("OUT_DIR"), "/help/de.txt"))),
    ("fr", include_str!(concat!(env!("OUT_DIR"), "/help/fr.txt"))),
    ("ru", include_str!(concat!(env!("OUT_DIR"), "/help/ru.txt"))),
    ("pt", include_str!(concat!(env!("OUT_DIR"), "/help/pt.txt"))),
    ("vi", include_str!(concat!(env!("OUT_DIR"), "/help/vi.txt"))),
    ("id", include_str!(concat!(env!("OUT_DIR"), "/help/id.txt"))),
];

/// 지금 언어의 도움말: (아이디, 제목, 본문)
pub(super) fn help_sections() -> Vec<(&'static str, &'static str, String)> {
    let lang = hamsooni_zip::i18n::lang();
    let text = HELP_FILES.iter().find(|(c, _)| *c == lang).or_else(|| HELP_FILES.iter().find(|(c, _)| *c == "en")).map(|(_, t)| *t).unwrap_or("");
    parse_help(text, portable_help())
}

/// 도움말 글 → 항목들. `portable` 이 아니면 「%portable 」 줄은 빼고 「%store 」 줄을 쓰며, `portable` 이면 그 반대 (build.rs 도 판에 맞게 미리 거름)
pub(super) fn parse_help(text: &'static str, portable: bool) -> Vec<(&'static str, &'static str, String)> {
    let mut out: Vec<(&'static str, &'static str, String)> = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        let line = match (line.strip_prefix("%portable "), line.strip_prefix("%store ")) {
            (Some(rest), _) if portable => rest,
            (Some(_), _) => continue,
            (None, Some(rest)) if !portable => rest,
            (None, Some(_)) => continue,
            (None, None) => line,
        };
        if let Some(rest) = line.strip_prefix('@') {
            let (id, title) = rest.split_once(' ').unwrap_or((rest, rest));
            out.push((id, title, String::new()));
        } else if let Some(last) = out.last_mut() {
            if !last.2.is_empty() {
                last.2.push('\n');
            }
            last.2.push_str(line);
        }
    }
    out
}

/// 도움말의 무설치판 전용 줄을 보일까 (시험에서 HZ_FAKE_STORE 로 스토어판 흉내)
fn portable_help() -> bool {
    hamsooni_zip::edition::portable() && std::env::var_os("HZ_FAKE_STORE").is_none()
}

/// 번역 고지 (한국어 화면에서는 없음)
pub(super) fn mt_notice() -> Option<&'static str> {
    if hamsooni_zip::i18n::lang() == "ko" {
        return None;
    }
    Some(t!("만든 사람이 모르는 언어는 번역기를 써서 옮겼어요. 어색하거나 틀린 표현을 알려 주시면 고칠게요."))
}

/// 8: 도움말 줄의 `명령` 부분은 바탕색을 깔고 한 줄로 (명령 중간에서 줄이 바뀌지 않게 빈칸을 줄바꿈 없는 빈칸으로)
pub(super) fn code_line(ui: &egui::Ui, p: &Palette, line: &str) -> egui::text::LayoutJob {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    for (i, part) in line.split('`').enumerate() {
        if part.is_empty() {
            continue;
        }
        let code = i % 2 == 1;
        let text = if code { part.replace(' ', "\u{A0}") } else { part.to_string() };
        let mut f = egui::TextFormat { font_id: font.clone(), color: p.text, ..Default::default() };
        if code {
            f.background = ui.visuals().code_bg_color;
        }
        job.append(&text, 0.0, f);
    }
    job
}

/// 잠긴 구역 아래 작은 「 잠김」 표시
/// 상세 모드 「정리 찾기 세부 조정」. 큰 값은 빨간 줄만 (확인 창 없음), 범위는 lib 상한까지
pub(super) fn tidy_tune_picker(ui: &mut egui::Ui, p: &Palette, tn: &mut hamsooni_zip::tidy::Tune, enabled: bool) {
    use hamsooni_zip::tidy as td;
    ui.horizontal(|ui| {
        ui.label(RichText::new(t!("정리 찾기 세부 조정")).strong().color(p.text));
        widgets::info_mark(ui, t!("값을 올리면 오래 걸리거나 컴퓨터·네트워크가 느려질 수 있어요"));
    });
    let heavy = tn.heavy();
    let red = |ui: &mut egui::Ui, on: bool| {
        if on {
            ui.label(RichText::new(t!("오래 걸릴 수 있어요")).color(p.danger).small());
        }
    };
    ui.add_enabled_ui(enabled, |ui| {
        egui::Grid::new("tidy_tune").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            ui.label(t!("폴더 깊이"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut tn.depth).range(1..=td::TUNE_DEPTH_MAX).speed(0.1));
                red(ui, heavy[0]);
            });
            ui.end_row();
            ui.label(t!("찾을 압축 파일 최대 개수"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut tn.max_found).range(td::TUNE_MAX_MIN..=td::TUNE_MAX_MAX).speed(50.0).custom_formatter(|n, _| hamsooni_zip::model::local_count(n.round().max(0.0) as u64)).custom_parser(hamsooni_zip::model::parse_grouped_int));
                red(ui, heavy[1]);
            });
            ui.end_row();
            ui.label(t!("네트워크 읽기 속도"));
            ui.horizontal(|ui| {
                if ui.selectable_label(tn.net_slow, t!("천천히")).clicked() {
                    tn.net_slow = true;
                }
                if ui.selectable_label(!tn.net_slow, t!("보통")).clicked() {
                    tn.net_slow = false;
                }
                red(ui, heavy[2]);
            });
            ui.end_row();
            ui.label(t!("파일 하나 검사 제한 시간"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut tn.timeout_s).range(1..=td::TUNE_TIMEOUT_MAX).speed(0.1).suffix(t!("초")));
                red(ui, heavy[3]);
            });
            ui.end_row();
        });
        if *tn != td::Tune::default() && ui.small_button(t!("기본값으로")).clicked() {
            *tn = td::Tune::default();
        }
    });
    ui.label(RichText::new(t!("일반·쉬운 모드에서는 기본값(깊이 4 · 5,000개 · 천천히 · 2초)으로 찾아요")).small().color(p.subtext));
}

pub(super) fn expert_tune_picker(ui: &mut egui::Ui, p: &Palette, tn: &mut hamsooni_zip::expert::Tune, sched_ok: &mut bool, enabled: bool) {
    use hamsooni_zip::expert as ex;
    let note = |ui: &mut egui::Ui, text: &str| {
        ui.add(egui::Label::new(RichText::new(text).small().color(p.subtext)).wrap());
    };
    let warn = |ui: &mut egui::Ui, text: &str| {
        ui.add(egui::Label::new(RichText::new(text).small().color(p.danger)).wrap());
    };
    let name = |ui: &mut egui::Ui, text: &str| {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(text).strong()).wrap());
    };
    ui.add(egui::Label::new(RichText::new(t!("일반·쉬운 모드에서는 기본값을 써요")).color(p.subtext)).wrap());
    ui.add_enabled_ui(enabled, |ui| {
        name(ui, t!("7Z 최대 메모리"));
        ui.horizontal_wrapped(|ui| {
            let mut auto = tn.sevenz_mem_mb == 0;
            if ui.selectable_label(auto, t!("자동 (이 PC에 맞춤)")).clicked() {
                tn.sevenz_mem_mb = 0;
                auto = true;
            }
            if !auto {
                ui.add(egui::DragValue::new(&mut tn.sevenz_mem_mb).range(64..=ex::SEVENZ_MEM_MAX_MB).speed(16.0).suffix(" MB"));
            } else if ui.small_button(t!("직접 정하기")).clicked() {
                tn.sevenz_mem_mb = 512;
            }
        });
        if tn.sevenz_mem_mb > 0 && tn.sevenz_mem_mb < 256 {
            warn(ui, t!("너무 낮게 정하면 압축이 실패하거나 아주 느려질 수 있어요"));
        }
        name(ui, t!("풀기 확인: 큰 파일"));
        ui.add(egui::DragValue::new(&mut tn.confirm_big_gb).range(ex::CONFIRM_BIG_GB_MIN..=ex::CONFIRM_BIG_GB_MAX).speed(1.0).suffix(" GB"));
        note(ui, t!("이 크기 이상이면 풀기 전에 물어봐요"));
        name(ui, t!("풀기 확인: 많은 파일"));
        ui.add(egui::DragValue::new(&mut tn.confirm_many).range(ex::CONFIRM_MANY_MIN..=ex::CONFIRM_MANY_MAX).speed(1000.0).suffix(t!("개")).custom_formatter(|n, _| hamsooni_zip::model::local_count(n.round().max(0.0) as u64)).custom_parser(hamsooni_zip::model::parse_grouped_int));
        note(ui, t!("이 개수보다 많으면 풀기 전에 물어봐요"));
        name(ui, t!("창이 뒤에 있을 때 완료 알림"));
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::DragValue::new(&mut tn.notify_min_s).range(0..=ex::NOTIFY_MIN_S_MAX).speed(1.0).suffix(t!("초")));
            ui.label(t!("이상 걸린 작업만"));
        });
        note(ui, t!("창이 앞에 있거나, 이보다 짧은 작업은 알리지 않아요. 따로 계속 켜 두는 프로그램도 없어요."));
        name(ui, t!("미리 보기 창 최대 개수"));
        ui.add(egui::DragValue::new(&mut tn.preview_windows).range(ex::PREVIEW_WINDOWS_MIN..=ex::PREVIEW_WINDOWS_MAX).speed(0.1).suffix(t!("창")));
        if tn.preview_is_high() {
            let gb = hamsooni_zip::expert::ram_gb_text();
            warn(ui, &t!("기본은 4개예요. 늘리면 메모리를 더 쓸 수 있어요. 이 PC 메모리: {a0} GB.", a0 = gb));
        }
        name(ui, t!("영상 장면: 묻기 크기"));
        ui.add(egui::DragValue::new(&mut tn.video_thumb_mb).range(1..=hamsooni_zip::videothumb::SIZE_MB_MAX).speed(16.0).suffix(" MB"));
        note(ui, &t!("이 크기를 넘는 영상은 장면을 만들기 전에 물어봐요. 기본 {a0}, 최대 {a1}.", a0 = hamsooni_zip::model::unit_label(hamsooni_zip::videothumb::CONFIRM_MB_DEFAULT as u64, 2), a1 = hamsooni_zip::model::unit_label(4, 3)));
        if tn.video_thumb_mb > hamsooni_zip::videothumb::CONFIRM_MB_DEFAULT {
            warn(ui, &t!("기본({a0})보다 올리면 큰 영상을 잠깐 풀 때 시간과 디스크를 더 쓸 수 있어요.", a0 = hamsooni_zip::model::unit_label(hamsooni_zip::videothumb::CONFIRM_MB_DEFAULT as u64, 2)));
        }
        name(ui, t!("영상 장면: 기다릴 시간"));
        ui.add(egui::DragValue::new(&mut tn.video_thumb_s).range(1..=hamsooni_zip::videothumb::TIMEOUT_S_MAX).speed(0.2).suffix(t!("초")));
        note(ui, t!("윈도우가 장면을 만들 때까지 기다릴 시간이에요. 기본 3초, 최대 60초."));
        if tn.video_thumb_s > hamsooni_zip::videothumb::TIMEOUT_S_DEFAULT {
            warn(ui, t!("기본(3초)보다 늘리면 미리 보기가 더 오래 걸릴 수 있어요."));
        }
        name(ui, t!("문서 미리 보기 도우미"));
        widgets::on_off_row(ui, &mut tn.doc_preview, t!("별도 창에서 문서 미리 보기"));
        note(ui, t!("이미 깔린 미리 보기 프로그램만 별도 프로세스로 불러요. 매크로·실행 문서는 열지 않아요. 프로그램이 없으면 안내해요."));
        name(ui, t!("예약 성공 알림"));
        widgets::on_off_row(ui, sched_ok, t!("예약이 성공해도 알려 주기")).on_hover_text(t!("기본은 꺼져 있어요. 실패 알림은 띄워요."));
        tn.sched_ok_notify = *sched_ok;
        if (*tn != ex::Tune::default() || *sched_ok) && ui.small_button(t!("기본값으로")).clicked() {
            *tn = ex::Tune::default();
            *sched_ok = false;
        }
    });
}

/// 상세 모드에서 바꿔 둔 추가 세부 조정·정리 찾기가 기본값과 다를 때, 일반·쉬운 설정에 보여 줄 안내
pub(super) fn parked_mode_notes(ui: &mut egui::Ui, p: &Palette, s: &hamsooni_zip::settings::Settings) {
    if s.expert_tune.is_parked() || s.tidy_tune.is_parked() {
        let detail = parked_tune_detail(s);
        // ⓘ를 오른쪽에 먼저 놓고 안내는 남은 너비에서만 줄바꿈해, 긴 번역이 표시와 겹치지 않게 함
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            widgets::info_mark(ui, &detail);
            ui.add(egui::Label::new(RichText::new(t!("바꿔 둔 자세한 설정은 저장되어 있어요. 지금은 기본값으로 동작해요")).color(p.subtext)).wrap());
        });
    }
}

pub(super) fn mode_leave_expert_notice(s: &hamsooni_zip::settings::Settings) -> Option<Notice> {
    if !(s.expert_tune.is_parked() || s.tidy_tune.is_parked()) {
        return None;
    }
    Some(Notice {
        details: None,
        kind: NoticeKind::Info,
        title: t!("자세한 설정은 지금은 기본값으로 동작해요").into(),
        lines: vec![t!("다시 쓰려면 상세 모드로 바꾸세요").into()],
        reveal: None,
    })
}

pub(super) fn parked_tune_detail(s: &hamsooni_zip::settings::Settings) -> String {
    let row = |label: String, now: String, def: String| t!("{a0}: {a1} (기본: {a2})", a0 = label, a1 = now, a2 = def);
    let on_off = |v: bool| if v { t!("켜짐").to_string() } else { t!("꺼짐").to_string() };
    let mem = |v: u32| if v == 0 { t!("자동").to_string() } else { format!("{v} MB") };
    let mut lines = Vec::new();
    let ev = s.expert_tune.parked_items();
    if !ev.is_empty() {
        lines.push(t!("추가 세부 조정").to_string());
        for item in ev {
            use hamsooni_zip::expert::Parked::*;
            lines.push(match item {
                SevenzMemMb { now, default } => row(t!("7Z 최대 메모리").into(), mem(now), mem(default)),
                ConfirmBigGb { now, default } => row(t!("풀기 확인: 큰 파일").into(), format!("{now} GB"), format!("{default} GB")),
                ConfirmMany { now, default } => row(t!("풀기 확인: 많은 파일").into(), format!("{}{}", hamsooni_zip::model::local_count(now as u64), t!("개")), format!("{}{}", hamsooni_zip::model::local_count(default as u64), t!("개"))),
                NotifyMinS { now, default } => row(t!("창이 뒤에 있을 때 완료 알림").into(), format!("{now}{}", t!("초")), format!("{default}{}", t!("초"))),
                PreviewWindows { now, default } => row(t!("미리 보기 창 최대 개수").into(), format!("{now}{}", t!("창")), format!("{default}{}", t!("창"))),
                VideoThumbMb { now, default } => row(t!("영상 장면: 묻기 크기").into(), hamsooni_zip::model::unit_label(now as u64, 2), hamsooni_zip::model::unit_label(default as u64, 2)),
                VideoThumbS { now, default } => row(t!("영상 장면: 기다릴 시간").into(), format!("{now}{}", t!("초")), format!("{default}{}", t!("초"))),
                DocPreview { now, default } => row(t!("문서 미리 보기 도우미").into(), on_off(now), on_off(default)),
            });
        }
    }
    let tv = s.tidy_tune.parked_items();
    if !tv.is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(t!("정리 찾기 세부 조정").to_string());
        for item in tv {
            use hamsooni_zip::tidy::Parked::*;
            lines.push(match item {
                Depth { now, default } => row(t!("폴더 깊이").into(), now.to_string(), default.to_string()),
                MaxFound { now, default } => row(t!("찾을 압축 파일 최대 개수").into(), hamsooni_zip::model::local_count(now as u64), hamsooni_zip::model::local_count(default as u64)),
                NetSlow { now, default } => row(
                    t!("네트워크 읽기 속도").into(),
                    if now { t!("천천히").into() } else { t!("보통").into() },
                    if default { t!("천천히").into() } else { t!("보통").into() },
                ),
                TimeoutS { now, default } => row(t!("파일 하나 검사 제한 시간").into(), format!("{now}{}", t!("초")), format!("{default}{}", t!("초"))),
            });
        }
    }
    lines.join("\n")
}

pub(super) fn lock_tag(ui: &mut egui::Ui, p: &Palette, on: bool) {
    if on {
        ui.label(RichText::new(t!("🔒 잠겨 있어요 (설정 잠금)")).color(p.subtext).small());
    }
}

#[cfg(test)]
mod help_tests {
    /// 모든 언어의 도움말이 한국어와 같은 항목(@아이디)을 같은 순서로 갖는지
    #[test]
    fn every_help_file_has_the_same_sections() {
        let ids = |t: &str| t.lines().filter_map(|l| l.strip_prefix('@')).map(|l| l.split(' ').next().unwrap_or("").to_string()).collect::<Vec<_>>();
        let ko = ids(super::HELP_FILES[0].1);
        assert!(ko.len() >= 12);
        assert_eq!(super::HELP_FILES.len(), 12);
        for (code, text) in super::HELP_FILES {
            assert_eq!(ids(text), ko, "{code}");
            assert!(!text.contains("Hamster Zip") && !text.contains("Hamster Soft"), "{code}");
        }
    }

    /// 설명 줄이기: 창에서 풍선 도움말·? 단추로 옮긴 설명은 12개 언어 도움말 「화면 속 설명 모음」에 빠짐없이 있어야 함
    pub(crate) const MOVED_TO_TOOLTIP: &[&str] = &[
        "풀고 나면 파일마다 성공·실패·건너뜀과 이유를 보여 줘요",
        "켜면 보조 파일·시각·주석·사진 위치 중 지울 것을 골라요",
        "Thumbs.db·desktop.ini·~$·.~lock# 처럼 저절로 생긴 파일을 넣지 않아요",
        "수정 시각만 넣고 연 시각·만든 시각·시간대는 넣지 않아요",
        "파일을 넣을 때 원래 압축 파일의 주석(만든 사람·PC 이름 등)을 지워요",
        "JPEG·PNG 의 위치만 사본에서 지우고, 원본 사진은 그대로 둬요",
        "ZIP·7Z 를 만들 때 여러 파일을 동시에 압축해요. 끄면 코어 하나만 써요",
        "코어를 많이 쓸수록 빨라지지만, 압축하는 동안 PC 가 느려질 수 있어요. 결과 파일은 코어 수와 상관없이 같아요",
        "압축 파일 옆에 「이름.압축영수증.txt」를 만들어요: 만든 때·크기·SHA-256·형식·개수. PC 이름·전체 경로·암호는 적지 않아요. 내 기록용이에요",
        "만든 파일을 끝까지 풀어 보며 확인하고 SHA-256 도 계산해요. ZIP 은 1 GB에 몇 초 더 걸려요",
        "사진·동영상·압축 파일처럼 더 줄지 않는 파일은 압축하지 않고 넣어서 빨라져요",
        "끄면 기다릴 때나 다 끝났을 때도 평범한 말로 보여 줘요. 경고·확인·오류는 평범한 말이에요",
        "단추에 이름을 글자로 써서 보여 줘요",
        "작은 그림 단추만 보여 줘요. 마우스를 올리면 이름이 떠요",
        "자동 풀기 exe 로 만들기 (받는 사람이 아무 프로그램 없이 더블클릭으로 풀어요 · 약 10 MB가 더 늘어요)",
        "파일 하나가 10 MB를 넘으면 대용량 첨부로 바뀌는 메일이에요. 조각을 9 MB로 만들어 일반 첨부로 보내요",
        "메일은 첨부 파일을 보낼 때 약 1.37배로 부풀려요.\n아웃룩은 보통 20 MB, 지메일은 보통 25 MB라서, 둘 다 들어가게 한 조각을 13 MB로 만들어요",
        "암호는 저장하지 않고, 이번 실행 동안 메모리에만 두었다가 지워요",
        "문제가 생겨 멈추거나 꺼질 때만 진단 파일 1개를 저장해요.",
        "(파일 이름·경로는 들어가지 않고, 네트워크로는 보내지 않아요)",
        "이 프로그램은 7-Zip, unRAR 등 오픈소스 구성 요소를 써요. 이 고지를 열어도 기능이나 속도는 그대로예요.",
        "파일 연결은 기본으로 꺼 둬요. 켠 항목은 완전 제거로 모두 되돌릴 수 있어요 (관리자 권한 필요 없음).",
        "이름만 보고 알려 드려요. 파일 내용은 읽지 않아요. 보이지 않는 글자는 [U+202E], 긴 빈칸은 [U+0020×6]처럼 드러내 보여 줘요",
        "ZIP 을 만들 때 이름을 한국 윈도우 옛 방식으로 저장해요. 기본은 UTF-8 이에요.",
    ];

    #[test]
    fn moved_explanations_are_in_help_in_every_language() {
        for (code, help) in super::HELP_FILES {
            let sec: String = help.lines().skip_while(|l| !l.starts_with("@screeninfo ")).skip(1).take_while(|l| !l.starts_with('@')).collect::<Vec<_>>().join("\n");
            assert!(!sec.is_empty(), "{code}: 「화면 속 설명 모음」 없음");
            let map: std::collections::HashMap<&str, &str> = hamsooni_zip::i18n::FILES.iter().find(|(c, _)| c == code).map(|(_, t)| hamsooni_zip::i18n::parse(t).into_iter().collect()).unwrap_or_default();
            for k in MOVED_TO_TOOLTIP {
                if !hamsooni_zip::i18n::KEYS.lines().any(|l| l == *k) {
                    continue;
                }
                let want = map.get(k).copied().unwrap_or(k);
                assert!(sec.contains(want), "{code}: 도움말에 없음: {k}");
            }
        }
    }

    /// 「업데이트와 보안」은 포터블판에만 있다 — 12개 언어 모두 GitHub·6개월·「새 집」 안내가 있고, 스토어판 도움말에는 항목 자체가 없다
    #[cfg(not(feature = "store"))]
    #[test]
    fn updates_and_security_section_in_every_language() {
        for (code, text) in super::HELP_FILES {
            let secs = super::parse_help(text, true);
            let body = secs.iter().find(|(id, _, _)| *id == "security").map(|(_, _, b)| b.clone()).unwrap_or_default();
            assert!(body.lines().count() >= 6, "{code}: 「업데이트와 보안」 항목이 없거나 짧음");
            assert!(body.contains("GitHub") && body.contains("Microsoft Store"), "{code}: 공식 출처 두 곳");
            assert!(body.contains('6'), "{code}: 6개월");
            assert!(!body.contains("%portable") && !body.contains("%store"), "{code}");
            assert!(!text.lines().any(|l| l.starts_with("%store ")), "{code}: 포터블판 도움말에 스토어 줄이 섞임");
        }
        let ko = super::parse_help(super::HELP_FILES[0].1, true).into_iter().find(|(id, _, _)| *id == "security").map(|(_, _, b)| b).unwrap();
        assert!(ko.contains("무설치판") && ko.contains("「새 집」") && ko.contains("공식 배포처"));
    }

    /// 스토어판 도움말에는 포터블 전용 항목·말이 없고, 설치·제거는 스토어 안내로 바뀐다 (12개 언어)
    #[cfg(feature = "store")]
    #[test]
    fn store_help_has_no_portable_content_in_every_language() {
        for (code, text) in super::HELP_FILES {
            assert!(!text.lines().any(|l| l.starts_with("%portable ")), "{code}: 스토어판 도움말에 포터블 줄이 남음");
            let secs = super::parse_help(text, false);
            for gone in ["security", "win11menu"] {
                assert!(secs.iter().all(|(id, _, _)| *id != gone), "{code}: 스토어판에 {gone} 항목");
            }
            let ctx = secs.iter().find(|(id, _, _)| *id == "context").map(|(_, _, b)| b.clone()).unwrap_or_default();
            assert!(ctx.lines().count() >= 3 && ctx.contains("Microsoft Store") && ctx.contains("11"), "{code}: 스토어판 오른쪽 클릭 메뉴 안내");
            assert!(!ctx.contains("%store") && !ctx.to_lowercase().contains("developer"), "{code}");
            let install = secs.iter().find(|(id, _, _)| *id == "install").map(|(_, _, b)| b.clone()).unwrap_or_default();
            assert!(install.contains("Microsoft Store"), "{code}: 설치·제거는 스토어 안내");
            assert!(!install.contains("%store"), "{code}");
        }
        let ko: String = super::parse_help(super::HELP_FILES[0].1, false).into_iter().map(|(_, t, b)| format!("{t}\n{b}")).collect::<Vec<_>>().join("\n");
        for bad in ["GitHub", "새 집", "무설치", "포터블", "설치하기", "SmartScreen", "PC 보호", "코드 서명", "더 많은 옵션 표시", "완전 제거", "시작 프로그램"] {
            assert!(!ko.contains(bad), "스토어판 도움말에 금지된 말: {bad}");
        }
    }
}


#[cfg(test)]
mod mode_convention_tests {
    use std::fs;
    use std::path::PathBuf;

    fn src(rel: &str) -> String {
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap()
    }

    fn fn_body<'a>(src: &'a str, name: &str) -> &'a str {
        let key = format!("fn {name}");
        let start = src.find(&key).unwrap_or_else(|| panic!("{name} 이 있어야 해요"));
        let rest = &src[start..];
        // 다음 같은 단의 fn 또는 impl 끝 주석 구분선
        let mut end = rest.len();
        for (i, line) in rest.lines().enumerate() {
            if i == 0 {
                continue;
            }
            if line.starts_with("    fn ") || line.starts_with("    pub(") || line.starts_with("    // ----") {
                end = rest.lines().take(i).map(|l| l.len() + 1).sum();
                break;
            }
        }
        &rest[..end]
    }

    /// 시안: 모드를 물을 때 「언어 › 모드 › 테마 › 파일 연결 › 이용 조건」 다섯 단계, 모드는 언어 다음 따로 한 쪽
    #[test]
    fn first_run_mode_choice_is_its_own_step_after_language() {
        let mut fr = super::FirstRun { step: 0, assoc: vec![], imported: None, ask_mode: true, mode_page: false };
        assert_eq!(fr.steps(), &["언어", "모드", "테마", "파일 연결", "이용 조건"]);
        assert_eq!((fr.step, fr.mode_page, fr.shown_index()), (0, false, 0), "처음은 언어 쪽");
        fr.go_next();
        assert_eq!((fr.step, fr.mode_page, fr.shown_index()), (0, true, 1), "언어 다음은 모드 쪽");
        fr.go_next();
        assert_eq!((fr.step, fr.mode_page, fr.shown_index()), (1, false, 2), "모드 다음은 테마");
        fr.go_back();
        assert_eq!((fr.step, fr.mode_page, fr.shown_index()), (0, true, 1), "테마에서 이전은 모드 쪽");
        fr.go_back();
        assert_eq!((fr.step, fr.mode_page, fr.shown_index()), (0, false, 0), "모드에서 이전은 언어 쪽");
        for _ in 0..4 {
            fr.go_next();
        }
        assert_eq!((fr.step, fr.shown_index()), (3, 4), "마지막은 이용 조건 (5/5)");
        // 모드를 묻지 않으면(설정 파일이 이미 있음) 예전 네 단계 그대로
        let mut old = super::FirstRun { step: 0, assoc: vec![], imported: None, ask_mode: false, mode_page: false };
        assert_eq!(old.steps(), &super::STEPS);
        old.go_next();
        assert_eq!((old.step, old.mode_page, old.shown_index()), (1, false, 1), "모드를 안 물으면 언어 다음은 바로 테마");
        old.go_back();
        assert_eq!((old.step, old.shown_index()), (0, 0));
    }

    /// 첫 실행·설정·보기 메뉴의 모드 이름과 개수가 같음. 선택은 지금 모드와 같은지로 함
    #[test]
    fn first_run_settings_and_mode_menu_use_the_same_three_mode_names() {
        let batch = src("src/app/batch3.rs");
        let pick = fn_body(&batch, "first_mode_pick");
        for name in ["쉬운 모드", "일반 모드", "상세 모드"] {
            assert!(
                pick.contains(&format!("t!(\"{name}\")")),
                "첫 실행에 {name}이 있어야 해요"
            );
        }
        assert!(!pick.contains("쉽게 쓸래요"), "첫 실행에 옛 이름 쉽게 쓸래요가 있으면 안 돼요");
        assert!(!pick.contains("자세히 볼래요"), "첫 실행에 옛 이름 자세히 볼래요가 있으면 안 돼요");
        assert!(
            pick.contains("self.settings.mode == v"),
            "첫 실행 선택은 지금 모드와 같은지로 해야 해요"
        );
        assert!(
            !pick.contains("is_easy()"),
            "첫 실행 선택이 is_easy 비교면 상세 모드가 일반으로 보여요"
        );

        let settings = fn_body(&batch, "settings_mode_row");
        for name in ["쉬운", "일반", "상세"] {
            assert!(
                settings.contains(&format!("t!(\"{name}\")")),
                "설정 단추에 짧은 이름 {name}이 있어야 해요"
            );
        }
        for name in ["쉬운 모드", "일반 모드", "상세 모드"] {
            assert!(
                settings.contains(&format!("t!(\"{name}\")")),
                "설정 단추 설명에는 전체 이름 {name}이 있어야 해요"
            );
        }
        assert!(
            !fn_body(&batch, "settings_nav_labels").contains("SettingsPage::Mode"),
            "모드 고르기는 왼쪽 목록 칸이 아니어야 해요"
        );

        let mode_row = fn_body(&batch, "settings_mode_row");
        assert!(
            mode_row.contains("widgets::mode_choice")
                && mode_row.contains("ModeKind::Easy")
                && mode_row.contains("ModeKind::Normal")
                && mode_row.contains("ModeKind::Expert"),
            "모드 단추는 글자 왼쪽 햄스터 그림과 함께 mode_choice 를 써야 해요"
        );
        assert!(
            !mode_row.contains(", None)"),
            "모드 단추에 그림을 빼 두면 안 돼요"
        );

        let easy = src("src/app/easy.rs");
        let menu = fn_body(&easy, "mode_menu");
        for name in ["쉬운 모드", "일반 모드", "상세 모드"] {
            assert!(
                menu.contains(&format!("t!(\"{name}\")")),
                "보기 메뉴에 {name}이 있어야 해요"
            );
        }
        assert!(
            !menu.contains("if old == UiMode::Expert"),
            "보기 메뉴에서 상세 모드를 숨기면 안 돼요"
        );
    }
}



#[cfg(test)]
mod toggle_convention_tests {
    use std::fs;
    use std::path::PathBuf;

    fn src(rel: &str) -> String {
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap()
    }

    fn between<'a>(src: &'a str, start: &str, end: &str) -> &'a str {
        let i = src.find(start).unwrap_or_else(|| panic!("{start} 이 있어야 해요"));
        let rest = &src[i..];
        let j = rest.find(end).unwrap_or(rest.len());
        &rest[..j]
    }

    /// 켜고 끄는 항목은 토글. 여러 개 고르기는 체크 상자
    #[test]
    fn on_off_options_use_toggles_not_checkboxes() {
        let batch = src("src/app/batch3.rs");
        let keep = between(&batch, "fn keep_picker", "fn fast_picker");
        assert!(keep.contains("on_off_row"), "keep_picker 은 켜기/끄기 줄이어야 해요");
        assert!(!keep.contains("widgets::check"), "keep_picker 에 체크 상자가 있으면 안 돼요");
        let fast = between(&batch, "fn fast_picker", "fn threads_picker");
        assert!(fast.contains("on_off_row"), "fast_picker 은 켜기/끄기 줄이어야 해요");
        assert!(!fast.contains("widgets::check"), "fast_picker 에 체크 상자가 있으면 안 돼요");
        let clean = between(&batch, "fn clean_picker", "const HELP_FILES");
        assert!(
            clean.contains("on_off_row") && clean.contains("t!(\"압축 파일 정보 지우기\")"),
            "정보 지우기 켜짐/꺼짐은 토글이어야 해요"
        );
        assert!(clean.contains("widgets::check"), "지울 항목은 체크 상자여야 해요");
        assert!(
            clean.contains("help_mark") && !clean.contains(r#"small_button("?")"#),
            "정보 지우기 도움말은 ⓘ 여야 해요"
        );

        let lang = between(&batch, "fn lang_picker", "fn first_run_window");
        assert!(
            lang.contains("RectAlign::BOTTOM_START") && lang.contains("RectAlign::TOP_START") && lang.contains("align_alternatives"),
            "언어 목록은 단추 아래·위에만 열려야 해요"
        );
        assert!(
            lang.contains("ScrollStyle::solid") && lang.contains("AlwaysVisible"),
            "언어 목록에 아래가 더 있다는 스크롤 막대가 보여야 해요"
        );
        assert!(!lang.contains("ComboBox"), "언어 목록은 왼쪽으로 뒤집히는 ComboBox 를 쓰면 안 돼요");

        let compress = src("src/app/compress_ui.rs");
        assert!(!compress.contains(r#"small_button("?")"#), "압축 창 도움말은 ⓘ 여야 해요");
        assert!(
            compress.contains("on_off_row(ui, &mut pc.use_pw")
                && (compress.contains("on_off_row(ui, &mut verify") || compress.contains("on_off_row_column(ui, &mut verify")),
            "압축 창의 암호 걸기·검사하기는 토글이어야 해요"
        );
        assert!(
            !compress.contains("widgets::check(ui, &mut pc.use_pw") && !compress.contains("widgets::check(ui, &mut verify"),
            "압축 창의 암호 걸기·검사하기에 체크 상자가 있으면 안 돼요"
        );

        let sched = src("src/app/schedule_ui.rs");
        let form = between(&sched, "fn form(", "fn clock_edit");
        assert!(
            form.contains("&mut f.on_battery") && form.contains("&mut f.wake"),
            "예약 폼에 배터리·잠자기 실행이 있어야 해요"
        );
        assert!(
            (form.contains("on_off_row") || form.contains("on_off_switch"))
                && (form.contains("&mut f.on_battery") && form.contains("&mut f.wake")),
            "예약 폼의 배터리·잠자기 실행은 토글이어야 해요"
        );
        assert!(
            !form.contains("widgets::check(ui, &mut f.on_battery")
                && !form.contains("widgets::check(ui, &mut f.wake"),
            "예약 폼의 배터리·잠자기 실행에 체크 상자가 있으면 안 돼요"
        );
    }

    /// 설정은 왼쪽 목록(좁으면 위 목록)으로 칸을 나눔
    #[test]
    fn settings_window_uses_a_page_list() {
        let batch = src("src/app/batch3.rs");
        let win = between(&batch, "fn settings_window", "fn settings_nav_labels");
        assert!(win.contains("settings_nav_labels") && win.contains("settings_page_body"), "설정 창이 목록과 본문으로 나뉘어야 해요");
        assert!(win.contains("settings_mode_row"), "모드 고르기는 창 위에 고정되어야 해요");
        assert!(win.contains("ArrowDown") && win.contains("ArrowUp"), "목록에서 위·아래 키로 칸을 옮겨야 해요");
        let jumps = between(&batch, "fn apply_settings_jumps", "fn settings_page_body");
        assert!(jumps.contains("SettingsPage::Tidy") && jumps.contains("SettingsPage::Language") && jumps.contains("SettingsPage::Save") && jumps.contains("SettingsPage::Compress"), "정리·언어·저장 위치·압축 바로가기가 있어야 해요");
    }
}

#[cfg(test)]
mod swatch_a11y_tests {
    use super::*;

    /// 테마 색 견본은 화면에 그린 색 이름이 화면 읽기 트리에도 있고, 고른 것만 선택됨으로 표시된다.
    #[test]
    fn theme_swatches_have_accesskit_names_and_selected_state() {
        // 화면 언어는 프로세스 전체 값이라, 언어를 바꾸는 다른 시험과 겹치지 않게 잠그고 언어를 고정한다
        // (전체 시험에서 「Pink 없음: [Burgundy, White, 핑크, 블루, …]」처럼 언어가 섞여 실패했음)
        let _g = crate::app::state_tests::env_lock();
        hamsooni_zip::i18n::set_lang("ko");
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut out = None;
        for _ in 0..2 {
            if let Some(mut o) = out.take() {
                let o: &mut egui::FullOutput = &mut o;
                o.textures_delta.clear();
            }
            out = Some(ctx.run_ui(Default::default(), |ui| {
                for t in ThemeColor::ALL {
                    let _ = swatch(ui, t, false, t == ThemeColor::Pink);
                }
            }));
        }
        let mut out = out.expect("frame");
        out.textures_delta.clear();
        let u = out.platform_output.accesskit_update.take().expect("접근성 트리");
        let mut names = Vec::new();
        let mut selected = Vec::new();
        for (_, n) in &u.nodes {
            let label = n.label().or(n.value()).unwrap_or("");
            if label.is_empty() {
                continue;
            }
            names.push(label.to_string());
            if n.toggled() == Some(egui::accesskit::Toggled::True) {
                selected.push(label.to_string());
            }
        }
        for t in ThemeColor::ALL {
            let want = hamsooni_zip::i18n::tr(t.label());
            assert!(names.iter().any(|s| s == want), "{want} 없음: {names:?}");
        }
        assert_eq!(selected, vec![hamsooni_zip::i18n::tr(ThemeColor::Pink.label()).to_string()], "고른 색만 선택됨이어야 해요: {selected:?}");
    }
}

