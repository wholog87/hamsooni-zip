//! 프로그램을 옮겨서 윈도우에 등록된 위치(파일 연결·시작 프로그램·설치한 복사본)가 비었을 때 고칠지 묻는 창.
//! 레지스트리와 파일 존재만 읽고, 고치기를 눌렀을 때만 켜 두었던 항목을 지금 위치로 다시 쓴다.
use super::*;
use hamsooni_zip::desktop;

impl App {
    /// 평소처럼 켰을 때 한 번
    pub(super) fn moved_startup(&mut self) {
        if std::env::var_os("HZ_UI_SHOW").is_some() || std::env::var_os("HZ_UI_AUDIT").is_some() || cfg!(test) || !self.settings.first_run_done {
            return;
        }
        if self.lock_on(hamsooni_zip::lock::Scope::Assoc) {
            return;
        }
        self.moved_ask = desktop::moved_check();
    }

    pub(super) fn moved_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(m) = self.moved_ask.take() else { return };
        let (mut fix, mut keep) = (false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("프로그램 위치가 바뀐 것 같아요"), 480.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            ui.add(egui::Label::new(t!("윈도우에 등록된 햄순이zip이 예전 위치를 가리켜요. 그대로 두면 압축 파일을 두 번 눌러도 열리지 않을 수 있어요")).wrap());
            if let Some(old) = &m.old {
                ui.add(egui::Label::new(widgets::path_rich(t!("예전 위치: {a0}", a0 = old.display())).color(p.subtext)).wrap());
            }
            if let Ok(now) = std::env::current_exe() {
                ui.add(egui::Label::new(widgets::path_rich(t!("지금 위치: {a0}", a0 = now.display())).color(p.subtext)).wrap());
            }
            ui.add_space(4.0);
            if m.assoc {
                ui.label(format!("• {}", t!("파일 연결")));
            }
            if m.startup {
                ui.label(format!("• {}", t!("시작 프로그램")));
            }
            if m.installed_missing {
                ui.add(egui::Label::new(format!("• {}", t!("설치한 복사본이 없어졌어요 (예약 압축도 멈춰 있을 수 있어요)"))).wrap());
            }
            let note = if m.installed_missing { t!("「지금 위치로 고치기」를 누르면 다시 설치해요 (「전체 설치하기」와 같아요)") } else { t!("고쳐도 새로 켜지는 것은 없어요. 켜 두었던 것만 지금 위치로 다시 써요") };
            ui.add(egui::Label::new(RichText::new(note).small().color(p.subtext)).wrap());
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("지금 위치로 고치기")), &[], Some(t!("그대로 두기")));
            fix = a.main;
            keep = a.cancel;
        }));
        if fix {
            match desktop::fix_moved(&m) {
                Ok(lines) => self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("위치를 고쳤어요 ✅").into(), lines, reveal: None }),
                Err(e) => self.error(t!("위치를 고치지 못했어요"), e),
            }
            self.sched_restore_after_fix();
        } else if open && !keep {
            self.moved_ask = Some(m);
        }
    }

    /// 설치한 복사본을 다시 깔았다면 예약 작업도 새 복사본을 가리키는지 한 번 더 본다
    fn sched_restore_after_fix(&mut self) {
        self.sched.reload();
        let health = hamsooni_zip::schedule::task_health(&self.sched.list);
        self.sched.stale = health.ids();
        self.sched.query_failed = health.query_failed;
    }
}

impl App {
    /// 평소처럼 켰을 때 한 번: 켜 두었던 메뉴·연결이 윈도우에 없으면 물음
    pub(super) fn drift_startup(&mut self) {
        if std::env::var_os("HZ_UI_SHOW").is_some() || std::env::var_os("HZ_UI_AUDIT").is_some() || cfg!(test) || !self.settings.first_run_done {
            return;
        }
        if self.lock_on(hamsooni_zip::lock::Scope::Assoc) {
            return;
        }
        if self.moved_ask.is_some() {
            return;
        }
        self.os_drift = desktop::drift_check();
    }

    pub(super) fn drift_window(&mut self, ctx: &egui::Context, _p: &Palette) {
        if self.moved_ask.is_some() {
            return;
        }
        let Some(d) = self.os_drift.take() else { return };
        let (mut fix, mut keep) = (false, false);
        let mut open = true;
        let only_wrong = d.assoc_wrong && !d.context_menu && !d.win11_menu && d.assoc_missing.is_empty();
        let title = if only_wrong {
            t!("파일 연결이 다른 프로그램을 가리켜요")
        } else {
            t!("등록해 둔 항목이 꺼져 있어요")
        };
        widgets::dialog(ctx, title, 480.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            if only_wrong {
                ui.add(egui::Label::new(t!("이 앱으로 다시 연결할 수 있어요.")).wrap());
            } else {
                ui.add(egui::Label::new(t!("업데이트 뒤에 가끔 이렇게 돼요")).wrap());
                widgets::info_mark(ui, t!("기본 앱을 다른 프로그램으로 바꾼 것은 그대로 둬요. 다시 켜도 기본 앱은 바꾸지 않아요"));
                ui.add_space(4.0);
                if d.context_menu {
                    ui.label(format!("• {}", t!("오른쪽 클릭 메뉴")));
                }
                if d.win11_menu {
                    ui.label(format!("• {}", t!("윈도우 11 새 메뉴")));
                }
                if !d.assoc_missing.is_empty() {
                    ui.add(egui::Label::new(format!("• {}", t!("파일 연결 {a0}개", a0 = d.assoc_missing.len()))).wrap());
                }
                if d.assoc_wrong {
                    ui.add(egui::Label::new(format!("• {}", t!("파일 연결이 다른 프로그램을 가리켜요"))).wrap());
                }
            }
            ui.add_space(4.0);
            let main = if d.assoc_wrong { t!("연결 고치기") } else { t!("다시 켜기") };
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(main), &[], Some(t!("그대로 두기")));
            fix = a.main;
            keep = a.cancel;
        }));
        if fix {
            match desktop::fix_drift(&d) {
                Ok(lines) => self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("등록을 다시 켰어요").into(), lines, reveal: None }),
                Err(e) => self.error(t!("다시 켜지 못했어요"), e),
            }
        } else if keep {
            desktop::accept_current();
        } else if open {
            self.os_drift = Some(d);
        }
    }
}
