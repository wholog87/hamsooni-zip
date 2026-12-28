//! (경쟁 앱 불만 조사 1~4번 화면 쪽)
//! - 물어보고 다시 하기: 아주 큰 파일 · 아주 높은 압축률 · 손상된 파일만 빼고 풀기
//! - 고친 임시 파일 지키기: '열기'로 꺼낸 파일을 고쳤으면 지우기 전에 '압축에 다시 넣기 / 따로 저장 / 버리기' 를 묻는다
use super::*;
use hamsooni_zip::error::Ask;
use hamsooni_zip::tempdir::Watched;

/// 사용자가 '그래도 풀기' 로 허락한 것 (다음 작업 하나에만 쓰이고 사라짐)
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct Allow {
    pub(super) big: bool,
    pub(super) ratio: bool,
    pub(super) damaged: bool,
    pub(super) many: bool,
}

impl Allow {
    pub(super) fn limits(&self) -> Limits {
        Limits { allow_big: self.big, allow_ratio: self.ratio, allow_many: self.many, ..Limits::default() }
    }
    fn or(self, o: Allow) -> Allow {
        Allow { big: self.big || o.big, ratio: self.ratio || o.ratio, damaged: self.damaged || o.damaged, many: self.many || o.many }
    }
}

/// 허락받은 뒤 다시 할 일
pub(super) enum Then {
    Extract,
    Batch(BatchItem),
    Retry,
    /// 쉬운 모드: 손상된 압축 파일 — 「살려 보기」(ZIP 은 기존 ZIP 고치기, 그 밖은 손상된 파일만 빼고 풀기)
    EasyRescue(BatchItem),
}

pub(super) struct Confirm {
    pub(super) title: String,
    pub(super) lines: Vec<String>,
    pub(super) yes: String,
    pub(super) grant: Allow,
    pub(super) then: Then,
}

/// 고친 임시 파일을 정리하려던 이유 (다 정한 뒤 이어서 할 일)
#[derive(Clone)]
pub(super) enum AfterEdit {
    Open(PathBuf, Option<Secret>),
    Close,
}

pub(super) struct EditAsk {
    pub(super) files: Vec<Watched>,
    pub(super) then: AfterEdit,
}

/// '압축에 다시 넣기' 진행 중 (한 파일씩: 넣기 → 다시 열기 → 다음 파일)
pub(super) struct EditFlow {
    queue: VecDeque<Watched>,
    current: Option<Watched>,
    then: AfterEdit,
}

impl App {
    /// 작업 실패가 '물어볼 일'이면 질문 창을 띄우고 true
    pub(super) fn offer_confirm(&mut self, e: &Error, then: Then, offer_skip: bool) -> bool {
        let prev = self.allow_last;
        // 쉬운 모드 풀기에서 손상 → 쉬운 말 설명과 「살려 보기」 하나만 (누르지 않으면 원본 그대로 끝)
        let easy_damaged = matches!(then, Then::Batch(_)) && e.is_damaged() && !prev.damaged && self.batch.as_ref().is_some_and(|b| b.easy && !b.test);
        if easy_damaged {
            if let Then::Batch(item) = then {
                let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.confirm = Some(Confirm {
                    title: t!("이 압축 파일은 일부가 손상돼 있어요").into(),
                    lines: vec![
                        name,
                        t!("받는 도중 끊겼거나 저장 장치에 문제가 있었을 수 있어요.").into(),
                        t!("원본은 그대로 두었어요. 「살려 보기」를 누르면 원본은 건드리지 않고 살릴 수 있는 파일만 따로 꺼내 봐요.").into(),
                    ],
                    yes: t!("살려 보기").into(),
                    grant: prev.or(Allow { damaged: true, ..Default::default() }),
                    then: Then::EasyRescue(item),
                });
            }
            return true;
        }
        let mut c = match e {
            Error::NeedsConfirm(Ask::Big { .. }) => Confirm {
                title: e.to_string(),
                lines: vec![t!("남은 공간은 확인했어요. 푸는 동안 공간이 모자라면 멈추고 지워요").into()],
                yes: t!("그래도 풀기").into(),
                grant: prev.or(Allow { big: true, ..Default::default() }),
                then,
            },
            Error::NeedsConfirm(Ask::Ratio { .. }) => Confirm {
                title: e.to_string(),
                lines: vec![t!("믿을 수 있는 곳에서 받은 파일만 풀어 주세요. 푸는 동안 공간이 모자라면 멈추고 지워요").into()],
                yes: t!("그래도 풀기").into(),
                grant: prev.or(Allow { ratio: true, ..Default::default() }),
                then,
            },
            Error::NeedsConfirm(Ask::Many { .. }) => Confirm {
                title: e.to_string(),
                lines: vec![t!("이 컴퓨터 메모리로 감당할 수 있는 만큼만 받아요. 언제든 취소할 수 있어요").into()],
                yes: t!("그래도 풀기").into(),
                grant: prev.or(Allow { many: true, ..Default::default() }),
                then,
            },
            e if offer_skip && e.is_damaged() && !prev.damaged => Confirm {
                title: t!("손상된 파일이 있어요").into(),
                lines: vec![e.to_string(), t!("손상된 파일만 빼고 나머지를 풀 수 있어요. 뺀 파일은 결과에 알려 드려요").into()],
                yes: t!("손상된 파일만 빼고 풀기").into(),
                grant: prev.or(Allow { damaged: true, ..Default::default() }),
                then,
            },
            _ => return false,
        };
        if let Then::Batch(item) = &c.then {
            let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            c.lines.insert(0, name);
        }
        self.confirm = Some(c);
        true
    }

    pub(super) fn confirm_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(c) = self.confirm.take() else { return };
        let (mut yes, mut no) = (false, false);
        let mut open = true;
        // 쉬운 모드의 손상 안내는 꾸밈 없이
        let title = t!("확인해 주세요");
        widgets::dialog(ctx, title, 440.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_fit_footer(
                ui,
                |ui| {
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let title = chrome::keep_ja_short_last(ui, c.title.clone(), font.clone());
                    ui.add(egui::Label::new(RichText::new(title).strong()).wrap());
                    for l in &c.lines {
                        let l = chrome::keep_ja_short_last(ui, l.clone(), font.clone());
                        ui.add(egui::Label::new(RichText::new(l).color(p.subtext)).wrap());
                    }
                },
                |ui| {
                    let no_label = if matches!(c.then, Then::EasyRescue(_)) { t!("그대로 두기") } else { t!("그만두기") };
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(&c.yes), &[], Some(no_label));
                    yes = a.main;
                    no = a.cancel;
                },
            )
        });
        if yes {
            self.allow = c.grant;
            match c.then {
                Then::Extract => {
                    self.next_merge = self.last_merge.clone();
                    let dest = self.last_dest.clone().flatten();
                    let sel = self.last_sel.clone();
                    self.extract_here_sel(ctx, dest, sel);
                }
                Then::Batch(item) => {
                    if let Some(b) = &mut self.batch {
                        b.queue.push_front(item);
                    }
                    self.batch_next(ctx);
                }
                Then::Retry => self.retry_last(ctx),
                Then::EasyRescue(item) => {
                    let is_zip = matches!(hamsooni_zip::open::detect_kind(&item.path), Ok(hamsooni_zip::model::ArchiveKind::Zip));
                    if is_zip {
                        // 기존 ZIP 고치기: 원본 옆에 '(고침).zip' 을 새로 만듦 (풀기 묶음이 끝난 뒤 시작)
                        self.allow = Default::default();
                        let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if let Some(b) = &mut self.batch {
                            b.failed.push((name, t!("원본은 그대로 두고 살려 보기를 시작해요").into()));
                        }
                        self.easy.rescue_after = Some(item.path);
                    } else if let Some(b) = &mut self.batch {
                        b.queue.push_front(item);
                    }
                    self.batch_next(ctx);
                }
            }
        } else if !open || no {
            match c.then {
                Then::EasyRescue(item) => {
                    let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if let Some(b) = &mut self.batch {
                        b.failed.push((name, t!("원본은 그대로 뒀어요").into()));
                    }
                    self.batch_next(ctx);
                }
                Then::Batch(item) => {
                    let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if let Some(b) = &mut self.batch {
                        b.failed.push((name, t!("풀지 않았어요 (사용자가 그만둠)").into()));
                    }
                    self.batch_next(ctx);
                }
                _ => self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: t!("풀지 않았어요 (아무 파일도 남기지 않았어요)").into(), lines: vec![], reveal: None }),
            }
        } else {
            self.confirm = Some(c);
        }
    }

    // ------------------------------------------------------------ 고친 임시 파일

    fn changed_previews(&self) -> Vec<Watched> {
        self.preview_runs.iter().flat_map(|r| r.changed()).collect()
    }

    /// 임시 파일을 지우게 될 일(다른 압축 파일 열기·창 닫기) 전에: 고친 파일이 있으면 묻고 true (그 일은 답을 받은 뒤 이어서)
    pub(super) fn edit_guard(&mut self, then: AfterEdit) -> bool {
        if self.edit_flow.is_some() {
            return matches!(then, AfterEdit::Close); // 다시 넣는 중에는 닫지 않음
        }
        if self.edit_ask.is_some() {
            return !self.close_ok || !matches!(then, AfterEdit::Close);
        }
        let files = self.changed_previews();
        if files.is_empty() {
            return false;
        }
        self.edit_ask = Some(EditAsk { files, then });
        true
    }

    pub(super) fn edit_flow_active(&self) -> bool {
        self.edit_flow.is_some()
    }

    /// 다시 넣을 수 없으면 그 이유
    fn reinsert_block(&self, files: &[Watched]) -> Option<String> {
        let Some(l) = &self.listing else { return Some(t!("먼저 압축 파일을 열어 주세요").into()) };
        if let Err(r) = hamsooni_zip::modify::can_modify(l) {
            return Some(r);
        }
        let cur = std::path::absolute(&l.path).unwrap_or_else(|_| l.path.clone());
        for w in files {
            let disk = w.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let inner = w.entry.rsplit('/').next().unwrap_or(&w.entry);
            if w.archive != cur || disk != inner {
                return Some(t!("이 파일은 압축에 다시 넣을 수 없어요. '따로 저장'을 써 주세요").into());
            }
        }
        None
    }

    fn accept_edit(&self, w: &Watched) {
        for r in &self.preview_runs {
            if w.file.starts_with(r.path()) {
                r.accept(w);
            }
        }
    }

    fn after_edit(&mut self, ctx: &egui::Context, then: AfterEdit) {
        match then {
            AfterEdit::Open(p, pw) => self.open_path_with(ctx, p, pw),
            AfterEdit::Close => {
                self.close_ok = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// 다시 넣기: 다음 파일 (작업이 끝나고 다시 열린 뒤 불림)
    pub(super) fn edit_step(&mut self, ctx: &egui::Context) {
        if self.job.is_some() {
            return;
        }
        let Some(flow) = &mut self.edit_flow else { return };
        if flow.current.is_some() {
            return;
        }
        match flow.queue.pop_front() {
            Some(w) => {
                let prefix = w.entry.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default();
                let file = w.file.clone();
                flow.current = Some(w);
                self.modify_plain = true;
                self.start_add(ctx, vec![file], prefix);
            }
            None => {
                let Some(flow) = self.edit_flow.take() else { return };
                self.after_edit(ctx, flow.then);
            }
        }
    }

    /// 고치기 작업 결과 (다시 넣기 중이면 true 를 돌려 일반 처리 뒤 다음 단계로)
    pub(super) fn edit_on_modified(&mut self, ok: bool) {
        let Some(flow) = &mut self.edit_flow else { return };
        let cur = flow.current.take();
        if ok {
            if let Some(w) = cur {
                self.accept_edit(&w);
            }
        } else {
            // 실패: 고친 파일은 그대로 두고 하려던 일도 멈춤 (다시 물어볼 수 있게)
            self.edit_flow = None;
        }
    }

    pub(super) fn edit_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(ask) = self.edit_ask.take() else { return };
        let block = self.reinsert_block(&ask.files);
        let (mut reinsert, mut save, mut discard, mut cancel) = (false, false, false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("✏ 고친 파일이 있어요"), 460.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_body(ui, |ui| {
                ui.add(egui::Label::new(t!("압축 파일에서 꺼내 연 파일을 바꿨어요. 어떻게 할까요?")).wrap());
                for w in ask.files.iter().take(5) {
                    ui.add(egui::Label::new(RichText::new(format!("  · {}", w.entry)).color(p.subtext)).truncate());
                }
                if ask.files.len() > 5 {
                    ui.label(RichText::new(t!("… 외 {a0}개", a0 = ask.files.len() - 5)).color(p.subtext));
                }
                let a = widgets::dialog_actions_with(
                    ui,
                    widgets::MainBtn::PrimaryIf(t!("압축에 다시 넣기"), block.is_none() && self.job.is_none()),
                    &[(t!("따로 저장"), true)],
                    Some(t!("취소")),
                    widgets::DialogActionOpts {
                        main_disabled_hover: block.as_deref(),
                        focus_cancel: true,
                        danger_extra: Some((t!("버리기"), true)),
                        danger_lock_id: Some("discard-edit"),
                        ..Default::default()
                    },
                );
                reinsert = a.main;
                save = a.extra == Some(0);
                discard = a.danger_extra;
                cancel = a.cancel;
                if let Some(b) = &block {
                    ui.add(egui::Label::new(RichText::new(b).color(p.subtext)).wrap());
                }
            })
        });
        if reinsert {
            self.edit_flow = Some(EditFlow { queue: ask.files.into_iter().collect(), current: None, then: ask.then });
            self.edit_step(ctx);
        } else if save {
            if self.save_edits(&ask.files) {
                self.after_edit(ctx, ask.then);
            } else {
                self.edit_ask = Some(ask); // 저장 창을 닫았으면 다시 물음
            }
        } else if discard {
            for r in &self.preview_runs {
                if ask.files.iter().any(|w| w.file.starts_with(r.path())) {
                    r.forget_edits();
                }
            }
            self.after_edit(ctx, ask.then);
        } else if open && !cancel {
            self.edit_ask = Some(ask);
        }
    }

    /// 따로 저장: 하나면 저장 창, 여럿이면 폴더 고르기. 이미 있는 파일은 덮지 않고 '이름 (2)'. 다 저장하면 true
    fn save_edits(&mut self, files: &[Watched]) -> bool {
        let dir0 = files.first().and_then(|w| w.archive.parent().map(Path::to_path_buf));
        let mut done: Vec<PathBuf> = Vec::new();
        if files.len() == 1 {
            let w = &files[0];
            let name = w.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut dlg = super::nativedlg::FileDialog::new().set_title(t!("고친 파일 저장")).set_file_name(&name);
            if let Some(d) = &dir0 {
                dlg = dlg.set_directory(d);
            }
            let Some(out) = dlg.save_file() else { return false };
            // 저장 창이 덮어쓰기를 물어봤으므로 그 이름에 그대로 (원본 임시 파일은 그대로 둔 채 복사)
            if let Err(e) = hamsooni_zip::safemove::copy_settled(&w.file, &out) {
                self.error(t!("저장하지 못했어요 (고친 파일은 그대로 있어요)"), e.to_string());
                return false;
            }
            done.push(out);
        } else {
            let mut dlg = super::nativedlg::FileDialog::new().set_title(t!("고친 파일 저장 위치"));
            if let Some(d) = &dir0 {
                dlg = dlg.set_directory(d);
            }
            let Some(dir) = dlg.pick_folder() else { return false };
            for w in files {
                let name = w.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let out = hamsooni_zip::extract::unique_path(&dir, &name, false);
                if let Err(e) = hamsooni_zip::safemove::copy_settled(&w.file, &out) {
                    self.error(t!("저장하지 못했어요 (고친 파일은 그대로 있어요)"), e.to_string());
                    return false;
                }
                done.push(out);
            }
        }
        for w in files {
            self.accept_edit(w);
        }
        // 이어서 다른 압축 파일을 열면 그 뒤에 보여 줌
        self.after_open = Some(Notice { details: None, kind: NoticeKind::Ok, title: t!("고친 파일을 따로 저장했어요").into(), lines: done.iter().map(|p| p.display().to_string()).collect(), reveal: done.first().cloned() });
        true
    }

    /// 강제 종료 뒤 다음 시작(또는 정리 중)에 지우지 않고 옮겨 둔 고친 파일이 있으면 알림
    pub(super) fn rescued_notice(&mut self) {
        if self.job.is_some() {
            return;
        }
        let r = hamsooni_zip::tempdir::take_rescued();
        if !r.is_empty() {
            self.show_rescued(r);
        }
    }

    pub(super) fn show_rescued(&mut self, r: Vec<PathBuf>) {
        let dir = r[0].parent().map(|d| d.display().to_string()).unwrap_or_default();
        self.set_notice(Notice {
            details: None,
            kind: NoticeKind::Ok,
            title: t!("고친 파일 {a0}개를 지우지 않고 옮겨 두었어요", a0 = r.len()),
            lines: vec![
                t!("압축 파일에서 꺼내 고친 파일을 물어보지 못하고 정리하게 돼서, 지우는 대신 여기에 두었어요: {a0}", a0 = dir).to_string(),
                // 문서 폴더는 OneDrive 로 올라갈 수 있음 (암호 압축본에서 꺼낸 파일이 암호 없이 올라갈 수 있음)
                t!("이 폴더는 OneDrive 와 동기화될 수 있어요. 암호 걸린 압축 파일에서 꺼낸 파일이면 확인한 뒤 지워 주세요.").to_string(),
            ],
            reveal: r.first().cloned(),
        });
    }
}
