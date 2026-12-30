//! 설정 창 아래 「햄순이 생각」 칸.
//! 항목에 마우스를 올리거나 누르면 무엇을 하는지, 언제 쓰는지, 기본값이 나와요. 접고 편 상태는 설정을 기억해요.
use super::*;
use crate::theme::Palette;
use eframe::egui::{self, Align, Layout, RichText};
use hamsooni_zip::settings::{Brightness, ThemeColor, UiMode};
use hamsooni_zip::t;
use super::batch3::SettingsPage;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Text {
    pub title: String,
    pub what: String,
    pub when: String,
    pub default: String,
}

impl Text {
    fn theme_page_intro() -> Self {
        Text {
            title: t!("테마").into(),
            what: t!("창과 단추의 색, 밝기, 글자 크기를 바꿔요.").into(),
            when: t!("보기 편한 색과 크기를 고르면 돼요. 나중에 언제든 다시 바꿀 수 있어요.").into(),
            default: t!("색은 핑크, 밝기는 윈도우 설정을 따르고, 글자 크기는 보통이에요.").into(),
        }
    }

    /// 「풀기」 쪽을 열었을 때 기본 설명: 이름표(무엇을·언제·기본값) 없이 이어 보여 주는 줄들. 첫 줄은 제목
    pub(super) fn extract_page_intro() -> Vec<String> {
        vec![
            t!("풀기 안내").into(),
            t!("풀기 전에 드라이브에 필요한 용량을 확인해요. 필요한 용량에는 풀 크기에 여유분이 더해져요 (윈도우가 깔린 드라이브는 1 GB, 그 밖의 드라이브는 256 MB). 드라이브가 가득 차서 윈도우와 다른 프로그램이 불안정해지지 않게 남겨 두는 공간이에요.").into(),
            t!("압축하거나 풀다가 갑자기 꺼지면 작업하던 임시 파일이 남을 수 있어요. 다음에 켤 때 햄순이zip이 만든 임시 파일만 지우고, 지운 크기는 「최근 중요 안내」에 알려 줘요.").into(),
            t!("나눠 담은 압축 파일은 모든 조각을 같은 폴더에 두어야 해요. 빠진 조각이 있으면 어느 조각인지 알려 줘요.").into(),
        ]
    }

    fn mode(v: UiMode) -> Self {
        match v {
            UiMode::Easy => Text {
                title: t!("쉬운 모드").into(),
                what: t!("큰 단추로 압축하고 풀어요. 화면이 단순해요.").into(),
                when: t!("처음 쓰거나, 자주 쓰는 일만 하고 싶을 때 고르면 돼요.").into(),
                default: t!("처음 설치하면 일반 모드예요.").into(),
            },
            UiMode::Normal => Text {
                title: t!("일반 모드").into(),
                what: t!("자주 쓰는 기능을 한 화면에서 쓸 수 있어요.").into(),
                when: t!("대부분의 작업에 이 모드면 충분해요.").into(),
                default: t!("처음 설치하면 이 모드예요.").into(),
            },
            UiMode::Expert => Text {
                title: t!("상세 모드").into(),
                what: t!("엔진이나 코어 수처럼 자세한 칸이 더 보여요.").into(),
                when: t!("자세히 다루고 싶을 때 고르면 돼요. 잘 모르면 일반 모드를 쓰세요.").into(),
                default: t!("처음 설치하면 일반 모드예요. 안전 검사는 어느 모드든 같아요.").into(),
            },
        }
    }

    fn color(c: ThemeColor) -> Self {
        let name = c.label();
        Text {
            title: t!("테마 색").into(),
            what: t!("창과 단추를 {a0} 색으로 보여 줘요.", a0 = name),
            when: t!("눈에 편한 색을 고르면 돼요. 밝은 화면과 어두운 화면 모두에 맞춰져요.").into(),
            default: t!("기본은 핑크예요.").into(),
        }
    }

    fn brightness(b: Brightness) -> Self {
        match b {
            Brightness::System => Text {
                title: t!("윈도우 설정 따라").into(),
                what: t!("컴퓨터를 밝게 쓰는지 어둡게 쓰는지에 맞춰 창이 따라가요.").into(),
                when: t!("윈도우 밝기를 바꾸면 이 프로그램도 같이 바뀌게 하고 싶을 때 고르면 돼요.").into(),
                default: t!("기본값이에요.").into(),
            },
            Brightness::Light => Text {
                title: t!("밝게").into(),
                what: t!("창을 밝은 배경으로 보여 줘요.").into(),
                when: t!("낮에 쓰기 편할 때 고르면 돼요.").into(),
                default: t!("기본은 「윈도우 설정 따라」예요.").into(),
            },
            Brightness::Dark => Text {
                title: t!("어둡게").into(),
                what: t!("창을 어두운 배경으로 보여 줘요.").into(),
                when: t!("저녁에 눈이 편할 때 고르면 돼요.").into(),
                default: t!("기본은 「윈도우 설정 따라」예요.").into(),
            },
        }
    }

    fn font(size: u8) -> Self {
        match size {
            0 => Text {
                title: t!("작게").into(),
                what: t!("글자를 작게 해서, 한 화면에 더 많이 보여 줘요.").into(),
                when: t!("칸을 많이 보고 싶을 때 고르면 돼요. 읽기가 어려우면 보통이나 크게를 골라 주세요.").into(),
                default: t!("기본은 보통이에요.").into(),
            },
            2 => Text {
                title: t!("크게").into(),
                what: t!("글자를 크게 보여 줘요.").into(),
                when: t!("읽기 편할 때 고르면 돼요.").into(),
                default: t!("기본은 보통이에요.").into(),
            },
            _ => Text {
                title: t!("보통").into(),
                what: t!("기본 글자 크기예요.").into(),
                when: t!("처음 설치하면 이 크기예요. 대부분의 화면에 맞춰져 있어요.").into(),
                default: t!("기본값이에요.").into(),
            },
        }
    }

    pub(super) fn plain(title: impl Into<String>, body: impl Into<String>) -> Self {
        Text { title: title.into(), what: body.into(), when: String::new(), default: String::new() }
    }
}

impl App {
    pub(super) fn note_settings_idea(&mut self, resp: &egui::Response, text: Text) {
        if resp.hovered() || resp.clicked() || resp.has_focus() {
            self.settings_idea_page = self.settings_page;
            self.settings_idea_text = text;
        }
    }

    /// 짧은 화면(높이 450점 이하: 560×400, 853×432@1.5)에서는 생각 칸을 기본으로 접어 테마 고르기가 다 보이게 해요
    pub(super) const SETTINGS_IDEA_AUTO_FOLD_H: f32 = 450.0;

    pub(super) fn settings_idea_open(&self, ctx: &egui::Context) -> bool {
        if self.settings.settings_idea_set {
            self.settings.settings_idea
        } else {
            ctx.content_rect().height() > Self::SETTINGS_IDEA_AUTO_FOLD_H
        }
    }

    pub(super) fn settings_idea_footer(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let squeezed = Self::settings_idea_squeezed(ui.ctx());
        let ovr_id = egui::Id::new("hz-settings-idea-squeeze-override");
        // 눌린 화면에서 사용자가 「펼치기」를 눌렀으면 이번 창에서만 내용을 보임
        let ovr = squeezed && ui.ctx().data(|d| d.get_temp::<bool>(ovr_id)).unwrap_or(false);
        let open = self.settings_idea_open(ui.ctx()) && (!squeezed || ovr);
        if open {
            ui.separator();
        } else {
            // 접힌 칸은 제목 줄 높이만 잡는다: 가는 선(위아래 1점)에 바로 제목 줄.
            // 보통 선(위아래 6점)+줄 간격 8점까지 더하면 38점을 잡아 853 큰 글꼴에서 왼쪽 목록 한 칸·「원본과 같은 폴더」가 밀려났음
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(egui::Separator::default().spacing(2.0));
        }
        if open || ui.ctx().content_rect().height() > Self::SETTINGS_IDEA_AUTO_FOLD_H {
            ui.add_space(4.0);
        }
        ui.horizontal_top(|ui| {
            let fold = if open { t!("접기") } else { t!("펼치기") };
            let title = if open { t!("햄순이 생각 💡") } else { t!("💡 햄순이 생각") };
            let bw = ui.fonts_mut(|f| f.layout_no_wrap(fold.to_string(), egui::TextStyle::Small.resolve(ui.style()), egui::Color32::WHITE).size().x)
                + ui.spacing().button_padding.x * 2.0
                + ui.spacing().item_spacing.x * 2.0;
            let tw = (ui.available_width() - bw).max(60.0);
            ui.allocate_ui_with_layout(egui::vec2(tw, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_max_width(tw);
                ui.add(egui::Label::new(RichText::new(title).strong().size(if open { 15.0 } else { 13.0 })).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let hint = if open { t!("💡 칸 접기") } else { t!("💡 칸 펼치기") };
                if ui.small_button(fold).on_hover_text(hint).clicked() {
                    if squeezed {
                        ui.ctx().data_mut(|d| d.insert_temp(ovr_id, !open));
                    }
                    self.settings.settings_idea = !open;
                    self.settings.settings_idea_set = true;
                }
            });
        });
        if !self.settings_idea_open(ui.ctx()) {
            // 짧은 화면에서는 안내 줄을 생략해 테마 고르기(색·밝기·글자 크기)가 다 보이게 함
            if ui.ctx().content_rect().height() > Self::SETTINGS_IDEA_AUTO_FOLD_H {
                ui.add(egui::Label::new(RichText::new(t!("항목에 마우스를 올리거나 누르면, 설명을 여기서 볼 수 있어요.")).small().color(p.subtext)).wrap());
            }
            return;
        }
        // 글자를 키운 채 화면이 짧으면 생각 칸이 본문 칸을 56점까지 눌러 설정 첫 줄이 안 보였다.
        // 그럴 때는 생각 칸 내용만 화면 높이의 20%까지로 두고 나머지는 스크롤한다 (접기·펼치기 단추는 그대로).
        if Self::settings_idea_squeezed(ui.ctx()) {
            // 생각 칸 내용을 줄여도 본문 칸이 한 줄보다 낮아 설정 줄이 굴려도 다 보이지 않았음 → 이때는 내용(과 선 아래 빈칸)을 접고
            // 제목 줄과 「펼치기」만 남긴다. 「펼치기」를 누르면 예전처럼 내용을 보이고 본문 칸은 평소대로 스크롤한다.
            if ovr {
                self.settings_idea_body(ui, p);
            }
        } else {
            // 설명 글 높이는 쪽·언어·마우스 올린 항목마다 다르다. 칸 높이를 글에 맞추면
            // 설정 창이 커졌다 작아지고 자리도 움직인다. 글자 높이로 칸을 고정하고, 긴 설명은 칸 안에서 스크롤한다.
            let line = ui.text_style_height(&egui::TextStyle::Body).max(12.0);
            let fixed = (line * 7.5).min(ui.ctx().content_rect().height() * 0.32).max(line * 4.0);
            egui::ScrollArea::vertical()
                .id_salt("hz-settings-idea-fixed")
                .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .max_height(fixed)
                .min_scrolled_height(fixed)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.settings_idea_body(ui, p);
                });
        }
    }

    /// 글자 크기(설정 × 윈도우 텍스트 크게)가 1배보다 크고, 그만큼 나눈 화면 높이가 560 이하면 참 (800×500 에서 「크게」 1.15배부터).
    pub(super) fn settings_idea_squeezed(ctx: &egui::Context) -> bool {
        let k = crate::theme::font_scale();
        // 글자를 키우지 않아도(100%) 800×500 처럼 짧은 창에서는 긴 언어의 생각 칸이 본문 첫 줄을 밀어냄 → 짧은 창이면 늘 참
        ctx.content_rect().height() / k.max(1.0) <= 560.0 && (k > 1.001 || ctx.content_rect().height() <= 560.0)
    }

    fn settings_idea_body(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let short = ui.ctx().content_rect().height() <= 450.0;
        if short {
            ui.spacing_mut().item_spacing.y = 1.0;
        } else {
            ui.add_space(2.0);
        }
        // 다른 쪽에서 보던 설명이 남아 있으면 쓰지 않고 이 쪽의 기본 설명
        let stale = self.settings_idea_page != self.settings_page;
        let short = ui.ctx().content_rect().height() <= 450.0;
        if (self.settings_idea_text.title.is_empty() || stale) && self.settings_page == SettingsPage::Extract {
            let body_size = if short { 11.0 } else { 12.0 };
            let lines = Text::extract_page_intro();
            ui.add(egui::Label::new(RichText::new(&lines[0]).strong().size(if short { 13.0 } else { 14.0 })).wrap());
            for line in &lines[1..] {
                ui.add(egui::Label::new(RichText::new(line).size(body_size)).wrap());
            }
            ui.add_space(if short { 2.0 } else { 4.0 });
            return;
        }
        let text = if self.settings_idea_text.title.is_empty() || stale {
            if self.settings_page == SettingsPage::Theme {
                Text::theme_page_intro()
            } else {
                Text::plain(
                    t!("햄순이 생각"),
                    t!("항목에 마우스를 올리거나 누르면, 무엇을 하는 설정인지 여기에 나와요."),
                )
            }
        } else {
            self.settings_idea_text.clone()
        };
        let body_size = if short { 11.0 } else { 12.0 };
        ui.add(egui::Label::new(RichText::new(&text.title).strong().size(if short { 13.0 } else { 14.0 })).wrap());
        if !text.what.is_empty() {
            ui.add(egui::Label::new(RichText::new(format!("{}: {}", t!("무엇을 하나요"), text.what)).size(body_size)).wrap());
        }
        if !text.when.is_empty() {
            ui.add(egui::Label::new(RichText::new(format!("{}: {}", t!("언제 쓰나요"), text.when)).size(body_size).color(p.subtext)).wrap());
        }
        if !text.default.is_empty() {
            ui.add(egui::Label::new(RichText::new(format!("{}: {}", t!("기본값"), text.default)).size(body_size).color(p.subtext)).wrap());
        }
        ui.add_space(if short { 2.0 } else { 4.0 });
    }

    pub(super) fn idea_mode(&mut self, resp: &egui::Response, v: UiMode) {
        self.note_settings_idea(resp, Text::mode(v));
    }

    pub(super) fn idea_theme_color(&mut self, resp: &egui::Response, c: ThemeColor) {
        self.note_settings_idea(resp, Text::color(c));
    }

    pub(super) fn idea_brightness(&mut self, resp: &egui::Response, b: Brightness) {
        self.note_settings_idea(resp, Text::brightness(b));
    }

    pub(super) fn idea_font(&mut self, resp: &egui::Response, size: u8) {
        self.note_settings_idea(resp, Text::font(size));
    }

    pub(super) fn idea_plain(&mut self, resp: &egui::Response, title: impl Into<String>, body: impl Into<String>) {
        self.note_settings_idea(resp, Text::plain(title, body));
    }
}
