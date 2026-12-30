//! 직접 그린 작은 위젯들: 햄순이(도트 햄스터), 파일 아이콘(확장자 라벨), 둥근 버튼.
use std::cell::Cell;
use crate::theme::Palette;
use hamsooni_zip::t;
use eframe::egui::{self, vec2, Align, Color32, CornerRadius, FontId, Layout, Rect, RichText, Ui};

/// 햄순이: 도트(픽셀아트) 햄스터. 최근접(nearest) 필터 + 화면 픽셀에 딱 맞는 정수 배율이라 어떤 배율(DPI)에서도 도트가 뭉개지지 않는다.
/// `size` 는 원하는 한 변 길이(포인트). 실제 크기는 가장 가까운 정수 배율로 맞춘다.
pub fn hamster(ui: &mut Ui, size: f32) -> egui::Response {
    hamster_sense(ui, size, egui::Sense::hover())
}

/// 누를 수 있는 로고 (정보 창 숨은 그림)
pub fn hamster_sense(ui: &mut Ui, size: f32, sense: egui::Sense) -> egui::Response {
    // 고해상도 로고를 LINEAR 로 그려 150% DPI 에서도 선명하게. 좌표는 픽셀에 맞춘다.
    let ppp = ui.ctx().pixels_per_point();
    let px = (size * ppp).round().max(1.0);
    let (tex, _n) = crate::mascot::texture(ui.ctx(), px < 40.0);
    let pts = px / ppp;
    let (rect, resp) = ui.allocate_exact_size(vec2(pts, pts), sense);
    let snapped = egui::pos2((rect.min.x * ppp).round() / ppp, (rect.min.y * ppp).round() / ppp);
    let rect = Rect::from_min_size(snapped, vec2(pts, pts));
    ui.painter().image(tex.id(), rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    resp
}

/// 화면에 경로를 그릴 때 씀. 구분 글자(`\\`)는 역슬래시로 보이게 한 글꼴을 씀. 저장된 경로는 바꾸지 않음.
pub fn path_rich(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).family(crate::theme::path_family())
}

/// 경로 입력 칸·본문 크기에 맞춘 경로 글꼴
pub fn path_font_id(ui: &Ui) -> FontId {
    FontId::new(egui::TextStyle::Body.resolve(ui.style()).size, crate::theme::path_family())
}

/// 글에 윈도우 경로 구분 글자(`\\`)가 있으면 경로 글꼴을 씀 (화면만).
pub fn rich_for_maybe_path(text: impl Into<String>) -> RichText {
    let s = text.into();
    if s.contains('\\') {
        path_rich(s)
    } else {
        RichText::new(s)
    }
}

fn ext_color(ext: &str, dark: bool) -> Color32 {
    let (r, g, b) = match ext {
        "zip" | "7z" | "rar" | "tar" | "gz" | "zst" | "xz" | "bz2" => (244, 114, 160),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "heic" => (150, 120, 235),
        "txt" | "md" | "log" | "csv" | "ini" | "json" | "xml" | "yaml" | "yml" | "toml" => (120, 144, 168),
        "rs" | "py" | "js" | "ts" | "c" | "cpp" | "h" | "java" | "go" | "cs" | "html" | "css" | "sh" | "bat" => (70, 178, 130),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "mp4" | "mkv" | "avi" | "mov" | "webm" => (250, 150, 80),
        "doc" | "docx" | "hwp" | "hwpx" | "pdf" | "xls" | "xlsx" | "ppt" | "pptx" => (84, 150, 236),
        "exe" | "dll" | "msi" | "sys" => (226, 92, 92),
        _ => (160, 152, 176),
    };
    let c = Color32::from_rgb(r, g, b);
    if dark { c.gamma_multiply(0.9) } else { c }
}

/// 파일/폴더 아이콘 (28x20). 파일은 확장자 라벨이 들어간 둥근 배지. 분할 조각은 같은 색에 작은 1/n 표시.
pub fn file_icon(ui: &mut Ui, is_dir: bool, ext: &str, name: &str) {
    let p = Palette::get(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 20.0), egui::Sense::hover());
    // 윈도우 아이콘이 있으면 그것을 (분할 조각은 1/n 배지를 유지하려고 늘 배지)
    let split = !is_dir && hamsooni_zip::source::name_is_split_volume(name);
    if !split && ui.is_rect_visible(rect) {
        if let Some(tex) = crate::sysicon::get(ui.ctx(), is_dir, ext) {
            let r = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
            ui.painter().image(tex.id(), r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            return;
        }
    }
    let painter = ui.painter();
    if is_dir {
        let tab = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(11.0, 6.0));
        painter.rect_filled(tab, CornerRadius::same(3), p.folder);
        let body = Rect::from_min_max(rect.min + vec2(1.0, 4.0), rect.max - vec2(1.0, 1.0));
        painter.rect_filled(body, CornerRadius::same(4), p.folder.gamma_multiply(1.0));
        painter.rect_filled(
            Rect::from_min_max(body.min + vec2(0.0, 3.0), body.max),
            CornerRadius::same(4),
            Color32::from_white_alpha(40),
        );
    } else {
        let col = ext_color(ext, p.dark);
        let body = if split { rect.shrink2(vec2(1.0, 1.5)) } else { rect.shrink2(vec2(1.0, 0.0)) };
        painter.rect_filled(body, CornerRadius::same(6), col);
        let label: String = ext.chars().take(4).collect::<String>().to_uppercase();
        let label = if label.is_empty() { "·".to_string() } else { label };
        let text_pos = if split { body.center() - vec2(0.0, 2.0) } else { rect.center() };
        painter.text(
            text_pos,
            egui::Align2::CENTER_CENTER,
            label,
            FontId::proportional(if ext.chars().count() > 3 { 8.0 } else { 9.5 }),
            Color32::WHITE,
        );
        if split {
            let badge = Rect::from_min_size(
                egui::pos2(rect.max.x - 16.0, rect.max.y - 9.0),
                vec2(15.0, 9.0),
            );
            painter.rect_filled(badge, CornerRadius::same(3), Color32::from_rgba_unmultiplied(30, 24, 40, 230));
            painter.text(badge.center(), egui::Align2::CENTER_CENTER, "1/n", FontId::proportional(7.0), Color32::WHITE);
        }
    }
}

/// 분홍색 주 버튼
pub fn primary_button(text: impl Into<String>) -> egui::Button<'static> {
    let p = Palette::of(crate::theme::is_dark());
    egui::Button::new(egui::RichText::new(text.into()).color(p.on_accent()).strong())
        .fill(p.accent)
        .corner_radius(CornerRadius::same(10))
}

/// 빨간 위험 단추 (지우기·초기화·완전 제거처럼 돌이키기 어려운 일)
pub fn danger_button(text: impl Into<String>) -> egui::Button<'static> {
    let p = Palette::of(crate::theme::is_dark());
    egui::Button::new(egui::RichText::new(text.into()).color(Color32::WHITE).strong())
        .fill(p.danger)
        .corner_radius(CornerRadius::same(10))
}

/// 회색 취소·닫기 단추. 분홍·빨강을 쓰지 않음.
pub fn cancel_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(text.into()).corner_radius(CornerRadius::same(10))
}

/// 대화상자 구역과 구역 사이 최소 간격. 같은 구역 안 줄 간격보다 분명히 큼.
pub fn section_min_gap(ui: &Ui) -> f32 {
    (ui.spacing().item_spacing.y * 2.5).max(10.0)
}

fn last_sep_key(ui: &Ui) -> egui::Id {
    egui::Id::new("hz-last-sep").with(ui.layer_id().id)
}

fn last_sep_bottom(ui: &Ui) -> f32 {
    let (pass, y): (u64, f32) = ui.ctx().data(|d| d.get_temp(last_sep_key(ui))).unwrap_or((u64::MAX, f32::NEG_INFINITY));
    if pass == ui.ctx().cumulative_pass_nr() { y } else { f32::NEG_INFINITY }
}

fn remember_sep(ui: &Ui) {
    let y = ui.cursor().min.y;
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(last_sep_key(ui), (pass, y)));
}

/// 가로 구분선. 바로 위에 구분선만 있으면(빈 구역) 두 줄을 붙이지 않는다.
pub fn hsep(ui: &mut Ui) {
    if ui.cursor().min.y - last_sep_bottom(ui) < 8.0 {
        return;
    }
    ui.separator();
    remember_sep(ui);
}

/// 구역을 나누는 가로 구분선과 위아래 여백. 첫 구역은 구분선 없이 작은 여백만 둔다.
/// 직전 구역이 비어 구분선만 있으면 두 번째 구분선은 그리지 않는다.
pub fn section_break(ui: &mut Ui, first: bool) {
    let g = section_min_gap(ui);
    if first {
        ui.add_space((g * 0.25).max(2.0));
        return;
    }
    if ui.cursor().min.y - last_sep_bottom(ui) < g + 4.0 {
        return;
    }
    ui.add_space(g);
    ui.separator();
    ui.add_space((g * 0.6).max(6.0));
    remember_sep(ui);
}

/// 구역 제목 글자 크기: 본문(14)보다 조금 큰 14.5 비율을, 글자 배율(앱 설정·HZ_TEXT_SCALE)과 같이 따름
pub fn section_label_size(ui: &Ui) -> f32 {
    let body = egui::TextStyle::Body.resolve(ui.style()).size;
    body * (14.5 / 14.0)
}

/// 구역 제목: 설정·잠금 창의 묶음 제목과 같이, 조금 크고 굵은 본문색 글자
pub fn section_label(ui: &mut Ui, color: Color32, text: &str) -> egui::Response {
    ui.label(RichText::new(text).size(section_label_size(ui)).strong().color(color))
}

/// 구역 시작: 구분선(첫 구역 제외)과 선택적 구역 제목.
/// 위아래 여백은 한 화면에 여러 구역이 들어가게 줄이고, 구분선은 그대로 둔다.
pub fn dialog_section(ui: &mut Ui, color: Color32, label: Option<&str>, first: bool) {
    if first {
        ui.add_space(2.0);
    } else if ui.cursor().min.y - last_sep_bottom(ui) < section_min_gap(ui) + 4.0 {
        // 빈 구역 뒤에 구분선이 한 번 더 붙지 않게
    } else {
        ui.add_space(2.0);
        ui.separator();
        ui.add_space(2.0);
        remember_sep(ui);
    }
    if let Some(s) = label {
        section_label(ui, color, s);
    }
}

/// 대화상자 실행 단추: 분홍(일반) 또는 빨강(위험)
#[allow(dead_code)] // DangerIf·None 은 같은 줄 도우미의 다른 경우
#[derive(Clone, Copy)]
pub enum MainBtn<'a> {
    Primary(&'a str),
    PrimaryIf(&'a str, bool),
    Danger(&'a str),
    DangerIf(&'a str, bool),
    None,
}

/// `dialog_actions` 결과
#[derive(Default)]
pub struct DialogClicks {
    pub main: bool,
    pub extra: Option<usize>,
    pub danger_extra: bool,
    pub cancel: bool,
}

/// 실행 묶음과 취소 사이 최소 간격. 같은 묶음 안 단추 간격(`item_spacing`)보다 분명히 큼.
pub fn action_cancel_min_gap(ui: &Ui) -> f32 {
    (ui.spacing().item_spacing.x * 3.0).max(24.0)
}

/// 단추 바깥 폭(글 + 안쪽 여백 + 테두리)
pub fn button_outer_w(ui: &Ui, text: &str) -> f32 {
    button_text_w(ui, text) + ui.spacing().button_padding.x * 2.0 + 2.0
}

/// `dialog_actions` 추가 선택: 실행 단추 잠금·안내, 취소에 초점
#[derive(Default)]
pub struct DialogActionOpts<'a> {
    pub main_hover: Option<&'a str>,
    pub main_disabled_hover: Option<&'a str>,
    pub lock_id: Option<&'a str>,
    pub focus_cancel: bool,
    pub extra_hover: &'a [Option<&'a str>],
    pub danger_extra: Option<(&'a str, bool)>,
    pub danger_lock_id: Option<&'a str>,
}

/// 대화상자 단추 줄. 실행(분홍·빨강)과 회색 선택은 왼쪽, 취소·닫기는 오른쪽 끝에 두고 사이를 비운다.
/// 사용 안 함 위젯: 투명도로 흐리지 않고, 대비 4.5:1 인 `disabled_text` 를 쓴다.
pub fn style_disabled<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::get(ui);
    let d = p.disabled_text();
    ui.scope(|ui| {
        let s = ui.style_mut();
        s.visuals.disabled_alpha = 1.0;
        s.visuals.override_text_color = Some(d);
        s.visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, d);
        s.visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, d);
        add(ui)
    })
    .inner
}

/// `ui.add_enabled` 와 같되, 꺼진 단추 글자가 읽히게 색을 따로 입힌다.
pub fn add_enabled(ui: &mut Ui, enabled: bool, widget: impl egui::Widget) -> egui::Response {
    if enabled {
        ui.add(widget)
    } else {
        style_disabled(ui, |ui| ui.add_enabled(false, widget))
    }
}

pub fn dialog_actions(ui: &mut Ui, main: MainBtn<'_>, extras: &[(&str, bool)], cancel: Option<&str>) -> DialogClicks {
    dialog_actions_with(ui, main, extras, cancel, DialogActionOpts::default())
}

/// `dialog_actions` 와 같고, 잠금·안내·초점을 더 정할 수 있다.
pub fn dialog_actions_with(
    ui: &mut Ui,
    main: MainBtn<'_>,
    extras: &[(&str, bool)],
    cancel: Option<&str>,
    opts: DialogActionOpts<'_>,
) -> DialogClicks {
    let mut out = DialogClicks::default();
    let min_gap = action_cancel_min_gap(ui);
    // 가로 줄의 최소 폭이 창보다 넓어도, 보이는 클립 안에서 취소 단추를 오른쪽에 둔다
    let row_w = ui.available_width()
        .min(ui.max_rect().width())
        .min((ui.clip_rect().right() - ui.cursor().min.x).max(0.0))
        .max(0.0);
    let space = ui.spacing().item_spacing.x;
    let mut left_w = 0.0;
    let mut left_n = 0u32;
    let mut add_left = |text: &str| {
        if left_n > 0 {
            left_w += space;
        }
        left_w += button_outer_w(ui, text);
        left_n += 1;
    };
    match main {
        MainBtn::Primary(s) | MainBtn::PrimaryIf(s, _) | MainBtn::Danger(s) | MainBtn::DangerIf(s, _) => add_left(s),
        MainBtn::None => {}
    }
    for (label, _) in extras {
        add_left(label);
    }
    if let Some((label, _)) = opts.danger_extra {
        add_left(label);
    }
    let cancel_w = cancel.map(|s| button_outer_w(ui, s)).unwrap_or(0.0);
    let wrap = cancel.is_some() && left_n > 0 && left_w + min_gap + cancel_w > row_w + 0.5;

    let place_main_and_extras = |ui: &mut Ui, out: &mut DialogClicks| {
        let mut main_r = None;
        match main {
            MainBtn::Primary(s) | MainBtn::Danger(s) => {
                let btn = if matches!(main, MainBtn::Danger(_)) { danger_button(s) } else { primary_button(s) };
                let r = if let Some(id) = opts.lock_id {
                    locked_add(ui, id, btn)
                } else {
                    ui.add(btn)
                };
                let r = if let Some(h) = opts.main_hover { r.on_hover_text(h) } else { r };
                out.main = r.clicked();
                main_r = Some(r);
            }
            MainBtn::PrimaryIf(s, en) | MainBtn::DangerIf(s, en) => {
                let btn = if matches!(main, MainBtn::DangerIf(_, _)) { danger_button(s) } else { primary_button(s) };
                let r = if en {
                    if let Some(id) = opts.lock_id { locked_add(ui, id, btn) } else { ui.add(btn) }
                } else {
                    add_enabled(ui, false, cancel_button(s))
                };
                let r = if !en {
                    if let Some(h) = opts.main_disabled_hover.or(opts.main_hover) { r.on_disabled_hover_text(h) } else { r }
                } else if let Some(h) = opts.main_hover {
                    r.on_hover_text(h)
                } else {
                    r
                };
                out.main = r.clicked();
                main_r = Some(r);
            }
            MainBtn::None => {}
        }
        let _ = main_r;
        for (i, (label, en)) in extras.iter().enumerate() {
            let r = add_enabled(ui, *en, cancel_button(*label));
            let r = if let Some(Some(h)) = opts.extra_hover.get(i) { r.on_hover_text(*h) } else { r };
            if r.clicked() {
                out.extra = Some(i);
            }
        }
        if let Some((label, en)) = opts.danger_extra {
            let btn = danger_button(label);
            let r = if en {
                if let Some(id) = opts.danger_lock_id { locked_add(ui, id, btn) } else { ui.add(btn) }
            } else {
                add_enabled(ui, false, btn)
            };
            if r.clicked() {
                out.danger_extra = true;
            }
        }
    };

    let place_cancel = |ui: &mut Ui, out: &mut DialogClicks| {
        if let Some(s) = cancel {
            let r = ui.add(cancel_button(s));
            if opts.focus_cancel && !ui.ctx().memory(|m| m.focused().is_some()) {
                r.request_focus();
            }
            if r.clicked() {
                out.cancel = true;
            }
        }
    };

    if wrap {
        ui.horizontal_wrapped(|ui| {
            place_main_and_extras(ui, &mut out);
        });
        ui.allocate_ui_with_layout(vec2(row_w, 0.0), Layout::right_to_left(Align::Center), |ui| {
            place_cancel(ui, &mut out);
        });
    } else {
        ui.allocate_ui_with_layout(vec2(row_w, 0.0), Layout::left_to_right(Align::Center), |ui| {
            place_main_and_extras(ui, &mut out);
            if cancel.is_some() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    place_cancel(ui, &mut out);
                });
            }
        });
    }
    out
}


/// 줄바꿈 줄에 남은 폭
pub fn row_room(ui: &Ui) -> f32 {
    ui.max_rect().right() - ui.cursor().left()
}

/// 줄바꿈 줄에서 고르기 상자처럼 스스로 줄을 넘기지 않는 것을 놓기 전에, 남은 폭이 `need` 보다 작으면 다음 줄로
pub fn wrap_for(ui: &mut Ui, need: f32) {
    if ui.cursor().left() > ui.max_rect().left() + 1.0 && row_room(ui) < need {
        ui.end_row();
    }
}

/// 버튼 글꼴로 한 줄에 쓴 글 폭
pub fn button_text_w(ui: &Ui, text: &str) -> f32 {
    ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), egui::TextStyle::Button.resolve(ui.style()), Color32::WHITE).size().x)
}

/// 고르기 상자 폭: 지정 폭과 고른 글 + 화살표·여백 중 큰 것
pub fn combo_w(ui: &Ui, min_w: f32, selected: &str) -> f32 {
    min_w.max(button_text_w(ui, selected) + 48.0)
}

/// 대화상자 크기 한도: (창 폭, 안쪽 최대 높이). 노트북처럼 작은 화면(배율이 큰 화면)에서도 창 안에 들어오게 한다.
pub fn dialog_limits(ctx: &egui::Context, pref_w: f32) -> (f32, f32) {
    let r = ctx.content_rect();
    let w = pref_w.min((r.width() - 24.0).max(220.0));
    let h = (r.height() - 24.0 - 100.0).max(100.0); // 위아래 여백 + 제목 줄·창 안쪽 여백(넉넉히)
    (w, h)
}

/// 대화상자 본문이 쓸 수 있는 안쪽 폭: 화면보다 넓어지지 않게 (창 바깥 여백을 뺀다)
pub fn dialog_inner_width(ui: &Ui) -> f32 {
    let outer = (ui.ctx().content_rect().width() - 24.0).max(220.0);
    (outer - ui.spacing().window_margin.sum().x).max(180.0)
}

pub(crate) fn dialog_on_screen_pos(pos: egui::Pos2, size: egui::Vec2, screen: egui::Rect) -> egui::Pos2 {
    let limit = screen.shrink(12.0);
    let mut pos = pos;
    let slack_y = screen.height() - size.y;
    if slack_y >= 24.0 {
        pos.y = pos.y.clamp(limit.top(), (limit.bottom() - size.y).max(limit.top()));
    } else if slack_y > 0.0 {
        let pad = 2.0_f32.min(slack_y * 0.5);
        pos.y = pos.y.clamp(screen.top() + pad, screen.top() + slack_y - pad);
    } else {
        pos.y = screen.top();
    }
    let slack_x = screen.width() - size.x;
    if slack_x >= 24.0 {
        pos.x = pos.x.clamp(limit.left(), (limit.right() - size.x).max(limit.left()));
    } else if slack_x > 0.0 {
        let pad = 2.0_f32.min(slack_x * 0.5);
        pos.x = pos.x.clamp(screen.left() + pad, screen.left() + slack_x - pad);
    } else {
        pos.x = screen.left();
    }
    pos
}

/// 가운데에 뜨는 대화상자: 폭은 `pref_w` 점(화면이 좁으면 화면 폭에 맞춰 줄어듦)으로 고정해 글이 그 안에서 줄바꿈되고
/// 높이가 화면보다 크면 `dialog_body` 안에서 스크롤된다.
pub fn dialog<'a>(ctx: &egui::Context, title: impl Into<egui::WidgetText>, pref_w: f32) -> Dialog<'a> {
    let r = ctx.content_rect();
    let title: egui::WidgetText = title.into();
    // 제목이 긴 언어·큰 글꼴에서 … 로 잘리지 않게, 제목 폭(+닫기 단추)만큼 창을 넓힌다 (화면 안으로 제한은 dialog_limits)
    let title_need = {
        let t = title.text().to_owned();
        let style = ctx.style_of(ctx.theme());
        let body = egui::TextStyle::Body.resolve(&style);
        let head = egui::TextStyle::Heading.resolve(&style);
        ctx.fonts_mut(|f| {
            f.layout_no_wrap(t.clone(), body, egui::Color32::WHITE).size().x.max(f.layout_no_wrap(t, head, egui::Color32::WHITE).size().x)
        }) * 1.12 + 96.0 // 닫기 단추·안쪽 여백·큰 글꼴에서 제목이 … 로 줄지 않게 여유
    };
    let (w, _) = dialog_limits(ctx, pref_w.max(title_need));
    // 창 전체가 화면 안 12점 틈 안에 들게 한다. egui 의 max_height 는 제목을 뺀 안쪽 높이라서
    // 제목 줄을 빼 둔다. 빼지 않으면 최소 창(560×400)에서 목록이 위아래로 화면을 살짝 넘긴다.
    let area = r.shrink(12.0);
    let head_h = {
        let style = ctx.global_style();
        ctx.fonts_mut(|f| f.row_height(&egui::TextStyle::Heading.resolve(&style))) + style.spacing.window_margin.sum().y
    };
    // 창 id 를 제목 글자로 직접 정한다 (Esc 로 닫을 때 '맨 위 창'인지 비교하려고)
    let id = egui::Id::new(("hz-dialog", title.text()));
    let prior_over: f32 = overflow_extra(ctx, id);
    let max_h = (area.height() - head_h - 24.0 - prior_over.max(0.0)).max(200.0);
    let layer = egui::LayerId::new(egui::Order::Middle, id);
    let saved_pos: Option<egui::Pos2> = ctx.data(|d| d.get_temp(id.with("hz-dialog-pos")));
    let last_size = egui::AreaState::load(ctx, id).and_then(|s| s.size);
    // 폭이 바뀌면(햄순이 생각 접기/펼치기 등) 예전 왼쪽 자리를 쓰지 않고 다시 가운데로 둔다.
    let prev_w: Option<f32> = ctx.data(|d| d.get_temp(id.with("hz-dialog-w")));
    let width_changed = prev_w.is_some_and(|pw| (pw - w).abs() > 1.0);
    // 내용 높이에 맞추는 창: 처음 뜰 때·창 크기가 바뀐 뒤 가운데로 다시 놓기
    let fit = ctx.data(|d| d.get_temp::<bool>(id.with("hz-dialog-fit"))).unwrap_or(false);
    let screen_changed = ctx.data(|d| d.get_temp::<egui::Vec2>(id.with("hz-dialog-screen"))).is_some_and(|s| (s - r.size()).abs().max_elem() > 1.0);
    if fit && screen_changed {
        ctx.data_mut(|d| d.insert_temp(id.with("hz-dialog-settle"), DIALOG_SETTLE_FRAMES));
    }
    let settling = fit && ctx.data(|d| d.get_temp::<u8>(id.with("hz-dialog-settle"))).unwrap_or(0) > 0;
    // 제목 줄 끌기: egui 창은 출시본(63d2df2)처럼 fixed_pos 로 두어 제목 줄에 누름 위젯(__title_click)을 더하지 않고,
    // 지난 화면의 창 자리와 이번 화면 포인터 입력만 보고 끌어 옮긴 만큼 저장 자리를 옮긴다.
    let saved_pos = dialog_title_drag(ctx, id, layer, saved_pos, head_h, r, width_changed || settling);
    let start_pos = {
        let guess_h = if width_changed {
            (max_h + head_h).min(area.height())
        } else {
            last_size.map(|s| s.y).unwrap_or((max_h + head_h).min(area.height()))
        };
        let guess_w = w;
        let mut pos = if width_changed || settling { None } else { saved_pos }.unwrap_or_else(|| {
            egui::Align2::CENTER_CENTER.align_size_within_rect(egui::vec2(guess_w, guess_h), area).min
        });
        pos = dialog_on_screen_pos(pos, egui::vec2(guess_w, guess_h), r);
        pos
    };
    let win = egui::Window::new(title)
        .id(id)
        .pivot(egui::Align2::LEFT_TOP)
        .fixed_pos(start_pos)
        .collapsible(false)
        .resizable(false)
        .constrain(true)
        .constrain_to(r)
        .min_width(w)
        .max_width(w)
        .max_height(max_h);
    Dialog { win, layer, ctx: ctx.clone(), pref_w: w, width_changed: width_changed || settling }
}

/// 대화상자 제목 줄 끌기 (egui 창 끌기 위젯을 쓰지 않고 포인터 입력만 봄).
/// 지난 화면에 그려진 창의 제목 줄(닫기 단추 쪽 오른쪽은 뺌)에서 왼쪽 단추를 누르면 끌기를 시작하고,
/// 누르고 있는 동안 포인터가 움직인 만큼 저장 자리를 옮긴다. 저장 자리는 늘 화면 안 12점 틈으로 눌러 담는다.
/// 폭이 바뀌거나 자리 잡는 중이면 끌기를 그만두고 예전처럼 가운데로 다시 놓는다.
fn dialog_title_drag(
    ctx: &egui::Context,
    id: egui::Id,
    layer: egui::LayerId,
    saved_pos: Option<egui::Pos2>,
    head_h: f32,
    screen: egui::Rect,
    recenter: bool,
) -> Option<egui::Pos2> {
    let drag_id = id.with("hz-dialog-dragging");
    let (pressed, down, latest, origin, delta) = ctx.input(|i| {
        (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.latest_pos(), i.pointer.press_origin(), i.pointer.delta())
    });
    let mut dragging = ctx.data(|d| d.get_temp::<bool>(drag_id)).unwrap_or(false);
    if !down || recenter {
        dragging = false;
    }
    let prev = ctx.memory(|m| m.area_rect(id));
    if let (Some(prev), Some(p)) = (prev, latest) {
        // 제목 띠: 창 위쪽부터 제목 글꼴 높이 + 창 안쪽 여백까지. 오른쪽 닫기 단추 자리는 뺀다.
        let title_bar = Rect::from_min_max(prev.min, egui::pos2((prev.right() - head_h - 4.0).max(prev.left()), prev.top() + head_h));
        let at = origin.unwrap_or(p);
        let on_top = ctx.layer_id_at(at) == Some(layer);
        if pressed && down && !recenter && title_bar.contains(at) && on_top && !egui::Popup::is_any_open(ctx) {
            dragging = true;
        }
        if dragging && down && !pressed && delta != egui::Vec2::ZERO {
            ctx.data_mut(|d| d.insert_temp(id.with("hz-dialog-user-moved"), true));
            let base = saved_pos.unwrap_or(prev.min);
            let moved = dialog_on_screen_pos(base + delta, prev.size(), screen);
            ctx.data_mut(|d| d.insert_temp(drag_id, dragging));
            if title_bar.contains(p) {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            return Some(moved);
        }
        if !dragging && on_top && title_bar.contains(p) {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
    }
    ctx.data_mut(|d| d.insert_temp(drag_id, dragging));
    saved_pos
}

/// 대화상자를 가운데로 다시 놓는 화면 수 (처음 뜰 때·창 크기가 바뀐 뒤)
const DIALOG_SETTLE_FRAMES: u8 = 3;
/// 크기가 바뀌면 다시 가운데로 놓는 것은 창이 뜬 뒤 이 화면 수까지
const DIALOG_SETTLE_AGE: u16 = 30;

/// 대화상자 (egui 창 + 키보드: 맨 위에 있는 닫을 수 있는 창은 Esc 로 닫힘 = 창의 × 와 같음)
pub struct Dialog<'a> {
    win: egui::Window<'a>,
    layer: egui::LayerId,
    ctx: egui::Context,
    pref_w: f32,
    width_changed: bool,
}

impl<'a> Dialog<'a> {
    /// × 단추가 있는 창. 이 창이 맨 위 창이면 Esc 를 눌렀을 때 `open` 을 false 로 (× 를 누른 것과 같은 길로 닫힘)
    pub fn open(mut self, open: &'a mut bool) -> Self {
        if *open && esc_for_top_window(&self.ctx, self.layer) {
            *open = false;
        }
        self.win = self.win.open(open);
        self
    }
    /// × 가 없는 창이 Esc 로 닫히는 길을 직접 정할 때: 맨 위 창이고 열린 목록이 없을 때 Esc 가 눌렸으면 true
    pub fn esc_pressed(&self) -> bool {
        !egui::Popup::is_any_open(&self.ctx) && esc_for_top_window(&self.ctx, self.layer)
    }
    /// 맨 위 창이고 열린 목록·초점 칸이 없을 때 Enter 가 눌렸으면 그 키를 써 버리고 true (주 단추를 누른 것과 같게 쓰려고)
    pub fn enter_pressed(&self) -> bool {
        let ctx = &self.ctx;
        is_top_window(ctx, self.layer)
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.focused().is_none())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
    }
    /// 화면이 아주 낮을 때(높이 `below` 점 미만)만 창 전체를 스크롤 (표 높이를 직접 정하는 큰 창: 압축 파일 정리).
    /// 늘 켜 두면 창을 줄였다 키웠을 때 스크롤 영역이 줄어든 높이를 기억해 창이 작게 남는다.
    #[allow(dead_code)]
    pub fn scroll_when_short(mut self, below: f32) -> Self {
        if self.ctx.content_rect().height() < below {
            self.win = self.win.vscroll(true);
        }
        self
    }
    pub fn show<R>(self, ctx: &egui::Context, add: impl FnOnce(&mut Ui) -> R) -> Option<egui::InnerResponse<Option<R>>> {
        let layer = self.layer;
        let width_changed = self.width_changed;
        let shown = self.win.show(ctx, |ui| {
            // 한 줄로 잰 내용이 창을 화면 밖으로 밀어내지 않게, 본문 폭을 화면 안쪽으로 고정한다.
            // set_max_width 만으로는 부족하다: 줄바꿈 가로 줄의 최소 폭이 창을 넓혀, 오른쪽 취소 단추가 화면 밖으로 나간다.
            let cap = dialog_inner_width(ui);
            let screen = ui.ctx().content_rect();
            // available_width 는 한 줄 최소 폭 때문에 화면보다 넓을 수 있어, 화면 안 12점 틈·창 여백 기준으로 오른다를 고정한다
            let right = (screen.shrink(12.0).right() - ui.spacing().window_margin.rightf())
                .min(ui.clip_rect().right());
            let top = ui.cursor().min;
            let w = (right - top.x).min(cap).min(ui.available_width()).max(0.0);
            // 높이는 넉넉히 주어 아래 단추 줄이 잘리지 않게 하고, 창 높이는 바깥 max_height 와 스크롤이 맡는다.
            let rect = Rect::from_min_size(top, vec2(w, 4000.0));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            child.set_width(w);
            let ret = add(&mut child);
            let h = child.min_size().y.max(1.0);
            ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(w, h)));
            ret
        });
        if let Some(r) = &shown {
            fit_header(ctx, layer, r.response.rect);
            let screen = ctx.content_rect();
            let mut rect = r.response.rect;
            if let Some(ar) = ctx.memory(|m| m.area_rect(layer.id)) {
                rect = rect.union(ar);
            }
            let over = (screen.top() - rect.top()).max(0.0) + (rect.bottom() - screen.bottom()).max(0.0);
            store_overflow(ctx, layer.id, over);
            ctx.data_mut(|d| {
                d.insert_temp(layer.id.with("hz-dialog-w"), self.pref_w);
                d.insert_temp(layer.id.with("hz-dialog-screen"), screen.size());
                // 처음 몇 십 화면은 창 크기가 바뀌는 동안 계속 가운데로 (본문이 자리 잡으며 커지는 창)
                let age = d.get_temp::<u16>(layer.id.with("hz-dialog-age")).unwrap_or(0);
                d.insert_temp(layer.id.with("hz-dialog-age"), age.saturating_add(1));
                let last = d.get_temp::<egui::Vec2>(layer.id.with("hz-dialog-size"));
                d.insert_temp(layer.id.with("hz-dialog-size"), rect.size());
                let left = d.get_temp::<u8>(layer.id.with("hz-dialog-settle")).unwrap_or(0);
                let fit = d.get_temp::<bool>(layer.id.with("hz-dialog-fit")).unwrap_or(false);
                let resized = fit && age < DIALOG_SETTLE_AGE && last.is_none_or(|s| (s - rect.size()).abs().max_elem() > 0.5);
                d.insert_temp(layer.id.with("hz-dialog-settle"), if resized { DIALOG_SETTLE_FRAMES } else { left.saturating_sub(1) });
            });
            let pos = if width_changed {
                let centered = egui::Align2::CENTER_CENTER.align_size_within_rect(rect.size(), screen.shrink(12.0)).min;
                dialog_on_screen_pos(centered, rect.size(), screen)
            } else {
                dialog_on_screen_pos(rect.min, rect.size(), screen)
            };
            ctx.data_mut(|d| d.insert_temp(layer.id.with("hz-dialog-pos"), pos));
            if over > 0.5 || (pos - rect.min).length() > 0.5 {
                ctx.request_repaint();
            }
        }
        shown
    }
}

/// 제목 띠를 이번 화면의 창 폭에 딱 맞춘다.
/// egui 는 띠 폭을 지난 화면의 창 폭으로 칠해서, 창 폭이 바뀐 화면(창 크기 바꾸기·배율 바뀜·내용이 넓어짐)에는
/// 띠 오른쪽에 흰 줄이 남았다. 창을 다 그린 뒤 띠 모양의 왼쪽·오른쪽을 창 테두리 안쪽에 맞춘다.
fn fit_header(ctx: &egui::Context, layer: egui::LayerId, outer: Rect) {
    let style = ctx.global_style();
    let fill = style.visuals.widgets.open.weak_bg_fill;
    let inner = outer.shrink(style.visuals.window_stroke.width);
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let n = list.next_idx().0.min(8);
        for i in 0..n {
            let mut hit = false;
            list.mutate_shape(egui::layers::ShapeIdx(i), |c| {
                if let egui::Shape::Rect(r) = &mut c.shape {
                    if !hit && r.fill == fill && (r.rect.top() - inner.top()).abs() <= 2.0 && r.rect.height() < outer.height() * 0.5 {
                        r.rect.min.x = inner.left();
                        r.rect.max.x = inner.right();
                        c.clip_rect = c.clip_rect.union(outer);
                        hit = true;
                    }
                }
            });
            if hit {
                break;
            }
        }
    });
}

/// 대화상자(가운데 층 창)가 하나라도 떠 있는지 (지난 화면 기준)
pub fn any_window_open(ctx: &egui::Context) -> bool {
    ctx.memory(|m| {
        let a = m.areas();
        m.layer_ids().any(|l| l.order == egui::Order::Middle && a.is_visible(&l))
    })
}

/// 떠 있는 대화상자 뒤의 클릭·휠을 막는다 (메뉴 줄·도구 막대·파일 목록). 키(Alt+F4·Esc 등)는 그대로 둔다.
/// 대화상자 안과, 대화상자에서 나온 앞쪽 층(고르기 상자 등)은 그대로 받는다. 지난 화면 기준.
pub fn block_pointer_behind_dialogs(ctx: &egui::Context) {
    if !any_window_open(ctx) {
        return;
    }
    let (dialogs, front) = ctx.memory(|m| {
        let a = m.areas();
        let dialogs: Vec<Rect> = m
            .layer_ids()
            .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
            .filter_map(|l| m.area_rect(l.id))
            .collect();
        let front: Vec<Rect> = m
            .layer_ids()
            .filter(|l| l.order == egui::Order::Foreground || l.order == egui::Order::Tooltip)
            .filter(|l| a.is_visible(l))
            .filter_map(|l| m.area_rect(l.id))
            .collect();
        (dialogs, front)
    });
    let allow = |pos: egui::Pos2| dialogs.iter().chain(front.iter()).any(|r| r.contains(pos));
    ctx.input_mut(|i| {
        let pointer = i.pointer.latest_pos();
        i.events.retain(|e| match e {
            egui::Event::PointerButton { pos, .. } | egui::Event::PointerMoved(pos) => allow(*pos),
            egui::Event::MouseWheel { .. } => pointer.is_some_and(allow),
            egui::Event::Touch { pos, .. } => allow(*pos),
            _ => true,
        });
    });
}

/// 대화상자가 떠 있으면 뒤 화면을 어둡게 한다 (지난 화면 기준). 창 층 아래에만 칠해, 대화상자는 가리지 않는다.
pub fn dim_background(ctx: &egui::Context, fill: Color32) {
    if !any_window_open(ctx) {
        return;
    }
    let r = ctx.content_rect();
    // Area 를 쓰지 않음: 가운데 층 창으로 잡히면 Esc·시험의 창 개수가 어긋남
    ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("hz-modal-dim")))
        .rect_filled(r, CornerRadius::ZERO, fill);
    #[cfg(test)]
    LAST_MODAL_DIM.with(|c| *c.borrow_mut() = Some(r));
}

#[cfg(test)]
thread_local! {
    static LAST_MODAL_DIM: std::cell::RefCell<Option<Rect>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub fn last_modal_dim() -> Option<Rect> {
    LAST_MODAL_DIM.with(|c| *c.borrow())
}

/// 지난 화면에서 보이던 창들(가운데 층) 중 `layer` 가 맨 위인가
fn is_top_window(ctx: &egui::Context, layer: egui::LayerId) -> bool {
    let top = ctx.memory(|m| {
        let a = m.areas();
        m.layer_ids().filter(|l| l.order == egui::Order::Middle && a.is_visible(l)).last()
    });
    top == Some(layer)
}

/// `layer` 가 맨 위이고 Esc 가 눌렸으면 그 키를 써 버리고 true
fn esc_for_top_window(ctx: &egui::Context, layer: egui::LayerId) -> bool {
    is_top_window(ctx, layer) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

thread_local! {
    /// 화면 밖(-10000)에서 높이를 재는 중인지.
    /// 안쪽 Ui 는 sizing/invisible 이 안 이어질 수 있어, 같은 전역 목록 id 를 또 쓰지 않게 한다.
    static MEASURING_OFFSCREEN: Cell<bool> = const { Cell::new(false) };
}

/// 높이 측정 패스인지 (목록·단추를 한 번 더 열면 안 됨)
pub fn is_measuring_offscreen() -> bool {
    MEASURING_OFFSCREEN.with(|c| c.get())
}

/// 화면 밖 자식에서 높이를 재는 동안 `is_measuring_offscreen()` 이 참이 된다
pub fn with_offscreen_measure<R>(f: impl FnOnce() -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            MEASURING_OFFSCREEN.with(|c| c.set(false));
        }
    }
    MEASURING_OFFSCREEN.with(|c| c.set(true));
    let _g = Guard;
    f()
}

/// 대화상자 안쪽: 높이가 넘치면 세로 스크롤.
/// (egui 창 안의 스크롤 영역은 첫 그림에서 높이를 모르면 창 남은 칸으로 줄어들어 내용이 잘리므로, 지난번에 잰 내용 높이를 기억해 그만큼을 최소 높이로 준다)
/// 스크롤되는 본문 + 항상 보이는 아래 줄(주 버튼들이 화면 밖으로 밀려나지 않게)
/// 스크롤이 필요할 때 쉬고 있어도 막대가 보이게. solid() 기본은 막대·손잡이 투명도가 0.
fn dialog_solid_scroll() -> egui::style::ScrollStyle {
    let mut scroll = egui::style::ScrollStyle::solid();
    // 막대 폭은 solid() 기본 6.0 그대로 둠. 10.0 으로 키우면 자리를 차지하는 폭(bar_inner_margin 4 + 폭)이 10→14점이 되어,
    // 같은 경로를 쓰는 정리 창(dialog_body_reserve_ex, snap=false) 표가 4점 좁아져 프랑스어 요약이 … 로 줄고
    // 인도네시아어 tidydone 이름 칸이 95.5점으로 좁아졌음. 쉬고 있을 때 보이게 하는 것은 아래 투명도만으로 됨.
    scroll.dormant_background_opacity = 0.4;
    scroll.dormant_handle_opacity = 0.55;
    scroll
}

pub fn dialog_scroll_footer(ui: &mut Ui, body: impl FnOnce(&mut Ui), footer: impl FnOnce(&mut Ui)) {
    // 바닥 여백을 본문 안에 두고, 구분선·버튼 줄을 위해 높이를 넉넉히 빼 둔다
    // (150% 에서 Zstd 안내 마지막 줄이 구분선과 겹치지 않게)
    let id = ui.id().with("dialog-footer-h");
    dialog_body_reserve(ui, footer_reserve(ui, id), |ui| {
        body(ui);
        ui.add_space(24.0);
    });
    let sep = ui.separator();
    ui.ctx().data_mut(|d| d.insert_temp(ui.id().with("hz-dialog-footer-sep-y"), sep.rect.center().y));
    measured_footer(ui, id, footer);
}

/// 짧은 안내 창용 `dialog_scroll_footer`: 본문 높이를 내용에 맞춘다 (단추 위 빈 칸 없음). 긴 창은 `dialog_scroll_footer` 를 쓴다
pub fn dialog_fit_footer(ui: &mut Ui, body: impl FnOnce(&mut Ui), footer: impl FnOnce(&mut Ui)) {
    ui.ctx().data_mut(|d| d.insert_temp(ui.id().with("dialog-body-fit"), true));
    dialog_scroll_footer(ui, body, footer);
}

/// 대화상자 스크롤 칸에서 휠 한 번(줄 단위 4줄 ≈ 160점)이 칸 높이보다 커서,
/// 한 줄이 칸 안에 온전히 보일 수 있는 자리를 건너뛰는 일이 있었다 (윈도우 글꼴 ko 560x400 목차 칸).
/// 휠 사건 하나가 만드는 이동 합을 「칸 높이 − 한 줄 높이」 이하로 묶는다. 칸이 넉넉하면 전과 같다.
fn limit_dialog_wheel_step(ui: &mut Ui, view_h: f32) {
    let row_h = ui.spacing().interact_size.y.max(ui.text_style_height(&egui::TextStyle::Body)) + ui.spacing().item_spacing.y;
    let max_step = (view_h - row_h).max(row_h);
    let new_wheel = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. })));
    let id = ui.id().with("br163-wheel-step");
    let mut budget: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(max_step);
    if new_wheel {
        budget = max_step;
    }
    let dy = ui.input(|i| i.smooth_scroll_delta.y);
    if dy != 0.0 {
        let allowed = dy.clamp(-budget, budget);
        budget = (budget - allowed.abs()).max(0.0);
        if allowed != dy {
            ui.input_mut(|i| i.smooth_scroll_delta.y = allowed);
            ui.ctx().request_repaint();
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, budget));
}

/// `top` 은 스크롤 위에 고정되어 작은 화면에서도 잘리지 않는다
pub fn dialog_scroll_footer_with_top(ui: &mut Ui, mut top: impl FnMut(&mut Ui), body: impl FnOnce(&mut Ui), footer: impl FnOnce(&mut Ui)) {
    // 바닥 여백을 본문 안에 두고, 구분선·버튼 줄을 위해 높이를 넉넉히 빼 둔다
    // (150% 에서 Zstd 안내 마지막 줄이 구분선과 겹치지 않게)
    let id = ui.id().with("dialog-footer-h");
    let reserve = footer_reserve(ui, id);
    // 위 고정 줄+본문 높이를 화면 안에 먼저 묶고, 남는 칸만 스크롤한다
    // 아주 짧은 화면에서는 12점 여백을 줄여, 형식 줄·TAR 고르기가 구분선에 반만 잘리지 않게 한다.
    // 4점만 빼면 창 테두리가 400점 화면을 3점 넘어 맞춤 검사에서 OFFSCREEN 이 된다.
    // 8점으로 두면 TAR 자리는 남기고 창은 화면 안에 든다.
    let cap_gap = if ui.ctx().content_rect().height() <= 410.0 { 8.0 } else { 12.0 };
    let cap = (body_room(ui) - reserve - cap_gap).max(0.0);
    let shrink_id = ui.layer_id().id.with("dialog-top-halfcut-shrink");
    // 반 잘림 보정은 스크롤 칸에만 적용한다. 전체 한도에서 빼면 위 고정 줄(형식 ZIP/7Z)이 잘린다.
    let extra = halfcut_extra(ui, shrink_id);
    let w = ui.available_width();
    let origin = ui.cursor().min;
    // 짧은 화면에서 위 고정 줄이 본문을 다 먹으면 목차 ZIP 칸 등에 스크롤로 닿지 못한다.
    // 본문 칸이 이보다 작으면 위 줄까지 함께 스크롤한다.
    const MIN_BODY: f32 = 96.0;
    if cap > 0.0 {
        let measure = with_offscreen_measure(|| {
            let rect = Rect::from_min_size(egui::pos2(-10000.0, -10000.0), vec2(w, 4000.0));
            let mut m = ui.new_child(
                egui::UiBuilder::new()
                    .id(egui::Id::new("hz-measure-dialog-top"))
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min))
                    .sizing_pass()
                    .invisible(),
            );
            m.set_clip_rect(rect);
            top(&mut m);
            m.min_size().y
        });
        // 짧은 화면에서는 형식 줄을 고정해 시작 단추에 가리지 않게 하고,
        // 조금 더 높은 화면(800×500 등)에서는 한 스크롤로 두어 창 한가운데 휠이 메모·목차 칸에 닿게 한다.
        // 재기 패스에서 다음 줄로 내려간 TAR 고르기 높이가 빠질 수 있어, 한 줄 여유를 둔다.
        // 그래도 위 줄이 본문 최소 칸을 넘으면 다음 화면부터 위 줄까지 같이 스크롤한다.
        let id_pin = ui.id().with("dialog-top-pin-ok");
        let screen_h = ui.ctx().content_rect().height();
        let ppp = ui.ctx().pixels_per_point();
        let pin_ok = match ui.ctx().data(|d| d.get_temp::<(f32, f32, bool)>(id_pin)) {
            Some((sh, lp, ok)) if (sh - screen_h).abs() <= 0.5 && (lp - ppp).abs() <= 0.01 => ok,
            _ => true,
        };
        let min_body = if screen_h <= 410.0 { 40.0 } else { MIN_BODY };
        let slack = if screen_h <= 410.0 { 8.0 } else { 36.0 };
        let pin_top = pin_ok && screen_h <= 450.0 && cap - measure >= min_body + slack;
        let rect = Rect::from_min_size(origin, vec2(w, cap));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_width(w);
        child.set_max_height(cap + 8.0);
        // 마지막 줄(메모 글자 수 등)이 스크롤 칸 아랫선에 0.몇 점 걸려 안 잡히지 않게, 구분선 앞 여백만 클립을 늘린다. 창 높이는 그대로.
        let mut clip = rect.intersect(child.clip_rect());
        clip.max.y += 8.0;
        child.set_clip_rect(clip);
        child.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
        let mut viewport = None;
        limit_dialog_wheel_step(&mut child, (cap - extra + 8.0).max(0.0));
        if pin_top {
            top(&mut child);
            // 콤보처럼 커서를 덜 밀어 주는 칸도 min_rect 로 센다. 안 그러면 TAR 다음 줄이
            // 잘려도 위 고정을 풀지 못한다.
            let used = (child.min_rect().bottom() - origin.y)
                .max(child.cursor().min.y - origin.y)
                .max(0.0);
            if cap - used < min_body || child.min_rect().bottom() > origin.y + cap - 1.0 {
                ui.ctx().data_mut(|d| d.insert_temp(id_pin, (screen_h, ppp, false)));
                ui.ctx().request_repaint();
            }
            let remain = (cap - used - extra).max(0.0);
            if remain > 8.0 {
                let shown = egui::ScrollArea::vertical()
                    .max_height((remain + 8.0).min((cap - extra + 8.0 - used).max(0.0)))
                    .min_scrolled_height((remain + 8.0).min((cap - extra + 8.0 - used).max(0.0)))
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        body(ui);
                        // 반 잘림 보정(extra)만큼 칸이 줄어 끝 여백 24점으로는 마지막 줄에 못 닿았음
                        ui.add_space(24.0 + extra);
                    });
                viewport = Some(shown.inner_rect);
                // 위 줄이 고정돼 있어도, 창 한가운데(고정 줄 위) 휠이 본문을 움직이게 한다.
                // 안 그러면 640×400에서 독일어 「메모」·「목차 공개」에 휠로 닿지 못한다.
                if ui.rect_contains_pointer(rect) {
                    let dy = ui.input(|i| i.smooth_scroll_delta.y);
                    if dy != 0.0 {
                        let max_off = (shown.content_size.y - shown.inner_rect.height()).max(0.0);
                        let scrolling_up = shown.state.offset.y > 0.0 && dy > 0.0;
                        let scrolling_down = shown.state.offset.y < max_off && dy < 0.0;
                        if scrolling_up || scrolling_down {
                            let mut state = shown.state;
                            state.offset.y = (state.offset.y - dy).clamp(0.0, max_off);
                            state.store(ui.ctx(), shown.id);
                            ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
                            ui.ctx().request_repaint();
                        }
                    }
                }
            }
        } else {
            let shown = egui::ScrollArea::vertical()
                .max_height((cap - extra + 8.0).max(0.0))
                .min_scrolled_height((cap - extra + 8.0).max(0.0))
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    top(ui);
                    body(ui);
                    // 반 잘림 보정(extra)만큼 끝 여백을 더해 마지막 줄까지 스크롤로 닿게 한다
                    ui.add_space(24.0 + extra);
                });
            viewport = Some(shown.inner_rect);
        }
        if let Some(viewport) = viewport {
            // auto_shrink([false, false]) 이면 inner_rect 가 내용만큼 커져 실제 클립 밖
            // 반 잘림(TAR 다음 줄 등)을 놓친다. 보이는 칸과 겹친 자리만 본다.
            // 보이는 칸은 실제 클립(창 칸 + 아래 8점)으로 잰다. `rect`(cap)로 자르면 그 아래 8점 띠에 걸친 줄을
            // 못 보고 반만 남겼음 (ko 560 압축 창 「📮 보내기 좋게」, fr 「Méthode」 줄)
            let visible = viewport.intersect(clip);
            let shrink = measured_halfcut_shrink(ui, visible, cap, extra);
            if shrink > 0.5 {
                ui.ctx().request_repaint();
            }
            store_halfcut(ui, shrink_id, shrink);
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(origin, vec2(w, cap)));
    }
    let sep = ui.separator();
    ui.ctx().data_mut(|d| d.insert_temp(ui.id().with("hz-dialog-footer-sep-y"), sep.rect.center().y));
    measured_footer(ui, id, footer);
}

/// 아래 고정 줄에 남겨 둘 높이: 지난 화면에 잰 아래 줄 높이(+구분선) 와 36 중 큰 것.
/// 아래 줄이 여러 줄이 되면(예상 크기 안내 등) 본문을 그만큼 줄여 창이 화면 아래로 넘치지 않게 한다
pub fn footer_reserve(ui: &Ui, id: egui::Id) -> f32 {
    let last: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(0.0);
    (last + 4.0).max(36.0)
}

/// 아래 줄을 보이지 않게 한 번 짜서, 줄바꿈된 높이까지 잰다 (잘린 화면에서 재면 한 줄만 나올 수 있음).
pub fn measure_footer(ui: &mut Ui, footer: impl FnOnce(&mut Ui)) -> f32 {
    let w = ui.available_width();
    // 화면 밖에서 잰다. 같은 자리에 재면 부모 커서를 밀어 본문 칸이 줄어들 수 있다.
    let rect = Rect::from_min_size(egui::pos2(-10000.0, -10000.0), vec2(w, 4000.0));
    with_offscreen_measure(|| {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id(egui::Id::new("hz-measure-footer"))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min))
                .sizing_pass()
                .invisible(),
        );
        child.set_clip_rect(rect);
        footer(&mut child);
        child.min_size().y
    })
}

pub fn measured_footer(ui: &mut Ui, id: egui::Id, footer: impl FnOnce(&mut Ui)) {
    let top = ui.cursor().top();
    footer(ui);
    let h = ui.min_rect().bottom() - top;
    let last: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(0.0);
    if (h - last).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, h));
        ui.ctx().request_repaint();
    }
}

/// 왼쪽·오른쪽을 따로 스크롤하는 대화상자 본문 + 아래 고정 줄. `body(ui, false)` 는 왼쪽(폭 `left_w`)
/// `body(ui, true)` 는 오른쪽(남은 폭). 둘 다 맨 위에서 시작하고 스크롤 막대도 따로 (한쪽이 짧아도 위에 빈칸이 안 생김).
#[allow(dead_code)]
pub fn dialog_split_scroll_footer(ui: &mut Ui, left_w: f32, body: impl FnMut(&mut Ui, bool), footer: impl FnOnce(&mut Ui)) {
    dialog_split_scroll_footer_with_left_top(ui, left_w, |_| {}, body, footer);
}

/// 나뉜 칸 하나: 이번 화면에 그린 글 줄 가운데 칸 아래 가장자리에 반 걸린 줄이 있으면, 그 줄 윗변 0.5점 위까지
/// 이번 화면 그림의 clip 만 줄인다. 칸 높이는 그대로 두고 자른 양을 다음 화면 보정에 더하지 않는다.
/// 예전엔 자른 양을 칸 높이에서 빼고 다음 화면 값에 더해, 휠로 내릴 때마다 새로 걸린 줄만큼 칸이 줄어
/// (577점 칸이 96점까지) 휠 자리가 칸 밖이 되어 스크롤이 멈추고 1280x800 @1.5 압축 창 「메모」에 끝내 못 닿았음
/// `frames` 가 참이면 글 줄뿐 아니라 단추·입력 칸 테두리(작은 네모 그림)도 줄로 본다 (대화상자 본문: 글만 가리면 반 걸린 단추의 분홍 윗부분만 남았음).
fn split_clip_halfcut(ui: &Ui, layer: egui::LayerId, start: usize, vp: Rect, remain: f32, side: bool, frames: bool) {
    // 줄 하나 높이(단추 1.5배)보다 큰 칸은 줄이 아니다 (창 안 큰 영역 rect 가 걸려 「형식」 줄부터 통째로 숨겼음)
    let row_max = ui.spacing().interact_size.y * 1.5;
    let rows = ui.ctx().graphics(|g| {
        let mut out = Vec::new();
        if let Some(pl) = g.get(layer) {
            for cs in pl.all_entries().skip(start) {
                walk_text_row_rects(&cs.shape, cs.clip_rect, vp, &mut out);
                if frames {
                    // 단추 테두리는 글 줄보다 커서(큰 글꼴 단추 31점) 두 배까지 본다
                    walk_frame_rects(&cs.shape, vp, row_max * 2.0, &mut out);
                }
            }
        }
        out
    });
    let row_lim = if frames { row_max * 2.0 } else { row_max };
    // 안내 상자 테두리는 안 글보다 아래 여백만큼 더 내려간다. 테두리 아래만 가장자리를 조금 넘고 안 글은 다 보이면
    // 반 잘림으로 보지 않는다 (ru 560x400 예약 창: 상자 아래 4점이 넘어 「마지막 실패」 상자가 통째로 가려졌음).
    let text_rows = if frames {
        ui.ctx().graphics(|g| {
            let mut out = Vec::new();
            if let Some(pl) = g.get(layer) {
                for cs in pl.all_entries().skip(start) {
                    walk_text_row_rects(&cs.shape, cs.clip_rect, vp, &mut out);
                }
            }
            out
        })
    } else {
        Vec::new()
    };
    let mut bottom = vp.bottom();
    for _ in 0..4 {
        let mut moved = false;
        for r in &rows {
            // 나뉜 칸에서는 0.5점만 비치는 줄도 반 잘림으로 본다 (ja 「パスワード」 제목 윗부분 2.9점이 비쳤음).
            // 가려지는 몫이 2.5점 안 되는 줄은 걸린 줄로 보지 않는다: 감싼 글의 줄 칸은 아래 줄과 조금 겹쳐, 한 줄을 가리면
            // 바로 윗줄이 또 걸린 것으로 보여 칸 절반까지 줄줄이 가려졌음 (fr 853 큰 글꼴 생각 칸 약 87점 빈칸)
            if r.height() > row_lim || r.top() <= vp.top() + 8.0 || r.top() >= bottom - 0.5 || r.bottom() - bottom < 2.5 {
                continue;
            }
            if r.left() < vp.left() - 2.0 || r.right() > vp.right() + 2.0 {
                continue;
            }
            if frames && r.bottom() - bottom <= 6.0 {
                let inner: Vec<&Rect> = text_rows.iter().filter(|t| r.contains_rect(**t)).collect();
                if !inner.is_empty() && inner.iter().all(|t| t.bottom() <= bottom - 0.5) {
                    continue;
                }
            }
            bottom = r.top() - 0.5;
            moved = true;
        }
        if !moved {
            break;
        }
    }
    // 칸 높이 절반까지만 자른다
    let bottom = bottom.max(vp.bottom() - remain * 0.5);
    // 좁은 설정(560x400 225%)은 본문 칸이 창 아래 안쪽 여백 위에서 끝나, ja·zh-Hant 처음 화면에서 테마 색 단추 아래
    // 6점쯤이 칸 끝에 걸리고 반 잘림 숨기기가 단추 줄을 통째로 가렸음. 걸린 줄의 아래끝이 창 아래 여백 안(창 끝 8점 위까지)에
    // 들어오면 가리지 않고 그리기 범위만 그 줄 아래까지 늘린다. 창 크기·배치는 그대로다.
    // 반 잘림으로 보지 않는 작은 넘침(2.5점 안)도 단추 아래 테두리가 잘려 보였음 (ja 225% 설정, 휠 한 칸 뒤 1.4점 넘침).
    // 그래서 반 잘림 여부와 상관없이, 넘친 줄 아래끝이 창 아래 여백 안이면 그리기 범위를 그 줄 아래까지 늘린다.
    if frames {
        let lim = ui.ctx().content_rect().bottom() - 8.0;
        let mut nb = vp.bottom();
        let mut over = false;
        for r in &rows {
            if r.height() <= row_lim && r.top() < vp.bottom() - 0.5 && r.bottom() > vp.bottom() + 0.5 {
                if r.bottom() + 1.0 <= lim {
                    nb = nb.max(r.bottom() + 1.0);
                } else {
                    over = true;
                }
            }
        }
        if nb > vp.bottom() + 0.5 && !over && nb - vp.bottom() <= 16.0 {
            ui.ctx().graphics_mut(|g| {
                let pl = g.entry(layer);
                let end = pl.next_idx().0;
                for i in start..end {
                    pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                        let c = cs.clip_rect;
                        if (c.max.y - vp.bottom()).abs() <= 1.0 && c.min.x >= vp.min.x - 1.0 && c.max.x <= vp.max.x + 1.0 {
                            cs.clip_rect = c.with_max_y(nb);
                        }
                    });
                }
            });
            return;
        }
    }
    if vp.bottom() - bottom <= 0.5 {
        return;
    }
    // 가린 띠 안에서는 누르지 못하게 한다. 그림만 잘리면 반쯤 걸린 줄(고르기·스위치)이 안 보이는데도 눌려
    // 빈 곳처럼 보이는 띠를 누르면 엉뚱한 항목이 바뀐다. 나중에 둔 위젯이 위에 있어 띠 안의 누르기를 이것이 받는다
    // (egui 는 지난 화면 자리로 누르기를 정하므로 칸이 움직이는 동안은 한 화면 늦을 수 있음).
    // 왼쪽·오른쪽 칸의 ui id 가 같아서 칸 구분을 넣는다 (853 큰 글꼴 압축 창에 「Second use of widget ID」 가 떴음)
    let band = Rect::from_x_y_ranges(vp.x_range(), bottom..=vp.bottom());
    let _ = ui.interact(band, ui.id().with(("hz-split-halfcut-block", side)), egui::Sense::click_and_drag());
    ui.ctx().graphics_mut(|g| {
        let pl = g.entry(layer);
        let end = pl.next_idx().0;
        for i in start..end {
            pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                let c = cs.clip_rect;
                if c.max.y > bottom && c.min.x >= vp.min.x - 1.0 && c.max.x <= vp.max.x + 1.0 {
                    cs.clip_rect = c.with_max_y(bottom.max(c.min.y));
                }
            });
        }
    });
}

/// 왼쪽 칸 위(`left_top`)는 본문 칸이 충분하면 스크롤하지 않아, 형식처럼 자주 쓰는 줄이 아래 단추에 가리지 않게 한다
pub fn dialog_split_scroll_footer_with_left_top(ui: &mut Ui, left_w: f32, mut left_top: impl FnMut(&mut Ui), mut body: impl FnMut(&mut Ui, bool), footer: impl FnOnce(&mut Ui)) {
    let (_, cap) = dialog_limits(ui.ctx(), 0.0);
    let foot_id = ui.id().with("dialog-footer-h");
    let reserve = footer_reserve(ui, foot_id);
    let over: f32 = overflow_extra(ui.ctx(), ui.layer_id().id);
    let mut room = body_room(ui) - reserve;
    if over > 0.5 {
        room = (room - over - 16.0).max(0.0);
    }
    let h = if room.is_finite() && room > 0.0 { room.min((cap - reserve).max(40.0)) } else { (cap - reserve).max(40.0) };
    // 구분선·창 여백이 더해져도 화면 12점 틈을 넘지 않게 조금 줄인다
    let h = (h - 12.0).max(40.0);
    // 왼쪽·오른쪽 칸은 따로 스크롤하므로 반 잘림도 칸마다 따로 자른다.
    // 예전엔 두 칸 값 가운데 큰 것 하나를 같이 써서 fr 853 큰 글씨에서 「Famille TAR」이 아래 가장자리에 3점 잘렸음.
    // 반 잘림은 스크롤 칸에만, 이번 화면에서 그린 글 줄로 바로 자른다 (split_clip_halfcut). 전체 높이에서 빼면 첫 휠 뒤에 창이 한 번 줄어든다.
    let id = ui.id().with("dialog-split-h");
    let screen_h = ui.ctx().content_rect().height();
    let ppp = ui.ctx().pixels_per_point();
    let prev: f32 = match ui.ctx().data(|d| d.get_temp::<(f32, f32, f32)>(id)) {
        Some((sh, lp, v)) if (sh - screen_h).abs() <= 0.5 && (lp - ppp).abs() <= 0.01 => v,
        _ => h,
    };
    let view = prev.min(h);
    // solid() 기본은 쉬고 있을 때 막대·손잡이 투명도가 0이라, 스크롤이 필요한데도 막대가 안 보여
    // 아래에 더 있는 줄을 알 수 없었음(5070 텍스트 크게 225% 예약 창).
    ui.style_mut().spacing.scroll = dialog_solid_scroll();
    let total_w = ui.available_width();
    let left_w = left_w.min(total_w);
    // 짧은 화면에서 위 고정 줄이 왼쪽 칸의 절반 넘게 차지하면, 남은 좁은 본문 칸으로는 메모·목차 공개에 닿기 어렵다.
    // 본문 칸이 위 줄보다 작거나 이보다 작으면 위 줄까지 함께 스크롤한다 (한 칸 스크롤과 같음).
    const MIN_BODY: f32 = 96.0;
    let top_measure = with_offscreen_measure(|| {
        let rect = Rect::from_min_size(egui::pos2(-10000.0, -10000.0), vec2(left_w, 4000.0));
        let mut m = ui.new_child(
            egui::UiBuilder::new()
                .id(egui::Id::new("hz-measure-split-top"))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min))
                .sizing_pass()
                .invisible(),
        );
        m.set_clip_rect(rect);
        left_top(&mut m);
        m.min_size().y
    });
    let pin_top = h - top_measure >= MIN_BODY.max(top_measure);
    let mut tall = 0.0f32;
    let origin = ui.cursor().min;
    let row_rect = Rect::from_min_size(origin, vec2(total_w, h));
    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row_rect)
            .layout(Layout::left_to_right(Align::Min)),
    );
    row_ui.set_max_height(h);
    row_ui.set_clip_rect(row_rect.intersect(row_ui.clip_rect()));
    let mut line_x = None;
    for right in [false, true] {
        if right {
            // 세로 구분선은 줄 높이만큼만 (separator 는 창 높이를 끝까지 늘려 창이 화면보다 커졌음)
            row_ui.add_space(8.0);
            line_x = Some(row_ui.cursor().left());
            row_ui.add_space(9.0);
        }
        let w = if right { (row_ui.available_width()).max(120.0) } else { left_w };
        let col_origin = row_ui.cursor().min;
        let col_rect = Rect::from_min_size(col_origin, vec2(w, h));
        let mut col = row_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(col_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        col.set_width(w);
        col.set_max_height(h);
        col.set_clip_rect(col_rect.intersect(col.clip_rect()));
        let y0 = col.cursor().min.y;
        if !right && pin_top {
            left_top(&mut col);
        }
        let top_h = if !right && pin_top { (col.cursor().min.y - y0).max(0.0) } else { 0.0 };
        let remain = (h - top_h).max(0.0);
        let shown_h = if remain > 8.0 {
            col.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
            let layer = col.layer_id();
            let start = col.ctx().graphics(|g| g.get(layer).map_or(0, |pl| pl.next_idx().0));
            let shown = egui::ScrollArea::vertical()
                .id_salt(if right { "hz-split-right" } else { "hz-split-left" })
                .max_height(remain)
                .min_scrolled_height(remain.min(view))
                .auto_shrink([false, true])
                .show(&mut col, |ui| {
                    let w = ui.available_width();
                    ui.set_max_width(w);
                    if !right && !pin_top {
                        left_top(ui);
                    }
                    body(ui, right);
                    ui.add_space(24.0);
                });
            split_clip_halfcut(&col, layer, start, shown.inner_rect, remain, right, false);
            shown.content_size.y
        } else {
            0.0
        };
        row_ui.advance_cursor_after_rect(col_rect);
        tall = tall.max((top_h + shown_h).min(h));
    }
    ui.advance_cursor_after_rect(row_rect);
    if let Some(x) = line_x {
        ui.painter().vline(x, row_rect.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
    }
    if (tall - prev).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, (screen_h, ppp, tall)));
        ui.ctx().request_repaint();
    }
    ui.separator();
    measured_footer(ui, foot_id, footer);
}

/// 왼쪽 목록과 오른쪽 본문을 각각 스크롤. 아래 고정 줄은 없음.
#[allow(dead_code)]
pub fn dialog_split_scroll(ui: &mut Ui, left_w: f32, right_salt: impl std::hash::Hash + std::fmt::Debug, body: impl FnMut(&mut Ui, bool)) {
    dialog_split_scroll_reserve(ui, left_w, right_salt, 0.0, body);
}

/// `dialog_split_scroll` 과 같되, 아래 고정 칸(`reserve`)을 남긴다
/// 나눔 칸(dialog_split_scroll*) 오른쪽·왼쪽 내용 아래에 붙는 빈칸. 보이는 칸 끝까지 채우는 칸(설정 「저장 위치」)은
/// 이만큼 덜 써야 내용이 보이는 높이를 넘지 않는다 (넘으면 칸이 스크롤되어 남은 휠 움직임에 내용이 밀림)
pub const SPLIT_TAIL_PAD: f32 = 24.0;

pub fn dialog_split_scroll_reserve(ui: &mut Ui, left_w: f32, right_salt: impl std::hash::Hash + std::fmt::Debug, reserve: f32, mut body: impl FnMut(&mut Ui, bool)) {
    let (_, cap0) = dialog_limits(ui.ctx(), 0.0);
    let chrome = ui.spacing().window_margin.bottomf().max(28.0);
    let reserve = reserve.max(0.0);
    let cap = (cap0 - reserve).max(40.0);
    let room = body_room(ui) - chrome - reserve;
    let h = if room.is_finite() { room.min(cap).max(40.0) } else { cap };
    // 칸 안에서 쓸 수 있게 보이는 칸 높이를 알려 둔다 (설정 왼쪽 목록이 짧은 화면에서 줄 높이를 맞춤)
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("hz-split-room"), h));
    // 오른쪽 칸 내용(설정 쪽)마다 높이를 따로 기억한다
    let id = ui.id().with(("dialog-split-nf-h", &right_salt));
    let stored: Option<f32> = ui.ctx().data(|d| d.get_temp(id));
    let first_for_page = stored.is_none();
    let prev: f32 = stored.unwrap_or(h);
    // 쪽을 바꿔도 창 크기와 자리가 그대로이도록 쓸 수 있는 칸 높이를 쓴다
    let view = h;
    ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
    let total_w = ui.available_width();
    let left_w = left_w.min(total_w);
    let right_id = egui::Id::new(("hz-split-nf-right", right_salt));
    // 칸마다 아래 가장자리에 반만 보이는 줄을 숨긴다 (설정 853 테마·「언어」 줄, 560 「설정 관리」 줄이 반만 보였음).
    // 창·칸 높이는 건드리지 않고 칸 안의 그리기 범위(clip)만 줄인다. 스크롤 칸 높이를 줄이면
    // 창 높이가 바뀌어 body_room → h → 보정 열쇠가 다시 바뀌는 되먹임이 생겼고, 칸 높이를 h로 채우면 창이 화면보다 커졌음 (8380988 시안).
    let shrink_id = ui.id().with("dialog-split-nf-halfcut");
    let extras = [split_halfcut_get(ui, shrink_id.with(0), h), split_halfcut_get(ui, shrink_id.with(1), h)];
    // 보정만큼 아래 빈칸을 더해 마지막 줄까지 스크롤로 닿게 한다. 넘치는 칸(지난 화면 내용 > h)에서만 더해
    // 내용이 짧은 칸의 높이(=창 높이)는 그대로 둔다
    let overflowing = prev > h + 0.5;
    let mut viewports: Vec<(usize, Rect, f32)> = Vec::new();
    let mut tall = 0.0f32;
    let row = ui.horizontal_top(|ui| {
        let mut line_x = None;
        for right in [false, true] {
            if right {
                ui.add_space(8.0);
                line_x = Some(ui.cursor().left());
                ui.add_space(9.0);
            }
            let w = if right { (ui.available_width()).max(120.0) } else { left_w };
            let o = ui.allocate_ui_with_layout(vec2(w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(w);
                egui::ScrollArea::vertical()
                    .id_salt(if right { right_id } else { egui::Id::new("hz-split-nf-left") })
                    .max_height(h)
                    .min_scrolled_height(view)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.set_max_width(w);
                        let extra = if overflowing { extras[right as usize] } else { 0.0 };
                        if extra > 0.5 {
                            let c = ui.clip_rect();
                            ui.set_clip_rect(c.with_max_y((c.max.y - extra).max(c.min.y)));
                        }
                        body(ui, right);
                        ui.add_space(SPLIT_TAIL_PAD + extra);
                        extra
                    })
            });
            let extra = o.inner.inner;
            let vp = o.inner.inner_rect;
            viewports.push((right as usize, vp.with_max_y((vp.max.y - extra).max(vp.min.y)), o.inner.state.offset.y));
            // 보정 빈칸은 내용 높이에 넣지 않는다 (넣으면 다음 화면의 view·창 높이가 보정에 따라 바뀜)
            tall = tall.max(o.inner.content_size.y - extra);
        }
        line_x
    });
    if let Some(x) = row.inner {
        let r = row.response.rect;
        ui.painter().vline(x, r.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
    }
    if (tall - prev).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, tall));
        ui.ctx().request_repaint();
    }
    if first_for_page {
        // 이 쪽의 높이를 아직 모르면 이번 화면은 보여 주지 않고, 잰 높이로 다시 그린다
        ui.ctx().data_mut(|d| d.insert_temp(id, tall));
        ui.ctx().request_discard("split page first height");
    }
    if overflowing {
        for (side, vp, off) in viewports {
            split_halfcut_update(ui, shrink_id.with(side), h, vp, off);
        }
    }
}

/// 이 창과 그 위 층 (뒤 본창 글·단추는 빼고 잼)
fn split_layers_from(ctx: &egui::Context, layer: egui::LayerId) -> Vec<egui::LayerId> {
    let all: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    match all.iter().position(|l| *l == layer) {
        Some(i) => all[i..].iter().filter(|l| **l == layer || l.order > layer.order).copied().collect(),
        None => all,
    }
}

/// 나눔 칸 반 잘림용: 이 창과 그 위 층의 글 줄만 (다른 반 잘림 측정의 `collect_scroll_text_rows` 는 그대로 둠)
fn split_text_rows(ui: &Ui, within: Rect) -> Vec<Rect> {
    let layers = split_layers_from(ui.ctx(), ui.layer_id());
    let mut out = Vec::new();
    ui.ctx().graphics(|g| {
        for l in &layers {
            let Some(pl) = g.get(*l) else { continue };
            for cs in pl.all_entries() {
                walk_text_row_rects(&cs.shape, cs.clip_rect, within, &mut out);
            }
        }
    });
    out
}

/// 나눔 칸 반 잘림용: 이 창과 그 위 층에서 지난 화면에 누를 수 있던 칸 (클립으로 잘리기 전 크기)
fn split_widget_rects(ui: &Ui) -> Vec<Rect> {
    let ctx = ui.ctx();
    let layers: Vec<(egui::LayerId, Option<egui::emath::TSTransform>)> = split_layers_from(ctx, ui.layer_id()).into_iter().map(|l| (l, ctx.layer_transform_to_global(l))).collect();
    ctx.viewport(|vp| {
        layers
            .iter()
            .flat_map(|(l, to_global)| {
                vp.prev_pass
                    .widgets
                    .get_layer(*l)
                    .filter(|w| w.enabled && w.sense.interactive())
                    .map(move |w| to_global.map_or(w.rect, |t| t * w.rect))
            })
            .filter(|r| r.is_positive() && r.is_finite())
            .collect()
    })
}

/// 나눔 칸 한 칸의 반 잘림 보정 = 가장자리를 위로 올릴 총 높이.
/// 고정점: 지난 값(`extra`)만큼 줄인 지금 가장자리에 반만 보이는 줄이 없으면 그대로 두고, 있으면 그 줄 위로만 올린다.
/// 한 화면 안에서 많아야 8번, 줄이기만 하고, 합이 `SPLIT_HALFCUT_MAX` 를 넘으면 포기하고 지난 값을 쓴다.
/// 스크롤한 칸이 있으면 줄이 가장자리에 걸치는 게 정상이라 바꾸지 않는다.
fn split_halfcut_extra(ui: &Ui, viewports: &[(Rect, f32)], view: f32, extra: f32) -> f32 {
    let extra = extra.max(0.0);
    if viewports.is_empty() || viewports.iter().any(|(_, off)| *off > 0.5) {
        return extra;
    }
    let inside = |vp: &Rect, r: &Rect| r.height() <= view * 0.5 && r.top() > vp.top() + 8.0 && r.left() >= vp.left() - 2.0 && r.right() <= vp.right() + 2.0;
    let mut rows: Vec<Rect> = Vec::new();
    for (vp, _) in viewports {
        rows.extend(split_text_rows(ui, *vp).into_iter().filter(|r| inside(vp, r)));
    }
    // 누를 수 있는 칸은 잘리기 전 크기로 본다 (단추 테두리가 글자보다 위에서 시작해, 글자 윗변에서 자르면 테두리가 비쳤음)
    let hot: Vec<Rect> = split_widget_rects(ui).into_iter().filter(|r| viewports.iter().any(|(vp, _)| inside(vp, r))).collect();
    let start = viewports.iter().map(|(vp, _)| vp.bottom()).fold(f32::NEG_INFINITY, f32::max);
    let mut edge = start;
    for _ in 0..8 {
        let mut cut_top: Option<f32> = None;
        for r in rows.iter().chain(hot.iter()) {
            if r.top() < edge - 80.0 || r.top() > edge - 0.5 {
                continue;
            }
            if r.bottom() > edge + 1.0 {
                cut_top = Some(cut_top.map_or(r.top(), |t: f32| t.min(r.top())));
            }
        }
        let Some(t) = cut_top else { break };
        // 줄 윗변에 딱 맞춘다. 틈을 더 두면 여러 줄 글의 바로 위 줄(틈 없이 붙어 있음)이 새로 걸려 위로 계속 올라간다.
        if t >= edge - 0.25 {
            break;
        }
        edge = t;
    }
    let total = extra + (start - edge).max(0.0);
    if total > SPLIT_HALFCUT_MAX {
        extra
    } else {
        total
    }
}

/// 나눔 칸 한 칸의 반 잘림 보정 기억: (화면 높이, 배율, 칸 높이 h, 지난 스크롤 위치, 보정)
type SplitHalfcut = (f32, f32, f32, f32, f32);

fn split_halfcut_key(ui: &Ui, h: f32) -> (f32, f32, f32) {
    (ui.ctx().content_rect().height(), ui.ctx().pixels_per_point(), h)
}

fn split_halfcut_same(a: (f32, f32, f32), s: &SplitHalfcut) -> bool {
    (a.0 - s.0).abs() <= 0.5 && (a.1 - s.1).abs() <= 0.01 && (a.2 - s.2).abs() <= 0.5
}

/// 지금 칸 높이 `h` 에서 쓸 보정. 화면·배율·칸 높이가 바뀌면 0부터 다시 잰다.
/// 칸을 스크롤해 둔 동안(지난 화면 스크롤 위치 > 0)은 줄을 숨기지 않는다: 가장자리 줄 걸침은 스크롤 중엔 정상이고,
/// 숨기면 `scroll_to_me` 로 맨 아래 칸(저장 위치 「원본과 같은 폴더」)까지 내린 줄이 보정만큼 가려졌음
fn split_halfcut_get(ui: &Ui, id: egui::Id, h: f32) -> f32 {
    let key = split_halfcut_key(ui, h);
    match ui.ctx().data(|d| d.get_temp::<SplitHalfcut>(id)) {
        Some(s) if split_halfcut_same(key, &s) && s.3 <= 0.5 => s.4,
        _ => 0.0,
    }
}

/// 이번 화면이 끝난 뒤 보정을 고친다. 잴 때 쓰는 글·단추 자리는 지난 화면 것이라,
/// 스크롤 위치가 지난 화면과 같고 맨 위일 때만 잰다 (스크롤을 막 멈춘 화면에서 재면 엉뚱한 줄을 반 잘림으로 봄)
fn split_halfcut_update(ui: &Ui, id: egui::Id, h: f32, vp: Rect, off: f32) {
    let key = split_halfcut_key(ui, h);
    let old = ui.ctx().data(|d| d.get_temp::<SplitHalfcut>(id)).filter(|s| split_halfcut_same(key, s));
    let extra = old.map_or(0.0, |s| s.4);
    let steady = old.is_some_and(|s| (s.3 - off).abs() <= 0.5);
    let next = if steady && off <= 0.5 { split_halfcut_extra(ui, &[(vp, off)], h, extra) } else { extra };
    if !steady || (next - extra).abs() > 0.5 {
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp::<SplitHalfcut>(id, (key.0, key.1, key.2, off, next)));
}

/// 나눔 칸 반 잘림 보정의 상한 (단추 두 줄쯤). 넘으면 더 줄이지 않는다.
const SPLIT_HALFCUT_MAX: f32 = 64.0;

/// 암호 칸 + 눈 단추. 단추를 누르고 있는 동안만 암호가 보이고 놓으면 다시 가림 (켜 두는 상태 없음, 저장·기록 안 함).
/// 위·아래(암호/확인) 단추는 서로 영향을 주지 않는다. 창을 닫으면 숨김으로 돌아간다.
/// 돌려주는 것은 글 칸의 응답 (Enter·포커스 처리는 예전과 같음)
fn pw_show_for_shots() -> bool {
    // 시험에서는 매번 읽어, 한 프로세스 안에서 켜고 끌 수 있게 함
    if cfg!(test) {
        return std::env::var_os("HZ_TEST_PW_SHOW").is_some()
            || (std::env::var_os("HZ_UI_SHOW").is_some() && std::env::var_os("HZ_UI_PW_SHOW").is_some());
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HZ_UI_SHOW").is_some() && std::env::var_os("HZ_UI_PW_SHOW").is_some())
}

#[derive(Clone, Copy)]
struct EyeHold {
    pass: u64,
}

fn pw_text_width(width: f32, eye_w: f32, ime_w: f32, gap: f32) -> f32 {
    (width - eye_w - ime_w - gap * 2.0).max(0.0)
}

pub fn pw_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    ui.horizontal(|ui| {
        // 힌트를 섞어 같은 줄의 암호/확인 칸이 같은 임시값을 쓰지 않게 한다
        let id = ui.id().with(("hz-pw-eye", hint));
        let pass = ui.ctx().cumulative_pass_nr();
        let prev: Option<EyeHold> = ui.ctx().data(|d| d.get_temp(id));
        // 창을 닫았다가 다시 열면 pass 가 건너뛰어, 지난 누름이 남지 않는다
        let stale = prev.is_none_or(|h| pass.saturating_sub(h.pass) > 1);
        let held = (!stale && prev.is_some()) || pw_show_for_shots();
        let ime_id = ui.id().with(("hz-pw-ime", hint));
        let hangul: bool = ui.ctx().data(|d| d.get_temp(ime_id)).unwrap_or(false);
        // 글자가 칸 위아래에 잘리지 않게, 글줄 높이+여백만큼 칸을 확보
        let font = egui::TextStyle::Body.resolve(ui.style());
        let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 10.0;
        // 눈·입력기 단추의 실제 폭과 사이 간격을 빼서 입력칸 폭을 정한다.
        // 고정 70점은 「IME」처럼 넓은 단추 글자를 담지 못해 줄이 오른쪽으로 넘친다.
        let btn_pad = ui.spacing().button_padding.x * 2.0 + 2.0;
        let eye_w = 22.0_f32.max(btn_pad);
        let ime_label = hamsooni_zip::t!("가");
        let ime_font = egui::TextStyle::Small.resolve(ui.style());
        let ime_text_w = ui.fonts_mut(|f| f.layout_no_wrap(ime_label.to_string(), ime_font, egui::Color32::WHITE).size().x);
        let ime_w = 22.0_f32.max(ime_text_w + btn_pad);
        let gap = ui.spacing().item_spacing.x;
        let te_w = pw_text_width(width, eye_w, ime_w, gap);
        let te = ui.add(
            egui::TextEdit::singleline(text)
                .password(!held)
                .hint_text(hint)
                .desired_width(te_w)
                .min_size(egui::vec2(te_w, row_h))
                .margin(egui::Margin::symmetric(6, 4))
                .clip_text(true),
        );
        // 되돌리기 기록에 암호 사본이 쌓이지 않게 매 프레임 비움 (암호 칸은 되돌리기를 쓰지 않음)
        if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), te.id) {
            st.clear_undoer();
            st.store(ui.ctx(), te.id);
        }
        // 윈도우 기본 암호 칸처럼 입력기를 끔 (입력기 기록·추천에 남지 않게). 「가」를 누르면 이 칸만 한글 입력
        if te.has_focus() && !hangul {
            ui.output_mut(|o| o.ime = None);
        }
        let te_had_focus = te.has_focus();
        let tip = format!("{} ({hint})", hamsooni_zip::t!("누르고 있는 동안 암호 보기"));
        // 글꼴 글자가 윈도우에서 위아래 뒤집혀 보여서 눈 모양을 직접 그림
        let btn_h = row_h.min(28.0).max(18.0);
        let eye = named(ui.add(egui::Button::new("").min_size(egui::vec2(22.0, btn_h)).sense(egui::Sense::click_and_drag())), &tip).on_hover_text(&tip);
        paint_eye(ui, eye.rect, ui.style().interact(&eye).fg_stroke.color);
        let key_held = eye.has_focus() && ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter));
        let pointer_down = eye.is_pointer_button_down_on();
        let down = pointer_down || key_held || pw_show_for_shots();
        // 암호가 보이는 동안(또는 곧 보일 때)만 창을 화면 캡처에서 뺌. 사진 시험용 보이기 모드는 빼지 않음
        if (down || held) && !pw_show_for_shots() {
            crate::capguard::want();
        }
        let ko_tip = format!("{} ({hint})", hamsooni_zip::t!("한글로 입력: 이 칸에서 입력기를 켜요. 입력기에 글자가 남을 수 있어요"));
        let ko = named(ui.add(egui::Button::new(egui::RichText::new(hamsooni_zip::t!("가")).small()).selected(hangul).min_size(egui::vec2(22.0, btn_h))), &ko_tip).on_hover_text(&ko_tip);
        if ko.clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(ime_id, !hangul));
            te.request_focus();
        }
        // 마우스로 눈을 누르는 동안 글 칸 초점을 유지해서, 보이는 상태로 붙여넣기·입력이 되게 한다
        if pointer_down && (te_had_focus || te.lost_focus()) {
            te.request_focus();
        }
        #[cfg(test)]
        pw_eye_probe::push(hint, eye.rect, eye.id, held, te.rect, te.id);
        if down {
            ui.ctx().data_mut(|d| d.insert_temp(id, EyeHold { pass }));
        } else if prev.is_some() {
            ui.ctx().data_mut(|d| d.remove::<EyeHold>(id));
        }
        if down != held {
            ui.ctx().request_repaint();
        }
        te
    })
    .inner
}

/// 눈 모양 (위·아래 눈꺼풀 곡선 + 눈동자). 위쪽이 화면 위 (y 가 작은 쪽)
pub fn paint_eye(ui: &Ui, rect: egui::Rect, color: egui::Color32) {
    let c = rect.center();
    let (w, h) = (7.0_f32, 4.5_f32);
    let n = 12;
    let lid = |sign: f32| -> Vec<egui::Pos2> {
        (0..=n)
            .map(|i| {
                let x = -1.0 + 2.0 * i as f32 / n as f32;
                egui::pos2(c.x + x * w, c.y + sign * h * (1.0 - x * x))
            })
            .collect()
    };
    let st = egui::Stroke::new(1.4, color);
    let p = ui.painter();
    p.add(egui::Shape::line(lid(-1.0), st));
    p.add(egui::Shape::line(lid(1.0), st));
    p.circle_filled(c, 2.2, color);
}

/// 경고문의 강조 구간용: 본문 위험색보다 조금 더 진한 빨강. 나머지 문장은 `Palette::danger` 그대로 둔다.
pub fn stronger_danger(p: &Palette) -> Color32 {
    if p.dark {
        Color32::from_rgb(255, 72, 88)
    } else {
        Color32::from_rgb(156, 16, 40)
    }
}

/// egui `strong()`은 이 앱에서 색만 바뀌고 굵은 글꼴이 없어요. 같은 글자를 가로로 한 픽셀 겹쳐 그려요.
/// 겹친 글자는 그물로 그려, 반 걸림·맞춤 검사가 글자 자리를 두 번 세지 않게 해요.
/// 한 줄 갈레를 tessellate 하면 클립과 상관없이 그 줄 그물이 통째로 나오므로,
/// `<<강조>>` 구간에 드는 글자의 꼭짓점만 골라 1픽셀 옮겨 덧그린다.
fn mesh_of_glyph_range(ui: &Ui, row: &egui::epaint::text::PlacedRow, first_gi: usize, last_gi: usize, offset: egui::Vec2) -> Option<egui::epaint::Mesh> {
    let glyphs = &row.glyphs;
    if first_gi > last_gi || last_gi >= glyphs.len() {
        return None;
    }
    let src = &row.visuals.mesh;
    let v0 = glyphs[first_gi].first_vertex as usize;
    let v1 = glyphs
        .get(last_gi + 1)
        .map(|g| g.first_vertex as usize)
        .unwrap_or(row.visuals.glyph_vertex_range.end);
    if v1 <= v0 || v1 > src.vertices.len() {
        return None;
    }
    // 줄 그물의 UV는 텍셀 좌표라, 화면에 넣기 전에 텍스처 크기로 나눠요.
    let uv_scale = ui.ctx().tex_manager().read().meta(src.texture_id).map_or(egui::vec2(1.0, 1.0), |m| {
        egui::vec2(1.0 / (m.size[0] as f32).max(1.0), 1.0 / (m.size[1] as f32).max(1.0))
    });
    let mut out = egui::epaint::Mesh::with_texture(src.texture_id);
    out.vertices.extend(src.vertices[v0..v1].iter().map(|v| egui::epaint::Vertex {
        pos: v.pos + offset,
        uv: (v.uv.to_vec2() * uv_scale).to_pos2(),
        color: v.color,
    }));
    let base = v0 as u32;
    for tri in src.indices.chunks_exact(3) {
        let a = tri[0] as usize;
        let b = tri[1] as usize;
        let c = tri[2] as usize;
        if a >= v0 && a < v1 && b >= v0 && b < v1 && c >= v0 && c < v1 {
            out.indices.extend_from_slice(&[tri[0] - base, tri[1] - base, tri[2] - base]);
        }
    }
    if out.indices.is_empty() { None } else { Some(out) }
}

/// 갈레 글리프를 원문 바이트에 맞춘다.
///
/// 에페인트는 글자보다 글리프가 적을 때(합자) 빈 이음 글리프를 넣어 `glyphs == chars` 를 지키지만,
/// 한 글자가 여러 글리프로 쪼개지면(한글 음절 등) 같은 `chr` 가 반복되고 바이트를 글리프마다
/// 더하면 커서가 앞으로 새어, 구간 끝 글자의 뒷글리프가 가짜 굵게에서 빠진다.
fn glyph_plain_bytes(galley: &egui::Galley) -> Vec<(usize, usize, usize)> {
    // (줄, 글리프 자리, job.text 시작 바이트)
    let text = &galley.job.text;
    let nl_rows = galley.rows.iter().filter(|r| r.ends_with_newline).count();
    let mut remaining_glyphs: usize = galley.rows.iter().map(|r| r.glyphs.len()).sum();
    let mut remaining_chars = text.chars().count().saturating_sub(nl_rows);
    let mut byte = 0usize;
    let mut out = Vec::new();
    for (ri, row) in galley.rows.iter().enumerate() {
        let mut gi = 0usize;
        while gi < row.glyphs.len() {
            let Some(ch) = text.get(byte..).and_then(|s| s.chars().next()) else {
                break;
            };
            let mut n = 1usize;
            while gi + n < row.glyphs.len()
                && row.glyphs[gi + n].chr == ch
                && remaining_glyphs.saturating_sub(n) > remaining_chars.saturating_sub(1)
            {
                n += 1;
            }
            for k in 0..n {
                out.push((ri, gi + k, byte));
            }
            byte += ch.len_utf8();
            remaining_glyphs = remaining_glyphs.saturating_sub(n);
            remaining_chars = remaining_chars.saturating_sub(1);
            gi += n;
        }
        if row.ends_with_newline && text.get(byte..).is_some_and(|s| s.starts_with('\n')) {
            byte += 1;
        }
    }
    out
}

/// 갈레 글자 자리를 바이트로 따라가, 강조 구간이 한 줄 안에서 이어진 덩어리를 돌려준다.
fn emph_runs(galley: &egui::Galley, spans: &[(usize, usize)]) -> Vec<(usize, usize, usize, String)> {
    // (row, first_glyph, last_glyph inclusive, text)
    let mut out = Vec::new();
    if spans.is_empty() {
        return out;
    }
    let mapped = glyph_plain_bytes(galley);
    let mut i = 0usize;
    while i < mapped.len() {
        let (ri, gi, byte) = mapped[i];
        let in_emph = spans.iter().any(|&(s, e)| byte >= s && byte < e);
        if !in_emph {
            i += 1;
            continue;
        }
        let mut buf = galley.rows[ri].glyphs[gi].chr.to_string();
        let mut last = gi;
        let mut last_byte = byte;
        i += 1;
        while i < mapped.len() {
            let (r2, g2, b2) = mapped[i];
            if r2 != ri {
                break;
            }
            if !spans.iter().any(|&(s, e)| b2 >= s && b2 < e) {
                break;
            }
            if b2 != last_byte {
                buf.push(galley.rows[r2].glyphs[g2].chr);
                last_byte = b2;
            }
            last = g2;
            i += 1;
        }
        out.push((ri, gi, last, buf));
    }
    out
}

/// `spans` 바이트 구간에 드는 글자의 그물만 가로 1픽셀 옮겨 덧그린다. 나머지 글자는 한 번만 그린다.
fn paint_emph_span_fake_bold(ui: &Ui, origin: egui::Pos2, galley: &std::sync::Arc<egui::Galley>, spans: &[(usize, usize)], _color: Color32) {
    let px = 1.0 / ui.ctx().pixels_per_point().max(0.5);
    let painter = ui.painter();
    for (ri, first_gi, last_gi, _) in emph_runs(galley, spans) {
        let Some(row) = galley.rows.get(ri) else { continue };
        let offset = origin.to_vec2() + row.pos.to_vec2() + egui::vec2(px, 0.0);
        if let Some(mesh) = mesh_of_glyph_range(ui, row, first_gi, last_gi, offset) {
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}

/// 위험색 경고문. `<<강조>>` 구간만 조금 더 진한 빨강과 가짜 굵게로 그리고, 나머지 문장은 보통 위험색이다.
pub fn danger_emph_label(ui: &mut Ui, p: &Palette, marked: &str) -> egui::Response {
    danger_emph_label_ex(ui, p, marked, true)
}

fn danger_emph_label_ex(ui: &mut Ui, p: &Palette, marked: &str, overdraw: bool) -> egui::Response {
    let (plain, spans) = hamsooni_zip::i18n::split_emph(marked);
    let body = egui::TextStyle::Body.resolve(ui.style());
    let normal = p.danger;
    let emph = stronger_danger(p);
    let fmt = |c: Color32| egui::text::TextFormat { font_id: body.clone(), color: c, ..Default::default() };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    let mut at = 0usize;
    for &(s, e) in &spans {
        if s < at || e < s || e > plain.len() || !plain.is_char_boundary(s) || !plain.is_char_boundary(e) {
            continue;
        }
        if s > at {
            job.append(&plain[at..s], 0.0, fmt(normal));
        }
        if e > s {
            job.append(&plain[s..e], 0.0, fmt(emph));
        }
        at = e;
    }
    if at < plain.len() {
        job.append(&plain[at..], 0.0, fmt(normal));
    }
    if job.sections.is_empty() {
        job.append(&plain, 0.0, fmt(normal));
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let resp = ui.allocate_response(galley.size(), egui::Sense::hover());
    let origin = resp.rect.min;
    ui.painter().galley(origin, galley.clone(), Color32::PLACEHOLDER);
    if overdraw {
        paint_emph_span_fake_bold(ui, origin, &galley, &spans, emph);
    }
    // 직접 그린 글자는 접근성 트리에 안 올라가므로, 화면 읽기에는 표(<< >>)를 뺀 문장을 그대로 넘긴다. 보이는 모양은 그대로.
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &plain));
    resp
}

pub fn dialog_body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    dialog_body_reserve(ui, 0.0, add)
}

/// 짧은 안내 창용 `dialog_body`: 창 높이가 화면이 아니라 내용을 따름 (단추 아래 빈 칸 없음)
pub fn dialog_fit_body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.ctx().data_mut(|d| d.insert_temp(ui.id().with("dialog-body-fit"), true));
    dialog_body(ui, add)
}

/// 스크롤 없이, 지금 자리부터 화면 안쪽까지만 쓰는 칸. 안의 고정 줄이 창을 화면 밖으로 밀지 않게 한다.
#[allow(dead_code)]
pub fn dialog_capped<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let cap = body_room(ui);
    if cap <= 0.0 {
        return None;
    }
    let w = ui.available_width();
    let origin = ui.cursor().min;
    let rect = Rect::from_min_size(origin, vec2(w, cap));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_width(w);
    child.set_max_height(cap);
    child.set_clip_rect(rect.intersect(child.clip_rect()));
    let out = add(&mut child);
    ui.advance_cursor_after_rect(rect);
    Some(out)
}

/// 대화상자 안 지금 자리부터 창 아래 끝까지 쓸 수 있는 높이: 창이 화면 안에서 가질 수 있는 가장 큰 높이에서
/// 본문 위 내용(제목 줄 포함)·창 안쪽 여백을 뺀다.
/// 지난 화면의 창 크기로 재면 창이 한 번 작아진 뒤(창을 줄였다 키움 등) 다시 커지지 않는다.
/// 본문 높이를 정할 때 쓰는 본문 위쪽 자리. 제목 띠로 대화상자를 아래로 옮기면 커서가 내려가
/// 화면 아래까지 남은 높이가 줄어, 옮긴 만큼 창 높이가 줄고 놓은 뒤에도 그대로였음.
/// 옮긴 창은 끌기 전 자리(더 아래면 그쪽)로 재고, 화면 밖으로 나가는 것은 자리 옮기기(dialog_on_screen_pos)가 막는다.
fn dialog_room_top(ui: &Ui) -> f32 {
    let cur = ui.cursor().top();
    let ctx = ui.ctx();
    let layer = ui.layer_id().id;
    let screen = ctx.content_rect().size();
    let id = layer.with("hz-dialog-room-top");
    let moved = ctx.data(|d| d.get_temp::<bool>(layer.with("hz-dialog-user-moved"))).unwrap_or(false);
    let saved: Option<(f32, f32, f32)> = ctx.data(|d| d.get_temp(id));
    match saved {
        Some((sw, sh, top)) if (sw - screen.x).abs() <= 0.5 && (sh - screen.y).abs() <= 0.5 => {
            if moved {
                top.min(cur)
            } else {
                ctx.data_mut(|d| d.insert_temp(id, (screen.x, screen.y, cur)));
                cur
            }
        }
        _ => {
            ctx.data_mut(|d| d.insert_temp(id, (screen.x, screen.y, cur)));
            cur
        }
    }
}

fn body_room(ui: &Ui) -> f32 {
    let pad = ui.spacing().window_margin.bottomf();
    // 대화상자 아래가 화면 안 12점 틈 안에 남게, 지금 커서부터 허용된 맨 아래까지.
    // content_rect.height() 에서 위쪽 클립을 더하면 본문이 과대해져 창이 화면보다 커진다.
    let bottom = ui.ctx().content_rect().shrink(12.0).bottom() - pad;
    (bottom - dialog_room_top(ui)).max(0.0)
}

/// 아래 고정 줄(버튼 줄 등)이 차지할 높이 `reserve` 를 빼고 남는 만큼만 스크롤 영역으로 쓴다
pub fn dialog_body_reserve<R>(ui: &mut Ui, reserve: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    dialog_body_reserve_ex(ui, reserve, true, add)
}

/// dialog_body 의 보이는 높이: 창 넘침(over)·반 잘림 보정(extra)을 빼되 최소 본문 높이(min_body) 밑으로는 줄이지 않고,
/// 그 바닥에 막혀 못 줄인 보정은 그리기 범위로 자를 양(floor_cut)으로 돌려준다. keep(잠긴 높이) 프레임은 지난 값을 그대로 씀.
/// 제네릭 dialog_body_reserve_ex 가 호출하는 곳마다 복사되지 않게 따로 뺐다 (650efb0 에서 exe +22KB)
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn dialog_body_view_floor(ui: &Ui, keep: bool, snap: bool, view: f32, extra: f32, over: f32, screen_h: f32, min_body: f32) -> (f32, f32) {
    let floor_id = ui.id().with("dialog-body-floor-cut");
    let (shrunk, want) = if keep {
        // 잠긴 높이: 높이는 그대로, 자를 양은 아래에서 이번 화면에 다시 맞춘다 (지난 값을 쌓지 않음)
        let want: f32 = if snap { ui.ctx().data(|d| d.get_temp::<f32>(floor_id)).unwrap_or(0.0) } else { 0.0 };
        (view, want)
    } else {
        let view = if screen_h > 360.0 && over > 0.5 {
            (view - over - 4.0).max(min_body)
        } else {
            view
        };
        let shrunk = (view - extra).max(min_body);
        let want = if snap { (shrunk - (view - extra)).max(0.0) } else { 0.0 };
        ui.ctx().data_mut(|d| d.insert_temp(floor_id, want));
        (shrunk, want)
    };
    if want <= 0.5 {
        return (shrunk, 0.0);
    }
    // 자른 아래 끝에 반 걸리는 글 줄이 있으면 그 줄 위까지 자른다. 지난 화면의 글 줄 자리(스크롤 칸 기준 상대 위치)로
    // 이번 화면에서 바로 계산하고, 자른 양을 다음 화면 보정에 더하지 않는다 (쌓으면 560 쉬운 모드 NAS·USB 줄이 통째로 가려졌음).
    // 바닥에 막힌 잠그기 560 「압축영수증」 줄이 clip 에 반만 보였음
    let rows: Vec<Rect> = ui.ctx().data(|d| d.get_temp(ui.id().with("dialog-body-text-rows"))).unwrap_or_default();
    let vp: Option<Rect> = ui.ctx().data(|d| d.get_temp(ui.id().with("dialog-body-viewport")));
    let mut bottom = shrunk - want;
    if let Some(vp) = vp {
        for _ in 0..4 {
            let mut moved = false;
            for r in &rows {
                let (t, b) = (r.top() - vp.top(), r.bottom() - vp.top());
                if r.height() > shrunk * 0.5 || t <= 8.0 || t >= bottom - 3.0 || b <= bottom + 2.5 {
                    continue;
                }
                bottom = t - 1.0;
                moved = true;
            }
            if !moved {
                break;
            }
        }
    }
    (shrunk, (shrunk - bottom.max(0.0)).max(0.0))
}

/// 그리기 범위(clip) 아래를 `cut` 만큼 줄인다 (0.5 이하면 그대로)
#[inline(never)]
fn clip_bottom_by(ui: &mut Ui, cut: f32) {
    if cut > 0.5 {
        let c = ui.clip_rect();
        ui.set_clip_rect(c.with_max_y((c.max.y - cut).max(c.min.y)));
    }
}

/// `snap` 이 거짓이면 보이는 높이를 반 걸린 위젯 때문에 줄이지 않는다.
/// 정리 표는 아래 단추 자리를 먼저 빼고, 남은 칸을 표가 쓰며 줄 단위로 자른다.
pub fn dialog_body_reserve_ex<R>(ui: &mut Ui, reserve: f32, snap: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    // 창이 화면 안 12점 틈에 드는 높이까지 본문을 쓴다. dialog_limits 의 100점 여백만 쓰면
    // 작은 화면에서 표가 한 줄로 줄어든다.
    let style = ui.ctx().global_style();
    let title_h = ui.ctx().fonts_mut(|f| f.row_height(&egui::TextStyle::Heading.resolve(&style))) + style.spacing.window_margin.sum().y;
    let area_h = ui.ctx().content_rect().shrink(12.0).height();
    let win_cap = (area_h - title_h).max(200.0);
    let mut cap = (win_cap - reserve).max(80.0);
    let screen_h = ui.ctx().content_rect().height();
    // 본문 아래가 화면 밖으로 나가지 않게 (아주 짧은 화면은 표 두 줄을 위해 이 제한을 쓰지 않음)
    let screen_room = ui.ctx().content_rect().bottom() - 1.0 - dialog_room_top(ui)
        - reserve - 8.0 - ui.spacing().window_margin.bottomf();
    // 아주 짧은 화면은 표 두 줄을 위해 이 제한을 쓰지 않음
    if screen_h > 360.0 && screen_room.is_finite() {
        cap = cap.min(screen_room.max(40.0));
    }

    let id_n = ui.id().with("dialog-body-n");
    let n: u32 = ui.ctx().data(|d| d.get_temp(id_n)).unwrap_or(0);
    ui.ctx().data_mut(|d| d.insert_temp(id_n, n.saturating_add(1)));
    let over: f32 = overflow_extra(ui.ctx(), ui.layer_id().id);
    let ppp = ui.ctx().pixels_per_point();
    let shrink_id = ui.id().with("dialog-body-over-shrink");
    let prev: Option<(f32, f32, f32)> = ui.ctx().data(|d| d.get_temp(shrink_id));
    let shrink = if screen_h > 360.0 {
        match prev {
            Some((sh, lp, s)) if (sh - screen_h).abs() <= 0.5 && (lp - ppp).abs() <= 0.01 => {
                if over > 0.5 { s.max(over + 16.0) } else { s }
            }
            _ if over > 0.5 && n >= 2 => over + 16.0,
            _ => 0.0,
        }
    } else {
        0.0
    };
    if n >= 4 && screen_h > 360.0 {
        ui.ctx().data_mut(|d| d.insert_temp(shrink_id, (screen_h, ppp, shrink)));
    }
    // 화면 안에 남을 때는 80점을 유지하고, 그렇지 않으면 창이 화면을 넘지 않게 더 줄인다.
    // 짧은 화면은 표 두 줄을 위해 본문 80점을 유지한다. 853×432처럼 여유 있는 화면만 더 줄인다.
    let mut min_body: f32 = if screen_h > 360.0 && screen_h - 24.0 - title_h - reserve < 80.0 { 40.0 } else { 80.0 };
    // 잠그기 선택 목록처럼 짧은 화면에서 최소 80점만 쓰면 첫 줄이 반만 잘릴 수 있어, 창이 더 큰 최소를 요청할 수 있다.
    if let Some(need) = ui.ctx().data(|d| d.get_temp::<f32>(ui.layer_id().id.with("hz-dialog-min-body"))) {
        min_body = min_body.max(need);
    }
    cap = (cap - shrink).max(min_body);
    // 창 모서리 둥글기·안쪽 여백(둘 다 16)만큼 아래에서 떼어, 스크롤 가장자리에 항목이 반만 잘리지 않게 한다.
    // 아래 고정 줄이 있으면 본문은 구분선 위에서 끝나므로, 모서리 여백을 또 빼지 않는다
    // (빼면 마지막 칸이 잘리고 빈 칸만 남는다). 정리 표처럼 아래 줄이 있는 창은 보이는 높이에서
    // 모서리 여백을 또 빼지 않아, 표가 한두 줄로 줄지 않게 한다.
    let chrome = ui.spacing().window_margin.bottomf().max(16.0);
    let edge = if reserve > 0.0 { 0.0 } else { chrome };
    let visible = body_room(ui) - reserve - edge;
    let short = ui.ctx().content_rect().height() <= 450.0;
    // 정리 표(snap=false)의 compact 본문에서 6점을 더 빼면, 걸러 보기 줄을 둔 채
    // CJK 두 줄 요약 둘째 줄이 안 들어간다. 아래 단추 자리는 reserve 로 이미 뺐다.
    let h = if !snap && short {
        cap.max(min_body)
    } else if n >= 3 && visible.is_finite() && visible > 80.0 && visible < cap {
        visible
    } else {
        cap
    };
    let id = ui.id().with("dialog-body-h");
    let prev: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(0.0);
    // 첫 프레임·내용이 상한보다 길면 보이는 높이를 고정해 창이 내용만큼 커지지 않게 한다.
    // 짧은 창은 다음 프레임에 내용 높이로 줄인다.
    // 큰 화면의 정리 표(snap=false)는 화면 상한까지 써서 창이 본창과 같이 커진다.
    // 짧은 화면은 예전처럼 내용 높이를 써서 두 줄·아래 단추가 잘리지 않게 한다.
    // 그 밖의 창은 같은 화면에서 내용이 길다고 더 키우지 않고, 화면이 커지면 따라 늘린다.
    let fill_tidy = !snap && !short;
    // 내용 높이에 맞추는 창: 화면이 커졌는지는 지난 상한(h)과 비교
    let fit = ui.ctx().data(|d| d.get_temp::<bool>(ui.id().with("dialog-body-fit"))).unwrap_or(false);
    if fit {
        ui.ctx().data_mut(|d| d.insert_temp(ui.layer_id().id.with("hz-dialog-fit"), true));
    }
    let id_hcap = ui.id().with("dialog-body-hcap");
    let prev_h: f32 = ui.ctx().data(|d| d.get_temp(id_hcap)).unwrap_or(0.0);
    if (prev_h - h).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id_hcap, h));
    }
    // 정리 창(snap=false)은 표가 본문의 남은 높이를 채우므로 1.0 계산을 그대로 쓴다.
    let grew = if !snap && !fit {
        h > prev + 16.0
    } else {
        prev_h > 0.0 && h > prev_h + 16.0 && prev + 0.5 >= prev_h
    };
    let id_content = ui.id().with("dialog-body-content");
    let content: f32 = ui.ctx().data(|d| d.get_temp(id_content)).unwrap_or(0.0);
    let base = if fill_tidy || prev <= 0.0 || prev > h + 0.5 || grew {
        h
    } else if snap && content > 0.5 && (content - prev).abs() > 2.0 && (prev < prev_h - 0.5 || (fit && content < prev - 0.5)) {
        content.min(h)
    } else {
        prev
    };
    // 첫 화면은 버리고 내용 높이로 다시 그리기
    if fit && prev <= 0.0 && !fill_tidy {
        ui.ctx().request_discard("dialog first measure");
    }
    // 아래 가장자리에 반만 걸린 단추·선택 상자가 있으면 그 위까지 높이를 줄인다.
    // 줄인 높이는 기준 높이(base)나 내용 높이가 바뀔 때만 다시 잰다: 휠로 내용이 움직일 때마다 다시 재면 창이 점점 작아지고,
    // 처음 몇 프레임(접기 칸이 펼쳐지는 중)에 잰 값을 계속 쓰면 창 크기를 바꿨다 되돌렸을 때 높이가 달라진다.
    // 높이는 기준 높이 그대로 둔다. 아래 가장자리에 반 걸린 줄은 그린 뒤 이번 화면 clip 만 잘라 가린다 (split_clip_halfcut, 나뉜 창과 같은 방식).
    // 예전엔 지난 화면 viewport 아래 끝에서 반 걸린 줄을 찾아 높이를 줄이고 반잘림 보정(extra)을 또 빼, 잠기기 전 몇 화면 동안
    // 계속 줄어 640×400@2 도움말 창이 174점(화면 절반)·본문 80점 바닥까지 내려갔고, 잠긴 높이는 줄 경계에 안 맞아 마지막 줄이 반만 남았음.
    let view = base;
    // 화면·배율·아래 줄·내용이 그대로면 자리를 잡은 뒤 높이를 유지한다.
    // 휠로 본문이 움직일 때마다 다시 재면 창이 조금씩 내려가거나 화면 밖으로 나간다.
    let screen_h = ui.ctx().content_rect().height();
    let screen_w = ui.ctx().content_rect().width();
    let ppp = ui.ctx().pixels_per_point();
    let id_lock = ui.id().with("dialog-body-lock");
    let locked: Option<(f32, f32, f32, f32, f32, f32)> = ui.ctx().data(|d| d.get_temp(id_lock));
    let (view, keep) = match locked {
        Some((sh, sw, lp, lr, lc, lv))
            if n >= 8
                && (sh - screen_h).abs() <= 0.5
                && (sw - screen_w).abs() <= 0.5
                && (lp - ppp).abs() <= 0.01
                && (lr - reserve).abs() <= 0.5
                && !(if snap {
                    (lc - content).abs() > 2.0 && (lv < h - 0.5 || (fit && (lc < lv - 0.5 || content < lv - 0.5)))
                } else {
                    fit && (lc - content).abs() > 2.0 && (lc < lv - 0.5 || content < lv - 0.5)
                }) =>
        {
            // 화면·배율·아래 줄이 같으면 휠·안쪽 스크롤로 내용 높이가 조금 바뀌어도 창 크기를 유지한다.
            (lv.min(cap).max(min_body), true)
        }
        _ => {
            if n >= 8 {
                ui.ctx().data_mut(|d| d.insert_temp(id_lock, (screen_h, screen_w, ppp, reserve, content, view)));
            }
            (view, false)
        }
    };
    // 지난 화면에서 창이 화면 밖으로 나갔으면 본문을 그만큼 줄여 다음 화면에 안으로 넣는다.
    // 줄인 높이를 고정값에도 적어, 다음 화면에 큰 값으로 돌아가지 않게 한다.
    // 자리를 잡은 뒤에는 반잘림·넘침이 휠로 바뀌어도 높이를 다시 빼거나 더하지 않는다 (창이 커지거나 줄어듦).
    let over: f32 = overflow_extra(ui.ctx(), ui.layer_id().id);
    let extra: f32 = 0.0;
    // 최소 본문 높이(min_body)에 막혀 반 잘림 보정(extra)을 높이로 다 못 줄이면, 못 줄인 만큼은 그리기 범위(clip)만 줄인다.
    // (좁은 설정 560 테마 칸: 보정 14점이 80점 바닥에 막혀 「윈도우 설정 따라·밝게·어둡게」 줄이 3점만 보였음)
    let (view, floor_cut) = dialog_body_view_floor(ui, keep, snap, view, extra, over, screen_h, min_body);
    if !keep && n >= 8 {
        ui.ctx().data_mut(|d| d.insert_temp(ui.id().with("dialog-body-lock"), (screen_h, screen_w, ppp, reserve, content, view)));
    }
    // 예약 창(dialog_scroll_footer)이 이 경로를 씀. 쉬고 있을 때도 막대가 보이게.
    ui.style_mut().spacing.scroll = dialog_solid_scroll();
    let width = ui.available_width().min(dialog_inner_width(ui));
    let layer = ui.layer_id();
    let start = ui.ctx().graphics(|g| g.get(layer).map_or(0, |pl| pl.next_idx().0));
    let mut content_origin_y = f32::NAN;
    let o = ui.allocate_ui(egui::vec2(width, view), |ui| {
        ui.set_min_height(view);
        ui.set_max_height(view);
        // 정리 표(snap=false)는 표 안에서 이미 스크롤한다. 본문 세로 막대가 생기면
        // 표 폭이 줄어 영수증이 붙은 이름이 가운데서 … 로 잘린다 (92ee6a6 에서는 들어갔음).
        let vscroll = if snap {
            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
        } else {
            egui::scroll_area::ScrollBarVisibility::AlwaysHidden
        };
        egui::ScrollArea::vertical()
            .id_salt("dialog-body")
            .auto_shrink([false, false])
            .max_height(view)
            .min_scrolled_height(view)
            .scroll_bar_visibility(vscroll)
            .show(ui, |ui| {
                content_origin_y = ui.cursor().min.y;
                let w = ui.available_width();
                ui.set_max_width(w);
                clip_bottom_by(ui, floor_cut);
                let r = add(ui);
                ui.add_space(edge);
                r
            })
    }).inner;
    if snap {
        // 본문 스크롤의 글 clip 은 가로로 창 clip 만큼 넓어(본문 칸보다 왼쪽에서 시작), 본문 칸 폭으로 고르면 자를 그림을 못 찾는다.
        // start 뒤 그림은 모두 이 본문 것이라 가로는 창 clip 폭을 쓰고, 세로는 본문 칸과 창 clip 이 겹치는 곳까지.
        let c = ui.clip_rect();
        let y = o.inner_rect.intersect(c);
        let shown = Rect::from_x_y_ranges(c.min.x.min(o.inner_rect.min.x)..=c.max.x.max(o.inner_rect.max.x), y.y_range());
        split_clip_halfcut(ui, layer, start, shown, view, false, true);
    }
    if snap {
        let c = ui.clip_rect();
        let y = o.inner_rect.intersect(c);
        let shown = Rect::from_x_y_ranges(c.min.x.min(o.inner_rect.min.x)..=c.max.x.max(o.inner_rect.max.x), y.y_range());
        let vp = o.inner_rect.intersect(c);
        ui.ctx().data_mut(|d| d.insert_temp(o.id.with("hz-dialog-scroll-meta"), (content_origin_y, reserve)));
        dialog_scroll_halfcut(ui, layer, start, vp, shown, &o);
    }
    if (o.content_size.y - content).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id_content, o.content_size.y));
    }
    let next = if fill_tidy || o.content_size.y > h { h } else { o.content_size.y.max(1.0) };
    if !keep && (next - prev).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, next));
        ui.ctx().request_repaint();
    }
    o.inner
}


#[derive(Clone)]
struct DialogScrollCache {
    sig: (f32, f32, f32, f32, f32, f32),
    rows: Vec<(f32, f32)>,
    last_cy_bot: f32,
    end_sticky: bool,
    last_dir: i8,
    prev_off: f32,
    settled: bool,
    end_floor: Option<f32>,
}

impl DialogScrollCache {
    fn clear_rows(&mut self) {
        self.rows.clear();
        self.last_cy_bot = 0.0;
        self.end_sticky = false;
        self.end_floor = None;
    }

    fn reset_layout(&mut self, sig: (f32, f32, f32, f32, f32, f32), prev_off: f32) {
        *self = Self {
            sig,
            rows: Vec::new(),
            last_cy_bot: 0.0,
            end_sticky: false,
            last_dir: 0,
            prev_off,
            settled: false,
            end_floor: None,
        };
    }
}

/// 아래 그리기 범위. 칸 아래끝을 가로지르는 줄이 `bot_limit` 안에 온전히 들어오면 그 줄 아래까지 늘리고,
/// `bot_limit`을 넘으면 그 줄의 윗끝 바로 위에서 가린다. 범위를 그 한계에서 잘라 글자가 반만 남지 않게 한다.

/// 위끝을 가로지르는 잉크를 숨길지. 논리 줄이 위끝보다 위에 있으면 줄이 스크롤로 걸린 것이라 숨긴다.
/// 논리 줄은 안에 있고 위로 나간 잉크만 넘으면 숨기지 않는다.
fn top_ink_hides_row(logical_top_px: i32, clip_top_px: i32) -> bool {
    logical_top_px + 1 < clip_top_px
}

/// 위쪽 그리기 범위(물리 픽셀) 보정.
/// 위끝을 가로지르거나 맞닿아 내려온 이전 줄 잉크가 있으면 그 잉크 아랫끝 너머(+1px, 다음 줄 잉크 위끝 안쪽)로
/// 위끝을 내려 이전 줄 조각(꼬리)이 남지 않게 한다. 논리 줄은 안에 있고 윗 성조 등만 위로 나간 경우는 숨기지 않는다.
fn top_ink_clip_px(ct: i32, pane_top_px: i32, rows: &[(i32, i32, i32)]) -> i32 {
    let mut new_top = ct;
    for &(it, ib, logical_top_px) in rows {
        if it < ct && ib >= ct {
            if top_ink_hides_row(logical_top_px, ct) {
                let next_it = rows
                    .iter()
                    .filter(|&&(ot, _, _)| ot >= ib)
                    .map(|&(ot, _, _)| ot)
                    .min();
                let target = next_it.map_or(ib + 1, |nt| (ib + 1).min(nt)).max(ib);
                new_top = new_top.max(target);
            } else if ib > ct && it >= pane_top_px {
                new_top = new_top.min(it);
            }
        }
    }
    new_top
}

/// 위끝에 가려진 부모 줄(예: 파일명) 바로 아래에 이어진 짧은 들여쓰기 설명 줄이 홀로 남지 않도록 함께 가린다.
/// 들여쓰기된 줄이 1~2줄 이어진 뒤 곧바로 부모 가로 자리로 되돌아올 때만 설명 줄로 보고,
/// 접기 구역(CollapsingHeader)처럼 여러 줄이 계속 들여쓰기된 목록은 건드리지 않는다.
fn hide_orphaned_indented_sublines_px(ct: i32, rows: &[(f32, i32, i32)]) -> i32 {
    if rows.is_empty() {
        return ct;
    }
    let mut sorted: Vec<(f32, i32, i32)> = rows.to_vec();
    sorted.sort_by_key(|&(_, t, _)| t);
    let mut merged: Vec<(f32, i32, i32)> = Vec::with_capacity(sorted.len());
    for (l, t, b) in sorted {
        if let Some(last) = merged.last_mut() {
            let ov = last.2.min(b) - last.1.max(t);
            let hmin = (last.2 - last.1).min(b - t).max(1);
            if ov > hmin / 2 {
                last.0 = last.0.min(l);
                last.1 = last.1.min(t);
                last.2 = last.2.max(b);
                continue;
            }
        }
        merged.push((l, t, b));
    }
    let Some(first_vis) = merged.iter().position(|&(_, t, _)| t >= ct) else {
        return ct;
    };
    let cur = merged[first_vis];
    if first_vis > 0 {
        let prev = merged[first_vis - 1];
        if cur.0 < prev.0 + 4.0 {
            return ct;
        }
        let max_gap = (((prev.2 - prev.1).max(cur.2 - cur.1).max(1)) as f32 * 2.5).round() as i32;
        if cur.1 - prev.2 > max_gap {
            return ct;
        }
        let mut last_ind = first_vis;
        while last_ind + 1 < merged.len() && (last_ind - first_vis) < 2 {
            let nxt = merged[last_ind + 1];
            if nxt.0 >= prev.0 + 4.0 {
                let gap_lim = (((merged[last_ind].2 - merged[last_ind].1).max(nxt.2 - nxt.1).max(1)) as f32 * 2.5).round() as i32;
                if nxt.1 - merged[last_ind].2 <= gap_lim {
                    last_ind += 1;
                    continue;
                }
            }
            break;
        }
        let Some(&after) = merged.get(last_ind + 1) else {
            return ct;
        };
        if after.0 > prev.0 + 2.0 {
            return ct;
        }
        return (merged[last_ind].2 + 1).min(after.1).max(ct);
    }
    // 부모 줄이 클립 위로 완전히 스크롤돼 egui 가 그리기를 건너뛴 경우(first_vis == 0):
    // 첫 보이는 줄이 다음 줄보다 4..28pt 들여쓰기돼 있고, 그 다음 줄이 다시 같은 패턴으로 들여쓰기되면
    // 홀로 남은 설명 줄로 보고 다음 부모 줄 위까지 가린다.
    let mut last_ind = 0usize;
    while last_ind + 1 < merged.len() && last_ind < 2 {
        let nxt = merged[last_ind + 1];
        if (nxt.0 - cur.0).abs() <= 2.0 {
            let gap_lim = (((merged[last_ind].2 - merged[last_ind].1).max(nxt.2 - nxt.1).max(1)) as f32 * 2.5).round() as i32;
            if nxt.1 - merged[last_ind].2 <= gap_lim {
                last_ind += 1;
                continue;
            }
        }
        break;
    }
    let Some(&after) = merged.get(last_ind + 1) else {
        return ct;
    };
    let indent = cur.0 - after.0;
    if !(4.0..=28.0).contains(&indent) {
        return ct;
    }
    let Some(&after_sub) = merged.get(last_ind + 2) else {
        return ct;
    };
    if after_sub.0 < after.0 + 4.0 {
        return ct;
    }
    (merged[last_ind].2 + 1).min(after.1).max(ct)
}

/// 이전 구역의 세로 안내선(CollapsingHeader 들여쓰기 선 등)이 클립 위끝을 가로질러 내려왔다가
/// 다음 보이는 글자 줄 위끝 이전에 끝나면 그 꼬리 아래끝(+1px)까지 클립 위끝을 내려 지운다.
/// 현재 보이는 구역의 세로선(다음 글자 줄 아래까지 계속 이어지는 선)은 건드리지 않는다.
fn top_vline_tail_clip_px(ct: i32, next_text_top_px: Option<i32>, vlines: &[(i32, i32)]) -> i32 {
    let Some(nt) = next_text_top_px else {
        return ct;
    };
    let mut new_top = ct;
    for &(vt, vb) in vlines {
        if vt < ct && vb >= ct && vb <= nt {
            new_top = new_top.max((vb + 1).min(nt));
        }
    }
    new_top
}

/// 안쪽 스크롤 영역에 실제로 보이는 줄이 하나도 남지 않았는데, 그 안쪽 스크롤 손잡이만
/// 바닥 경계에 덩그러니 남은 상태인지 판정한다. 바깥 스크롤 막대는 건드리지 않는다.
fn is_orphan_inner_scrollbar_stump(r: Rect, clip: Rect, vp: Rect, half_px: f32, actually_visible_rows: &[Rect]) -> bool {
    let w = r.width();
    let h = r.height();
    if !(w > 0.5 && w <= 14.0 && h >= 6.0 && h > w * 1.5) {
        return false;
    }
    if r.left() < vp.left() - half_px || r.left() >= vp.right() - half_px {
        return false;
    }
    if r.top() < clip.min.y - half_px || r.top() >= clip.max.y - half_px {
        return false;
    }
    let band_bot = clip.max.y.min(r.bottom());
    !actually_visible_rows
        .iter()
        .any(|row| row.top() >= r.top() - 4.0 && row.bottom() <= band_bot + 4.0 && row.right() <= r.left() + 4.0)
}

/// 세로 스크롤 손잡이(단일 또는 트랙+손잡이 채움 네모)의 외곽 사각형을 꺼낸다.
fn vertical_scrollbar_rect(s: &egui::Shape) -> Option<Rect> {
    match s {
        egui::Shape::Rect(rs) if rs.fill.a() > 0 => Some(rs.rect),
        egui::Shape::Vec(v) if !v.is_empty() && v.len() <= 2 => {
            let mut acc: Option<Rect> = None;
            for x in v {
                let r = vertical_scrollbar_rect(x)?;
                acc = Some(acc.map_or(r, |a| a.union(r)));
            }
            acc
        }
        _ => None,
    }
}

/// 좁은 세로선(CollapsingHeader 들여쓰기 선 등) 사각형을 모은다.
fn walk_vertical_line_rects(s: &egui::Shape, within: Rect, out: &mut Vec<Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_vertical_line_rects(x, within, out)),
        egui::Shape::LineSegment { points: [p0, p1], stroke } => {
            if stroke.width <= 0.0 || stroke.color.a() == 0 {
                return;
            }
            if (p0.x - p1.x).abs() <= 1.0 && (p1.y - p0.y).abs() >= 4.0 {
                let hw = (stroke.width * 0.5).max(0.5);
                let r = Rect::from_min_max(
                    egui::pos2(p0.x.min(p1.x) - hw, p0.y.min(p1.y)),
                    egui::pos2(p0.x.max(p1.x) + hw, p0.y.max(p1.y)),
                );
                if r.right() > within.left() && r.left() < within.right() {
                    out.push(r);
                }
            }
        }
        egui::Shape::Rect(rs) => {
            if rs.fill.a() == 0 && (rs.stroke.width <= 0.0 || rs.stroke.color.a() == 0) {
                return;
            }
            let r = rs.rect;
            if r.width() > 0.0 && r.width() <= 3.0 && r.height() >= 4.0 && r.right() > within.left() && r.left() < within.right() {
                out.push(r);
            }
        }
        _ => {}
    }
}

/// 위쪽 반 잘림 맞춤 시 뷰포트 위끝을 가로지르는 항목들 중 가장 위쪽(min top)을 고른다.
/// 같은 줄의 키 큰 토글·단추와 키 작은 글자·아이콘이 함께 걸릴 때 가장 위쪽 기준으로 맞춰야
/// 토글이 위끝 밖으로 밀려 통째로 가려지지 않는다.
fn up_part_top(vp_top: f32, eps: f32, rows: &[Rect]) -> Option<f32> {
    let mut part_top = f32::INFINITY;
    for r in rows {
        if r.top() < vp_top - eps && r.bottom() > vp_top + eps && r.top() < part_top {
            part_top = r.top();
        }
    }
    part_top.is_finite().then_some(part_top)
}

/// 잉크 아래끝 맞춤. limit 은 bot_limit 과 바깥 안내 윗끝 중 낮은 쪽.
/// 잉크가 limit 안에 들어오면 잉크 아래까지 늘리고, 넘으면 잉크 위에서 가린다.
/// 가린 자리나 늘린 자리가 다른 줄 잉크를 가로지르면 교차가 없을 때까지 반복해 반잘림을 남기지 않는다.
/// 이미 limit 보다 아래인 clip 은 limit 으로 되돌린다.
fn ink_settle_bottom(clip_bot: f32, limit: f32, half_px: f32, inks: &[(f32, f32)]) -> f32 {
    let mut bot = clip_bot.min(limit);
    let px = half_px * 2.0;
    for _ in 0..=inks.len() {
        let mut ext = bot;
        let mut hide_to: Option<f32> = None;
        for &(ink_top, ink_bot) in inks {
            if ink_top < bot - half_px && ink_bot > bot + half_px {
                if ink_bot <= limit + half_px {
                    ext = ext.max(ink_bot.min(limit));
                } else {
                    hide_to = Some(hide_to.map_or(ink_top, |v| v.min(ink_top)));
                }
            }
        }
        if let Some(mut cut) = hide_to {
            for _ in 0..=inks.len() {
                let mut moved = false;
                for &(ink_top, ink_bot) in inks {
                    if ink_top < cut - half_px && ink_bot > cut + half_px {
                        cut = cut.min(ink_top);
                        moved = true;
                    }
                }
                if !moved {
                    break;
                }
            }
            return cut.min(limit);
        }
        if ext <= bot + half_px {
            break;
        }
        bot = ext;
    }
    let mut extend = bot;
    for &(ink_top, ink_bot) in inks {
        if ink_top < bot - half_px && ink_bot + px > bot && ink_bot <= bot + half_px {
            // 잉크 아래끝이 clip 아래끝에 맞닿으면 래스터 1px 이 잘릴 수 있다.
            // 한계와 다음 줄 잉크 위끝 안에서만 1px 늘린다.
            let mut cap = (ink_bot + px).min(limit);
            let mut next_it: Option<f32> = None;
            for &(next_top, _) in inks {
                if next_top >= ink_bot - half_px && next_top > ink_top + half_px {
                    next_it = Some(next_it.map_or(next_top, |v| v.min(next_top)));
                }
            }
            // 다음 줄 잉크 위끝보다 1.5px 위에서 멈춘다. 0.5px 만 띄우면
            // 다음 줄 윗머리 안티앨리어싱이 1px 들어온다 (설정 내보내기 스페인어 mid 의 veces).
            if let Some(nt) = next_it {
                let gap = nt - px * 1.5;
                if ink_bot + px > gap + half_px {
                    cap = extend;
                } else {
                    cap = cap.min(gap);
                }
            }
            if cap > extend && !inks.iter().any(|&(t, b)| t < cap - half_px && b > cap + half_px) {
                extend = cap;
            }
        }
    }
    extend.min(limit)
}


/// 클립 아래끝이 다음 줄 앞에서 멈춰 그 줄이 통째로 숨겨졌을 때,
/// 바로 아래 줄의 실제 잉크 아래끝이 구분선 한계 안이면 잉크 아래(+1px)까지 클립을 되돌린다.
/// 잉크가 한계를 넘으면 되돌리지 않는다.
fn restore_bottom_clip_if_ink_fits(clip_bot: f32, bot_limit: f32, half_px: f32, ppp: f32, inks: &[(f32, f32)]) -> f32 {
    let mut nearest: Option<(f32, f32)> = None;
    for &(ink_top, ink_bot) in inks {
        if ink_top + half_px < clip_bot {
            continue;
        }
        if nearest.map_or(true, |(t, _)| ink_top < t) {
            nearest = Some((ink_top, ink_bot));
        }
    }
    if let Some((_, ink_bot)) = nearest {
        if ink_bot <= bot_limit + half_px {
            let want = (ink_bot + 1.0 / ppp).min(bot_limit);
            if want > clip_bot + half_px {
                return want;
            }
        }
    }
    clip_bot
}

fn dialog_bottom_clip(pane_bot: f32, bot_limit: f32, half_px: f32, rows: &[Rect]) -> f32 {
    let mut ext = pane_bot;
    let mut cut = pane_bot;
    let mut hide = false;
    for r in rows {
        if r.top() < pane_bot - half_px && r.bottom() > pane_bot + half_px {
            if r.bottom() <= bot_limit + half_px {
                ext = ext.max(r.bottom().min(bot_limit));
            } else {
                hide = true;
                cut = cut.min(r.top() - half_px);
            }
        }
    }
    if hide {
        // 가린 자리가 다른 줄을 가로지르면 그 줄 위까지 올린다. 반 잘림을 남기지 않는다.
        let mut bot = cut;
        for _ in 0..=rows.len() {
            let mut moved = false;
            for r in rows {
                if r.top() < bot - half_px && r.bottom() > bot + half_px {
                    bot = bot.min(r.top() - half_px);
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        return bot;
    }
    // 늘린 끝이 다른 줄을 가로지르면 원래 칸 아래끝으로 되돌리지 않는다.
    // 되돌리면 줄바꿈 줄끼리 조금 겹칠 때 반 잘림이 남는다 (설정 내보내기 스페인어 mid).
    // 걸친 줄이 아래 한계 안에 들어오면 그 줄 아래까지 더 늘리고, 넘으면 그 줄 위에서 가린다.
    let mut bot = ext;
    for _ in 0..=rows.len() {
        let crossing: Vec<Rect> = rows.iter().copied().filter(|r| r.top() < bot - half_px && r.bottom() > bot + half_px).collect();
        if crossing.is_empty() {
            break;
        }
        if crossing.iter().any(|r| r.bottom() > bot_limit + half_px) {
            // 한계 안에 들어오는 줄이 같이 걸쳐 있으면 그 줄은 온전히 보여 준다.
            // 한계를 넘는 줄 때문에 앞줄까지 숨기면, 반 잘림 대신 줄이 사라진다.
            let mut cut_at = bot;
            for r in &crossing {
                if r.bottom() > bot_limit + half_px {
                    cut_at = cut_at.min(r.top() - half_px);
                }
            }
            let fitting = rows.iter().filter(|r| r.bottom() <= bot_limit + half_px && r.top() < cut_at - half_px && r.bottom() > cut_at + half_px).map(|r| r.bottom()).fold(cut_at, f32::max);
            if fitting > cut_at + half_px {
                bot = fitting.min(bot_limit);
                break;
            }
            for r in &crossing {
                if r.bottom() > bot_limit + half_px {
                    bot = bot.min(r.top() - half_px);
                }
            }
            break;
        }
        let next = crossing.iter().map(|r| r.bottom().min(bot_limit)).fold(bot, f32::max);
        if next <= bot + half_px {
            break;
        }
        bot = next;
    }
    bot
}

/// 바깥 글·단추가 이 clip 의 아래 한계가 되는지.
/// 입력 칸의 글자 clip 은 칸 안쪽이라 바깥 clip 보다 작아서, 안쪽 스크롤과 같은 조건에 걸린다.
/// 같은 줄의 왼쪽 이름표는 그 칸과 가로로 떨어져 있으므로 아래 한계로 쓰지 않는다.
/// 안쪽 목록 아래의 안내·단추는 안쪽 칸과 가로로 겹치므로 그대로 한계가 된다.
/// 잉크 맞춤의 바깥 한계로 쓸 줄인지. 같은 스크롤의 줄은 clip 아래끝이 bot_limit 안에 머문다.
fn outer_clip_is_outside_scroll(outer_clip_bot: f32, bot_limit: f32, half_px: f32) -> bool {
    outer_clip_bot > bot_limit + half_px
}

fn outer_row_limits_clip(outer_clip: Rect, row: Rect, clip: Rect, half_px: f32) -> bool {
    let beside = row.right() <= clip.left() + half_px || row.left() >= clip.right() - half_px;
    !beside && outer_clip.max.y > clip.max.y + half_px && outer_clip.min.y <= clip.min.y + half_px
}

/// 바깥 스크롤이 정한 아래 그리기 범위를 그림 하나에 적용한다.
/// 안쪽 스크롤처럼 자기 아래끝이 바깥 칸 아래끝보다 위에 있는 그림은 그 아래끝을 바깥 범위까지 늘리지 않는다.
/// 늘리면 안쪽 칸 밖으로 나온 목록이 그 아래 안내 문구·단추 위에 겹친다 (백업 기록 창).
fn apply_dialog_bottom_clip(clip: Rect, _pane: Rect, new_bot: f32, half_px: f32, outer_tops: &[f32]) -> f32 {
    if outer_tops.is_empty() {
        return new_bot;
    }
    let mut limit = new_bot;
    for top in outer_tops {
        if *top >= clip.min.y - half_px {
            limit = limit.min(*top);
        }
    }
    limit
}

/// 안쪽 스크롤·입력 칸 `c` 를 감싸는 보이는 상자(회색 Frame 등)가 있고, 그 상자가 `new_bot` 위에서 끝나면
/// 안쪽 글자가 상자 밖으로 삐져나오지 않도록 자기 안쪽 아래끝(`c.max.y`)을 상한으로 돌려준다.
fn enclosing_box_limit(c: Rect, new_bot: f32, half_px: f32, boxes: &[Rect]) -> Option<f32> {
    if c.max.y >= new_bot - half_px {
        return None;
    }
    let has_box = boxes.iter().any(|b| {
        b.bottom() < new_bot - half_px
            && b.left() <= c.left() + half_px
            && b.right() >= c.right() - half_px
            && b.top() <= c.top() + half_px
            && b.bottom() >= c.bottom() - half_px
    });
    has_box.then_some(c.max.y)
}

fn walk_container_boxes(s: &egui::Shape, within: Rect, out: &mut Vec<Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_container_boxes(x, within, out)),
        egui::Shape::Rect(rs) => {
            if rs.fill.a() == 0 && (rs.stroke.width <= 0.0 || rs.stroke.color.a() == 0) {
                return;
            }
            let r = rs.rect;
            if r.height() >= 24.0 && r.width() >= 40.0 && within.intersects(r) {
                out.push(r);
            }
        }
        _ => {}
    }
}

/// 끝 맞춤이 정한 바닥보다 아래로 내려간 자리는 그 바닥으로 되돌린다.
fn clamp_to_end_floor(off: f32, end_floor: Option<f32>, half_px: f32) -> f32 {
    match end_floor {
        Some(ef) if off > ef + half_px => ef,
        _ => off,
    }
}

fn top_clip_halfcut(ui: &Ui, layer: egui::LayerId, start: usize, vp: Rect, offset_y: f32, frames: bool) {
    if offset_y <= 0.5 || vp.height() <= 20.0 {
        return;
    }
    let row_max = ui.spacing().interact_size.y * 1.5;
    let row_lim = if frames { row_max * 2.0 } else { row_max };
    let (rows, vlines) = ui.ctx().graphics(|g| {
        let mut out = Vec::new();
        let mut vl = Vec::new();
        if let Some(pl) = g.get(layer) {
            for cs in pl.all_entries().skip(start) {
                walk_text_row_rects(&cs.shape, cs.clip_rect, vp, &mut out);
                if frames {
                    walk_frame_rects(&cs.shape, vp, row_lim, &mut out);
                }
                walk_vertical_line_rects(&cs.shape, vp, &mut vl);
            }
        }
        (out, vl)
    });
    let mut top = vp.top();
    for _ in 0..4 {
        let mut moved = false;
        for r in &rows {
            if r.height() > row_lim || r.left() < vp.left() - 2.0 || r.right() > vp.right() + 2.0 {
                continue;
            }
            if r.top() < top - 0.5 && r.bottom() > top + 0.5 {
                top = r.bottom() + 0.5;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    if let Some(next_row_top) = rows
        .iter()
        .filter(|r| r.height() <= row_lim && r.left() >= vp.left() - 2.0 && r.right() <= vp.right() + 2.0 && r.top() >= top - 0.5)
        .map(|r| r.top())
        .reduce(f32::min)
    {
        for r in &vlines {
            if r.top() < top - 0.5 && r.bottom() > top + 0.5 && r.bottom() <= next_row_top + 0.5 {
                top = top.max((r.bottom() + 0.5).min(next_row_top));
            }
        }
    }
    let top = top.min(vp.top() + vp.height() * 0.45);
    if top - vp.top() <= 0.5 {
        return;
    }
    let band = Rect::from_x_y_ranges(vp.x_range(), vp.top()..=top);
    let _ = ui.interact(band, ui.id().with("hz-top-halfcut-block"), egui::Sense::click_and_drag());
    ui.ctx().graphics_mut(|g| {
        let pl = g.entry(layer);
        let end = pl.next_idx().0;
        for i in start..end {
            pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                let c = cs.clip_rect;
                if c.min.y < top && c.min.x >= vp.min.x - 1.0 && c.max.x <= vp.max.x + 1.0 {
                    cs.clip_rect = Rect::from_min_max(egui::pos2(c.min.x, top.min(c.max.y)), c.max);
                }
            });
        }
    });
}

/// 대화상자 본문 스크롤: 멈춘 자리에서 위·아래 가장자리에 반 걸린 줄을 실제 글자 잉크 기준으로 가리고,
/// 끝 화면에서는 마지막 줄이 온전히 보이는 자리를 논리 자리로 저장한다.
/// 잉크 맞춤 전에 기억한 안쪽 스크롤 아래 한계(바깥 안내·단추 윗끝, 또는 그보다 위의 바깥 아래끝)를 다시 적용한다.
/// 잉크 맞춤이 안쪽 clip 위끝을 올리면 뒤 단계가 위끝 비교로 안쪽 칸을 놓치고 바깥 아래끝까지 넓혀,
/// 안쪽 목록이 아래 안내 위에 겹친다 (백업 기록 베트남어 150% up3).
/// 한계를 가로지르는 안쪽 줄은 그 줄 위에서 가려 반만 남지 않게 한다.
fn settle_nested_clips(
    ui: &Ui,
    layer: egui::LayerId,
    start: usize,
    half_px: f32,
    ppp: f32,
    picked: &[Rect],
    gl27: &[(f32, f32, i32, i32, Rect, f32)],
    nl: &[Option<f32>],
) {
    if !nl.iter().any(|v| v.is_some()) {
        return;
    }
    ui.ctx().graphics_mut(|g| {
        let pl = g.entry(layer);
        let end = pl.next_idx().0;
        for i in start..end {
            let Some(Some(lim)) = nl.get(i - start).copied() else { continue };
            pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                let c = cs.clip_rect;
                let mut bot = nested_limit_bottom(c, lim, half_px, picked);
                let inks: Vec<(f32, f32)> = gl27
                    .iter()
                    .filter_map(|(l, r, it, ib, _, _)| {
                        if *r <= c.min.x || *l >= c.max.x {
                            None
                        } else {
                            let itf = *it as f32 / ppp;
                            let ibf = *ib as f32 / ppp;
                            (itf >= c.min.y - half_px).then_some((itf, ibf))
                        }
                    })
                    .collect();
                let ink_bot = ink_settle_bottom(bot, lim, half_px, &inks);
                if ink_bot > c.min.y + half_px {
                    bot = ink_bot;
                }
                if (bot - c.max.y).abs() > half_px {
                    cs.clip_rect = c.with_max_y(bot.max(c.min.y));
                }
            });
        }
    });
}

fn nested_limit_bottom(c: Rect, lim: f32, half_px: f32, picked: &[Rect]) -> f32 {
    let rows: Vec<Rect> = picked
        .iter()
        .copied()
        .filter(|r| r.right() > c.min.x && r.left() < c.max.x && r.top() >= c.min.y - half_px)
        .collect();
    let bot = dialog_bottom_clip(c.max.y.min(lim), lim, half_px, &rows).min(lim);
    if bot <= c.min.y + half_px {
        c.max.y.min(lim)
    } else {
        bot
    }
}

fn dialog_scroll_halfcut<R>(
    ui: &Ui,
    layer: egui::LayerId,
    start: usize,
    vp: Rect,
    shown: Rect,
    o: &egui::scroll_area::ScrollAreaOutput<R>,
) {
    let max_off = (o.content_size.y - o.inner_rect.height()).max(0.0);
    if max_off <= 0.5 / ui.ctx().pixels_per_point() {
        return;
    }
    let (meta_origin, reserve) = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(o.id.with("hz-dialog-scroll-meta"))).unwrap_or((f32::NAN, 0.0));
    let paint_origin_y = if meta_origin.is_finite() { meta_origin } else { o.inner_rect.top() - o.state.offset.y };
    let paint_off = (o.inner_rect.top() - paint_origin_y).max(0.0);
    let row_lim = ui.spacing().interact_size.y * 3.0;
    let half_px = 0.5 / ui.ctx().pixels_per_point();
    let wide = Rect::from_x_y_ranges(shown.x_range(), f32::NEG_INFINITY..=f32::INFINITY);
    let (outer_text, outer_frames, all_bot) = ui.ctx().graphics(|g| {
        let mut ot: Vec<Rect> = Vec::new();
        let mut of: Vec<Rect> = Vec::new();
        let mut ab = f32::NEG_INFINITY;
        if let Some(pl) = g.get(layer) {
            for cs in pl.all_entries().skip(start) {
                let is_outer = cs.clip_rect.min.y <= vp.top() + half_px;
                let mut tr = Vec::new();
                let mut fr = Vec::new();
                walk_text_row_rects(&cs.shape, wide, wide, &mut tr);
                walk_frame_rects(&cs.shape, wide, row_lim, &mut fr);
                for r in tr {
                    if r.height() > half_px && r.height() <= row_lim && r.right() > vp.left() && r.left() < vp.right() {
                        if r.bottom() > ab {
                            ab = r.bottom();
                        }
                        if is_outer {
                            ot.push(r);
                        }
                    }
                }
                for r in fr {
                    if r.right() > vp.left() && r.left() < vp.right() {
                        if r.bottom() > ab {
                            ab = r.bottom();
                        }
                        if is_outer {
                            of.push(r);
                        }
                    }
                }
            }
        }
        (ot, of, ab)
    });

    let cr = ui.ctx().content_rect();
    let ppp = ui.ctx().pixels_per_point();
    let sig = (cr.width(), cr.height(), ppp, vp.width(), vp.height(), o.content_size.y);
    let cache_key = o.id.with("hz-dialog-scroll-cache");
    let px = 1.0 / ppp;
    let mut cache = ui.ctx().data(|d| d.get_temp::<DialogScrollCache>(cache_key)).unwrap_or(DialogScrollCache {
        sig,
        rows: Vec::new(),
        last_cy_bot: 0.0,
        end_sticky: false,
        last_dir: 0,
        prev_off: o.state.offset.y,
        settled: false,
        end_floor: None,
    });
    let sig_same = (cache.sig.0 - sig.0).abs() <= half_px
        && (cache.sig.1 - sig.1).abs() <= half_px
        && (cache.sig.2 - sig.2).abs() <= 0.01
        && (cache.sig.3 - sig.3).abs() <= half_px
        && (cache.sig.4 - sig.4).abs() <= half_px
        && (cache.sig.5 - sig.5).abs() <= half_px;
    if !sig_same {
        cache.reset_layout(sig, o.state.offset.y);
    }

    // Convert outer text rows to exact content coordinates using paint_origin_y
    let mut cur_cy: Vec<(f32, f32)> = outer_text.iter().map(|r| (r.top() - paint_origin_y, r.bottom() - paint_origin_y)).collect();
    cur_cy.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let same_line = |a: &(f32, f32), b: &(f32, f32)| {
        let ov = a.1.min(b.1) - a.0.max(b.0);
        let hmin = (a.1 - a.0).min(b.1 - b.0);
        ov > 0.5 * hmin
    };
    cur_cy.dedup_by(|a, b| same_line(a, b));

    let mut conflict = false;
    for &(ct, cb) in &cur_cy {
        for &(et, eb) in &cache.rows {
            let ov = cb.min(eb) - ct.max(et);
            let hmin = (cb - ct).min(eb - et);
            if ov > 0.5 * hmin && ((ct - et).abs() > px || (cb - eb).abs() > px) {
                conflict = true;
                break;
            }
        }
        if conflict { break; }
    }
    if conflict {
        cache.clear_rows();
    }
    for &(ct, cb) in &cur_cy {
        if !cache.rows.iter().any(|e| same_line(&(ct, cb), e)) {
            cache.rows.push((ct, cb));
        }
    }
    cache.rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    if all_bot.is_finite() {
        let cy_b = all_bot - paint_origin_y;
        if cy_b > cache.last_cy_bot {
            cache.last_cy_bot = cy_b;
        }
    }

    // 스크롤 상태는 논리 자리로만 둔다. 맞춤은 이번 화면의 그림을 옮겨 보여 준다.
    // 끝 맞춤이 정한 바닥(end_floor)보다 아래로 내려간 자리는 같은 화면에서 그 바닥으로 되돌린다.
    let mut aj7_off = o.state.offset.y;
    let clamped = clamp_to_end_floor(aj7_off, cache.end_floor, half_px);
    if clamped != aj7_off {
        let mut state_ef = o.state;
        state_ef.offset.y = clamped;
        state_ef.store(ui.ctx(), o.id);
        aj7_off = clamped;
        if paint_off > clamped + half_px && ui.ctx().current_pass_index() == 0 {
            ui.ctx().request_discard("dialog end floor");
        }
    }

    // Track user scroll direction & end_sticky
    let (wheel_down, wheel_up, key_down, key_up, ptr_busy) = ui.ctx().input(|i| {
        let mut wd = i.smooth_scroll_delta.y < -0.001;
        let mut wu = i.smooth_scroll_delta.y > 0.001;
        for e in &i.events {
            if let egui::Event::MouseWheel { delta, .. } = e {
                if delta.y < -0.001 { wd = true; }
                if delta.y > 0.001 { wu = true; }
            }
        }
        let kd = i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::PageDown) || i.key_pressed(egui::Key::End);
        let ku = i.key_pressed(egui::Key::ArrowUp) || i.key_pressed(egui::Key::PageUp) || i.key_pressed(egui::Key::Home);
        let pb = i.pointer.any_pressed() || i.pointer.any_down();
        (wd, wu, kd, ku, pb)
    });
    // Direction comes from the actual offset change, not from which key was pressed.
    let _ = (wheel_down, wheel_up, key_down, key_up);
    if aj7_off < cache.prev_off - half_px {
        cache.last_dir = -1;
        cache.end_sticky = false;
        cache.settled = false;
    } else if aj7_off > cache.prev_off + half_px {
        cache.last_dir = 1;
        cache.settled = false;
    }
    if cache.last_dir == 1 && aj7_off >= max_off - half_px {
        cache.end_sticky = true;
    }

    let busy = ptr_busy || wheel_down || wheel_up || key_down || key_up;
    let moved = (aj7_off - cache.prev_off).abs() > 0.001;
    if busy || moved {
        cache.settled = false;
    }
    if ptr_busy && moved {
    }

    let st = aj7_off;
    let vp_top = vp.top();
    let mut want = st;
    let mut why = "keep";

    if !busy && !moved && !cache.settled && st > half_px {
        if cache.end_sticky {
            let lim = if reserve > half_px {
                vp.bottom()
            } else {
                ui.clip_rect().bottom().max(vp.bottom())
            };
            if cache.last_cy_bot > 0.0 {
                let min_end_off = (o.inner_rect.top() + cache.last_cy_bot - lim).max(0.0);
                let best = cache.rows.iter().find_map(|&(cyt, _)| {
                    let ro = o.inner_rect.top() + cyt - vp_top;
                    if ro >= min_end_off - half_px { Some(ro) } else { None }
                });
                if let Some(ro) = best {
                    want = ro.max(min_end_off).clamp(0.0, max_off);
                    why = "end-fit";
                } else if st < min_end_off - half_px {
                    want = min_end_off.clamp(0.0, max_off);
                    why = "end-last";
                }
            }
        } else {
            let eps = 0.5 / ppp;
            let outer_all: Vec<Rect> = outer_text.iter().chain(outer_frames.iter()).copied().collect();
            if let Some(part_top) = up_part_top(vp_top, eps, &outer_all) {
                want = (st - (vp_top - part_top)).clamp(0.0, max_off);
                why = "up-part";
            }
        }
        cache.settled = true;
    }

    // 표시 자리: 멈춘 뒤 정한 맞춤 자리를 기억하고, 논리 자리가 바뀌면(입력·내용 변화) 표시 보정을 푼다.
    let aj13_disp_key = ui.id().with("hz-dialog-scroll-disp");
    let mut aj13_shift = 0.0_f32;
    if moved {
        ui.ctx().data_mut(|d| d.insert_temp(aj13_disp_key, (st, st)));
    } else {
        let (ls, ds) = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(aj13_disp_key)).unwrap_or((st, st));
        let mut disp = ds;
        if (ls - st).abs() > half_px {
            disp = st;
        }
        if (want - st).abs() > half_px {
            disp = want;
        }
        ui.ctx().data_mut(|d| d.insert_temp(aj13_disp_key, (st, disp)));
        aj13_shift = st - disp;
    }
    // 내용 끝이 칸 안에 들어와 있는 화면(끝 화면)에서는, 표시 보정으로 내용을 아래로 내려
    // 끝 내용 아래끝이 실제로 보이는 아래끝(칸 아래끝)을 넘지 않게 한다. 내용이 칸 아래로 이어지는 화면은 해당 없음.
    if aj13_shift > 0.0 && cache.last_cy_bot > 0.0 {
        let aj15_bot = paint_origin_y + cache.last_cy_bot;
        let aj28_lim = if reserve > half_px { vp.bottom() } else { ui.clip_rect().bottom().max(vp.bottom()) };
        if aj15_bot <= aj28_lim + half_px && aj15_bot + aj13_shift > aj28_lim + half_px {
            aj13_shift = (aj28_lim - aj15_bot).max(0.0);
        }
    }
    if aj13_shift.abs() > half_px {
        let dy = aj13_shift;
        ui.ctx().graphics_mut(|g| {
            let pl = g.entry(layer);
            let end = pl.next_idx().0;
            for i in start..end {
                pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                    let r = cs.shape.visual_bounding_rect();
                    // 스크롤 막대(본문 칸 오른쪽 바깥)는 논리 자리 그대로 둔다
                    if r.is_finite() && r.left() >= vp.right() - half_px {
                        return;
                    }
                    cs.shape.translate(egui::vec2(0.0, dy));
                });
            }
        });
    }
    cache.prev_off = st;
    if why == "end-fit" || why == "end-last" {
        cache.end_floor = Some(want);
    }
    if why == "end-fit" && want < st - half_px {
        let mut state29 = o.state;
        state29.offset.y = want;
        state29.store(ui.ctx(), o.id);
        cache.prev_off = want;
        ui.ctx().data_mut(|d| d.insert_temp(cache_key, cache.clone()));
        ui.ctx().request_repaint();
    }
    ui.ctx().data_mut(|d| d.insert_temp(cache_key, cache));
    top_clip_halfcut(ui, layer, start, shown, o.state.offset.y, true);
    // 옮긴 뒤의 그림에서 아래 그리기 범위를 다시 정한다.
    // 기준은 칸 아래끝. 먼저 칸 아래끝으로 되돌리고(늘어난 범위 포함), 칸 아래끝을 위에서 가로지르는 줄이
    // 창 안에서 통째로 그려질 수 있으면 원래 방식대로 그 줄 아래까지 늘리고, 통째로 그릴 수 없으면
    // 그 줄 위까지 잘라 가린다. 칸 아래끝 아래에서 시작하는 줄은 칸 아래끝에서 가려진다.
    {
        let px15 = 1.0 / ui.ctx().pixels_per_point();
        let pane_bot = vp.bottom();
        let wide19 = Rect::from_x_y_ranges(shown.x_range(), f32::NEG_INFINITY..=f32::INFINITY);
        let row_max19 = ui.spacing().interact_size.y * 1.5 * 2.0;
        let rows19: Vec<Rect> = ui.ctx().graphics(|g| {
            let mut out = Vec::new();
            if let Some(pl) = g.get(layer) {
                for cs in pl.all_entries().skip(start) {
                    walk_text_row_rects(&cs.shape, wide19, wide19, &mut out);
                    walk_frame_rects(&cs.shape, wide19, row_max19, &mut out);
                }
            }
            out
        });
        let in_x = |r: &Rect| r.left() >= shown.left() - px15 && r.right() <= shown.right() + px15 && r.right() > vp.left() && r.left() < vp.right();
        // 상한(bot_limit)은 아래 고정 줄이 없으면 카드 안쪽 아래끝(ui.clip_rect().bottom()),
        // 아래 고정 줄이 있으면 구분선/단추 시작 직전의 실제 아래끝을 쓴다(임의 숫자 없음).
        // 줄의 아래끝이 bot_limit을 넘으면 clip을 bot_limit으로 자르지 않고 그 줄 위(r.top() - half_px)에서 가린다.
        let card_in_bot = ui.clip_rect().bottom();
        let bot_limit = if reserve > half_px {
            match ui.ctx().data(|d| d.get_temp::<f32>(ui.id().with("hz-dialog-footer-sep-y"))) {
                Some(sy) if sy > pane_bot - half_px => card_in_bot.min(sy),
                _ => card_in_bot.min(ui.cursor().min.y),
            }
        } else {
            card_in_bot
        };
        let picked: Vec<Rect> = rows19.iter().copied().filter(|r| r.height() <= row_max19 && in_x(r)).collect();
        let new_bot = dialog_bottom_clip(pane_bot, bot_limit, half_px, &picked);
        // 바깥 그림은 칸 위끝으로 고르지 않는다. 위쪽 반 잘림 보정이 바깥 clip 위끝을
        // 칸 위끝보다 아래로 내리면, 그 아래 안내·단추가 바깥 목록에서 빠진다.
        // 안쪽 칸보다 아래까지 내려가는 clip 을 가진 그림이 바깥 내용이다.
        let (outer_rows, container_boxes): (Vec<(Rect, Rect)>, Vec<Rect>) = ui.ctx().graphics(|g| {
            let mut rows_out = Vec::new();
            let mut boxes_out = Vec::new();
            if let Some(pl) = g.get(layer) {
                for cs in pl.all_entries().skip(start) {
                    let mut rows = Vec::new();
                    walk_text_row_rects(&cs.shape, wide19, wide19, &mut rows);
                    walk_frame_rects(&cs.shape, wide19, row_max19, &mut rows);
                    walk_container_boxes(&cs.shape, wide19, &mut boxes_out);
                    for r in rows {
                        if r.right() > vp.left() && r.left() < vp.right() {
                            rows_out.push((cs.clip_rect, r));
                        }
                    }
                }
            }
            (rows_out, boxes_out)
        });
        // 잉크 맞춤이 안쪽 스크롤 clip 위끝을 위로 올리면(베트남어 윗 성조 등) 위끝 비교로는 안쪽 칸을 못 알아본다.
        // 그래서 잉크 맞춤 전에, 바깥 안내·단추가 아래에 있다고 판정된 그림의 아래 한계를 그림 번호별로 기억해 둔다.
        let nested_limit: std::cell::RefCell<Vec<Option<f32>>> = std::cell::RefCell::new(Vec::new());
        ui.ctx().graphics_mut(|g| {
            let pl = g.entry(layer);
            let end = pl.next_idx().0;
            for i in start..end {
                pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                    let c = cs.clip_rect;
                    let r = cs.shape.visual_bounding_rect();
                    if r.is_finite() && r.left() >= vp.right() - half_px {
                        return;
                    }
                    if c.min.x >= shown.min.x - px15 && c.max.x <= shown.max.x + px15 {
                        // 입력 칸처럼 자기 글자만 자르는 작은 clip 은 안쪽 스크롤처럼 보인다.
                        // 그 칸 옆의 이름표는 같은 줄이라 윗끝이 칸 안에 있지만, 가로로는 칸 밖에 있다.
                        // 그 윗끝으로 아래끝을 올리면 입력 칸 글자가 윗부분만 남는다 (예약 폼 이름·암호 칸).
                        // 안쪽 스크롤 아래에 있는 바깥 안내·단추는 안쪽 칸과 가로로 겹친다.
                        let outer_tops: Vec<f32> = outer_rows.iter().filter_map(|(oc, row)| {
                            if outer_row_limits_clip(*oc, *row, c, half_px) {
                                Some(row.top())
                            } else {
                                None
                            }
                        }).collect();
                        let box_lim = enclosing_box_limit(c, new_bot, half_px, &container_boxes);
                        let mut bot = apply_dialog_bottom_clip(c, vp, new_bot, half_px, &outer_tops);
                        if let Some(bl) = box_lim {
                            bot = bot.min(bl);
                        }
                        {
                            let mut nl = nested_limit.borrow_mut();
                            if nl.len() <= i - start {
                                nl.resize(i - start + 1, None);
                            }
                            let below = outer_tops.iter().copied().filter(|t| *t >= c.min.y - half_px).fold(f32::INFINITY, f32::min);
                            let lim = match (below.is_finite(), box_lim) {
                                (true, Some(bl)) => Some(bot.min(below).min(bl)),
                                (true, None) => Some(bot.min(below)),
                                (false, Some(bl)) => Some(bot.min(bl)),
                                (false, None) => None,
                            };
                            nl[i - start] = lim;
                        }
                        cs.clip_rect = c.with_max_y(bot);
                    }
                });
            }
        });

        // 실제로 적용된 그리기 범위와, 글꼴 그림에서 실제로 칠해진 글자 픽셀(잉크)을 비교한다.
        // 잉크가 범위 위끝이나 아래끝을 가로지르는 줄만, 그 줄의 잉크가 보이지 않도록 범위를 그 줄 잉크 바깥으로 옮긴다.
        // 잉크가 범위 안에 온전히 있는 줄은 그대로 둔다. 그림을 고르는 위치 조건은 두지 않고, 멈춘 화면과 움직이는 화면에 같은 규칙을 쓴다.
        {
            let ppp27 = ui.ctx().pixels_per_point();
            let atlas27 = ui.ctx().fonts(|f| f.image());
            let aw27 = atlas27.size[0];
            // (글자가 그려진 가로 범위, 잉크 픽셀 위끝, 잉크 픽셀 아래끝(미포함), 이 그림의 범위)
            let mut gl27: Vec<(f32, f32, i32, i32, Rect, f32)> = Vec::new();
            ui.ctx().graphics(|g| {
                fn walk27(s: &egui::Shape, clip: Rect, ppp: f32, atlas: &egui::ColorImage, aw: usize, out: &mut Vec<(f32, f32, i32, i32, Rect, f32)>) {
                    match s {
                        egui::Shape::Vec(v) => v.iter().for_each(|x| walk27(x, clip, ppp, atlas, aw, out)),
                        egui::Shape::Text(t) => {
                            for row in &t.galley.rows {
                                let mut top_px = i32::MAX;
                                let mut bot_px = i32::MIN;
                                let mut left = f32::INFINITY;
                                let mut right = f32::NEG_INFINITY;
                                for gl in &row.glyphs {
                                    let uv = gl.uv_rect;
                                    if uv.is_nothing() { continue; }
                                    let (x0, y0) = (uv.min[0] as usize, uv.min[1] as usize);
                                    let (x1, y1) = (uv.max[0] as usize, uv.max[1] as usize);
                                    let mut first: Option<usize> = None;
                                    let mut last: usize = 0;
                                    for yy in y0..y1 {
                                        let mut ink = false;
                                        for xx in x0..x1 {
                                            if atlas.pixels[yy * aw + xx].a() != 0 { ink = true; break; }
                                        }
                                        if ink {
                                            if first.is_none() { first = Some(yy - y0); }
                                            last = yy - y0;
                                        }
                                    }
                                    let Some(f) = first else { continue };
                                    let gy = row.pos.y + t.pos.y + gl.pos.y;
                                    let y_px = (gy + uv.offset.y) * ppp;
                                    let gx = row.pos.x + t.pos.x + gl.pos.x + uv.offset.x;
                                    top_px = top_px.min(y_px.floor() as i32 + f as i32);
                                    bot_px = bot_px.max(y_px.ceil() as i32 + last as i32 + 1);
                                    left = left.min(gx);
                                    right = right.max(gx + uv.size.x);
                                }
                                if top_px != i32::MAX {
                                    let logical_top = row.rect().translate(t.pos.to_vec2()).top();
                                    out.push((left, right, top_px, bot_px, clip, logical_top));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(pl) = g.get(layer) {
                    for cs in pl.all_entries().skip(start) {
                        walk27(&cs.shape, cs.clip_rect, ppp27, &atlas27, aw27, &mut gl27);
                    }
                }
            });
            let mut vlines27: Vec<(i32, i32, Rect)> = Vec::new();
            ui.ctx().graphics(|g| {
                if let Some(pl) = g.get(layer) {
                    for cs in pl.all_entries().skip(start) {
                        let mut vl = Vec::new();
                        walk_vertical_line_rects(&cs.shape, vp, &mut vl);
                        for vr in vl {
                            vlines27.push((
                                (vr.top() * ppp27).floor() as i32,
                                (vr.bottom() * ppp27).ceil() as i32,
                                cs.clip_rect,
                            ));
                        }
                    }
                }
            });
            gl27.retain(|(l, r, _, _, _, _)| *r > vp.left() && *l < vp.right());
            // 그림마다 자기 범위로 판정한다. 같은 범위 값을 가진 그림에는 같은 결과를 적용한다.
            let mut adj27: Vec<(Rect, f32, f32)> = Vec::new();
            let mut clips27: Vec<Rect> = Vec::new();
            for (_, _, _, _, c, _) in &gl27 {
                if !clips27.contains(c) { clips27.push(*c); }
            }
            for (_, _, c) in &vlines27 {
                if !clips27.contains(c) { clips27.push(*c); }
            }
            for c in &clips27 {
                let ct = (c.min.y * ppp27).round() as i32;
                let cb = (c.max.y * ppp27).round() as i32;
                let pane_top_px = (vp.top() * ppp27).round() as i32;
                let mut clip_rows: Vec<(i32, i32, i32)> = Vec::new();
                let mut ind_rows: Vec<(f32, i32, i32)> = Vec::new();
                let mut new_bot = cb;
                for (l, _, it, ib, cc, logical_top) in &gl27 {
                    if cc != c { continue; }
                    if *it < cb && *ib > cb { new_bot = new_bot.min(*it); }
                    clip_rows.push((*it, *ib, (*logical_top * ppp27).round() as i32));
                    ind_rows.push((*l, *it, *ib));
                }
                let mut new_top = top_ink_clip_px(ct, pane_top_px, &clip_rows);
                if o.state.offset.y > 0.5 || ct > pane_top_px {
                    new_top = hide_orphaned_indented_sublines_px(new_top, &ind_rows);
                }
                let clip_vlines: Vec<(i32, i32)> = vlines27
                    .iter()
                    .filter(|(_, _, cc)| cc == c)
                    .map(|&(vt, vb, _)| (vt, vb))
                    .collect();
                if !clip_vlines.is_empty() {
                    let next_text_top = gl27
                        .iter()
                        .filter(|(l, r, it, _, _, _)| *r > c.min.x && *l < c.max.x && *it >= new_top)
                        .map(|&(_, _, it, _, _, _)| it)
                        .min();
                    new_top = top_vline_tail_clip_px(new_top, next_text_top, &clip_vlines);
                }
                if new_bot < new_top { new_bot = new_top; }
                let nt_pt = if new_top > ct {
                    (new_top as f32 + 0.05) / ppp27
                } else {
                    new_top as f32 / ppp27
                };
                adj27.push((*c, nt_pt, new_bot as f32 / ppp27));
            }
            if adj27.iter().any(|(c, nt, nb)| *nt != (c.min.y * ppp27).round() / ppp27 || *nb != (c.max.y * ppp27).round() / ppp27) {
                ui.ctx().graphics_mut(|g| {
                    let pl = g.entry(layer);
                    let end = pl.next_idx().0;
                    for i in start..end {
                        pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                            let c = cs.clip_rect;
                            let r = cs.shape.visual_bounding_rect();
                            if r.is_finite() && r.left() >= vp.right() - half_px { return; }
                            if let Some((_, nt, nb)) = adj27.iter().find(|(cc, _, _)| *cc == c) {
                                let mut nc = c;
                                nc.max.y = *nb;
                                nc.min.y = nt.min(*nb);
                                cs.clip_rect = nc;
                            }
                        });
                    }
                });
            }
            // 아래끝 맞춤은 칸 아래끝(pane_bot)을 가로지르는 줄만 본다.
            // 글자 잉크 보정은 반쯤 걸친 글자의 잉크 윗끝으로 아래끝을 올린다.
            // 그 자리가 단추 테두리 안이면 단추 윗부분만 남는다 (백업 기록 한국어 150% up3).
            // 최종 아래끝을 가로지르는 줄·단추는 같은 규칙으로 다시 맞춘다.
            // 안쪽 스크롤 그림은 바깥 글이 아래에 있으면 그 범위를 넓히지 않는다.
            ui.ctx().graphics_mut(|g| {
                let pl = g.entry(layer);
                let end = pl.next_idx().0;
                for i in start..end {
                    pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                        let c = cs.clip_rect;
                        let r = cs.shape.visual_bounding_rect();
                        if r.is_finite() && r.left() >= vp.right() - half_px { return; }
                        if !(c.min.x >= shown.min.x - px15 && c.max.x <= shown.max.x + px15) { return; }
                        let inner = nested_limit.borrow().get(i - start).copied().flatten().is_some()
                            || outer_rows.iter().any(|(oc, _)| oc.max.y > c.max.y + half_px && oc.min.y <= c.min.y + half_px);
                        if inner { return; }
                        let bot = dialog_bottom_clip(c.max.y, bot_limit, half_px, &picked);
                        if (bot - c.max.y).abs() > half_px {
                            cs.clip_rect = c.with_max_y(bot);
                        }
                    });
                }
            });
            settle_nested_clips(ui, layer, start, half_px, ppp27, &picked, &gl27, &nested_limit.borrow());
            // 최종 맞춤이 논리 줄 아래끝에서 멈추면, 그 아래로 나간 잉크(베트남어 아래 성조 등)가 다시 잘릴 수 있다.
            // 잉크 아래끝이 그리기 범위를 가로지르면, 한계 안에서는 잉크 아래까지 늘리고 넘으면 잉크 위에서 가린다.
            ui.ctx().graphics_mut(|g| {
                let pl = g.entry(layer);
                let end = pl.next_idx().0;
                for i in start..end {
                    pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                        let c = cs.clip_rect;
                        let r = cs.shape.visual_bounding_rect();
                        if r.is_finite() && r.left() >= vp.right() - half_px {
                            return;
                        }
                        // 안쪽 스크롤 아래의 바깥 안내 윗끝을 넘기지 않는다.
                        let mut limit = bot_limit;
                        for (oc, row) in &outer_rows {
                            // 칸 아래끝 근처에 있는 바깥 글만 한계로 본다. 같은 큰 clip 의 위쪽 줄까지 넣으면
                            // 그 윗끝으로 아래끝을 올려 본문이 사라진다.
                            // 같은 스크롤 안의 줄은 clip 아래끝이 이 스크롤의 bot_limit 안에 있다.
                            // 그 줄 윗끝으로 clip 을 깎으면 설정 내보내기 2열 표의 아래가 다시 잘린다.
                            // 바깥 안내는 이 스크롤 한계보다 아래까지 내려가는 clip 을 가진다.
                            if row.top() >= pane_bot - half_px
                                && outer_clip_is_outside_scroll(oc.max.y, bot_limit, half_px)
                                && outer_row_limits_clip(*oc, *row, c, half_px)
                            {
                                limit = limit.min(row.top());
                            }
                        }
                        if limit <= c.min.y + half_px {
                            return;
                        }
                        let inks: Vec<(f32, f32)> = gl27.iter().filter_map(|(l, r, it, ib, _, _)| {
                            if *r <= c.min.x || *l >= c.max.x { None } else { Some((*it as f32 / ppp27, *ib as f32 / ppp27)) }
                        }).collect();
                        let bot = ink_settle_bottom(c.max.y, limit, half_px, &inks);
                        if (bot - c.max.y).abs() > half_px {
                            cs.clip_rect = c.with_max_y(bot);
                        }
                    });
                }
            });
            settle_nested_clips(ui, layer, start, half_px, ppp27, &picked, &gl27, &nested_limit.borrow());
            // 논리 줄 아래끝이 구분선 한계를 조금 넘어도, 실제 글자 잉크가 한계 안에 있으면
            // 그 줄을 통째로 숨기지 않는다. 논리 상자만 보고 가리면 백신 검사 한국어 225%처럼
            // 첫 줄 잉크가 구분선 위에 들어가는데도 목록이 비어 보인다.
            ui.ctx().graphics_mut(|g| {
                let pl = g.entry(layer);
                let end = pl.next_idx().0;
                for i in start..end {
                    pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                        let c = cs.clip_rect;
                        if c.height() <= half_px {
                            return;
                        }
                        let r = cs.shape.visual_bounding_rect();
                        if r.is_finite() && r.left() >= vp.right() - half_px {
                            return;
                        }
                        let inks: Vec<(f32, f32)> = gl27.iter().filter_map(|(l, rr, it, ib, _, _)| {
                            if *rr <= c.min.x || *l >= c.max.x {
                                None
                            } else {
                                Some((*it as f32 / ppp27, *ib as f32 / ppp27))
                            }
                        }).collect();
                        let want = restore_bottom_clip_if_ink_fits(c.bottom(), bot_limit, half_px, ppp27, &inks);
                        if want > c.bottom() + half_px {
                            cs.clip_rect = c.with_max_y(want);
                        }
                    });
                }
            });
            // 안쪽 스크롤 영역이 바닥 경계에 걸려 실제로 보이는 줄이 하나도 남지 않았는데
            // 그 안쪽 스크롤 손잡이만 조각으로 튀어나오면 깔끔히 숨긴다.
            let actually_vis: Vec<Rect> = ui.ctx().graphics(|g| {
                let mut out = Vec::new();
                if let Some(pl) = g.get(layer) {
                    for cs in pl.all_entries().skip(start) {
                        let c = cs.clip_rect;
                        if c.height() <= half_px {
                            continue;
                        }
                        let mut rows = Vec::new();
                        walk_text_row_rects(&cs.shape, c, wide19, &mut rows);
                        walk_frame_rects(&cs.shape, wide19, row_max19, &mut rows);
                        for row in rows {
                            if row.top() >= c.min.y - half_px && row.bottom() <= c.max.y + half_px && row.right() > vp.left() && row.left() < vp.right() {
                                out.push(row);
                            }
                        }
                    }
                }
                out
            });
            ui.ctx().graphics_mut(|g| {
                let pl = g.entry(layer);
                let end = pl.next_idx().0;
                for i in start..end {
                    pl.mutate_shape(egui::layers::ShapeIdx(i), |cs| {
                        let Some(r) = vertical_scrollbar_rect(&cs.shape) else { return };
                        if is_orphan_inner_scrollbar_stump(r, cs.clip_rect, vp, half_px, &actually_vis) {
                            cs.clip_rect = cs.clip_rect.with_max_y(cs.clip_rect.min.y);
                        }
                    });
                }
            });

        }
    }
}


/// 단추·입력 칸 테두리처럼 한 줄 높이 안의 네모 그림. 얇은 선(구분선)과 좁은 막대(스크롤 손잡이)는 뺀다.
fn walk_frame_rects(s: &egui::Shape, within: Rect, row_max: f32, out: &mut Vec<Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_frame_rects(x, within, row_max, out)),
        egui::Shape::Rect(rs) => {
            // 투명한 네모(누르기 자리 표시 등)는 보이지 않으니 뺀다
            if rs.fill.a() == 0 && (rs.stroke.width <= 0.0 || rs.stroke.color.a() == 0) {
                return;
            }
            let r = rs.rect;
            if r.height() >= 6.0 && r.height() <= row_max && r.width() >= 16.0 && within.intersects(r) {
                out.push(r);
            }
        }
        _ => {}
    }
}

fn walk_text_row_rects(s: &egui::Shape, clip: Rect, within: Rect, out: &mut Vec<Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_text_row_rects(x, clip, within, out)),
        egui::Shape::Text(t) => {
            if t.galley.text().trim().is_empty() {
                return;
            }
            for row in &t.galley.rows {
                if row.glyphs.is_empty() {
                    continue;
                }
                let r = row.rect().translate(t.pos.to_vec2());
                if r.height() <= 0.0 || !within.intersects(r) || !clip.intersects(r) {
                    continue;
                }
                out.push(r);
            }
        }
        _ => {}
    }
}

/// 스크롤 본문에 그려진 글자 줄 자리 (다음 화면에서 아래 가장자리 맞춤에 씀).
/// 이 대화상자 층의 글만 본다: 모든 층을 보면 창 뒤 본창 글(빈 화면 안내 등)이 본문 칸 안에 겹쳐
/// 반 잘린 줄로 잡혀, 853 큰 글꼴 도움말처럼 창이 매 화면 줄었다 늘었다 하다 진짜 마지막 줄을 반만 남긴다.
fn collect_scroll_text_rows(ctx: &egui::Context, layer: egui::LayerId, within: Rect) -> Vec<Rect> {
    let mut out = Vec::new();
    ctx.graphics(|g| {
        let Some(pl) = g.get(layer) else { return };
        for cs in pl.all_entries() {
            walk_text_row_rects(&cs.shape, cs.clip_rect, within, &mut out);
        }
    });
    out
}


/// 지난 화면에서 창이 화면 밖으로 나간 높이. 화면 크기·배율이 바뀌면 버린다
/// (창을 줄였다 되돌렸을 때 짧은 화면의 값을 그대로 쓰면 창이 작게 남는다).
fn overflow_extra(ctx: &egui::Context, id: egui::Id) -> f32 {
    let screen = ctx.content_rect();
    let ppp = ctx.pixels_per_point();
    match ctx.data(|d| d.get_temp::<(f32, f32, f32, f32)>(id.with("hz-dialog-overflow"))) {
        Some((sh, sw, lp, o)) if (sh - screen.height()).abs() <= 0.5 && (sw - screen.width()).abs() <= 0.5 && (lp - ppp).abs() <= 0.01 => o,
        _ => 0.0,
    }
}

fn store_overflow(ctx: &egui::Context, id: egui::Id, over: f32) {
    let screen = ctx.content_rect();
    let ppp = ctx.pixels_per_point();
    ctx.data_mut(|d| d.insert_temp(id.with("hz-dialog-overflow"), (screen.height(), screen.width(), ppp, over)));
}

/// 지난 화면의 반 잘림 보정. 화면 높이·배율이 바뀌면(세션 도중 배율 변경) 버린다.
fn halfcut_extra(ui: &Ui, id: egui::Id) -> f32 {
    let screen_h = ui.ctx().content_rect().height();
    let ppp = ui.ctx().pixels_per_point();
    match ui.ctx().data(|d| d.get_temp::<(f32, f32, f32)>(id)) {
        Some((sh, lp, s)) if (sh - screen_h).abs() <= 0.5 && (lp - ppp).abs() <= 0.01 => s,
        _ => 0.0,
    }
}

fn store_halfcut(ui: &Ui, id: egui::Id, shrink: f32) {
    let screen_h = ui.ctx().content_rect().height();
    let ppp = ui.ctx().pixels_per_point();
    ui.ctx().data_mut(|d| d.insert_temp(id, (screen_h, ppp, shrink)));
}

/// 스크롤 아래 가장자리에 반만 보이는 칸이 있으면, 그 칸이 안 보이게 줄일 높이.
/// interact_rect 는 이미 잘려 아래가 가장자리와 같을 수 있어, 그 경우도 반 잘림으로 본다.
/// 줄인 뒤에는 잘림이 사라져 0이 되므로, 창이 같을 때는 `extra`(지난 화면 값)를 유지한다.
fn measured_halfcut_shrink(ui: &Ui, viewport: Rect, view: f32, extra: f32) -> f32 {
    // 지난 보정(extra)만큼 이미 줄어든 가장자리로 재면, 보정 때문에 가장자리에 걸린 윗줄까지 반 잘림으로 보고
    // 보정이 커져 pt 560x400 225% 압축 창의 둘째 형식 줄이 통째로 가려졌음. 보정을 빼기 전 가장자리로 다시 잰다.
    let base = viewport.with_max_y(viewport.bottom() + extra.max(0.0));
    halfcut_cut_top(ui, base, view * 0.5, 3.0).map(|t| (base.bottom() - t).max(0.0) + 4.0).unwrap_or(0.0)
}

/// 스크롤 아래 가장자리에 반만 보이는 칸들 가운데 가장 위 칸의 윗변 (없으면 None). `max_h` 보다 높은 칸은 줄로 보지 않는다
fn halfcut_cut_top(ui: &Ui, viewport: Rect, max_h: f32, min_vis: f32) -> Option<f32> {
    let rows = collect_scroll_text_rows(ui.ctx(), ui.layer_id(), viewport);
    let edge = viewport.bottom();
    let mut cut_top: Option<f32> = None;
    for r in rows.iter().copied().chain(ui.ctx().interactive_rects_last_pass()) {
        if r.height() > max_h || r.top() <= viewport.top() + 8.0 || r.top() < edge - 80.0 {
            continue;
        }
        if r.left() < viewport.left() - 2.0 || r.right() > viewport.right() + 2.0 {
            continue;
        }
        let vis = r.intersect(viewport);
        if !vis.is_positive() || vis.height() < min_vis {
            continue;
        }
        let past = r.bottom() > edge + 0.5 && (r.height() - vis.height()) >= 2.5;
        // 이미 잘린 interact_rect 는 높이가 단추보다 짧고 아래가 가장자리와 같다
        let at_edge = (edge - r.bottom()).abs() <= 1.5
            && r.top() < edge - 8.0
            && r.height() + 1.0 < ui.spacing().interact_size.y;
        if past || at_edge {
            cut_top = Some(cut_top.map_or(r.top(), |t| t.min(r.top())));
        }
    }
    cut_top
}

/// 그림 글자만 있는 단추(「×」「⬆」「」「?」)에 화면 읽기 프로그램용 이름을 단다.
/// 보이는 모양은 그대로이고, 화면 읽기에서만 이 이름으로 읽힌다.
pub fn named(resp: egui::Response, name: &str) -> egui::Response {
    let enabled = resp.enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name));
    resp
}

/// 입력칸에 화면 읽기 이름을 단다 (TextInput 역할 유지).
pub fn named_input(resp: egui::Response, name: &str) -> egui::Response {
    let label = name.to_string();
    resp.ctx.accesskit_node_builder(resp.id, |node| {
        node.set_label(label);
    });
    resp
}

/// 모드 고르기 단추의 그림 크기(논리 점). 글자 왼쪽에 두고, 단추 높이는 글자 줄과 비슷하게 맞춘다.
pub const MODE_ICON: f32 = 20.0;

/// 설정 위 모드 단추에 쓰는 햄스터 그림: 쉬운=공갈젖꼭지 아기, 일반=보통, 상세=안경·학사모.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModeKind {
    Easy,
    Normal,
    Expert,
}

fn mode_png(kind: ModeKind, px: f32) -> (&'static str, &'static [u8]) {
    match kind {
        ModeKind::Easy if px <= 28.0 => (
            "hz-mode-easy-20",
            include_bytes!("../assets/mode/easy_20.png"),
        ),
        ModeKind::Easy if px <= 44.0 => (
            "hz-mode-easy-40",
            include_bytes!("../assets/mode/easy_40.png"),
        ),
        ModeKind::Easy => (
            "hz-mode-easy-48",
            include_bytes!("../assets/mode/easy_48.png"),
        ),
        ModeKind::Normal if px <= 28.0 => (
            "hz-mode-normal-20",
            include_bytes!("../assets/mode/normal_20.png"),
        ),
        ModeKind::Normal if px <= 44.0 => (
            "hz-mode-normal-40",
            include_bytes!("../assets/mode/normal_40.png"),
        ),
        ModeKind::Normal => (
            "hz-mode-normal-48",
            include_bytes!("../assets/mode/normal_48.png"),
        ),
        ModeKind::Expert if px <= 28.0 => (
            "hz-mode-expert-20",
            include_bytes!("../assets/mode/expert_20.png"),
        ),
        ModeKind::Expert if px <= 44.0 => (
            "hz-mode-expert-40",
            include_bytes!("../assets/mode/expert_40.png"),
        ),
        ModeKind::Expert => (
            "hz-mode-expert-48",
            include_bytes!("../assets/mode/expert_48.png"),
        ),
    }
}

/// 모드 단추 그림을 읽어 캐시에 둔다. `display` 는 논리 점, 화면 배율에 맞춰 20/40/48 PNG 를 고른다.
pub fn mode_icon_texture(
    ctx: &egui::Context,
    kind: ModeKind,
    display: f32,
) -> Option<egui::TextureHandle> {
    let px = display * ctx.pixels_per_point();
    let (id, bytes) = mode_png(kind, px);
    let key = egui::Id::new(id);
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(t);
    }
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let ci = egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    let t = ctx.load_texture(id, ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    Some(t)
}

/// 쉬운·일반·상세 모드 단추. `label` 은 번역된 글자 그대로. 그림은 글자 왼쪽에 20점으로 그린다.
pub fn mode_choice(
    ui: &mut Ui,
    p: &Palette,
    selected: bool,
    label: &str,
    kind: ModeKind,
) -> egui::Response {
    let pad_x = 6.0;
    let pad_y = 3.0;
    let gap = 4.0;
    let icon_sz = vec2(MODE_ICON, MODE_ICON);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = if selected { p.on_accent() } else { p.text };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let text_sz = galley.size();
    let inner_h = MODE_ICON.max(text_sz.y);
    let size = vec2(
        pad_x + MODE_ICON + gap + text_sz.x + pad_x,
        inner_h + pad_y * 2.0,
    );
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if selected { p.accent } else { p.card };
    let border = if selected { p.accent } else { p.border };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        egui::Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let inner = Rect::from_min_max(rect.min + vec2(pad_x, pad_y), rect.max - vec2(pad_x, pad_y));
    let icon_rect = egui::Align2::LEFT_CENTER.align_size_within_rect(icon_sz, inner);
    if let Some(t) = mode_icon_texture(ui.ctx(), kind, MODE_ICON) {
        egui::Image::new(&t)
            .fit_to_exact_size(icon_sz)
            .paint_at(ui, icon_rect);
    }
    let tr = Rect::from_min_max(egui::pos2(icon_rect.right() + gap, inner.top()), inner.max);
    let text_pos = egui::Align2::LEFT_CENTER
        .align_size_within_rect(text_sz, tr)
        .min;
    ui.painter().galley(text_pos, galley, color);
    named(resp, label)
}

/// 첫 실행 모드 카드의 햄스터 그림(192px 투명 PNG, 화면 배율에 맞춰 줄여 그림).
pub fn mode_card_texture(ctx: &egui::Context, kind: ModeKind) -> Option<egui::TextureHandle> {
    let (id, bytes): (&str, &[u8]) = match kind {
        ModeKind::Easy => ("hz-mode-easy-card", include_bytes!("../assets/mode/easy_card.png")),
        ModeKind::Normal => ("hz-mode-normal-card", include_bytes!("../assets/mode/normal_card.png")),
        ModeKind::Expert => ("hz-mode-expert-card", include_bytes!("../assets/mode/expert_card.png")),
    };
    let key = egui::Id::new(id);
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(t);
    }
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let ci = egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    let t = ctx.load_texture(id, ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    Some(t)
}

/// 화면 읽기 프로그램에 넘기기 직전에 단추·글자 이름에서 그림 글자를 뺀다 (`hamsooni_zip::a11y`).
/// 화면 읽기 프로그램이 붙어 있을 때만 egui 가 접근성 트리를 만들므로 평소에는 하는 일이 없다.
/// 글 입력 칸의 값(사용자가 친 글자·암호)은 건드리지 않는다.
pub struct SpokenNames;

impl egui::Plugin for SpokenNames {
    fn debug_name(&self) -> &'static str {
        "spoken-names"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, out: &mut egui::FullOutput) {
        use egui::accesskit::Role;
        use hamsooni_zip::a11y::{needs_cleaning, spoken};
        let Some(u) = out.platform_output.accesskit_update.as_mut() else { return };
        for (_, node) in u.nodes.iter_mut() {
            let input = matches!(node.role(), Role::TextInput | Role::MultilineTextInput | Role::SearchInput | Role::PasswordInput);
            if let Some(s) = node.label().filter(|s| needs_cleaning(s)) {
                let c = spoken(s);
                if c.is_empty() { node.clear_label() } else { node.set_label(c) }
            }
            if let Some(s) = node.description().filter(|s| needs_cleaning(s)) {
                let c = spoken(s);
                if c.is_empty() { node.clear_description() } else { node.set_description(c) }
            }
            if !input {
                if let Some(s) = node.value().filter(|s| needs_cleaning(s)) {
                    let c = spoken(s);
                    if c.is_empty() { node.clear_value() } else { node.set_value(c) }
                }
            }
        }
    }
}

#[cfg(test)]
mod a11y_tests {
    use super::*;

    #[test]
    fn screen_reader_names_have_no_icon_glyphs_but_typed_text_is_untouched() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.add_plugin(SpokenNames);
        ctx.add_plugin(SpokenNames); // 두 번 붙여도 한 번만
        let mut typed = String::from("🔒 내가 친 글자");
        let mut out = None;
        for _ in 0..2 {
            if let Some(mut o) = out.take() {
                let o: &mut egui::FullOutput = &mut o;
                o.textures_delta.clear();
            }
            out = Some(ctx.run_ui(Default::default(), |ui| {
                let _ = ui.button("📦 압축하기");
                ui.label("🖥 내 PC");
                let _ = named(ui.button("⬆"), "위 폴더로");
                let _ = named(ui.small_button("×"), "닫기");
                let _ = check(ui, &mut true, "⚠ 주의해서 켜기");
                ui.text_edit_singleline(&mut typed);
            }));
        }
        let mut out = out.unwrap();
        out.textures_delta.clear();
        let u = out.platform_output.accesskit_update.take().expect("접근성 트리");
        let mut names = vec![];
        let mut input_value = None;
        for (_, n) in &u.nodes {
            if n.role() == egui::accesskit::Role::TextInput {
                input_value = n.value().map(str::to_string);
                continue;
            }
            names.extend(n.label().map(str::to_string));
            names.extend(n.value().map(str::to_string));
        }
        for want in ["압축하기", "내 PC", "위 폴더로", "닫기", "주의해서 켜기"] {
            assert!(names.iter().any(|n| n == want), "{want} 없음: {names:?}");
        }
        assert!(names.iter().all(|n| !n.chars().any(hamsooni_zip::a11y::is_icon) && n != "×"), "{names:?}");
        assert_eq!(input_value.as_deref(), Some("🔒 내가 친 글자"), "입력 칸 값은 그대로");
    }
}

#[cfg(test)]
mod mode_icon_tests {
    use super::*;

    const ICONS: &[(&str, &[u8], u32)] = &[
        ("easy_20", include_bytes!("../assets/mode/easy_20.png"), 20),
        ("easy_24", include_bytes!("../assets/mode/easy_24.png"), 24),
        ("easy_40", include_bytes!("../assets/mode/easy_40.png"), 40),
        ("easy_48", include_bytes!("../assets/mode/easy_48.png"), 48),
        (
            "normal_20",
            include_bytes!("../assets/mode/normal_20.png"),
            20,
        ),
        (
            "normal_24",
            include_bytes!("../assets/mode/normal_24.png"),
            24,
        ),
        (
            "normal_40",
            include_bytes!("../assets/mode/normal_40.png"),
            40,
        ),
        (
            "normal_48",
            include_bytes!("../assets/mode/normal_48.png"),
            48,
        ),
        (
            "expert_20",
            include_bytes!("../assets/mode/expert_20.png"),
            20,
        ),
        (
            "expert_24",
            include_bytes!("../assets/mode/expert_24.png"),
            24,
        ),
        (
            "expert_40",
            include_bytes!("../assets/mode/expert_40.png"),
            40,
        ),
        (
            "expert_48",
            include_bytes!("../assets/mode/expert_48.png"),
            48,
        ),
    ];

    /// 쉬운·일반·상세 모드 그림 세 종류가 투명 PNG 로 들어가고, 젖꼭지·안경·학사모가 남아 있어요
    #[test]
    fn mode_icons_decode_with_transparency_and_features() {
        let mut saw = std::collections::HashSet::new();
        for (name, bytes, dim) in ICONS {
            let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                .unwrap_or_else(|e| panic!("{name}: PNG 읽기 실패: {e}"))
                .to_rgba8();
            assert_eq!(img.width(), *dim, "{name}: 너비");
            assert_eq!(img.height(), *dim, "{name}: 높이");
            let mut clear = 0u32;
            let mut solid = 0u32;
            let mut pink = 0u32;
            let mut dark = 0u32;
            for px in img.pixels() {
                let [r, g, b, a] = px.0;
                if a < 16 {
                    clear += 1;
                }
                if a >= 200 {
                    solid += 1;
                    if r > 180 && g < 170 && b < 170 {
                        pink += 1;
                    }
                    if (r as u16 + g as u16 + b as u16) < 160 {
                        dark += 1;
                    }
                }
            }
            assert!(clear >= 8, "{name}: 배경이 투명해야 해요 (투명 {clear})");
            assert!(
                solid >= 20,
                "{name}: 햄스터 몸이 보여야 해요 (불투명 {solid})"
            );
            if name.starts_with("easy_") {
                assert!(
                    pink >= 2,
                    "{name}: 공갈젖꼭지(분홍)가 보여야 해요 (분홍 {pink})"
                );
            }
            if name.starts_with("expert_") {
                assert!(
                    dark >= 6,
                    "{name}: 안경·학사모(어두운 색)가 보여야 해요 (어두움 {dark})"
                );
            }
            saw.insert(name.split('_').next().unwrap());
        }
        assert_eq!(
            saw.len(),
            3,
            "쉬운·일반·상세 그림이 모두 있어야 해요: {saw:?}"
        );
    }

    #[test]
    fn mode_icon_textures_load_in_egui() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let mut ok = 0;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for kind in [ModeKind::Easy, ModeKind::Normal, ModeKind::Expert] {
                let t =
                    mode_icon_texture(ui.ctx(), kind, MODE_ICON).expect("모드 그림을 읽어야 해요");
                let sz = t.size();
                assert!(sz[0] >= 20 && sz[1] >= 20, "모드 그림 크기 {sz:?}");
                ok += 1;
            }
        });
        out.textures_delta.clear();
        assert_eq!(ok, 3, "모드 그림 세 장이 텍스처로 올라가야 해요");
    }

    const CARDS: &[(&str, &[u8])] = &[
        ("easy_card", include_bytes!("../assets/mode/easy_card.png")),
        ("normal_card", include_bytes!("../assets/mode/normal_card.png")),
        ("expert_card", include_bytes!("../assets/mode/expert_card.png")),
    ];

    /// 첫 실행 카드용 햄스터 세 장이 투명하고, 젖꼭지·안경·학사모가 남아 있어요
    #[test]
    fn mode_card_images_decode_with_transparency_and_features() {
        for (name, bytes) in CARDS {
            let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                .unwrap_or_else(|e| panic!("{name}: PNG 읽기 실패: {e}"))
                .to_rgba8();
            assert_eq!(img.width(), 192, "{name}: 너비");
            assert_eq!(img.height(), 192, "{name}: 높이");
            let mut clear = 0u32;
            let mut solid = 0u32;
            let mut pink = 0u32;
            let mut dark = 0u32;
            let mut edge_white = 0u32;
            let w = img.width() as i32;
            let h = img.height() as i32;
            let get = |x: i32, y: i32| -> [u8; 4] {
                if x < 0 || y < 0 || x >= w || y >= h {
                    [0, 0, 0, 0]
                } else {
                    img.get_pixel(x as u32, y as u32).0
                }
            };
            for y in 0..h {
                for x in 0..w {
                    let [r, g, b, a] = get(x, y);
                    if a < 16 {
                        clear += 1;
                    }
                    if a >= 200 {
                        solid += 1;
                        if r > 180 && g < 170 && b < 170 {
                            pink += 1;
                        }
                        if (r as u16 + g as u16 + b as u16) < 160 {
                            dark += 1;
                        }
                        if r >= 248 && g >= 248 && b >= 248 {
                            let neighbor_clear = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                                .into_iter()
                                .any(|(dx, dy)| get(x + dx, y + dy)[3] < 32);
                            if neighbor_clear {
                                edge_white += 1;
                            }
                        }
                    }
                }
            }
            assert!(clear >= 100, "{name}: 배경이 투명해야 해요 (투명 {clear})");
            assert!(
                solid >= 200,
                "{name}: 햄스터 몸이 보여야 해요 (불투명 {solid})"
            );
            assert!(
                edge_white <= 8,
                "{name}: 분홍·어두운 카드에서 흰 테두리가 보이면 안 돼요 (가장자리 흰 점 {edge_white})"
            );
            if *name == "easy_card" {
                assert!(
                    pink >= 8,
                    "{name}: 공갈젖꼭지(분홍)가 보여야 해요 (분홍 {pink})"
                );
            }
            if *name == "expert_card" {
                assert!(
                    dark >= 20,
                    "{name}: 안경·학사모(어두운 색)가 보여야 해요 (어두움 {dark})"
                );
            }
        }
    }

    #[test]
    fn mode_card_textures_load_in_egui() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let mut ok = 0;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for kind in [ModeKind::Easy, ModeKind::Normal, ModeKind::Expert] {
                let t = mode_card_texture(ui.ctx(), kind).expect("모드 카드 그림을 읽어야 해요");
                let sz = t.size();
                assert_eq!(sz, [192, 192], "모드 카드 그림 크기 {sz:?}");
                ok += 1;
            }
        });
        out.textures_delta.clear();
        assert_eq!(ok, 3, "모드 카드 그림 세 장이 텍스처로 올라가야 해요");
    }
}

/// 눈에 잘 보이는 체크 상자 (egui 기본 체크 상자는 이 테마에서 테두리가 없어 켜짐/꺼짐이 잘 안 보였음).
/// 꺼짐: 진한 테두리의 빈 네모. 켜짐: 강조색으로 채운 네모 + 흰(또는 대비가 더 큰) 체크 표시. 글자를 눌러도 바뀜.
/// `ui.checkbox` 와 같은 쓰임: 바뀌면 `changed`, 화면 읽기 프로그램에는 체크 상자로 알림, Tab·Space 로도 켜고 끔.
/// 체크박스 바깥 폭: 상자·간격·글자. `check`와 같은 크기를 쓴다.
pub fn check_outer_w(ui: &Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let tw = ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x);
    18.0 + 8.0 + tw
}

pub fn check(ui: &mut Ui, checked: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    let p = Palette::get(ui);
    let text: egui::WidgetText = text.into();
    const BOX: f32 = 18.0;
    const GAP: f32 = 8.0;
    const MIN_H: f32 = 24.0; // 누르기 편한 높이
    let has_text = !text.is_empty();
    let wrap_w = ui.available_width() - BOX - GAP;
    let galley = has_text.then(|| text.into_galley(ui, Some(egui::TextWrapMode::Wrap), wrap_w.max(20.0), egui::TextStyle::Button));
    let text_size = galley.as_ref().map_or(egui::Vec2::ZERO, |g| g.size());
    let size = vec2(BOX + if has_text { GAP + text_size.x } else { 0.0 }, text_size.y.max(MIN_H));
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }
    let label = galley.as_ref().map(|g| g.text().to_string()).unwrap_or_default();
    let now = *checked;
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, now, &label));
    if ui.is_rect_visible(rect) {
        let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
        let box_rect = Rect::from_center_size(egui::pos2(rect.min.x + BOX / 2.0, rect.center().y), vec2(BOX, BOX));
        let painter = ui.painter();
        let hot = resp.hovered() || resp.has_focus();
        if now {
            painter.rect_filled(box_rect, CornerRadius::same(4), fade(p.accent));
            // 체크 표시 (두 줄)
            let s = egui::Stroke::new(2.4, fade(check_mark_color(&p)));
            let a = box_rect.lerp_inside(vec2(0.22, 0.52));
            let b = box_rect.lerp_inside(vec2(0.42, 0.72));
            let c = box_rect.lerp_inside(vec2(0.79, 0.30));
            painter.line_segment([a, b], s);
            painter.line_segment([b, c], s);
            if hot {
                painter.rect_stroke(box_rect.expand(1.5), CornerRadius::same(5), egui::Stroke::new(1.5, fade(p.accent)), egui::StrokeKind::Outside);
            }
        } else {
            painter.rect_filled(box_rect, CornerRadius::same(4), fade(p.card));
            let border = if hot { p.accent } else { check_border_color(&p) };
            painter.rect_stroke(box_rect, CornerRadius::same(4), egui::Stroke::new(if hot { 2.0 } else { 1.6 }, fade(border)), egui::StrokeKind::Inside);
        }
        if let Some(g) = galley {
            let pos = egui::pos2(box_rect.max.x + GAP, rect.center().y - text_size.y / 2.0);
            painter.galley(pos, g, if enabled { p.text } else { p.disabled_text() });
        }
    }
    resp
}

/// 체크 표시 색: 흰색이 강조색 위에서 충분히 보이면(대비 3:1 이상, WCAG 그래픽 기준) 흰색, 아니면 대비가 더 큰 색
pub fn check_mark_color(p: &Palette) -> Color32 {
    if crate::theme::contrast(Color32::WHITE, p.accent) >= 3.0 { Color32::WHITE } else { p.on_accent() }
}

/// 빈 체크 상자 테두리 색 (`check` 와 같은 값)
pub fn check_border_color(p: &Palette) -> Color32 {
    p.subtext
}

/// 꺼진 스위치 바탕: 카드 위에서 켜짐/꺼짐이 한눈에 보이도록 중간 회색.
pub fn switch_off_track_color(p: &Palette) -> Color32 {
    let mut c = mix_rgb(p.card, p.subtext, 0.5);
    if crate::theme::contrast(c, p.card) < 3.0 {
        c = mix_rgb(p.card, p.subtext, 0.75);
    }
    c
}

pub(super) fn mix_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), 255)
}

/// 주의 상자용 부드러운 경고 색(노란 폴더색을 카드에 섞음). 위험 빨강은 쓰지 않음.
pub fn soft_warn_fill(p: &Palette) -> Color32 {
    mix_rgb(p.card, p.folder, if p.dark { 0.22 } else { 0.16 })
}

pub fn soft_warn_stroke(p: &Palette) -> Color32 {
    mix_rgb(p.folder, p.text, if p.dark { 0.35 } else { 0.28 })
}

fn switch_knob_on_color(track: Color32) -> Color32 {
    let dark = Color32::from_rgb(24, 20, 28);
    if crate::theme::contrast(Color32::WHITE, track) >= crate::theme::contrast(dark, track) {
        Color32::WHITE
    } else {
        dark
    }
}

/// 같은 색 계통을 유지하며 채널 비율대로 조금 어둡게 (검자주색으로 치우치지 않게)
fn deepen_same_hue(c: Color32, t: f32) -> Color32 {
    mix_rgb(c, Color32::from_rgb(0, 0, 0), t.clamp(0.0, 1.0))
}

/// 켜진 스위치 트랙 색. 그 테마의 강조색을 그대로 써서 핑크는 핑크로 보이게 한다.
/// 손잡이(밝게는 흰 손잡이)와 트랙의 대비가 3:1 이 되도록만 같은 색 계통으로 조금 어둡게 한다.
/// 트랙과 카드의 대비가 모자라면 [`switch_on_track_border`] 로 얇은 테두리를 더한다. 단추 등 다른 강조색은 그대로다.
pub fn switch_on_track_color(p: &Palette) -> Color32 {
    let acc = p.accent;
    if crate::theme::contrast(switch_knob_on_color(acc), acc) >= 3.0 {
        return acc;
    }
    let mut best = acc;
    for i in 1..=40 {
        let cand = deepen_same_hue(acc, i as f32 / 80.0);
        best = cand;
        if crate::theme::contrast(switch_knob_on_color(cand), cand) >= 3.0 {
            return cand;
        }
    }
    best
}

/// 켜진 트랙이 카드와 3:1 이 안 될 때만 쓰는, 같은 색 계통의 얇은 테두리
pub fn switch_on_track_border(p: &Palette) -> Option<Color32> {
    let on = switch_on_track_color(p);
    if crate::theme::contrast(on, p.card) >= 3.0 {
        return None;
    }
    for i in 1..=80 {
        let cand = deepen_same_hue(on, i as f32 / 80.0);
        if crate::theme::contrast(cand, p.card) >= 3.0 {
            return Some(cand);
        }
    }
    Some(p.text)
}

/// 스위치 트랙 폭(설정 줄에서 오른쪽 자리를 비울 때).
pub const ON_OFF_TRACK_W: f32 = 42.0;
const ON_OFF_TRACK_H: f32 = 24.0;

/// 애플 스타일 켜기/끄기 스위치. 켜짐은 강조색, 옆에 「켜짐」/「꺼짐」(두 글자 폭을 미리 잡아 바뀔 때 줄이 흔들리지 않게).
/// 누르거나, 초점이 있을 때 Space·Enter 로 바뀜. 화면 읽기 이름은 `name`(보통 「켜기」)이고 상태는 선택됨/안 됨으로 전달한다.
pub fn on_off_switch(ui: &mut Ui, on: &mut bool, name: impl Into<egui::WidgetText>) -> egui::Response {
    on_off_switch_ex(ui, on, name, true)
}

/// `show_state_label` 이 false 이면 옆의 「켜짐」/「꺼짐」 글자를 그리지 않는다 (설정 줄처럼 이름이 이미 있을 때). 화면 읽기 상태는 그대로 전달한다.
pub fn on_off_switch_ex(ui: &mut Ui, on: &mut bool, name: impl Into<egui::WidgetText>, show_state_label: bool) -> egui::Response {
    let p = Palette::get(ui);
    let a11y = name.into().text().to_string();
    const TW: f32 = ON_OFF_TRACK_W;
    const TH: f32 = ON_OFF_TRACK_H;
    const PAD: f32 = 2.0;
    const GAP: f32 = 8.0;

    let (g_on, g_off, lab_w, lab_h) = if show_state_label {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let (lab_on, lab_off) = (t!("켜짐").to_string(), t!("꺼짐").to_string());
        ui.fonts_mut(|f| {
            let c = p.text;
            let a = f.layout_no_wrap(lab_on, font.clone(), c);
            let b = f.layout_no_wrap(lab_off, font, c);
            let w = a.size().x.max(b.size().x);
            let h = a.size().y.max(b.size().y);
            (Some(a), Some(b), w, h)
        })
    } else {
        (None, None, 0.0, 0.0)
    };
    let size = vec2(if show_state_label { TW + GAP + lab_w } else { TW }, TH.max(lab_h).max(24.0));
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();

    let key = enabled
        && resp.has_focus()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space) || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    if enabled && (resp.clicked() || key) {
        *on = !*on;
        resp.mark_changed();
    }

    let now = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, now, &a11y));

    if ui.is_rect_visible(rect) {
        let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
        let slide = ui.ctx().animate_bool(resp.id, now);
        let track = Rect::from_min_size(egui::pos2(rect.min.x, rect.center().y - TH / 2.0), vec2(TW, TH));
        let radius = TH / 2.0;
        let off_c = switch_off_track_color(&p);
        let on_c = switch_on_track_color(&p);
        let fill = fade(mix_rgb(off_c, on_c, slide));
        let painter = ui.painter();
        painter.rect_filled(track, CornerRadius::same(radius as u8), fill);
        let hot = resp.hovered() || resp.has_focus();
        if hot {
            painter.rect_stroke(track.expand(1.5), CornerRadius::same((radius + 1.5) as u8), egui::Stroke::new(1.5, fade(p.accent)), egui::StrokeKind::Outside);
        } else if slide < 0.5 {
            painter.rect_stroke(track, CornerRadius::same(radius as u8), egui::Stroke::new(1.2, fade(p.subtext)), egui::StrokeKind::Inside);
        } else if let Some(border) = switch_on_track_border(&p) {
            painter.rect_stroke(track, CornerRadius::same(radius as u8), egui::Stroke::new(1.2, fade(border)), egui::StrokeKind::Inside);
        }
        let knob_d = TH - PAD * 2.0;
        let x0 = track.min.x + PAD + knob_d / 2.0;
        let x1 = track.max.x - PAD - knob_d / 2.0;
        let kx = x0 + (x1 - x0) * slide;
        let knob_fill = if crate::theme::contrast(Color32::WHITE, fill) >= 3.0 { Color32::WHITE } else { p.on_accent() };
        painter.circle_filled(egui::pos2(kx, track.center().y), knob_d / 2.0, fade(knob_fill));
        if let Some(g) = if now { g_on } else { g_off } {
            let pos = egui::pos2(track.max.x + GAP, rect.center().y - lab_h / 2.0);
            painter.galley(pos, g, if enabled { p.text } else { p.disabled_text() });
        }
    }
    resp
}

/// 설정 줄: 왼쪽 이름(줄바꿈), 오른쪽 스위치(켜짐/꺼짐 글자 없음). 이름 줄을 눌러도 바뀜. 화면 읽기 이름은 왼쪽 글자, 상태는 선택됨/안 됨.
pub fn on_off_row(ui: &mut Ui, on: &mut bool, label: impl Into<egui::WidgetText>) -> egui::Response {
    on_off_row_ex(ui, on, label, None)
}

/// 같은 `col` 을 쓰는 줄끼리 글 칸 폭을 가장 긴 글에 맞추고, 스위치를 그 바로 뒤 같은 세로 줄에 둔다
/// (줄 끝까지 밀면 글과 스위치가 멀어 보이고, 글마다 바로 뒤에 두면 스위치가 들쭉날쭉했음).
/// 가장 긴 글 폭은 지난 화면에서 잰 값을 쓰므로 첫 화면 다음에 자리를 잡는다.
pub fn on_off_row_column(ui: &mut Ui, on: &mut bool, label: impl Into<egui::WidgetText>, col: egui::Id) -> egui::Response {
    on_off_row_ex(ui, on, label, Some(col))
}

fn on_off_row_ex(ui: &mut Ui, on: &mut bool, label: impl Into<egui::WidgetText>, col: Option<egui::Id>) -> egui::Response {
    let text: egui::WidgetText = label.into();
    let name = text.text().to_string();
    let enabled = ui.is_enabled();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let gap = ui.spacing().item_spacing.x;
        let wrap_w = (ui.available_width() - ON_OFF_TRACK_W - gap).max(40.0);
        let galley = text.into_galley(ui, Some(egui::TextWrapMode::Wrap), wrap_w, egui::TextStyle::Body);
        let lab_h = galley.size().y.max(ON_OFF_TRACK_H);
        let lab_w = match col {
            Some(col) => {
                let natural = galley.size().x;
                let now = ui.ctx().cumulative_pass_nr();
                let key = col.with("hz-on-off-col");
                // (이번 화면 번호, 이번 화면 최대, 지난 화면 최대)
                let (pass, cur, last) = ui.ctx().data(|d| d.get_temp::<(u64, f32, f32)>(key)).unwrap_or((now, 0.0, 0.0));
                let (cur, last) = if pass == now { (cur, last) } else { (0.0, cur) };
                let cur = cur.max(natural);
                ui.ctx().data_mut(|d| d.insert_temp(key, (now, cur, last)));
                last.max(natural).min(wrap_w)
            }
            None => wrap_w,
        };
        let (lab_rect, lab) = ui.allocate_exact_size(vec2(lab_w, lab_h), egui::Sense::click());
        if ui.is_rect_visible(lab_rect) {
            let p = Palette::get(ui);
            let pos = egui::pos2(lab_rect.min.x, lab_rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(pos, galley, if enabled { p.text } else { p.disabled_text() });
        }
        let mut sw = on_off_switch_ex(ui, on, &name, false);
        if enabled && lab.clicked() {
            *on = !*on;
            sw.mark_changed();
        }
        sw.union(lab)
    })
    .inner
}


#[cfg(test)]
mod check_tests {
    use super::*;
    use hamsooni_zip::settings::ThemeColor;

    /// 모든 테마 색 × 밝게/어둡게: 빈 상자 테두리와 체크 표시가 배경·강조색과 3:1 이상
    #[test]
    fn checkbox_is_visible_in_every_theme() {
        for t in ThemeColor::ALL {
            crate::theme::set_color(t);
            for dark in [false, true] {
                let p = Palette::of(dark);
                let border = crate::theme::contrast(check_border_color(&p), p.card);
                assert!(border >= 3.0, "{t:?} dark={dark}: 테두리 대비 {border:.2}");
                let mark = crate::theme::contrast(check_mark_color(&p), p.accent);
                assert!(mark >= 3.0, "{t:?} dark={dark}: 체크 대비 {mark:.2}");
                let fill = crate::theme::contrast(p.accent, p.card);
                assert!(fill >= 1.8, "{t:?} dark={dark}: 켜진 상자 대비 {fill:.2}");
            }
        }
        crate::theme::set_color(ThemeColor::Pink);
    }

    /// 모든 테마에서 켜진 트랙은 그 테마 색이고, 꺼진 트랙은 회색, 손잡이 대비는 3:1
    #[test]
    fn switch_is_visible_in_every_theme() {
        for t in ThemeColor::ALL {
            crate::theme::set_color(t);
            for dark in [false, true] {
                let p = Palette::of(dark);
                let off = switch_off_track_color(&p);
                let on = switch_on_track_color(&p);
                let c = crate::theme::contrast(off, p.card);
                assert!(c >= 3.0, "{t:?} dark={dark}: 꺼진 트랙/카드 대비 {c:.2}");
                // 켜진 색은 강조색과 같은 계통 (검자주색·회색으로 치우치지 않음)
                let hue = crate::theme::contrast(on, p.accent);
                assert!(hue < 1.25, "{t:?} dark={dark}: 켜진 트랙이 강조색과 너무 다름 {hue:.2} on={on:?} accent={:?}", p.accent);
                let on_knob = switch_knob_on_color(on);
                let mk = crate::theme::contrast(on_knob, on);
                assert!(mk >= 3.0, "{t:?} dark={dark}: 켜진 손잡이 대비 {mk:.2}");
                let oc = crate::theme::contrast(on, p.card);
                if oc < 3.0 {
                    let border = switch_on_track_border(&p).expect("트랙/카드 대비가 모자라면 테두리가 있어야 함");
                    let bc = crate::theme::contrast(border, p.card);
                    assert!(bc >= 3.0, "{t:?} dark={dark}: 트랙 테두리/카드 대비 {bc:.2}");
                }
                let off_knob = if crate::theme::contrast(Color32::WHITE, off) >= 3.0 { Color32::WHITE } else { p.text };
                let okc = crate::theme::contrast(off_knob, off);
                assert!(okc >= 3.0, "{t:?} dark={dark}: 꺼진 손잡이 대비 {okc:.2}");
            }
        }
        crate::theme::set_color(ThemeColor::Pink);
        let pink = Palette::of(false);
        let on = switch_on_track_color(&pink);
        assert_eq!(on, pink.accent, "밝게 핑크 켜짐은 강조색 그대로여야 함 {on:?}");
    }
}


#[cfg(test)]
mod on_off_switch_tests {
    use super::on_off_switch;
    use eframe::egui;

    fn click(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]
    }

    fn key(k: egui::Key) -> Vec<egui::Event> {
        vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE },
        ]
    }

    fn paint(ctx: &egui::Context, ev: Vec<egui::Event>, focus: bool, on: bool) -> (egui::Rect, bool, bool, egui::Id) {
        let mut rect = egui::Rect::NOTHING;
        let mut id = egui::Id::NULL;
        let mut value = on;
        let mut changed = false;
        let input = egui::RawInput { events: ev, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let r = on_off_switch(ui, &mut value, "켜기");
            if focus {
                r.request_focus();
            }
            changed = r.changed();
            rect = r.rect;
            id = r.id;
        });
        out.textures_delta.clear();
        (rect, value, changed, id)
    }

    #[test]
    fn toggles_on_click_and_on_enter_or_space() {
        let _lang = crate::app::state_tests::env_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        hamsooni_zip::i18n::set_lang("ko");
        let ctx = egui::Context::default();
        let (rect, on, _, _) = paint(&ctx, vec![], false, false);
        assert!(!on);
        let (_, on, changed, _) = paint(&ctx, click(rect.center()), false, false);
        assert!(changed && on, "클릭으로 켜져야 함");
        let (_, on, changed, _) = paint(&ctx, click(rect.center()), false, true);
        assert!(changed && !on, "다시 누르면 꺼져야 함");

        let (_, _, _, id) = paint(&ctx, vec![], true, false);
        assert!(ctx.memory(|m| m.has_focus(id)), "초점이 있어야 함");
        let (_, on, changed, _) = paint(&ctx, key(egui::Key::Enter), true, false);
        assert!(changed && on, "Enter 로 켜져야 함");
        let (_, _, _, id) = paint(&ctx, vec![], true, true);
        assert!(ctx.memory(|m| m.has_focus(id)));
        let (_, on, changed, _) = paint(&ctx, key(egui::Key::Space), true, true);
        assert!(changed && !on, "Space 로 꺼져야 함");
    }
}

/// 짧은 글 옆의 「ⓘ」: 가리키면 자세한 설명이 뜨고, 누르거나 Enter·Space 로도 연다 (화면 읽기에는 설명 글이 이름으로 읽힘)
pub fn info_mark(ui: &mut Ui, detail: &str) -> egui::Response {
    let mut r = ui.add(egui::Button::new(egui::RichText::new("ⓘ").small()).frame(false));
    if !egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&r)) {
        r = r.on_hover_text(detail);
    }
    let text = detail.to_owned();
    egui::Popup::from_toggle_button_response(&r)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(move |ui| {
            ui.set_max_width(280.0);
            ui.add(egui::Label::new(text).wrap());
        });
    named(r, detail)
}

/// 도움말 주제용 「ⓘ」: 분홍 「?」 대신 씀. 눌러서 도움말 창을 여는 것은 호출하는 쪽에서 함.
pub fn help_mark(ui: &mut Ui, name: &str) -> egui::Response {
    named(ui.add(egui::Button::new(egui::RichText::new("ⓘ").small()).frame(false)), name)
}

/// 긴 설명용 「ⓘ」: 눌러서 열고, 내용이 길면 스크롤한다. 가로·세로는 창 크기에 맞춰 잘리지 않게 줄인다.
#[allow(dead_code)] // 단위 시험·짧은 설명용. 압축영수증은 info_mark_long_ui 를 씀
pub fn info_mark_long(ui: &mut Ui, detail: &str, salt: &'static str) -> egui::Response {
    let text = detail.to_owned();
    info_mark_long_ui(ui, detail, salt, move |ui| {
        ui.add(egui::Label::new(text).wrap());
    })
}

/// [`info_mark_long`] 과 같은 스크롤 팝업이지만, 본문을 직접 그린다 (압축영수증 설명 등).
pub fn info_mark_long_ui(ui: &mut Ui, a11y: &str, salt: &'static str, add: impl FnOnce(&mut Ui) + 'static) -> egui::Response {
    let r = ui.push_id(salt, |ui| ui.add(egui::Button::new(egui::RichText::new("ⓘ").small()).frame(false))).inner;
    let screen = ui.ctx().content_rect();
    // 테두리·그림자가 창 밖으로 나가 글이 잘리지 않게, 열리는 쪽 높이만 씀
    let chrome = 20.0;
    let margin = 8.0;
    let below = (screen.bottom() - r.rect.bottom() - margin - chrome).max(80.0);
    let above = (r.rect.top() - screen.top() - margin - chrome).max(80.0);
    let open_above = above > below;
    let max_h = (if open_above { above } else { below }).min(screen.height() * 0.72).clamp(120.0, 400.0);
    let max_w = (screen.width() - 40.0).clamp(200.0, 440.0);
    let align = if open_above { egui::RectAlign::TOP_START } else { egui::RectAlign::BOTTOM_START };
    egui::Popup::from_toggle_button_response(&r)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(align)
        .width(max_w)
        .show(move |ui| {
            let mut scroll = egui::style::ScrollStyle::solid();
            scroll.foreground_color = true; // 손잡이가 글자색이라 밝은 테마에서도 잘 보임
            scroll.bar_width = 8.0;
            ui.style_mut().spacing.scroll = scroll;
            let bar = ui.spacing().scroll.allocated_width();
            let inner_w = (ui.available_width() - bar).max(80.0);
            let id = ui.id().with("long-info-h");
            let prev: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(0.0);
            let view = if prev <= 0.0 || prev > max_h { max_h } else { prev.min(max_h) };
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("info-mark-max-h"), max_h));
            let o = egui::ScrollArea::vertical()
                .max_height(max_h)
                .min_scrolled_height(view)
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    add(ui);
                    ui.add_space(8.0); // 맨 아래 카드가 둥근 모서리에 잘리지 않게
                });
            const SLACK: f32 = 14.0;
            let next = if o.content_size.y + SLACK > max_h { max_h } else { (o.content_size.y + 8.0).max(40.0) };
            if (next - prev).abs() > 0.5 {
                ui.ctx().data_mut(|d| d.insert_temp(id, next));
                ui.ctx().request_repaint();
            }
        });
    named(r, a11y)
}

/// 지우기처럼 되돌릴 수 없는 단추: 창이 뜬 뒤 1초 동안은 누를 수 없게 한다 (실수로 Enter·클릭이 겹치는 것을 막음).
/// 창을 닫았다 다시 열면 처음부터 다시 센다.
pub fn unlocked(ui: &Ui, key: impl std::hash::Hash + std::fmt::Debug) -> bool {
    const WAIT: f64 = 1.0;
    let id = egui::Id::new(("hz-unlock", key));
    let now = ui.ctx().input(|i| i.time);
    let (first, last): (f64, f64) = ui.ctx().data(|d| d.get_temp(id)).unwrap_or((now, now));
    let first = if now - last > 0.5 { now } else { first };
    ui.ctx().data_mut(|d| d.insert_temp(id, (first, now)));
    let ok = now - first >= WAIT;
    if !ok {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    ok
}

/// `unlocked` 를 적용한 단추 (잠긴 동안 안내 말풍선)
pub fn locked_add(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, button: egui::Button<'_>) -> egui::Response {
    let ok = unlocked(ui, key);
    let r = add_enabled(ui, ok, button);
    if ok { r } else { r.on_disabled_hover_text(hamsooni_zip::t!("실수로 누르지 않도록 잠시 뒤에 누를 수 있어요")) }
}


/// 아랍·히브리 파일 이름은 확장자를 옆 칸에 따로 그려, .txt 가 왼쪽으로 가지 않게 함.
pub fn filename_label(
    ui: &mut Ui,
    name: &str,
    style: impl Fn(&str) -> egui::RichText,
    truncate: bool,
) -> egui::Response {
    let (stem, suff) = hamsooni_zip::browse::filename_parts(name);
    let lab = |s: &str, trunc: bool| {
        let mut l = egui::Label::new(style(s)).selectable(false).sense(egui::Sense::hover());
        if trunc {
            l = l.truncate();
        }
        l
    };
    if suff.is_empty() {
        ui.add(lab(stem, truncate))
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add(lab(stem, truncate));
            ui.add(lab(suff, false));
        })
        .response
    }
}


/// 폭이 모자라면 가운데를 `…` 로 줄인다. 끝쪽(파일·폴더 이름)을 조금 더 남긴다.
pub fn elide_middle(text: &str, max_w: f32, measure: impl Fn(&str) -> f32) -> String {
    if text.is_empty() {
        return String::new();
    }
    if measure(text) <= max_w {
        return text.to_string();
    }
    const ELL: &str = "…";
    let ell_w = measure(ELL);
    if max_w <= 0.0 {
        return String::new();
    }
    if ell_w > max_w {
        return ELL.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut lo = 0usize;
    let mut hi = n;
    let mut best = ELL.to_string();
    while lo <= hi {
        let keep = (lo + hi) / 2;
        let s = if keep == 0 {
            ELL.to_string()
        } else {
            let right = keep.div_ceil(2);
            let left = keep - right;
            let mut s = String::new();
            s.extend(chars[..left].iter().copied());
            s.push_str(ELL);
            s.extend(chars[n - right..].iter().copied());
            s
        };
        if measure(&s) <= max_w {
            best = s;
            if keep == n {
                break;
            }
            lo = keep + 1;
        } else if keep == 0 {
            break;
        } else {
            hi = keep - 1;
        }
    }
    best
}

/// 현재 글꼴로 `elide_middle` 을 잰다.
pub fn elide_middle_ui(ui: &egui::Ui, text: &str, max_w: f32, style: egui::TextStyle) -> String {
    let font = style.resolve(ui.style());
    elide_middle(text, max_w, |s| {
        ui.ctx().fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::WHITE).size().x)
    })
}

/// 뒤에 붙인 안내(조각 개수·영수증)가 시작되는 위치.
fn filename_label_start(text: &str) -> Option<usize> {
    let mut i = 0;
    while let Some(rel) = text[i..].find("  ") {
        let at = i + rel;
        let rest = &text[at + 2..];
        if let Some(c) = rest.chars().next() {
            if c == '(' || c == '（' || c == '📋' {
                return Some(at);
            }
        }
        i = at + 2;
    }
    None
}

/// 파일 이름에서 확장자·조각 번호(`.7z.001` 등)가 시작되는 위치.
fn filename_ext_start(file: &str) -> usize {
    let dots: Vec<usize> = file.match_indices('.').map(|(i, _)| i).collect();
    if dots.is_empty() || dots[0] == 0 && dots.len() == 1 {
        return file.len();
    }
    let last = *dots.last().unwrap();
    let last_part = &file[last + 1..];
    if last_part.is_empty() {
        return file.len();
    }
    let is_vol = last_part.len() == 3 && last_part.chars().all(|c| c.is_ascii_digit());
    if is_vol && dots.len() >= 2 {
        let prev = dots[dots.len() - 2];
        let mid = &file[prev + 1..last];
        if (1..=8).contains(&mid.len()) && mid.chars().all(|c| c.is_ascii_alphanumeric()) {
            return prev;
        }
    }
    if (1..=8).contains(&last_part.len()) && last_part.chars().all(|c| c.is_ascii_alphanumeric()) {
        return last;
    }
    file.len()
}

/// 폭이 모자라면 가운데를 `…` 로 줄이되, 확장자·조각 번호와 뒤에 붙인 안내는 남긴다.
pub fn elide_filename_keep_suffix(text: &str, max_w: f32, measure: impl Fn(&str) -> f32) -> String {
    if text.is_empty() {
        return String::new();
    }
    if measure(text) <= max_w {
        return text.to_string();
    }
    let (file, label) = match filename_label_start(text) {
        Some(i) => (&text[..i], &text[i..]),
        None => (text, ""),
    };
    let ext_at = filename_ext_start(file);
    let head = &file[..ext_at];
    let tail = format!("{}{label}", &file[ext_at..]);
    let tail_w = measure(&tail);
    if tail_w > max_w {
        return elide_middle(text, max_w, &measure);
    }
    let elided_head = if head.is_empty() {
        String::new()
    } else {
        elide_middle(head, max_w - tail_w, &measure)
    };
    let out = format!("{elided_head}{tail}");
    if measure(&out) <= max_w {
        out
    } else {
        elide_middle(text, max_w, &measure)
    }
}

/// 굵은 본문 글꼴로 `elide_filename_keep_suffix` 를 잰다.
pub fn elide_filename_keep_suffix_strong(ui: &egui::Ui, text: &str, max_w: f32) -> String {
    let measure = |s: &str| {
        egui::WidgetText::from(egui::RichText::new(s).strong())
            .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body)
            .size()
            .x
    };
    elide_filename_keep_suffix(text, max_w, measure)
}

#[cfg(test)]
mod elide_tests {
    use super::{elide_filename_keep_suffix, elide_middle};

    fn chars(s: &str) -> f32 {
        s.chars().count() as f32
    }

    #[test]
    fn keeps_text_that_already_fits() {
        assert_eq!(elide_middle("abcdef", 6.0, chars), "abcdef");
        assert_eq!(elide_middle("abcdef", 10.0, chars), "abcdef");
        assert_eq!(elide_middle("", 1.0, chars), "");
    }

    #[test]
    fn puts_ellipsis_in_the_middle_and_keeps_more_of_the_end() {
        assert_eq!(elide_middle("abcdef", 5.0, chars), "ab…ef");
        assert_eq!(elide_middle("abcdef", 4.0, chars), "a…ef");
        assert_eq!(elide_middle("abcdef", 3.0, chars), "a…f");
        assert_eq!(elide_middle("abcdef", 2.0, chars), "…f");
        assert_eq!(elide_middle("abcdef", 1.0, chars), "…");
        assert_eq!(elide_middle("abcdef", 0.0, chars), "");
    }

    #[test]
    fn elides_multibyte_and_path_names() {
        assert_eq!(elide_middle("가나다라마바", 5.0, chars), "가나…마바");
        let long = "C:\\Users\\USER\\Pictures\\아주 긴 이름의 가족 사진 폴더 2026";
        let out = elide_middle(long, 20.0, chars);
        assert!(out.starts_with("C:\\"), "{out}");
        assert!(out.ends_with("2026"), "{out}");
        assert!(out.contains('…'), "{out}");
        assert!(out.chars().count() <= 20, "{out}");
    }

    #[test]
    fn never_exceeds_the_measured_width() {
        let text = "C:\\Users\\USER\\Pictures\\아주 긴 이름의 가족 사진 폴더 2026";
        for w in 0..=text.chars().count() as i32 + 2 {
            let out = elide_middle(text, w as f32, chars);
            let n = chars(&out);
            if w <= 0 {
                assert!(out.is_empty(), "w={w} out={out}");
            } else if (w as f32) < chars("…") {
                assert_eq!(out, "…", "w={w} out={out}");
            } else {
                assert!(n <= w as f32, "w={w} out={out} n={n}");
            }
        }
    }

    #[test]
    fn filename_keep_suffix_leaves_volume_and_part_count() {
        let name = "큰 자료.7z.001  (4 parties)";
        assert_eq!(elide_filename_keep_suffix(name, 80.0, chars), name);
        let out = elide_filename_keep_suffix(name, 22.0, chars);
        assert!(out.contains(".7z.001"), "{out}");
        assert!(out.contains("(4 parties)"), "{out}");
        assert!(out.contains('…'), "{out}");
        assert!(chars(&out) <= 22.0, "{out}");
        let tight = elide_filename_keep_suffix(name, 20.0, chars);
        assert!(tight.contains(".7z.001"), "{tight}");
        assert!(tight.contains("(4 parties)"), "{tight}");
        assert!(chars(&tight) <= 20.0, "{tight}");
    }

    #[test]
    fn filename_keep_suffix_keeps_plain_extension() {
        let out = elide_filename_keep_suffix("vacation-photos.zip", 12.0, chars);
        assert!(out.ends_with(".zip"), "{out}");
        assert!(out.contains('…'), "{out}");
        assert!(chars(&out) <= 12.0, "{out}");
    }

}

#[cfg(test)]
mod info_mark_tests {
    use super::info_mark;
    use eframe::egui;

    fn click(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]
    }

    fn key(k: egui::Key) -> Vec<egui::Event> {
        vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE },
        ]
    }

    fn paint(ctx: &egui::Context, ev: Vec<egui::Event>, focus: bool) -> (egui::Rect, bool, egui::Id) {
        let mut rect = egui::Rect::NOTHING;
        let mut open = false;
        let mut id = egui::Id::NULL;
        let input = egui::RawInput { events: ev, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let r = info_mark(ui, "자세한 설명입니다");
            if focus {
                r.request_focus();
            }
            rect = r.rect;
            id = r.id;
            open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&r));
        });
        out.textures_delta.clear();
        (rect, open, id)
    }

    #[test]
    fn opens_on_click_and_on_enter_or_space() {
        let ctx = egui::Context::default();
        let (rect, open, _) = paint(&ctx, vec![], false);
        assert!(!open);
        let (_, open, _) = paint(&ctx, click(rect.center()), false);
        assert!(open, "클릭으로 열려야 함");
        let (_, open, _) = paint(&ctx, click(rect.center()), false);
        assert!(!open, "다시 누르면 닫혀야 함");

        let (_, _, id) = paint(&ctx, vec![], true);
        assert!(ctx.memory(|m| m.has_focus(id)), "초점이 있어야 함");
        let (_, open, _) = paint(&ctx, key(egui::Key::Enter), true);
        assert!(open, "Enter 로 열려야 함");
        let (_, _open, _) = paint(&ctx, key(egui::Key::Escape), true);
        // Esc 는 팝업을 닫을 수 있음. 닫혔거나 초점이 빠져도, Space 로 다시 연다
        let (_, _, id) = paint(&ctx, vec![], true);
        assert!(ctx.memory(|m| m.has_focus(id)));
        // 이미 열려 있으면 먼저 닫고
        if egui::Popup::is_id_open(&ctx, id.with("popup")) {
            let _ = paint(&ctx, key(egui::Key::Escape), true);
            let _ = paint(&ctx, vec![], true);
        }
        let (_, open, _) = paint(&ctx, key(egui::Key::Space), true);
        assert!(open, "Space 로 열려야 함");
    }

    #[test]
    fn long_popup_stays_on_small_screen() {
        use super::info_mark_long;
        let ctx = egui::Context::default();
        let long = "이것은 긴 설명입니다.\n".repeat(30);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(910.0, 512.0));
        let mut popup = egui::Rect::NOTHING;
        for i in 0..4 {
            let input = egui::RawInput { screen_rect: Some(screen), events: vec![], ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.allocate_space(egui::vec2(20.0, 380.0));
                let r = info_mark_long(ui, &long, "t");
                let id = egui::Popup::default_response_id(&r);
                if i == 0 {
                    egui::Popup::open_id(ui.ctx(), id);
                }
                if let Some(resp) = ui.ctx().read_response(id) {
                    popup = resp.rect;
                }
            });
            out.textures_delta.clear();
        }
        assert!(popup.width() > 10.0 && popup.height() > 10.0, "팝업이 보여야 함 {popup:?}");
        let inner = popup.shrink(1.0);
        assert!(screen.contains_rect(inner), "화면 밖으로 잘림 {popup:?} screen={screen:?}");
        assert!(popup.height() <= 400.0, "너무 김 {}", popup.height());
    }
}


#[cfg(test)]
mod pw_eye_probe {
    use std::cell::RefCell;
    #[derive(Clone)]
    #[allow(dead_code)]
    pub struct Eye {
        pub hint: String,
        pub rect: eframe::egui::Rect,
        pub id: eframe::egui::Id,
        pub shown: bool,
        pub te_rect: eframe::egui::Rect,
        pub te_id: eframe::egui::Id,
    }
    thread_local! {
        pub static EYES: RefCell<Vec<Eye>> = const { RefCell::new(Vec::new()) };
    }
    pub fn clear() {
        EYES.with(|e| e.borrow_mut().clear());
    }
    pub fn push(hint: &str, rect: eframe::egui::Rect, id: eframe::egui::Id, shown: bool, te_rect: eframe::egui::Rect, te_id: eframe::egui::Id) {
        EYES.with(|e| e.borrow_mut().push(Eye { hint: hint.to_string(), rect, id, shown, te_rect, te_id }));
    }
    pub fn get() -> Vec<Eye> {
        EYES.with(|e| e.borrow().clone())
    }
}

#[cfg(test)]
mod pw_field_tests {
    use super::*;
    use eframe::egui;

    fn raw(ev: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput { events: ev, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(520.0, 260.0))), ..Default::default() }
    }

    fn paint(ctx: &egui::Context, ev: Vec<egui::Event>, focus: Option<egui::Id>, a: &mut String, b: &mut String) -> Vec<pw_eye_probe::Eye> {
        pw_eye_probe::clear();
        let mut out = ctx.run_ui(raw(ev), |ui| {
            pw_field(ui, a, "암호", 240.0);
            pw_field(ui, b, "한 번 더", 240.0);
        });
        out.textures_delta.clear();
        if let Some(id) = focus {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        pw_eye_probe::get()
    }

    fn hold(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        ]
    }

    fn release(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]
    }

    fn click(pos: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]
    }

    #[test]
    fn eyes_are_independent_keyboard_paste_and_reset_on_close() {
        // 화면 언어는 프로세스 전체 값이라, 언어를 바꾸는 다른 시험과 겹치지 않게
        let _g = crate::app::state_tests::env_lock();
        hamsooni_zip::i18n::set_lang("ko");
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut a = "secret".to_string();
        let mut b = "secre".to_string();
        let eyes = paint(&ctx, vec![], None, &mut a, &mut b);
        assert_eq!(eyes.len(), 2, "위·아래 눈이 있어야 함");
        assert!(eyes.iter().all(|e| !e.shown), "처음에는 둘 다 숨김");

        // 위 눈만 누름 → 위만 보임, 아래는 숨김
        let top = eyes[0].rect.center();
        let _ = paint(&ctx, hold(top), None, &mut a, &mut b);
        let eyes = paint(&ctx, hold(top), None, &mut a, &mut b);
        assert!(eyes[0].shown, "위 칸이 보여야 함");
        assert!(!eyes[1].shown, "아래 칸은 그대로 숨김");

        // 화면 읽기 이름에 힌트가 들어가 서로 구분된다
        let mut names = vec![];
        let mut out = ctx.run_ui(raw(hold(top)), |ui| {
            pw_field(ui, &mut a, "암호", 240.0);
            pw_field(ui, &mut b, "한 번 더", 240.0);
        });
        if let Some(u) = out.platform_output.accesskit_update.take() {
            for (_, n) in &u.nodes {
                names.extend(n.label().map(str::to_string));
            }
        }
        out.textures_delta.clear();
        assert!(names.iter().any(|n| n.contains("암호") && n.contains("누르고 있는 동안")), "위 이름: {names:?}");
        assert!(names.iter().any(|n| n.contains("한 번 더") && n.contains("누르고 있는 동안")), "아래 이름: {names:?}");

        // 글 칸에 초점을 두고 눈을 누른 채 붙여넣기 (이전 누름을 먼저 놓는다)
        a.clear();
        let te = eyes[0].te_rect.center();
        let te_id = eyes[0].te_id;
        let _ = paint(&ctx, release(top), None, &mut a, &mut b);
        let _ = paint(&ctx, vec![egui::Event::PointerGone], None, &mut a, &mut b);
        let eyes = paint(&ctx, click(te), None, &mut a, &mut b);
        if !ctx.memory(|m| m.has_focus(eyes[0].te_id)) {
            let eyes = paint(&ctx, vec![], Some(te_id), &mut a, &mut b);
            let _ = paint(&ctx, vec![], None, &mut a, &mut b);
            assert!(ctx.memory(|m| m.has_focus(eyes[0].te_id) || ctx.memory(|m| m.has_focus(te_id))), "글 칸 초점 te={:?} now={:?}", te_id, ctx.memory(|m| m.focused()));
        }
        let top = eyes[0].rect.center();
        let _ = paint(&ctx, hold(top), None, &mut a, &mut b);
        let eyes = paint(&ctx, hold(top), None, &mut a, &mut b);
        assert!(eyes[0].shown, "붙여넣기 전에 보여야 함");
        assert!(ctx.memory(|m| m.has_focus(eyes[0].te_id)), "눈을 눌러도 글 칸 초점 유지");
        let mut ev = hold(top);
        ev.push(egui::Event::Paste("붙여넣은값".into()));
        let _ = paint(&ctx, ev, None, &mut a, &mut b);
        assert_eq!(a, "붙여넣은값", "보이는 상태에서 붙여넣기");

        // 놓으면 다시 숨김 (한 프레임은 누름 잔상이 남을 수 있음)
        let _ = paint(&ctx, release(top), None, &mut a, &mut b);
        let eyes = paint(&ctx, vec![egui::Event::PointerGone], None, &mut a, &mut b);
        assert!(eyes.iter().all(|e| !e.shown), "놓으면 숨김");

        // 키보드: 아래 눈에 초점, Space 를 누르고 있으면 아래만 보임
        let eyes = paint(&ctx, vec![], Some(eyes[1].id), &mut a, &mut b);
        assert!(ctx.memory(|m| m.has_focus(eyes[1].id)));
        let ev = vec![egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }];
        let _ = paint(&ctx, ev.clone(), Some(eyes[1].id), &mut a, &mut b);
        let eyes = paint(&ctx, ev, Some(eyes[1].id), &mut a, &mut b);
        assert!(!eyes[0].shown && eyes[1].shown, "Space 를 누르는 동안 아래만 보임");

        // 창을 닫은 것처럼 여러 프레임을 건너뛰면 숨김으로 돌아감
        for _ in 0..5 {
            let mut out = ctx.run_ui(raw(vec![]), |_ui| {});
            out.textures_delta.clear();
        }
        let eyes = paint(&ctx, vec![], None, &mut a, &mut b);
        assert!(eyes.iter().all(|e| !e.shown), "창을 닫으면 숨김");
        assert_ne!(a, b, "불일치 값은 그대로");
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, add: &mut dyn FnMut(&mut Ui)) {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        ctx.run_ui(raw, |ui| add(ui)).textures_delta.clear();
    }

    /// 한글 IME: 조합 중 글자는 확정될 때 한 번만 들어가고, 조합 뒤 Enter 로 글자가 겹치지 않음
    #[test]
    fn korean_ime_commit_goes_in_once() {
        use egui::{Event, ImeEvent};
        let pre = |t: &str| Event::Ime(ImeEvent::Preedit { text: t.into(), active_range_chars: None });
        let ctx = egui::Context::default();
        let mut s = String::new();
        let id = egui::Id::new("ime-field");
        let mut add = |ui: &mut Ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut s).id(id));
            r.request_focus();
        };
        frame(&ctx, vec![], &mut add);
        for e in [
            pre("ㅎ"),
            pre("하"),
            pre("햄"),
            Event::Ime(ImeEvent::Commit("햄".into())),
            pre("ㅅ"),
            pre("순"),
            Event::Ime(ImeEvent::Commit("순".into())),
            Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
        ] {
            frame(&ctx, vec![e], &mut add);
        }
        assert_eq!(s, "햄순");
    }

    /// 줄바꿈 줄에서 남은 폭이 모자라면 다음 줄로
    #[test]
    fn wrap_for_moves_to_next_row_when_room_is_short() {
        let ctx = egui::Context::default();
        let mut seen = None;
        frame(&ctx, vec![], &mut |ui: &mut Ui| {
            ui.allocate_ui(vec2(200.0, 100.0), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(200.0);
                    ui.allocate_exact_size(vec2(150.0, 20.0), egui::Sense::hover());
                    let top = ui.cursor().top();
                    let room = row_room(ui);
                    wrap_for(ui, 100.0);
                    let after = ui.cursor();
                    let (r, _) = ui.allocate_exact_size(vec2(100.0, 20.0), egui::Sense::hover());
                    seen = Some((room, top, after.top(), r, ui.min_rect()));
                });
            });
        });
        let (room, top, after_top, r, all) = seen.unwrap();
        assert!(room < 100.0, "남은 폭 {room}");
        assert!(after_top > top, "다음 줄로 가야 해요");
        assert!(r.right() <= all.left() + 200.5, "{r:?} {all:?}");
    }
}


#[cfg(test)]
mod button_convention_tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const DISMISS_KEYS: &[&str] = &["취소", "그만두기", "넣기 그만두기", "닫기"];

    fn src_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    fn rust_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }

    fn dismiss_labels() -> Vec<String> {
        let mut out: Vec<String> = DISMISS_KEYS.iter().map(|s| (*s).to_string()).collect();
        let lang = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("lang");
        let keys: Vec<String> = fs::read_to_string(lang.join("_keys.txt")).unwrap().lines().map(|l| l.to_string()).collect();
        let idx: Vec<usize> = keys.iter().enumerate().filter(|(_, l)| DISMISS_KEYS.contains(&l.as_str())).map(|(i, _)| i).collect();
        for e in fs::read_dir(&lang).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy();
            if p.extension().and_then(|s| s.to_str()) != Some("txt") || name.starts_with('_') {
                continue;
            }
            let lines: Vec<String> = fs::read_to_string(&p).unwrap().lines().map(|l| l.to_string()).collect();
            for i in &idx {
                if let Some(l) = lines.get(*i) {
                    if l != "-" && !l.is_empty() {
                        out.push(l.clone());
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// 분홍 주 단추에 취소·닫기·그만두기를 쓰지 않음
    #[test]
    fn primary_button_is_never_a_dismiss_label() {
        let labels = dismiss_labels();
        assert!(labels.iter().any(|s| s == "취소"));
        assert!(labels.iter().any(|s| s == "Cancel" || s == "Cancelar" || s == "Abbrechen"));
        let mut files = vec![];
        rust_files(&src_root(), &mut files);
        let mut bad = vec![];
        for p in &files {
            let s = fs::read_to_string(p).unwrap();
            // 이 시험 모듈은 건너뜀 (설명에 같은 말이 들어 있음)
            let rel = p.strip_prefix(src_root()).unwrap();
            if rel == std::path::Path::new("widgets.rs") {
                if let Some(i) = s.find("mod button_convention_tests") {
                    scan_primary(&s[..i], rel, &labels, &mut bad);
                    continue;
                }
            }
            scan_primary(&s, rel, &labels, &mut bad);
        }
        assert!(bad.is_empty(), "분홍 단추에 취소·닫기·그만두기가 있어요:\n{}", bad.join("\n"));
    }

    fn scan_primary(src: &str, rel: &std::path::Path, labels: &[String], bad: &mut Vec<String>) {
        let mut from = 0;
        while let Some(at) = src[from..].find("primary_button(") {
            let start = from + at;
            let rest = &src[start + "primary_button(".len()..];
            // t!("...") 또는 format / 변수
            if let Some(q) = extract_t_literal(rest) {
                if labels.iter().any(|l| l == &q) {
                    let line = src[..start].bytes().filter(|&b| b == b'\n').count() + 1;
                    bad.push(format!("{}:{} primary_button(t!(\"{q}\"))", rel.display(), line));
                }
            }
            from = start + 1;
        }
    }

    fn extract_t_literal(rest: &str) -> Option<String> {
        let rest = rest.trim_start();
        let rest = rest.strip_prefix("t!")?;
        let rest = rest.trim_start().strip_prefix('(')?.trim_start();
        let quote = rest.chars().next()?;
        if quote != '"' {
            return None;
        }
        let mut out = String::new();
        let mut it = rest[1..].chars();
        loop {
            let c = it.next()?;
            if c == '"' {
                return Some(out);
            }
            if c == '\\' {
                out.push(it.next()?);
            } else {
                out.push(c);
            }
        }
    }

    /// 같은 가로 줄에서 취소는 실행(분홍·빨강) 뒤에 옴
    #[test]
    fn dismiss_comes_after_action_in_the_same_row() {
        let mut files = vec![];
        rust_files(&src_root(), &mut files);
        let mut bad = vec![];
        for p in &files {
            let s = fs::read_to_string(p).unwrap();
            let rel = p.strip_prefix(src_root()).unwrap();
            let body = if rel == std::path::Path::new("widgets.rs") {
                s.split("mod button_convention_tests").next().unwrap_or(&s)
            } else {
                &s
            };
            for (idx, block) in horizontal_blocks(body) {
                if has_action_button(&block) && has_dismiss_button(&block) && dismiss_before_action(&block) {
                    let line = body[..idx].bytes().filter(|&b| b == b'\n').count() + 1;
                    bad.push(format!("{}:{} 취소가 실행 단추보다 앞에 있어요", rel.display(), line));
                }
            }
        }
        assert!(bad.is_empty(), "단추 순서가 약속도를 어겼어요 (왼쪽 실행, 오른쪽 취소):\n{}", bad.join("\n"));
    }

    fn horizontal_blocks(src: &str) -> Vec<(usize, String)> {
        let mut out = vec![];
        let mut from = 0;
        while let Some(at) = src[from..].find("horizontal") {
            let start = from + at;
            // horizontal 또는 horizontal_wrapped
            let after = &src[start..];
            if !(after.starts_with("horizontal_wrapped") || after.starts_with("horizontal(") || after.starts_with("horizontal(|")) {
                from = start + 1;
                continue;
            }
            if let Some(open) = after.find('{') {
                if let Some(end) = matching_brace(&after[open..]) {
                    out.push((start, after[open..open + end + 1].to_string()));
                    from = start + open + end + 1;
                    continue;
                }
            }
            from = start + 1;
        }
        out
    }

    fn matching_brace(s: &str) -> Option<usize> {
        let chars: Vec<char> = s.chars().collect();
        if chars.first() != Some(&'{') {
            return None;
        }
        let mut depth = 0;
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '"' => {
                    i += 1;
                    while i < chars.len() {
                        if chars[i] == '\\' {
                            i += 2;
                            continue;
                        }
                        if chars[i] == '"' {
                            break;
                        }
                        i += 1;
                    }
                }
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(s.char_indices().map(|(b, _)| b).nth(i).unwrap_or(i));
                    }
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    fn has_action_button(block: &str) -> bool {
        block.contains("primary_button(") || block.contains("danger_button(") || block.contains("fill(p.danger)") || block.contains("fill(p.accent)")
    }

    fn has_dismiss_button(block: &str) -> bool {
        let keys = ["취소", "그만두기", "넣기 그만두기", "닫기"];
        keys.iter().any(|k| {
            block.contains(&format!("t!(\"{k}\")")) || block.contains(&format!("cancel_button(t!(\"{k}\"))"))
        })
    }

    fn dismiss_before_action(block: &str) -> bool {
        let act = first_pos(block, &["primary_button(", "danger_button(", "fill(p.danger)", "fill(p.accent)"]);
        let dis = first_dismiss_pos(block);
        matches!((dis, act), (Some(d), Some(a)) if d < a)
    }

    fn first_pos(s: &str, pats: &[&str]) -> Option<usize> {
        pats.iter().filter_map(|p| s.find(p)).min()
    }

    fn first_dismiss_pos(s: &str) -> Option<usize> {
        let keys = ["취소", "그만두기", "넣기 그만두기", "닫기"];
        keys.iter().filter_map(|k| {
            let a = s.find(&format!("t!(\"{k}\")"));
            let b = s.find(&format!("cancel_button(t!(\"{k}\"))"));
            match (a, b) {
                (Some(x), Some(y)) => Some(x.min(y)),
                (Some(x), None) => Some(x),
                (None, Some(y)) => Some(y),
                _ => None,
            }
        }).min()
    }

    struct RowLayout {
        main: Rect,
        cancel: Rect,
        row_right: f32,
        wrapped: bool,
        gap: f32,
    }

    fn measure_row(width: f32, ppp: f32, main: MainBtn<'_>, extras: &[(&str, bool)], cancel: &str) -> RowLayout {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width.max(320.0) + 80.0, 400.0))),
            ..Default::default()
        };
        let run = |ctx: &egui::Context, raw: egui::RawInput, slot: &mut Option<RowLayout>| {
            ctx.run_ui(raw, |ui| {
                let inner_w = width;
                ui.allocate_ui_with_layout(vec2(inner_w, 200.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(inner_w);
                    let start = ui.cursor().min;
                    let row_right = start.x + ui.available_width();
                    let _ = dialog_actions(ui, main, extras, Some(cancel));
                        let min_gap = action_cancel_min_gap(ui);
                        let hot = ui.ctx().interactive_rects_last_pass();
                        let mut btns: Vec<Rect> = hot
                            .iter()
                            .filter(|r| r.min.x >= start.x - 2.0 && r.max.x <= row_right + 8.0 && r.max.y >= start.y - 2.0)
                            .copied()
                            .collect();
                        btns.sort_by(|a, b| a.min.y.total_cmp(&b.min.y).then(a.min.x.total_cmp(&b.min.x)));
                        if btns.len() >= 2 {
                            let main_r = btns[0];
                            let cancel_r = *btns.iter().max_by(|a, b| a.max.x.total_cmp(&b.max.x)).unwrap();
                            let same_row = (main_r.min.y - cancel_r.min.y).abs() < 8.0;
                            let gap = if same_row { cancel_r.min.x - main_r.max.x } else { min_gap };
                            *slot = Some(RowLayout { main: main_r, cancel: cancel_r, row_right, wrapped: !same_row, gap });
                        }
                });
            }).textures_delta.clear();
        };
        let mut slot = None;
        run(&ctx, raw.clone(), &mut slot);
        run(&ctx, raw, &mut slot);
        slot.expect("단추 자리를 읽지 못했어요")
    }

    fn assert_separated(scene: &str, row: &RowLayout, min_gap: f32) {
        assert!(
            row.cancel.max.x + 0.5 >= row.main.max.x,
            "{scene}: 취소가 실행보다 오른쪽에 있어야 해요 (main {} cancel {})",
            row.main.max.x,
            row.cancel.max.x
        );
        if row.wrapped {
            assert!(
                row.cancel.min.y + 0.5 >= row.main.max.y,
                "{scene}: 좁으면 취소는 다음 줄에 있어야 해요"
            );
        } else {
            assert!(
                row.gap + 0.5 >= min_gap,
                "{scene}: 간격 {} 이(가) 최소 {min_gap} 보다 작아요",
                row.gap
            );
        }
        let inset = row.row_right - row.cancel.max.x;
        assert!(
            (-2.0..=8.0).contains(&inset),
            "{scene}: 취소가 오른쪽 끝에 있어야 해요 (row_right {} cancel.right {} inset {inset})",
            row.row_right,
            row.cancel.max.x
        );
    }

    /// 도우미가 취소를 실행 단추 오른쪽에 놓는지
    #[test]
    fn disabled_button_style_uses_readable_disabled_text() {
        use crate::theme::{self, Palette};
        use hamsooni_zip::settings::ThemeColor;
        for t in ThemeColor::ALL {
            for dark in [false, true] {
                theme::set_color(t);
                let ctx = egui::Context::default();
                theme::apply(&ctx, dark);
                let expect = Palette::of(dark).disabled_text();
                let mut seen = None;
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    style_disabled(ui, |ui| {
                        seen = ui.visuals().override_text_color;
                    });
                });
                out.textures_delta.clear();
                assert_eq!(seen, Some(expect), "{t:?}/{}", if dark { "dark" } else { "light" });
                assert!(crate::theme::contrast(expect, Palette::of(dark).button) >= 4.5);
                assert!(crate::theme::contrast(expect, Palette::of(dark).card) >= 4.5);
            }
        }
    }

    #[test]
    fn dialog_actions_puts_cancel_to_the_right_of_the_main_button() {
        let row = measure_row(800.0, 1.0, MainBtn::Primary("확인"), &[], "취소");
        assert!(!row.wrapped, "넓은 줄에서는 한 줄이어야 해요");
        assert_separated("wide-primary", &row, 24.0);
    }

    /// 모든 흔한 장면: 넓은/좁은 창, 배율, 긴 번역, 선택 단추, 위험 단추. 취소는 오른쪽 끝, 간격은 최소값 이상.
    #[test]
    fn dialog_actions_separates_cancel_in_all_scenes() {
        let cases: &[(&str, f32, f32, MainBtn<'_>, &[(&str, bool)], &str)] = &[
            ("splitask", 520.0, 1.0, MainBtn::Primary("계속"), &[], "취소"),
            ("splitask-de-small", 520.0, 1.5, MainBtn::Primary("Weiter"), &[], "Abbrechen"),
            ("delete", 420.0, 1.0, MainBtn::Danger("지우기"), &[], "취소"),
            ("delete-de", 420.0, 1.5, MainBtn::Danger("Löschen"), &[], "Abbrechen"),
            ("saveproblem", 600.0, 1.0, MainBtn::Primary("다시 확인"), &[("같은 자리에 다시 만들기", true), ("다른 폴더 고르기…", true), ("이번만 원본과 같은 폴더에", true)], "취소"),
            ("saveproblem-de-narrow", 360.0, 1.5, MainBtn::Primary("Erneut prüfen"), &[("Am selben Ort erneut anlegen", true), ("Anderen Ordner wählen…", true)], "Abbrechen"),
            ("compress", 520.0, 1.0, MainBtn::Primary("압축 시작 (저장 위치 고르기)"), &[], "취소"),
            ("compress-de", 520.0, 1.5, MainBtn::Primary("Komprimierung starten (Speicherort wählen)"), &[], "Abbrechen"),
            ("lockcreate", 520.0, 1.0, MainBtn::Primary("잠그기"), &[], "취소"),
            ("remove", 520.0, 1.0, MainBtn::Danger("완전 제거"), &[], "취소"),
            ("tight-280", 280.0, 1.0, MainBtn::Primary("계속하기"), &[], "취소"),
            ("tiny-6inch", 280.0, 2.0, MainBtn::Primary("Weiter mit diesem Vorgang"), &[], "Abbrechen"),
        ];
        for (name, w, ppp, main, extras, cancel) in cases {
            let row = measure_row(*w, *ppp, *main, extras, cancel);
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(*ppp);
            let min_gap = {
                let mut g = 24.0;
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))),
                    ..Default::default()
                };
                ctx.run_ui(raw, |ui| {
                    g = action_cancel_min_gap(ui);
                }).textures_delta.clear();
                g
            };
            assert_separated(name, &row, min_gap);
        }
    }

    /// 실행+취소가 있는 대화상자 줄은 `dialog_actions` 를 쓴다 (취소가 오른쪽 끝에 떨어지게).
    #[test]
    fn action_and_cancel_rows_use_the_shared_helper() {
        let mut files = vec![];
        rust_files(&src_root(), &mut files);
        let mut bad = vec![];
        let keys = ["취소", "그만두기", "넣기 그만두기", "닫기", "그대로 두기"];
        for p in &files {
            let rel = p.strip_prefix(src_root()).unwrap();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "widgets.rs" {
                continue;
            }
            let src = fs::read_to_string(p).unwrap();
            let lines: Vec<&str> = src.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let t = line.trim();
                if t.starts_with("//") || t.starts_with("///") {
                    continue;
                }
                let hits_key = keys.iter().any(|k| {
                    line.contains(&format!("t!(\"{k}\")")) || line.contains(&format!("cancel_button(t!(\"{k}\"))"))
                });
                if !hits_key {
                    continue;
                }
                let is_btn = line.contains("ui.button(")
                    || line.contains("small_button(")
                    || line.contains("cancel_button(")
                    || line.contains("primary_button(")
                    || line.contains("danger_button(");
                if !is_btn {
                    continue;
                }
                // 창 제목의 × 닫기는 대화상자 단추 줄이 아님
                if line.contains(r#"small_button("×")"#) {
                    continue;
                }
                let win = lines[i.saturating_sub(24)..=(i + 8).min(lines.len() - 1)].join("\n");
                if win.contains("dialog_actions") {
                    continue;
                }
                // 진행 막대 옆 작업 취소, 비교·정리 결과 창의 여러 도구 줄
                if name == "chrome.rs" && win.contains("job.ctl.cancel()") {
                    continue;
                }
                if name == "compare_ui.rs" && win.contains("결과 저장") {
                    continue;
                }
                // 정리 창 아래 도구 줄
                if name == "tidy.rs" && (win.contains("고른 것 휴지통으로") || win.contains("다시 찾기")) {
                    continue;
                }
                bad.push(format!("{}:{} 실행+취소 줄이 dialog_actions 를 쓰지 않아요", rel.display(), i + 1));
            }
        }
        assert!(bad.is_empty(), "대화상자 단추 줄은 dialog_actions 로 취소를 오른쪽 끝에 두어야 해요:\n{}", bad.join("\n"));
    }
}



#[cfg(test)]
mod section_convention_tests {
    use super::*;
    use std::fs;

    /// 구역 구분선 사이 세로 간격이 최소값 이상
    #[test]
    fn section_break_keeps_a_minimum_vertical_gap() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(480.0, 400.0))),
            ..Default::default()
        };
        let mut gap = None;
        let mut min_need = 10.0;
        let run = |ctx: &egui::Context, raw: egui::RawInput, gap: &mut Option<f32>, min_need: &mut f32| {
            ctx.run_ui(raw, |ui| {
                ui.set_width(400.0);
                *min_need = section_min_gap(ui);
                let _ = ui.button("A");
                let y0 = ui.cursor().min.y;
                section_break(ui, false);
                let y1 = ui.cursor().min.y;
                let _ = ui.button("B");
                *gap = Some(y1 - y0);
            })
            .textures_delta
            .clear();
        };
        run(&ctx, raw.clone(), &mut gap, &mut min_need);
        run(&ctx, raw, &mut gap, &mut min_need);
        let g = gap.expect("구역 간격을 읽지 못했어요");
        assert!(
            g + 0.5 >= min_need,
            "구역 간격 {g} 이(가) 최소 {min_need} 보다 작아요"
        );
    }

    /// 예약 폼은 이름·원본·저장 위치·형식·반복·나머지를 구분선으로 나눔
    #[test]
    fn schedule_form_uses_section_breaks() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/app/schedule_ui.rs");
        let src = fs::read_to_string(&p).unwrap();
        let start = src.find("fn form(").expect("form");
        let rest = &src[start..];
        let end = rest[1..].find("\nfn ").map(|i| i + 1).unwrap_or(rest.len());
        let form = &rest[..end];
        let n = form.matches("dialog_section(").count() + form.matches("section_break(").count();
        assert!(
            n >= 5,
            "예약 폼에 구역 구분(dialog_section/section_break)이 5곳 이상 있어야 해요 (지금 {n}곳)"
        );
        for key in ["이름·켜짐", "원본 폴더", "저장 위치", "형식", "반복·요일·시각"] {
            assert!(
                form.contains(&format!("t!(\"{key}\")")),
                "예약 폼에 구역 제목 「{key}」가 있어야 해요"
            );
        }
    }

    /// 설정 등 구역 제목은 공통 구분선 도우미를 씀
    #[test]
    fn section_head_uses_the_shared_break() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/app.rs");
        let src = fs::read_to_string(&p).unwrap();
        let start = src.find("fn section_head(").expect("section_head");
        let body = &src[start..start + 500];
        assert!(
            body.contains("section_break("),
            "section_head 가 widgets::section_break 를 써야 해요"
        );
        assert!(
            !body.contains("section_break(ui, false)"),
            "첫 구역 제목은 위 구분선을 그리면 안 돼요"
        );
    }

    /// 칸 맨 위 첫 구역은 구분선 없이, 다음 구역만 위에 구분선을 둠
    #[test]
    fn first_section_skips_the_top_break_next_section_keeps_it() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(480.0, 400.0))),
            ..Default::default()
        };
        let mut first_h = None;
        let mut second_h = None;
        let run = |ctx: &egui::Context, raw: egui::RawInput, first_h: &mut Option<f32>, second_h: &mut Option<f32>| {
            ctx.run_ui(raw, |ui| {
                ui.set_width(400.0);
                let y0 = ui.cursor().min.y;
                section_break(ui, ui.cursor().min.y <= ui.max_rect().min.y + 1.0);
                ui.label("테마");
                let y1 = ui.cursor().min.y;
                section_break(ui, ui.cursor().min.y <= ui.max_rect().min.y + 1.0);
                ui.label("글자 크기");
                let y2 = ui.cursor().min.y;
                *first_h = Some(y1 - y0);
                *second_h = Some(y2 - y1);
            })
            .textures_delta
            .clear();
        };
        run(&ctx, raw.clone(), &mut first_h, &mut second_h);
        run(&ctx, raw, &mut first_h, &mut second_h);
        let a = first_h.expect("첫 구역 높이");
        let b = second_h.expect("둘째 구역 높이");
        assert!(
            b > a + 8.0,
            "첫 구역 위에는 구분선이 없어야 하고, 다음 구역만 더 높아야 해요 (첫 {a:.1}, 다음 {b:.1})"
        );
    }

    /// 빈 구역을 사이에 두고 구분선을 두 번 그리면 한 줄만 남음
    #[test]
    fn empty_section_does_not_draw_a_second_separator() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(480.0, 400.0))),
            ..Default::default()
        };
        let mut first = None;
        let mut second = None;
        let run = |ctx: &egui::Context, raw: egui::RawInput, first: &mut Option<f32>, second: &mut Option<f32>| {
            ctx.run_ui(raw, |ui| {
                ui.set_width(400.0);
                let y0 = ui.cursor().min.y;
                section_break(ui, false);
                let y1 = ui.cursor().min.y;
                section_break(ui, false);
                dialog_section(ui, Color32::WHITE, None, false);
                hsep(ui);
                let y2 = ui.cursor().min.y;
                *first = Some(y1 - y0);
                *second = Some(y2 - y1);
            })
            .textures_delta
            .clear();
        };
        run(&ctx, raw.clone(), &mut first, &mut second);
        run(&ctx, raw, &mut first, &mut second);
        let a = first.expect("첫 구분선");
        let b = second.expect("빈 구역 다음");
        assert!(a > 8.0, "첫 구분선은 그려져야 해요 (높이 {a:.1})");
        assert!(b < 4.0, "빈 구역 뒤에는 구분선이 한 줄 더 생기면 안 돼요 (추가 높이 {b:.1})");
    }
}

#[cfg(test)]
mod wording_convention_tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    fn src_files() -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(dir) = stack.pop() {
            for e in fs::read_dir(&dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                    // 이 검사 모듈과 시험 전용 파일은 건너뜀
                    let name = p.file_name().and_then(|x| x.to_str()).unwrap_or("");
                    if name.ends_with("_tests.rs") {
                        continue;
                    }
                    out.push(p);
                }
            }
        }
        out
    }

    fn without_test_mods(s: &str, path: &Path) -> String {
        if path.file_name().and_then(|x| x.to_str()) == Some("widgets.rs") {
            if let Some(i) = s.find("#[cfg(test)]\nmod button_convention_tests") {
                return s[..i].to_string();
            }
        }
        if let Some(i) = s.find("#[cfg(test)]") {
            // 시험 모듈 본문만 자름
            if s[i..].contains("mod ") {
                return s[..i].to_string();
            }
        }
        s.to_string()
    }

    fn t_lits(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        let bytes = src.as_bytes();
        let mut i = 0;
        while i + 3 < bytes.len() {
            if !src.is_char_boundary(i) {
                i += 1;
                continue;
            }
            let start = if src[i..].starts_with("t!(\"") || src[i..].starts_with("tr(\"") {
                i + 4
            } else {
                i += 1;
                continue;
            };
            let mut j = start;
            let b = src.as_bytes();
            while j < b.len() {
                if b[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if b[j] == b'"' {
                    out.push(src[start..j].to_string());
                    i = j + 1;
                    break;
                }
                j += 1;
            }
            if j >= b.len() {
                break;
            }
        }
        out
    }

    #[test]
    fn dest_term_is_save_location() {
        let banned = [
            "지정 폴더",
            "저장할 곳",
            "저장할 폴더",
            "저장 폴더",
        ];
        let mut bad = Vec::new();
        for p in src_files() {
            let raw = fs::read_to_string(&p).unwrap();
            let src = without_test_mods(&raw, &p);
            for k in t_lits(&src) {
                if banned.iter().any(|b| k.contains(b)) {
                    bad.push(format!("{}: t!({k:?})", p.display()));
                }
            }
        }
        assert!(bad.is_empty(), "저장 폴더는 「저장 위치」로 통일해야 해요:\n{}", bad.join("\n"));
    }

    #[test]
    fn schedule_form_uses_save_location_term() {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/app/schedule_ui.rs");
        let s = fs::read_to_string(&p).unwrap();
        assert!(s.contains("t!(\"저장 위치\")"), "예약 폼 목록 제목은 「저장 위치」여야 해요");
        assert!(s.contains("t!(\"저장 위치 추가\")"), "예약 폼 추가 단추는 「저장 위치 추가」여야 해요");
        assert!(!s.contains("저장할 폴더"), "예약 폼에 「저장할 폴더」가 남아 있어요");
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/schedule.rs");
        let s = fs::read_to_string(&p).unwrap();
        let src = without_test_mods(&s, &p);
        assert!(!src.contains("저장할 폴더"), "예약 검사 말에 「저장할 폴더」가 남아 있어요");
    }

    #[test]
    fn settings_lock_uses_password_word() {
        let mut bad = Vec::new();
        for p in src_files() {
            let raw = fs::read_to_string(&p).unwrap();
            let src = without_test_mods(&raw, &p);
            for k in t_lits(&src) {
                if k.contains("비밀번호") {
                    bad.push(format!("{}: t!({k:?})", p.display()));
                }
            }
        }
        assert!(bad.is_empty(), "같은 개념은 「암호」로 통일해야 해요:\n{}", bad.join("\n"));
    }

    #[test]
    fn drop_action_labels_are_unified() {
        let banned = [
            "다시 압축하기",
            "묶어서 압축",
            "압축 파일 {a0}개 풀기",
            "모두 새 압축 파일로 묶기",
        ];
        let mut bad = Vec::new();
        for p in src_files() {
            let name = p.file_name().and_then(|x| x.to_str()).unwrap_or("");
            if name != "tools.rs" && name != "easy.rs" {
                continue;
            }
            let raw = fs::read_to_string(&p).unwrap();
            let src = without_test_mods(&raw, &p);
            for k in t_lits(&src) {
                if banned.iter().any(|b| k == *b) {
                    bad.push(format!("{}: t!({k:?})", p.display()));
                }
            }
        }
        assert!(bad.is_empty(), "끌어다 놓기 단추는 「풀기」/「모두 풀기」와 「새 압축 파일로 만들기」만 써야 해요:\n{}", bad.join("\n"));
    }

    #[test]
    fn stop_label_is_only_for_in_progress_work() {
        let mut hits = Vec::new();
        for p in src_files() {
            let raw = fs::read_to_string(&p).unwrap();
            let src = without_test_mods(&raw, &p);
            for k in t_lits(&src) {
                if k == "그만두기" {
                    hits.push(p.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        hits.sort();
        hits.dedup();
        assert_eq!(
            hits,
            ["merge.rs".to_string(), "safety.rs".to_string()],
            "「그만두기」는 진행 중인 일을 멈출 때만 씁니다: {hits:?}"
        );
    }
}

#[cfg(test)]
mod emph_tests {
    use super::*;
    use hamsooni_zip::i18n::{split_emph, strip_emph};

    fn walk_shapes(s: &egui::Shape, n_text: &mut usize, n_mesh: &mut usize, texts: &mut Vec<String>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk_shapes(x, n_text, n_mesh, texts)),
            egui::Shape::Text(t) => {
                *n_text += 1;
                texts.push(t.galley.text().replace(['\n', '\t'], " "));
            }
            egui::Shape::Mesh(_) => *n_mesh += 1,
            _ => {}
        }
    }

    fn count_label(marked: &str, width: f32) -> (usize, usize, Vec<String>) {
        let ctx = egui::Context::default();
        let p = Palette::of(false);
        let mut out = None;
        for _ in 0..2 {
            if let Some(mut o) = out.take() {
                let o: &mut egui::FullOutput = &mut o;
                o.textures_delta.clear();
            }
            out = Some(ctx.run_ui(Default::default(), |ui| {
                ui.set_max_width(width);
                danger_emph_label(ui, &p, marked);
            }));
        }
        let mut n_text = 0;
        let mut n_mesh = 0;
        let mut texts = Vec::new();
        if let Some(o) = out.as_ref() {
            for cs in &o.shapes {
                walk_shapes(&cs.shape, &mut n_text, &mut n_mesh, &mut texts);
            }
        }
        if let Some(mut o) = out.take() {
            o.textures_delta.clear();
        }
        (n_text, n_mesh, texts)
    }

    #[test]
    fn danger_emph_label_fit_counts_text_once_and_paints_mesh_overdraw() {
        let marked = "This folder has no Recycle Bin. Overwrite isn't available, because it would <<permanently delete>> the original file.";
        let (n_text, n_mesh, texts) = count_label(marked, 240.0);
        let plain = strip_emph(marked);
        assert!(texts.iter().any(|t| t == &plain || t.replace("  ", " ") == plain), "본문 갈레가 있어야 해요: {texts:?}");
        assert_eq!(n_text, 1, "가짜 굵게 그물은 글자 자리를 두 번 세면 안 돼요 (n_text={n_text}, texts={texts:?})");
        assert!(n_mesh >= 1, "강조 구간에 가로 1픽셀 그물이 있어야 해요 (n_mesh={n_mesh})");
    }

    #[test]
    fn danger_emph_uses_markers_not_first_sentence() {
        let (plain, spans) = split_emph("첫째 문장. 덮어쓰면 원래 파일이 <<영구히 지워지므로>> 할 수 없어요");
        assert_eq!(&plain[spans[0].0..spans[0].1], "영구히 지워지므로");
        assert!(!plain[spans[0].0..spans[0].1].contains("첫째"));
    }

    fn accesskit_strings(u: &egui::accesskit::TreeUpdate) -> Vec<String> {
        let mut v = Vec::new();
        for (_, n) in &u.nodes {
            if let Some(s) = n.label() {
                v.push(s.to_string());
            }
            if let Some(s) = n.value() {
                v.push(s.to_string());
            }
        }
        v
    }

    /// 직접 그린 경고문도 화면 읽기 트리에, 표를 뺀 문장으로 올라간다.
    #[test]
    fn danger_emph_label_is_in_the_accesskit_tree_without_markers() {
        let marked = "이 폴더에는 휴지통이 없어요. 덮어쓰면 원래 파일이 <<영구히 지워지므로>> 덮어쓰기는 할 수 없어요";
        let plain = strip_emph(marked);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let p = Palette::of(false);
        let mut out = None;
        for _ in 0..2 {
            if let Some(mut o) = out.take() {
                let o: &mut egui::FullOutput = &mut o;
                o.textures_delta.clear();
            }
            out = Some(ctx.run_ui(Default::default(), |ui| {
                ui.set_max_width(480.0);
                danger_emph_label(ui, &p, marked);
            }));
        }
        let mut out = out.expect("frame");
        out.textures_delta.clear();
        let u = out.platform_output.accesskit_update.take().expect("접근성 트리");
        let names = accesskit_strings(&u);
        assert!(
            names.iter().any(|s| s == &plain || s.contains("영구히 지워지므로")),
            "경고문이 트리에 있어야 해요: {names:?}"
        );
        assert!(
            names.iter().any(|s| s.contains(&plain) || s == &plain),
            "표를 뺀 문장 전체가 있어야 해요: {names:?}"
        );
        assert!(
            names.iter().all(|s| !s.contains("<<") && !s.contains(">>")),
            "표 기호는 트리에 있으면 안 돼요: {names:?}"
        );
    }

    fn warn_marked_in_every_language() -> Vec<(&'static str, String)> {
        use hamsooni_zip::i18n::{emph_inners, parse, FILES, KEYS};
        let key = KEYS.lines().map(|l| l.trim_end_matches('\r')).find(|l| l.contains("<<영구히 지워지므로>>")).expect("경고 원문");
        let mut v = vec![("ko", key.to_string())];
        for (code, text) in FILES {
            let entries = parse(text);
            let trans = entries.iter().find(|(k, _)| *k == key).map(|(_, t)| (*t).to_string()).expect(code);
            assert!(!emph_inners(&trans).is_empty(), "{code}: 표 없음");
            v.push((code, trans));
        }
        v
    }

    fn painted_galley(marked: &str, width: f32) -> std::sync::Arc<egui::Galley> {
        painted_galley_ex(marked, width, false, 1.0)
    }

    fn painted_galley_ex(marked: &str, width: f32, malgun: bool, ppp: f32) -> std::sync::Arc<egui::Galley> {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        if malgun {
            install_malgun_if_available(&ctx);
        }
        let p = Palette::of(false);
        let mut out: Option<egui::FullOutput> = None;
        for _ in 0..2 {
            if let Some(mut o) = out.take() {
                o.textures_delta.clear();
            }
            out = Some(ctx.run_ui(Default::default(), |ui| {
                ui.set_max_width(width);
                danger_emph_label(ui, &p, marked);
            }));
        }
        fn find(s: &egui::Shape) -> Option<std::sync::Arc<egui::Galley>> {
            match s {
                egui::Shape::Vec(v) => v.iter().find_map(find),
                egui::Shape::Text(t) => Some(t.galley.clone()),
                _ => None,
            }
        }
        let mut galley = None;
        if let Some(o) = out.as_ref() {
            for cs in &o.shapes {
                if let Some(g) = find(&cs.shape) {
                    galley = Some(g);
                    break;
                }
            }
        }
        if let Some(mut o) = out.take() {
            o.textures_delta.clear();
        }
        galley.expect("경고 갈레가 있어야 해요")
    }

    #[test]
    fn painted_emph_span_equals_marked_text_exactly() {
        let emph = stronger_danger(&Palette::of(false));
        let mut bad = Vec::new();
        for (code, marked) in warn_marked_in_every_language() {
            let inners = hamsooni_zip::i18n::emph_inners(&marked);
            let want = inners.join("");
            let (plain, spans) = split_emph(&marked);
            for ((s, e), inner) in spans.iter().zip(&inners) {
                if &plain[*s..*e] != inner {
                    bad.push(format!("{code}: split {plain_s:?} ≠ {inner:?}", plain_s = &plain[*s..*e]));
                }
            }
            // 넓은 줄과, 구간이 줄 가운데서 나뉠 수 있는 좁은 폭
            for width in [1200.0, 240.0] {
                let galley = painted_galley(&marked, width);
                let mut from_sec = String::new();
                for sec in &galley.job.sections {
                    if sec.format.color == emph {
                        let range = sec.byte_range.start.0..sec.byte_range.end.0;
                        from_sec.push_str(&galley.job.text[range]);
                    }
                }
                let from_runs: String = emph_runs(&galley, &spans).into_iter().map(|r| r.3).collect();
                if from_sec != want {
                    bad.push(format!("{code} @{width}: 갈레 구간 {from_sec:?} ≠ 표 {want:?}"));
                }
                if from_runs != want {
                    bad.push(format!("{code} @{width}: 가짜 굵게 덩어리 {from_runs:?} ≠ 표 {want:?}"));
                }
            }
        }
        // 맑은 고딕·1.5배율에서도 덩어리 글자가 표와 같고, 끝 글자의 모든 글리프가 구간에 들어가야 해요.
        let ko = warn_marked_in_every_language()
            .into_iter()
            .find(|(c, _)| *c == "ko")
            .map(|(_, m)| m)
            .unwrap_or_else(|| {
                "이 폴더에는 휴지통이 없어요. 덮어쓰면 원래 파일이 <<영구히 지워지므로>> 덮어쓰기는 할 수 없어요".into()
            });
        let want = hamsooni_zip::i18n::emph_inners(&ko).join("");
        let (plain, spans) = split_emph(&ko);
        let galley = painted_galley_ex(&ko, 520.0, true, 1.5);
        let from_runs: String = emph_runs(&galley, &spans).into_iter().map(|r| r.3).collect();
        if from_runs != want {
            bad.push(format!("ko malgun@1.5: 가짜 굵게 덩어리 {from_runs:?} ≠ 표 {want:?}"));
        }
        if let Some(&(s, e)) = spans.last() {
            if let Some(last_start) = plain[..e]
                .char_indices()
                .rev()
                .find(|(i, c)| *i >= s && e - *i == c.len_utf8())
                .map(|(i, _)| i)
            {
                let mut glyphs_of_last = 0usize;
                let mut last_in_run = 0usize;
                let runs = emph_runs(&galley, &spans);
                for (ri, gi, byte) in glyph_plain_bytes(&galley) {
                    if byte == last_start {
                        glyphs_of_last += 1;
                        if runs.iter().any(|&(r, a, z, _)| r == ri && (a..=z).contains(&gi)) {
                            last_in_run += 1;
                        }
                    }
                }
                if glyphs_of_last == 0 || last_in_run != glyphs_of_last {
                    bad.push(format!(
                        "ko malgun@1.5: 끝 글자 글리프 {glyphs_of_last}개 중 덩어리에 {last_in_run}개만 들어감"
                    ));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn painted_emph_span_starts_at_beginning_and_keeps_full_phrase() {
        let marked = "<<영구히 지워지므로>> 덮어쓰기는 할 수 없어요";
        let galley = painted_galley(marked, 800.0);
        let (plain, spans) = split_emph(marked);
        assert_eq!(&plain[spans[0].0..spans[0].1], "영구히 지워지므로");
        let from_runs: String = emph_runs(&galley, &spans).into_iter().map(|r| r.3).collect();
        assert_eq!(from_runs, "영구히 지워지므로");
    }

    struct Raster {
        pix: Vec<u8>,
        w: usize,
        h: usize,
        galley: std::sync::Arc<egui::Galley>,
        origin: egui::Pos2,
        ppp: f32,
    }

    fn fill_triangle(pix: &mut [u8], w: usize, h: usize, p: [(f32, f32); 3]) {
        let minx = p[0].0.min(p[1].0).min(p[2].0).floor() as i32;
        let maxx = p[0].0.max(p[1].0).max(p[2].0).ceil() as i32;
        let miny = p[0].1.min(p[1].1).min(p[2].1).floor() as i32;
        let maxy = p[0].1.max(p[1].1).max(p[2].1).ceil() as i32;
        let edge = |a: (f32, f32), b: (f32, f32), x: f32, y: f32| (y - a.1) * (b.0 - a.0) - (x - a.0) * (b.1 - a.1);
        if edge(p[0], p[1], p[2].0, p[2].1).abs() < 1e-6 {
            return;
        }
        for y in miny..=maxy {
            for x in minx..=maxx {
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    continue;
                }
                let cx = x as f32 + 0.5;
                let cy = y as f32 + 0.5;
                let w0 = edge(p[1], p[2], cx, cy);
                let w1 = edge(p[2], p[0], cx, cy);
                let w2 = edge(p[0], p[1], cx, cy);
                if (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0) || (w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0) {
                    pix[y as usize * w + x as usize] = 1;
                }
            }
        }
    }

    fn install_malgun_if_available(ctx: &egui::Context) {
        let path = std::path::Path::new("/workspace/test_laptop-3y/fonts/malgun.ttf");
        let Ok(data) = std::fs::read(path) else { return };
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert("malgun".into(), std::sync::Arc::new(egui::FontData::from_owned(data)));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "malgun".into());
        fonts.families.entry(egui::FontFamily::Monospace).or_default().push("malgun".into());
        ctx.set_fonts(fonts);
    }

    fn raster_label(marked: &str, width: f32, overdraw: bool) -> Raster {
        raster_label_ex(marked, width, overdraw, 1.0, false)
    }

    fn raster_label_ex(marked: &str, width: f32, overdraw: bool, ppp: f32, malgun: bool) -> Raster {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        if malgun {
            install_malgun_if_available(&ctx);
        }
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 400.0)));
        let pal = Palette::of(false);
        let mut out: Option<egui::FullOutput> = None;
        for _ in 0..2 {
            if let Some(mut o) = out.take() {
                o.textures_delta.clear();
            }
            out = Some(ctx.run_ui(input.clone(), |ui| {
                ui.set_max_width(width);
                danger_emph_label_ex(ui, &pal, marked, overdraw);
            }));
        }
        let mut output = out.take().expect("frame");
        fn find(s: &egui::Shape) -> Option<(egui::Pos2, std::sync::Arc<egui::Galley>)> {
            match s {
                egui::Shape::Vec(v) => v.iter().find_map(find),
                egui::Shape::Text(t) => Some((t.pos, t.galley.clone())),
                _ => None,
            }
        }
        let mut found = None;
        for cs in &output.shapes {
            if let Some(x) = find(&cs.shape) {
                found = Some(x);
                break;
            }
        }
        let (origin, galley) = found.expect("갈레");
        let prims = ctx.tessellate(output.shapes.clone(), ppp);
        let (w, h) = ((800.0 * ppp).ceil() as usize, (400.0 * ppp).ceil() as usize);
        let mut pix = vec![0u8; w * h];
        for prim in &prims {
            if let egui::epaint::Primitive::Mesh(mesh) = &prim.primitive {
                for tri in mesh.indices.chunks_exact(3) {
                    let pt = |i: u32| {
                        let p = mesh.vertices[i as usize].pos;
                        (p.x * ppp, p.y * ppp)
                    };
                    fill_triangle(&mut pix, w, h, [pt(tri[0]), pt(tri[1]), pt(tri[2])]);
                }
            }
        }
        output.textures_delta.clear();
        Raster { pix, w, h, galley, origin, ppp }
    }

    fn ink(r: &Raster, x0: i32, x1: i32, y0: i32, y1: i32) -> usize {
        let mut n = 0;
        let x0 = x0.max(0) as usize;
        let y0 = y0.max(0) as usize;
        let x1 = x1.max(0).min(r.w as i32) as usize;
        let y1 = y1.max(0).min(r.h as i32) as usize;
        for y in y0..y1 {
            for x in x0..x1 {
                if r.pix[y * r.w + x] != 0 {
                    n += 1;
                }
            }
        }
        n
    }

    /// 가짜 굵게 덧그림은 `<<강조>>` 구간 안에서만 획이 두꺼워져야 하고, 구간 밖은 한 번만 그린 본문과 같아야 해요.
    #[test]
    fn fake_bold_thickens_only_inside_emph_span() {
        let cases = [
            ("이 폴더에는 휴지통이 없어요. 덮어쓰면 원래 파일이 <<영구히 지워지므로>> 덮어쓰기는 할 수 없어요", 520.0),
            ("This folder has no Recycle Bin. Overwrite isn't available, because it would <<permanently delete>> the original file.", 520.0),
        ];
        let mut bad = Vec::new();
        for (marked, width) in cases {
            let (plain, spans) = split_emph(marked);
            let with = raster_label(marked, width, true);
            let plain_r = raster_label(marked, width, false);
            let ppp = with.ppp;
            for (ri, row) in with.galley.rows.iter().enumerate() {
                if row.glyphs.is_empty() {
                    continue;
                }
                let y0 = ((with.origin.y + row.pos.y - 2.0) * ppp).floor() as i32;
                let y1 = ((with.origin.y + row.rect().bottom() + 2.0) * ppp).ceil() as i32;
                // 이 줄에서 강조/바깥 글자의 x 범위 (포인트)
                let mut byte = 0usize;
                for (rj, r) in with.galley.rows.iter().enumerate() {
                    if rj == ri {
                        break;
                    }
                    byte += r.glyphs.iter().map(|g| g.chr.len_utf8()).sum::<usize>();
                    if r.ends_with_newline {
                        byte += 1;
                    }
                }
                let mut in_min = f32::MAX;
                let mut in_max = f32::MIN;
                let mut out_min = f32::MAX;
                let mut out_max = f32::MIN;
                let mut has_in = false;
                let mut has_out = false;
                for g in &row.glyphs {
                    let in_span = spans.iter().any(|&(s, e)| byte >= s && byte < e);
                    let x0 = with.origin.x + row.pos.x + g.pos.x;
                    let x1 = x0 + g.advance_width;
                    if in_span {
                        has_in = true;
                        in_min = in_min.min(x0);
                        in_max = in_max.max(x1);
                    } else {
                        has_out = true;
                        out_min = out_min.min(x0);
                        out_max = out_max.max(x1);
                    }
                    byte += g.chr.len_utf8();
                }
                let margin = 3.0; // 1픽셀 덧그림이 이웃 칸으로 살짝 새는 자리
                if has_out {
                    // 강조 구간과 맞닿은 칸은 빼고, 바깥만 비교
                    let mut xs: Vec<(f32, f32)> = Vec::new();
                    if has_in {
                        if out_min < in_min - margin {
                            xs.push((out_min, in_min - margin));
                        }
                        if out_max > in_max + margin {
                            xs.push((in_max + margin, out_max));
                        }
                    } else {
                        xs.push((out_min, out_max));
                    }
                    for (a, b) in xs {
                        let xa = (a * ppp).floor() as i32;
                        let xb = (b * ppp).ceil() as i32;
                        if xb <= xa {
                            continue;
                        }
                        let a_ink = ink(&with, xa, xb, y0, y1);
                        let b_ink = ink(&plain_r, xa, xb, y0, y1);
                        if a_ink != b_ink {
                            bad.push(format!(
                                "바깥 획이 두꺼워짐 row{ri} x={xa}..{xb} overdraw={a_ink} plain={b_ink} text={plain:?}"
                            ));
                        }
                    }
                }
                if has_in {
                    let xa = ((in_min + 1.0) * ppp).floor() as i32;
                    let xb = ((in_max - 1.0) * ppp).ceil() as i32;
                    if xb > xa {
                        let a_ink = ink(&with, xa, xb, y0, y1);
                        let b_ink = ink(&plain_r, xa, xb, y0, y1);
                        if a_ink <= b_ink {
                            bad.push(format!(
                                "강조 구간 획이 안 두꺼움 row{ri} x={xa}..{xb} overdraw={a_ink} plain={b_ink} text={plain:?}"
                            ));
                        }
                    }
                }
            }
            check_end_glyphs(&with, &plain_r, &spans, &mut bad);
        }
        // 촬영과 같은 1.5배율·맑은 고딕에서 구간 첫·끝 글자(모든 글리프)가 각각 두꺼워져야 해요.
        let ko = "이 폴더에는 휴지통이 없어요. 덮어쓰면 원래 파일이 <<영구히 지워지므로>> 덮어쓰기는 할 수 없어요";
        let (_, spans) = split_emph(ko);
        let with = raster_label_ex(ko, 520.0, true, 1.5, true);
        let plain_r = raster_label_ex(ko, 520.0, false, 1.5, true);
        let runs: String = emph_runs(&with.galley, &spans).into_iter().map(|r| r.3).collect();
        let want = hamsooni_zip::i18n::emph_inners(ko).join("");
        if runs != want {
            bad.push(format!("1.5배율 맑은고딕 덩어리 {runs:?} ≠ 표 {want:?}"));
        }
        check_end_glyphs(&with, &plain_r, &spans, &mut bad);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// 강조 구간 첫 글자와 끝 글자의 획이 각각 두꺼워졌는지 본다. 끝 글자의 뒷글리프만 빠지는 오류를 잡기 위함.
    fn check_end_glyphs(with: &Raster, plain_r: &Raster, spans: &[(usize, usize)], bad: &mut Vec<String>) {
        if spans.is_empty() {
            bad.push("강조 구간이 없음".into());
            return;
        }
        let ppp = with.ppp;
        let text = &with.galley.job.text;
        let first_byte = spans[0].0;
        let last_span = spans[spans.len() - 1];
        let Some(last_byte) = text[..last_span.1]
            .char_indices()
            .rev()
            .find(|(i, c)| *i >= last_span.0 && last_span.1 - *i == c.len_utf8())
            .map(|(i, _)| i)
        else {
            bad.push("끝 글자 바이트를 찾지 못함".into());
            return;
        };
        let mut first_box: Option<(char, f32, f32, f32, f32)> = None;
        let mut last_box: Option<(char, f32, f32, f32, f32)> = None;
        for (ri, gi, byte) in glyph_plain_bytes(&with.galley) {
            if byte != first_byte && byte != last_byte {
                continue;
            }
            let row = &with.galley.rows[ri];
            let g = &row.glyphs[gi];
            if g.chr.is_whitespace() {
                continue;
            }
            let x0 = with.origin.x + row.pos.x + g.pos.x;
            let over = 1.0 / ppp.max(0.5);
            let mut x1 = x0 + g.advance_width.max(0.0) + over;
            if !g.uv_rect.is_nothing() {
                x1 = x1.max(x0 + g.uv_rect.offset.x + g.uv_rect.size.x + over);
            }
            let y0 = with.origin.y + row.pos.y - 2.0;
            let y1 = with.origin.y + row.rect().bottom() + 2.0;
            let slot = if byte == first_byte { &mut first_box } else { &mut last_box };
            if let Some((_, a0, a1, b0, b1)) = slot {
                *a0 = a0.min(x0);
                *a1 = a1.max(x1);
                *b0 = b0.min(y0);
                *b1 = b1.max(y1);
            } else {
                *slot = Some((g.chr, x0, x1, y0, y1));
            }
        }
        for (which, boxy) in [("첫", first_box), ("끝", last_box)] {
            let Some((ch, x0, x1, y0, y1)) = boxy else {
                bad.push(format!("강조 구간 {which} 글자를 찾지 못함"));
                continue;
            };
            let xa = (x0 * ppp).floor() as i32;
            let xb = (x1 * ppp).ceil() as i32;
            let ya = (y0 * ppp).floor() as i32;
            let yb = (y1 * ppp).ceil() as i32;
            let a_ink = ink(with, xa, xb, ya, yb);
            let b_ink = ink(plain_r, xa, xb, ya, yb);
            if a_ink <= b_ink {
                bad.push(format!(
                    "강조 구간 {which} 글자 '{ch}' 획이 안 두꺼움 overdraw={a_ink} plain={b_ink} x={xa}..{xb}"
                ));
            }
        }
    }
}

#[cfg(test)]
mod scroll_text_rows_tests {
    use super::*;

    /// 반 잘림 재기는 이 대화상자 층의 글 줄만 봐야 해요. 창 뒤 본창 글(빈 화면 안내 등)이 본문 칸 안에 겹쳐도
    /// 잡히면, 853 큰 글꼴 도움말처럼 창이 화면마다 줄었다 늘었다 하다 진짜 마지막 줄을 반만 남겨요.
    #[test]
    fn halfcut_rows_come_only_from_the_dialog_layer() {
        let ctx = egui::Context::default();
        let within = Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(500.0, 400.0));
        let dlg = egui::LayerId::new(egui::Order::Middle, egui::Id::new("hz-test-dialog"));
        let mut got: Vec<Rect> = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let c = ui.ctx().clone();
            let font = egui::FontId::proportional(14.0);
            // 창 뒤 본창 글: 본문 칸 아래쪽에 겹친다
            c.layer_painter(egui::LayerId::background()).text(egui::pos2(150.0, 390.0), egui::Align2::LEFT_TOP, "뒤 창 안내 글", font.clone(), egui::Color32::BLACK);
            // 대화상자 글
            c.layer_painter(dlg).text(egui::pos2(150.0, 120.0), egui::Align2::LEFT_TOP, "도움말 본문 줄", font, egui::Color32::BLACK);
            got = collect_scroll_text_rows(&c, dlg, within);
        });
        out.textures_delta.clear();
        assert_eq!(got.len(), 1, "대화상자 글 한 줄만 잡혀야 해요 ({got:?})");
        assert!(got[0].top() < 200.0, "잡힌 줄은 대화상자 글이어야 해요 ({got:?})");
    }
}

#[cfg(test)]
mod split_halfcut_no_accumulate_tests {
    use super::*;
    use std::cell::Cell;

    fn frame(ctx: &egui::Context, wheel: Option<(egui::Pos2, f32)>, vp: &Cell<Rect>) {
        let mut ri = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 560.0))), ..Default::default() };
        if let Some((at, dy)) = wheel {
            ri.events.push(egui::Event::PointerMoved(at));
            ri.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, dy), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE });
        }
        let mut out = ctx.run_ui(ri, |ui| {
            egui::Window::new("hz-split-halfcut-test").fixed_pos(egui::pos2(20.0, 20.0)).show(ui.ctx(), |ui| {
                dialog_split_scroll_footer_with_left_top(
                    ui,
                    320.0,
                    |_| {},
                    |ui, right| {
                        if !right {
                            vp.set(ui.clip_rect());
                        }
                        for i in 0..80 {
                            ui.label(format!("줄 {i}"));
                            if i % 3 == 0 {
                                ui.add_space(7.0);
                            }
                        }
                    },
                    |ui| {
                        ui.label("foot");
                    },
                );
            });
        });
        out.textures_delta.clear();
    }

    /// 휠로 여러 번 내려도 나뉜 칸 높이가 줄지 않아야 한다.
    /// 반 잘림 보정을 다음 화면에 쌓으면 휠마다 칸이 줄어 휠 자리가 칸 밖이 되고 스크롤이 멈췄음 (DPI 「메모」)
    #[test]
    fn split_pane_height_does_not_shrink_while_wheeling() {
        let ctx = egui::Context::default();
        let vp = Cell::new(Rect::NOTHING);
        for _ in 0..15 {
            frame(&ctx, None, &vp);
        }
        let first = vp.get();
        assert!(first.height() > 100.0, "칸이 너무 작음 {first:?}");
        let at = first.center();
        let mut low = first.height();
        for _ in 0..60 {
            frame(&ctx, Some((at, -1.0)), &vp);
            frame(&ctx, None, &vp);
            frame(&ctx, None, &vp);
            low = low.min(vp.get().height());
        }
        assert!(low >= first.height() - 0.5, "휠로 내리는 동안 왼쪽 칸이 {}점에서 {low}점으로 줄었음", first.height());
    }

    fn click_frame(ctx: &egui::Context, events: Vec<egui::Event>, vp: &Cell<Rect>, rows: &std::cell::RefCell<Vec<Rect>>, clicked: &Cell<Option<usize>>) {
        let mut ri = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 560.0))), ..Default::default() };
        ri.events = events;
        let mut out = ctx.run_ui(ri, |ui| {
            egui::Window::new("hz-split-halfcut-click-test").fixed_pos(egui::pos2(20.0, 20.0)).show(ui.ctx(), |ui| {
                dialog_split_scroll_footer_with_left_top(
                    ui,
                    320.0,
                    |_| {},
                    |ui, right| {
                        if right {
                            ui.label("오른쪽");
                            return;
                        }
                        vp.set(ui.clip_rect());
                        let mut v = Vec::new();
                        for i in 0..60 {
                            let r = ui.button(format!("항목 {i}"));
                            if r.clicked() {
                                clicked.set(Some(i));
                            }
                            v.push(r.rect);
                            if i % 3 == 0 {
                                ui.add_space(7.0);
                            }
                        }
                        *rows.borrow_mut() = v;
                    },
                    |ui| {
                        ui.label("foot");
                    },
                );
            });
        });
        out.textures_delta.clear();
    }

    /// 아래 가장자리에 반쯤 걸려 가린 줄은 보이지 않으니 눌리면 안 된다 (가린 띠를 누르면 안 보이는 항목이 눌렸음)
    #[test]
    fn hidden_halfcut_band_does_not_click_the_hidden_row() {
        let ctx = egui::Context::default();
        let vp = Cell::new(Rect::NOTHING);
        let rows = std::cell::RefCell::new(Vec::new());
        let clicked = Cell::new(None);
        for _ in 0..15 {
            click_frame(&ctx, vec![], &vp, &rows, &clicked);
        }
        let at = vp.get().center();
        let row_max = egui::Style::default().spacing.interact_size.y * 1.5;
        let mut tried = 0;
        for _ in 0..40 {
            let v = vp.get();
            let half = rows.borrow().iter().enumerate().find(|(_, r)| r.top() > v.top() + 8.0 && r.top() < v.bottom() - 2.0 && r.bottom() > v.bottom() + 1.0 && r.height() <= row_max).map(|(i, r)| (i, *r));
            if let Some((i, r)) = half {
                let p = egui::pos2(r.center().x, (r.top() + v.bottom()) * 0.5);
                clicked.set(None);
                click_frame(&ctx, vec![egui::Event::PointerMoved(p)], &vp, &rows, &clicked);
                click_frame(&ctx, vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }], &vp, &rows, &clicked);
                click_frame(&ctx, vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }], &vp, &rows, &clicked);
                assert_eq!(clicked.get(), None, "가린 띠 {p:?} 를 눌렀더니 안 보이는 「항목 {i}」({r:?}, 칸 {v:?})이 눌렸음");
                tried += 1;
                click_frame(&ctx, vec![egui::Event::PointerMoved(at)], &vp, &rows, &clicked);
            }
            click_frame(&ctx, vec![egui::Event::PointerMoved(at), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -7.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE }], &vp, &rows, &clicked);
            for _ in 0..3 {
                click_frame(&ctx, vec![egui::Event::PointerMoved(at)], &vp, &rows, &clicked);
            }
        }
        assert!(tried >= 3, "반쯤 걸린 줄을 {tried}번만 찾음 (시험 화면이 잘못됨)");
    }

    /// 아래 가장자리에 반 걸린 줄 하나만 가려야 한다. 감싼 글의 줄 칸이 조금씩 겹쳐, 한 줄을 가리면 바로 윗줄이 또 걸린 것으로 보여
    /// 칸 절반까지 줄줄이 가려졌음 (fr 853 큰 글꼴 압축 영수증 생각 칸 「Le ZIP s'ouvre facilement dans」 아래 약 87점 빈칸)
    #[test]
    fn halfcut_hides_only_the_row_on_the_edge_in_wrapped_text() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.5);
        let vp = Cell::new(Rect::NOTHING);
        let mut worst: Option<(f32, f32, usize)> = None;
        for f in 0..60 {
            let mut ri = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(853.0, 432.0))), ..Default::default() };
            if f > 12 {
                ri.events.push(egui::Event::PointerMoved(egui::pos2(150.0, 200.0)));
                ri.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -3.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE });
            }
            let mut out = ctx.run_ui(ri, |ui| {
                egui::Window::new("hz-split-halfcut-wrap-test").fixed_pos(egui::pos2(10.0, 10.0)).show(ui.ctx(), |ui| {
                    dialog_split_scroll_footer_with_left_top(
                        ui,
                        300.0,
                        |_| {},
                        |ui, right| {
                            if right {
                                ui.label("오른쪽");
                                return;
                            }
                            vp.set(ui.clip_rect());
                            for _ in 0..6 {
                                ui.label(egui::RichText::new("Le ZIP s'ouvre facilement dans Windows comme sur Mac, et la personne qui le reçoit n'a besoin d'aucun programme.").size(17.0));
                            }
                        },
                        |ui| {
                            ui.label("foot");
                        },
                    );
                });
            });
            out.textures_delta.clear();
            let v = vp.get();
            // 이 칸 글의 그리기 범위 아래 끝 = 가린 뒤 보이는 아래 끝
            let mut row_h = 0.0f32;
            let mut clip_bottom = v.bottom();
            for cs in &out.shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    if t.galley.text().starts_with("Le ZIP") && cs.clip_rect.min.x >= v.min.x - 1.0 && cs.clip_rect.max.x <= v.max.x + 1.0 {
                        clip_bottom = clip_bottom.min(cs.clip_rect.max.y);
                        row_h = row_h.max(t.galley.rows.first().map_or(0.0, |r| r.rect().height()));
                    }
                }
            }
            let cut = v.bottom() - clip_bottom;
            if worst.is_none_or(|(c, _, _)| cut > c) {
                worst = Some((cut, row_h, f));
            }
        }
        let (cut, row_h, f) = worst.unwrap();
        assert!(row_h > 10.0, "글 줄을 못 찾음");
        assert!(cut <= row_h + 1.0, "화면 {f}: 아래 가장자리에서 {cut}점을 가림 (글 한 줄 {row_h}점보다 많이 가림)");
    }

    /// 두 칸에 가린 띠가 함께 생겨도 띠 막기 위젯 ID 가 겹치면 안 된다.
    /// 왼쪽·오른쪽 칸 ui id 가 같아, fr 853 큰 글꼴 압축 영수증 화면에 「First/Second use of widget ID」 빨간 경고가 떴음.
    /// 화면 높이를 바꿔 가며 두 칸 모두 띠가 생긴 화면을 찾고, 그 화면에 ID 겹침 경고 글이 없어야 한다
    #[test]
    fn halfcut_band_blockers_have_distinct_ids_in_both_panes() {
        let mut both = 0;
        let mut clash = Vec::new();
        for hh in (380..560).step_by(3) {
            let ctx = egui::Context::default();
            ctx.options_mut(|o| o.warn_on_id_clash = true);
            let vps = [Cell::new(Rect::NOTHING), Cell::new(Rect::NOTHING)];
            for f in 0..8 {
                let ri = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(853.0, hh as f32))), ..Default::default() };
                let mut out = ctx.run_ui(ri, |ui| {
                    egui::Window::new("hz-split-halfcut-id-test").fixed_pos(egui::pos2(10.0, 10.0)).min_width(820.0).show(ui.ctx(), |ui| {
                        dialog_split_scroll_footer_with_left_top(
                            ui,
                            380.0,
                            |_| {},
                            |ui, right| {
                                vps[right as usize].set(ui.clip_rect());
                                for _ in 0..8 {
                                    ui.label(egui::RichText::new("Le ZIP s'ouvre facilement dans Windows comme sur Mac, et la personne qui le reçoit n'a besoin d'aucun programme.").size(if right { 15.0 } else { 17.0 }));
                                }
                            },
                            |ui| {
                                ui.label("foot");
                            },
                        );
                    });
                });
                out.textures_delta.clear();
                if f < 7 {
                    continue;
                }
                let mut banded = [false, false];
                let mut texts = Vec::new();
                fn walk(s: &egui::Shape, v: &mut Vec<String>) {
                    match s {
                        egui::Shape::Vec(x) => x.iter().for_each(|y| walk(y, v)),
                        egui::Shape::Text(t) => v.push(t.galley.text().to_string()),
                        _ => {}
                    }
                }
                for cs in &out.shapes {
                    walk(&cs.shape, &mut texts);
                    for side in 0..2 {
                        let v = vps[side].get();
                        if cs.clip_rect.min.x >= v.min.x - 1.0 && cs.clip_rect.max.x <= v.max.x + 1.0 && cs.clip_rect.max.y < v.bottom() - 0.5 && cs.clip_rect.min.y <= v.top() + 0.5 {
                            banded[side] = true;
                        }
                    }
                }
                if banded[0] && banded[1] {
                    both += 1;
                    clash.extend(texts.into_iter().filter(|t| t.contains("use of widget ID")).map(|t| format!("높이 {hh}: {t}")));
                }
            }
        }
        assert!(both >= 3, "두 칸 모두 띠가 생긴 화면을 {both}번만 찾음 (시험 화면이 잘못됨)");
        assert!(clash.is_empty(), "위젯 ID 겹침 경고: {:?}", clash.iter().take(4).collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod dialog_drag_tests {
    use super::*;
    use eframe::egui::{Event, PointerButton};

    const TITLE: &str = "끌기 시험 창";

    fn id() -> egui::Id {
        egui::Id::new(("hz-dialog", TITLE))
    }

    /// 대화상자를 한 화면 그리고 그 창 영역을 돌려준다 (실제 앱과 같은 widgets::dialog 길)
    fn frame(ctx: &egui::Context, screen: egui::Vec2, rows: usize, events: Vec<Event>) -> Rect {
        let ri = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, screen)), events, ..Default::default() };
        let mut out = ctx.run_ui(ri, |ui| {
            let c = ui.ctx().clone();
            dialog(&c, TITLE, 360.0).show(&c, |ui| {
                // 실제 대화상자처럼 본문을 dialog_fit_body 안에 둔다 (내용 높이에 맞춰 가운데로 놓이는 길)
                dialog_fit_body(ui, |ui| {
                    for i in 0..rows {
                        ui.label(format!("줄 {i}"));
                    }
                });
            });
        });
        out.textures_delta.clear();
        ctx.memory(|m| m.area_rect(id())).expect("대화상자가 그려져야 해요")
    }

    fn settle(ctx: &egui::Context, screen: egui::Vec2, rows: usize, n: usize) -> Rect {
        let mut r = Rect::NOTHING;
        for _ in 0..n {
            r = frame(ctx, screen, rows, vec![]);
        }
        r
    }

    fn press(pos: egui::Pos2, down: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed: down, modifiers: egui::Modifiers::NONE }
    }

    /// 제목 줄을 잡고 `by` 만큼 여러 화면에 걸쳐 끌었다 놓은 뒤 가라앉힌 창 영역
    fn drag_title(ctx: &egui::Context, screen: egui::Vec2, rows: usize, by: egui::Vec2) -> Rect {
        let r = settle(ctx, screen, rows, 3);
        let from = r.min + vec2(40.0, 14.0);
        frame(ctx, screen, rows, vec![Event::PointerMoved(from), press(from, true)]);
        for i in 1..=6 {
            frame(ctx, screen, rows, vec![Event::PointerMoved(from + by * (i as f32 / 6.0))]);
        }
        frame(ctx, screen, rows, vec![press(from + by, false)]);
        frame(ctx, screen, rows, vec![Event::PointerGone]);
        settle(ctx, screen, rows, 6)
    }

    /// 대화상자를 제목 줄로 끌면 실제로 옮겨지고, 놓은 뒤 제자리로 돌아가지 않는다 (예전: fixed_pos 때문에 꼼짝 않았음)
    #[test]
    fn dialog_title_drag_moves_the_dialog_and_it_stays() {
        let ctx = egui::Context::default();
        let screen = vec2(1200.0, 800.0);
        let start = settle(&ctx, screen, 4, 12);
        let after = drag_title(&ctx, screen, 4, vec2(150.0, 90.0));
        let moved = after.min - start.min;
        assert!((moved.x - 150.0).abs() <= 3.0 && (moved.y - 90.0).abs() <= 3.0, "끌기만큼 옮겨져야 해요: 시작 {start:?} 뒤 {after:?} 옮김 {moved:?}");
        let later = settle(&ctx, screen, 4, 10);
        assert!((later.min - after.min).length() <= 0.5, "놓은 뒤 제자리로 돌아가면 안 돼요: {after:?} -> {later:?}");
    }

    /// 아무도 안 끌면 예전처럼 가운데에 뜬다
    #[test]
    fn dialog_without_drag_stays_centered() {
        let ctx = egui::Context::default();
        let screen = vec2(1200.0, 800.0);
        let r = settle(&ctx, screen, 4, 15);
        assert!((r.center() - egui::pos2(600.0, 400.0)).length() <= 3.0, "가운데여야 해요: {r:?}");
    }

    /// 화면 밖으로 끌어도 창 전체가 화면 안 12점 틈 안에 남아 제목 줄을 다시 잡을 수 있다 (235d76a 「작은 화면에서 화면 안에 두기」)
    #[test]
    fn dialog_drag_cannot_leave_the_screen() {
        for (screen, rows) in [(vec2(1200.0, 800.0), 4), (vec2(853.0, 432.0), 40), (vec2(731.0, 370.0), 40), (vec2(560.0, 400.0), 40)] {
            for by in [vec2(5000.0, 5000.0), vec2(-5000.0, -5000.0), vec2(5000.0, -5000.0), vec2(-5000.0, 5000.0)] {
                let ctx = egui::Context::default();
                settle(&ctx, screen, rows, 12);
                let r = drag_title(&ctx, screen, rows, by);
                let all = Rect::from_min_size(egui::Pos2::ZERO, screen).expand(1.0);
                assert!(r.top() >= -1.0 && r.left() >= -1.0 && r.right() <= screen.x + 1.0, "화면 {screen:?} 끌기 {by:?}: 창이 밖으로 나감 {r:?}");
                // 창이 화면보다 낮으면 통째로 안, 더 높으면 제목 줄이 있는 위쪽은 화면 안
                if r.height() <= screen.y {
                    assert!(all.contains_rect(r), "화면 {screen:?} 끌기 {by:?}: 창 일부가 화면 밖 {r:?}");
                } else {
                    assert!(r.top() <= 1.0 && r.top() >= -1.0, "화면 {screen:?} 끌기 {by:?}: 높은 창은 위쪽이 화면 위에 붙어야 해요 {r:?}");
                }
            }
        }
    }

    /// 아래 오른쪽 구석으로 끌어 둔 창은 화면이 작아져도(창 크기 줄임·배율 바뀜) 다시 화면 안으로 들어온다
    #[test]
    fn dialog_moved_to_a_corner_is_pulled_back_when_the_screen_shrinks() {
        let ctx = egui::Context::default();
        let big = vec2(1600.0, 1000.0);
        settle(&ctx, big, 4, 12);
        let corner = drag_title(&ctx, big, 4, vec2(5000.0, 5000.0));
        assert!(corner.max.x > 1000.0, "먼저 구석으로 가 있어야 해요 {corner:?}");
        let small = vec2(560.0, 400.0);
        let r = settle(&ctx, small, 4, 12);
        assert!(Rect::from_min_size(egui::Pos2::ZERO, small).expand(1.0).contains_rect(r), "화면이 작아지면 창이 안으로 와야 해요 {r:?}");
    }
}

#[cfg(test)]
mod dialog_scroll_halfcut_tests {
    use super::*;

    fn row(top: f32, bottom: f32) -> Rect {
        Rect::from_min_max(egui::pos2(20.0, top), egui::pos2(200.0, bottom))
    }

    #[test]
    fn row_past_bottom_limit_is_hidden_above_its_top() {
        let pane_bot = 316.0;
        let bot_limit = 327.0;
        let half = 0.5;
        // 칸 아래끝을 가로지르고 아래 한계를 넘는 줄: 한계에서 자르지 않고 그 줄 윗끝 위에서 가린다.
        let over = row(310.0, 332.0);
        let clip = dialog_bottom_clip(pane_bot, bot_limit, half, &[over]);
        assert!(clip <= over.top() - half + 0.01, "넘는 줄은 윗끝 위에서 가려야 해요 ({clip})");
        assert!(clip < bot_limit - 1.0, "한계에서 잘라 반 잘림을 남기면 안 돼요 ({clip})");

        // 칸 아래끝은 넘지만 아래 한계 안에 온전히 들어오는 줄은 그 줄 아래까지 보여 준다.
        let inside = row(310.0, 324.0);
        let clip = dialog_bottom_clip(pane_bot, bot_limit, half, &[inside]);
        assert!(clip + 0.01 >= inside.bottom(), "한계 안의 줄은 온전히 보여야 해요 ({clip})");
        assert!(clip <= bot_limit + half, "아래 한계를 넘기면 안 돼요 ({clip})");
    }

    #[test]
    fn end_floor_clamps_extra_down_scroll_and_resets_on_layout_change() {
        let half = 0.5;
        assert_eq!(clamp_to_end_floor(1458.0, Some(1430.0), half), 1430.0);
        assert_eq!(clamp_to_end_floor(1430.0, Some(1430.0), half), 1430.0);
        assert_eq!(clamp_to_end_floor(1400.0, Some(1430.0), half), 1400.0);
        assert_eq!(clamp_to_end_floor(1458.0, None, half), 1458.0);

        let sig = (560.0, 400.0, 1.0, 500.0, 260.0, 1800.0);
        let mut cache = DialogScrollCache {
            sig,
            rows: vec![(10.0, 24.0)],
            last_cy_bot: 1700.0,
            end_sticky: true,
            last_dir: 1,
            prev_off: 1430.0,
            settled: true,
            end_floor: Some(1430.0),
        };
        cache.clear_rows();
        assert_eq!(cache.end_floor, None, "줄 배치가 충돌하면 끝 바닥을 지워야 해요");

        cache.end_floor = Some(1430.0);
        cache.reset_layout((560.0, 400.0, 1.5, 500.0, 260.0, 1800.0), 0.0);
        assert_eq!(cache.end_floor, None, "화면 크기·배율이 바뀌면 끝 바닥을 지워야 해요");
    }

    #[test]
    fn nested_scroll_clip_is_not_extended_to_outer_bottom() {
        let pane = Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(500.0, 400.0));
        let half = 0.5;
        // 안쪽 스크롤은 바깥 칸보다 아래에서 시작하고, 아래끝(340)은 바깥 칸 아래끝보다 위.
        // 바깥이 아래끝을 늘려도 안쪽 아래끝은 그대로.
        let inner = Rect::from_min_max(egui::pos2(0.0, 180.0), egui::pos2(500.0, 340.0));
        // 안쪽 아래에 바깥 안내가 있으면 그 윗끝까지만. 바깥 칸 아래끝(412)까지 늘리지 않는다.
        assert_eq!(apply_dialog_bottom_clip(inner, pane, 412.0, half, &[360.0]), 360.0);
        // 바깥이 아래끝을 줄이면 안쪽도 그보다 아래로 그리지 않는다.
        assert_eq!(apply_dialog_bottom_clip(inner, pane, 320.0, half, &[360.0]), 320.0);
        // 바깥 칸 자신의 그림은 아래까지 내려가는 다른 clip 의 바깥 글이 없어, 예전처럼 늘리거나 줄인 범위를 따른다.
        let outer = Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(500.0, 400.0));
        assert_eq!(apply_dialog_bottom_clip(outer, pane, 412.0, half, &[]), 412.0);
        assert_eq!(apply_dialog_bottom_clip(outer, pane, 380.0, half, &[]), 380.0);
        // 앞선 반 잘림 보정으로 아래끝만 줄어든 바깥 그림도 바깥 글 목록이 비어 있으면 되돌린다.
        // 이것을 안쪽 칸으로 보면 닫기 단추가 다시 그려지지 않는다.
        let reduced = Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(500.0, 360.0));
        assert_eq!(apply_dialog_bottom_clip(reduced, pane, 412.0, half, &[]), 412.0);
    }

    #[test]
    fn final_clip_through_button_frame_is_settled_like_a_row() {
        let half = 0.5;
        // 글자 잉크 윗끝에서 잘린 아래끝이 단추 안을 지난다.
        // 단추 아래끝이 카드 안쪽 아래 한계 안이면 단추 전체를 보여 준다.
        let button = row(350.0, 382.0);
        let clip_through_label_top = 366.0;
        let bot_limit = 386.0;
        let shown = dialog_bottom_clip(clip_through_label_top, bot_limit, half, &[button]);
        assert!(shown + 0.01 >= button.bottom(), "한계 안의 단추는 온전히 보여야 해요 ({shown})");
        assert!(shown <= bot_limit + half, "아래 한계를 넘기면 안 돼요 ({shown})");

        // 단추 아래끝이 한계를 넘으면 단추 윗끝 위에서 가린다.
        let hidden = dialog_bottom_clip(clip_through_label_top, 374.0, half, &[button]);
        assert!(hidden <= button.top() - half + 0.01, "한계를 넘는 단추는 윗끝 위에서 가려야 해요 ({hidden})");
    }

    #[test]
    fn field_clip_is_not_cut_by_label_beside_it() {
        let half = 0.5;
        let pane = Rect::from_min_max(egui::pos2(0.0, 90.0), egui::pos2(760.0, 415.0));
        let outer = Rect::from_min_max(egui::pos2(13.0, 90.0), egui::pos2(783.0, 417.0));
        // 암호 입력 칸의 글자 clip. 바깥 스크롤 clip 보다 작고 안쪽에 있다.
        let field = Rect::from_min_max(egui::pos2(105.0, 357.0), egui::pos2(275.0, 378.0));
        // 같은 줄 왼쪽 이름표. 윗끝은 칸 안에 있지만 가로로는 칸 왼쪽 밖이다.
        let label = Rect::from_min_max(egui::pos2(29.0, 358.5), egui::pos2(78.0, 377.5));
        assert!(!outer_row_limits_clip(outer, label, field, half), "옆 이름표는 입력 칸의 아래 한계가 아니에요");
        let tops: Vec<f32> = [(outer, label)].into_iter().filter(|(oc, row)| outer_row_limits_clip(*oc, *row, field, half)).map(|(_, row)| row.top()).collect();
        let bot = apply_dialog_bottom_clip(field, pane, 416.0, half, &tops);
        assert!(bot + 0.01 >= field.bottom(), "입력 칸 글자는 칸 아래끝까지 보여야 해요 ({bot})");

        // 안쪽 목록 아래 안내는 목록과 가로로 겹치므로 계속 아래 한계다.
        let inner = Rect::from_min_max(egui::pos2(20.0, 120.0), egui::pos2(520.0, 258.0));
        let note = Rect::from_min_max(egui::pos2(24.0, 269.0), egui::pos2(500.0, 290.0));
        assert!(outer_row_limits_clip(outer, note, inner, half), "아래 안내는 안쪽 목록의 아래 한계예요");
        assert_eq!(apply_dialog_bottom_clip(inner, pane, 356.0, half, &[note.top()]), 269.0);
    }

    #[test]
        fn nested_scroll_clip_reaches_outer_content_below_but_not_over_it() {
        let pane = Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(500.0, 400.0));
        let half = 0.5;
        let inner = Rect::from_min_max(egui::pos2(0.0, 180.0), egui::pos2(500.0, 340.0));
        // 안쪽 칸 바로 아래, 닫기 단추(360) 위에 마지막 줄이 있으면 단추 윗끝까지 그려도 된다.
        assert_eq!(apply_dialog_bottom_clip(inner, pane, 412.0, half, &[360.0, 380.0]), 360.0);
        // 안쪽 아래에 바깥 글이 없으면 바깥이 정한 아래 범위까지.
        assert_eq!(apply_dialog_bottom_clip(inner, pane, 390.0, half, &[]), 390.0);
        // 안쪽 칸 위끝보다 위에 있는 바깥 글은 아래 한계가 아니다.
        assert_eq!(apply_dialog_bottom_clip(inner, pane, 390.0, half, &[160.0]), 390.0);
        // 안쪽 clip 아래끝이 바깥 안내 윗끝보다 아래여도, 안내 윗끝에서 자른다.
        let covering = Rect::from_min_max(egui::pos2(0.0, 180.0), egui::pos2(500.0, 380.0));
        assert_eq!(apply_dialog_bottom_clip(covering, pane, 412.0, half, &[350.0]), 350.0);
        // 바깥이 스크롤되어 안쪽 칸 위끝이 바깥 칸 위끝과 같아져도, 아래 안내 윗끝에서 자른다.
        let inner_at_pane_top = Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(500.0, 258.0));
        assert_eq!(apply_dialog_bottom_clip(inner_at_pane_top, pane, 356.0, half, &[269.0, 283.0]), 269.0);
    }

    #[test]
    fn wrapped_row_overlap_does_not_restore_half_cut_bottom() {
        let half = 0.5;
        let pane_bot = 336.0;
        let bot_limit = 360.0;
        // 줄바꿈 둘째 줄이 첫 줄 아래와 조금 겹친다.
        let first = row(328.0, 342.0);
        let second = row(341.0, 355.0);
        let clip = dialog_bottom_clip(pane_bot, bot_limit, half, &[first, second]);
        assert!(clip + 0.01 >= second.bottom(), "한계 안의 줄바꿈 줄은 끝까지 보여야 해요 ({clip})");
        let cut_second = row(341.0, 370.0);
        let clip = dialog_bottom_clip(pane_bot, bot_limit, half, &[first, cut_second]);
        assert!(clip > pane_bot + half, "원래 칸 아래끝으로 되돌려 반 잘림을 남기면 안 돼요 ({clip})");
        assert!(clip + 0.01 >= first.bottom(), "한계 안의 앞줄은 온전히 보여야 해요 ({clip})");
        assert!(clip <= first.bottom() + half + 0.01, "한계를 넘는 다음 줄까지 보이면 안 돼요 ({clip})");
    }

    #[test]
    fn password_field_width_leaves_room_for_measured_buttons() {
        let width = 220.0;
        let eye_w = 22.0;
        let ime_w = 46.0;
        let gap = 8.0;
        let te_w = pw_text_width(width, eye_w, ime_w, gap);
        assert!(te_w + eye_w + ime_w + gap * 2.0 <= width + 0.01);
        assert!(te_w < width - 70.0, "넓은 입력기 단추는 고정 70점보다 더 빼야 해요");
    }

    #[test]
    fn inner_ink_settle_does_not_cross_outer_notice() {
        let half = 0.5;
        // 안쪽 clip 이 바깥 안내 윗끝보다 아래로 내려가 있고, 잉크도 그 아래까지 있다.
        let bot = ink_settle_bottom(372.0, 350.0, half, &[(356.0, 374.0)]);
        assert!(bot <= 350.0 + half, "바깥 안내 윗끝을 넘기면 안 돼요 ({bot})");
        let shown = ink_settle_bottom(390.0, 400.0, half, &[(386.0, 393.0)]);
        assert!(shown + 0.01 >= 393.0, "한계 안의 아래 잉크는 끝까지 보여야 해요 ({shown})");
        let hidden = ink_settle_bottom(390.0, 391.0, half, &[(386.0, 394.0)]);
        assert!(hidden <= 386.0 + half, "한계를 넘는 잉크는 그 위에서 가려야 해요 ({hidden})");
    }

    #[test]
    fn same_scroll_label_is_not_an_outer_bottom_limit() {
        let half = 0.5;
        let bot_limit = 329.0;
        // 설정 내보내기 스페인어 mid: 같은 스크롤 왼쪽 이름표 clip 아래끝 328, bot_limit 329.
        let same_scroll_clip_bot = 328.0;
        assert!(!outer_clip_is_outside_scroll(same_scroll_clip_bot, bot_limit, half), "같은 스크롤 줄은 바깥 한계가 아니에요");
        assert!(outer_clip_is_outside_scroll(bot_limit + 8.0, bot_limit, half), "스크롤 한계 밖까지 내려가는 바깥 clip 은 한계로 봐요");
        let clip_bot = 323.0;
        let bot = ink_settle_bottom(clip_bot, bot_limit, half, &[(312.0, 323.0)]);
        assert!(bot + 0.01 >= clip_bot, "같은 스크롤 이름표 때문에 clip 아래끝을 깎으면 안 돼요 ({bot})");
        assert!(bot <= bot_limit + half);
    }

    #[test]
    fn ink_bottom_touching_clip_gets_one_pixel_when_limit_allows() {
        let half = 0.5;
        // 백업 기록 베트남어 s0: clip 365, 잉크 아래끝 365, bot_limit 372, 다음 줄 잉크 위끝 367.
        let bot = ink_settle_bottom(365.0, 372.0, half, &[(350.0, 365.0), (367.0, 381.0)]);
        assert!(bot <= 365.0 + half, "다음 줄 위끝 367 과는 1.5px 을 띄워야 해서 1px 을 더하지 않아요 ({bot})");
        assert!(bot <= 372.0 + half);
    }
    #[test]
    fn one_pixel_margin_does_not_reveal_next_line_top() {
        let half = 0.5;
        // 설정 내보내기: 현재 줄 잉크 아래끝에 1px 을 더하면 다음 줄 윗머리에 닿는다.
        let bot = ink_settle_bottom(348.0, 360.0, half, &[(334.0, 348.0), (350.0, 362.0)]);
        assert!(bot <= 348.0 + half, "다음 줄 윗머리가 들어오게 늘리면 안 돼요 ({bot})");
        let room = ink_settle_bottom(365.0, 372.0, half, &[(350.0, 365.0), (368.0, 381.0)]);
        assert!(room + 0.01 >= 366.0, "다음 줄까지 1.5px 이상 있으면 1px 여유를 줘요 ({room})");
    }


    #[test]
    fn accent_ink_above_clip_does_not_hide_row_that_starts_inside() {
        assert!(!top_ink_hides_row(330, 329), "칸 안에서 시작하는 줄의 윗잉크만 넘으면 숨기지 않아요");
        assert!(top_ink_hides_row(320, 329), "줄 자체가 위끝을 가로지르면 숨겨요");
    }

    #[test]
    fn bottom_ink_below_logical_row_is_inside_clip_when_limit_allows() {
        let half = 0.5;
        let pane_bot = 390.0;
        let bot_limit = 400.0;
        let logical = row(376.0, 390.0);
        let ink = row(377.0, 393.0);
        let clip = dialog_bottom_clip(pane_bot, bot_limit, half, &[logical, ink]);
        assert!(clip + 0.01 >= ink.bottom(), "아래 성조 잉크까지 보여야 해요 ({clip})");
    }

    #[test]
    fn nested_scroll_stays_above_outer_note_at_any_scale() {
        // 백업 기록 베트남어 150% up3: 잉크 맞춤이 안쪽 clip 위끝(91.84)을 91.33 으로 올려,
        // 바깥 clip 위끝 91.84 보다 위로 갔다. 그 뒤 단계가 안쪽 아래끝을 319.34 까지 넓혀
        // 안쪽 줄 283.34-299.34 이 바깥 안내 윗끝 291.34 위에 겹쳤다.
        // 기억한 한계로 되돌리고, 한계를 가로지르는 줄은 그 줄 위에서 가린다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let half = 0.5 / ppp;
            let k = ppp;
            let note_top = 291.34 * k / 1.5;
            let inner = Rect::from_min_max(egui::pos2(13.0, 91.33), egui::pos2(527.0, 319.34 * k / 1.5));
            let rows = [
                row(251.34 * k / 1.5, 267.34 * k / 1.5),
                row(283.34 * k / 1.5, 299.34 * k / 1.5),
                row(note_top, note_top + 14.0),
            ];
            let bot = nested_limit_bottom(inner, note_top, half, &rows);
            assert!(bot <= rows[1].top() + half, "배율 {ppp}: 안내를 가로지르는 안쪽 줄은 그 줄 위에서 가려야 해요 ({bot})", );
            assert!(bot + half >= rows[0].bottom(), "배율 {ppp}: 한계 안에 다 들어온 앞 줄은 남아야 해요 ({bot})");
            assert!(bot <= note_top + half, "배율 {ppp}: 바깥 안내 윗끝을 넘기면 안 돼요 ({bot})");

            // 한계 바로 아래에서 끝나는 안쪽 줄은 온전히 보인다.
            let fits = row(note_top - 20.0, note_top - 2.0);
            let shown = nested_limit_bottom(inner, note_top, half, &[fits]);
            assert!(shown + half >= fits.bottom(), "배율 {ppp}: 한계 안의 줄은 온전히 보여야 해요 ({shown})");
            assert!(shown <= note_top + half);
        }
    }

    #[test]
    fn ink_settle_bottom_hides_chained_crossing_ink_at_any_scale() {
        // 설정 내보내기 스페인어 225% mid: 오른쪽 열(Activado) 잉크가 한계를 넘어 위끝으로 올렸을 때,
        // 그 자리가 왼쪽 열(Confirmar la contraseña dos) 잉크 안을 가로지르면 왼쪽 줄도 함께 가려 반잘림을 남기지 않는다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let half = 0.5 / ppp;
            let k = ppp / 2.25;
            let prev = (278.67 * k, 289.33 * k);
            let left_row = (304.44 * k, 315.56 * k);
            let right_row = (313.33 * k, 324.00 * k);
            let limit = 319.16 * k;
            let bot = ink_settle_bottom(324.00 * k, limit, half, &[prev, left_row, right_row]);
            assert!(bot <= left_row.0 + half, "배율 {ppp}: 가린 자리가 다른 줄 잉크를 가로지르면 그 줄 위에서 가려야 해요 ({bot})");
            assert!(bot >= prev.1 - half, "배율 {ppp}: 온전한 앞 줄은 남아야 해요 ({bot})");
        }
    }

    #[test]
    fn up_part_top_picks_topmost_item_on_same_row_at_any_scale() {
        // 예약 폼 암호 켜기(fr/es/pt/id 225% up3): 같은 줄에 키 큰 토글(h=24)과 키 작은 글자·아이콘이 함께 걸릴 때
        // 가장 위쪽(토글 윗끝)을 골라야 토글이 위끝 밖으로 밀려 통째로 가려지지 않는다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let eps = 0.5 / ppp;
            let vp_top = 85.28;
            let toggle = row(80.17, 104.17);
            let label = row(83.95, 100.39);
            let info = row(84.50, 98.28);
            let top = up_part_top(vp_top, eps, &[info, label, toggle]);
            assert_eq!(top, Some(toggle.top()), "배율 {ppp}: 같은 줄에서 가장 위쪽 항목(토글)을 골라야 해요");
        }
    }

    #[test]
    fn inner_clip_without_outer_rows_below_stays_inside_own_bottom_at_any_scale() {
        // 진단 정보 미리 보기 회색 프레임(ja 225% mid): 아래에 바깥 글·단추가 없어도
        // 안쪽 스크롤을 감싸는 보이는 Frame 상자가 new_bot 위에서 끝나면 안쪽 아래끝 안에 가둔다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let half = 0.5 / ppp;
            let frame_box = Rect::from_min_max(egui::pos2(28.88, 187.56), egui::pos2(511.0, 289.78));
            let inner_clip = Rect::from_min_max(egui::pos2(39.88, 195.56), egui::pos2(480.81, 281.78));
            let lim = enclosing_box_limit(inner_clip, 315.56, half, &[frame_box]);
            assert_eq!(lim, Some(inner_clip.max.y), "배율 {ppp}: 감싸는 프레임 안쪽 아래끝을 상한으로 돌려줘야 해요");

            let r_in = row(250.0, 265.0);
            let r_cross = row(277.38, 292.51);
            let bot = nested_limit_bottom(inner_clip, lim.unwrap(), half, &[r_in, r_cross]);
            assert!(bot <= r_cross.top() + half, "배율 {ppp}: 프레임 아래끝을 가로지르는 줄은 그 줄 위에서 가려야 해요 ({bot})");
            assert!(bot + half >= r_in.bottom(), "배율 {ppp}: 프레임 안쪽 줄은 남아야 해요 ({bot})");
        }
    }

    #[test]
    fn top_ink_clip_clears_previous_row_tail_without_touching_next_at_any_scale() {
        // 진단 정보 미리 보기(ja/de 225% end·up3): 위끝을 가로지르거나 맞닿은 이전 줄 잉크 아래끝 너머(+1px)까지
        // 위끝을 내려 잔해가 남지 않게 하되, 다음 줄 잉크 위끝은 넘지 않는다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let ct = (195.56 * ppp).round() as i32;
            let pane_top = (85.28 * ppp).round() as i32;
            let prev_it = ct - (10.0 * ppp).round() as i32;
            let prev_ib = ct + (6.0 * ppp).round() as i32;
            let prev_lt = prev_it - 2;
            let next_it = prev_ib + (4.0 * ppp).round().max(2.0) as i32;
            let next_ib = next_it + (14.0 * ppp).round() as i32;
            let nt = top_ink_clip_px(ct, pane_top, &[(prev_it, prev_ib, prev_lt), (next_it, next_ib, next_it - 1)]);
            assert!(nt > prev_ib, "배율 {ppp}: 이전 줄 잉크 꼬리가 남지 않게 아랫끝 너머로 내려야 해요 ({nt} <= {prev_ib})");
            assert!(nt <= next_it, "배율 {ppp}: 다음 줄 잉크 위끝을 침범하면 안 돼요 ({nt} > {next_it})");

            // 이전 줄 잉크가 위끝에 딱 맞닿아도(+0px) 다음 줄을 침범하지 않는 선에서 1px 정리한다.
            let touch_nt = top_ink_clip_px(ct, pane_top, &[(prev_it, ct, prev_lt), (ct + 3, ct + 17, ct + 2)]);
            assert_eq!(touch_nt, ct + 1, "배율 {ppp}: 위끝에 맞닿은 이전 줄 잉크 꼬리도 1px 정리해야 해요");
        }
    }

    #[test]
    fn orphan_inner_scrollbar_stump_is_hidden_at_all_scales() {
        // 백신 검사 결과(avscan) 등 중첩 스크롤이 바닥 경계에서 0줄만 남을 때 9px(4pt) 손잡이 조각만 남지 않게 숨긴다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let half = 0.5 / ppp;
            let vp = Rect::from_min_max(egui::pos2(16.0, 88.0), egui::pos2(524.0, 328.0));
            let clip_stump = Rect::from_min_max(egui::pos2(16.0, 88.0), egui::pos2(524.0, 320.5));
            // 안쪽 스크롤 손잡이의 오른쪽 변은 바깥 뷰포트 오른쪽 변(vp.right)에 맞닿을 수 있다.
            let inner_bar = Rect::from_min_max(egui::pos2(518.0, 316.5), egui::pos2(524.0, 360.0));
            assert!(
                is_orphan_inner_scrollbar_stump(inner_bar, clip_stump, vp, half, &[]),
                "배율 {ppp}: 보이는 줄 없이 4pt 조각만 남은 안쪽 스크롤 손잡이는 숨겨야 해요"
            );
            let clip_stump_18 = Rect::from_min_max(egui::pos2(16.0, 88.0), egui::pos2(524.0, 334.5));
            assert!(
                is_orphan_inner_scrollbar_stump(inner_bar, clip_stump_18, vp, half, &[]),
                "배율 {ppp}: 보이는 줄 없이 18pt 조각만 남은 안쪽 스크롤 손잡이도 숨겨야 해요"
            );
            // 보이는 줄이 하나라도 있으면 숨기지 않는다.
            let clip_with_row = Rect::from_min_max(egui::pos2(16.0, 88.0), egui::pos2(524.0, 338.0));
            let vis_row = Rect::from_min_max(egui::pos2(20.0, 317.0), egui::pos2(480.0, 335.0));
            assert!(
                !is_orphan_inner_scrollbar_stump(inner_bar, clip_with_row, vp, half, &[vis_row]),
                "배율 {ppp}: 보이는 줄이 있는 안쪽 스크롤 손잡이는 유지해야 해요"
            );
            // 바깥 스크롤 막대는 절대 숨기지 않는다.
            let outer_bar = Rect::from_min_max(egui::pos2(528.0, 316.5), egui::pos2(534.0, 360.0));
            assert!(
                !is_orphan_inner_scrollbar_stump(outer_bar, clip_stump, vp, half, &[]),
                "배율 {ppp}: 바깥 스크롤 막대는 숨기면 안 돼요"
            );
        }
    }

    #[test]
    fn orphaned_indented_subline_hidden_with_parent_at_all_scales() {
        // 주의할 파일(riskydetails zh-Hans/zh-Hant 225% up3/mid/end): 파일명이 위끝에서 가려지면
        // 이어지는 들여쓰기 설명 줄('   - 指令碼')도 함께 숨겨 다음 파일명부터 깔끔하게 시작한다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let p = |v: f32| (v * ppp).round() as i32;
            let ct = p(120.0);
            let rows = [
                (20.0, p(100.0), p(116.0)), // 숨겨진 파일명
                (34.0, p(124.0), p(138.0)), // 홀로 남은 들여쓰기 설명 줄
                (20.0, p(148.0), p(164.0)), // 다음 파일명
                (34.0, p(172.0), p(186.0)), // 다음 설명 줄
            ];
            let nt = hide_orphaned_indented_sublines_px(ct, &rows);
            assert!(nt > p(138.0), "배율 {ppp}: 홀로 남은 들여쓰기 설명 줄은 숨겨야 해요 ({nt})");
            assert!(nt <= p(148.0), "배율 {ppp}: 다음 파일명은 침범하면 안 돼요 ({nt})");

            // 부모 파일명이 완전히 스크롤돼 PaintList 에서 빠진 경우(first_vis == 0)에도 홀로 남은 설명 줄을 숨긴다.
            let culled = [
                (34.0, p(124.0), p(138.0)), // 홀로 남은 들여쓰기 설명 줄
                (20.0, p(148.0), p(164.0)), // 다음 파일명
                (34.0, p(172.0), p(186.0)), // 다음 설명 줄
            ];
            let nt_culled = hide_orphaned_indented_sublines_px(ct, &culled);
            assert!(nt_culled > p(138.0) && nt_culled <= p(148.0), "배율 {ppp}: 부모가 생략된 홀로 남은 설명 줄도 숨겨야 해요 ({nt_culled})");

            // 파일명이 2줄로 감겨 2번째 파일명 줄이 아직 보이는 경우(들여쓰기 없음)에는 숨기지 않는다.
            let wrapped = [
                (20.0, p(100.0), p(116.0)), // 파일명 1줄
                (20.0, p(120.0), p(136.0)), // 파일명 2줄 (들여쓰기 없음)
                (34.0, p(144.0), p(158.0)), // 설명 줄
                (20.0, p(168.0), p(184.0)), // 다음 파일명
            ];
            assert_eq!(
                hide_orphaned_indented_sublines_px(ct, &wrapped),
                ct,
                "배율 {ppp}: 감긴 파일명 2번째 줄은 숨기면 안 돼요"
            );

            // 접기 구역(CollapsingHeader)처럼 여러 줄이 계속 들여쓰기된 목록은 숨기지 않는다.
            let section = [
                (20.0, p(100.0), p(116.0)), // 구역 제목
                (38.0, p(124.0), p(140.0)), // 항목 1
                (38.0, p(148.0), p(164.0)), // 항목 2
                (38.0, p(172.0), p(188.0)), // 항목 3
                (38.0, p(196.0), p(212.0)), // 항목 4
            ];
            assert_eq!(
                hide_orphaned_indented_sublines_px(ct, &section),
                ct,
                "배율 {ppp}: 여러 줄이 계속 들여쓰기된 구역 목록은 숨기면 안 돼요"
            );
        }
    }

    #[test]
    fn previous_section_vline_tail_clipped_without_hiding_current_section_at_all_scales() {
        // 비교 결과(comparediff 12언어 mid/end): 이전 CollapsingHeader 세로선 꼬리만 클립 위끝 아래~다음 구역 제목 위에
        // 남으면 꼬리를 지우고, 현재 구역의 정상 세로선은 절대 지우지 않는다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let p = |v: f32| (v * ppp).round() as i32;
            let ct = p(100.0);
            let tail_top = p(40.0);
            let tail_bot = p(105.0);
            let next_title_top = p(114.0);
            let nt = top_vline_tail_clip_px(ct, Some(next_title_top), &[(tail_top, tail_bot)]);
            assert!(nt > tail_bot, "배율 {ppp}: 이전 구역 세로선 꼬리는 완전히 가려야 해요 ({nt} <= {tail_bot})");
            assert!(nt <= next_title_top, "배율 {ppp}: 다음 구역 제목을 침범하면 안 돼요 ({nt} > {next_title_top})");

            // 현재 구역의 세로선은 다음 보이는 글자 줄 아래까지 이어지므로 건드리지 않는다.
            let cur_line_bot = p(240.0);
            assert_eq!(
                top_vline_tail_clip_px(ct, Some(next_title_top), &[(tail_top, cur_line_bot)]),
                ct,
                "배율 {ppp}: 현재 구역의 정상 세로선은 유지해야 해요"
            );
        }
    }

    #[test]
    fn bottom_clip_restored_when_hidden_ink_fits_above_separator_at_all_scales() {
        // 백신 검사 한국어 225%: 논리 줄 아래끝이 구분선 한계를 조금 넘어 첫 줄이 통째로 숨겨졌지만,
        // 실제 잉크 아래끝은 한계 안이라 그 잉크까지 클립을 되돌려 첫 줄이 보여야 한다.
        for ppp in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25] {
            let half = 0.5 / ppp;
            let limit = 326.56;
            let clip_bot = 311.6;
            let ink_top = 312.4;
            let ink_bot = 326.22;
            let got = restore_bottom_clip_if_ink_fits(clip_bot, limit, half, ppp, &[(ink_top, ink_bot)]);
            let want = (ink_bot + 1.0 / ppp).min(limit);
            assert!((got - want).abs() < 0.02, "배율 {ppp}: 한계 안에 들어간 잉크까지 클립을 되돌려야 해요 ({got} != {want})");
            assert!(got + 0.01 >= ink_bot, "배율 {ppp}: 되돌린 클립이 잉크 아래끝을 덮어야 해요 ({got} < {ink_bot})");
            assert!(got <= limit + 0.01, "배율 {ppp}: 되돌린 클립이 구분선 한계를 넘으면 안 돼요 ({got} > {limit})");

            // 잉크 아래끝이 한계를 넘으면 숨긴 줄을 다시 열지 않는다.
            let over = restore_bottom_clip_if_ink_fits(clip_bot, limit, half, ppp, &[(ink_top, limit + 2.0)]);
            assert!((over - clip_bot).abs() < 0.02, "배율 {ppp}: 한계를 넘는 잉크는 클립을 되돌리면 안 돼요 ({over})");

            // 이미 보이는 줄의 잉크가 클립 안에 있으면 클립을 더 늘리지 않는다.
            let inside = restore_bottom_clip_if_ink_fits(330.0, 340.0, half, ppp, &[(300.0, 316.0)]);
            assert!((inside - 330.0).abs() < 0.02, "배율 {ppp}: 이미 보이는 줄 때문에 클립을 바꾸면 안 돼요 ({inside})");
        }
    }

}
