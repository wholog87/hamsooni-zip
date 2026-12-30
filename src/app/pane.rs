//! 압축 파일 안 미리 보기 창. 고른 파일 하나가 그림·글·영상이면 오른쪽에 보여 준다.
//! 그림·글은 메모리로만 푼다. 영상은 그 파일만 잠깐 풀어 윈도우 장면을 만들고 바로 지운다. 실행하지 않는다.
use super::*;
use hamsooni_zip::model::Control;
use hamsooni_zip::preview::{self, Kind};
use std::sync::mpsc;
use zeroize::Zeroize;

pub(super) enum PvState {
    Loading,
    Image { tex: egui::TextureHandle, orig: (u32, u32) },
    Text(preview::Text),
    /// 64MB 넘음: '그래도 보기'
    TooBig(u64),
    /// 너무 커서 미리 보지 않음
    Huge(u64),
    NeedPw { wrong: bool },
    /// 문서 자체에 건 암호
    NeedDocPw { wrong: bool },
    Unsupported,
    Folder,
    Many(usize),
    Nothing,
    Failed(String),
    /// 문서 미리 보기가 꺼져 있음 (상세 모드에서 켜야 함)
    DocOff,
    /// 별도 창으로 열 수 있음
    DocReady,
}

enum Done {
    Image(preview::Image),
    Text(preview::Text),
    DocPw { wrong: bool },
    Err(hamsooni_zip::Error),
}

pub(super) struct Pv {
    key: String,
    ctl: Control,
    rx: Option<mpsc::Receiver<(Done, Option<Secret>)>>,
    pub(super) state: PvState,
    big_ok: bool,
    pw: String,
    /// 문서 암호: 한 번 쓰고 바로 지워진다
    doc_pw: Option<Secret>,
    name: String,
    size: Option<u64>,
}

/// 7: 암호 칸은 처음부터 넉넉히 잡아 두어, 칠 때 문자열이 다른 곳으로 옮겨지며 (덮이지 않은) 옛 복사본이 남지 않게
const PW_CAP: usize = 256;

impl Drop for Pv {
    fn drop(&mut self) {
        self.ctl.cancel();
        self.pw.zeroize();
    }
}

impl App {
    /// Space · 도구 막대 단추: 미리 보기 창 켜고 끄기 (설정에 기억)
    pub(super) fn toggle_pane(&mut self) {
        self.settings.preview_pane = !self.settings.preview_pane;
        if !self.settings.preview_pane {
            self.pv = None;
            self.pv_pin = false;
        }
        self.save_settings();
        diag::record("preview_pane", &[("on", Field::Num(self.settings.preview_pane as u64))]);
    }

    fn start_doc_preview(&mut self, ctx: &egui::Context) {
        let Some(l) = self.listing.clone() else { return };
        let Some(pv) = self.pv.as_ref() else { return };
        let Some(entry) = pv.key.split_once('|').map(|(_, e)| e.to_string()) else { return };
        let tune = hamsooni_zip::expert::active(self.settings.mode, self.settings.expert_tune);
        if self.settings.mode != hamsooni_zip::settings::UiMode::Expert || !tune.doc_preview {
            return;
        }
        if self.doc_hosts.len() >= tune.preview_windows as usize {
            self.set_notice(Notice {
                details: None,
                kind: NoticeKind::Info,
                title: t!("미리 보기 창이 최대 {a0}개예요. 하나를 닫아 주세요.", a0 = tune.preview_windows),
                lines: vec![],
                reveal: None,
            });
            return;
        }
        let _cap = if pv.big_ok { preview::HARD_CAP } else { preview::AUTO_CAP };
        let pw = self.session_or_listing_pw();
        let allow = std::mem::take(&mut self.allow);
        self.allow_last = allow;
        self.start(ctx, "doc_preview", t!("임시로 꺼내는 중…"), None, move |ctl, tmp| {
            let run = match tmp.new_run() {
                Ok(r) => r,
                Err(e) => return super::Done::DocPreview(Err(e.into())),
            };
            let dest = run.join("doc");
            if let Err(e) = std::fs::create_dir_all(&dest) {
                return super::Done::DocPreview(Err(e.into()));
            }
            let opts = hamsooni_zip::extract::ExtractOptions { password: pw, mode: hamsooni_zip::extract::Mode::Direct, select: Some(vec![entry.clone()]), limits: allow.limits(), ..Default::default() };
            match hamsooni_zip::extract::extract_listing(&l, &dest, &opts, &ctl, &tmp) {
                Ok(rep) => match rep.placed.into_iter().find(|f| f.is_file()) {
                    Some(f) => super::Done::DocPreview(Ok((f, run))),
                    None => super::Done::DocPreview(Err(hamsooni_zip::Error::Format(t!("파일이 아니라서 열 수 없어요").into()))),
                },
                Err(e) => super::Done::DocPreview(Err(e)),
            }
        });
    }

    pub(super) fn on_doc_previewed(&mut self, res: Result<(PathBuf, TempRun), Error>) {
        match res {
            Ok((file, run)) => match hamsooni_zip::docpreview::spawn_host(&file) {
                Ok(child) => self.doc_hosts.push(DocHost { child, run }),
                Err(e) => {
                    self.preview_runs.push(run);
                    self.error(t!("이 문서를 미리 볼 프로그램이 없어요. 연결 프로그램으로 열어 보세요"), e);
                }
            },
            Err(e @ (hamsooni_zip::Error::PasswordRequired | hamsooni_zip::Error::WrongPassword)) => {
                self.session_pw = None;
                self.ask = Some(PwAsk { what: AskFor::Retry, input: PwField::default(), wrong: matches!(e, hamsooni_zip::Error::WrongPassword) });
            }
            Err(e) => self.error(t!("이 문서를 미리 볼 프로그램이 없어요. 연결 프로그램으로 열어 보세요"), e.to_string()),
        }
    }

    pub(super) fn reap_doc_hosts(&mut self) {
        let mut i = 0;
        while i < self.doc_hosts.len() {
            match self.doc_hosts[i].child.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    let h = self.doc_hosts.remove(i);
                    drop(h.run); // 창을 닫으면 임시 파일을 지움
                    drop(h.child);
                }
                Ok(None) => i += 1,
            }
        }
    }

    /// 지금 보여 줄 대상 (압축 파일 경로|항목 경로) 과 그 상태 시작
    fn pane_sync(&mut self, ctx: &egui::Context) {
        let Some(l) = self.listing.clone() else {
            self.pv = None;
            return;
        };
        if self.pv_pin {
            let mine = format!("{}|", l.path.display());
            if self.pv.as_ref().is_some_and(|p| p.key.starts_with(&mine)) {
                return;
            }
            self.pv_pin = false;
        }
        let target: Result<&EntryInfoRef, PvState> = if self.sel.len() > 1 {
            Err(PvState::Many(self.sel.len()))
        } else if let Some(k) = self.sel.iter().next() {
            match l.entries.iter().find(|e| &e.path == k) {
                Some(e) if e.is_dir() => Err(PvState::Folder),
                Some(e) => Ok(e),
                None => Err(PvState::Folder), // 목록에만 있는 상위 폴더
            }
        } else {
            Err(PvState::Nothing)
        };
        let key = match &target {
            Ok(e) => format!("{}|{}", l.path.display(), e.path),
            Err(PvState::Many(n)) => format!("many|{n}"),
            Err(PvState::Folder) => format!("dir|{:?}", self.sel.iter().next()),
            Err(_) => "none".into(),
        };
        if self.pv.as_ref().is_some_and(|p| p.key == key) {
            return;
        }
        let mut pv = Pv { key, ctl: Control::new(), rx: None, state: PvState::Nothing, big_ok: false, pw: String::with_capacity(PW_CAP), doc_pw: None, name: String::new(), size: None };
        match target {
            Err(s) => pv.state = s,
            Ok(e) => {
                pv.name = e.path.rsplit('/').next().unwrap_or(&e.path).to_string();
                pv.size = e.size_known().then_some(e.size);
                pv.state = PvState::Loading;
                self.pv = Some(pv);
                self.pane_start(ctx, None);
                return;
            }
        }
        self.pv = Some(pv);
    }

    /// 실제로 풀기 시작 (조건을 다시 확인: 종류·크기·암호)
    fn pane_start(&mut self, ctx: &egui::Context, typed: Option<Secret>) {
        let Some(l) = self.listing.clone() else { return };
        let have_pw = typed.clone().or_else(|| self.session_pw.clone()).or_else(|| l.password.clone());
        let Some(pv) = self.pv.as_mut() else { return };
        let Some(entry) = pv.key.split_once('|').map(|(_, e)| e.to_string()) else { return };
        let Some(info) = l.entries.iter().find(|e| e.path == entry) else { return };
        let Some(kind) = preview::kind_of(&entry) else {
            pv.state = if hamsooni_zip::doctext::is_deferred(&entry) {
                PvState::Failed(t!("이 문서 형식의 글 미리 보기는 다음 버전에서 지원할 예정이에요").into())
            } else {
                PvState::Unsupported
            };
            return;
        };
        let tune = hamsooni_zip::expert::active(self.settings.mode, self.settings.expert_tune);
        let (auto_cap, hard_cap) = if kind == Kind::Video {
            (hamsooni_zip::videothumb::confirm_bytes(tune.video_thumb_mb), hamsooni_zip::videothumb::hard_bytes())
        } else if kind == Kind::Document && hamsooni_zip::doctext::is_supported(&entry) {
            let n = hamsooni_zip::doctext::MAX_FILE as u64;
            (n, n)
        } else {
            (preview::AUTO_CAP, preview::HARD_CAP)
        };
        if info.size_known() && info.size > hard_cap {
            pv.state = PvState::Huge(info.size);
            return;
        }
        if info.size_known() && info.size > auto_cap && !pv.big_ok {
            pv.state = PvState::TooBig(info.size);
            return;
        }
        if info.encrypted && have_pw.is_none() {
            pv.state = PvState::NeedPw { wrong: false };
            return;
        }
        if kind == Kind::Document && !hamsooni_zip::doctext::is_supported(&entry) {
            let on = self.settings.mode == hamsooni_zip::settings::UiMode::Expert && tune.doc_preview;
            pv.state = if on { PvState::DocReady } else { PvState::DocOff };
            return;
        }
        let cap = if pv.big_ok { hard_cap } else { auto_cap };
        let wait = std::time::Duration::from_secs(u64::from(hamsooni_zip::videothumb::timeout_s(tune.video_thumb_s)));
        pv.ctl.cancel();
        pv.ctl = Control::new();
        let (tx, rx) = mpsc::channel();
        pv.rx = Some(rx);
        pv.state = PvState::Loading;
        let (ctl, tmp, ctx2) = (pv.ctl.clone(), self.tmp.clone(), ctx.clone());
        let sent_pw = typed.clone();
        let doc_pw = pv.doc_pw.take();
        std::thread::spawn(move || {
            platform::set_current_thread_priority(-1);
            // 그림·문서 해석기가 망가진 파일에서 패닉하면 예전엔 답이 오지 않아 '불러오는 중'에서 영영 멈췄음 → 손상 오류로 알린다
            let d = hamsooni_zip::diag::catch_worker(|| {
                #[cfg(test)]
                if entry.contains("hz-test-panic") {
                    panic!("시험: 미리 보기 패닉");
                }
                match kind {
                    Kind::Video => video_thumb_done(&l, &entry, have_pw, cap, &ctl, &tmp, wait),
                    Kind::Document => match preview::read_entry(&l, &entry, have_pw, cap, &ctl, &tmp) {
                        Err(e) => Done::Err(e),
                        Ok(b) => {
                            let dpw = doc_pw.as_ref().map(Secret::as_string);
                            match hamsooni_zip::doctext::extract_with(&entry, &b, dpw.as_deref().map(String::as_str)) {
                                Ok(t) => Done::Text(t),
                                Err(hamsooni_zip::Error::PasswordRequired) => Done::DocPw { wrong: false },
                                Err(hamsooni_zip::Error::WrongPassword) => Done::DocPw { wrong: true },
                                Err(e) => Done::Err(e),
                            }
                        }
                    },
                    Kind::Text | Kind::Image => match preview::read_entry(&l, &entry, have_pw, cap, &ctl, &tmp) {
                        Err(e) => Done::Err(e),
                        Ok(b) => match kind {
                            Kind::Text => Done::Text(preview::decode_text(&b)),
                            Kind::Image => match preview::decode_image(&b) {
                                Ok(i) => Done::Image(i),
                                Err(e) => Done::Err(e),
                            },
                            Kind::Video | Kind::Document => Done::Err(Error::Format(t!("이 종류는 미리 볼 수 없어요. 그림(jpg·png·gif·bmp·webp)과 글(txt·md·log·csv·json·ini 등)만 보여요. 실행 파일은 열지 않아요").into())),
                        },
                    },
                }
            })
            .unwrap_or_else(|_| Done::Err(Error::Damaged(t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into())));
            if !ctl.is_cancelled() {
                let _ = tx.send((d, sent_pw));
                ctx2.request_repaint();
            }
        });
    }

    fn pane_poll(&mut self, ctx: &egui::Context) {
        let Some(pv) = self.pv.as_mut() else { return };
        let Some(rx) = &pv.rx else { return };
        let Ok((d, typed)) = rx.try_recv() else { return };
        pv.rx = None;
        let mut good_pw = None;
        pv.state = match d {
            Done::Image(i) => {
                let img = egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
                good_pw = typed;
                PvState::Image { tex: ctx.load_texture("hz-preview", img, egui::TextureOptions::LINEAR), orig: i.orig }
            }
            Done::Text(t) => {
                good_pw = typed;
                PvState::Text(t)
            }
            Done::DocPw { wrong } => PvState::NeedDocPw { wrong },
            Done::Err(hamsooni_zip::Error::PasswordRequired) => PvState::NeedPw { wrong: false },
            Done::Err(hamsooni_zip::Error::WrongPassword) => PvState::NeedPw { wrong: true },
            Done::Err(hamsooni_zip::Error::Bomb(_)) if !pv.big_ok => PvState::TooBig(pv.size.unwrap_or(preview::AUTO_CAP + 1)),
            Done::Err(hamsooni_zip::Error::Bomb(_)) => PvState::Huge(pv.size.unwrap_or(preview::HARD_CAP + 1)),
            Done::Err(hamsooni_zip::Error::Cancelled) => PvState::Nothing,
            Done::Err(e) => PvState::Failed(e.to_string()),
        };
        // 미리 보기에서 맞춘 암호는 이번 실행 동안만 기억 (풀기와 같은 규칙, 디스크에 저장하지 않음)
        if let Some(s) = good_pw {
            self.session_pw = Some(s);
        }
    }

    /// 오른쪽 미리 보기 창. CentralPanel 보다 먼저 부른다
    pub(super) fn preview_pane(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let scene = self.pv.as_ref().is_some_and(|p| p.key.starts_with("scene|"));
        if !scene {
            if !self.settings.preview_pane || self.listing.is_none() {
                self.pv = None;
                return;
            }
            self.pane_sync(ctx);
            self.pane_poll(ctx);
        }
        let win_w = ctx.content_rect().width();
        let mut close = false;
        let mut again: Option<Option<Secret>> = None;
        let mut doc_again = false;
        let max_pw = (win_w - 260.0).clamp(180.0, (win_w * 0.55).max(180.0));
        egui::Panel::right("preview-pane")
            .resizable(true)
            .default_size((win_w * 0.3).clamp(180.0, max_pw.min(380.0)))
            .size_range(180.0..=max_pw)
            .frame(egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).inner_margin(Margin::symmetric(10, 10)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t!("미리 보기")).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::named(ui.small_button("×"), t!("미리 보기 닫기")).on_hover_text(t!("미리 보기 닫기 (Space)")).clicked() {
                            close = true;
                        }
                        if self.pv.as_ref().is_some_and(|p| !p.name.is_empty()) {
                            let (label, tip) = if self.pv_pin {
                                (t!("고정 풀기"), t!("고정을 풀면 고른 항목을 따라 미리 보기가 다시 바뀌어요"))
                            } else {
                                (t!("고정"), t!("다른 항목을 골라도 지금 미리 보기를 그대로 둬요"))
                            };
                            if ui.small_button(label).on_hover_text(tip).clicked() {
                                self.pv_pin = !self.pv_pin;
                            }
                        }
                    });
                });
                ui.separator();
                let Some(pv) = self.pv.as_mut() else { return };
                if !pv.name.is_empty() {
                    widgets::filename_label(ui, &pv.name, |s| RichText::new(s).strong(), false);
                    if let Some(s) = pv.size {
                        ui.label(RichText::new(human_size(s)).color(p.subtext).small());
                    }
                    ui.add_space(4.0);
                }
                let note = |ui: &mut egui::Ui, s: &str| {
                    ui.add(egui::Label::new(RichText::new(s).color(p.subtext)).wrap());
                };
                match &pv.state {
                    PvState::Loading => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(t!("메모리에서 푸는 중…")).color(p.subtext));
                        });
                    }
                    PvState::Image { tex, orig } => {
                        let avail = ui.available_size() - egui::vec2(0.0, 22.0);
                        let ts = tex.size_vec2();
                        let k = (avail.x / ts.x).min(avail.y.max(60.0) / ts.y).min(4.0);
                        ui.add(egui::Image::new((tex.id(), ts * k)));
                        ui.label(RichText::new(t!("원래 크기 {a0} × {a1}", a0 = orig.0, a1 = orig.1)).color(p.subtext).small());
                    }
                    PvState::Text(t) => {
                        let doc = preview::kind_of(&pv.name) == Some(Kind::Document);
                        let can_pin = doc
                            && hamsooni_zip::docpreview::is_doc(&pv.name)
                            && self.settings.mode == hamsooni_zip::settings::UiMode::Expert
                            && hamsooni_zip::expert::active(self.settings.mode, self.settings.expert_tune).doc_preview;
                        let max = hamsooni_zip::expert::active(self.settings.mode, self.settings.expert_tune).preview_windows;
                        let hosts = self.doc_hosts.len();
                        if doc {
                            let mut line = t!("글만 보여 줘요. 모양은 달라 보일 수 있어요.").to_string();
                            if t.truncated {
                                line = format!("{line} · {}", t!("앞부분만 보여요"));
                            }
                            ui.label(RichText::new(line).color(p.subtext).small());
                        } else {
                            let mut line = t!("글자 인코딩: {a0}", a0 = t.encoding);
                            if t.truncated {
                                line = format!("{line} · {}", t!("앞부분만 보여요"));
                            }
                            ui.label(RichText::new(line).color(p.subtext).small());
                        }
                        let below = if can_pin { ui.spacing().interact_size.y + ui.spacing().item_spacing.y } else { 0.0 };
                        egui::ScrollArea::both().auto_shrink([false, false]).max_height((ui.available_height() - below).max(40.0)).show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(&t.text).monospace()).wrap_mode(egui::TextWrapMode::Extend));
                        });
                        if can_pin {
                            if hosts >= max as usize {
                                ui.label(RichText::new(t!("미리 보기 창이 최대 {a0}개예요. 하나를 닫아 주세요.", a0 = max)).color(p.danger));
                            } else if ui.button(t!("별도 창으로 미리 보기")).clicked() {
                                self.start_doc_preview(ctx);
                            }
                        }
                    }
                    PvState::TooBig(n) => {
                        let video = preview::kind_of(&pv.name) == Some(Kind::Video);
                        if video {
                            note(ui, &t!("파일이 커서({a0}) 바로 장면을 만들지 않았어요 (기본 500 MB, 최대 4 GB). 그 파일만 잠깐 풀어 윈도우 장면을 만들고 바로 지워요", a0 = human_size(*n)));
                        } else {
                            note(ui, &t!("파일이 커서({a0}) 바로 풀지 않았어요 (64 MB 넘음). 메모리로만 풀어요", a0 = human_size(*n)));
                        }
                        if ui.button(t!("그래도 보기")).clicked() {
                            pv.big_ok = true;
                            again = Some(None);
                        }
                    }
                    PvState::Huge(n) => note(ui, &t!("{a0} — 미리 보기로는 너무 커요. 풀어서 보세요", a0 = human_size(*n))),
                    PvState::NeedPw { wrong } => {
                        let wrong = *wrong;
                        note(ui, t!("암호가 걸린 파일이에요. 암호를 넣으면 메모리에서만 풀어 보여 줘요 (저장하지 않아요)"));
                        if wrong {
                            ui.label(RichText::new(t!("암호가 맞지 않아요")).color(p.danger));
                        }
                        let r = widgets::pw_field(ui, &mut pv.pw, t!("암호"), ui.available_width().min(250.0));
                        let go = ui.button(t!("보기")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                        if go && !pv.pw.is_empty() {
                            again = Some(Some(Secret::new(&pv.pw)));
                            pv.pw.zeroize();
                        }
                    }
                    PvState::NeedDocPw { wrong } => {
                        let wrong = *wrong;
                        ui.horizontal(|ui| {
                            let mark = ui.fonts_mut(|f| f.layout_no_wrap("ⓘ".into(), egui::TextStyle::Small.resolve(ui.style()), egui::Color32::WHITE).size().x) + ui.spacing().item_spacing.x + 4.0;
                            ui.allocate_ui_with_layout(egui::vec2((ui.available_width() - mark).max(32.0), ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.add(egui::Label::new(RichText::new(t!("문서에 암호가 걸려 있어요. 암호를 넣으면 메모리에서만 풀어 글을 보여 줘요 (저장하지 않아요)")).color(p.subtext)).wrap());
                            });
                            widgets::info_mark(ui, t!("문서 파일 자체에 건 암호예요 (압축 파일 암호와 별개).\n넣은 암호는 이 글 보기에만 쓰고 끝나면 메모리에서 지워요.\n저장하거나 기록하지 않고, 풀린 내용도 메모리에서만 다뤄 임시 파일을 만들지 않아요.\n미리 보기를 닫거나 다른 파일을 고르면 다시 물어요"));
                        });
                        if wrong {
                            ui.add(egui::Label::new(RichText::new(t!("문서 암호가 맞지 않아요. 다시 넣어 주세요")).color(p.danger)).wrap());
                        }
                        let r = widgets::pw_field(ui, &mut pv.pw, t!("암호"), ui.available_width().min(250.0));
                        let go = ui.button(t!("보기")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                        if go && !pv.pw.is_empty() {
                            pv.doc_pw = Some(Secret::new(&pv.pw));
                            pv.pw.zeroize();
                            doc_again = true;
                        }
                    }
                    PvState::Unsupported => note(ui, t!("이 종류는 미리 볼 수 없어요. 그림(jpg·png·gif·bmp·webp), 글(txt·md·log·csv·json·ini 등), 영상 장면, 문서 글(docx·xlsx·pptx·hwpx·HWP 5.0)만 보여요. 실행 파일은 열지 않아요")),
                    PvState::Folder => note(ui, t!("폴더예요. 파일을 하나 고르면 보여 줘요")),
                    PvState::Many(n) => note(ui, &t!("{a0}개를 골랐어요. 파일을 하나만 고르면 보여 줘요", a0 = n)),
                    PvState::Nothing => note(ui, t!("파일을 하나 고르면 그림이나 글, 영상 장면, 문서 글을 여기 보여 줘요")),
                    PvState::DocOff => note(ui, t!("문서 미리 보기는 상세 모드에서 기본 꺼져 있어요. 설정에서 켜면 별도 창·별도 프로세스로 보여 줘요.")),
                    PvState::DocReady => {
                        note(ui, t!("이 문서는 이미 깔린 미리 보기 프로그램으로 별도 창에서 보여 줘요. 창을 닫으면 임시 파일을 지우고 미리 보기 창도 함께 끝내요."));
                        let max = hamsooni_zip::expert::active(self.settings.mode, self.settings.expert_tune).preview_windows;
                        if self.doc_hosts.len() >= max as usize {
                            ui.label(RichText::new(t!("미리 보기 창이 최대 {a0}개예요. 하나를 닫아 주세요.", a0 = max)).color(p.danger));
                        } else if ui.button(t!("별도 창으로 미리 보기")).clicked() {
                            self.start_doc_preview(ctx);
                        }
                    }
                    PvState::Failed(e) => note(ui, &t!("미리 볼 수 없어요: {a0}", a0 = e)),
                }
            });
        if let Some(pw) = again {
            self.pane_start(ctx, pw);
        } else if doc_again {
            self.pane_start(ctx, None);
        }
        if close {
            self.toggle_pane();
        }
    }
}

impl App {
    /// 화면 검사용 가짜 상태 (uitest)
    pub(super) fn pv_scene(&mut self, ctx: &egui::Context, s: &str) {
        let name = "아주 긴 이름의 여행 사진과 메모 파일 2026년 11월 정리본.txt".to_string();
        let state = match s {
            "previewtext" => PvState::Text(preview::decode_text("2026-11-16 09:00:01 [정보] 햄순이zip 이 압축 파일을 열었어요 — 아주 긴 로그 줄은 옆으로 굴려서 봐요 C:\\Users\\USER\\Documents\\아주 긴 폴더\\파일.zip\n둘째 줄\n셋째 줄\n".repeat(40).as_bytes())),
            "previewimage" => {
                let img = egui::ColorImage::from_rgba_unmultiplied([320, 200], &(0..320 * 200).flat_map(|i| [(i % 320) as u8, (i / 320) as u8, 180, 255]).collect::<Vec<u8>>());
                PvState::Image { tex: ctx.load_texture("hz-preview", img, egui::TextureOptions::LINEAR), orig: (6000, 4000) }
            }
            "previewpw" => PvState::NeedPw { wrong: true },
            "previewdocpw" => PvState::NeedDocPw { wrong: true },
            "previewbig" => PvState::TooBig(300 << 20),
            _ => PvState::Unsupported,
        };
        self.pv = Some(Pv { key: "scene|".into(), ctl: Control::new(), rx: None, state, big_ok: false, pw: String::with_capacity(PW_CAP), doc_pw: None, name, size: Some(123_456_789) });
    }
}

type EntryInfoRef = hamsooni_zip::model::EntryInfo;

fn video_thumb_done(_l: &hamsooni_zip::open::ArchiveListing, _entry: &str, _pw: Option<Secret>, _cap: u64, _ctl: &Control, _tmp: &hamsooni_zip::tempdir::TempRoot, _wait: std::time::Duration) -> Done {
    #[cfg(not(windows))]
    {
        Done::Err(hamsooni_zip::Error::Format(t!("영상 장면은 윈도우에서만 만들 수 있어요").into()))
    }
    #[cfg(windows)]
    {
        let run = match _tmp.new_run() {
            Ok(r) => r,
            Err(e) => return Done::Err(e.into()),
        };
        let dest = run.join("v");
        if let Err(e) = std::fs::create_dir_all(&dest) {
            return Done::Err(e.into());
        }
        let opts = hamsooni_zip::extract::ExtractOptions { password: _pw, mode: hamsooni_zip::extract::Mode::Direct, select: Some(vec![_entry.to_string()]), limits: hamsooni_zip::limits::Limits { max_entry_bytes: _cap, max_total_bytes: _cap, allow_big: true, allow_ratio: true, allow_many: true, ..Default::default() }, ..Default::default() };
        match hamsooni_zip::extract::extract_listing(_l, &dest, &opts, _ctl, _tmp) {
            Ok(rep) => match rep.placed.into_iter().find(|f| f.is_file()) {
                Some(f) => match hamsooni_zip::videothumb::from_file(&f, _wait) {
                    Ok(i) => Done::Image(i),
                    Err(e) => Done::Err(hamsooni_zip::Error::Format(e)),
                },
                None => Done::Err(hamsooni_zip::Error::Format(t!("파일이 아니라서 열 수 없어요").into())),
            },
            Err(e) => Done::Err(e),
        }
        // run 이 범위를 벗어나며 임시 파일을 지움
    }
}

#[cfg(test)]
impl App {
    /// 시험용: 고른 항목의 미리 보기를 끝까지 돌리고 상태를 글로 돌려줌
    pub(super) fn pane_run_for_test(&mut self, ctx: &egui::Context, doc_pw: Option<&str>) -> String {
        self.pane_sync(ctx);
        if let Some(pw) = doc_pw {
            if let Some(pv) = self.pv.as_mut() {
                pv.doc_pw = Some(Secret::new(pw));
            }
            self.pane_start(ctx, None);
        }
        let t0 = std::time::Instant::now();
        while self.pv.as_ref().is_some_and(|p| p.rx.is_some()) {
            self.pane_poll(ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
            assert!(t0.elapsed() < std::time::Duration::from_secs(60));
        }
        match self.pv.as_ref().map(|p| &p.state) {
            Some(PvState::Text(t)) => format!("text:{}", t.text),
            Some(PvState::NeedDocPw { wrong }) => format!("needdocpw:{wrong}"),
            Some(PvState::Failed(e)) => format!("failed:{e}"),
            _ => "other".into(),
        }
    }

    pub(super) fn pane_doc_pw_is_cleared(&self) -> bool {
        self.pv.as_ref().is_some_and(|p| p.doc_pw.is_none() && p.pw.is_empty())
    }
}
