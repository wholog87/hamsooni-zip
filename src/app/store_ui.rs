//! 스토어판(MSIX) 화면: 포터블 전용 화면(`install_ui.rs`, 「새 집」, 위치가 바뀐 안내)이 없는 자리를 채운다.
//! 설치·업데이트·제거는 스토어와 윈도우 설정이 맡고, 파일 연결은 꾸러미 설명서가 선언한다. 이 판에는 설치·제거·연결 쓰기 코드가 없다.
use super::*;

/// 정보 창에서 누른 것 (스토어판은 처리할 것이 없음)
#[derive(Default)]
pub(super) struct AboutPending;

/// 마친 뒤 알림: 이미 햄순이zip이 여는 형식, 아직 다른 앱이 여는 형식, 윈도우가 지켜 스토어판이 열 수 없는 형식을 나눠 말한다.
/// 다른 앱이 여는 형식이 있으면 설정을 열었는지도
pub(super) fn store_assoc_notice(ours: &[&str], others: &[&str], reserved: &[&str], opened: bool) -> Notice {
    let list = |v: &[&str]| v.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" · ");
    let reserved_line = (!reserved.is_empty()).then(|| t!("윈도우가 지키는 형식이라 스토어판이 기본 앱으로 연결할 수 없어요: {a0}", a0 = list(reserved)));
    if others.is_empty() && reserved_line.is_none() {
        return Notice { details: None, kind: NoticeKind::Ok, title: t!("고른 형식은 모두 햄순이zip으로 열려요").into(), lines: vec![list(ours)], reveal: None };
    }
    if others.is_empty() {
        let mut lines = Vec::new();
        if !ours.is_empty() {
            lines.push(t!("{n}개 형식은 이미 햄순이zip으로 열려요", n = ours.len()));
        }
        lines.extend(reserved_line);
        return Notice { details: None, kind: NoticeKind::Info, title: t!("고른 형식 중 일부는 스토어판이 기본 앱으로 연결할 수 없어요").into(), lines, reveal: None };
    }
    let (kind, title) = if opened { (NoticeKind::Info, t!("기본 앱 설정을 열었어요. 아직 바뀌지 않았어요")) } else { (NoticeKind::Error, t!("기본 앱 설정을 열지 못했어요")) };
    let mut lines = vec![t!("아직 다른 앱이 열어요: {a0}", a0 = list(others))];
    if !ours.is_empty() {
        lines.push(t!("{n}개 형식은 이미 햄순이zip으로 열려요", n = ours.len()));
    }
    lines.extend(reserved_line);
    Notice { details: None, kind, title: title.into(), lines, reveal: None }
}

pub(super) fn reset_keeps() -> &'static str {
    t!("언어, 압축하거나 푼 파일은 그대로예요")
}

pub(super) fn import_keeps() -> &'static str {
    t!("언어는 바뀌지 않아요")
}

pub(super) fn erase_keeps() -> &'static str {
    t!("압축하거나 푼 파일은 그대로예요. 다음에 켜면 처음 실행처럼 시작해요")
}

pub(super) fn new_pending() -> AboutPending {
    AboutPending
}

pub(super) fn lock_assoc_label() -> &'static str {
    t!("형식별 연결 프로그램")
}

/// 스토어판은 작업 스케줄러에 앱 실행 별칭으로 등록하므로 「전체 설치하기」 안내가 필요 없다
pub(super) fn sched_install_first() -> &'static str {
    ""
}

pub(super) fn sched_install_first_note() -> String {
    String::new()
}

pub(super) fn sched_install_note(_ui: &mut egui::Ui, _p: &Palette) {}

pub(super) fn sched_unavailable_banner(_ui: &mut egui::Ui, _p: &Palette) -> bool {
    false
}

impl App {
    pub(super) fn install_dialog_open(&self) -> bool {
        false
    }

    pub(super) fn desk_refresh(&mut self) {}

    pub(super) fn install_reset(&mut self) {}

    pub(super) fn uninstall_gui_start(&mut self) {}

    pub(super) fn newhome_startup(&mut self) {}

    pub(super) fn newhome_check(&mut self) {}

    pub(super) fn newhome_card(&mut self, _ui: &mut egui::Ui, _p: &Palette) {}

    pub(super) fn newhome_first_run_done(&mut self) {}

    pub(super) fn moved_startup(&mut self) {}

    pub(super) fn moved_window(&mut self, _ctx: &egui::Context, _p: &Palette) {}

    pub(super) fn drift_startup(&mut self) {}

    pub(super) fn drift_window(&mut self, _ctx: &egui::Context, _p: &Palette) {}

    pub(super) fn update_card(&mut self, _ui: &mut egui::Ui, _p: &Palette) {}

    pub(super) fn downgrade_window(&mut self, _ctx: &egui::Context, _p: &Palette) {}

    pub(super) fn remove_window(&mut self, _ctx: &egui::Context, _p: &Palette) {}

    pub(super) fn install_section_title(&self) -> &'static str {
        t!("파일 연결")
    }

    pub(super) fn settings_install_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("첫 실행 안내 다시 보기")).clicked() {
                self.first_run = Some(super::batch3::FirstRun::new());
                self.settings_open = false;
            }
            if ui.button(t!("기본 앱 설정 열기")).clicked() {
                desktop::open_default_apps();
            }
        });
    }

    /// 첫 실행 안내의 「파일 연결」 단계: 포터블판과 같이 묻고, 바꾸는 것은 윈도우 설정에서 사용자가 한다
    pub(super) fn first_run_assoc_step(&mut self, ui: &mut egui::Ui, p: &Palette, fr: &mut super::batch3::FirstRun) {
        ui.label(RichText::new(t!("이 형식은 햄순이zip으로 열기")).strong());
        ui.horizontal_wrapped(|ui| {
            for (i, (name, _)) in super::batch3::ASSOC_GROUPS.iter().enumerate() {
                widgets::check(ui, &mut fr.assoc[i], *name);
            }
        });
        ui.add(egui::Label::new(RichText::new(t!("윈도우는 앱이 기본 앱을 직접 바꾸지 못하게 해요. 안내를 마치면 아직 다른 앱이 여는 형식을 알려 드리고 설정 › 기본 앱을 열어요")).color(p.subtext)).wrap());
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("다른 압축 프로그램 연결 가져오기")).clicked() {
                let foreign = desktop::foreign_assoc_exts();
                let mut n = 0;
                for (i, (_, exts)) in super::batch3::ASSOC_GROUPS.iter().enumerate() {
                    if exts.iter().any(|e| foreign.iter().any(|f| f == e)) {
                        fr.assoc[i] = true;
                        n += 1;
                    }
                }
                fr.imported = Some(n);
            }
            if ui.button(t!("기본 앱 설정 열기")).clicked() {
                desktop::open_default_apps();
            }
        });
        if let Some(n) = fr.imported {
            ui.label(RichText::new(if n == 0 { t!("다른 프로그램에 걸린 형식이 없어요").to_string() } else { t!("{n}개 묶음을 골랐어요", n = n) }).color(p.subtext));
        }
        super::assoc_icons::icon_rule_line(ui, p);
    }

    /// 첫 실행 안내를 마칠 때 고른 형식을 확인한다. 윈도우는 앱이 기본 앱을 직접 바꾸지 못하게 하므로 연결은 쓰지 않고,
    /// 아직 다른 앱이 여는 형식이 있으면 이 앱의 기본 앱 페이지(선언한 형식이 한 화면에 모임)를 연다
    pub(super) fn first_run_assoc_finish(&mut self, exts: &[&str]) {
        if exts.is_empty() {
            return;
        }
        let (ours, rest) = desktop::split_by_owner(exts, desktop::store_aumid().as_deref(), desktop::effective_app_id);
        let (reserved, others): (Vec<&str>, Vec<&str>) = rest.into_iter().partition(|e| desktop::STORE_RESERVED_EXTS.contains(e));
        let opened = !others.is_empty() && desktop::open_default_apps();
        self.set_notice(store_assoc_notice(&ours, &others, &reserved, opened));
    }

    pub(super) fn about_install_ui(&mut self, ui: &mut egui::Ui, p: &Palette) -> AboutPending {
        ui.label(RichText::new(t!("파일 연결")).strong());
        ui.add(egui::Label::new(RichText::new(t!("설치·업데이트·제거는 Microsoft Store 와 윈도우 설정 › 앱에서 해요")).color(p.subtext)).wrap());
        self.assoc_icons_ui(ui, p);
        let status = self.icon_status.clone().unwrap_or_else(desktop::icon_status);
        let reserved = desktop::store_reserved_now(&status);
        if !reserved.is_empty() {
            let reserved = reserved.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" · ");
            ui.add(egui::Label::new(RichText::new(t!("윈도우가 지키는 형식이라 스토어판이 기본 앱으로 연결할 수 없어요: {a0}", a0 = reserved)).color(p.subtext)).wrap());
        }
        AboutPending
    }

    pub(super) fn about_install_apply(&mut self, _pend: AboutPending) {}
}
