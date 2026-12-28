//! 「설정 잠금」 화면: 설정 창의 구역, 잠그기·풀기·바꾸기·없애기 창, 잠긴 곳 표시.
//! 암호는 PwField(버려질 때 0 으로 덮음)에만, 파일에는 Argon2id 해시만 (hamsooni_zip::lock).
use super::*;
use hamsooni_zip::lock::{self as lk, Loaded, Scope};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LockKind {
    Create,
    Unlock,
    Change,
    Remove,
}

pub(super) struct LockDlg {
    pub kind: LockKind,
    pub all: bool,
    pub picks: [bool; lk::SCOPES.len()],
    pub cur: PwField,
    pub pw: PwField,
    pub pw2: PwField,
    pub msg: Option<String>,
}

#[derive(Default)]
pub(super) struct LockUi {
    /// 이번 실행 동안 풀었음 (앱을 닫으면 다시 잠김)
    pub unlocked: bool,
    /// 잠금 기록 (읽어 둔 것). None = 아직 안 읽음
    pub state: Option<Loaded>,
    pub dlg: Option<LockDlg>,
}

pub(super) fn scope_label(s: Scope) -> &'static str {
    match s {
        Scope::Schedules => t!("예약 압축"),
        Scope::Bookmarks => t!("저장 위치 즐겨찾기"),
        Scope::Receipt => t!("압축영수증"),
        Scope::SetMove => t!("설정 저장·불러오기"),
        Scope::Mode => t!("모드 바꾸기"),
        Scope::Assoc => super::seam::lock_assoc_label(),
        Scope::NetDelete => t!("NAS·USB 지우기 막기"),
        Scope::TidyTune => t!("정리 찾기 세부 조정"),
        Scope::ExpertTune => t!("추가 세부 조정"),
    }
}

impl App {
    fn lock_state(&mut self) -> &Loaded {
        self.lock.state.get_or_insert_with(lk::load)
    }
    /// 이 범위가 지금 잠겨 있나 (풀었으면 false)
    pub(super) fn lock_on(&mut self, s: Scope) -> bool {
        if self.lock.unlocked {
            return false;
        }
        match self.lock_state() {
            Loaded::None => false,
            Loaded::Broken => true,
            Loaded::Locked(l) => l.covers(s),
        }
    }
    /// 잠겨서 못 한 일을 알림으로
    pub(super) fn lock_refuse(&mut self, s: Scope) {
        self.set_notice(Notice {
            details: None,
            kind: NoticeKind::Info,
            title: t!("🔒 설정 잠금으로 막혀 있어요").into(),
            lines: vec![t!("{a0}은(는) 잠겨 있어요. 설정 › 설정 잠금에서 암호로 풀 수 있어요", a0 = scope_label(s))],
            reveal: None,
        });
    }

    /// 설정 파일이 손상되어 기본값으로 열었으면 한 줄 알림
    pub(super) fn settings_load_notice(&mut self) {
        let note = hamsooni_zip::settings::take_load_note();
        if self.notice.is_some() {
            return;
        }
        if note == Some(hamsooni_zip::settings::LoadNote::Broken) {
            self.notice = Some(Notice {
                details: None,
                kind: NoticeKind::Info,
                title: t!("설정 파일이 손상되어 기본값으로 열었어요.").into(),
                lines: vec![],
                reveal: None,
            });
        }
    }

    /// 켤 때 무효 처리했으면 알림 (진짜 이유)
    pub(super) fn lock_startup_notice(&mut self) {
        if let Some((why, n)) = lk::take_invalidated() {
            let reason = match why {
                lk::Check::Missing => t!("설정 잠금 기록이 지워졌어요"),
                lk::Check::Broken => t!("설정 잠금 기록을 읽을 수 없어요"),
                _ => t!("잠긴 설정이 햄순이zip 밖에서 바뀌었어요"),
            };
            self.set_notice(Notice {
                details: None,
                kind: NoticeKind::Error,
                title: t!("잠긴 설정을 믿을 수 없어서 지웠어요").into(),
                lines: vec![
                    reason.into(),
                    t!("바뀐 값은 적용하지 않았어요. 예약 압축 {a0}개와 저장 위치 즐겨찾기는 다시 만들어야 해요.", a0 = n),
                ],
                reveal: None,
            });
            self.settings = hamsooni_zip::settings::Settings::load();
        }
    }

    /// 설정 창의 「 설정 잠금」 구역
    pub(super) fn lock_section(&mut self, ui: &mut egui::Ui, p: &Palette) {
        super::section_head(ui, p, t!("🔒 설정 잠금")).on_hover_text(t!("고른 설정을 암호 없이는 바꿀 수 없게 해요. 다른 사람이 실수로 바꾸는 것을 막는 용도예요"));
        let state = match self.lock_state() {
            Loaded::None => None,
            Loaded::Broken => Some(None),
            Loaded::Locked(l) => Some(Some(if l.all { t!("전체").to_string() } else { l.scopes.iter().map(|s| scope_label(*s)).collect::<Vec<_>>().join(", ") })),
        };
        let unlocked = self.lock.unlocked;
        let mut open: Option<LockKind> = None;
        ui.horizontal_wrapped(|ui| match &state {
            None => {
                ui.label(RichText::new(t!("잠금 없음")).color(p.subtext));
                if ui.button(t!("잠그기…")).clicked() {
                    open = Some(LockKind::Create);
                }
            }
            Some(None) => {
                ui.label(RichText::new(t!("잠금 기록을 읽을 수 없어요. 설정 초기화로만 풀 수 있어요")).color(p.danger));
            }
            Some(Some(what)) => {
                if unlocked {
                    ui.label(RichText::new(t!("🔓 이번 실행 동안 풀려 있어요 ({a0})", a0 = what)).color(p.subtext));
                    if ui.button(t!("다시 잠그기")).clicked() {
                        self.lock.unlocked = false;
                    }
                } else {
                    ui.label(RichText::new(t!("🔒 잠겨 있어요 ({a0})", a0 = what)).color(p.subtext));
                    if ui.add(egui::Button::new(t!("잠금 풀기")).wrap_mode(egui::TextWrapMode::Extend)).clicked() {
                        open = Some(LockKind::Unlock);
                    }
                }
                if ui.button(t!("암호·범위 바꾸기…")).clicked() {
                    open = Some(LockKind::Change);
                }
                if ui.button(t!("잠금 없애기…")).clicked() {
                    open = Some(LockKind::Remove);
                }
            }
        });
        if let Some(kind) = open {
            self.open_lock_dlg(kind);
        }
    }

    fn open_lock_dlg(&mut self, kind: LockKind) {
        let (all, picks) = match self.lock_state() {
            Loaded::Locked(l) => (l.all, lk::SCOPES.map(|s| l.scopes.contains(&s))),
            _ => (true, [true; lk::SCOPES.len()]),
        };
        self.lock.dlg = Some(LockDlg { kind, all, picks, cur: PwField::default(), pw: PwField::default(), pw2: PwField::default(), msg: None });
    }

    /// 잠겨 있으면 설정 창 맨 위에 짧은 줄 (스크롤 없이 바로 풀 수 있게). 아래 구역은 그대로 둠
    pub(super) fn lock_top_bar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.lock.unlocked || !matches!(self.lock_state(), Loaded::Locked(_)) {
            return;
        }
        let mut go = false;
        egui::Frame::new().fill(p.accent_soft).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t!("🔒 잠겨 있어요")).strong());
                go = ui.add(egui::Button::new(t!("잠금 풀기")).wrap_mode(egui::TextWrapMode::Extend)).clicked();
            });
        });
        if go {
            self.open_lock_dlg(LockKind::Unlock);
        }
        ui.add_space(6.0);
    }

    pub(super) fn lock_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut d) = self.lock.dlg.take() else { return };
        let title = match d.kind {
            LockKind::Create => t!("설정 잠그기"),
            LockKind::Unlock => t!("설정 잠금 풀기"),
            LockKind::Change => t!("암호·범위 바꾸기"),
            LockKind::Remove => t!("설정 잠금 없애기"),
        };
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        let mut enter_go = false;
        // 짧은 화면에서 첫 자리를 화면 최대 높이로 짐작하면 창이 맨 위에 붙고,
        // 바닥 경고가 화면 아래 150점 안에 안 들어간다. 실제 크기를 잰 뒤 가운데로 옮긴다.
        let lock_id = egui::Id::new(("hz-dialog", title));
        // 짧은 화면에서 본문이 80점에 잠기면 「예약 압축」 같은 첫 선택 줄이 반만 잘린다.
        // 선택 목록이 있는 창만, 화면 안에 남는 칸만큼 본문 최소 높이를 올려 둔다.
        if ctx.content_rect().height() <= 450.0 && matches!(d.kind, LockKind::Create | LockKind::Change) && !d.all {
            let title_h = 48.0;
            let reserve = 160.0;
            let room = (ctx.content_rect().shrink(12.0).height() - title_h - reserve).max(80.0);
            let need = room.min(200.0).max(80.0);
            ctx.data_mut(|d| d.insert_temp(lock_id.with("hz-dialog-min-body"), need));
        }
        widgets::dialog(ctx, title, 520.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(ui, |ui| {
                let w = ui.available_width().min(300.0);
                if matches!(d.kind, LockKind::Unlock | LockKind::Change | LockKind::Remove) {
                    ui.label(t!("지금 암호"));
                    let r = widgets::pw_field(ui, &mut d.cur.0, t!("암호"), w);
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && d.kind != LockKind::Change {
                        enter_go = true;
                    }
                }
                if matches!(d.kind, LockKind::Create | LockKind::Change) {
                    widgets::section_break(ui, matches!(d.kind, LockKind::Create));
                    ui.label(RichText::new(t!("무엇을 잠글까요?")).strong());
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(&mut d.all, true, t!("전체 잠그기"));
                        ui.radio_value(&mut d.all, false, t!("골라서 잠그기"));
                    });
                    if !d.all {
                        for (i, s) in lk::SCOPES.iter().enumerate() {
                            widgets::check(ui, &mut d.picks[i], scope_label(*s));
                        }
                    } else {
                        ui.add(egui::Label::new(RichText::new(lk::SCOPES.map(scope_label).join(" · ")).color(p.subtext).small()).wrap());
                    }
                    widgets::section_break(ui, false);
                    ui.label(if d.kind == LockKind::Change { t!("새 암호 (두 번)") } else { t!("암호 (두 번)") });
                    widgets::pw_field(ui, &mut d.pw.0, t!("암호"), w);
                    widgets::pw_field(ui, &mut d.pw2.0, t!("한 번 더"), w);
                    if !d.pw.0.is_empty() && !d.pw2.0.is_empty() && d.pw.0 != d.pw2.0 {
                        ui.label(RichText::new(t!("두 암호가 달라요")).color(p.danger));
                    }
                }
                if d.kind == LockKind::Remove {
                    ui.add(egui::Label::new(t!("잠금을 없애면 누구나 모든 설정을 바꿀 수 있어요")).wrap());
                }
                if let Some(m) = &d.msg {
                    ui.add(egui::Label::new(RichText::new(m).color(p.danger)).wrap());
                }
            }, |ui| {
                // 짧은 경고는 바닥 단추 위에 고정 (범위가 길어도 스크롤 아래로 숨지 않게)
                if matches!(d.kind, LockKind::Create | LockKind::Change) {
                    ui.horizontal_top(|ui| {
                        let w = (ui.available_width() - 28.0).max(80.0);
                        ui.allocate_ui(egui::vec2(w, 0.0), |ui| {
                            ui.add(egui::Label::new(RichText::new(t!("⚠ 암호를 잊으면 되돌릴 수 없어요")).color(p.danger)).wrap());
                        });
                        widgets::info_mark(ui, t!("⚠ 암호를 잊으면 되찾을 방법이 없어요. 설정 초기화나 다시 설치로만 풀리고, 그때 예약 압축과 저장 위치 즐겨찾기도 지워져요"));
                    });
                    ui.add_space(4.0);
                }
                let ok = match d.kind {
                    LockKind::Create => t!("잠그기"),
                    LockKind::Unlock => t!("잠금 풀기"),
                    LockKind::Change => t!("바꾸기"),
                    LockKind::Remove => t!("잠금 없애기"),
                };
                let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(ok), &[], Some(t!("취소")));
                if a.main {
                    go = true;
                }
                cancel = a.cancel;
            });
        });
        if ctx.content_rect().height() <= 450.0 {
            if let Some(rect) = ctx.memory(|m| m.area_rect(lock_id)) {
                let screen = ctx.content_rect();
                let centered = egui::Align2::CENTER_CENTER.align_size_within_rect(rect.size(), screen.shrink(12.0)).min;
                let pos = widgets::dialog_on_screen_pos(centered, rect.size(), screen);
                if (pos - rect.min).length() > 1.0 {
                    ctx.data_mut(|d| d.insert_temp(lock_id.with("hz-dialog-pos"), pos));
                    ctx.request_repaint();
                }
            }
        }
        if enter_go {
            go = true;
        }
        if !open || cancel {
            return; // d 를 버림 → PwField 가 0 으로 덮임
        }
        if go {
            if let Some(m) = self.lock_apply(&mut d) {
                d.msg = Some(m);
            } else {
                return;
            }
        }
        self.lock.dlg = Some(d);
    }

    /// 실행. Some(문구) = 창에 남아 이유를 보여 줌, None = 끝 (창 닫음)
    pub(super) fn lock_apply(&mut self, d: &mut LockDlg) -> Option<String> {
        let now = hamsooni_zip::platform::local_now_secs();
        // 지금 암호 확인 (기다림 포함)
        if matches!(d.kind, LockKind::Unlock | LockKind::Change | LockKind::Remove) {
            let Loaded::Locked(l) = self.lock_state().clone_lock() else { return Some(t!("잠금 기록을 읽을 수 없어요. 설정 초기화로만 풀 수 있어요").into()) };
            let r = lk::try_unlock(&l, &d.cur.0, now);
            d.cur.0.zeroize();
            d.cur.0.clear();
            match r {
                Err(w) => return Some(t!("여러 번 틀려서 {a0}초 뒤에 다시 할 수 있어요", a0 = w)),
                Ok(false) => {
                    let w = lk::must_wait(now);
                    return Some(if w > 0 { t!("암호가 달라요. {a0}초 뒤에 다시 해 보세요", a0 = w) } else { t!("암호가 달라요").into() });
                }
                Ok(true) => {}
            }
        }
        match d.kind {
            LockKind::Unlock => {
                self.lock.unlocked = true;
                None
            }
            LockKind::Remove => {
                self.settings.locked = false;
                if let Err(e) = lk::remove() {
                    return Some(e.to_string());
                }
                self.save_settings();
                let list = hamsooni_zip::schedule::load();
                if !list.is_empty() {
                    let _ = hamsooni_zip::schedule::save(&list); // 표시 줄 없애기
                }
                self.lock = LockUi::default();
                None
            }
            LockKind::Create | LockKind::Change => {
                let scopes: Vec<Scope> = lk::SCOPES.iter().zip(d.picks).filter(|(_, on)| *on).map(|(s, _)| *s).collect();
                if !d.all && scopes.is_empty() {
                    return Some(t!("잠글 것을 하나 이상 고르세요").into());
                }
                let r = lk::Lock::create(&d.pw.0, &d.pw2.0, d.all, scopes, lk::STRONG);
                d.pw.0.zeroize();
                d.pw2.0.zeroize();
                d.pw.0.clear();
                d.pw2.0.clear();
                let l = match r {
                    Ok(l) => l,
                    Err(lk::SetError::Empty) => return Some(t!("암호를 넣어 주세요").into()),
                    Err(lk::SetError::TooShort) => return Some(t!("암호는 4글자 이상이어야 해요").into()),
                    Err(lk::SetError::Mismatch) => return Some(t!("두 암호가 달라요").into()),
                    Err(lk::SetError::Hash) => return Some(t!("잠금을 만들지 못했어요 (메모리 부족)").into()),
                };
                self.settings.locked = true;
                self.save_settings();
                if let Err(e) = lk::install(l) {
                    self.settings.locked = false;
                    self.save_settings();
                    return Some(t!("잠금을 저장하지 못했어요: {a0}", a0 = e));
                }
                self.lock = LockUi::default();
                None
            }
        }
    }
}

trait CloneLock {
    fn clone_lock(&self) -> Loaded;
}
impl CloneLock for Loaded {
    fn clone_lock(&self) -> Loaded {
        match self {
            Loaded::None => Loaded::None,
            Loaded::Broken => Loaded::Broken,
            Loaded::Locked(l) => Loaded::Locked(l.clone()),
        }
    }
}
