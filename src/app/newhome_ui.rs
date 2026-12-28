//! 「새 집」 알림 카드 — 무설치판에서만, 켤 때·작업이 끝난 뒤에만 계산, 작업 중엔 숨김.
//! 판단은 `hamsooni_zip::newhome` (순수 함수·시험) 이 하고, 여기는 카드 그리기와 고른 것 저장만.
use super::*;
use hamsooni_zip::newhome::{self, Choice};

/// 「새 집」 말: 말투에 따라 (귀여운 말은 tone.rs 에만 — 말투 시험 #17)
pub(super) fn newhome_text(months: i64) -> String {
    hamsooni_zip::tone::say(&hamsooni_zip::tone::Moment::NewHome(months))
}

impl App {
    /// 켤 때: 첫 실행 날을 모르면(옛 설정) 오늘로 적고, 알릴 때인지 본다
    pub(super) fn newhome_startup(&mut self) {
        if std::env::var_os("HZ_UI_SHOW").is_some() || std::env::var_os("HZ_UI_AUDIT").is_some() || cfg!(test) {
            return;
        }
        // 예전 「다시 묻지 않기」는 이제 「오늘부터 6개월 미룸」
        if newhome::migrate(&mut self.settings.newhome, newhome::today()) {
            self.save_settings();
        }
        if self.settings.first_run_done && self.settings.newhome.first_day == 0 && newhome::is_portable() {
            self.settings.newhome.first_day = newhome::today();
            self.save_settings();
        }
        self.newhome_check();
    }

    /// 알릴 때인지 다시 본다 (켤 때·작업이 끝난 뒤에만 부름 — 작업 중에는 부르지 않음)
    pub(super) fn newhome_check(&mut self) {
        if std::env::var_os("HZ_UI_SHOW").is_some() || cfg!(test) {
            return;
        }
        // 배포 주소가 자리 표시인 동안에는 카드를 띄우지 않음 (가볼래요·링크가 눌릴 일이 없게)
        self.newhome = newhome::url_ready() && newhome::due_now(&self.settings.newhome);
    }

    /// 첫 실행을 마친 날을 적는다 (그날은 안 뜸)
    pub(super) fn newhome_first_run_done(&mut self) {
        if self.settings.newhome.first_day == 0 {
            self.settings.newhome.first_day = newhome::today();
        }
    }

    pub(super) fn newhome_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if !self.newhome || self.job.is_some() || !newhome::url_ready() {
            return;
        }
        let months = newhome::build_day().map(|b| newhome::months_since_build(newhome::today(), b)).unwrap_or(6);
        let mut choice = None;
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.5, p.accent)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                widgets::hamster(ui, 30.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(newhome_text(months)).color(p.text));
                    ui.label(RichText::new(t!("공식 GitHub 릴리스 페이지를 브라우저로 열어요. 햄순이zip은 직접 인터넷에 연결하지 않아요")).small().color(p.subtext));
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(egui::Button::new(RichText::new(t!("가볼래요")).color(egui::Color32::WHITE).strong()).fill(p.accent)).clicked() {
                            choice = Some(Choice::Visit);
                        }
                        if ui.button(t!("다음에")).clicked() {
                            choice = Some(Choice::Later);
                        }
                        if ui.small_button(t!("6개월 동안 묻지 않기")).on_hover_text(t!("6개월 뒤에 한 번 더 알려 드려요. 새 버전을 받으면 그 버전의 날짜부터 다시 세요")).clicked() {
                            choice = Some(Choice::Never);
                        }
                    });
                });
            });
        });
        ui.add_space(8.0);
        if let Some(c) = choice {
            self.newhome_choose(c);
        }
    }

    pub(super) fn newhome_choose(&mut self, c: Choice) {
        self.settings.newhome = newhome::apply(&self.settings.newhome, c, newhome::today());
        self.newhome = false;
        if c == Choice::Visit && std::env::var_os("HZ_UI_SHOW").is_none() && !cfg!(test) {
            newhome::open_releases();
        }
        if !cfg!(test) {
            self.save_settings();
        }
        diag::record("newhome", &[("choice", Field::Tag(match c { Choice::Visit => "visit", Choice::Later => "later", Choice::Never => "never" }))]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn buttons_translated_in_every_language() {
        let keys = hamsooni_zip::i18n::KEYS;
        for k in ["가볼래요", "다음에", "6개월 동안 묻지 않기", "6개월 뒤에 한 번 더 알려 드려요. 새 버전을 받으면 그 버전의 날짜부터 다시 세요", "공식 GitHub 릴리스 페이지를 브라우저로 열어요. 햄순이zip은 직접 인터넷에 연결하지 않아요"] {
            let n = keys.lines().position(|l| l == k).unwrap_or_else(|| panic!("키 없음 {k}"));
            for (code, text) in hamsooni_zip::i18n::FILES {
                let tr = text.lines().nth(n).unwrap_or("");
                assert!(!tr.trim().is_empty() && tr != "-" && tr != k, "{code}: {k}");
            }
        }
    }
}
