//! 설정 초기화 · 내보내기/가져오기 .hzset · 이전 설정 보관 · 모든 설정과 기록 지우기 창
use super::*;
use egui::{Color32, Ui};
use hamsooni_zip::hzset::{self, Change, Plan};

#[derive(Default)]
pub(super) struct SetMove {
    pub(super) reset: Option<bool>,
    pub(super) export: bool,
    pub(super) import: Option<ImportView>,
    pub(super) wipe: bool,
    /// 알림 카드에 [되살리기] 보이기 (그 알림 제목일 때만)
    pub(super) restore_offer: Option<String>,
    /// 설정 창을 연 뒤 보관본을 읽었는지
    pub(super) prev_read: bool,
    /// 「모든 설정과 기록 지우기」 뒤에는 이번 실행 동안 설정을 다시 쓰지 않음
    pub(super) no_save: bool,
    /// 보관본 날짜 (창을 열 때·바꿀 때만 다시 읽음)
    pub(super) prev: Option<(u16, u8, u8)>,
    /// 내보내기에서 뺄 것 (기본: 즐겨찾기 넣음, 예약 압축 안 넣음)
    pub(super) exp_no_bookmarks: bool,
    pub(super) exp_schedules: bool,
}

pub(super) struct ImportView {
    pub(super) plan: Plan,
    pub(super) file: String,
    pub(super) keep: bool,
    /// 파일 안의 예약 압축 (가져오면 꺼진 채로 더함)
    pub(super) schedules: Vec<hamsooni_zip::schedule::Schedule>,
    /// 파일 안의 설정 잠금 (이 PC 에 잠금이 없을 때만 들여옴)
    pub(super) lock: Option<hamsooni_zip::lock::Lock>,
}

fn banner(ui: &mut Ui, text: &str) {
    let dark = ui.visuals().dark_mode;
    let (bg, fg) = if dark { (Color32::from_rgb(74, 60, 18), Color32::from_rgb(255, 222, 140)) } else { (Color32::from_rgb(255, 243, 200), Color32::from_rgb(110, 76, 0)) };
    egui::Frame::new().fill(bg).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(text).color(fg)).wrap());
    });
}

fn change_rows(ui: &mut Ui, p: &Palette, rows: &[Change], id: &str) {
    egui::Grid::new(id).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        for c in rows {
            let col = if c.warn { p.danger } else { p.text };
            ui.label(RichText::new(c.label).color(col));
            ui.add(egui::Label::new(RichText::new(format!("{}  →  {}", c.from, c.to)).color(col)).wrap());
            ui.end_row();
        }
    });
}

fn gray(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(p.subtext)).wrap());
}

impl App {
    pub(super) fn refresh_prev(&mut self) {
        self.setmove.prev = hzset::backup_date();
    }

    /// 설정 창의 「설정 관리」 구역
    pub(super) fn setmove_section(&mut self, ui: &mut Ui, p: &Palette) {
        if !self.setmove.prev_read {
            self.setmove.prev_read = true;
            self.refresh_prev();
        }
        super::section_head(ui, p, t!("설정 관리")).on_hover_text(t!("선택한 값만 .hzset 글 파일로 옮겨요. 폴더 경로·언어·암호·기록은 넣지 않아요"));
        let ml = self.lock_on(hamsooni_zip::lock::Scope::SetMove);
        ui.horizontal_wrapped(|ui| {
            if crate::widgets::add_enabled(ui, !ml, egui::Button::new(t!("설정 내보내기…"))).clicked() {
                self.setmove.export = true;
            }
            // 잠금이 하나라도 있으면(풀지 않았으면) 가져오기로 잠긴 값을 덮지 못하게
            let any = ml || (!self.lock.unlocked && !matches!(hamsooni_zip::lock::load(), hamsooni_zip::lock::Loaded::None));
            if crate::widgets::add_enabled(ui, !any, egui::Button::new(t!("설정 가져오기…"))).clicked() {
                self.pick_import();
            }
            if ui.button(t!("설정 초기화…")).clicked() {
                self.setmove.reset = Some(true);
            }
        });
        ui.horizontal_wrapped(|ui| match self.setmove.prev {
            Some((y, m, d)) => {
                ui.label(RichText::new(t!("보관된 이전 설정: 1개 ({a0})", a0 = format!("{y:04}-{m:02}-{d:02}"))).color(p.subtext));
                if crate::widgets::add_enabled(ui, !ml, egui::Button::new(t!("되살리기")).small()).clicked() {
                    let ctx = ui.ctx().clone();
                    self.restore_prev(&ctx);
                }
                if ui.small_button(t!("지우기")).clicked() {
                    hzset::backup_delete();
                    self.refresh_prev();
                }
            }
            None => {
                ui.label(RichText::new(t!("보관된 이전 설정: 없음")).color(p.subtext));
            }
        });
        super::batch3::lock_tag(ui, p, ml);
        if ui.add(egui::Button::new(RichText::new(t!("모든 설정과 기록 지우기…")).color(p.danger))).clicked() {
            self.setmove.wipe = true;
        }
        let folder = hamsooni_zip::settings::Settings::path().parent().map(|d| d.display().to_string()).unwrap_or_default();
        gray(ui, p, &t!("설정 폴더: {a0}", a0 = folder));
    }

    fn pick_import(&mut self) {
        let Some(f) = super::nativedlg::FileDialog::new()
            .set_title(t!("설정 가져오기"))
            .add_filter(t!("햄순이zip 설정"), &["hzset", "json"])
            .add_filter(t!("모든 파일"), &["*"])
            .pick_file()
        else {
            return;
        };
        use std::io::Read;
        let mut buf = Vec::new();
        let r = std::fs::File::open(&f).and_then(|h| h.take(hzset::MAX_BYTES as u64 + 1).read_to_end(&mut buf));
        if r.is_err() {
            return self.error(t!("설정을 가져오지 못했어요 (아무것도 바꾸지 않았어요)"), t!("파일을 읽을 수 없어요").into());
        }
        let Ok(text) = String::from_utf8(buf) else {
            return self.error(t!("설정을 가져오지 못했어요 (아무것도 바꾸지 않았어요)"), hzset::ReadError::NotOurs.to_string());
        };
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.open_import_text(&text, hzset::clean_text(&name));
    }

    pub(super) fn open_import_text(&mut self, text: &str, file: String) {
        match hzset::plan_import(&self.settings, text, hzset::PcInfo::here()) {
            Ok(plan) => self.setmove.import = Some(ImportView { plan, file, keep: true, schedules: hzset::schedules_in(text), lock: hzset::lock_in(text) }),
            Err(e) => self.error(t!("설정을 가져오지 못했어요 (아무것도 바꾸지 않았어요)"), e.to_string()),
        }
    }

    /// 지금 설정을 보관하고 새 설정을 적용
    fn apply_with_backup(&mut self, ctx: &egui::Context, s: hamsooni_zip::settings::Settings, keep: bool) -> bool {
        let kept = keep && hzset::backup_save(&self.settings).is_ok();
        self.setmove.no_save = false;
        self.apply_imported(ctx, s);
        self.refresh_prev();
        kept
    }

    fn done_notice(&mut self, title: &str, mut lines: Vec<String>, kept: bool) {
        if kept {
            lines.push(t!("이전 설정을 보관했어요").into());
        }
        self.setmove.restore_offer = kept.then(|| title.to_string());
        self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: title.into(), lines, reveal: None });
    }

    /// 보관본 되살리기: 지금 설정과 맞바꿔서 다시 되돌릴 수도 있게
    pub(super) fn restore_prev(&mut self, ctx: &egui::Context) {
        let Some(prev) = hzset::backup_load() else {
            self.setmove.restore_offer = None;
            self.refresh_prev();
            return self.error(t!("이전 설정을 되살리지 못했어요"), t!("보관된 이전 설정이 없어요").into());
        };
        let kept = self.apply_with_backup(ctx, prev, true);
        self.setmove.restore_offer = None;
        let mut lines = vec![t!("바뀐 설정은 바로 적용했어요").to_string()];
        if kept {
            lines.push(t!("방금 쓰던 설정은 보관했어요 (다시 되살릴 수 있어요)").into());
        }
        self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("이전 설정을 되살렸어요").into(), lines, reveal: None });
    }

    pub(super) fn setmove_windows(&mut self, ctx: &egui::Context, p: &Palette) {
        self.reset_window(ctx, p);
        self.export_window(ctx, p);
        self.import_window(ctx, p);
        self.wipe_window(ctx, p);
    }

    // ---------------------------------------------------------------- 초기화

    fn reset_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut keep) = self.setmove.reset else { return };
        let rows = hzset::reset_changes(&self.settings);
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        widgets::dialog(ctx, t!("설정 초기화"), 480.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    if rows.is_empty() {
                        ui.label(t!("이미 모두 처음 값이에요"));
                    } else {
                        ui.label(t!("아래 설정이 처음 값으로 돌아가요"));
                        ui.add_space(4.0);
                        change_rows(ui, p, &rows, "hz-reset-rows");
                    }
                    ui.add_space(6.0);
                    gray(ui, p, super::seam::reset_keeps());
                    ui.add_space(4.0);
                    widgets::on_off_row(ui, &mut keep, t!("이전 설정 보관하기 (나중에 되살릴 수 있어요)"));
                },
                |ui| {
                    let ready = !rows.is_empty() && widgets::unlocked(ui, "setmove-reset");
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::DangerIf(t!("초기화"), ready), &[], Some(t!("취소")));
                    go = a.main;
                    cancel = a.cancel;
                },
            )
        });
        self.setmove.reset = (open && !cancel).then_some(keep);
        if go {
            self.setmove.reset = None;
            // 초기화는 예약 압축(작업)·저장 위치 즐겨찾기·설정 잠금도 지움 (암호를 잊었을 때의 길)
            let (_sn, _) = hamsooni_zip::lock::invalidate();
            self.lock = Default::default();
            self.sched.reload();
            let fresh = hamsooni_zip::settings::Settings::load();
            self.settings.save_folders = fresh.save_folders;
            self.settings.save_default = fresh.save_default;
            self.settings.locked = false;
            let to = hzset::reset_target(&self.settings);
            let kept = self.apply_with_backup(ctx, to, keep);
            self.done_notice(t!("설정을 처음 값으로 되돌렸어요"), vec![t!("{a0}개를 되돌렸어요", a0 = rows.len())], kept);
        }
    }

    // ---------------------------------------------------------------- 내보내기

    fn export_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.setmove.export {
            return;
        }
        let rows = hzset::export_rows(&self.settings);
        let typed = hzset::typed_rows(&self.settings);
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        widgets::dialog(ctx, t!("설정 내보내기"), 500.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    ui.label(RichText::new(t!("이 파일에 들어가는 것")).strong());
                    // 값이 긴 줄은 칸 안에서 줄바꿈 (창이 값 길이만큼 넓어져 좁은 화면 밖으로 나가지 않게)
                    let col_w = ui.available_width() * 0.5;
                    egui::Grid::new("hz-export-rows").num_columns(2).spacing([12.0, 3.0]).max_col_width(col_w).show(ui, |ui| {
                        for (k, v) in &rows {
                            ui.add(egui::Label::new(*k).wrap());
                            ui.add(egui::Label::new(RichText::new(v).color(p.subtext)).wrap());
                            ui.end_row();
                        }
                    });
                    if !typed.is_empty() {
                        ui.add_space(6.0);
                        banner(ui, t!("직접 입력한 이름(즐겨찾기·예약 이름 등)도 함께 들어가요. 남에게 보내기 전에 확인하세요"));
                        for (k, v) in &typed {
                            ui.label(format!("{k}: {v}"));
                        }
                    }
                    ui.add_space(6.0);
                    // 넣을지 고르기
                    let mut bm = !self.setmove.exp_no_bookmarks;
                    if widgets::check(ui, &mut bm, t!("저장 위치 즐겨찾기 넣기 (폴더 경로)")).changed() {
                        self.setmove.exp_no_bookmarks = !bm;
                    }
                    let n_sch = hamsooni_zip::schedule::load().len();
                    if n_sch > 0 {
                        widgets::check(ui, &mut self.setmove.exp_schedules, t!("예약 압축 {a0}개 넣기 (가져오면 꺼진 채로 들어가요)", a0 = n_sch));
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new(t!("들어가지 않는 것")).strong());
                    gray(ui, p, t!("언어, 폴더 경로, 최근 파일, 결과 기록, 암호, 이 PC 의 설치·파일 연결"));
                    ui.add_space(4.0);
                    gray(ui, p, t!("메모장으로 열어 볼 수 있는 글 파일(.hzset)이에요"));
                },
                |ui| {
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("파일로 저장…")), &[], Some(t!("취소")));
                    save = a.main;
                    cancel = a.cancel;
                },
            )
        });
        if !open || cancel {
            self.setmove.export = false;
        }
        if save {
            let Some(out) = super::nativedlg::FileDialog::new().set_title(t!("설정 내보내기")).set_file_name("hamsooni-zip.hzset").add_filter(t!("햄순이zip 설정"), &["hzset"]).save_file() else { return };
            self.setmove.export = false;
            let mut body = hzset::export_with(&self.settings, !self.setmove.exp_no_bookmarks, &if self.setmove.exp_schedules { hamsooni_zip::schedule::load() } else { vec![] });
            if let hamsooni_zip::lock::Loaded::Locked(l) = hamsooni_zip::lock::load() {
                body.push_str(&hzset::lock_section(&l));
            }
            match std::fs::write(&out, body) {
                Ok(()) => self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("설정을 내보냈어요").into(), lines: vec![t!("다른 PC 의 햄순이zip 설정에서 「설정 가져오기…」로 불러오세요").into()], reveal: Some(out) }),
                Err(e) => self.error(t!("설정을 내보내지 못했어요"), e.to_string()),
            }
        }
    }

    // ---------------------------------------------------------------- 가져오기 비교

    fn import_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut v) = self.setmove.import.take() else { return };
        let mut open = true;
        let mut choice: Option<bool> = None; // Some(true)=안전하게, Some(false)=그대로
        let mut cancel = false;
        let warn = v.plan.has_warnings();
        let nothing = v.plan.changes.is_empty();
        widgets::dialog(ctx, t!("설정 가져오기"), 520.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    gray(ui, p, &t!("파일: {a0}", a0 = v.file));
                    if v.plan.newer {
                        banner(ui, t!("새 버전에서 만든 파일이라 이 버전에 있는 설정만 맞췄어요"));
                    }
                    if warn {
                        banner(ui, t!("이 PC 에 무겁거나 안전을 낮추는 값이 있어요 (빨간 줄)"));
                    }
                    ui.add_space(4.0);
                    if nothing {
                        ui.label(t!("바뀌는 설정이 없어요"));
                    } else {
                        ui.label(RichText::new(t!("바뀌는 설정 (지금 → 가져올 값)")).strong());
                        change_rows(ui, p, &v.plan.changes, "hz-import-rows");
                    }
                    for k in &v.plan.reserved_warn {
                        ui.add(egui::Label::new(RichText::new(t!("{a0}: 보안이 약한 값이에요. 이 버전은 쓰지 않아요", a0 = hzset::label(k))).color(p.danger)).wrap());
                    }
                    for l in &v.plan.fitted {
                        gray(ui, p, &t!("이 PC 에 맞췄어요: {a0}", a0 = l));
                    }
                    let verify_warn = v.plan.changes.iter().any(|c| c.key == "compress.verify_after" && c.warn);
                    if warn && (!v.plan.adjusted.is_empty() || verify_warn) {
                        ui.add_space(4.0);
                        ui.label(RichText::new(t!("안전하게 맞추면")).strong());
                        for l in &v.plan.adjusted {
                            gray(ui, p, l);
                        }
                        if verify_warn {
                            gray(ui, p, &format!("{}: {}", hzset::label("compress.verify_after"), t!("켜짐")));
                        }
                    }
                    if !v.plan.skipped.is_empty() {
                        ui.add_space(4.0);
                        egui::CollapsingHeader::new(t!("건너뛴 항목 {a0}개", a0 = v.plan.skipped.len())).id_salt("hz-import-skip").show(ui, |ui| {
                            for (k, why) in &v.plan.skipped {
                                gray(ui, p, &format!("{} — {}", hzset::item_name(k), why.text()));
                            }
                        });
                    }
                    if !v.plan.blocked.is_empty() {
                        gray(ui, p, &t!("안전을 위해 가져오지 않은 항목 {a0}개: {a1}", a0 = v.plan.blocked.len(), a1 = v.plan.blocked.iter().map(|k| hzset::item_name(k)).collect::<Vec<_>>().join(", ")));
                    }
                    ui.add_space(6.0);
                    gray(ui, p, super::seam::import_keeps());
                    // 늘 보이는 주의 한 줄
                    gray(ui, p, t!("모르는 사람에게 받은 설정 파일은 주의해 주세요"));
                    if !nothing {
                        widgets::on_off_row(ui, &mut v.keep, t!("이전 설정 보관하기 (나중에 되살릴 수 있어요)"));
                    }
                },
                |ui| {
                    if nothing {
                        let a = widgets::dialog_actions(ui, widgets::MainBtn::None, &[], Some(t!("닫기")));
                        cancel = a.cancel;
                    } else if warn {
                        let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("안전하게 맞춰서 적용")), &[(t!("그대로 적용"), true)], Some(t!("취소")));
                        if a.main {
                            choice = Some(true);
                        } else if a.extra == Some(0) {
                            choice = Some(false);
                        } else if a.cancel {
                            cancel = true;
                        }
                    } else {
                        let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("적용")), &[], Some(t!("취소")));
                        if a.main {
                            choice = Some(false);
                        }
                        if a.cancel {
                            cancel = true;
                        }
                    }
                },
            )
        });
        if let Some(safe) = choice {
            let mut s = if safe { v.plan.safe.clone() } else { v.plan.as_is.clone() };
            // 「NAS·서버 폴더 지우기 막기」가 잠겨 있으면 가져와도 그 값은 그대로
            if self.lock_on(hamsooni_zip::lock::Scope::NetDelete) {
                s.net_delete_block = self.settings.net_delete_block;
                s.usb_delete_block = self.settings.usb_delete_block;
            }
            if self.lock_on(hamsooni_zip::lock::Scope::TidyTune) {
                s.tidy_tune = self.settings.tidy_tune;
            }
            if self.lock_on(hamsooni_zip::lock::Scope::ExpertTune) {
                s.expert_tune = self.settings.expert_tune;
            }
            if self.lock_on(hamsooni_zip::lock::Scope::Assoc) {
                s.open_with = self.settings.open_with.clone();
                s.open_with_last = self.settings.open_with_last.clone();
            }
            let n = hzset::KEYS.iter().filter(|k| hzset::get(&self.settings, k) != hzset::get(&s, k)).count();
            let kept = self.apply_with_backup(ctx, s, v.keep);
            let mut lines = vec![t!("{a0}개를 바꿨어요", a0 = n)];
            // 예약 압축은 꺼진 채로 더함 (켜야 작업 스케줄러에 등록)
            if !v.schedules.is_empty() {
                let mut list = hamsooni_zip::schedule::load();
                let mut added = 0;
                for mut sc in v.schedules.clone() {
                    if list.len() >= hamsooni_zip::schedule::MAX {
                        break;
                    }
                    sc.id = hamsooni_zip::schedule::next_id(&list);
                    sc.created = hamsooni_zip::platform::local_now_secs();
                    list.push(sc);
                    added += 1;
                }
                if hamsooni_zip::schedule::save(&list).is_ok() && added > 0 {
                    lines.push(t!("예약 압축 {a0}개를 꺼진 채로 더했어요. 설정 › 예약 압축에서 확인하고 켜세요", a0 = added));
                }
            }
            // 파일에 설정 잠금이 있고 이 PC 엔 없으면 같이 들여옴 (있으면 이 PC 의 잠금을 그대로 둠)
            if let Some(l) = v.lock.clone() {
                if matches!(hamsooni_zip::lock::load(), hamsooni_zip::lock::Loaded::None) {
                    self.settings.locked = true;
                    self.save_settings();
                    if hamsooni_zip::lock::install(l).is_ok() {
                        self.lock = Default::default();
                        lines.push(t!("설정 잠금도 가져왔어요. 내보낸 PC 의 암호로 풀 수 있어요").into());
                    } else {
                        self.settings.locked = false;
                        self.save_settings();
                    }
                }
            }
            if !v.plan.skipped.is_empty() {
                lines.push(t!("건너뛴 항목 {a0}개", a0 = v.plan.skipped.len()));
            }
            self.done_notice(t!("설정을 가져왔어요"), lines, kept);
            return;
        }
        if open && !cancel {
            self.setmove.import = Some(v);
        }
    }

    // ---------------------------------------------------------------- 모든 설정과 기록 지우기

    fn wipe_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.setmove.wipe {
            return;
        }
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        widgets::dialog(ctx, t!("모든 설정과 기록 지우기"), 460.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    ui.label(t!("이 PC 에서 햄순이zip이 남긴 것을 지워요:"));
                    for l in [t!("• 설정 (테마·언어·압축 기본값 모두)"), t!("• 보관된 이전 설정"), t!("• 충돌 보고서와 남은 임시 폴더")] {
                        gray(ui, p, l);
                    }
                    ui.add_space(4.0);
                    gray(ui, p, super::seam::erase_keeps());
                },
                |ui| {
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::Danger(t!("지우기")), &[], Some(t!("취소")));
                    go = a.main;
                    cancel = a.cancel;
                },
            )
        });
        if !open || cancel {
            self.setmove.wipe = false;
        }
        if go {
            self.setmove.wipe = false;
            let (sn, _) = hamsooni_zip::lock::invalidate();
            self.lock = Default::default();
            self.sched.reload();
            let mut lines = hzset::wipe_all();
            if sn > 0 {
                lines.push(t!("지웠어요: 예약 압축 작업 {a0}개", a0 = sn));
            }
            self.setmove.no_save = true;
            self.setmove.restore_offer = None;
            self.refresh_prev();
            lines.push(t!("햄순이zip을 닫았다 켜면 처음 상태로 시작해요").into());
            self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("모든 설정과 기록을 지웠어요").into(), lines, reveal: None });
        }
    }
}
