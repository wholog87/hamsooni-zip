//! 귀여운 파스텔 + 애플 느낌(큰 둥근 모서리, 여백) + 윈도우 11 플루언트(부드러운 중립 배경, 얇은 테두리).
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle, Visuals,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub subtext: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub hover: Color32,
    pub button: Color32,
    pub stripe: Color32,
    pub danger: Color32,
    pub ok: Color32,
    pub folder: Color32,
}

use hamsooni_zip::settings::ThemeColor;
use std::sync::atomic::{AtomicU8, Ordering};

/// 지금 쓰는 테마 색 (화면 어디서나 Palette::get 으로 같은 색을 얻게 전역으로 둔다)
static THEME: AtomicU8 = AtomicU8::new(0);

pub fn set_color(t: ThemeColor) {
    THEME.store(ThemeColor::ALL.iter().position(|x| *x == t).unwrap_or(0) as u8, Ordering::Relaxed);
}

pub fn color() -> ThemeColor {
    ThemeColor::ALL[(THEME.load(Ordering::Relaxed) as usize).min(4)]
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// (bg, card, border, text, subtext, accent, hover, button, stripe)
type Base = (Color32, Color32, Color32, Color32, Color32, Color32, Color32, Color32, Color32);

fn base(t: ThemeColor, dark: bool) -> Base {
    use ThemeColor::*;
    match (t, dark) {
        (Pink, false) => (c(247, 244, 249), Color32::WHITE, c(232, 226, 238), c(44, 38, 52), c(112, 102, 126), c(236, 100, 152), c(252, 232, 241), c(241, 236, 246), c(251, 249, 253)),
        (Pink, true) => (c(30, 27, 34), c(40, 36, 46), c(62, 56, 72), c(240, 236, 244), c(176, 168, 188), c(255, 150, 186), c(58, 52, 68), c(52, 47, 62), c(35, 32, 41)),
        // 블루: 밝게에서도 바탕이 하늘빛이라 화이트와 한눈에 구분됨 (네이비·라이트 블루를 합침)
        (Blue, false) => (c(228, 238, 252), Color32::WHITE, c(196, 216, 242), c(22, 38, 66), c(72, 92, 124), c(30, 94, 200), c(214, 229, 250), c(220, 233, 250), c(242, 247, 255)),
        (Blue, true) => (c(18, 24, 40), c(26, 34, 54), c(48, 60, 88), c(234, 238, 248), c(164, 176, 204), c(132, 166, 238), c(40, 52, 80), c(36, 46, 70), c(22, 29, 47)),
        // 연두: 밝게는 연한 연두 바탕 + 진한 초록 강조, 어둡게는 짙은 숲색 바탕 + 밝은 연두 강조
        (Green, false) => (c(236, 247, 226), Color32::WHITE, c(204, 228, 186), c(26, 44, 22), c(78, 100, 70), c(60, 126, 22), c(222, 242, 206), c(226, 242, 212), c(245, 251, 240)),
        (Green, true) => (c(19, 29, 17), c(27, 40, 24), c(52, 74, 44), c(234, 244, 228), c(166, 192, 154), c(156, 214, 96), c(42, 60, 36), c(37, 54, 33), c(23, 35, 21)),
        (White, false) => (c(246, 246, 246), Color32::WHITE, c(226, 226, 226), c(34, 34, 34), c(104, 104, 104), c(82, 90, 104), c(236, 236, 238), c(240, 240, 240), c(250, 250, 250)),
        (White, true) => (c(28, 28, 30), c(38, 38, 40), c(60, 60, 64), c(240, 240, 240), c(170, 170, 176), c(206, 210, 218), c(52, 52, 56), c(48, 48, 52), c(33, 33, 35)),
        (Burgundy, false) => (c(249, 243, 244), Color32::WHITE, c(238, 222, 226), c(52, 30, 36), c(124, 98, 106), c(140, 36, 62), c(247, 228, 233), c(243, 234, 237), c(252, 248, 249)),
        (Burgundy, true) => (c(34, 20, 24), c(46, 28, 33), c(78, 48, 56), c(246, 234, 237), c(196, 166, 174), c(236, 126, 156), c(66, 40, 48), c(58, 36, 42), c(40, 24, 28)),
    }
}

impl Palette {
    pub fn of(dark: bool) -> Self {
        Self::of_theme(color(), dark)
    }
    pub fn of_theme(t: ThemeColor, dark: bool) -> Self {
        let (bg, card, border, text, subtext, accent, hover, button, stripe) = base(t, dark);
        let [r, g, b, _] = accent.to_array();
        Palette {
            dark,
            bg,
            card,
            border,
            text,
            subtext,
            accent,
            accent_soft: Color32::from_rgba_unmultiplied(r, g, b, if dark { 56 } else { 52 }),
            hover,
            button,
            stripe,
            danger: if dark { c(255, 120, 128) } else { c(196, 40, 62) },
            ok: if dark { c(120, 214, 160) } else { c(32, 128, 80) },
            folder: if dark { c(255, 205, 120) } else { c(244, 178, 70) },
        }
    }
    /// 주 버튼 글자색: 강조색 위에서 더 잘 읽히는 쪽(흰색/진한 색)
    pub fn on_accent(&self) -> Color32 {
        if contrast(Color32::WHITE, self.accent) >= contrast(c(24, 20, 28), self.accent) { Color32::WHITE } else { c(24, 20, 28) }
    }
    pub fn get(ui: &egui::Ui) -> Self {
        Self::of(ui.visuals().dark_mode)
    }
    /// 사용 안 함 단추·글자 색. 단추·카드 바탕 모두에서 본문 대비 4.5:1 이상.
    pub fn disabled_text(&self) -> Color32 {
        meet_contrast(self.subtext, &[self.button, self.card], 4.5)
    }
}

fn lum(c: Color32) -> f64 {
    let f = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// WCAG 대비율 (1~21)
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let (x, y) = (lum(a), lum(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

fn mix_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    c(
        (a.r() as f32 * u + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * u + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * u + b.b() as f32 * t).round() as u8,
    )
}

/// `start` 에서 검정 또는 흰색 쪽으로 옮겨, 모든 `bgs` 위에서 대비가 `min` 이상이 되는 가장 가까운 색.
fn meet_contrast(start: Color32, bgs: &[Color32], min: f64) -> Color32 {
    if bgs.iter().all(|&bg| contrast(start, bg) >= min) {
        return start;
    }
    let bg_lum = bgs.iter().map(|bg| lum(*bg)).sum::<f64>() / bgs.len().max(1) as f64;
    let target = if bg_lum < 0.5 { Color32::WHITE } else { Color32::BLACK };
    if !bgs.iter().all(|&bg| contrast(target, bg) >= min) {
        let black = bgs.iter().map(|&bg| contrast(Color32::BLACK, bg)).fold(f64::INFINITY, f64::min);
        let white = bgs.iter().map(|&bg| contrast(Color32::WHITE, bg)).fold(f64::INFINITY, f64::min);
        return if black >= white { Color32::BLACK } else { Color32::WHITE };
    }
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut best = target;
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        let col = mix_rgb(start, target, mid);
        if bgs.iter().all(|&bg| contrast(col, bg) >= min) {
            best = col;
            hi = mid;
        } else {
            lo = mid;
        }
    }
    best
}

static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
    // egui 는 밝은/어두운 모양마다 따로 스타일을 가진다. 시작 직후엔 시스템 모양을 아직 몰라 '어두운' 쪽에 스타일이 써지고
    // 실제로는 '밝은' 쪽이 쓰이는 일이 있어(간격·글자 선택 설정이 빠짐), 지금 쓸 모양을 먼저 못박고 스타일을 쓴다.
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let p = Palette::of(dark);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.override_text_color = Some(p.text);
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = p.button; // 입력창 배경
    v.faint_bg_color = p.stripe;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.window_corner_radius = CornerRadius::same(16);
    let r = CornerRadius::same(10);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.bg_fill = p.button;
    w.inactive.weak_bg_fill = p.button;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.open.bg_fill = p.hover;
    w.open.weak_bg_fill = p.hover;
    for x in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        x.corner_radius = r;
    }
    // 기본 0.5 투명도는 사용 안 함 글자 대비를 4.5 아래로 떨어뜨린다. 글자색은 disabled_text 로 따로 둔다.
    v.disabled_alpha = 1.0;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.window_margin = Margin::same(16);
        s.interaction.selectable_labels = false; // 라벨이 행 클릭을 가로채지 않게
        // 글자 크기 설정(작게·보통·크게) × 윈도우 「텍스트 크게」. 창 크기는 그대로, 글자만
        let k = font_scale();
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(20.0 * k));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0 * k));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0 * k));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0 * k));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.0 * k));
        s.spacing.interact_size.y = 30.0 * k.max(1.0);
    });
}

/// 한글 글꼴: exe 에 넣지 않고(용량 절약) 윈도우 글꼴을 실행 시 읽는다.
/// 맑은 고딕 → 굴림 → 바탕 → Segoe UI → 다른 CJK. 하나도 없으면 egui 기본으로 그리고 멈추지 않는다.
static FONT_SIZE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

/// 0 작게 · 1 보통 · 2 크게
pub fn set_font_size(v: u8) {
    FONT_SIZE.store(v.min(2), std::sync::atomic::Ordering::Relaxed);
}

/// 윈도우 「텍스트 크게」(1.0~2.25). 천 배 정수로 저장.
static TEXT_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);

pub fn set_text_scale(v: f32) {
    let v = v.clamp(1.0, 2.25);
    TEXT_SCALE.store((v * 1000.0).round() as u32, std::sync::atomic::Ordering::Relaxed);
}

pub fn text_scale() -> f32 {
    TEXT_SCALE.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0
}

/// `HZ_TEXT_SCALE`(배율)이 있으면 그걸 쓰고, 없으면 윈도우 접근성 「텍스트 크게」 값(퍼센트)을 읽는다.
pub fn refresh_text_scale() {
    set_text_scale(read_os_text_scale());
}

fn read_os_text_scale() -> f32 {
    if let Ok(s) = std::env::var("HZ_TEXT_SCALE") {
        if let Ok(v) = s.trim().parse::<f32>() {
            return v;
        }
    }
    hamsooni_zip::desktop::windows_text_scale_factor()
}

/// 값이 바뀌었으면 스타일을 다시 입히고 true.
pub fn sync_text_scale(ctx: &egui::Context, dark: bool) -> bool {
    let old = text_scale();
    refresh_text_scale();
    if (text_scale() - old).abs() < 0.0005 {
        return false;
    }
    apply(ctx, dark);
    true
}

/// 글자 크기 설정 × 윈도우 「텍스트 크게」 (0.88~2.25). 글자가 커진 만큼 창 칸이 모자라는지 알아볼 때 쓴다.
pub fn font_scale() -> f32 {
    let app = [0.88, 1.0, 1.15][FONT_SIZE.load(std::sync::atomic::Ordering::Relaxed) as usize];
    (app * text_scale()).clamp(0.88, 2.25)
}



/// 화면 언어를 앞에, 없는 글꼴을 대비한 나머지 글자(이모지·태국·인도·CJK)를 뒤에.
/// 파일은 있으면 쓰고 없으면 건너뛴다 (LTSC/N 에서 선택 글꼴이 없을 때).
/// 경로 표시 전용 글꼴 가족. 라틴 글꼴을 앞에 두어 `\` 가 역슬래시로 보이게 함 (맑은 고딕은 ₩ 모양).
pub const PATH_FAMILY_NAME: &str = "hz-path";

pub fn path_family() -> FontFamily {
    FontFamily::Name(PATH_FAMILY_NAME.into())
}

fn fill_text_families(fonts: &mut FontDefinitions, order: &[String]) {
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    for (i, k) in order.iter().enumerate() {
        prop.insert(i, k.clone());
    }
    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    for k in order {
        mono.push(k.clone());
    }
    let mut path_order: Vec<String> = order.to_vec();
    if let Some(i) = path_order.iter().position(|k| k == "latin") {
        let lat = path_order.remove(i);
        path_order.insert(0, lat);
    }
    let path = fonts.families.entry(path_family()).or_default();
    for (i, k) in path_order.iter().enumerate() {
        path.insert(i, k.clone());
    }
}

fn font_chain(lang: &str) -> Vec<(&'static str, &'static [(&'static str, u32)])> {
    // (파일, TTC 안 글꼴 번호). 일본어는 「Yu Gothic UI」(1번) — 글자 높이·기준선이 맑은 고딕·Segoe UI 와 같아서
    // 섞여 나와도 줄이 어긋나지 않는다 (0번 Yu Gothic 은 기준선이 달라 한글·버튼 글자가 위아래로 틀어짐).
    const KR: &[(&str, u32)] = &[("malgun.ttf", 0), ("malgunsl.ttf", 0), ("gulim.ttc", 0), ("batang.ttc", 0)];
    const LATIN: &[(&str, u32)] = &[("segoeui.ttf", 0), ("tahoma.ttf", 0), ("arial.ttf", 0)];
    const SC: &[(&str, u32)] = &[("msyh.ttc", 0), ("msyh.ttf", 0), ("simsun.ttc", 0), ("simhei.ttf", 0)];
    const TC: &[(&str, u32)] = &[("msjh.ttc", 0), ("msjh.ttf", 0), ("mingliu.ttc", 0), ("mingliub.ttc", 0)];
    const JA: &[(&str, u32)] = &[("YuGothR.ttc", 1), ("YuGothM.ttc", 1), ("meiryo.ttc", 2), ("msgothic.ttc", 0)];
    const EMOJI: &[(&str, u32)] = &[("seguiemj.ttf", 0), ("seguiemj.ttc", 0)];
    const THAI: &[(&str, u32)] = &[("leelawui.ttf", 0), ("leelawad.ttf", 0), ("leelawadeeui.ttf", 0)];
    const INDIC: &[(&str, u32)] = &[("Nirmala.ttc", 0), ("nirmala.ttf", 0), ("NirmalaS.ttf", 0)];
    // 파일 이름에 나오는 나머지 문자: 에티오피아(암하라)·미얀마·티베트·몽골 (기본 글꼴에 없어 네모로 보였음)
    const ETHIOPIC: &[(&str, u32)] = &[("ebrima.ttf", 0)];
    const MYANMAR: &[(&str, u32)] = &[("mmrtext.ttf", 0)];
    const TIBETAN: &[(&str, u32)] = &[("himalaya.ttf", 0)];
    const MONGOLIAN: &[(&str, u32)] = &[("monbaiti.ttf", 0)];
    let files = |k: &str| -> &'static [(&'static str, u32)] {
        match k {
            "kr" => KR,
            "latin" => LATIN,
            "sc" => SC,
            "tc" => TC,
            "ja" => JA,
            "emoji" => EMOJI,
            "thai" => THAI,
            "indic" => INDIC,
            "ethiopic" => ETHIOPIC,
            "myanmar" => MYANMAR,
            "tibetan" => TIBETAN,
            "mongolian" => MONGOLIAN,
            _ => &[],
        }
    };
    let head: &[&str] = match lang {
        "ko" => &["kr", "latin"],
        "zh-Hans" => &["sc", "latin"],
        "zh-Hant" => &["tc", "latin"],
        "ja" => &["ja", "latin"],
        _ => &["latin"],
    };
    // 화면 언어 다음: 이모지·태국·인도, 그 다음 나머지 CJK, 마지막에 드문 문자 (파일 이름·다른 글자). 없는 항목은 나중에 건너뜀.
    const REST: &[&str] = &["emoji", "thai", "indic", "kr", "sc", "tc", "ja", "latin", "ethiopic", "myanmar", "tibetan", "mongolian"];
    let mut out = Vec::with_capacity(REST.len());
    let mut seen = std::collections::HashSet::new();
    for k in head.iter().copied().chain(REST.iter().copied()) {
        if seen.insert(k) {
            let f = files(k);
            if !f.is_empty() {
                out.push((k, f));
            }
        }
    }
    out
}

/// 언어에 맞는 윈도우 글꼴을 앞에 두고, 나머지는 빠진 글자 대신 쓰는 순서로 (exe 에는 글꼴을 넣지 않음).
/// 한국어 맑은 고딕 · 서양어·러시아어·베트남어·아랍·히브리 Segoe UI · 간체 YaHei · 번체 JhengHei · 일본어 Yu Gothic/Meiryo
/// 이모지 Segoe UI Emoji · 태국어 Leelawadee UI · 인도계 Nirmala UI(윈11은 Nirmala.ttc). 없는 글꼴(LTSC/N 선택 설치)은 건너뛰고 다음을 씀.
/// 화면 언어가 시스템 언어와 달라도, 고른 화면 언어 글꼴을 앞에 두고 나머지 글자(파일 이름 포함)는 뒤 글꼴로 메운다.
pub fn install_fonts_for(ctx: &egui::Context, lang: &str) {
    use hamsooni_zip::mem;
    if mem::lab_only("nofont") {
        return;
    }
    let Some(win) = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) else {
        return install_fonts_legacy(ctx, lang);
    };
    let dir = std::path::Path::new(&win).join("Fonts");
    let mut fonts = FontDefinitions::default();
    let mut order = Vec::new();
    for (key, files) in font_chain(lang) {
        for (f, face) in files.iter() {
            let path = dir.join(f);
            let data = match mem::lab("mmapfont").then(|| mem::map_file_static(&path)).flatten() {
                Some(s) => Some(FontData::from_static(s)),
                None if path.is_file() => std::fs::read(&path).ok().map(FontData::from_owned),
                None => None,
            };
            if let Some(mut d) = data {
                d.index = *face;
                fonts.font_data.insert((*key).into(), Arc::new(d));
                order.push((*key).to_string());
                break;
            }
        }
    }
    if order.is_empty() {
        return install_fonts_legacy(ctx, lang);
    }
    fill_text_families(&mut fonts, &order);
    ctx.set_fonts(fonts);
}

fn install_fonts_legacy(ctx: &egui::Context, lang: &str) {
    use hamsooni_zip::mem;
    if mem::lab_only("nofont") {
        return; // (측정 전용: 한글 글꼴 없이 기준선 측정)
    }
    // 윈도우 Fonts 가 없거나(리눅스 개발·검사) 비어 있으면, 있는 시스템 글꼴만 여러 벌 불러 파일 이름 글자를 메움.
    // exe 에는 글꼴을 넣지 않는다. 없는 파일은 건너뛴다.
    let mut fonts = FontDefinitions::default();
    let mut order = Vec::new();
    let try_files = |files: &[&str]| -> Option<FontData> {
        for f in files {
            let path = std::path::Path::new(f);
            let data = match mem::lab("mmapfont").then(|| mem::map_file_static(path)).flatten() {
                Some(s) => Some(FontData::from_static(s)),
                None => std::fs::read(path).ok().map(FontData::from_owned),
            };
            if let Some(d) = data {
                return Some(d);
            }
        }
        None
    };
    // (가족 이름, 후보 파일). 윈도우 Fonts 경로는 WINDIR 이 있을 때만 앞에 붙임.
    let windir = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot"));
    let group_files: &[(&str, &[&str])] = &[
        ("kr", &["/usr/share/fonts/truetype/nanum/NanumGothic.ttf", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]),
        ("latin", &["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf"]),
        ("emoji", &["/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"]),
        ("thai", &["/usr/share/fonts/truetype/sand-box/google/Kodchasan/Kodchasan-Regular.ttf", "/usr/share/fonts/truetype/sand-box/google/Krub/Krub-Regular.ttf"]),
        ("indic", &["/usr/share/fonts/truetype/sand-box/google/Noto Sans Devanagari/NotoSansDevanagari-VariableFont_wdth,wght.ttf"]),
        ("arab", &["/usr/share/fonts/truetype/sand-box/google/Noto Sans Arabic/NotoSansArabic-VariableFont_wdth,wght.ttf", "/usr/share/fonts/truetype/sand-box/google/Noto Naskh Arabic/NotoNaskhArabic-VariableFont_wght.ttf"]),
        ("hebrew", &["/usr/share/fonts/truetype/sand-box/google/IBM Plex Sans Hebrew/IBMPlexSansHebrew-Regular.ttf"]),
        ("sc", &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]),
        ("ja", &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]),
        ("tc", &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]),
    ];
    // 화면 언어 가족을 앞에. 윈도우 글꼴 이름은 있을 때만 앞에 붙이고, 리눅스 목록으로 메움.
    let chain = font_chain(lang);
    let mut keys: Vec<&str> = chain.iter().map(|(k, _)| *k).collect();
    for (k, _) in group_files {
        if !keys.contains(k) {
            keys.push(*k);
        }
    }
    for key in keys {
        let mut files: Vec<String> = Vec::new();
        if let Some(w) = windir.as_ref() {
            let dir = std::path::Path::new(w).join("Fonts");
            if let Some((_, win_files)) = chain.iter().find(|(k, _)| *k == key) {
                for (f, _) in *win_files {
                    files.push(dir.join(f).display().to_string());
                }
            }
        }
        if let Some((_, linux)) = group_files.iter().find(|(k, _)| *k == key) {
            for f in *linux {
                files.push((*f).to_string());
            }
        }
        let refs: Vec<&str> = files.iter().map(|s| s.as_str()).collect();
        if let Some(d) = try_files(&refs) {
            fonts.font_data.insert(key.to_string(), Arc::new(d));
            order.push(key.to_string());
        }
    }
    if order.is_empty() {
        return;
    }
    fill_text_families(&mut fonts, &order);
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static SCALE_TEST_LOCK: Mutex<()> = Mutex::new(());

    struct TextScaleTestGuard {
        // 같은 실행 파일의 화면 시험(HZ_TEXT_SCALE 을 프레임마다 읽음)과 겹치지 않게 화면 시험의 env_lock 도 함께 잡는다 (먼저 env_lock, 다음 SCALE_TEST_LOCK)
        _env: Box<dyn std::any::Any>,
        _lock: std::sync::MutexGuard<'static, ()>,
        font: u8,
        scale: u32,
        env: Option<String>,
    }

    impl TextScaleTestGuard {
        fn lock() -> Self {
            let e: Box<dyn std::any::Any> = Box::new(crate::app::state_tests::env_lock());
            let g = SCALE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let env = std::env::var("HZ_TEXT_SCALE").ok();
            Self {
                _env: e,
                font: FONT_SIZE.load(std::sync::atomic::Ordering::Relaxed),
                scale: TEXT_SCALE.load(std::sync::atomic::Ordering::Relaxed),
                env,
                _lock: g,
            }
        }
    }

    impl Drop for TextScaleTestGuard {
        fn drop(&mut self) {
            FONT_SIZE.store(self.font, std::sync::atomic::Ordering::Relaxed);
            TEXT_SCALE.store(self.scale, std::sync::atomic::Ordering::Relaxed);
            match &self.env {
                Some(v) => std::env::set_var("HZ_TEXT_SCALE", v),
                None => std::env::remove_var("HZ_TEXT_SCALE"),
            }
        }
    }

    /// 다섯 테마 × 밝게/어둡게: 본문 4.5:1 이상, 흐린 글자·강조색 글자 3:1 이상, 주 버튼 글자 3:1 이상
    #[test]
    fn every_theme_is_readable() {
        let mut bad = Vec::new();
        for t in ThemeColor::ALL {
            for dark in [false, true] {
                let p = Palette::of_theme(t, dark);
                let name = format!("{:?}/{}", t, if dark { "dark" } else { "light" });
                for (what, fg, bg, min) in [
                    ("text/bg", p.text, p.bg, 7.0),
                    ("text/card", p.text, p.card, 7.0),
                    ("text/button", p.text, p.button, 4.5),
                    ("text/hover", p.text, p.hover, 4.5),
                    ("subtext/card", p.subtext, p.card, 4.5),
                    ("subtext/bg", p.subtext, p.bg, 4.5),
                    ("accent/card", p.accent, p.card, 3.0),
                    ("danger/card", p.danger, p.card, 4.5),
                    ("button-label", p.on_accent(), p.accent, 4.5),
                ] {
                    let r = contrast(fg, bg);
                    if r < min {
                        bad.push(format!("{name} {what} = {r:.2} < {min}"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn disabled_text_meets_aa_on_button_and_card() {
        let mut bad = Vec::new();
        for t in ThemeColor::ALL {
            for dark in [false, true] {
                let p = Palette::of_theme(t, dark);
                let name = format!("{:?}/{}", t, if dark { "dark" } else { "light" });
                let d = p.disabled_text();
                for (what, bg) in [("button", p.button), ("card", p.card)] {
                    let r = contrast(d, bg);
                    if r < 4.5 {
                        bad.push(format!("{name} disabled_text/{what} = {r:.2} < 4.5 (fg={d:?} bg={bg:?})"));
                    }
                }
                // 켜진 본문 색과는 달라야 사용 안 함이 눈에 띈다
                if d == p.text {
                    bad.push(format!("{name} disabled_text equals text"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn windows_text_scale_multiplies_app_font_size() {
        let _g = TextScaleTestGuard::lock();
        set_font_size(1);
        set_text_scale(1.0);
        let ctx = egui::Context::default();
        apply(&ctx, false);
        let body = |c: &egui::Context| c.style_of(egui::Theme::Light).text_styles[&TextStyle::Body].size;
        let base = body(&ctx);
        assert!((base - 14.0).abs() < 0.01, "보통 본문 {base}");
        set_text_scale(1.5);
        apply(&ctx, false);
        let scaled = body(&ctx);
        assert!((scaled - 14.0 * 1.5).abs() < 0.01, "150% 본문 {scaled}");
        set_font_size(2);
        set_text_scale(1.5);
        apply(&ctx, false);
        let both = body(&ctx);
        assert!((both - 14.0 * (1.15f32 * 1.5).min(2.25)).abs() < 0.02, "크게×150% 본문 {both}");
    }

    #[test]
    fn text_scale_reads_env_and_clamps() {
        let _g = TextScaleTestGuard::lock();
        std::env::remove_var("HZ_TEXT_SCALE");
        set_text_scale(1.0);
        std::env::set_var("HZ_TEXT_SCALE", "1.25");
        refresh_text_scale();
        assert!((text_scale() - 1.25).abs() < 0.001, "환경 변수 {}", text_scale());
        std::env::set_var("HZ_TEXT_SCALE", "3.0");
        refresh_text_scale();
        assert!((text_scale() - 2.25).abs() < 0.001, "최대 2.25 {}", text_scale());
        std::env::set_var("HZ_TEXT_SCALE", "0.5");
        refresh_text_scale();
        assert!((text_scale() - 1.0).abs() < 0.001, "최소 1.0 {}", text_scale());
        std::env::remove_var("HZ_TEXT_SCALE");
        set_text_scale(1.0);
        refresh_text_scale();
        assert!((text_scale() - hamsooni_zip::desktop::windows_text_scale_factor()).abs() < 0.001);
    }

    #[test]
    fn font_chain_covers_optional_scripts_in_every_ui_language() {
        for lang in ["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"] {
            let keys: Vec<_> = font_chain(lang).iter().map(|(k, _)| *k).collect();
            for need in ["latin", "kr", "sc", "tc", "ja", "emoji", "thai", "indic", "ethiopic", "myanmar", "tibetan", "mongolian"] {
                assert!(keys.contains(&need), "{lang} missing {need}: {keys:?}");
            }
            let first = keys[0];
            match lang {
                "ko" => assert_eq!(first, "kr"),
                "ja" => assert_eq!(first, "ja"),
                "zh-Hans" => assert_eq!(first, "sc"),
                "zh-Hant" => assert_eq!(first, "tc"),
                _ => assert_eq!(first, "latin"),
            }
            // 영어 화면에서도 CJK·이모지·태국·인도 글꼴을 뒤에 두어, 시스템 언어와 달라도 파일 이름이 네모가 되지 않게
            assert!(keys.iter().position(|&k| k == "latin").unwrap() < keys.iter().position(|&k| k == "thai").unwrap());
        }
    }

    /// 실기: 실제 윈도우에서 · 가 네모(□)로 보였다. 화면에 나오는 기호는
    /// egui 기본 글꼴(NotoEmoji·emoji-icon·Ubuntu)에 있거나, 맑은 고딕·Segoe UI·YaHei·JhengHei·Yu Gothic UI
    /// 모두에 있다고 실기에서 확인한 몇 개(아래 WIN_OK)여야 한다.
    #[test]
    fn every_symbol_on_screen_has_a_glyph() {
        const WIN_OK: &str = "↑→↓⇄▲▼✓・";
        // egui 의 has_glyph 는 대체 글자(◻)와 같은 글꼴(NotoEmoji)에 든 기호를 없다고 함 → 기본 글꼴 cmap 을 직접 본다
        use skrifa::MetadataProvider;
        let defs = egui::FontDefinitions::default();
        let maps: Vec<skrifa::charmap::Charmap> = defs.font_data.values().map(|d| skrifa::FontRef::from_index(&d.font, d.index).unwrap().charmap()).collect();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut texts: Vec<(String, String)> = Vec::new();
        for d in ["lang", "help"] {
            for e in std::fs::read_dir(root.join(d)).unwrap().flatten() {
                texts.push((e.path().display().to_string(), std::fs::read_to_string(e.path()).unwrap()));
            }
        }
        fn walk(d: &std::path::Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("zipname.rs") {
                    let src = std::fs::read_to_string(&p).unwrap();
                    // 주석·시험 줄은 빼고, 문자열 안 글자만
                    let mut lits = String::new();
                    for l in src.lines().filter(|l| !l.trim_start().starts_with("//") && !l.contains("assert") && !l.contains("let bad")) {
                        let code = l.split(" // ").next().unwrap_or(l);
                        for (i, part) in code.split('"').enumerate() {
                            if i % 2 == 1 {
                                lits.push_str(part);
                            }
                        }
                    }
                    out.push((p.display().to_string(), lits));
                }
            }
        }
        walk(&root.join("src"), &mut texts);
        let mut bad = std::collections::BTreeSet::new();
        for (f, t) in &texts {
            for c in t.chars() {
                let u = c as u32;
                let symbol = u >= 0x2000 && !(0x3000..=0x303f).contains(&u) && !(0xff00..=0xffef).contains(&u)
                    && !(0x2000..=0x206f).contains(&u) && !c.is_alphanumeric();
                if symbol && !WIN_OK.contains(c) && !maps.iter().any(|m| m.map(c).is_some()) {
                    bad.insert(format!("U+{u:04X} {c} in {f}"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// 경로 구분 글자는 한 글꼴의 역슬래시로 보여요. 맑은 고딕의 '\' 는 ₩ 과 비슷한 모양이라 쓰지 않음.
    #[test]
    fn path_font_draws_backslash_not_the_won_sign() {
        let ctx = egui::Context::default();
        install_fonts_for(&ctx, "ko");
        ctx.begin_pass(egui::RawInput::default());
        let path_id = FontId::new(24.0, path_family());
        let prop_id = FontId::new(24.0, FontFamily::Proportional);
        let sample = r"C:\Users\USER\Documents";
        let (path_bs, path_won, sep_widths) = ctx.fonts_mut(|f| {
            let galley = f.layout_no_wrap(sample.to_string(), path_id.clone(), egui::Color32::WHITE);
            let seps: Vec<f32> = galley
                .rows
                .iter()
                .flat_map(|row| row.glyphs.iter())
                .filter(|g| g.chr == '\\')
                .map(|g| g.advance_width)
                .collect();
            (
                f.glyph_width(&path_id, '\\'),
                f.glyph_width(&path_id, '₩'),
                seps,
            )
        });
        assert!(
            sep_widths.len() >= 3,
            "경로에 구분 글자가 있어야 해요 (got {sep_widths:?})"
        );
        let first = sep_widths[0];
        assert!(
            sep_widths.iter().all(|w| (w - first).abs() < 0.05),
            "같은 경로의 구분 글자 너비가 서로 달라요: {sep_widths:?}"
        );
        assert!(
            path_bs < path_won * 0.75,
            "경로 글꼴의 역슬래시가 ₩ 과 비슷한 너비예요 (\\={path_bs:.1}, ₩={path_won:.1})"
        );
        let _ = prop_id;
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
    }

    #[test]
    fn path_labels_use_the_path_font() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for rel in [
            "src/app/compress_ui.rs",
            "src/app/moved_ui.rs",
            "src/app/tidy.rs",
            "src/app/savefolder.rs",
            "src/app/install_ui.rs",
            "src/app/chrome.rs",
            "src/app/props_ui.rs",
        ] {
            let src = std::fs::read_to_string(root.join(rel)).unwrap();
            assert!(
                src.contains("path_rich") || src.contains("rich_for_maybe_path"),
                "{rel} 경로 표시는 path_rich 를 써야 해요"
            );
        }
        let w = std::fs::read_to_string(root.join("src/widgets.rs")).unwrap();
        assert!(w.contains("fn path_rich") && w.contains("path_family()"), "path_rich 가 경로 글꼴을 써야 해요");
    }
}
