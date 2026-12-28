//! 포터블판(GitHub) 전용 화면: 설치 옵션·완전 제거·업데이트 안내·파일 연결 켜기·예약 압축의 「전체 설치하기」 안내.
//! 스토어판은 이 파일 대신 `store_ui.rs` 를 쓴다 (`store` 기능). 이 파일의 글은 스토어 exe 에 들어가지 않는다.
use super::*;

/// 정보 창에서 누른 것 (창을 그린 뒤에 처리)
#[derive(Default)]
pub(super) struct AboutPending {
    apply: Option<hamsooni_zip::desktop::InstallChoices>,
    assoc_done: Option<desktop::AssocReport>,
    remove_dialog: bool,
}

/// 파일 형식 연결 결과 안내. 윈도우가 이미 여는 형식은 '기본 앱'에서 고르라고 짧게 알린다
pub(super) fn assoc_notice(r: &desktop::AssocReport) -> Notice {
    let n = r.set_default.len();
    let title = if n > 0 { t!("확장자 {n}개를 햄순이zip으로 열게 했어요", n = n) } else { t!("파일 형식 연결을 켰어요").to_string() };
    let mut lines = vec![];
    if !r.open_with_only.is_empty() {
        lines.push(t!("{n}개 형식은 윈도우가 이미 열고 있어요. 설정 › 기본 앱에서 햄순이zip을 고를 수 있어요", n = r.open_with_only.len()));
    }
    Notice { details: None, kind: NoticeKind::Ok, title, lines, reveal: None }
}

/// 설정 관리 창의 「그대로예요」 안내 (포터블판은 파일 연결·오른쪽 클릭 메뉴도 말함)
pub(super) fn reset_keeps() -> &'static str {
    t!("언어, 파일 연결·오른쪽 클릭 메뉴, 압축하거나 푼 파일은 그대로예요")
}

pub(super) fn import_keeps() -> &'static str {
    t!("언어, 파일 연결·오른쪽 클릭 메뉴는 바뀌지 않아요")
}

pub(super) fn erase_keeps() -> &'static str {
    t!("압축하거나 푼 파일, 파일 연결·오른쪽 클릭 메뉴는 그대로예요. 다음에 켜면 처음 실행처럼 시작해요")
}

pub(super) fn new_pending() -> AboutPending {
    AboutPending::default()
}

pub(super) fn lock_assoc_label() -> &'static str {
    t!("연결·오른쪽 클릭")
}

pub(super) fn sched_install_first() -> &'static str {
    t!("먼저 「전체 설치하기」로 설치해 주세요")
}

pub(super) fn sched_install_first_note() -> String {
    t!("예약 압축은 「전체 설치하기」로 설치한 뒤에만 켤 수 있어요").to_string()
}

pub(super) fn sched_install_note(ui: &mut egui::Ui, p: &Palette) {
    ui.add(egui::Label::new(RichText::new(t!("예약 압축은 「전체 설치하기」로 설치한 뒤에 쓸 수 있어요 (ℹ 정보)")).small().color(p.subtext)).wrap());
}

pub(super) fn sched_unavailable_banner(ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut go = false;
    let info = t!("예약은 작업 스케줄러가 정해진 때에 이 프로그램을 불러서 돌아가요.\n설치하지 않은 exe 는 옮기거나 지우면 예약이 조용히 멈추므로, 설치된 복사본이 있을 때만 만들 수 있어요.\n「ℹ 정보」 창에서 「전체 설치하기」(또는 부분 설치에서 프로그램 설치)를 누르면 돼요.\n이미 있는 예약은 볼 수 있고 지울 수 있어요");
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Label::new(RichText::new(t!("지금은 설치하지 않고 실행 중이라 새 예약을 만들 수 없어요. 먼저 「전체 설치하기」로 설치해 주세요")).color(p.danger)).wrap());
        widgets::info_mark(ui, info);
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(t!("설치·연결 옵션 (정보 창)")).clicked() {
            go = true;
        }
    });
    go
}

impl App {
    /// 위치를 묻거나 옛 버전 확인 같은 창이 떠 있는가 (다른 단축키가 끼어들지 않게)
    pub(super) fn install_dialog_open(&self) -> bool {
        self.moved_ask.is_some() || self.os_drift.is_some() || self.downgrade_ask
    }

    /// 정보 창을 열 때 설치 상태를 새로 읽음
    pub(super) fn desk_refresh(&mut self) {
        self.desk = desktop::status();
    }

    /// 화면 시험: 포터블 전용 창·카드를 모두 닫음
    pub(super) fn install_reset(&mut self) {
        self.remove_open = false;
        self.remove_report = None;
        self.moved_ask = None;
        self.os_drift = None;
        self.exe_place = None;
        self.upd = None;
        self.newhome = false;
        self.downgrade_ask = false;
    }

    /// `--uninstall-gui` 로 켰을 때: 완전 제거 창을 바로 엶
    pub(super) fn uninstall_gui_start(&mut self) {
        self.remove_open = true;
        self.remove_exe = true;
    }

    pub(super) fn install_section_title(&self) -> &'static str {
        t!("파일 연결·설치")
    }

    pub(super) fn settings_install_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("첫 실행 안내 다시 보기")).clicked() {
                self.first_run = Some(super::batch3::FirstRun::new());
                self.settings_open = false;
            }
            if ui.button(t!("설치·연결 옵션 (정보 창)")).clicked() {
                self.about_open = true;
                self.desk = desktop::status();
                self.settings_open = false;
            }
        });
    }

    /// 첫 실행 안내의 「파일 연결」 단계
    pub(super) fn first_run_assoc_step(&mut self, ui: &mut egui::Ui, p: &Palette, fr: &mut super::batch3::FirstRun) {
        ui.label(RichText::new(t!("이 형식은 햄순이zip으로 열기")).strong());
        ui.horizontal_wrapped(|ui| {
            for (i, (name, _)) in super::batch3::ASSOC_GROUPS.iter().enumerate() {
                widgets::check(ui, &mut fr.assoc[i], *name);
            }
        });
        ui.label(RichText::new(t!("윈도우가 이미 여는 형식은 설정 › 기본 앱에서 고를 수 있어요")).color(p.subtext));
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
        if let Some(n) = fr.imported {
            ui.label(RichText::new(if n == 0 { t!("다른 프로그램에 걸린 형식이 없어요").to_string() } else { t!("{n}개 묶음을 골랐어요", n = n) }).color(p.subtext));
        }
        super::assoc_icons::icon_rule_line(ui, p);
        if hamsooni_zip::tempdir::app_dir().1 {
            ui.label(RichText::new(t!("⚠ 무설치(포터블)라서 exe 를 옮기면 연결이 끊겨요")).color(p.danger));
        }
    }

    /// 첫 실행 안내를 마칠 때 고른 형식을 연결
    pub(super) fn first_run_assoc_finish(&mut self, exts: &[&str]) {
    if !exts.is_empty() && std::env::var_os("HZ_NO_ASSOC").is_none() {
        match desktop::associate(exts) {
            Ok(r) => {
                self.set_notice(assoc_notice(&r));
                if !r.open_with_only.is_empty() {
                    desktop::open_default_apps();
                }
            }
            Err(e) => self.error(t!("파일 연결을 바꾸지 못했어요"), e),
        }
    }
    }

    /// 정보 창의 설치 옵션·바로가기·시작 프로그램·파일 연결 부분
    pub(super) fn about_install_ui(&mut self, ui: &mut egui::Ui, p: &Palette) -> AboutPending {
        let mut pend = AboutPending::default();
        let mut desk_msg: Option<String> = None;
            ui.label(RichText::new(t!("설치 옵션")).strong()).on_hover_text(t!("파일 연결은 기본으로 꺼 둬요. 켠 항목은 완전 제거로 모두 되돌릴 수 있어요 (관리자 권한 필요 없음)."));
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.install_offer, 0, t!("전체 설치"));
                ui.selectable_value(&mut self.install_offer, 1, t!("부분 설치"));
                ui.selectable_value(&mut self.install_offer, 2, t!("무설치(포터블)"));
            });
            match self.install_offer {
                0 => {
                    ui.label(t!("탐색기 오른쪽 클릭 메뉴, 바탕화면 바로가기, 프로그램 설치(고정 폴더 복사 + 설치된 앱 등록)를 모두 켜요."));
                    win11_box(ui, p, &mut self.win11_menu);
                    if ui.add(widgets::primary_button(t!("전체 설치하기"))).clicked() {
                        pend.apply = Some(desktop::InstallChoices { program: true, shortcut: true, context_menu: true, win11_menu: self.win11_menu });
                    }
                }
                1 => {
                    ui.label(t!("필요한 항목만 고르세요."));
                    widgets::check(ui, &mut self.partial_ctx, t!("탐색기 오른쪽 클릭 메뉴"));
                    widgets::check(ui, &mut self.partial_shortcut, t!("바탕화면 바로가기"));
                    widgets::check(ui, &mut self.partial_program, t!("프로그램 설치 (고정 폴더 복사 + 설치된 앱 등록)"));
                    if self.partial_program {
                        ui.indent("w11", |ui| win11_box(ui, p, &mut self.win11_menu));
                    }
                    if ui.button(t!("고른 항목 적용")).clicked() {
                        pend.apply = Some(desktop::InstallChoices {
                            program: self.partial_program,
                            shortcut: self.partial_shortcut,
                            context_menu: self.partial_ctx,
                            win11_menu: self.partial_program && self.win11_menu,
                        });
                    }
                }
                _ => {
                    ui.label(t!("설치하지 않고 이 실행 파일만으로 써요. 원하면 이 exe 를 가리키는 바로가기나 오른쪽 클릭 메뉴만 추가할 수 있어요."));
                    ui.add(egui::Label::new(RichText::new(t!("포터블 exe 는 윈도우 11 새 메뉴(첫 화면)에 넣을 수 없어요. 오른쪽 클릭 메뉴는 '더 많은 옵션 표시' 안에 생겨요")).color(p.subtext).small()).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(t!("바로가기만 만들기")).clicked() {
                            pend.apply = Some(desktop::InstallChoices { program: false, shortcut: true, context_menu: false, win11_menu: false });
                        }
                        if ui.button(t!("오른쪽 클릭 메뉴만 켜기")).clicked() {
                            pend.apply = Some(desktop::InstallChoices { program: false, shortcut: false, context_menu: true, win11_menu: false });
                        }
                    });
                }
            }
            let inst = if self.desk.installed.is_some() { t!("프로그램 설치됨") } else { t!("프로그램 미설치") };
            let sc = if self.desk.shortcuts.is_empty() { t!("바로가기 없음") } else { t!("바로가기 있음") };
            let cx = if self.desk.context_menu { t!("오른쪽 클릭 켜짐") } else { t!("오른쪽 클릭 꺼짐") };
            ui.label(RichText::new(t!("지금: {inst} · {sc} · {cx}", inst = inst, sc = sc, cx = cx)).color(p.subtext));
            if let Some(p0) = &self.desk.installed {
                if !p0.as_os_str().is_empty() {
                    ui.label(widgets::path_rich(t!("위치: {a0}", a0 = p0.display())).color(p.subtext));
                }
                if hamsooni_zip::win11menu::likely_available() || hamsooni_zip::win11menu::enabled() {
                    let mut on = hamsooni_zip::win11menu::enabled();
                    if widgets::on_off_row(ui, &mut on, t!("윈도우 11 새 메뉴(첫 화면)에 넣기")).changed() {
                        let r = if on { hamsooni_zip::win11menu::enable() } else { hamsooni_zip::win11menu::disable(); Ok(()) };
                        if let Err(e) = r {
                            desk_msg = Some(e);
                        }
                    }
                }
                if !desktop::running_installed_copy() && ui.button(t!("설치된 복사본 덮어쓰기")).clicked() {
                    pend.apply = Some(desktop::InstallChoices { program: true, shortcut: false, context_menu: false, win11_menu: false });
                }
            }
            if let Some(m) = &desk_msg {
                ui.label(RichText::new(m).color(p.danger));
            }
            ui.add_space(4.0);
            if ui.button(t!("🗑 완전 제거…")).on_hover_text(t!("바로가기·시작 항목·연결·오른쪽 클릭 메뉴·임시 폴더를 모두 지우고, 설치했다면 복사본도 지워요")).clicked() {
                pend.remove_dialog = true;
            }
            ui.add_space(8.0);
            widgets::hsep(ui);
            ui.label(RichText::new(t!("기타 옵션")).strong());
            let mut startup = self.desk.startup;
            if widgets::on_off_row(ui, &mut startup, t!("윈도우를 켤 때마다 햄순이zip 창 열기")).changed() {
                match desktop::set_startup(startup) {
                    Ok(()) => { self.desk = desktop::status(); }
                    Err(e) => desk_msg = Some(e),
                }
            }
            ui.label(RichText::new(t!("⚠ 켜면 로그인할 때마다 창이 열려요. 평소에는 꺼 두세요 (켜져 있어도 백그라운드로 상주하지는 않아요)")).color(p.subtext));
            if let Some(place) = self.exe_place {
                let msg = match place {
                    desktop::Place::Downloads => t!("지금 햄순이zip이 「다운로드」 폴더에 있어요. 이 폴더는 정리하다 지우기 쉬워서, 시작 프로그램을 켜면 나중에 찾지 못할 수 있어요. 「전체 설치하기」로 설치하거나 다른 폴더로 옮긴 뒤에 켜 주세요"),
                    desktop::Place::Temp => t!("지금 햄순이zip이 임시 폴더에 있어요. 윈도우나 정리 프로그램이 이 폴더를 비울 수 있어서, 시작 프로그램을 켜면 나중에 찾지 못할 수 있어요. 「전체 설치하기」로 설치하거나 다른 폴더로 옮긴 뒤에 켜 주세요"),
                };
                ui.add(egui::Label::new(RichText::new(msg).color(p.danger)).wrap());
            }
            ui.horizontal_wrapped(|ui| {
                if self.desk.assoc.is_empty() {
                    if ui.button(t!("📎 ZIP·7Z·RAR… 파일을 햄순이zip으로 열기")).on_hover_text(t!("기본은 꺼져 있어요. 이 사용자 계정의 설정만 바꿔요 (관리자 권한 필요 없음).")).clicked() {
                        match desktop::associate(&desktop::all_assoc_exts()) {
                            Ok(r) => {
                                self.desk = desktop::status();
                                pend.assoc_done = Some(r);
                            }
                            Err(e) => desk_msg = Some(e),
                        }
                    }
                } else {
                    ui.label(t!("📎 {a0}개 형식 연결됨", a0 = self.desk.assoc.len()));
                    if ui.button(t!("기본 앱 설정 열기")).clicked() {
                        desktop::open_default_apps();
                    }
                    if ui.button(t!("연결 해제 (원래대로)")).clicked() {
                        desktop::unassociate();
                        self.desk = desktop::status();
                    }
                }
            });
            ui.label(RichText::new(t!("윈도우가 이미 여는 형식은 설정 › 기본 앱에서 고를 수 있어요")).color(p.subtext));
            self.assoc_icons_ui(ui, p);
            // .zip 같은 형식은 윈도우가 지켜서 대신 바꾸지 않음 (UserChoice 를 쓰지 않음) — 사용자가 고르는 길만 알려 줌
            ui.add(egui::Label::new(RichText::new(t!(".zip 도 햄순이zip으로 열려면: 기본 앱에서 햄순이zip을 고르거나, 파일 오른쪽 클릭 › 연결 프로그램 › 다른 앱 선택 › 햄순이zip › 「항상」")).color(p.subtext)).wrap());
        pend
    }

    /// 정보 창에서 누른 것을 처리 (설정 잠금·옛 버전 확인 포함)
    pub(super) fn about_install_apply(&mut self, pend: AboutPending) {
        let mut desk_msg_after: Option<String> = None;
        // 설정 잠금: 연결·오른쪽 클릭 메뉴를 바꾸는 설치 옵션은 잠겨 있으면 막음
        let apply_choices = match pend.apply {
            Some(_) if self.lock_on(hamsooni_zip::lock::Scope::Assoc) => {
                self.lock_refuse(hamsooni_zip::lock::Scope::Assoc);
                None
            }
            c => c,
        };
        // 설치된 것이 더 새 버전이면 말없이 옛것으로 바꾸지 않음 (확인 창으로)
        let apply_choices = match apply_choices {
            Some(c) if c.program && desktop::update_offer() == Some(std::cmp::Ordering::Less) => {
                self.upd = Some(std::cmp::Ordering::Less);
                self.downgrade_ask = true;
                self.about_open = false;
                None
            }
            o => o,
        };
        if let Some(c) = apply_choices {
            match desktop::apply_install(c) {
                Ok(rep) => {
                    let mut lines = rep.lines;
                    if !rep.dir.as_os_str().is_empty() {
                        lines.push(t!("위치: {a0}", a0 = rep.dir.display()));
                    }
                    if c.program {
                        lines.push(t!("지금 실행 중인 이 창은 그대로예요. 설치된 복사본은 시작 메뉴 검색이나 바로가기로 열 수 있어요").into());
                    }
                    let title = if c.program || c.shortcut || c.context_menu { t!("적용했어요! 🎉") } else { t!("포터블로 둘게요") };
                    self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: title.into(), lines, reveal: if c.program { Some(rep.exe) } else { None } });
                    self.about_open = false;
                }
                Err(e) => desk_msg_after = Some(e),
            }
            self.desk = desktop::status();
        }
        if let Some(e) = desk_msg_after {
            self.error(t!("설치하지 못했어요"), e);
        }
        if let Some(r) = pend.assoc_done {
            self.set_notice(assoc_notice(&r));
            if !r.open_with_only.is_empty() {
                desktop::open_default_apps();
            }
        }
        if pend.remove_dialog {
            self.remove_open = true;
            self.remove_report = None;
            self.about_open = false;
        }
    }

    /// 설치된 햄순이zip 보다 새것이면 '업데이트', 옛것이면 알리기만(바꾸려면 한 번 더 확인)
    pub(super) fn update_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let Some(o) = self.upd else { return };
        let me = desktop::build_label(&desktop::my_build());
        let inst = desktop::installed_build().map(|b| desktop::build_label(&b)).unwrap_or_else(|| env!("HZ_VERSION").to_string());
        let mut action = 0; // 1=업데이트 2=옛것으로 3=닫기
        let busy = self.job.is_some();
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.5, p.accent)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::hamster(ui, 30.0);
                if o.is_gt() {
                    ui.add(egui::Label::new(RichText::new(t!("이 햄순이zip({a0})이 설치된 것({a1})보다 새 버전이에요. 설치된 것을 이걸로 바꿀까요? 설정·파일 연결·메뉴는 그대로예요", a0 = me, a1 = inst)).color(p.text)).wrap());
                } else {
                    ui.add(egui::Label::new(RichText::new(t!("이 햄순이zip({a0})은 설치된 것({a1})보다 옛 버전이에요. 설치된 것은 그대로 둬요", a0 = me, a1 = inst)).color(p.text)).wrap());
                }
            });
            ui.horizontal_wrapped(|ui| {
                if o.is_gt() {
                    if crate::widgets::add_enabled(ui, !busy, egui::Button::new(RichText::new(t!("업데이트")).color(egui::Color32::WHITE).strong()).fill(p.accent)).clicked() {
                        action = 1;
                    }
                    if ui.small_button(t!("나중에")).clicked() {
                        action = 3;
                    }
                } else {
                    if crate::widgets::add_enabled(ui, !busy, egui::Button::new(t!("옛 버전으로 바꾸기…"))).clicked() {
                        action = 2;
                    }
                    if widgets::named(ui.small_button("×"), t!("닫기")).on_hover_text(t!("닫기")).clicked() {
                        action = 3;
                    }
                }
            });
        });
        ui.add_space(8.0);
        match action {
            1 | 2 => {
                if action == 2 {
                    self.downgrade_ask = true;
                } else {
                    self.do_update(false);
                }
            }
            3 => self.upd = None,
            _ => {}
        }
    }

    /// 옛 버전으로 바꾸기 전 확인 창
    pub(super) fn downgrade_window(&mut self, ctx: &egui::Context, _p: &Palette) {
        if !self.downgrade_ask {
            return;
        }
        let me = desktop::build_label(&desktop::my_build());
        let inst = desktop::installed_build().map(|b| desktop::build_label(&b)).unwrap_or_else(|| env!("HZ_VERSION").to_string());
        let (mut go, mut no) = (false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("옛 버전으로 바꿀까요?"), 440.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            ui.add(egui::Label::new(t!("설치된 햄순이zip({a0})을 이 옛 버전({a1})으로 바꿔요. 새 버전에만 있는 기능은 없어져요. 설정·파일 연결은 그대로예요", a0 = inst, a1 = me)).wrap());
            let a = widgets::dialog_actions_with(ui, widgets::MainBtn::Danger(t!("옛 버전으로 바꾸기")), &[], Some(t!("취소")), widgets::DialogActionOpts { lock_id: Some("downgrade"), ..Default::default() });
            go = a.main;
            no = a.cancel;
        }));
        if go {
            self.downgrade_ask = false;
            self.do_update(true);
        } else if !open || no {
            self.downgrade_ask = false;
        }
    }

    fn do_update(&mut self, allow_downgrade: bool) {
        match desktop::update(allow_downgrade) {
            Ok(rep) => {
                let mut lines = vec![t!("설치된 햄순이zip을 {a0}(으)로 바꿨어요. 설정·파일 연결·메뉴는 그대로예요", a0 = desktop::build_label(&desktop::my_build()))];
                lines.extend(rep.lines);
                self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("업데이트했어요 🎉").into(), lines, reveal: Some(rep.exe) });
                self.upd = None;
                self.desk = desktop::status();
            }
            Err(e) => self.error(t!("업데이트하지 못했어요"), format!("{e}\n{}", t!("원래 설치된 것은 그대로예요"))),
        }
    }

    /// 완전 제거 확인/결과 창
    pub(super) fn remove_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.remove_open {
            return;
        }
        let mut open = true;
        let mut do_it = false;
        let mut close_app = false;
        let has_report = self.remove_report.is_some();
        let mut close_clicked = false;
        let mut cancel_clicked = false;
        widgets::dialog(ctx, t!("🗑 완전 제거"), 460.0).open(&mut open).show(ctx, |ui| widgets::dialog_scroll_footer(ui, |ui| {
            if let Some(lines) = &self.remove_report {
                ui.label(RichText::new(t!("정리했어요")).strong());
                for l in lines {
                    ui.label(widgets::rich_for_maybe_path(l).color(p.subtext));
                }
            } else {
                ui.label(t!("햄순이zip이 만든 흔적을 모두 지워요:"));
                for l in [
                    t!("• 바탕화면/시작 메뉴의 바로가기"),
                    t!("• 시작 프로그램 항목"),
                    t!("• 파일 형식 연결 (원래 기본 프로그램으로 되돌려요)"),
                    t!("• 탐색기 오른쪽 클릭 메뉴 항목"),
                    t!("• 설치된 앱·기본 앱 목록 등록과 설치된 복사본(설치했다면)"),
                    t!("• 임시 폴더와 충돌 보고서 (%LOCALAPPDATA%\\HamsooniZip, 포터블이면 exe 옆 폴더)"),
                ] {
                    ui.label(RichText::new(l).color(p.subtext));
                }
                ui.add_space(4.0);
                widgets::check(ui, &mut self.remove_exe, t!("프로그램 파일(exe)도 함께 지우기"));
                // 설정 폴더도 지울지 묻기 (끄면 다시 설치할 때 설정이 그대로)
                widgets::check(ui, &mut self.remove_settings, t!("설정과 보관된 이전 설정도 지우기"));
                let folder = hamsooni_zip::settings::Settings::path().parent().map(|d| d.display().to_string()).unwrap_or_default();
                ui.add(egui::Label::new(widgets::path_rich(t!("설정 폴더: {a0}", a0 = folder)).color(p.subtext)).wrap());
                ui.label(RichText::new(t!("압축하거나 푼 파일들은 건드리지 않아요")).color(p.subtext));
            }
        }, |ui| {
            if has_report {
                let a = widgets::dialog_actions(ui, widgets::MainBtn::None, &[], Some(t!("닫기")));
                close_clicked = a.cancel;
            } else {
                let a = widgets::dialog_actions(ui, widgets::MainBtn::Danger(t!("완전 제거")), &[], Some(t!("취소")));
                if a.main {
                    do_it = true;
                }
                if a.cancel {
                    cancel_clicked = true;
                }
            }
        }));
        if close_clicked {
            close_app = self.remove_exe;
            self.remove_open = false;
        }
        if cancel_clicked {
            self.remove_open = false;
        }
        if do_it {
            let rep = desktop::complete_removal(self.remove_exe, !self.remove_settings);
            let mut lines = rep.lines;
            if let Some(m) = rep.exe_delete {
                lines.push(m);
            }
            self.remove_report = Some(lines);
            self.desk = desktop::status();
        }
        if !open {
            close_app = self.remove_report.is_some() && self.remove_exe;
            self.remove_open = false;
        }
        if !self.remove_open {
            self.remove_report = None;
        }
        if close_app {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// 「윈도우 11 새 메뉴에도 넣기」 체크 + 한 줄 설명 (설치할 때만, 기본 꺼짐)
fn win11_box(ui: &mut egui::Ui, p: &crate::theme::Palette, on: &mut bool) {
    if !hamsooni_zip::win11menu::supported() {
        return;
    }
    if !hamsooni_zip::win11menu::likely_available() {
        // 서명 없는 빌드 + 개발자 모드 꺼짐: 윈도우가 거절하므로 고르지 못하게 하고 이유만
        *on = false;
        ui.add(egui::Label::new(RichText::new(t!("윈도우 11 새 메뉴(첫 화면)는 이 PC에서 넣을 수 없을 수 있어요. 지금은 '더 많은 옵션 표시' 안의 메뉴를 써요")).color(p.subtext).small()).wrap());
        return;
    }
    widgets::on_off_row(ui, on, t!("윈도우 11 새 메뉴(첫 화면)에도 넣기"));
    ui.add(egui::Label::new(RichText::new(t!("'더 많은 옵션 표시'를 누르지 않아도 바로 보여요. 설치한 햄순이zip만 가능하고, 끄면 깨끗이 지워져요")).color(p.subtext).small()).wrap());

}
