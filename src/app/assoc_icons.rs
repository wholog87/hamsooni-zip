//! 두 판 공통: 압축 파일 아이콘이 바뀌는 조건 한 줄(ⓘ), 윈도우 기본 앱 화면 단추, 형식별 아이콘 상태(읽기만).
//! 윈도우는 앱이 기본 앱을 대신 고르지 못하게 하므로 이 화면은 레지스트리·UserChoice 에 쓰지 않는다.
use super::*;

pub(super) fn icon_rule_help() -> &'static str {
    t!("윈도우는 앱이 기본 앱을 대신 바꾸지 못하게 해요. 단추를 눌러 형식마다 햄순이zip을 고르세요. 윈도우 10은 기본 앱 › 앱별 기본값 설정 › 햄순이zip › 관리에서 골라요. 다른 앱을 고른 형식은 그 앱 아이콘 그대로예요.")
}

/// 아이콘이 바뀌는 조건 한 줄 + ⓘ
pub(super) fn icon_rule_line(ui: &mut egui::Ui, p: &Palette) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(t!("아이콘은 그 형식의 기본 앱이 햄순이zip일 때 바뀌어요")).color(p.subtext));
        widgets::info_mark(ui, icon_rule_help());
    });
}

/// 형식 하나의 표시: (표시, 색, 가리키면 나오는 설명)
pub(super) fn icon_chip(i: &desktop::ExtIcon, p: &Palette) -> (String, egui::Color32, String) {
    use desktop::IconOwner as O;
    let (mark, color, tip) = match &i.owner {
        O::Ours => ("✓", p.ok, t!("햄순이zip 아이콘").to_string()),
        O::OursAppIcon => ("⚠", p.danger, t!("햄순이zip으로 열리지만 앱 아이콘이에요. 기본 앱에서 다시 고르면 형식 아이콘이 돼요").to_string()),
        O::OursMissingExe => ("⚠", p.danger, t!("아이콘을 가진 exe 가 그 자리에 없어요").to_string()),
        O::Reserved => ("🔒", p.subtext, t!("윈도우가 지키는 형식이라 스토어판이 기본 앱으로 연결할 수 없어요: {a0}", a0 = format!(".{}", i.ext))),
        O::Other(n) => ("·", p.subtext, t!("아직 다른 앱이 열어요: {a0}", a0 = n)),
        O::Nobody => ("–", p.subtext, t!("여는 앱이 없어요").to_string()),
    };
    (format!(".{} {mark}", i.ext), color, tip)
}

impl App {
    /// 조건 한 줄, 기본 앱 단추, 형식별 상태 보기
    pub(super) fn assoc_icons_ui(&mut self, ui: &mut egui::Ui, p: &Palette) {
        icon_rule_line(ui, p);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("기본 앱에서 햄순이zip 고르기")).clicked() {
                desktop::open_default_apps();
            }
            let label = if self.icon_status.is_some() { t!("형식별 상태 다시 보기") } else { t!("형식별 상태 보기") };
            if ui.button(label).clicked() {
                self.icon_status = Some(desktop::icon_status());
            }
        });
        if let Some(st) = &self.icon_status {
            let ours = st.iter().filter(|i| i.owner == desktop::IconOwner::Ours).count();
            ui.label(RichText::new(t!("{a0}/{a1}개 형식이 햄순이zip 아이콘이에요", a0 = ours, a1 = st.len())).color(p.subtext));
            ui.horizontal_wrapped(|ui| {
                for i in st {
                    let (text, color, tip) = icon_chip(i, p);
                    ui.label(RichText::new(text).color(color)).on_hover_text(tip);
                }
            });
        }
    }
}
