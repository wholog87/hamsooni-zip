//! 열린 압축 파일 도구: 파일 추가·삭제, 열어 보기, 검사, 변환, 자동 풀기 만들기
use super::*;
use hamsooni_zip::modify::{self, ModifyReport, Op};
use hamsooni_zip::tempdir::TempRun;

/// 암호가 필요해서 물어본 뒤 다시 할 일
#[derive(Clone)]
pub(super) enum RetryOp {
    Mod(Op),
    Test,
    Preview(String),
    OpenWith(Vec<String>),
    OpenMusic(Vec<String>),
}

pub(super) struct OpenWithDlg {
    pub files: Vec<PathBuf>,
    pub run: TempRun,
    pub remember: bool,
    pub skipped: usize,
}


/// 열린 압축 파일 이름이 없을 때도 빈 따옴표가 보이지 않게 한다.
pub(super) fn open_archive_put_hint(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        t!("지금 열린 압축 파일에 넣을 수 있어요 (보고 있는 폴더 기준)").to_string()
    } else {
        t!("지금 열린 '{name}' 에 넣을 수 있어요 (보고 있는 폴더 기준)", name = name)
    }
}

impl App {
    pub(super) fn session_or_listing_pw(&self) -> Option<Secret> {
        self.session_pw.clone().or_else(|| self.listing.as_ref().and_then(|l| l.password.clone()))
    }

    /// 열린 압축 파일을 고칠 수 있으면 None, 아니면 이유
    pub(super) fn modify_block_reason(&self) -> Option<String> {
        match &self.listing {
            None => Some(t!("먼저 압축 파일을 열어 주세요").into()),
            Some(l) if l.salvage || l.index_status != hamsooni_zip::model::IndexStatus::Ok => {
                Some(t!("목차가 손상된 압축 파일은 내용을 바꿀 수 없어요. 살릴 수 있는 항목을 푼 뒤 새로 압축해 주세요").into())
            }
            Some(l) => modify::can_modify(l).err(),
        }
    }

    pub(super) fn start_repair(&mut self, ctx: &egui::Context, f: PathBuf) {
        self.start_repair_with(ctx, f, self.session_or_listing_pw());
    }

    pub(super) fn start_repair_with(&mut self, ctx: &egui::Context, f: PathBuf, pw: Option<Secret>) {
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.next_job_archive = Some(f.clone());
        self.start(ctx, "repair", &t!("고치는 중… {a0}", a0 = name), None, move |ctl, _tmp| {
            Done::Repaired(hamsooni_zip::ziprepair::repair_with(&f, None, pw.as_ref(), &ctl))
        });
    }

    pub(super) fn on_repaired(&mut self, res: Result<hamsooni_zip::ziprepair::RepairReport, Error>) {
        match res {
            // 암호가 걸린 항목은 암호 없이 내용을 볼 수 없으니 '모두 확인했어요'라고 하지 않음
            Ok(r) if r.nothing_wrong && r.unverified > 0 => {
                let lines = vec![
                    t!("암호 없이 확인할 수 있는 항목 {a0}개는 끝까지 풀어 검사값까지 확인했어요. 새 파일은 만들지 않았어요", a0 = r.kept.saturating_sub(r.unverified)),
                    t!("암호가 걸린 {a0}개는 암호 없이 내용을 검사할 수 없어요. 풀 때 검사해요", a0 = r.unverified),
                ];
                self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: t!("고칠 곳을 찾지 못했어요").into(), lines, reveal: None });
            }
            Ok(r) if r.nothing_wrong => {
                self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("고칠 곳이 없어요 ✅").into(), lines: vec![t!("항목 {a0}개를 모두 끝까지 풀어 검사값까지 확인했어요. 새 파일은 만들지 않았어요", a0 = r.kept)], reveal: None });
            }
            Ok(r) => {
                let out = r.out.clone();
                let mut lines = vec![t!("{a0}개 중 {a1}개를 살려 새 파일에 담았어요. 원본은 그대로 뒀어요", a0 = r.found, a1 = r.kept)];
                if r.dropped > 0 {
                    lines.push(t!("손상된 {a0}개는 뺐어요 (이유는 결과 목록에)", a0 = r.dropped));
                }
                if r.unverified > 0 {
                    lines.push(t!("암호가 걸린 {a0}개는 암호 없이 내용 검사를 할 수 없어 그대로 넣었어요 (풀 때 검사해요)", a0 = r.unverified));
                }
                if let Some(s) = &r.stop_reason {
                    lines.push(s.clone());
                }
                if !r.had_central {
                    lines.push(t!("끝의 목록이 없거나 손상돼서 파일을 처음부터 훑어 찾았어요").into());
                }
                if let Some(m) = &r.missing_piece {
                    lines.push(m.clone());
                }
                if let Some(o) = &out {
                    lines.push(o.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                }
                let folder = out.as_ref().and_then(|o| o.parent().map(Path::to_path_buf));
                let n = Notice { details: None, kind: NoticeKind::Ok, title: t!("고쳤어요 🔧").into(), lines, reveal: out.clone() };
                self.notice_with_results(n, hamsooni_zip::results::ResultList { rows: r.rows, folder, test: false });
            }
            Err(Error::Cancelled) => self.stopped(t!("취소했어요"), Some(t!("고치기를 멈췄어요. 새 파일은 만들지 않았어요").into())),
            Err(Error::PasswordRequired) => {
                if let Some(p) = self.last_open.clone() {
                    self.ask = Some(PwAsk { what: AskFor::Repair(p), input: PwField::default(), wrong: false });
                } else {
                    self.error(t!("고치지 못했어요"), t!("비공개 목차 ZIP을 고치려면 암호가 필요해요").into());
                }
            }
            Err(Error::WrongPassword) => {
                if let Some(p) = self.last_open.clone() {
                    self.ask = Some(PwAsk { what: AskFor::Repair(p), input: PwField::default(), wrong: true });
                } else {
                    self.error(t!("고치지 못했어요"), t!("암호가 맞지 않아요. 다시 입력해 주세요").into());
                }
            }
            Err(e) => self.error(t!("고치지 못했어요"), e.to_string()),
        }
    }

    // ------------------------------------------------------------ 추가 / 삭제

    pub(super) fn start_modify(&mut self, ctx: &egui::Context, op: Op) {
        let Some(l) = self.listing.clone() else { return };
        if let Some(r) = self.modify_block_reason() {
            self.error(t!("이 압축 파일은 고칠 수 없어요"), r);
            return;
        }
        self.last_retry = Some(RetryOp::Mod(op.clone()));
        let pw = self.session_or_listing_pw();
        let path = l.path.clone();
        let label = match &op {
            Op::Add { .. } => t!("압축 파일에 넣는 중…"),
            Op::Delete { .. } => t!("압축 파일에서 지우는 중…"),
            Op::Rename { .. } => t!("이름 바꾸는 중…"),
        };
        self.keep_cwd = Some(self.cwd.clone());
        let is_add = matches!(op, Op::Add { .. });
        diag::record("modify_start", &[("add", Field::Tag(if is_add { "yes" } else { "no" })), ("entries", Field::Num(l.entries.len() as u64)), ("type", Field::Tag(l.kind.label()))]);
        // 파일 넣기는 설정의 「압축 파일 정보 지우기」를 따름 (열어 본 파일 다시 넣기는 제외)
        let plain = std::mem::take(&mut self.modify_plain);
        let fast = self.settings.fast;
        let keep_compressed = self.settings.keep_compressed;
        let user_level = self.settings.level;
        let clean_info = if is_add && !plain { self.settings.clean_opts() } else { hamsooni_zip::cleaninfo::CleanOpts::NONE };
        self.next_job_archive = Some(path.clone());
        self.start(ctx, "modify", label, path.parent().map(Path::to_path_buf), move |ctl, tmp| {
            // 새로 넣는 파일: 이 압축 파일의 방식을 따르고(Zstd 면 Zstd), 정도는 사용자가 정한 값
            let (method, level) = modify::edit_compress_options(&path, user_level);
            let o = CompressOptions { method, level, clean_info, fast, keep_compressed, ..Default::default() };
            Done::Modified(modify::modify_archive(&path, &op, pw.as_ref(), &o, &ctl, &tmp))
        });
    }

    pub(super) fn on_modified(&mut self, ctx: &egui::Context, res: Result<ModifyReport, Error>) {
        match res {
            Ok(mut r) => {
                self.edit_on_modified(true);
                if r.added_files + r.added_dirs + r.replaced + r.removed + r.renamed == 0 {
                    let _ = r.undo.take();
                    // 모두 빠졌으면 「같은 이름」 탓이 아니라 빠진 파일과 이유를 보여 준다
                    let lines = if r.locked.is_empty() { vec![t!("같은 이름 파일은 넣지 않았어요").into()] } else { left_out_lines(&r.locked) };
                    self.after_open = Some(Notice { details: None, kind: NoticeKind::Info, title: t!("압축 파일은 그대로예요").into(), lines, reveal: None });
                    if let Some(p) = self.last_open.clone() {
                        let pw = self.session_pw.clone();
                        self.reopen_keep(ctx, p, pw);
                    }
                    return;
                }
                self.undo_start(r.undo.take());
                let mut lines = Vec::new();
                if r.added_files + r.added_dirs > 0 {
                    lines.push(t!("➕ 파일 {a0}개 · 폴더 {a1}개를 넣었어요", a0 = r.added_files, a1 = r.added_dirs));
                }
                if r.replaced > 0 {
                    lines.push(t!("같은 이름의 파일 {a0}개는 새 것으로 바꿨어요", a0 = r.replaced));
                }
                if r.removed > 0 {
                    lines.push(t!("🗑 항목 {a0}개를 지웠어요", a0 = r.removed));
                }
                if r.renamed > 0 {
                    lines.push(t!("✏ 이름을 바꾼 항목 {a0}개", a0 = r.renamed));
                }
                lines.extend(super::done::skipped_lines(&r.skipped));
                lines.extend(left_out_lines(&r.locked));
                if r.clean_info.any() {
                    lines.extend(super::done::clean_info_lines(r.clean_info, &r.clean, false));
                }
                lines.push(t!("새 파일 크기 {a0} · 새로 만든 파일로 한 번에 바꿔서, 도중에 실패해도 원본은 그대로 두도록 만들었어요", a0 = human_size(r.bytes_out)));
                self.after_open = Some(Notice { details: None, kind: NoticeKind::Ok, title: t!("압축 파일을 바꿨어요 ✅").into(), lines, reveal: None });
                if let Some(p) = self.last_open.clone() {
                    let pw = self.session_pw.clone();
                    self.reopen_keep(ctx, p, pw);
                }
            }
            Err(e @ (Error::PasswordRequired | Error::WrongPassword)) => {
                self.edit_on_modified(false);
                self.session_pw = None;
                self.ask = Some(PwAsk { what: AskFor::Retry, input: PwField::default(), wrong: matches!(e, Error::WrongPassword) });
            }
            Err(e) => self.edit_on_modified_err(e),
        }
    }

    fn edit_on_modified_err(&mut self, e: Error) {
        self.edit_on_modified(false);
        {
            // 사용자가 멈춘 것은 오류(빨강)가 아니라 차분한 안내이고, 같은 말(취소했어요)을 두 번 쓰지 않는다
            if matches!(e, Error::Cancelled) {
                self.stopped(t!("취소했어요 (원본은 그대로예요)"), None);
            } else {
                self.error(t!("바꾸지 못했어요 (원본은 그대로예요)"), e.to_string());
            }
        }
    }

    pub(super) fn reopen_keep(&mut self, ctx: &egui::Context, path: PathBuf, pw: Option<Secret>) {
        let keep = self.keep_cwd.take();
        self.open_path_with(ctx, path, pw.or_else(|| self.listing.as_ref().and_then(|l| l.password.clone())));
        self.keep_cwd = keep;
    }

    pub(super) fn confirm_delete_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(paths) = self.confirm_del.take() else { return };
        let (mut yes, mut no) = (false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("🗑 지울까요?"), 420.0).open(&mut open).show(ctx, |ui| widgets::dialog_scroll_footer(ui, |ui| {
            ui.label(t!("고른 항목 {a0}개를 압축 파일 안에서 지워요.", a0 = paths.len()));
            for s in paths.iter().take(5) {
                ui.add(egui::Label::new(RichText::new(format!("  · {s}")).color(p.subtext)).truncate());
            }
            if paths.len() > 5 {
                ui.label(RichText::new(t!("… 외 {a0}개", a0 = paths.len() - 5)).color(p.subtext));
            }
        }, |ui| {
            ui.label(RichText::new(t!("폴더를 고르면 그 안의 파일도 모두 지워져요. 되돌릴 수 없어요.")).color(p.danger));
            let a = widgets::dialog_actions_with(
                ui,
                widgets::MainBtn::Danger(t!("지우기")),
                &[],
                Some(t!("취소")),
                widgets::DialogActionOpts { lock_id: Some("del-entries"), focus_cancel: true, ..Default::default() },
            );
            yes = a.main;
            no = a.cancel;
        }));
        if yes {
            self.start_modify(ctx, Op::Delete { paths });
        } else if open && !no {
            self.confirm_del = Some(paths);
        }
    }

    /// 탐색기에서 압축 파일 창으로 끌어 놓은 일반 파일: 추가할지 새로 압축할지 묻는다
    pub(super) fn drop_choice_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(paths) = self.drop_choice.take() else { return };
        let (mut add, mut new, mut no) = (false, false, false);
        let mut open = true;
        let name = self.listing.as_ref().and_then(|l| l.path.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        widgets::dialog(ctx, t!("어떻게 할까요?"), 440.0).open(&mut open).show(ctx, |ui| widgets::dialog_fit_body(ui, |ui| {
            ui.label(t!("끌어다 놓은 항목 {a0}개", a0 = paths.len()));
            ui.label(RichText::new(open_archive_put_hint(&name)).color(p.subtext));
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("열린 압축 파일에 넣기")), &[(t!("새 압축 파일로 만들기"), true)], Some(t!("취소")));
            add = a.main;
            new = a.extra == Some(0);
            no = a.cancel;
        }));
        if add {
            self.start_add(ctx, paths, self.cwd.clone());
        } else if new {
            self.compress_paths(ctx, paths);
        } else if open && !no {
            self.drop_choice = Some(paths);
        }
    }

    /// 창에 압축 파일만 놓았을 때 — 쉬운 모드와 같은 「어떻게 할까요?」 (풀기 / 새 압축 파일로 만들기 / 취소, 여럿이면 모두 풀기)
    pub(super) fn drop_ask_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(paths) = self.drop_ask.take() else { return };
        let (mut ex, mut pack, mut no) = (false, false, false);
        let mut open = true;
        let one = paths.len() == 1;
        widgets::dialog(ctx, t!("어떻게 할까요?"), 440.0).open(&mut open).show(ctx, |ui| widgets::dialog_fit_body(ui, |ui| {
            let first = paths[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.label(RichText::new(if one { first } else { t!("압축 파일 {a0}개", a0 = paths.len()) }).strong());
            ui.label(RichText::new(t!("원본은 그대로 둬요.")).color(p.subtext));
            ui.add_space(4.0);
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(if one { t!("풀기") } else { t!("모두 풀기") }), &[(t!("새 압축 파일로 만들기"), true)], Some(t!("취소")));
            ex = a.main;
            pack = a.extra == Some(0);
            no = a.cancel;
        }));
        if ex {
            self.start_batch(ctx, paths, hamsooni_zip::extract::Mode::Smart);
        } else if pack {
            self.compress_paths(ctx, paths);
        } else if open && !no {
            self.drop_ask = Some(paths);
        }
    }

    /// 압축 파일과 다른 파일(폴더 포함)을 섞어 놓았을 때 — 짐작하지 않고 묻는다
    pub(super) fn mixed_drop_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some((arcs, rest)) = self.mixed_drop.take() else { return };
        let (mut extract, mut pack, mut no) = (false, false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("어떻게 할까요?"), 460.0).open(&mut open).show(ctx, |ui| widgets::dialog_fit_body(ui, |ui| {
            ui.label(t!("압축 파일 {a0}개와 다른 항목 {a1}개를 함께 놓았어요", a0 = arcs.len(), a1 = rest.len()));
            ui.label(RichText::new(t!("압축 파일만 풀거나, 놓은 것을 모두 새 압축 파일 하나로 묶을 수 있어요")).color(p.subtext));
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(if arcs.len() == 1 { t!("풀기") } else { t!("모두 풀기") }), &[(t!("새 압축 파일로 만들기"), true)], Some(t!("취소")));
            extract = a.main;
            pack = a.extra == Some(0);
            no = a.cancel;
        }));
        if extract {
            if arcs.len() == 1 {
                self.open_path(ctx, arcs[0].clone());
            } else {
                self.start_batch(ctx, arcs, hamsooni_zip::extract::Mode::Smart);
            }
        } else if pack {
            let mut all = arcs;
            all.extend(rest);
            self.compress_paths(ctx, all);
        } else if open && !no {
            self.mixed_drop = Some((arcs, rest));
        }
    }

    /// 놓인 일반 파일 처리 (압축 파일이 열려 있고 고칠 수 있으면 묻고, 아니면 새로 압축)
    pub(super) fn dropped_plain(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if self.listing.is_some() && self.modify_block_reason().is_none() {
            self.drop_choice = Some(paths);
        } else {
            self.compress_paths(ctx, paths);
        }
    }

    // ------------------------------------------------------------ 열어 보기

    pub(super) fn preview(&mut self, ctx: &egui::Context, path: String) {
        let Some(l) = self.listing.clone() else { return };
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        if platform::is_runnable_name(&name) {
            self.error(t!("프로그램·스크립트라서 바로 열지 않아요"), t!("'{name}' 은(는) 열면 실행될 수 있어요. 열어 보기 대신 '선택 항목 풀기'로 풀어서, 믿을 수 있는 파일인지 확인한 뒤 직접 실행해 주세요", name = name));
            return;
        }
        self.last_retry = Some(RetryOp::Preview(path.clone()));
        let pw = self.session_or_listing_pw();
        let allow = std::mem::take(&mut self.allow);
        self.allow_last = allow;
        self.start(ctx, "preview", t!("임시로 꺼내는 중…"), None, move |ctl, tmp| {
            let run = match tmp.new_run() {
                Ok(r) => r,
                Err(e) => return Done::Previewed(Err(e.into())),
            };
            let dest = run.join("open");
            if let Err(e) = std::fs::create_dir_all(&dest) {
                return Done::Previewed(Err(e.into()));
            }
            let opts = ExtractOptions { password: pw, mode: hamsooni_zip::extract::Mode::Direct, select: Some(vec![path.clone()]), limits: allow.limits(), ..Default::default() };
            match extract_listing(&l, &dest, &opts, &ctl, &tmp) {
                Ok(rep) => match rep.placed.into_iter().next() {
                    Some(f) if f.is_file() => {
                        // 고쳐서 저장하는지 지켜봄: 지우기 전에 물어보고, 강제 종료돼도 다음 시작 때 지우지 않음
                        run.watch(&f, &path, &l.path);
                        Done::Previewed(Ok((f, run)))
                    }
                    _ => Done::Previewed(Err(Error::Format(t!("파일이 아니라서 열 수 없어요").into()))),
                },
                Err(e) => Done::Previewed(Err(e)),
            }
        });
    }

    pub(super) fn on_previewed(&mut self, res: Result<(PathBuf, TempRun), Error>) {
        if let Err(e) = &res {
            if self.offer_confirm(e, safety::Then::Retry, false) {
                return;
            }
        }
        match res {
            Ok((file, run)) => {
                platform::open_file(&file);
                self.preview_runs.push(run);
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.set_notice(Notice {
                    details: None,
                    kind: NoticeKind::Ok,
                    title: t!("'{name}' 을(를) 열었어요", name = name),
                    lines: vec![t!("임시로 꺼내서 연 거예요. 바꿔서 저장했다면, 닫거나 다른 압축 파일을 열 때 압축에 다시 넣을지 물어볼게요").into()],
                    reveal: None,
                });
            }
            Err(e @ (Error::PasswordRequired | Error::WrongPassword)) => {
                self.session_pw = None;
                self.ask = Some(PwAsk { what: AskFor::Retry, input: PwField::default(), wrong: matches!(e, Error::WrongPassword) });
            }
            Err(e) => self.set_notice(failure_notice(&e, t!("열지 못했어요"))),
        }
    }

    /// 연결 프로그램으로 열기: 여러 파일을 임시로 꺼내 고른 프로그램으로 연다. 윈도우 기본 앱은 바꾸지 않음.
    pub(super) fn start_open_with(&mut self, ctx: &egui::Context, paths: Vec<String>) {
        let Some(l) = self.listing.clone() else { return };
        let mut files = Vec::new();
        let mut skipped = 0usize;
        for path in paths {
            let name = path.rsplit('/').next().unwrap_or(&path);
            if platform::is_runnable_name(name) {
                skipped += 1;
                continue;
            }
            files.push(path);
        }
        if files.is_empty() {
            if skipped > 0 {
                self.error(t!("프로그램·스크립트라서 바로 열지 않아요"), t!("고른 파일 중 프로그램·스크립트는 건너뛰었어요").into());
            }
            return;
        }
        self.last_retry = Some(RetryOp::OpenWith(files.clone()));
        let pw = self.session_or_listing_pw();
        let allow = std::mem::take(&mut self.allow);
        self.allow_last = allow;
        self.start(ctx, "open_with", t!("임시로 꺼내는 중…"), None, move |ctl, tmp| {
            let run = match tmp.new_run() {
                Ok(r) => r,
                Err(e) => return Done::OpenedWith(Err(e.into())),
            };
            let dest = run.join("open");
            if let Err(e) = std::fs::create_dir_all(&dest) {
                return Done::OpenedWith(Err(e.into()));
            }
            let opts = ExtractOptions { password: pw, mode: hamsooni_zip::extract::Mode::Direct, select: Some(files.clone()), limits: allow.limits(), ..Default::default() };
            match extract_listing(&l, &dest, &opts, &ctl, &tmp) {
                Ok(rep) => {
                    let placed: Vec<PathBuf> = rep.placed.into_iter().filter(|f| f.is_file()).collect();
                    if placed.is_empty() {
                        return Done::OpenedWith(Err(Error::Format(t!("파일이 아니라서 열 수 없어요").into())));
                    }
                    for f in &placed {
                        if let Ok(rel) = f.strip_prefix(&dest) {
                            let inner = rel.to_string_lossy().replace('\\', "/");
                            run.watch(f, &inner, &l.path);
                        }
                    }
                    Done::OpenedWith(Ok((placed, run, skipped)))
                }
                Err(e) => Done::OpenedWith(Err(e)),
            }
        });
    }

    pub(super) fn start_open_music(&mut self, ctx: &egui::Context, paths: Vec<String>) {
        if hamsooni_zip::openwith::music_app().is_none() {
            self.error(t!("이 PC에서 음악 앱을 찾지 못했어요"), t!("연결 프로그램으로 열기를 써 주세요").into());
            return;
        }
        self.open_as_music = true;
        self.last_retry = Some(RetryOp::OpenMusic(paths.clone()));
        self.start_open_with(ctx, paths);
        // start_open_with 이 last_retry 를 OpenWith 로 덮어 쓸 수 있어 다시 기억
        if let Some(RetryOp::OpenWith(ps)) = &self.last_retry {
            self.last_retry = Some(RetryOp::OpenMusic(ps.clone()));
        }
    }

    pub(super) fn on_opened_with(&mut self, res: Result<(Vec<PathBuf>, TempRun, usize), Error>) {
        if let Err(e) = &res {
            if self.offer_confirm(e, safety::Then::Retry, false) {
                return;
            }
        }
        match res {
            Ok((files, run, skipped)) => {
                if std::mem::take(&mut self.open_as_music) {
                    self.preview_runs.push(run);
                    match hamsooni_zip::openwith::music_app() {
                        Some(app) => self.launch_chosen(&app, &files, skipped),
                        None => self.error(t!("이 PC에서 음악 앱을 찾지 못했어요"), t!("연결 프로그램으로 열기를 써 주세요").into()),
                    }
                    return;
                }
                if let Some(app) = hamsooni_zip::openwith::pick_app(&self.settings.open_with, &self.settings.open_with_last, &files).map(|p| p.to_path_buf()) {
                    self.preview_runs.push(run);
                    self.launch_chosen(&app, &files, skipped);
                } else {
                    self.open_with_dlg = Some(OpenWithDlg { files, run, remember: false, skipped });
                }
            }
            Err(e @ (Error::PasswordRequired | Error::WrongPassword)) => {
                self.session_pw = None;
                self.ask = Some(PwAsk { what: AskFor::Retry, input: PwField::default(), wrong: matches!(e, Error::WrongPassword) });
            }
            Err(e) => self.set_notice(failure_notice(&e, t!("열지 못했어요"))),
        }
    }

    fn launch_chosen(&mut self, app: &Path, files: &[PathBuf], skipped: usize) {
        match hamsooni_zip::openwith::launch(app, files) {
            Ok(()) => {
                let mut lines = vec![t!("지정한 프로그램으로 열었어요").into()];
                if skipped > 0 {
                    lines.push(t!("고른 파일 중 프로그램·스크립트는 건너뛰었어요").into());
                }
                self.set_notice(Notice {
                    details: None,
                    kind: NoticeKind::Ok,
                    title: t!("지정한 프로그램으로 열었어요").into(),
                    lines,
                    reveal: None,
                });
            }
            Err(e) => self.error(t!("프로그램을 찾지 못했어요"), e),
        }
    }

    pub(super) fn open_with_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut dlg) = self.open_with_dlg.take() else { return };
        let mut close = false;
        let mut browse = false;
        let mut win_dlg = false;
        let mut use_last = false;
        widgets::dialog(ctx, t!("연결 프로그램으로 열기"), 460.0)
            .show(ctx, |ui| {
                ui.label(RichText::new(t!("윈도우 기본 앱은 바꾸지 않아요. 「항상 이 앱 사용」은 쓰지 않아요")).color(p.subtext));
                ui.add_space(6.0);
                let locked = self.lock_on(hamsooni_zip::lock::Scope::Assoc);
                ui.add_enabled_ui(!locked, |ui| {
                    widgets::on_off_row(ui, &mut dlg.remember, t!("이 형식은 다음에도 이 프로그램으로"));
                });
                if locked {
                    ui.label(RichText::new(t!("🔒 잠겨 있어요 (설정 잠금)")).color(p.subtext).small());
                }
                ui.add_space(6.0);
                let mut extras = vec![(t!("프로그램 찾아보기…"), true)];
                let has_last = !self.settings.open_with_last.as_os_str().is_empty();
                if has_last {
                    extras.insert(0, (t!("마지막으로 쓴 프로그램"), true));
                }
                if cfg!(windows) && dlg.files.len() == 1 {
                    extras.push((t!("윈도우에서 고르기"), true));
                }
                let a = widgets::dialog_actions(ui, widgets::MainBtn::None, &extras, Some(t!("취소")));
                if let Some(i) = a.extra {
                    let mut names = Vec::new();
                    if has_last {
                        names.push("last");
                    }
                    names.push("browse");
                    if cfg!(windows) && dlg.files.len() == 1 {
                        names.push("win");
                    }
                    match names.get(i).copied() {
                        Some("last") => use_last = true,
                        Some("browse") => browse = true,
                        Some("win") => win_dlg = true,
                        _ => {}
                    }
                }
                close = a.cancel;
            });
        if use_last {
            let app = self.settings.open_with_last.clone();
            self.remember_and_launch(app, &dlg);
            self.preview_runs.push(dlg.run);
            return;
        }
        if browse {
            let mut fd = super::nativedlg::FileDialog::new().set_title(t!("프로그램 찾아보기…"));
            if cfg!(windows) {
                fd = fd.add_filter(t!("실행 파일"), &["exe"]);
            }
            if let Some(app) = fd.pick_file() {
                self.remember_and_launch(app, &dlg);
                self.preview_runs.push(dlg.run);
                return;
            }
        }
        if win_dlg {
            if let Some(_f) = dlg.files.first() {
                #[cfg(windows)]
                match hamsooni_zip::openwith::windows_dialog(_f) {
                    Ok(()) => {
                        self.preview_runs.push(dlg.run);
                        return;
                    }
                    Err(e) => self.error(t!("연결 프로그램 창을 열지 못했어요"), e),
                }
                #[cfg(not(windows))]
                {}
            }
        }
        if !close {
            self.open_with_dlg = Some(dlg);
        } else {
            self.preview_runs.push(dlg.run);
        }
    }

    fn remember_and_launch(&mut self, app: PathBuf, dlg: &OpenWithDlg) {
        self.settings.open_with_last = app.clone();
        if dlg.remember && !self.lock_on(hamsooni_zip::lock::Scope::Assoc) {
            for f in &dlg.files {
                let e = hamsooni_zip::openwith::ext_of(&f.to_string_lossy());
                if !e.is_empty() {
                    hamsooni_zip::openwith::set(&mut self.settings.open_with, &e, app.clone());
                }
            }
            self.save_settings();
        } else {
            self.save_settings();
        }
        self.launch_chosen(&app, &dlg.files, dlg.skipped);
    }

    // ------------------------------------------------------------ 검사

    pub(super) fn test_archive(&mut self, ctx: &egui::Context) {
        let Some(l) = self.listing.clone() else { return };
        self.last_retry = Some(RetryOp::Test);
        let pw = self.session_or_listing_pw();
        let allow = std::mem::take(&mut self.allow);
        self.allow_last = allow;
        self.start(ctx, "test", t!("검사하는 중…"), None, move |ctl, tmp| {
            let opts = ExtractOptions { password: pw, test_only: true, limits: allow.limits(), ..Default::default() };
            Done::Tested(extract_listing(&l, Path::new("."), &opts, &ctl, &tmp))
        });
    }

    pub(super) fn on_tested(&mut self, res: Result<ExtractReport, Error>) {
        if let Err(e) = &res {
            if self.offer_confirm(e, safety::Then::Retry, false) {
                return;
            }
        }
        match res {
            Ok(r) => {
                let mut lines = vec![t!("파일 {a0}개 · 폴더 {a1}개 · {a2}을(를) 끝까지 풀어 보며 확인했어요 (디스크에는 아무것도 쓰지 않았어요)", a0 = r.files, a1 = r.dirs, a2 = human_size(r.bytes))];
                let specials = r.skipped.iter().filter(|s| s.is_special()).count();
                if r.skipped.len() > specials {
                    lines.push(t!("🔗 링크 {a0}개는 확인 대상에서 뺐어요", a0 = r.skipped.len() - specials));
                }
                if specials > 0 {
                    lines.push(t!("⚠ 장치·파이프 같은 특수 항목 {a0}개는 확인 대상에서 뺐어요", a0 = specials));
                }
                if r.weak_crypto {
                    lines.push(t!("⚠ 오래된 약한 암호(ZipCrypto)가 걸려 있어요").into());
                }
                self.set_notice(Notice { details: None, kind: NoticeKind::Ok, title: t!("이상 없어요 ✅").into(), lines, reveal: None });
            }
            Err(e @ (Error::PasswordRequired | Error::WrongPassword)) => {
                self.session_pw = None;
                self.ask = Some(PwAsk { what: AskFor::Retry, input: PwField::default(), wrong: matches!(e, Error::WrongPassword) });
            }
            Err(Error::Cancelled) => self.stopped(t!("취소했어요"), Some(t!("검사를 멈췄어요").into())),
            Err(e) => self.error(t!("문제를 찾았어요"), e.to_string()),
        }
    }

    /// 암호를 받은 뒤 하던 일을 다시 한다
    pub(super) fn retry_last(&mut self, ctx: &egui::Context) {
        match self.last_retry.clone() {
            Some(RetryOp::Mod(op)) => self.start_modify(ctx, op),
            Some(RetryOp::Test) => self.test_archive(ctx),
            Some(RetryOp::Preview(p)) => self.preview(ctx, p),
            Some(RetryOp::OpenWith(ps)) => self.start_open_with(ctx, ps),
            Some(RetryOp::OpenMusic(ps)) => self.start_open_music(ctx, ps),
            None => {}
        }
    }

    // ------------------------------------------------------------ 변환 / 자동 풀기

    pub(super) fn open_convert(&mut self, sfx: bool) {
        let Some(l) = self.listing.clone() else { return };
        self.pending = Some(PendingCompress {
            inputs: vec![l.path.clone()],
            format: if sfx || l.kind == hamsooni_zip::model::ArchiveKind::SevenZ { Format::Zip } else { Format::SevenZ },
            method: if sfx { Method::Deflate } else { self.method },
            level: self.level,
            pw: PwField::default(),
            pw2: PwField::default(),
            use_pw: false,
            solid: true,
            hide_names: true,
            split: SplitChoice::None,
            custom_mb: "100".into(),
            convert_from: Some(l.path.clone()),
            sfx,
            legacy_names: self.legacy_names,
            zip_crypto: false,
            ai_zip: false,
            ai_index_access: None,
            ai_memo: String::new(),
            ai_index_always: false,
            clean_info: self.settings.clean_info,
            clean_items: self.settings.clean_items,
            fast: self.settings.fast,
            keep_compressed: self.settings.keep_compressed,
            name_date: self.settings.name_date,
            send: false,
            dev: Vec::new(),
            dev_cut: false,
            dev_exclude: false,
            name_hint: None,
            name_pick: false,
            est: Default::default(),
            receipt: self.settings.receipt,
            receipt_pw_ok: false,
            receipt_ask: None,
            mail: self.settings.mail_kind(),
            save_to: self.settings.save_default.clone(),
        });
    }

    /// 열린 ZIP 을 그대로 자동 풀기 exe 로
    pub(super) fn sfx_from_open(&mut self, ctx: &egui::Context) {
        let Some(l) = self.listing.clone() else { return };
        let stem = hamsooni_zip::open::display_stem(&l.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let mut dlg = super::nativedlg::FileDialog::new().set_title(t!("자동 풀기 파일 저장")).add_filter(t!("실행 파일"), &["exe"]).set_file_name(format!("{stem}.exe"));
        if let Some(d) = l.path.parent() {
            dlg = dlg.set_directory(d);
        }
        let Some(mut out) = dlg.save_file() else { return };
        if out.extension().is_none_or(|e| !e.eq_ignore_ascii_case("exe")) {
            out.as_mut_os_string().push(".exe");
            out = super::unique_out(out); // 붙인 이름은 저장 창이 덮어쓰기를 묻지 않았음
        }
        let zip = l.path.clone();
        self.job_src = vec![zip.clone()];
        self.next_job_archive = Some(out.clone());
        self.start(ctx, "sfx", t!("자동 풀기 파일 만드는 중…"), out.parent().map(Path::to_path_buf), move |ctl, _tmp| {
            let r = (|| {
                let me = std::env::current_exe()?;
                let n = hamsooni_zip::sfx::build(&me, &zip, &out, &ctl)?;
                Ok(CompressReport { output: out.clone(), files: 0, dirs: 0, bytes_in: std::fs::metadata(&zip)?.len(), bytes_out: n, skipped: vec![], parts: vec![out.clone()], encrypted: false, name_fallbacks: 0, ..Default::default() })
            })();
            Done::Compressed(r)
        });
    }

    /// '압축 시작' 눌렀을 때 변환/자동 풀기 쪽 처리 (저장 위치를 고른 뒤)
    pub(super) fn run_convert(&mut self, ctx: &egui::Context, arc: PathBuf, out: PathBuf, opts: CompressOptions, sfx: bool) {
        let pw = self.session_or_listing_pw();
        let receipt = std::mem::take(&mut self.receipt_next);
        let detail_ok = std::mem::take(&mut self.receipt_detail_ok);
        let label = if sfx { t!("자동 풀기 파일 만드는 중…") } else { t!("형식을 바꾸는 중…") };
        self.job_src = vec![arc.clone()];
        self.next_job_archive = Some(out.clone());
        self.start(ctx, "convert", label, out.parent().map(Path::to_path_buf), move |ctl, tmp| {
            let r = (|| {
                if !sfx {
                    let mut rep = modify::convert(&arc, &out, &opts, pw.as_ref(), &ctl, &tmp)?;
                    hamsooni_zip::receipt::attach_with(&mut rep, &opts, receipt, detail_ok, &ctl, &tmp);
                    return Ok(rep);
                }
                let run = tmp.new_run()?;
                let z = run.join("inner.zip");
                let mut rep = modify::convert(&arc, &z, &opts, pw.as_ref(), &ctl, &tmp)?;
                let me = std::env::current_exe()?;
                let n = hamsooni_zip::sfx::build(&me, &z, &out, &ctl)?;
                rep.output = out.clone();
                rep.parts = vec![out.clone()];
                rep.bytes_out = n;
                super::actions::rehash_sfx(&mut rep, &ctl);
                hamsooni_zip::receipt::attach_with(&mut rep, &opts, receipt, detail_ok, &ctl, &tmp);
                Ok(rep)
            })();
            Done::Compressed(r)
        });
    }
}

// ------------------------------------------------------------ 탐색기·바탕화면으로 끌어내기 (OLE)
impl App {
    /// 압축 파일 항목을 끌다가 포인터가 창 밖으로 나가면 OLE 끌어다 놓기를 시작한다.
    /// 아무것도 미리 풀지 않고, 받는 쪽이 놓는 순간에만 임시 폴더로 풀어 건넨다.
    pub(super) fn drag_out_check(&mut self, ctx: &egui::Context) {
        if !cfg!(windows) || self.job.is_some() || self.listing.is_none() {
            return;
        }
        if !egui::DragAndDrop::has_payload_of_type::<ArchDrag>(ctx) {
            return;
        }
        let (pos, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let rect = ctx.content_rect();
        let outside = match pos {
            Some(q) => !rect.shrink(1.0).contains(q),
            None => false,
        };
        if !down || !outside {
            return;
        }
        let Some(d) = egui::DragAndDrop::take_payload::<ArchDrag>(ctx) else { return };
        let Some(l) = self.listing.clone() else { return };
        let pw = self.session_or_listing_pw();
        let select = d.paths.clone();
        let tmp = self.tmp.clone();
        // 끌어내기 결과 목록 (메모리에만)
        let got: std::sync::Arc<std::sync::Mutex<Option<Vec<hamsooni_zip::results::Row>>>> = Default::default();
        let got2 = got.clone();
        let stage: hamsooni_zip::dragout::Stage = Box::new(move || {
            let run = tmp.new_run().map_err(|e| e.to_string())?;
            let dest = run.join("drag");
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            let opts = ExtractOptions { password: pw, mode: hamsooni_zip::extract::Mode::Direct, select: Some(select), ..Default::default() };
            let rep = extract_listing(&l, &dest, &opts, &Control::new(), &tmp).map_err(|e| match e {
                // 끌어내는 중에는 물어볼 수 없음 → 보통 풀기로 안내
                Error::NeedsConfirm(_) => format!("{e} {}", t!("'선택 항목 풀기'로 풀면 물어보고 풀 수 있어요")),
                e => e.to_string(),
            })?;
            if let Ok(mut g) = got2.lock() {
                *g = Some(rep.rows);
            }
            // BUG-2: 받는 쪽(탐색기)이 이 임시 파일을 사용자 자리로 복사하면 임시 폴더의 「색인 안 함」도 따라가므로 넘기기 전에 끈다
            for p in &rep.placed {
                hamsooni_zip::platform::clear_not_content_indexed_tree(p);
            }
            Ok((rep.placed, run))
        });
        diag::record("dragout_start", &[("items", Field::Num(d.paths.len() as u64))]);
        let outcome = hamsooni_zip::dragout::drag_out(stage);
        // OLE 가 마우스 버튼 뗌을 삼켰으니 egui 에게 알려 준다
        egui::DragAndDrop::clear_payload(ctx);
        self.release_pending = pos;
        ctx.request_repaint();
        match outcome {
            Some(o) => {
                if let Some(r) = o.run {
                    self.preview_runs.push(r);
                }
                if let Some(e) = o.error {
                    self.error(t!("끌어내지 못했어요"), e);
                } else if o.copied {
                    let n = Notice {
                        details: None,
                        kind: NoticeKind::Ok,
                        title: t!("끌어서 꺼냈어요 🎉").into(),
                        lines: vec![t!("놓은 곳에 복사됐어요. 평소 풀기와 같은 안전 검사를 거쳤고, 임시로 풀어 둔 파일은 이 압축 파일을 닫으면 지워요").into()],
                        reveal: None,
                    };
                    let rows = got.lock().ok().and_then(|mut g| g.take()).unwrap_or_default();
                    // 놓은 곳은 받는 프로그램이 정하므로 「폴더 열기」는 없음
                    self.notice_with_results(n, hamsooni_zip::results::ResultList { rows, folder: None, test: false });
                }
            }
            None => self.error(t!("끌어내기를 시작하지 못했어요"), t!("윈도우 끌어다 놓기를 쓸 수 없어요. '선택 항목 풀기'를 이용해 주세요").into()),
        }
    }
}


#[cfg(test)]
mod wording_hint_tests {
    use super::open_archive_put_hint;

    #[test]
    fn empty_open_archive_name_has_no_empty_quotes() {
        let _lang = crate::app::state_tests::env_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        hamsooni_zip::i18n::set_lang("ko");
        for name in ["", "   ", "	"] {
            let s = open_archive_put_hint(name);
            assert!(!s.contains("''"), "{s:?}");
            assert!(!s.contains("「」"), "{s:?}");
            assert!(s.contains("압축 파일"), "{s:?}");
        }
        let s = open_archive_put_hint("가족.zip");
        assert!(s.contains("가족.zip"), "{s}");
        assert!(!s.contains("''"), "{s}");
    }
}

/// 넣을 때 열 수 없거나 넣는 동안 바뀌어 뺀 파일: 머리 줄 + 이름과 이유 (많으면 앞 5개)
pub(super) fn left_out_lines(locked: &[hamsooni_zip::model::SkipNote]) -> Vec<String> {
    let mut lines = Vec::new();
    if locked.is_empty() {
        return lines;
    }
    lines.push(t!("⚠ 열 수 없거나 넣는 동안 바뀐 파일 {a0}개는 빼고 넣었어요", a0 = locked.len()));
    for s in locked.iter().take(5) {
        lines.push(format!("  · {}: {}", s.path, s.reason));
    }
    if locked.len() > 5 {
        lines.push(format!("  {}", t!("…그 밖에 {a0}개", a0 = locked.len() - 5)));
    }
    lines
}
