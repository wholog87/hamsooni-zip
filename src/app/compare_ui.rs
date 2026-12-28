//! plan2 2: 「다른 압축 파일과 비교」 창. 목록만 읽어 비교하고, [내용까지 확인]은 확인 못 한 항목만 메모리에서 풀어 본다.
//! 결과는 메모리에만 (사용자가 [결과 저장]을 누를 때만 파일로). 암호는 한 번 묻고 저장하지 않음
use super::*;
use hamsooni_zip::compare::{self as cmp, Item, Status};

type Loaded = hamsooni_zip::Result<(ArchiveListing, ArchiveListing, Vec<Item>)>;

pub(super) enum CStage {
    Loading,
    Ready,
    Failed(String),
}

pub(super) struct CompareWin {
    pub left: PathBuf,
    pub right: PathBuf,
    pub stage: CStage,
    rx: Option<Receiver<Loaded>>,
    ctl: Control,
    lists: Option<(Arc<ArchiveListing>, Arc<ArchiveListing>)>,
    pub items: Vec<Item>,
    deep: Option<(Control, Receiver<hamsooni_zip::Result<Vec<Item>>>)>,
    pub need_pw: bool,
    pub wrong_pw: bool,
    pw: PwField,
    pub deep_done: bool,
    pub saved: Option<String>,
    pub frozen: bool,
    /// 목록 읽기 단계 (1 왼쪽, 2 오른쪽, 3 맞춰 보기)와 왼쪽에 걸린 ms, 시간 가늠
    list_stage: Arc<std::sync::atomic::AtomicU64>,
    left_ms: Arc<std::sync::atomic::AtomicU64>,
    eta: super::eta::Eta,
    deep_prog: cmp::DeepProgress,
}

impl CompareWin {
    pub(super) fn new(left: PathBuf, right: PathBuf) -> Self {
        let ctl = Control::new();
        let (tx, rx) = channel();
        let (l, r, c) = (left.clone(), right.clone(), ctl.clone());
        let list_stage = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let left_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (st, lm) = (list_stage.clone(), left_ms.clone());
        let _ = std::thread::Builder::new().name("hz-compare".into()).spawn(move || {
            platform::lower_current_thread_priority();
            let go = || -> Loaded {
                use std::sync::atomic::Ordering::Relaxed;
                let t0 = std::time::Instant::now();
                let a = hamsooni_zip::open::open_archive_ex(&l, None, &Limits::default())?;
                lm.store(t0.elapsed().as_millis().max(1) as u64, Relaxed);
                st.store(2, Relaxed);
                c.check()?;
                let b = hamsooni_zip::open::open_archive_ex(&r, None, &Limits::default())?;
                st.store(3, Relaxed);
                c.check()?;
                let items = cmp::compare(&a.entries, &b.entries)?;
                Ok((a, b, items))
            };
            let _ = tx.send(go());
        });
        CompareWin { left, right, stage: CStage::Loading, rx: Some(rx), ctl, lists: None, items: Vec::new(), deep: None, need_pw: false, wrong_pw: false, pw: PwField::default(), deep_done: false, saved: None, frozen: false, list_stage, left_ms, eta: super::eta::Eta::new(), deep_prog: cmp::DeepProgress::default() }
    }

    /// 화면 시험용
    pub(super) fn fake(items: Vec<Item>, stage: CStage) -> Self {
        CompareWin {
            left: PathBuf::from("D:\\내 자료\\여름 휴가 사진 원본.zip"),
            right: PathBuf::from("D:\\내 자료\\여름 휴가 사진 (받은 것).zip"),
            stage,
            rx: None,
            ctl: Control::new(),
            lists: None,
            items,
            deep: None,
            need_pw: false,
            wrong_pw: false,
            pw: PwField::default(),
            deep_done: false,
            saved: None,
            frozen: true,
            list_stage: Arc::new(std::sync::atomic::AtomicU64::new(2)),
            left_ms: Arc::new(std::sync::atomic::AtomicU64::new(4000)),
            eta: super::eta::Eta::new(),
            deep_prog: cmp::DeepProgress::default(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.rx.is_some() || self.deep.is_some()
    }

    pub(super) fn stop(&mut self) {
        self.ctl.cancel();
        if let Some((c, _)) = &self.deep {
            c.cancel();
        }
    }

    pub(super) fn poll(&mut self) {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Ok((a, b, items))) => {
                    diag::record("compare", &[("left", Field::Num(a.entries.len() as u64)), ("right", Field::Num(b.entries.len() as u64)), ("items", Field::Num(items.len() as u64))]);
                    self.items = items;
                    self.lists = Some((Arc::new(a), Arc::new(b)));
                    self.stage = CStage::Ready;
                    self.rx = None;
                }
                Ok(Err(e)) => {
                    self.stage = CStage::Failed(match e {
                        Error::PasswordRequired | Error::WrongPassword => t!("이름까지 암호가 걸린 압축 파일은 비교할 수 없어요").into(),
                        Error::Cancelled => t!("멈췄어요").into(),
                        e => e.to_string(),
                    });
                    self.rx = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.stage = CStage::Failed(t!("비교하지 못했어요").into());
                    self.rx = None;
                }
            }
        }
        if let Some((_, rx)) = &self.deep {
            match rx.try_recv() {
                Ok(Ok(items)) => {
                    self.items = items;
                    self.deep = None;
                    self.deep_done = true;
                    self.need_pw = false;
                    self.wrong_pw = false;
                    self.pw = PwField::default();
                }
                Ok(Err(Error::PasswordRequired)) => {
                    self.deep = None;
                    self.need_pw = true;
                }
                Ok(Err(Error::WrongPassword)) => {
                    self.deep = None;
                    self.need_pw = true;
                    self.wrong_pw = true;
                    self.pw = PwField::default();
                }
                Ok(Err(Error::Cancelled)) => {
                    self.deep = None;
                    self.saved = Some(t!("멈췄어요").into());
                }
                Ok(Err(e)) => {
                    self.deep = None;
                    self.saved = Some(t!("내용을 확인하지 못했어요: {a0}", a0 = e));
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.deep = None,
            }
        }
    }

    /// 목록 읽기 단계 + 지난 시간 + (오른쪽을 읽는 중이면) 왼쪽에 걸린 시간과 파일 크기로 가늠한 남은 시간
    fn list_progress_line(&mut self) -> String {
        use std::sync::atomic::Ordering::Relaxed;
        let st = self.list_stage.load(Relaxed);
        let what = match st {
            1 => t!("1/2 왼쪽 목록 읽는 중").to_string(),
            2 => t!("2/2 오른쪽 목록 읽는 중").to_string(),
            _ => t!("목록을 맞춰 보는 중").to_string(),
        };
        let el = self.eta.elapsed();
        let mut s = format!("{what} · {}", t!("{a0} 지남", a0 = super::eta::clock(el)));
        if st == 2 {
            let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) as f64;
            let (ls, rs) = (size(&self.left), size(&self.right));
            let left_s = self.left_ms.load(Relaxed) as f64 / 1000.0;
            let rem = (el >= 3.0 && ls > 0.0).then(|| (left_s * rs / ls - (el - left_s)).max(1.0));
            s.push_str(" · ");
            s.push_str(&super::eta::left_text(rem));
        }
        s
    }

    /// [내용까지 확인]: 확인 못 한 항목만 메모리에서 풀어 SHA-256 (암호는 이번 한 번만 씀)
    pub(super) fn start_deep(&mut self, tmp: &TempRoot) {
        let Some((a, b)) = self.lists.clone() else { return };
        let pw = (!self.pw.0.is_empty()).then(|| Secret::new(&self.pw.0));
        self.pw = PwField::default();
        let mut items = self.items.clone();
        let ctl = Control::new();
        let (tx, rx) = channel();
        let (c, tmp) = (ctl.clone(), tmp.clone());
        self.deep_prog = cmp::DeepProgress::default();
        self.eta = super::eta::Eta::new();
        let prog = self.deep_prog.clone();
        let _ = std::thread::Builder::new().name("hz-compare-deep".into()).spawn(move || {
            platform::lower_current_thread_priority();
            let r = cmp::deep_check_with(&mut items, &a, &b, pw.as_ref(), &c, &tmp, Some(&prog)).map(|_| items);
            let _ = tx.send(r);
        });
        self.deep = Some((ctl, rx));
        self.saved = None;
    }

    #[cfg(test)]
    pub(super) fn set_pw_for_test(&mut self, pw: &str) {
        self.pw = PwField(pw.into());
    }

    #[cfg(test)]
    pub(super) fn pw_is_empty(&self) -> bool {
        self.pw.0.is_empty()
    }

    fn count(&self, f: impl Fn(Status) -> bool) -> usize {
        self.items.iter().filter(|i| f(i.status)).count()
    }
}

fn name_of(p: &Path) -> String {
    super::base_name(p)
}

fn size_text(s: &Option<cmp::Side>) -> String {
    s.as_ref().map(|s| if s.size == hamsooni_zip::model::SIZE_UNKNOWN { "?".to_string() } else { human_size(s.size) }).unwrap_or_default()
}

impl App {
    pub(super) fn open_compare(&mut self, left: PathBuf, right: PathBuf) {
        if let Some(c) = &mut self.compare {
            c.stop();
        }
        self.compare = Some(CompareWin::new(left, right));
    }

    pub(super) fn compare_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(w) = self.compare.as_mut() else { return };
        w.poll();
        if w.busy() && !w.frozen {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let mut open = true;
        let mut close = false;
        let mut deep = false;
        let mut save = false;
        let mut stop = false;
        let mut deep_pw = false;
        let can_go = self.job.is_none();
        let mut goto: Option<(bool, String)> = None;
        let (ready, un, busy, deep_on, need_pw) = (matches!(w.stage, CStage::Ready), w.count(|s| s == Status::Unknown), w.busy(), w.deep.is_some(), w.need_pw);
        widgets::dialog(ctx, t!("두 압축 파일 비교"), 860.0).open(&mut open).show(ctx, |ui| {
            let Some(w) = self.compare.as_mut() else { return };
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    // 왼쪽·오른쪽 압축 파일을 한 번씩만 — 이름은 굵게, 들어 있는 폴더는 작고 흐리게 (같은 폴더면 한 번만)
                    let (lf, rf) = (super::folder_part(&w.left), super::folder_part(&w.right));
                    for (label, path, folder) in [(t!("왼쪽: {a0}", a0 = name_of(&w.left)), &w.left, &lf), (t!("오른쪽: {a0}", a0 = name_of(&w.right)), &w.right, &rf)] {
                        ui.horizontal(|ui| {
                            // 탐색기는 따로 고르는 단추로만
                            if widgets::named(super::menubar::icon_button(ui, super::menubar::Icon::Open, t!("탐색기에서 폴더 열기"), true, false, false, false), &format!("{} · {}", t!("탐색기에서 폴더 열기"), name_of(path))).on_hover_text(t!("이 압축 파일이 있는 폴더를 탐색기로 열고 압축 파일을 골라 둬요")).clicked() {
                                platform::reveal_in_file_manager(path);
                            }
                            ui.add(egui::Label::new(RichText::new(label).strong()).truncate()).on_hover_text(path.display().to_string());
                            if !folder.is_empty() && lf != rf {
                                ui.add(egui::Label::new(RichText::new(folder.as_str()).small().color(p.subtext)).truncate());
                            }
                        });
                    }
                    if lf == rf && !lf.is_empty() {
                        ui.add(egui::Label::new(RichText::new(t!("위치: {a0}", a0 = &lf)).small().color(p.subtext)).truncate());
                    }
                    ui.add_space(6.0);
                    use hamsooni_zip::tone::{plain, say, Moment};
                    let (lo, ro, df, un, same) = (w.count(|s| s == Status::LeftOnly), w.count(|s| s == Status::RightOnly), w.count(|s| s == Status::Differs), w.count(|s| s == Status::Unknown), w.count(|s| matches!(s, Status::Same | Status::DateOnly)));
                    match &w.stage {
                        CStage::Loading => {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), Sense::hover());
                                let tm = if w.frozen { 0.4 } else { ui.input(|i| i.time) };
                                wheel::paint(ui.painter(), rect.center(), 18.0, tm, p);
                                ui.vertical(|ui| {
                                    let m = Moment::Comparing;
                                    let speak = plain(&m);
                                    ui.label(RichText::new(say(&m)).size(16.0).strong()).widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &speak));
                                    ui.label(RichText::new(t!("두 압축 파일의 목록을 읽는 중… (풀지 않아요)")).small().color(p.subtext));
                                    ui.label(RichText::new(w.list_progress_line()).small().color(p.subtext));
                                });
                            });
                        }
                        CStage::Failed(msg) => {
                            ui.label(RichText::new(t!("비교하지 못했어요")).strong().color(p.danger));
                            ui.add(egui::Label::new(msg.as_str()).wrap());
                        }
                        CStage::Ready => {
                            let counts = t!("왼쪽에만 {a0} · 오른쪽에만 {a1} · 내용이 달라요 {a2} · 확인 못 함 {a3} · 같아요 {a4}", a0 = lo, a1 = ro, a2 = df, a3 = un, a4 = same);
                            if w.deep.is_some() {
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), Sense::hover());
                                    let tm = if w.frozen { 0.4 } else { ui.input(|i| i.time) };
                                    wheel::paint(ui.painter(), rect.center(), 18.0, tm, p);
                                    ui.vertical(|ui| {
                                        let m = Moment::Comparing;
                                        let speak = plain(&m);
                                        ui.label(RichText::new(say(&m)).size(16.0).strong()).widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &speak));
                                        ui.label(RichText::new(t!("내용을 메모리에서 풀어 보며 비교하는 중… (디스크에 쓰지 않아요)")).small().color(p.subtext));
                                        use std::sync::atomic::Ordering::Relaxed;
                                        let (d, tot) = (w.deep_prog.done.load(Relaxed), w.deep_prog.total.load(Relaxed));
                                        let frac = if tot == 0 { 0.0 } else { (d as f32 / tot as f32).min(1.0) };
                                        ui.add(egui::ProgressBar::new(frac).desired_width(260.0).text(format!("{} / {}", hamsooni_zip::model::human_size(d.min(tot)), hamsooni_zip::model::human_size(tot))));
                                        let line = w.eta.line(d.min(tot), tot);
                                        ui.label(RichText::new(line).small().color(p.subtext));
                                    });
                                });
                            } else if lo + ro + df + un == 0 {
                                let m = Moment::CompareSame;
                                let speak = plain(&m);
                                ui.horizontal(|ui| {
                                    widgets::hamster(ui, 36.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(say(&m)).size(16.0).strong()).widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &speak));
                                        ui.label(RichText::new(&counts).small().color(p.subtext));
                                    });
                                });
                            } else {
                                ui.label(RichText::new(if lo + ro + df > 0 { t!("다른 곳이 있어요") } else { t!("내용까지는 확인하지 못한 파일이 있어요") }).size(16.0).strong());
                                ui.add(egui::Label::new(RichText::new(&counts).small().color(p.subtext)).wrap());
                            }
                            if w.need_pw {
                                ui.add_space(4.0);
                                ui.label(RichText::new(if w.wrong_pw { t!("암호가 맞지 않아요. 다시 넣어 주세요") } else { t!("암호가 걸린 파일이 있어요. 암호를 넣어 주세요 (이번 확인에만 쓰고 저장하지 않아요)") }).color(if w.wrong_pw { p.danger } else { p.text }));
                                ui.horizontal(|ui| {
                                    let r = widgets::pw_field(ui, &mut w.pw.0, t!("암호"), 250.0);
                                    if (crate::widgets::add_enabled(ui, !w.pw.0.is_empty(), egui::Button::new(t!("확인"))).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))) && !w.pw.0.is_empty() {
                                        deep_pw = true;
                                    }
                                });
                            }
                            ui.add_space(6.0);
                            let groups: [(&str, fn(Status) -> bool, bool); 5] = [
                                (t!("왼쪽에만"), |s| s == Status::LeftOnly, true),
                                (t!("오른쪽에만"), |s| s == Status::RightOnly, true),
                                (t!("내용이 달라요"), |s| s == Status::Differs, true),
                                (t!("크기는 같아요 (내용은 확인 못 함)"), |s| s == Status::Unknown, true),
                                (t!("같아요"), |s| matches!(s, Status::Same | Status::DateOnly), false),
                            ];
                            for (gi, (label, f, open)) in groups.into_iter().enumerate() {
                                let idx: Vec<usize> = (0..w.items.len()).filter(|i| f(w.items[*i].status)).collect();
                                if idx.is_empty() {
                                    continue;
                                }
                                egui::CollapsingHeader::new(RichText::new(format!("{label} ({})", idx.len())).strong()).id_salt(("cmp-g", gi)).default_open(open).show(ui, |ui| {
                                    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 12.0;
                                    egui::ScrollArea::vertical().id_salt(("cmp-s", gi)).max_height(220.0).auto_shrink([false, true]).show_rows(ui, row_h, idx.len(), |ui, range| {
                                        for k in range {
                                            let it = &w.items[idx[k]];
                                            if let Some(g) = compare_row(ui, p, it, idx[k], row_h, can_go, &w.left, &w.right) {
                                                goto = Some(g);
                                            }
                                        }
                                    });
                                });
                            }
                            if let Some(m) = &w.saved {
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(RichText::new(m).color(p.subtext)).wrap());
                            }
                        }
                    }
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ready && un > 0 && !need_pw && crate::widgets::add_enabled(ui, !deep_on, egui::Button::new(t!("내용까지 확인 ({a0}개)", a0 = un))).on_hover_text(t!("확인 못 한 파일만 메모리에서 풀어 SHA-256 으로 비교해요. 디스크에는 아무것도 쓰지 않아요")).clicked() {
                            deep = true;
                        }
                        if busy && ui.button(t!("멈추기")).clicked() {
                            stop = true;
                        }
                        if ready && crate::widgets::add_enabled(ui, !deep_on, egui::Button::new(t!("결과 저장…"))).clicked() {
                            save = true;
                        }
                        if ui.button(t!("닫기")).clicked() {
                            close = true;
                        }
                    });
                },
            );
        });
        if stop {
            if let Some(w) = self.compare.as_mut() {
                w.stop();
            }
        }
        // 위치로 가기: 그쪽 압축 파일을 본 창에 열고 그 파일이 있는 폴더로 가서 골라 둠 (비교 창은 닫음)
        if let (Some((right, entry)), true) = (goto, can_go) {
            if let Some(w) = self.compare.as_mut() {
                let arch = if right { w.right.clone() } else { w.left.clone() };
                w.stop();
                self.compare = None;
                diag::record("compare_goto", &[("side", Field::Tag(if right { "right" } else { "left" }))]);
                self.goto_entry(ctx, arch, entry);
                return;
            }
        }
        if deep || deep_pw {
            let tmp = self.tmp.clone();
            if let Some(w) = self.compare.as_mut() {
                w.start_deep(&tmp);
            }
        }
        if save {
            if let Some(w) = self.compare.as_mut() {
                let text = cmp::report_text(&w.items, &name_of(&w.left), &name_of(&w.right));
                if let Some(path) = super::nativedlg::FileDialog::new().set_title(t!("비교 결과 저장")).add_filter("TXT", &["txt"]).set_file_name(format!("{}.txt", t!("비교 결과"))).save_file() {
                    w.saved = Some(match std::fs::write(&path, text) {
                        Ok(()) => t!("저장했어요: {a0}", a0 = path.display()),
                        Err(e) => t!("저장하지 못했어요: {a0}", a0 = e),
                    });
                }
            }
        }
        if !open || close {
            if let Some(w) = self.compare.as_mut() {
                w.stop();
            }
            self.compare = None;
        }
    }

    /// 화면 시험 장면
    pub(super) fn compare_scene(&mut self, s: &str) {
        let side = |p: &str, size: u64, crc: Option<u32>| Some(cmp::Side { path: p.into(), size, modified: None, crc, encrypted: false });
        let mut items = vec![
            Item { left: side("사진/2024 여름/바다에서 찍은 아주 긴 이름의 사진 파일 IMG_20240801_153012.jpg", 4 << 20, Some(1)), right: None, status: Status::LeftOnly },
            Item { left: None, right: side("사진/2024 여름/새로 받은 사진.jpg", 3 << 20, Some(2)), status: Status::RightOnly },
            Item { left: side("문서/여행 계획.docx", 52_000, Some(3)), right: side("문서/여행 계획.docx", 61_000, Some(4)), status: Status::Differs },
            Item { left: side("영상/바다.mp4", 120 << 20, None), right: side("영상/바다.mp4", 120 << 20, Some(5)), status: Status::Unknown },
            Item { left: side("메모.txt", 120, Some(6)), right: side("메모.txt", 120, Some(6)), status: Status::DateOnly },
        ];
        for i in 0..40 {
            let n = format!("사진/2024 여름/IMG_{i:04}.jpg");
            items.push(Item { left: side(&n, 2 << 20, Some(i)), right: side(&n, 2 << 20, Some(i)), status: Status::Same });
        }
        let mut w = match s {
            "comparing" => CompareWin::fake(Vec::new(), CStage::Loading),
            "comparesame" => CompareWin::fake(items.into_iter().filter(|i| i.status == Status::Same).collect(), CStage::Ready),
            "comparefail" => CompareWin::fake(Vec::new(), CStage::Failed(t!("이름까지 암호가 걸린 압축 파일은 비교할 수 없어요").into())),
            _ => CompareWin::fake(items, CStage::Ready),
        };
        if s == "comparing" {
            w.eta = super::eta::Eta::fake(12.0, 1.0);
        }
        if s == "comparedeep" {
            use std::sync::atomic::Ordering::Relaxed;
            w.eta = super::eta::Eta::fake(20.0, (6u64 << 20) as f64);
            w.deep_prog.total.store(600 << 20, Relaxed);
            w.deep_prog.done.store(120 << 20, Relaxed);
            let (tx, rx) = std::sync::mpsc::channel();
            std::mem::forget(tx);
            w.deep = Some((Control::new(), rx));
        }
        if s == "comparepw" {
            w.need_pw = true;
            w.wrong_pw = true;
        }
        if s == "comparesaved" {
            w.saved = Some(t!("저장했어요: {a0}", a0 = "D:\\내 자료\\비교 결과.txt"));
        }
        self.compare = Some(w);
    }
}

/// 비교 결과 한 줄: [종류 아이콘] 파일 이름 · 폴더(작고 흐리게) … 크기 [위치로 가기] 또는 [왼쪽에서 보기][오른쪽에서 보기].
/// 줄을 두 번 누르거나 줄에 Tab 으로 가서 Enter: 한쪽에만 있으면 그쪽으로, 양쪽에 있으면 어느 쪽인지 물어봄.
/// 돌려주는 값: Some((오른쪽인가, 그쪽 압축 파일 속 경로))
fn compare_row(ui: &mut egui::Ui, p: &Palette, it: &Item, key: usize, row_h: f32, can_go: bool, left: &Path, right: &Path) -> Option<(bool, String)> {
    let mut out = None;
    let full = it.path().trim_end_matches('/');
    let (dir, name) = full.rsplit_once('/').unwrap_or(("", full));
    let detail = match it.status {
        Status::LeftOnly => size_text(&it.left),
        Status::RightOnly => size_text(&it.right),
        Status::Differs => t!("왼쪽 {a0} · 오른쪽 {a1}", a0 = size_text(&it.left), a1 = size_text(&it.right)),
        Status::DateOnly => t!("날짜만 달라요").to_string(),
        _ => size_text(&it.left),
    };
    let sides: Vec<(bool, &str)> = [(false, it.left.as_ref()), (true, it.right.as_ref())].into_iter().filter_map(|(r, s)| s.map(|s| (r, s.path.as_str()))).collect();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), Sense::click());
    let resp = widgets::named(resp, full);
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.hover);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
    }
    let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(4.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut row_ui;
    widgets::file_icon(ui, false, &hamsooni_zip::browse::ext_of(name), name);
    // 오른쪽 (단추·크기)부터 자리를 재고, 남는 폭에 이름·폴더
    let go1 = t!("위치로 가기");
    let (gl, gr) = (t!("왼쪽에서 보기"), t!("오른쪽에서 보기"));
    let btn_w = |ui: &egui::Ui, s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), egui::TextStyle::Button.resolve(ui.style()), egui::Color32::WHITE).size().x) + ui.spacing().button_padding.x * 2.0 + ui.spacing().item_spacing.x;
    let mut bw = if sides.len() == 1 { btn_w(ui, go1) } else { btn_w(ui, gl) + btn_w(ui, gr) };
    let dw = ui.fonts_mut(|fo| fo.layout_no_wrap(detail.clone(), egui::TextStyle::Small.resolve(ui.style()), egui::Color32::WHITE).size().x) + 12.0;
    // 좁은 창(또는 긴 번역)이라 두 단추가 다 안 들어가면 「←」「→」로 짧게 (이름은 화면 읽기·풍선 도움말에 그대로)
    let short = sides.len() > 1 && ui.available_width() - dw - bw < 60.0;
    let (gl_s, gr_s) = if short { ("←", "→") } else { (gl, gr) };
    if short {
        bw = btn_w(ui, gl_s) + btn_w(ui, gr_s);
    }
    let avail = (ui.available_width() - dw - bw).max(60.0);
    ui.allocate_ui_with_layout(egui::vec2(avail, row_h - 4.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_width(avail);
        ui.add(egui::Label::new(name).truncate().selectable(false)).on_hover_text(full);
        if !dir.is_empty() {
            ui.add(egui::Label::new(RichText::new(dir).small().color(p.subtext)).truncate().selectable(false));
        }
    });
    ui.label(RichText::new(detail).small().color(if it.status == Status::DateOnly { p.accent } else { p.subtext }));
    let tip = t!("이 압축 파일을 열고 이 파일이 있는 폴더로 가서 골라 둬요");
    if sides.len() == 1 {
        let (r, e) = sides[0];
        if widgets::named(crate::widgets::add_enabled(ui, can_go, egui::Button::new(go1).small()), &format!("{go1}: {name}")).on_hover_text(tip).clicked() {
            out = Some((r, e.to_string()));
        }
    } else {
        for (r, e) in &sides {
            let l = if *r { gr } else { gl };
            let shown = if *r { gr_s } else { gl_s };
            let tip = if short { format!("{l}\n{tip}") } else { tip.to_string() };
            if widgets::named(crate::widgets::add_enabled(ui, can_go, egui::Button::new(shown).small()), &format!("{l}: {name}")).on_hover_text(tip).clicked() {
                out = Some((*r, e.to_string()));
            }
        }
    }
    // 줄 두 번 누르기 / Enter
    let ask_id = egui::Id::new(("cmp-ask", key));
    let enter = resp.clicked() && resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if can_go && (resp.double_clicked() || enter) && out.is_none() {
        if sides.len() == 1 {
            out = Some((sides[0].0, sides[0].1.to_string()));
        } else {
            egui::Popup::open_id(ui.ctx(), ask_id);
        }
    }
    // 오른쪽 클릭 메뉴: 위치로 가기(햄순이 본 창) + 탐색기에서 폴더 열기(따로 고를 때만)
    resp.context_menu(|ui| {
        for (r, e) in &sides {
            let l = if sides.len() == 1 { go1 } else if *r { gr } else { gl };
            if crate::widgets::add_enabled(ui, can_go, egui::Button::new(l)).clicked() {
                out = Some((*r, e.to_string()));
            }
        }
        ui.separator();
        for (r, _) in &sides {
            let arch = if *r { right } else { left };
            if ui.button(format!("{} · {}", t!("탐색기에서 폴더 열기"), name_of(arch))).clicked() {
                platform::reveal_in_file_manager(arch);
            }
        }
    });
    if sides.len() > 1 {
        egui::Popup::from_response(&resp).id(ask_id).open_memory(None::<egui::SetOpenCommand>).kind(egui::PopupKind::Menu).layout(Layout::top_down_justified(Align::Min)).close_behavior(egui::PopupCloseBehavior::CloseOnClick).show(|ui| {
            ui.label(RichText::new(t!("어느 쪽에서 볼까요?")).strong());
            for (r, e) in &sides {
                if ui.button(if *r { gr } else { gl }).clicked() {
                    out = Some((*r, e.to_string()));
                }
            }
        });
    }
    out
}
