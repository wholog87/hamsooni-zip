//! 「예약 압축」 창 (설정 ▸ 예약 압축…). 보조 수단 안내, 목록(마지막 결과·실패는 빨간 글씨), 새 예약·고치기·지우기·모두 지우기
//! 앱을 켤 때 놓친 예약 묻기. 실제 실행은 작업 스케줄러가 부르는 `--run-schedule` (지금 실행도 같은 길).
use super::*;
use hamsooni_zip::schedule::{self as sch, Repeat, Schedule, Status};

#[derive(Default)]
pub(super) struct SchedUi {
    pub open: bool,
    pub list: Vec<Schedule>,
    pub states: Vec<sch::State>,
    pub form: Option<Schedule>,
    pub ack_ask: bool,
    pub del_ask: Option<u32>,
    pub all_ask: bool,
    pub note: Option<(bool, String)>,
    /// 앱을 켤 때 찾은 놓친 예약 (id, 예정 시각)
    pub missed: Vec<(u32, i64)>,
    /// 아직 못 본 실패 기록 (앱을 평소처럼 켤 때 한 번 읽음)
    pub failed: Vec<sch::Unseen>,
    /// 창을 열 때 한 번 센 등록된 작업 수 (매 프레임 schtasks를 부르지 않도록)
    pub tasks: usize,
    /// 설치하기로 설치한 복사본이 있는가 (창을 열 때 한 번 읽음). 없으면 새 예약·켜기를 막음
    pub avail: bool,
    pub cal: Option<super::schedule_cal::CalUi>,
    /// 작업 스케줄러와 맞지 않는 켜 둔 예약 (창을 열 때 한 번 읽음)
    pub stale: Vec<u32>,
    /// 작업 스케줄러 목록을 읽지 못함 (서비스가 꺼졌거나 막힘)
    pub query_failed: bool,
    /// 첫 예약 저장 뒤 성공 알림을 켤지 묻는 창
    pub notify_ask: bool,
    /// 실패 기록을 배지로만 알리고 창은 띄우지 않음
    pub failed_quiet: bool,
    /// 「지금 다시 하기」를 최근에 누른 예약·시각(ms). 같은 예약을 아주 짧게 두 번 누르는 것을 막음
    pub retry_at: Option<(u32, i64)>,
    /// 다시 하기를 눌렀는데 아직 저장 위치가 없을 때 그 예약 아래에 보여 줄 말
    pub retry_note: Option<(u32, String)>,
    /// 고치는 예약의 암호 칸 (창을 닫거나 저장하면 0 으로 덮음)
    pub pwf: SchedPw,
    /// 이번 실행에서 백신 상태를 이미 읽었음 (암호를 켜거나 저장할 때 한 번만)
    pub av_checked: bool,
    /// 「실시간 보호가 꺼져 있어요」 안내 창
    pub av_ask: bool,
    /// 「백업 기록 보기」 창: 백업 압축 파일 안의 기록을 읽어 보여 줌. 닫으면 사라지고 파일로 저장하지 않음
    pub view: Option<NoteView>,
}

/// 예약 백업 암호 칸. 암호는 여기(0 으로 덮는 칸)와 키 파일(DPAPI)에만.
#[derive(Default)]
pub(super) struct SchedPw {
    pub cur: PwField,
    pub pw: PwField,
    pub pw2: PwField,
    /// 「잊으면 풀 수 없어요」를 읽었다고 누름
    pub ack: bool,
    pub change: bool,
    pub forgot: bool,
    /// 이 창에서 암호를 처음 켤 때 7Z(이름 숨김)를 한 번 골라 줬는가
    pub picked_7z: bool,
    /// 이번 프레임에 암호를 켰음 (백신 상태 안내를 한 번 볼 때)
    pub turned_on: bool,
}

/// 이 예약에 이미 저장된 암호가 있는가 (목록의 원래 예약 기준)
fn had_pw(list: &[Schedule], id: u32) -> Option<Schedule> {
    list.iter().find(|o| o.id == id && o.pw).cloned()
}

pub(super) struct NoteView {
    pub title: String,
    pub slot: std::sync::Arc<std::sync::Mutex<Option<Result<String, String>>>>,
}

impl SchedUi {
    pub fn reload(&mut self) {
        self.list = sch::load();
        self.states = self.list.iter().map(|s| sch::load_state(s.id)).collect();
    }
    /// 앱을 켤 때 한 번
    pub fn find_missed(&mut self) {
        self.reload();
        let now = hamsooni_zip::platform::local_now_secs();
        self.missed = self.list.iter().zip(&self.states).flat_map(|(s, st)| sch::missed_list(s, st, now).into_iter().map(|d| (s.id, d))).collect();
    }
}

/// 「지금 실행」: 작업 스케줄러와 같은 길(별도 프로세스)로
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn ui_test_mode() -> bool {
    std::env::var_os("HZ_UI_SHOW").is_some() || std::env::var_os("HZ_UI_MOUSE").is_some() || std::env::var_os("HZ_UI_AUDIT").is_some()
}

fn spawn_run(id: u32) -> Result<(), String> {
    // 화면 검사(장면·마우스·잘림)에서는 실제로 실행하지 않음
    if ui_test_mode() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).arg("--run-schedule").arg(id.to_string()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

impl App {
    pub(super) fn open_schedules(&mut self) {
        self.sched.reload();
        self.sched.tasks = sch::registered_tasks().len();
        self.sched.avail = sch::available();
        let health = if self.sched.avail { sch::task_health(&self.sched.list) } else { sch::TaskHealth::default() };
        self.sched.stale = health.ids();
        self.sched.query_failed = health.query_failed;
        self.sched.open = true;
    }


    pub(super) fn notice_run_missed(&mut self, id: u32, due: i64) {
        let Some(s) = self.sched.list.iter().find(|s| s.id == id).cloned() else { return };
        if let Err(e) = spawn_run(id) {
            self.error(t!("예약 압축을 실행하지 못했어요"), e);
        }
        let now = hamsooni_zip::platform::local_now_secs();
        if let Some(done) = sch::last_due(&s, now) {
            self.sched.missed.retain(|&(i, d)| i != id || d > done);
        }
        self.notice_log.entries.retain(|e| e.key != format!("sched-missed:{id}"));
        if std::env::var_os("HZ_UI_SHOW").is_none() && !cfg!(test) {
            let _ = hamsooni_zip::noticelog::save(&self.notice_log);
        }
        self.sched.reload();
        let _ = due;
    }

    pub(super) fn notice_skip_missed(&mut self, id: u32, due: i64) {
        let Some(s) = self.sched.list.iter().find(|s| s.id == id).cloned() else { return };
        let now = hamsooni_zip::platform::local_now_secs();
        sch::skip_missed(&s, due, now);
        self.sched.missed.retain(|&(i, d)| i != id || d != due);
        self.notice_log.entries.retain(|e| e.key != format!("sched-missed:{id}"));
        if std::env::var_os("HZ_UI_SHOW").is_none() && !cfg!(test) {
            let _ = hamsooni_zip::noticelog::save(&self.notice_log);
        }
        self.sched.reload();
    }

    /// 새 예약 저장(또는 고친 것): 목록 저장 → 작업 등록. 등록이 안 되면 꺼 두고 진짜 이유를 보여 줌
    pub(super) fn sched_save_form(&mut self, mut s: Schedule) {
        if s.enabled && !sch::available() {
            self.sched.avail = false;
            self.sched.note = Some((true, super::seam::sched_install_first_note()));
            self.sched.form = Some(s);
            return;
        }
        sch::prepare_clock(&mut s);
        sch::prepare_folders(&mut s);
        if let Err(w) = sch::validate(&s) {
            self.sched.note = Some((true, w.to_string()));
            self.sched.form = Some(s);
            return;
        }
        let trimmed = match sch::prepared_prefix(&s.prefix) {
            Ok((p, trim)) => {
                s.prefix = p;
                trim
            }
            Err(w) => {
                self.sched.note = Some((true, w.to_string()));
                self.sched.form = Some(s);
                return;
            }
        };
        let mut list = sch::load();
        let was_empty = list.is_empty();
        let is_new = s.id == 0;
        if s.id == 0 {
            if list.len() >= sch::MAX {
                self.sched.note = Some((true, t!("예약은 {a0}개까지 만들 수 있어요", a0 = sch::MAX)));
                return;
            }
            s.id = sch::next_id(&list);
            s.created = hamsooni_zip::platform::local_now_secs();
        }
        let orig = list.iter().find(|o| o.id == s.id).cloned();
        let new_pw = match check_pw_form(&s, orig.as_ref().filter(|o| o.pw), &mut self.sched.pwf) {
            Ok(v) => v,
            Err(w) => {
                self.sched.note = Some((true, w));
                self.sched.form = Some(s);
                return;
            }
        };
        if s.pw {
            self.sched_av_check();
            if let Some(pw) = new_pw {
                let key = hamsooni_zip::schedpw::new_key_id();
                let gen = orig.as_ref().map(|o| o.pwgen.saturating_add(1).max(1)).unwrap_or(1);
                if let Err(e) = hamsooni_zip::schedpw::store(s.id, &key, gen, &pw) {
                    self.sched.note = Some((true, hamsooni_zip::i18n::unpack(&e.reason())));
                    self.sched.form = Some(s);
                    return;
                }
                s.pwkey = key;
                s.pwgen = gen;
            } else if let Some(o) = &orig {
                s.pwkey = o.pwkey.clone();
                s.pwgen = o.pwgen;
            }
        } else if orig.as_ref().is_some_and(|o| o.pw) || hamsooni_zip::schedpw::has_key_file(s.id) {
            hamsooni_zip::schedpw::forget(s.id);
            s.pwkey.clear();
            s.pwgen = 0;
        }
        if is_new {
            list.push(s.clone());
        } else if let Some(o) = list.iter_mut().find(|o| o.id == s.id) {
            *o = s.clone();
        }
        let reg = if s.enabled { sch::register(&s) } else { sch::unregister(s.id) };
        if let Err(e) = reg {
            if let Some(o) = list.iter_mut().find(|o| o.id == s.id) {
                o.enabled = false;
            }
            self.sched.note = Some((true, t!("작업 스케줄러에 등록하지 못해 꺼 두었어요: {a0}", a0 = e)));
        } else {
            let mut msg = t!("저장했어요. 다음: {a0}", a0 = sch::next_due(&s, hamsooni_zip::platform::local_now_secs()).map(sch::stamp_display).unwrap_or_default());
            if trimmed {
                msg = format!("{} · {}", msg, t!("이름이 너무 길어 앞부분만 남겼어요"));
            }
            if let Some((name, at)) = sch::close_to_others(&list, &s, hamsooni_zip::platform::local_now_secs(), 30).into_iter().next() {
                msg = format!("{} · {}", msg, t!("다른 예약 「{a0}」과(와) 시각이 가까워요 ({a1}). 함께 실행되면 디스크를 같이 써서 느려질 수 있어요. 시각을 조금 띄우면 좋아요", a0 = name, a1 = sch::stamp_display(at)));
            }
            self.sched.note = Some((false, msg));
        }
        if let Err(e) = sch::save(&list) {
            self.sched.note = Some((true, e.to_string()));
        } else if self.settings.should_ask_sched_ok_notify(is_new, was_empty) {
            self.sched.notify_ask = true;
        }
        self.sched.pwf = SchedPw::default();
        self.sched.reload();
    }

    pub(super) fn sched_delete(&mut self, id: u32) {
        match sch::unregister(id) {
            Ok(()) => {
                let mut list = sch::load();
                list.retain(|s| s.id != id);
                let _ = sch::save(&list);
                sch::forget_files(id);
                self.sched.note = Some((false, t!("예약을 지웠어요 (작업 스케줄러 작업도 지움, 만든 압축 파일은 그대로)").into()));
            }
            Err(e) => self.sched.note = Some((true, t!("작업 스케줄러에서 지우지 못했어요: {a0}", a0 = e))),
        }
        self.sched.reload();
    }

    pub(super) fn sched_remove_all(&mut self) {
        let (n, bad) = sch::remove_all();
        self.sched.note = Some(if bad.is_empty() { (false, t!("예약을 모두 지웠어요 (작업 {a0}개)", a0 = n)) } else { (true, t!("지우지 못한 작업이 있어요: {a0}", a0 = bad.join(", "))) });
        self.sched.reload();
        self.sched.tasks = sch::registered_tasks().len();
    }

    pub(super) fn schedules_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.sched.open {
            self.sched_list_window(ctx, p);
        }
        // 안내·놓침 창은 목록 창 위에 오도록 나중에 그림
        self.sched_cal_window(ctx, p);
        self.sched_note_window(ctx, p);
        self.sched_missed_window(ctx, p);
        self.sched_failed_window(ctx, p);
        self.sched_ack_window(ctx, p);
        self.sched_ok_notify_ask_window(ctx, p);
        if std::mem::take(&mut self.sched.pwf.turned_on) {
            self.sched_av_check();
        }
        self.sched_av_window(ctx, p);
    }

    /// 예약 암호를 켜거나 저장할 때 한 번: 윈도우 보안 센터가 아는 백신의 실시간 보호 상태만 읽음.
    /// 꺼져 있으면 안내만 하고 기능은 막지 않음. 읽지 못하면(API 없음·서버 윈도우) 조용히 넘어감.
    pub(super) fn sched_av_check(&mut self) {
        if self.sched.av_checked || self.settings.av_hint_off {
            return;
        }
        self.sched.av_checked = true;
        if hamsooni_zip::platform::antivirus_off() == Some(true) {
            self.sched.av_ask = true;
        }
    }

    fn sched_av_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.sched.av_ask || self.sched.notify_ask {
            return;
        }
        let mut open = true;
        let mut never = false;
        let mut ok = false;
        widgets::dialog(ctx, t!("보안 안내"), 460.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(t!("실시간 보호가 꺼져 있어요. 저장된 암호를 지키려면 윈도우 보안이나 쓰시는 백신을 켜 두는 게 좋아요.")).color(p.text)).wrap());
            ui.add_space(8.0);
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("알겠어요")), &[], Some(t!("다시 보지 않기")));
            ok = a.main;
            never = a.cancel;
        }));
        if ok || never || !open {
            self.sched.av_ask = false;
        }
        if never {
            self.settings.av_hint_off = true;
            self.save_settings();
        }
    }

    /// 첫 예약 저장 뒤 한 번: 성공 알림을 켤지. 실패 알림은 이 선택과 상관없이 언제나.
    fn sched_ok_notify_ask_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.sched.notify_ask {
            return;
        }
        let mut open = true;
        let mut choice: Option<bool> = None;
        widgets::dialog(ctx, t!("예약이 끝나면 알려 줄까요?"), 480.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(t!("실패했을 때는 알려 줘요. 나중에 설정에서 켜거나 끌 수 있어요.")).color(p.subtext)).wrap());
            ui.add_space(8.0);
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("알려 줘요")), &[], Some(t!("괜찮아요")));
            let yes = a.main;
            let no = a.cancel;
            if yes {
                choice = Some(true);
            }
            if no {
                choice = Some(false);
            }
        }));
        if !open && choice.is_none() {
            choice = Some(false);
        }
        if let Some(on) = choice {
            self.settings.set_sched_ok_notify(on);
            self.settings.sched_ok_notify_asked = true;
            self.sched.notify_ask = false;
            self.save_settings();
        }
    }

    /// 지난 예약 압축 실패 기록 (알림 대신 다음에 켤 때 첫 화면에). 「확인했어요」를 누르면 봤음으로
    fn sched_failed_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.sched.failed.is_empty() || self.sched.failed_quiet {
            return;
        }
        let mut seen = false;
        let mut show_list = false;
        let mut retry: Option<u32> = None;
        let mut open = true;
        let title = if self.sched.failed.len() == 1 { t!("예약 압축이 실패했어요").to_string() } else { t!("예약 압축 {a0}개가 실패했어요", a0 = self.sched.failed.len()) };
        widgets::dialog(ctx, title, 540.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    for (i, f) in self.sched.failed.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(8.0);
                        }
                        egui::Frame::new()
                            .fill(p.bg)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(egui::CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.add(egui::Label::new(RichText::new(&f.name).strong()).wrap());
                                    sched_status_pill(ui, p, Some(Status::Failed), true);
                                });
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(t!("예정 시각: {a0}", a0 = sch::stamp_display(f.due))).small().color(p.subtext));
                                    ui.label(RichText::new("·").small().color(p.subtext));
                                    ui.label(RichText::new(t!("실행한 시각: {a0}", a0 = sch::stamp_display(f.start))).small().color(p.subtext));
                                });
                                ui.add_space(6.0);
                                egui::Frame::new()
                                    .fill(sched_mix(p.card, p.danger, if p.dark { 0.22 } else { 0.08 }))
                                    .stroke(egui::Stroke::new(1.0, sched_mix(p.border, p.danger, if p.dark { 0.45 } else { 0.28 })))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let reason = t!("이유: {a0}", a0 = hamsooni_zip::i18n::unpack(&f.reason));
                                        let reason = keep_ja_kudasai(ui, reason);
                                        ui.add(egui::Label::new(RichText::new(reason).small().color(p.danger)).wrap());
                                        if let Some((_, n)) = self.sched.retry_note.as_ref().filter(|(id, _)| *id == f.id) {
                                            ui.add_space(4.0);
                                            ui.add(egui::Label::new(RichText::new(n).small().color(p.danger)).wrap());
                                        }
                                    });
                                ui.add_space(8.0);
                                if ui.add(widgets::primary_button(t!("▶ 지금 다시 하기"))).clicked() {
                                    retry = Some(f.id);
                                }
                            });
                    }
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new(t!("예전에 만든 압축 파일은 하나도 지우지 않았어요.")).small().color(p.subtext)).wrap());
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(t!("확인했어요")).clicked() {
                            seen = true;
                        }
                        if ui.button(t!("예약 압축 보기…")).clicked() {
                            seen = true;
                            show_list = true;
                        }
                    });
                },
            );
        });
        if let Some(id) = retry {
            self.sched_retry_failed(id);
        }
        if seen || !open {
            for f in self.sched.failed.drain(..) {
                sch::mark_seen(f.id);
            }
            self.sched.retry_note = None;
        }
        if show_list {
            self.open_schedules();
        }
    }

    /// 실패 창의 「지금 다시 하기」: 한 번만, 잠금이 있으면 건너뛰고, 저장 위치가 없으면 실행하지 않음
    pub(super) fn sched_retry_failed(&mut self, id: u32) {
        if ui_test_mode() {
            return;
        }
        let now = now_ms();
        if !sch::retry_click_ok(self.sched.retry_at, id, now) {
            return;
        }
        self.sched.retry_at = Some((id, now));
        let s = self.sched.list.iter().find(|s| s.id == id).cloned().or_else(|| sch::load().into_iter().find(|s| s.id == id));
        let dests = s.as_ref().map(sch::destinations).unwrap_or_default();
        match sch::plan_retry(id, &dests) {
            sch::RetryPlan::Locked => {
                self.sched.retry_note = Some((id, t!("같은 예약이 이미 실행 중이라 이번은 건너뛰었어요").into()));
            }
            sch::RetryPlan::DestGone(why) => {
                self.sched.retry_note = Some((id, why.clone()));
                if let Some(f) = self.sched.failed.iter_mut().find(|f| f.id == id) {
                    f.reason = why;
                }
            }
            sch::RetryPlan::Run => {
                if let Err(e) = spawn_run(id) {
                    self.sched.retry_note = Some((id, e));
                    return;
                }
                sch::mark_seen(id);
                self.sched.failed.retain(|f| f.id != id);
                if self.sched.retry_note.as_ref().is_some_and(|(i, _)| *i == id) {
                    self.sched.retry_note = None;
                }
            }
        }
    }

    fn sched_list_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let mut open = true;
        let mut open_install = false;
        let mut act: Option<(&str, u32)> = None;
        let mut folders = self.settings.save_folders.clone();
        let mut act2: Option<(&str, u32)> = None;
        let mut folders_changed = false;
        let has_form = self.sched.form.is_some();
        let add_bookmarks = !self.lock_on(hamsooni_zip::lock::Scope::Bookmarks);
        let few_folders = folders.len() < 2;
        let n_list = self.sched.list.len();
        let all_ask = self.sched.all_ask;
        let avail = self.sched.avail;
        let any_task = n_list > 0 || self.sched.tasks > 0;
        widgets::dialog(ctx, t!("⏰ 예약 압축"), 800.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    // 상단 안내 배너: 목록 화면에서는 둥근 알림 카드 1개로 묶고, 새 예약·고치기 폼에서는 세로 여백을 아껴 한 화면에 모든 칸이 보이게 함
                    if has_form {
                        caution(ui, p);
                        if !self.sched.avail && super::seam::sched_unavailable_banner(ui, p) {
                            open_install = true;
                        }
                    } else {
                        egui::Frame::new()
                            .fill(widgets::soft_warn_fill(p))
                            .stroke(egui::Stroke::new(1.0, widgets::soft_warn_stroke(p)))
                            .corner_radius(egui::CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                caution(ui, p);
                                if !self.sched.avail {
                                    ui.add_space(6.0);
                                    if super::seam::sched_unavailable_banner(ui, p) {
                                        open_install = true;
                                    }
                                }
                            });
                    }
                    if self.sched.query_failed {
                        ui.add_space(6.0);
                        sched_query_failed_banner(ui, p);
                    } else if !self.sched.stale.is_empty() {
                        ui.add_space(6.0);
                        if sched_stale_banner(ui, p, self.sched.stale.len()) {
                            act = Some(("fix-stale", 0));
                        }
                    }
                    if let Some((bad, n)) = &self.sched.note {
                        ui.add_space(6.0);
                        let (fill, stroke, fg) = if *bad {
                            (
                                sched_mix(p.card, p.danger, if p.dark { 0.20 } else { 0.08 }),
                                sched_mix(p.border, p.danger, if p.dark { 0.45 } else { 0.30 }),
                                p.danger,
                            )
                        } else {
                            (p.bg, p.border, p.subtext)
                        };
                        egui::Frame::new()
                            .fill(fill)
                            .stroke(egui::Stroke::new(1.0, stroke))
                            .corner_radius(egui::CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(egui::Label::new(RichText::new(n).color(fg)).wrap());
                            });
                    }
                    if !has_form {
                        ui.add_space(8.0);
                    }
                    let orig_prefix = self.sched.form.as_ref().and_then(|f| self.sched.list.iter().find(|s| s.id == f.id).map(|s| s.prefix.clone()));
                    if let Some(f) = self.sched.form.as_mut() {
                        let expert = self.settings.mode == hamsooni_zip::settings::UiMode::Expert;
                        let had = had_pw(&self.sched.list, f.id).is_some();
                        let (enter, bm) = form(ui, p, f, &mut folders, orig_prefix.as_deref(), expert, add_bookmarks, &mut self.sched.pwf, had);
                        folders_changed |= bm;
                        if enter {
                            act = Some(("form-save", 0));
                        }
                        return;
                    }
                    if self.sched.list.is_empty() {
                        egui::Frame::new()
                            .fill(p.bg)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(egui::CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(14, 18))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(t!("아직 예약이 없어요")).color(p.subtext));
                            });
                    }
                    let now = hamsooni_zip::platform::local_now_secs();
                    for (idx, (s, st)) in self.sched.list.iter().zip(&self.sched.states).enumerate() {
                        if idx > 0 {
                            ui.add_space(8.0);
                        }
                        egui::Frame::new()
                            .fill(p.bg)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(egui::CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let wide = ui.available_width() >= 440.0;
                                // 한 줄로 둔 배지가 넓어져, 작은 창에서 이름 옆 남은 폭을 넘어 오른쪽 주기 글자 첫 글자를 가렸음(en "Every"→"very", ru).
                                // 이름+배지+주기+스위치가 한 줄에 다 안 들어가면 배지를 이름 아래 줄에 둔다(주기·스위치는 오른쪽 그대로).
                                let pill_txt = match st.last {
                                    Some(k) => k.text().to_string(),
                                    None if s.enabled => t!("예정").to_string(),
                                    None => String::new(),
                                };
                                let sp = ui.spacing().item_spacing.x;
                                let small_font = egui::TextStyle::Small.resolve(ui.style());
                                let btn_font = egui::TextStyle::Button.resolve(ui.style());
                                let body_font = egui::TextStyle::Body.resolve(ui.style());
                                let (pill_w, right_w, name_w, name_rows, name_last_w) = ui.fonts_mut(|f| {
                                    let pw = if pill_txt.is_empty() { 0.0 } else { f.layout_no_wrap(pill_txt, small_font.clone(), egui::Color32::BLACK).size().x + 18.0 + sp };
                                    let lw = f.layout_no_wrap(t!("켜짐").to_string(), btn_font.clone(), egui::Color32::BLACK).size().x
                                        .max(f.layout_no_wrap(t!("꺼짐").to_string(), btn_font, egui::Color32::BLACK).size().x);
                                    let rw = widgets::ON_OFF_TRACK_W + 8.0 + lw + 4.0 + sp + f.layout_no_wrap(s.when_text(), small_font, egui::Color32::BLACK).size().x;
                                    let g = f.layout_no_wrap(s.name.clone(), body_font.clone(), egui::Color32::BLACK);
                                    let nw = g.size().x;
                                    // 이름이 여러 줄로 접힐 때 마지막 줄 폭 (왼쪽 칸 폭 = 전체 − 오른쪽 − 사이)
                                    let lw = (ui.available_width() - rw - sp).max(40.0);
                                    let wg = f.layout(s.name.clone(), body_font, egui::Color32::BLACK, lw);
                                    let last_w = wg.rows.last().map(|r| r.size.x).unwrap_or(0.0);
                                    (pw, rw, nw, wg.rows.len(), last_w)
                                });
                                let pill_below = wide && name_w + pill_w + right_w + 2.0 * sp > ui.available_width();
                                // 배지를 아래로 내려야 할 때, 이름이 접혀 마지막 줄 옆에 배지가 들어가면 그 옆에 붙인다(줄이 늘지 않음).
                                // 한 줄 이름이면 옆에 못 들어가므로 아래 줄에 둔다(옆에 두면 오른쪽 주기 글자를 가렸음, ru).
                                let pill_beside_last = pill_below && name_rows > 1 && name_last_w + pill_w <= (ui.available_width() - right_w - sp);
                                // 1. 헤더 줄: 좌측 예약 이름 + 상태 배지 / 우측 주기 + 켜기 스위치
                                let mut toggled = false;
                                if wide {
                                    egui::Sides::new().shrink_left().show(
                                        ui,
                                        |ui| {
                                            if pill_beside_last {
                                                // 이름이 두 줄로 접히면 배지를 이름 끝 옆(둘째 줄)에 붙여, 배지 때문에 줄이 하나 더 늘지 않게 함
                                                // (줄이 늘면 fr·ru 작은 창에서 「마지막 실패」 상자가 아래 가장자리에 걸려 반 잘림 보정으로 통째로 가려졌음)
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.add(egui::Label::new(RichText::new(&s.name).strong()).wrap());
                                                    sched_status_pill(ui, p, st.last, s.enabled);
                                                });
                                            } else if pill_below {
                                                ui.vertical(|ui| {
                                                    ui.add(egui::Label::new(RichText::new(&s.name).strong()).wrap());
                                                    sched_status_pill(ui, p, st.last, s.enabled);
                                                });
                                            } else {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.add(egui::Label::new(RichText::new(&s.name).strong()).wrap());
                                                    sched_status_pill(ui, p, st.last, s.enabled);
                                                });
                                            }
                                        },
                                        |ui| {
                                            let mut on = s.enabled;
                                            let r = ui.add_enabled_ui(avail || s.enabled, |ui| widgets::on_off_switch(ui, &mut on, t!("켜기"))).inner;
                                            if r.changed() {
                                                toggled = true;
                                            }
                                            ui.add_space(4.0);
                                            ui.label(RichText::new(s.when_text()).small().color(p.subtext));
                                        },
                                    );
                                } else {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add(egui::Label::new(RichText::new(&s.name).strong()).wrap());
                                        sched_status_pill(ui, p, st.last, s.enabled);
                                    });
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add(egui::Label::new(RichText::new(s.when_text()).small().color(p.subtext)).wrap());
                                        let mut on = s.enabled;
                                        let r = ui.add_enabled_ui(avail || s.enabled, |ui| widgets::on_off_switch(ui, &mut on, t!("켜기"))).inner;
                                        if r.changed() {
                                            toggled = true;
                                        }
                                    });
                                }
                                if toggled {
                                    act = Some(("toggle", s.id));
                                }

                                // 2. 경로 줄: 짧은 폴더명 → 저장 폴더명 (마우스 올리면 전체 경로)
                                ui.add_space(4.0);
                                let full_path = format!("{} → {}", s.src.display(), s.dest.display());
                                let half_w = ((ui.available_width() - 42.0) * 0.5).max(80.0);
                                let src_short = widgets::elide_middle_ui(ui, &sched_short_folder(&s.src), half_w, egui::TextStyle::Small);
                                let dest_short = widgets::elide_middle_ui(ui, &sched_short_folder(&s.dest), half_w, egui::TextStyle::Small);
                                ui.add(
                                    egui::Label::new(RichText::new(format!("{}  →  {}", src_short, dest_short)).small().color(p.subtext))
                                        .wrap()
                                        .sense(egui::Sense::hover()),
                                )
                                .on_hover_text(full_path);

                                // 3. 실행 상태 & 다음 실행 시각 줄
                                ui.add_space(6.0);
                                let bad = matches!(st.last, Some(Status::Failed) | Some(Status::Missed));
                                let warn = matches!(st.last, Some(Status::Check));
                                let last = match st.last {
                                    Some(k) if st.reason.is_empty() => format!("{}: {} · {}", t!("마지막"), k.text(), sch::stamp_display(st.last_start)),
                                    Some(k) => format!("{}: {} · {} — {}", t!("마지막"), k.text(), sch::stamp_display(st.last_start), hamsooni_zip::i18n::unpack(&st.reason)),
                                    None => t!("아직 실행한 적 없어요").into(),
                                };
                                let next_str = if s.enabled {
                                    sch::next_due(s, now).map(|n| t!("다음: {a0}", a0 = sch::stamp_display(n)))
                                } else {
                                    None
                                };
                                if bad {
                                    egui::Frame::new()
                                        .fill(sched_mix(p.card, p.danger, if p.dark { 0.22 } else { 0.08 }))
                                        .stroke(egui::Stroke::new(1.0, sched_mix(p.border, p.danger, if p.dark { 0.45 } else { 0.28 })))
                                        .corner_radius(egui::CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            // 프랑스어 닫는 따옴표 「 ».」가 혼자 다음 줄로 떨어졌음. 따옴표 안쪽 빈칸을 줄바꿈 없는 빈칸으로
                                            let last = last.replace("« ", "«\u{a0}").replace(" »", "\u{a0}»");
                                            let last = keep_ja_kudasai(ui, last);
                                            ui.add(egui::Label::new(RichText::new(last).small().color(p.danger)).wrap());
                                        });
                                    if let Some(ns) = next_str {
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(ns).small().color(p.subtext));
                                    }
                                } else {
                                    let last_color = if warn {
                                        if p.dark { p.folder } else { egui::Color32::from_rgb(168, 102, 10) }
                                    } else {
                                        p.subtext
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add(egui::Label::new(RichText::new(last).small().color(last_color)).wrap());
                                        if let Some(ns) = next_str {
                                            ui.label(RichText::new("·").small().color(p.subtext));
                                            ui.label(RichText::new(ns).small().color(p.subtext));
                                        }
                                    });
                                }

                                // 4. 하단 액션 줄 (얇은 구분선 + 좌측 주요 액션 / 우측 지우기 분리)
                                ui.add_space(6.0);
                                let line_w = ui.available_width();
                                let (line_rect, _) = ui.allocate_exact_size(egui::vec2(line_w, 1.0), egui::Sense::hover());
                                ui.painter().hline(line_rect.x_range(), line_rect.center().y, egui::Stroke::new(1.0, sched_mix(p.bg, p.border, 0.75)));
                                ui.add_space(6.0);

                                let show_note_btn = s.use_note() && !st.output.is_empty() && matches!(st.last, Some(Status::Normal | Status::Late | Status::Check));
                                if wide {
                                    let mut left_act: Option<&str> = None;
                                    let mut del_clicked = false;
                                    egui::Sides::new().shrink_left().show(
                                        ui,
                                        |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                if ui.small_button(t!("▶ 지금 실행")).clicked() {
                                                    left_act = Some("run");
                                                }
                                                if ui.small_button(t!("📅 달력")).clicked() {
                                                    left_act = Some("cal");
                                                }
                                                if show_note_btn && ui.small_button(t!("📄 백업 기록 보기")).clicked() {
                                                    left_act = Some("note-view");
                                                }
                                                if crate::widgets::add_enabled(ui, avail, egui::Button::new(t!("고치기")).small()).clicked() {
                                                    left_act = Some("edit");
                                                }
                                            });
                                        },
                                        |ui| {
                                            if ui.small_button(RichText::new(t!("🗑 지우기")).color(p.danger)).clicked() {
                                                del_clicked = true;
                                            }
                                        },
                                    );
                                    if let Some(a) = left_act {
                                        act = Some((a, s.id));
                                    } else if del_clicked {
                                        act = Some(("del", s.id));
                                    }
                                } else {
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.small_button(t!("▶ 지금 실행")).clicked() {
                                            act = Some(("run", s.id));
                                        }
                                        if ui.small_button(t!("📅 달력")).clicked() {
                                            act = Some(("cal", s.id));
                                        }
                                        if show_note_btn && ui.small_button(t!("📄 백업 기록 보기")).clicked() {
                                            act = Some(("note-view", s.id));
                                        }
                                        if crate::widgets::add_enabled(ui, avail, egui::Button::new(t!("고치기")).small()).clicked() {
                                            act = Some(("edit", s.id));
                                        }
                                        if ui.small_button(RichText::new(t!("🗑 지우기")).color(p.danger)).clicked() {
                                            act = Some(("del", s.id));
                                        }
                                    });
                                }

                                if self.sched.del_ask == Some(s.id) {
                                    ui.add_space(6.0);
                                    egui::Frame::new()
                                        .fill(sched_mix(p.card, p.danger, if p.dark { 0.22 } else { 0.08 }))
                                        .stroke(egui::Stroke::new(1.0, sched_mix(p.border, p.danger, if p.dark { 0.45 } else { 0.30 })))
                                        .corner_radius(egui::CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.add(egui::Label::new(RichText::new(t!("이 예약을 지울까요? (만든 압축 파일은 지우지 않아요)")).color(p.danger)).wrap());
                                            ui.add_space(4.0);
                                            let lock = format!("sched-del-{}", s.id);
                                            let a = widgets::dialog_actions_with(
                                                ui,
                                                widgets::MainBtn::Danger(t!("지우기")),
                                                &[],
                                                Some(t!("취소")),
                                                widgets::DialogActionOpts { lock_id: Some(&lock), ..Default::default() },
                                            );
                                            if a.main {
                                                act = Some(("del-yes", s.id));
                                            } else if a.cancel {
                                                act = Some(("del-no", s.id));
                                            }
                                        });
                                }
                            });
                    }
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new(t!("기록은 이 PC 에만 남아요 (schedule-log.txt). 예약 백업 암호는 이 PC의 이 윈도우 사용자만 쓸 수 있게 잠가서 따로 저장해요.")).small().color(p.subtext)).wrap());
                },
                |ui| {
                    if has_form {
                        let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("저장")), &[], Some(t!("취소")));
                        if a.main {
                            act2 = Some(("form-save", 0));
                        } else if a.cancel {
                            act2 = Some(("form-cancel", 0));
                        }
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        let full = n_list >= sch::MAX;
                        let r = crate::widgets::add_enabled(ui, !full && avail, widgets::primary_button(t!("➕ 새 예약…")));
                        if r.clicked() {
                            act2 = Some(("new", 0));
                        }
                        if !avail {
                            r.on_disabled_hover_text(super::seam::sched_install_first());
                        } else if few_folders {
                            r.on_hover_text(t!("즐겨찾기에서 고르거나 「찾아보기…」로 폴더를 골라요"));
                        }
                        ui.label(RichText::new(format!("{}/{}", n_list, sch::MAX)).color(p.subtext));
                        if any_task {
                            if all_ask {
                                if widgets::locked_add(ui, "sched-all", egui::Button::new(RichText::new(t!("정말 모두 지우기")).color(p.danger))).clicked() {
                                    act2 = Some(("all-yes", 0));
                                }
                            } else if ui.button(t!("모두 지우기")).clicked() {
                                act2 = Some(("all", 0));
                            }
                        }
                    });
                    if few_folders {
                        ui.add(egui::Label::new(RichText::new(t!("즐겨찾기에서 고르거나 「찾아보기…」로 폴더를 골라요")).small().color(p.subtext)).wrap());
                    }
                },
            )
        });
        if folders_changed && folders != self.settings.save_folders {
            self.settings.save_folders = folders.clone();
            self.save_settings();
        }
        if open_install {
            self.sched.open = false;
            self.about_open = true;
            self.desk_refresh();
        }
        if !open {
            self.sched.open = false;
            self.sched.form = None;
            self.sched.note = None;
            self.sched.all_ask = false;
            self.sched.pwf = SchedPw::default();
        }
        let Some((a, id)) = act.or(act2) else { return };
        // 설정 잠금: 목록·상태는 보이지만 바꾸는 일은 막음 (지금 실행은 설정을 바꾸지 않으니 허용)
        if !matches!(a, "run" | "cal" | "note-view" | "form-cancel" | "del-no") && self.lock_on(hamsooni_zip::lock::Scope::Schedules) {
            self.sched.form = None;
            self.sched.note = Some((true, t!("🔒 예약 압축은 설정 잠금으로 막혀 있어요. 설정 › 설정 잠금에서 풀 수 있어요").into()));
            return;
        }
        match a {
            "new" => {
                let now = hamsooni_zip::platform::local_now_secs();
                let src = folders.first().map(|f| f.path.clone()).unwrap_or_default();
                let dest = folders.get(1).map(|f| f.path.clone()).unwrap_or_default();
                let mut s = Schedule::new(0, src, dest, now);
                s.name = folders.first().map(|f| f.name.clone()).unwrap_or_else(|| t!("새 예약").into());
                self.sched.note = None;
                self.sched.pwf = SchedPw::default();
                self.sched.form = Some(s);
                if !sch::acked() {
                    self.sched.ack_ask = true;
                }
            }
            "form-cancel" => {
                self.sched.form = None;
                self.sched.note = None;
                self.sched.pwf = SchedPw::default();
            }
            "form-save" => {
                if let Some(f) = self.sched.form.take() {
                    self.sched_save_form(f);
                }
            }
            "edit" => {
                self.sched.pwf = SchedPw::default();
                self.sched.form = self.sched.list.iter().find(|s| s.id == id).cloned();
            }
            "toggle" => {
                if let Some(mut s) = self.sched.list.iter().find(|s| s.id == id).cloned() {
                    s.enabled = !s.enabled;
                    self.sched_save_form(s);
                }
            }
            "run" => {
                self.sched.note = Some(match spawn_run(id) {
                    Ok(()) => (false, t!("실행했어요. 끝나면 「마지막」 줄이 바뀌어요 (창을 다시 열면 새로 읽어요)").into()),
                    Err(e) => (true, e),
                });
            }
            "note-view" => {
                if let Some(i) = self.sched.list.iter().position(|s| s.id == id) {
                    let (s, st) = (self.sched.list[i].clone(), self.sched.states.get(i).cloned().unwrap_or_default());
                    let path = sch::destinations(&s).into_iter().map(|d| d.join(&st.output)).find(|p| p.is_file());
                    let slot: std::sync::Arc<std::sync::Mutex<Option<Result<String, String>>>> = Default::default();
                    let out = slot.clone();
                    match path {
                        // 큰 압축 파일이나 느린 저장 위치에서도 창이 멈추지 않게 따로 읽음
                        Some(p) => {
                            let r = std::thread::Builder::new().name("hz-note-view".into()).spawn(move || {
                                let res = hamsooni_zip::backupnote::read_note(&p);
                                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
                            });
                            if let Err(e) = r {
                                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(e.to_string()));
                            }
                        }
                        None => *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(t!("백업 압축 파일을 저장 위치에서 찾지 못했어요").to_string())),
                    }
                    self.sched.view = Some(NoteView { title: s.name.clone(), slot });
                }
            }
            "fix-stale" => self.sched_fix_stale(),
            "cal" => {
                if let Some(s) = self.sched.list.iter().find(|s| s.id == id) {
                    self.sched.cal = Some(super::schedule_cal::CalUi::open(s, hamsooni_zip::platform::local_now_secs()));
                }
            }
            "del" => self.sched.del_ask = Some(id),
            "del-no" => self.sched.del_ask = None,
            "del-yes" => {
                self.sched.del_ask = None;
                self.sched_delete(id);
            }
            "all" => self.sched.all_ask = true,
            "all-yes" => {
                self.sched.all_ask = false;
                self.sched_remove_all();
            }
            _ => {}
        }
    }

    /// 처음 예약을 만들 때 한 번: 보조 수단 안내 확인
    /// 「백업 기록 보기」: 압축 파일 안 기록을 메모리로만 읽어 보여 줌. 닫으면 사라짐
    fn sched_note_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(v) = self.sched.view.as_ref() else { return };
        let got = v.slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let title = v.title.clone();
        let mut open = true;
        let mut close = false;
        widgets::dialog(ctx, t!("📄 백업 기록"), 560.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_body(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(&title).strong()).truncate());
                match &got {
                    None => {
                        ui.label(RichText::new(t!("읽는 중이에요…")).color(p.subtext));
                        ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    }
                    Some(Err(e)) => {
                        ui.add(egui::Label::new(RichText::new(t!("백업 기록을 읽지 못했어요: {a0}", a0 = e)).color(p.danger)).wrap());
                    }
                    Some(Ok(text)) => {
                        egui::ScrollArea::vertical().id_salt("sched-note-view").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                            ui.add(egui::Label::new(text.replace("\r\n", "\n")).wrap().selectable(true));
                        });
                    }
                }
                ui.add(egui::Label::new(RichText::new(t!("이 창을 닫으면 목록은 사라져요. 파일로 저장하지 않아요")).small().color(p.subtext)).wrap());
                let a = widgets::dialog_actions(ui, widgets::MainBtn::None, &[], Some(t!("닫기")));
                close = a.cancel;
            })
        });
        if !open || close {
            self.sched.view = None;
        }
    }

    fn sched_ack_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.sched.ack_ask {
            return;
        }
        let mut ok = false;
        let mut open = true;
        widgets::dialog(ctx, t!("예약 압축은 보조 수단이에요"), 560.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_body(ui, |ui| {
                caution(ui, p);
                ui.add_space(8.0);
                if ui.add(widgets::primary_button(t!("알겠어요"))).clicked() {
                    ok = true;
                }
            })
        });
        if ok {
            sch::set_acked();
            self.sched.ack_ask = false;
        } else if !open {
            // 확인하지 않으면 만들지 않음
            self.sched.ack_ask = false;
            self.sched.form = None;
        }
    }

    /// 앱을 켤 때 놓친 예약 묻기 (하나씩)
    fn sched_missed_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(&(id, due)) = self.sched.missed.first() else { return };
        let Some(s) = self.sched.list.iter().find(|s| s.id == id).cloned() else {
            self.sched.missed.remove(0);
            return;
        };
        let mut pick: Option<bool> = None;
        let mut open = true;
        widgets::dialog(ctx, t!("예약 압축을 놓쳤어요"), 520.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_body(ui, |ui| {
                let head = hamsooni_zip::tone::say(&hamsooni_zip::tone::Moment::ScheduleMissed);
                ui.add(egui::Label::new(RichText::new(head).strong()).wrap());
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(p.bg)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::Label::new(RichText::new(&s.name).strong()).wrap());
                            sched_status_pill(ui, p, Some(Status::Missed), true);
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(s.when_text()).small().color(p.subtext));
                            ui.label(RichText::new("·").small().color(p.subtext));
                            ui.label(RichText::new(t!("놓친 시각: {a0}", a0 = sch::stamp_display(due))).small().color(p.subtext));
                        });
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new(t!("PC 가 꺼져 있었거나 잠자기 중이었을 수 있어요.")).small().color(p.subtext)).wrap());
                    });
                ui.add_space(8.0);
                let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("▶ 지금 실행")), &[], Some(t!("이번엔 건너뛰기")));
                let run = a.main;
                let skip = a.cancel;
                if run {
                    pick = Some(true);
                }
                if skip {
                    pick = Some(false);
                }
            })
        });
        if !open {
            pick = Some(false);
        }
        let Some(run) = pick else { return };
        self.sched.missed.remove(0);
        let now = hamsooni_zip::platform::local_now_secs();
        if run {
            if let Err(e) = spawn_run(id) {
                self.error(t!("예약 압축을 실행하지 못했어요"), e);
            }
            // 지금 실행은 가장 최근 예정까지 처리한 것으로 봄
            if let Some(done) = sch::last_due(&s, now) {
                self.sched.missed.retain(|&(i, d)| i != id || d > done);
            }
        } else {
            sch::skip_missed(&s, due, now);
        }
        self.sched.reload();
    }
}

/// 맨 위 안내 (짧게)
fn caution(ui: &mut egui::Ui, p: &Palette) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Label::new(RichText::new(t!("⚠ 예약 압축은 보조 수단이에요.")).strong().color(p.text)).wrap());
        widgets::info_mark(ui, t!("중요한 자료는 다른 곳에도 꼭 따로 보관하세요. 실패하면 알려 드려요."));
    });
}

fn sched_mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgba_unmultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), 255)
}

fn sched_short_folder(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| path.display().to_string())
}

/// 일본어 「ください。」가 줄 끝에서 갈라져 「い。」만 다음 줄에 남지 않게 함.
/// 마지막 줄이 「い。」뿐일 때만 「ください。」 앞에서 줄을 바꿈 (다른 경우는 그대로)
fn keep_ja_kudasai(ui: &egui::Ui, mut text: String) -> String {
    if let Some(k) = text.find("ください。").filter(|&k| k > 0) {
        let small = egui::TextStyle::Small.resolve(ui.style());
        let w = ui.available_width();
        let g = ui.fonts_mut(|f| f.layout(text.clone(), small, egui::Color32::BLACK, w));
        let orphan = g.rows.len() > 1 && g.rows.last().is_some_and(|r| {
            let t: String = r.glyphs.iter().map(|c| c.chr).collect();
            t.trim() == "い。"
        });
        if orphan {
            text.insert(k, '\n');
        }
    }
    text
}

fn sched_status_pill(ui: &mut egui::Ui, p: &Palette, last: Option<Status>, enabled: bool) {
    let (label, fill, stroke, fg) = match last {
        Some(Status::Failed) => (
            Status::Failed.text(),
            sched_mix(p.bg, p.danger, if p.dark { 0.24 } else { 0.13 }),
            sched_mix(p.border, p.danger, if p.dark { 0.48 } else { 0.35 }),
            p.danger,
        ),
        Some(Status::Missed) | Some(Status::Check) => (
            last.unwrap().text(),
            widgets::soft_warn_fill(p),
            widgets::soft_warn_stroke(p),
            if p.dark { p.folder } else { egui::Color32::from_rgb(156, 94, 8) },
        ),
        Some(Status::Normal) | Some(Status::Late) => {
            let k = last.unwrap();
            (
                k.text(),
                sched_mix(p.bg, p.ok, if p.dark { 0.22 } else { 0.13 }),
                sched_mix(p.border, p.ok, if p.dark { 0.48 } else { 0.35 }),
                p.ok,
            )
        }
        None if enabled => (t!("예정"), p.card, p.border, p.subtext),
        None => return,
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, stroke))
        .corner_radius(egui::CornerRadius::same(20))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            // 작은 창에서 이름 옆 남은 폭이 좁으면 배지 글자가 두 줄이나 세로로 접혔음. 배지는 늘 한 줄
            ui.add(egui::Label::new(RichText::new(label).small().strong().color(fg)).extend());
        });
}

/// 새 예약·고치기 칸. Enter 로 저장하면 true
#[allow(clippy::too_many_arguments)]
fn form(ui: &mut egui::Ui, p: &Palette, f: &mut Schedule, folders: &mut Vec<hamsooni_zip::savedest::Folder>, orig_prefix: Option<&str>, expert: bool, add_bookmarks: bool, pwf: &mut SchedPw, had: bool) -> (bool, bool) {
    let mut enter = false;
    let mut folders_changed = false;
    // 기본 세로 간격 8은 암호를 두 줄로 두면 보통 창 아래 칸을 넘김. 구분선은 그대로 두고 간격만 줄임.
    let form_sp = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 1.0;
    widgets::dialog_section(ui, p.text, None, true);
    let name_cap = ui.available_width();
    let name_lab = t!("이름·켜짐");
    let name_font = egui::TextStyle::Body.resolve(ui.style());
    let name_lab_w = ui.fonts_mut(|f| f.layout_no_wrap(name_lab.to_string(), name_font.clone(), egui::Color32::WHITE).size().x);
    // 켜짐 글자·스위치 폭은 글자 크게에 따라 달라짐. 고정 80을 쓰면 이름과 겹침(ab37483·출시본 d74a3f8 에도 같은 계산).
    let name_right = enable_switch_right_w(ui);
    let name_tip = t!("PC 가 꺼져 있던 동안의 예약은 켜진 뒤 바로 실행해요 (기록에 「늦게 실행」).\n그래도 못 했으면 다음에 햄순이zip을 열 때 물어봐요.");
    // 칸 폭 상한 280은 글자 배율을 안 따라, 텍스트 크게 225%에서 이름이 잘렸음. 남은 폭을 쓰고, 한 줄에 안 되면 이름표를 위 줄로.
    let min_field = 80.0 * (egui::TextStyle::Body.resolve(ui.style()).size / 14.0).max(1.0);
    let name_shown = f.name.clone();
    let name_text_w = ui.fonts_mut(|fonts| {
        fonts.layout_no_wrap(name_shown.clone(), name_font.clone(), egui::Color32::WHITE).size().x
    }) + 16.0;
    let field_if_one = (name_cap - name_lab_w - name_right - ui.spacing().item_spacing.x * 2.0 - 8.0).max(0.0);
    if name_lab_w + 80.0 + name_right <= name_cap && field_if_one + 0.5 >= name_text_w {
        ui.horizontal(|ui| {
            widgets::section_label(ui, p.text, name_lab);
            let w = (ui.available_width() - name_right).max(min_field);
            let r = ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(w).char_limit(40).clip_text(true));
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(8.0);
            widgets::on_off_switch(ui, &mut f.enabled, t!("켜기"));
            widgets::info_mark(ui, name_tip);
        });
    } else {
        widgets::section_label(ui, p.text, name_lab);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - name_right).max(min_field);
            let r = ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(w).char_limit(40).clip_text(true));
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(8.0);
            widgets::on_off_switch(ui, &mut f.enabled, t!("켜기"));
            widgets::info_mark(ui, name_tip);
        });
    }
    if f.srcs.is_empty() && !f.src.as_os_str().is_empty() {
        f.srcs = vec![f.src.clone()];
    }
    if f.dests.is_empty() && !f.dest.as_os_str().is_empty() {
        f.dests = vec![f.dest.clone()];
    }
    if !expert {
        form_over_basic_note(ui, p, f);
    }
    widgets::dialog_section(ui, p.text, None, false);
    folders_changed |= folder_list(ui, p, t!("원본 폴더"), "sch-src", folders, &mut f.srcs, t!("원본 폴더 추가"), expert, add_bookmarks);
    widgets::dialog_section(ui, p.text, None, false);
    folders_changed |= folder_list(ui, p, t!("저장 위치"), "sch-dest", folders, &mut f.dests, t!("저장 위치 추가"), expert, add_bookmarks);
    if let Some(first) = f.srcs.first() {
        f.src = first.clone();
    }
    if let Some(first) = f.dests.first() {
        f.dest = first.clone();
    }
    if folders.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new(RichText::new(t!("즐겨찾기에서 고르거나 「찾아보기…」로 폴더를 골라요")).small().color(p.subtext)).wrap());
            widgets::info_mark(ui, t!("고른 폴더는 바로 쓰고, 여유가 있으면 즐겨찾기에도 넣어요."));
        });
    }
    let prefix_err = hamsooni_zip::schedule::prefix_error(&f.prefix);
    let sample_tip = if prefix_err.is_none() {
        let sample = format!("{} YYYY-MM-DD HHMM.{}", f.stem(), f.ext());
        Some(t!("만들어질 이름: {a0}", a0 = sample))
    } else {
        None
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(t!("파일 이름 앞부분"));
        let r = ui.add(egui::TextEdit::singleline(&mut f.prefix).desired_width(220.0).char_limit(400));
        enter = enter || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        if let Some(ref tip) = sample_tip {
            r.on_hover_text(tip);
        }
        let info = t!("비우면 원본 폴더 이름을 써요");
        let info = if let Some(ref tip) = sample_tip { format!("{info}\n{tip}") } else { info.into() };
        widgets::info_mark(ui, &info);
    });
    if let Some(e) = prefix_err {
        ui.add(egui::Label::new(RichText::new(e).color(p.danger)).wrap());
    }
    if let Some(orig) = orig_prefix {
        if f.prefix.trim() != orig.trim() {
            ui.add(egui::Label::new(RichText::new(t!("앞부분을 바꾸면, 예전 이름으로 만든 파일은 보관 개수 정리에서 빠져요. 그 파일은 그대로 두고 직접 지워야 해요.")).color(p.danger)).wrap());
        }
    }
    widgets::dialog_section(ui, p.text, None, false);
    // 개발자 t2495s9534: 「암호」 스위치를 형식 줄 오른쪽에 두고, 켰을 때만 입력 칸을 펼침
    let pw_was = f.pw;
    ui.horizontal_wrapped(|ui| {
        widgets::section_label(ui, p.text, t!("형식"));
        ui.selectable_value(&mut f.sevenz, false, "ZIP");
        ui.selectable_value(&mut f.sevenz, true, if f.pw { t!("7Z (파일 이름도 숨김)") } else { "7Z" });
        ui.label(t!("암호"));
        widgets::on_off_switch_ex(ui, &mut f.pw, t!("암호"), true);
        widgets::info_mark(ui, t!("암호는 윈도우 보호 기능으로 잠가서, 이 PC의 이 윈도우 사용자만 쓸 수 있게 저장해요. 같은 사용자 권한으로 도는 악성 프로그램까지 막지는 못해요."));
    });
    pw_switch_side_effects(f, pwf, pw_was);
    if f.pw && !f.sevenz {
        ui.add(egui::Label::new(RichText::new(t!("ZIP 은 내용만 잠기고 파일 이름은 보여요. 이름까지 숨기려면 7Z 를 고르세요.")).small().color(p.danger)).wrap());
    }
    if f.sevenz {
        f.index = false;
    } else {
        ui.horizontal_wrapped(|ui| {
            widgets::check(ui, &mut f.index, t!("목차 넣기"));
            ui.add(egui::Label::new(RichText::new(t!("켜면 압축 시간이 늘어날 수 있어요")).small().color(p.subtext)).wrap());
        });
        if f.index {
            if f.pw {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut f.index_public, false, t!("목차 비공개"));
                    ui.selectable_value(&mut f.index_public, true, t!("목차 공개"));
                });
                let note = if f.index_public {
                    t!("목차 공개를 고르면, 암호를 몰라도 파일 이름, 폴더 구조, 크기, 메모가 보여요. 잠기는 것은 파일 내용이에요. 이름 목록까지 숨기려면 목차 비공개를 고르세요.")
                } else {
                    t!("목차 비공개를 고르면, 이름과 메모도 암호 뒤에 있어요. 암호를 모르면 목차를 읽을 수 없어요. 이 방식으로 만들면, 파일 하나만 꺼낼 때도 시간이 더 걸릴 수 있어요.")
                };
                ui.add(egui::Label::new(RichText::new(note).small().color(p.subtext)).wrap());
            } else {
                ui.add(egui::Label::new(RichText::new(t!("켜면 백업 안에 파일 이름 목록이 들어 있는 목차 파일을 넣어요. 암호를 켜지 않으면, 백업 파일을 여는 사람은 목차도 읽을 수 있어요. 백업을 다른 사람과 나누거나 클라우드·공유 폴더에 두면 목록이 함께 보여요.")).small().color(p.subtext)).wrap());
            }
        }
    }
    // 백업 기록 파일: ZIP·7Z·목차 ZIP 모두. 한 줄 안내만 보이고 자세한 설명은 ⓘ 에 (보통 크기 창에서 모든 칸이 보이게)
    ui.horizontal_wrapped(|ui| {
        widgets::check(ui, &mut f.note, t!("백업 기록 파일 넣기"));
        ui.add(egui::Label::new(RichText::new(t!("빠진 파일 이름이 기록에 남아요. 밖으로 보내지 않아요")).small().color(p.subtext)).wrap());
        widgets::info_mark(ui, t!("백업 안에 ‘백업 기록’ 파일을 넣어요. 빠진 파일 이름과 이유를 적어, 나중에 미리보기로 확인할 수 있어요. 이 기록은 백업 파일 안에만 남고, 햄순이zip이 밖으로 보내지 않아요. 백업을 다른 사람과 나누거나 클라우드·공유 폴더에 두면, 그 파일을 여는 사람도 기록을 볼 수 있어요. 예약마다 끌 수 있어요."));
    });
    // 저장 위치가 동기화 폴더나 네트워크 경로로 보이면 한 번 더 알림
    if f.note && sch::destinations(f).iter().any(|d| hamsooni_zip::backupnote::dest_is_shared(d)) {
        ui.add(egui::Label::new(RichText::new(t!("지금 고른 위치는 다른 기기나 클라우드와 나누는 폴더로 보여요. 백업 기록에는 파일 이름이 들어 있어서, 이 폴더를 보는 다른 사람도 기록을 열 수 있어요. 이 예약만 기록을 끌 수도 있어요.")).small().color(p.danger)).wrap());
    }
    // 스위치를 켰을 때만(이미 저장된 암호를 끌 때는 지금 암호 확인 칸) 입력 칸을 펼침
    if f.pw || had {
        pw_fields(ui, p, f, pwf, had);
    }
    // 형식+암호 무리와 반복 무리 사이에 다른 구역과 같은 가로 구분선
    widgets::dialog_section(ui, p.text, None, false);
    ui.horizontal_wrapped(|ui| {
        widgets::section_label(ui, p.text, t!("반복·요일·시각"));
        let daily = matches!(f.repeat, Repeat::Daily);
        let weekly = matches!(f.repeat, Repeat::Weekly(_));
        let hourly = matches!(f.repeat, Repeat::Hourly(_));
        let many = matches!(f.repeat, Repeat::Times(_));
        if ui.selectable_label(daily, t!("매일")).clicked() {
            take_first_clock(f);
            f.repeat = Repeat::Daily;
        }
        if ui.selectable_label(weekly, t!("매주")).clicked() && !weekly {
            take_first_clock(f);
            f.repeat = Repeat::Weekly(0b1_1111);
        }
        if ui.selectable_label(hourly, t!("몇 시간마다")).clicked() && !hourly {
            take_first_clock(f);
            f.repeat = Repeat::Hourly(3);
        }
        if ui.selectable_label(many, t!("하루 여러 번")).clicked() && !many {
            f.repeat = Repeat::Times(vec![(f.hour, f.minute)]);
        }
    });
    if let Repeat::Hourly(n) = &mut f.repeat {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::DragValue::new(n).range(1..=12));
            ui.label(t!("시간마다"));
        });
    }
    let t_max = sch::times_limit(expert);
    let times_locked = matches!(&f.repeat, Repeat::Times(t) if t.len() > t_max);
    match &mut f.repeat {
        Repeat::Times(times) => {
            if times_locked {
                for (h, m) in times.iter() {
                    ui.label(hamsooni_zip::clockfmt::format_hm_current(*h, *m));
                }
            } else {
                let mut drop = None;
                let mut add = false;
                for i in 0..times.len() {
                    ui.horizontal_wrapped(|ui| {
                        let (h, m) = &mut times[i];
                        clock_edit(ui, h, m);
                        if times.len() > 1 {
                            let r = ui.small_button("×").on_hover_text(t!("이 시각 빼기"));
                            widgets::named(r.clone(), t!("이 시각 빼기"));
                            if r.clicked() {
                                drop = Some(i);
                            }
                        }
                    });
                }
                if times.len() < t_max && ui.button(t!("시각 추가")).clicked() {
                    add = true;
                }
                if let Some(i) = drop {
                    times.remove(i);
                }
                if add {
                    if let Some(hm) = next_free_time(times) {
                        times.push(hm);
                    }
                }
            }
        }
        _ => {
            // 매주이면 요일과 시각을 한 줄에 두어, 보통 창에서 아래 확인 칸이 잘리지 않게 한다
            let mut weekly_mask = match f.repeat {
                Repeat::Weekly(m) => Some(m),
                _ => None,
            };
            // 형식/암호 무리와 떨어지게 작은 틈만 (두 줄로 나누면 보통 창 아래 칸이 잘림)
            ui.horizontal_wrapped(|ui| {
                if let Some(m) = weekly_mask.as_mut() {
                    let days = [t!("월"), t!("화"), t!("수"), t!("목"), t!("금"), t!("토"), t!("일")];
                    for (i, d) in days.iter().enumerate() {
                        let on = *m & (1 << i) != 0;
                        if ui.selectable_label(on, *d).clicked() {
                            *m ^= 1 << i;
                        }
                    }
                    ui.add_space(8.0);
                }
                clock_edit(ui, &mut f.hour, &mut f.minute);
            });
            if let Some(m) = weekly_mask {
                f.repeat = Repeat::Weekly(m);
            }
        }
    }
    if let Repeat::Times(t) = &f.repeat {
        if let Some(&(h, m)) = t.first() {
            (f.hour, f.minute) = (h, m);
        }
    }
    let k_max = sch::keep_limit(expert);
    ui.separator();
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.horizontal_wrapped(|ui| {
        ui.label(t!("최근"));
        if !expert && f.keep > k_max {
            ui.label(RichText::new(f.keep.to_string()).color(p.text));
        } else {
            ui.add(egui::DragValue::new(&mut f.keep).range(1..=k_max));
        }
        let suffix = t!("개만 남기기");
        // en·ru 는 앞말만으로 뜻이 끝나, 번역은 폭 없는 자리 표시(파일 줄 맞춤용)
        if !suffix.trim_matches('\u{200B}').is_empty() {
            ui.label(suffix);
        }
        widgets::info_mark(ui, t!("이 예약이 만든 것만 지워요"));
    });
    // 자리 되면 한 줄, 좁거나 긴 번역이면 다음 줄로 나누고 글은 줄바꿈. 창이 화면보다 넓어지지 않게
    let opt_cap = ui.available_width();
    let bat = t!("배터리일 때도 실행");
    let wake = t!("잠자기 중이면 깨워서 실행 (PC 에 따라 안 될 수 있어요)");
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley_w = |ui: &mut egui::Ui, s: &str| {
        let font = font.clone();
        ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), font, egui::Color32::WHITE).size().x)
    };
    let gap = ui.spacing().item_spacing.x;
    let sw = widgets::ON_OFF_TRACK_W;
    let one_line = galley_w(ui, bat) + sw + galley_w(ui, wake) + sw + gap * 4.0 <= opt_cap;
    if one_line {
        ui.horizontal_wrapped(|ui| {
            ui.horizontal(|ui| {
                ui.label(bat);
                widgets::on_off_switch_ex(ui, &mut f.on_battery, bat, false);
            });
            ui.horizontal(|ui| {
                ui.label(wake);
                widgets::on_off_switch_ex(ui, &mut f.wake, wake, false);
            });
        });
    } else {
        ui.scope(|ui| {
            ui.set_max_width(opt_cap);
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(opt_cap);
                ui.add(egui::Label::new(bat).wrap());
                widgets::on_off_switch_ex(ui, &mut f.on_battery, bat, false);
            });
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(opt_cap);
                ui.add(egui::Label::new(wake).wrap());
                widgets::on_off_switch_ex(ui, &mut f.wake, wake, false);
            });
        });
    }
    ui.spacing_mut().item_spacing.y = form_sp;
    (enter, folders_changed)
}



/// 글자 크게에서도 이름 칸과 「켜짐」 스위치가 겹치지 않게, 실제 글자 폭으로 오른쪽 자리를 셈
fn enable_switch_right_w(ui: &mut egui::Ui) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let lab_w = ui.fonts_mut(|f| {
        let c = egui::Color32::WHITE;
        let a = f.layout_no_wrap(t!("켜짐").to_string(), font.clone(), c).size().x;
        let b = f.layout_no_wrap(t!("꺼짐").to_string(), font, c).size().x;
        a.max(b)
    });
    8.0 + widgets::ON_OFF_TRACK_W + 8.0 + lab_w + 8.0 + 28.0
}

/// 이름·원본 폴더·새 암호 줄의 왼쪽 이름표 폭을 같게 맞춤
fn form_label_col_w(ui: &mut egui::Ui) -> f32 {
    let font = egui::FontId::proportional(widgets::section_label_size(ui));
    let keys = [
        t!("이름·켜짐"),
        t!("원본 폴더"),
        t!("저장 위치"),
        t!("형식"),
        t!("새 암호"),
        t!("한 번 더"),
    ];
    ui.fonts_mut(|f| {
        keys.iter()
            .map(|s| f.layout_no_wrap((*s).to_string(), font.clone(), egui::Color32::WHITE).size().x)
            .fold(0.0_f32, f32::max)
    })
}

fn form_col_label(ui: &mut egui::Ui, color: egui::Color32, text: &str, col_w: f32) {
    let r = widgets::section_label(ui, color, text);
    let extra = (col_w - r.rect.width()).max(0.0);
    if extra > 0.0 {
        ui.add_space(extra);
    }
}

/// 암호 스위치를 막 켰을 때: 백신 안내 한 번, 처음이면 7Z(이름 숨김)를 골라 둠
fn pw_switch_side_effects(f: &mut Schedule, pwf: &mut SchedPw, was: bool) {
    if f.pw && !was {
        pwf.turned_on = true;
    }
    if f.pw && !was && !pwf.picked_7z {
        // 처음 켤 때 한 번만: 파일 이름까지 숨기는 7Z 를 골라 둠 (ZIP 으로 되돌릴 수 있음)
        f.sevenz = true;
        pwf.picked_7z = true;
    }
}

/// 스위치를 켰을 때(또는 저장된 암호를 끌 때) 펼치는 암호 입력 칸
fn pw_fields(ui: &mut egui::Ui, p: &Palette, f: &mut Schedule, pwf: &mut SchedPw, had: bool) {
    let w = ui.available_width().min(260.0);
    if !f.pw {
        if had {
            ui.add(egui::Label::new(RichText::new(t!("암호를 끄면 앞으로 만드는 백업은 잠기지 않아요. 끄려면 지금 암호를 넣어 주세요.")).color(p.danger)).wrap());
            widgets::pw_field(ui, &mut pwf.cur.0, t!("지금 암호"), w);
        }
        return;
    }
    let need_new = !had || pwf.change || pwf.forgot;
    if had && !pwf.change && !pwf.forgot {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t!("암호가 저장돼 있어요")).color(p.subtext));
            if ui.small_button(t!("암호 바꾸기")).clicked() {
                pwf.change = true;
            }
            if ui.small_button(t!("암호를 잊었어요")).clicked() {
                pwf.forgot = true;
            }
        });
        return;
    }
    if pwf.change {
        widgets::pw_field(ui, &mut pwf.cur.0, t!("지금 암호"), w);
    }
    if pwf.forgot {
        ui.add(egui::Label::new(RichText::new(t!("새 암호로 다시 시작해요. 예전 암호로 만든 백업은 예전 암호가 있어야 열려요. 저장된 암호는 보여 드리지 않아요.")).color(p.danger)).wrap());
    }
    if need_new {
        // 새 암호·한 번 더를 각 줄에 두고, 원본 폴더처럼 남은 폭을 칸에 씀(권하는 12자 이상·20자가 한눈에 보이게)
        let lab_w = form_label_col_w(ui);
        let old_sp = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.horizontal(|ui| {
            form_col_label(ui, p.text, t!("새 암호"), lab_w);
            let field_w = ui.available_width();
            widgets::pw_field(ui, &mut pwf.pw.0, t!("새 암호"), field_w);
        });
        ui.horizontal(|ui| {
            form_col_label(ui, p.text, t!("한 번 더"), lab_w);
            let field_w = ui.available_width();
            widgets::pw_field(ui, &mut pwf.pw2.0, t!("한 번 더"), field_w);
        });
        if !pwf.pw.0.is_empty() && !pwf.pw2.0.is_empty() && pwf.pw.0 != pwf.pw2.0 {
            ui.label(RichText::new(t!("두 암호가 달라요")).color(p.danger));
        }
        if !pwf.pw.0.is_empty() {
            let (txt, bad) = match hamsooni_zip::schedpw::strength(&pwf.pw.0) {
                hamsooni_zip::schedpw::Strength::TooShort => (t!("너무 짧아요. 8자 이상으로 해 주세요."), true),
                hamsooni_zip::schedpw::Strength::Weak => (t!("짐작하기 쉬운 암호예요. 12자 이상, 흔하지 않은 말로 바꾸는 걸 권해요."), true),
                hamsooni_zip::schedpw::Strength::Fair => (t!("보통이에요. 12자 이상이면 더 좋아요."), false),
                hamsooni_zip::schedpw::Strength::Good => (t!("좋아요."), false),
            };
            ui.label(RichText::new(txt).small().color(if bad { p.danger } else { p.subtext }));
        }
        if !f.sevenz && !hamsooni_zip::compress::zip_password_portable(&pwf.pw.0) {
            ui.add(egui::Label::new(RichText::new(t!("이 암호에는 다른 프로그램이 못 읽는 글자(이모지 등)가 있어요. 7Z 를 추천해요.")).small().color(p.subtext)).wrap());
        }
        // 빨간 경고는 강도 아래 줄, 「알겠어요」는 그 글 뒤에 두어 보통 창에서 아래 칸이 남게 함
        let ack = t!("알겠어요");
        let ack_w = widgets::check_outer_w(ui, ack);
        let gap = ui.spacing().item_spacing.x;
        let remain = ui.available_width() - ack_w - gap;
        let warn = t!("암호를 잊으면 이 백업을 풀 수 없어요. 저희도 되찾아 드릴 수 없어요. 종이나 암호 관리 프로그램에 적어 두세요.");
        if remain > 0.0 {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(remain);
                    ui.add(egui::Label::new(RichText::new(warn).small().color(p.danger)).wrap());
                });
                widgets::check(ui, &mut pwf.ack, ack);
            });
        } else {
            ui.add(egui::Label::new(RichText::new(warn).small().color(p.danger)).wrap());
            widgets::check(ui, &mut pwf.ack, ack);
        }
        ui.spacing_mut().item_spacing.y = old_sp;
    }
}

/// 저장 전에 암호 칸을 확인하고, 저장할 새 암호(있으면)를 돌려줌. 틀리면 화면에 보일 이유.
pub(super) fn check_pw_form(f: &Schedule, orig: Option<&Schedule>, pwf: &mut SchedPw) -> Result<Option<Secret>, String> {
    let had = orig.is_some();
    if !f.pw {
        if let Some(o) = orig {
            let cur = pwf.cur.take_secret();
            match hamsooni_zip::schedpw::matches(o, &cur) {
                Ok(true) => {}
                Ok(false) => return Err(t!("지금 암호가 맞지 않아요").into()),
                Err(e) => return Err(hamsooni_zip::i18n::unpack(&e.reason())),
            }
        }
        return Ok(None);
    }
    if had && !pwf.change && !pwf.forgot {
        return Ok(None);
    }
    if pwf.change {
        let cur = pwf.cur.take_secret();
        match hamsooni_zip::schedpw::matches(orig.expect("had"), &cur) {
            Ok(true) => {}
            Ok(false) => return Err(t!("지금 암호가 맞지 않아요").into()),
            Err(e) => return Err(format!("{} {}", hamsooni_zip::i18n::unpack(&e.reason()), t!("「암호를 잊었어요」로 새 암호를 넣을 수 있어요."))),
        }
    }
    if pwf.pw.0 != pwf.pw2.0 {
        return Err(t!("두 암호가 달라요").into());
    }
    if hamsooni_zip::schedpw::strength(&pwf.pw.0) == hamsooni_zip::schedpw::Strength::TooShort {
        return Err(t!("너무 짧아요. 8자 이상으로 해 주세요.").into());
    }
    if !pwf.ack {
        return Err(t!("암호를 잊으면 풀 수 없다는 안내를 읽고 「알겠어요」에 표시해 주세요").into());
    }
    let s = pwf.pw.take_secret();
    pwf.pw2.take_secret();
    Ok(Some(s))
}

fn clock_edit(ui: &mut egui::Ui, hour: &mut u8, minute: &mut u8) {
    ui.label(t!("시각"));
    match hamsooni_zip::clockfmt::style() {
        hamsooni_zip::clockfmt::ClockStyle::Hours24 => {
            ui.add(egui::DragValue::new(hour).range(0..=23).custom_formatter(|v, _| format!("{v:02}")));
            ui.label(":");
            ui.add(egui::DragValue::new(minute).range(0..=59).custom_formatter(|v, _| format!("{v:02}")));
        }
        hamsooni_zip::clockfmt::ClockStyle::Hours12 => {
            let (mut h12, mut am) = hamsooni_zip::clockfmt::to_12(*hour);
            ui.add(egui::DragValue::new(&mut h12).range(1..=12).custom_formatter(|v, _| format!("{v:02}")));
            ui.label(":");
            ui.add(egui::DragValue::new(minute).range(0..=59).custom_formatter(|v, _| format!("{v:02}")));
            if ui.selectable_label(am, t!("오전")).clicked() {
                am = true;
            }
            if ui.selectable_label(!am, t!("오후")).clicked() {
                am = false;
            }
            *hour = hamsooni_zip::clockfmt::from_12(h12, am);
        }
    }

}

fn take_first_clock(f: &mut Schedule) {
    if let Repeat::Times(t) = &f.repeat {
        if let Some(&(h, m)) = t.first() {
            (f.hour, f.minute) = (h, m);
        }
    }
}

fn next_free_time(times: &[(u8, u8)]) -> Option<(u8, u8)> {
    if times.len() >= sch::TIMES_MAX {
        return None;
    }
    let (h0, m0) = times.last().copied().unwrap_or((sch::DEFAULT_HOUR, sch::DEFAULT_MINUTE));
    let start = (h0 as u16 * 60 + m0 as u16 + 60) % (24 * 60);
    for step in 0..(24 * 60) {
        let t = (start + step) % (24 * 60);
        let hm = ((t / 60) as u8, (t % 60) as u8);
        if !times.contains(&hm) {
            return Some(hm);
        }
    }
    None
}


/// 쉬운·일반 모드에서 상세 한도를 넘는 값이 있으면 한 줄만 보여 주고, 내용은 ⓘ에 적음
fn form_over_basic_note(ui: &mut egui::Ui, p: &Palette, f: &Schedule) {
    let o = sch::over_basic(f);
    if o.is_empty() {
        return;
    }
    let row = |label: String, n: usize, cap: usize| t!("{a0}: {a1}개 (이 모드에서는 {a2}개까지)", a0 = label, a1 = n, a2 = cap);
    let mut lines = Vec::new();
    if let Some((n, cap)) = o.srcs {
        lines.push(row(t!("원본 폴더").into(), n, cap));
    }
    if let Some((n, cap)) = o.dests {
        lines.push(row(t!("저장 위치").into(), n, cap));
    }
    if let Some((n, cap)) = o.times {
        lines.push(row(t!("시각").into(), n, cap));
    }
    if let Some((n, cap)) = o.keep {
        lines.push(row(t!("남길 개수").into(), n as usize, cap as usize));
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
        widgets::info_mark(ui, &lines.join("\n"));
        ui.add(egui::Label::new(RichText::new(t!("상세에서 정한 값이 있어요. 여기서는 바꿀 수 없어요")).color(p.danger)).wrap());
    });
}

fn pick_sched_folder() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("HZ_UI_PICK_FOLDER") {
        let p = p.trim();
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    super::nativedlg::FileDialog::new().set_title(t!("폴더 고르기")).pick_folder()
}

fn folder_shown(folders: &[hamsooni_zip::savedest::Folder], path: &Path) -> String {
    if let Some(n) = hamsooni_zip::savedest::name_of(folders, path) {
        return n.to_string();
    }
    if path.as_os_str().is_empty() {
        return t!("찾아보기…").into();
    }
    path.display().to_string()
}

fn folder_list(ui: &mut egui::Ui, p: &Palette, label: &str, salt: &str, folders: &mut Vec<hamsooni_zip::savedest::Folder>, list: &mut Vec<PathBuf>, add_label: &str, expert: bool, add_bookmarks: bool) -> bool {
    let mut changed = false;
    let limit = sch::folder_limit(expert);
    if list.is_empty() {
        list.push(PathBuf::new());
    }
    if list.len() > limit {
        for path in list.iter() {
            let shown = folder_shown(folders, path);
            let full = format!("{label}: {shown}");
            let hover = path.display().to_string();
            ui.horizontal(|ui| {
                let w = ui.available_width();
                let elided = widgets::elide_middle_ui(ui, &full, w, egui::TextStyle::Body);
                ui.add(egui::Label::new(RichText::new(elided).color(p.text)).truncate()).on_hover_text(hover);
            });
        }
        return false;
    }
    let mut drop = None;
    let mut add = false;
    let mut browse = None;
    let can_add = list.len() < limit;
    for i in 0..list.len() {
        let cap = ui.available_width();
        let add_here = can_add && i + 1 == list.len();
        let pad_x = ui.spacing().button_padding.x;
        let icon_sp = ui.spacing().icon_spacing;
        let icon_w = ui.spacing().icon_width;
        let item_sp = ui.spacing().item_spacing.x;
        let mut action_w = 0.0;
        if add_here {
            action_w += widgets::button_text_w(ui, add_label) + pad_x * 2.0 + item_sp;
        }
        if list.len() > 1 {
            action_w += 22.0 + item_sp;
        }
        let lab_w = if label.is_empty() {
            0.0
        } else {
            let font = egui::TextStyle::Body.resolve(ui.style());
            ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font, egui::Color32::WHITE).size().x)
        };
        let path_text = list[i].display().to_string();
        let shown = folder_shown(folders, &list[i]);
        let add_combo = |ui: &mut egui::Ui, combo_w: f32, list: &mut Vec<PathBuf>, folders: &[hamsooni_zip::savedest::Folder], browse: &mut Option<usize>| {
            let text_w = (combo_w - pad_x * 2.0 - icon_sp - icon_w).max(8.0);
            let elided = widgets::elide_middle_ui(ui, &shown, text_w, egui::TextStyle::Button);
            egui::ComboBox::from_id_salt(format!("{salt}-{i}"))
                .selected_text(elided)
                .width(combo_w)
                .truncate()
                .show_ui(ui, |ui| {
                    if folders.is_empty() {
                        ui.label(RichText::new(t!("즐겨찾기가 비어 있어요")).small().color(p.subtext));
                    }
                    for fo in folders.iter() {
                        ui.selectable_value(&mut list[i], fo.path.clone(), &fo.name).on_hover_text(fo.path.display().to_string());
                    }
                    if !folders.is_empty() {
                        ui.separator();
                    }
                    if ui.selectable_label(false, t!("찾아보기…")).clicked() {
                        *browse = Some(i);
                    }
                })
                .response
                .on_hover_text(if path_text.is_empty() { t!("찾아보기…").into() } else { path_text.clone() });
        };
        if lab_w + 96.0 + action_w <= cap {
            ui.horizontal(|ui| {
                if !label.is_empty() {
                    widgets::section_label(ui, p.text, label);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if add_here && ui.button(add_label).clicked() {
                        add = true;
                    }
                    if list.len() > 1 {
                        let r = ui.small_button("×").on_hover_text(t!("이 폴더 빼기"));
                        widgets::named(r.clone(), t!("이 폴더 빼기"));
                        if r.clicked() {
                            drop = Some(i);
                        }
                    }
                    let combo_w = ui.available_width();
                    add_combo(ui, combo_w, list, folders, &mut browse);
                });
            });
        } else {
            // 좁거나 글자가 크면 이름표를 위 줄에 두고, 칸·단추는 아래 줄에 두어 읽기 쉽게
            if !label.is_empty() {
                widgets::section_label(ui, p.text, label);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if add_here && ui.button(add_label).clicked() {
                        add = true;
                    }
                    if list.len() > 1 {
                        let r = ui.small_button("×").on_hover_text(t!("이 폴더 빼기"));
                        widgets::named(r.clone(), t!("이 폴더 빼기"));
                        if r.clicked() {
                            drop = Some(i);
                        }
                    }
                    let combo_w = ui.available_width().max(96.0);
                    add_combo(ui, combo_w, list, folders, &mut browse);
                });
            });
        }
        if salt == "sch-dest" && !list[i].as_os_str().is_empty() && hamsooni_zip::savedest::is_protected(&list[i]) {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(RichText::new(t!("윈도우 폴더나 C 드라이브 맨 위예요. 다른 폴더를 골라 주세요.")).color(p.danger)).wrap());
            });
        } else if !ui_test_mode() && !list[i].as_os_str().is_empty() && !list[i].is_dir() {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(RichText::new(t!("이 폴더를 찾을 수 없어요")).color(p.danger)).wrap());
                widgets::info_mark(ui, t!("다시 꽂거나 「찾아보기…」로 다른 폴더를 골라 주세요"));
            });
        }
    }
    if let Some(i) = drop {
        list.remove(i);
    }
    if let Some(i) = browse {
        if let Some(path) = pick_sched_folder() {
            if let Some(slot) = list.get_mut(i) {
                changed |= hamsooni_zip::savedest::use_in_schedule(folders, slot, path, expert, add_bookmarks);
            }
        }
    } else if add {
        if let Some(fo) = folders.iter().find(|fo| !list.contains(&fo.path)) {
            list.push(fo.path.clone());
        } else if let Some(path) = pick_sched_folder() {
            list.push(PathBuf::new());
            let i = list.len() - 1;
            changed |= hamsooni_zip::savedest::use_in_schedule(folders, &mut list[i], path, expert, add_bookmarks);
        }
    }
    changed
}

/// 작업 스케줄러와 예약이 어긋났을 때의 안내. 「다시 등록하기」를 눌렀으면 true
fn sched_stale_banner(ui: &mut egui::Ui, p: &Palette, n: usize) -> bool {
    let mut fix = false;
    egui::Frame::new()
        .fill(sched_mix(p.card, p.danger, if p.dark { 0.20 } else { 0.08 }))
        .stroke(egui::Stroke::new(1.0, sched_mix(p.border, p.danger, if p.dark { 0.45 } else { 0.30 })))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(RichText::new(t!("예약 {a0}개가 작업 스케줄러와 맞지 않아요. 이대로면 제때 실행되지 않을 수 있어요", a0 = n)).color(p.danger)).wrap());
                widgets::info_mark(ui, t!("윈도우 업데이트나 다른 프로그램이 예약 작업을 지우거나 바꾸면 이렇게 돼요.\n「다시 등록하기」를 누르면 지금 설정으로 다시 넣어요"));
                if ui.button(t!("다시 등록하기")).clicked() {
                    fix = true;
                }
            });
        });
    fix
}

fn sched_query_failed_banner(ui: &mut egui::Ui, p: &Palette) {
    egui::Frame::new()
        .fill(sched_mix(p.card, p.danger, if p.dark { 0.20 } else { 0.08 }))
        .stroke(egui::Stroke::new(1.0, sched_mix(p.border, p.danger, if p.dark { 0.45 } else { 0.30 })))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new(RichText::new(t!("작업 스케줄러를 지금 쓸 수 없어요. 예약은 목록에 그대로 있어요")).color(p.danger)).wrap());
                widgets::info_mark(ui, t!("윈도우 '작업 스케줄러' 서비스가 꺼져 있거나 막혀 있으면 이렇게 돼요. 서비스가 다시 켜진 뒤에 이 창을 다시 열면 맞출 수 있어요"));
            });
        });
}

impl App {
    /// 예약 창에서 어긋난 작업을 지금 설정으로 다시 등록
    pub(super) fn sched_fix_stale(&mut self) {
        let ids = std::mem::take(&mut self.sched.stale);
        let mut bad = Vec::new();
        for s in self.sched.list.clone().into_iter().filter(|s| ids.contains(&s.id)) {
            if let Err(e) = hamsooni_zip::schedule::register(&s) {
                bad.push(e);
            }
        }
        self.sched.note = Some(match bad.first() {
            None => (false, t!("예약 {a0}개를 다시 등록했어요", a0 = ids.len())),
            Some(e) => (true, t!("작업 스케줄러에 등록하지 못해 고치지 못했어요: {a0}", a0 = e)),
        });
        let health = hamsooni_zip::schedule::task_health(&self.sched.list);
        self.sched.stale = health.ids();
        self.sched.query_failed = health.query_failed;
    }
}
