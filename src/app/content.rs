//! 압축 안 문서 글 내용 검색. 이름 검색과 합쳐 보여 준다.
use super::*;
use std::sync::mpsc;

pub(super) struct ContentJob {
    pub rx: mpsc::Receiver<ContentDone>,
    pub ctl: Control,
    pub query: String,
}

pub(super) struct ContentDone {
    pub query: String,
    pub hits: Vec<String>,
    pub skipped_pw: u32,
    pub skipped_big: u32,
    /// 손상돼서 읽지 못한 문서 (예전엔 말없이 「없음」으로 셈)
    pub skipped_bad: u32,
    pub stopped: bool,
    /// 문서 암호를 넣으면 열 수 있는 문서 (이름만)
    pub locked: Vec<String>,
}

/// 건너뛴 문서 하나에 암호를 넣어 찾는 창의 상태. 암호는 한 번 쓰고 바로 지운다.
pub(super) struct ContentPw {
    pub(super) pick: usize,
    pub(super) pw: String,
    pub(super) msg: Option<(String, bool)>,
    pub(super) rx: Option<mpsc::Receiver<PwResult>>,
}

pub(super) enum PwResult {
    Hit,
    NoHit,
    Wrong,
    Err(String),
}

impl Drop for ContentPw {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.pw);
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct ContentStats {
    stopped: bool,
    skipped_pw: u32,
    skipped_big: u32,
    skipped_bad: u32,
}

const MAX_SCAN: usize = 400;

impl App {
    pub(super) fn cancel_content_search(&mut self) {
        if let Some(j) = self.content_job.take() {
            j.ctl.cancel();
        }
        self.content_hits.clear();
        self.content_status = None;
        self.content_locked.clear();
        self.content_pw = None;
    }

    pub(super) fn sync_content_search(&mut self, ctx: &egui::Context) {
        let q = self.query.trim().to_string();
        if !self.content_search || q.is_empty() || self.listing.is_none() {
            self.cancel_content_search();
            return;
        }
        if self.content_job.as_ref().is_some_and(|j| j.query == q) {
            return;
        }
        self.start_content_search(ctx, q);
    }

    fn start_content_search(&mut self, ctx: &egui::Context, q: String) {
        if let Some(j) = self.content_job.take() {
            j.ctl.cancel();
        }
        self.content_hits.clear();
        self.content_locked.clear();
        self.content_pw = None;
        self.content_status = Some(t!("내용 찾는 중…").into());
        self.rows_dirty = true;
        let Some(l) = self.listing.clone() else { return };
        let pw = self.session_or_listing_pw();
        let tmp = self.tmp.clone();
        let ctl = Control::new();
        let (tx, rx) = mpsc::channel();
        let ctx2 = ctx.clone();
        let q2 = q.clone();
        let ctl2 = ctl.clone();
        std::thread::spawn(move || {
            platform::set_current_thread_priority(-1);
            let mut hits = Vec::new();
            let mut skipped_pw = 0u32;
            let mut skipped_big = 0u32;
            let mut skipped_bad = 0u32;
            let mut scanned = 0usize;
            let mut stopped = false;
            let mut locked = Vec::new();
            let cap = hamsooni_zip::doctext::MAX_FILE as u64;
            for e in &l.entries {
                if ctl2.is_cancelled() {
                    stopped = true;
                    break;
                }
                if e.is_dir() || !hamsooni_zip::doctext::is_supported(&e.path) {
                    continue;
                }
                if e.size_known() && e.size > cap {
                    skipped_big += 1;
                    continue;
                }
                scanned += 1;
                if scanned > MAX_SCAN {
                    stopped = true;
                    break;
                }
                // 문서 하나가 읽기·글 뽑기 중 패닉해도 검색은 계속한다 (그 문서만 건너뜀). 예전엔 스레드가 죽어 '찾는 중…'에서 멈췄음
                let got = hamsooni_zip::diag::catch_worker(|| {
                    #[cfg(test)]
                    if e.path.contains("hz-test-panic") {
                        panic!("시험: 내용 찾기 패닉");
                    }
                    hamsooni_zip::preview::read_entry(&l, &e.path, pw.clone(), cap, &ctl2, &tmp).map(|b| hamsooni_zip::doctext::contains_with(&e.path, &b, &q2, None))
                });
                let Ok(got) = got else {
                    skipped_bad += 1;
                    continue;
                };
                match got {
                    Ok(found) => match found {
                        Ok(true) => hits.push(e.path.clone()),
                        Err(Error::PasswordRequired) => {
                            skipped_pw += 1;
                            locked.push(e.path.clone());
                        }
                        Err(Error::Unsupported(_)) => skipped_pw += 1,
                        Ok(false) => {}
                        Err(_) => skipped_bad += 1,
                    },
                    Err(Error::PasswordRequired) | Err(Error::WrongPassword) => skipped_pw += 1,
                    Err(Error::Cancelled) => {
                        stopped = true;
                        break;
                    }
                    Err(Error::Bomb(_)) => skipped_big += 1,
                    Err(_) => skipped_bad += 1,
                }
            }
            let _ = tx.send(ContentDone { query: q2, hits, skipped_pw, skipped_big, skipped_bad, stopped, locked });
            ctx2.request_repaint();
        });
        self.content_job = Some(ContentJob { rx, ctl, query: q });
    }

    pub(super) fn poll_content_search(&mut self) {
        let Some(job) = &self.content_job else { return };
        let Ok(d) = job.rx.try_recv() else { return };
        self.content_job = None;
        if !self.content_search || d.query != self.query.trim() {
            return;
        }
        self.content_hits = d.hits.into_iter().collect();
        self.rows_dirty = true;
        self.table_gen += 1;
        self.content_locked = d.locked;
        self.content_stats = ContentStats { stopped: d.stopped, skipped_pw: d.skipped_pw, skipped_big: d.skipped_big, skipped_bad: d.skipped_bad };
        self.refresh_content_status();
    }

    fn refresh_content_status(&mut self) {
        let d = self.content_stats;
        let mut parts = Vec::new();
        if d.stopped {
            parts.push(t!("내용 검색을 중간에 멈췄어요").to_string());
        }
        if d.skipped_pw > 0 {
            parts.push(t!("암호가 걸린 문서는 내용 검색에서 건너뛰었어요 ({a0}개)", a0 = d.skipped_pw).to_string());
        }
        if d.skipped_big > 0 {
            parts.push(t!("너무 큰 문서는 내용 검색에서 건너뛰었어요 ({a0}개)", a0 = d.skipped_big).to_string());
        }
        if d.skipped_bad > 0 {
            parts.push(t!("손상돼서 읽지 못한 문서는 내용 검색에서 건너뛰었어요 ({a0}개)", a0 = d.skipped_bad).to_string());
        }
        self.content_status = if parts.is_empty() { None } else { Some(parts.join(" · ")) };
    }

    pub(super) fn open_content_pw(&mut self) {
        if !self.content_locked.is_empty() {
            self.content_pw = Some(ContentPw { pick: 0, pw: String::with_capacity(256), msg: None, rx: None });
        }
    }

    pub(super) fn content_pw_go(&mut self, ctx: &egui::Context) {
        let (arch_pw, tmp, q) = (self.session_or_listing_pw(), self.tmp.clone(), self.query.trim().to_string());
        let (Some(cp), Some(l)) = (self.content_pw.as_mut(), self.listing.clone()) else { return };
        let Some(path) = self.content_locked.get(cp.pick).cloned() else { return };
        let secret = Secret::new(&cp.pw);
        zeroize::Zeroize::zeroize(&mut cp.pw);
        cp.msg = None;
        let (tx, rx) = mpsc::channel();
        cp.rx = Some(rx);
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            platform::set_current_thread_priority(-1);
            let cap = hamsooni_zip::doctext::MAX_FILE as u64;
            // 패닉이면 예전엔 답이 오지 않아 암호 창이 계속 '확인 중'이었음 → 오류로 알린다
            let r = hamsooni_zip::diag::catch_worker(|| match hamsooni_zip::preview::read_entry(&l, &path, arch_pw, cap, &Control::new(), &tmp) {
                Err(e) => PwResult::Err(e.to_string()),
                Ok(b) => {
                    let pw = secret.as_string();
                    match hamsooni_zip::doctext::contains_with(&path, &b, &q, Some(pw.as_str())) {
                        Ok(true) => PwResult::Hit,
                        Ok(false) => PwResult::NoHit,
                        Err(Error::WrongPassword) => PwResult::Wrong,
                        Err(e) => PwResult::Err(e.to_string()),
                    }
                }
            })
            .unwrap_or_else(|_| PwResult::Err(t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into()));
            let _ = tx.send(r);
            ctx2.request_repaint();
        });
    }

    pub(super) fn content_pw_poll(&mut self) {
        let Some(cp) = self.content_pw.as_mut() else { return };
        let Some(Ok(r)) = cp.rx.as_ref().map(|rx| rx.try_recv()) else { return };
        cp.rx = None;
        let Some(path) = self.content_locked.get(cp.pick).cloned() else { return };
        match r {
            PwResult::Wrong => cp.msg = Some((t!("문서 암호가 맞지 않아요. 다시 넣어 주세요").into(), true)),
            PwResult::Err(e) => cp.msg = Some((e, true)),
            PwResult::Hit | PwResult::NoHit => {
                let hit = matches!(r, PwResult::Hit);
                cp.msg = Some(((if hit { t!("이 문서에서 찾았어요") } else { t!("이 문서에는 찾는 말이 없어요") }).into(), false));
                cp.pick = 0;
                self.content_locked.retain(|p| *p != path);
                self.content_stats.skipped_pw = self.content_stats.skipped_pw.saturating_sub(1);
                if hit {
                    self.content_hits.insert(path);
                    self.rows_dirty = true;
                    self.table_gen += 1;
                }
                self.refresh_content_status();
            }
        }
    }

    pub(super) fn content_pw_window(&mut self, ctx: &egui::Context, p: &Palette) {
        self.content_pw_poll();
        let Some(mut cp) = self.content_pw.take() else { return };
        let mut open = true;
        let mut go = false;
        let busy = cp.rx.is_some();
        widgets::dialog(ctx, t!("암호가 걸린 문서에서 찾기"), 440.0).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(t!("내용 검색에서 건너뛴 문서예요. 하나를 고르고 그 문서의 암호를 넣으면 그 문서 안에서만 찾아요")).wrap());
                widgets::info_mark(ui, t!("넣은 암호는 고른 문서 하나에만 쓰고 끝나면 메모리에서 지워요.\n저장하거나 기록하지 않고 임시 파일도 만들지 않아요.\n압축 파일 암호가 걸린 것과 HWP 문서(공개 규격에 푸는 방법이 없어요)는 이 목록에 없어요"));
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                for (i, n) in self.content_locked.iter().enumerate() {
                    if ui.add(egui::Button::selectable(cp.pick == i, n.as_str()).wrap()).clicked() {
                        cp.pick = i;
                    }
                }
            });
            ui.add_space(6.0);
            if let Some((m, bad)) = &cp.msg {
                ui.add(egui::Label::new(RichText::new(m).color(if *bad { p.danger } else { p.subtext })).wrap());
            }
            if !self.content_locked.is_empty() {
                let r = widgets::pw_field(ui, &mut cp.pw, t!("암호"), ui.available_width().min(300.0));
                ui.horizontal_wrapped(|ui| {
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (crate::widgets::add_enabled(ui, !busy && !cp.pw.is_empty(), widgets::primary_button(t!("찾기"))).clicked() || enter) && !busy && !cp.pw.is_empty() {
                        go = true;
                    }
                    if busy {
                        ui.spinner();
                    }
                });
            }
        });
        if !open {
            return;
        }
        self.content_pw = Some(cp);
        if go {
            self.content_pw_go(ctx);
        }
    }
}
