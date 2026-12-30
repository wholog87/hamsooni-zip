//! 옛 압축 파일에 목차 넣기: 고르는 창·진행·끝 안내. 일은 `hamsooni_zip::indexold` 가 한다.
//! 고른 파일에만 넣는다 (찾기에서 여러 개를 열면 처음엔 아무것도 고르지 않음). 원본은 그대로, 같은 폴더에 새 ZIP.
use super::*;
use hamsooni_zip::indexold::{self as io, ItemResult, OldKind, Outcome, Probe};

pub(super) struct OldItem {
    pub(super) path: PathBuf,
    pub(super) kind: OldKind,
    /// 살펴본 결과 (None = 아직 살펴보는 중)
    pub(super) probe: Option<Result<Probe, String>>,
    pub(super) on: bool,
    /// 살펴보기 전·작은 파일 전환 전에도 유지되는 선택 의도
    pub(super) want_on: bool,
}

pub(super) struct IndexOld {
    pub(super) items: Vec<OldItem>,
    pub(super) pw: PwField,
    /// 암호 파일의 목차: Some(true)=공개 Some(false)=비공개 None=아직 안 고름
    pub(super) public: Option<bool>,
    pub(super) memo: String,
    pub(super) small_too: bool,
    pub(super) more_open: bool,
    rx: Option<Receiver<(usize, Result<Probe, String>)>>,
    ctl: Control,
    /// 빈 공간 검사 결과 (고른 것이 바뀔 때만 다시 잼)
    space: Option<(Vec<bool>, bool, Result<(), (u64, u64)>)>,
}

impl Drop for IndexOld {
    fn drop(&mut self) {
        // 창을 닫으면 살펴보기도 멈춤
        self.ctl.cancel();
    }
}

impl IndexOld {
    /// 살펴보기를 일꾼 하나로 차례로 (목록만 읽음). 다 보면 일꾼은 끝난다.
    pub(super) fn new(items: Vec<OldItem>) -> Self {
        let ctl = Control::new();
        let (tx, rx) = channel();
        let paths: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
        let c2 = ctl.clone();
        let spawned = std::thread::Builder::new().name("hamsooni-indexold-probe".into()).spawn(move || {
            platform::lower_current_thread_priority();
            for (i, p) in paths.iter().enumerate() {
                if c2.is_cancelled() {
                    return;
                }
                let r = io::probe(p).map_err(|e| e.to_string());
                if tx.send((i, r)).is_err() {
                    return;
                }
            }
        });
        let mut st = Self::with_probes(items);
        if let Err(e) = spawned {
            let msg = t!("살펴보지 못했어요: {a0}", a0 = e);
            for it in st.items.iter_mut() {
                it.probe = Some(Err(msg.clone()));
            }
        } else {
            st.rx = Some(rx);
            st.ctl = ctl;
        }
        st
    }

    /// 이미 살펴본 값으로 (화면 시험)
    pub(super) fn with_probes(items: Vec<OldItem>) -> Self {
        IndexOld { items, pw: PwField::default(), public: None, memo: String::new(), small_too: false, more_open: false, rx: None, ctl: Control::new(), space: None }
    }

    /// 화면 시험: 빈 공간이 모자란 모습
    pub(super) fn fake_space(&mut self, need: u64, free: u64) {
        let key = self.items.iter().map(|i| i.on).collect();
        self.space = Some((key, self.small_too, Err((need, free))));
    }

    fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut got = false;
        loop {
            match rx.try_recv() {
                Ok((i, r)) => {
                    if let Some(it) = self.items.get_mut(i) {
                        it.probe = Some(r);
                        got = true;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.rx = None;
                    // 다 못 보고 끝났으면 (취소 등) 남은 것은 못 본 것으로
                    for it in self.items.iter_mut().filter(|i| i.probe.is_none()) {
                        it.probe = Some(Err(t!("살펴보지 못했어요").into()));
                    }
                    break;
                }
            }
        }
        got
    }

    fn probing(&self) -> bool {
        self.items.iter().any(|i| i.probe.is_none())
    }
}

/// 이 파일에 넣을 수 있는지, 못 넣으면 그 까닭
fn usable(it: &OldItem, small_too: bool) -> std::result::Result<&Probe, String> {
    match &it.probe {
        None => Err(t!("살펴보는 중…").into()),
        Some(Err(e)) => Err(e.clone()),
        Some(Ok(p)) if p.cloud => Err(t!("클라우드에만 있어서 건너뛰어요 (내려받지 않아요)").into()),
        Some(Ok(p)) if p.indexed => Err(t!("이미 목차가 있어요").into()),
        Some(Ok(p)) if p.too_small() && !small_too => Err(t!("16 KB보다 작아서 목차를 넣지 않아요").into()),
        Some(Ok(p)) => Ok(p),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

impl App {
    /// 열어 둔 압축 파일 하나에 (도구 메뉴). 지금 연 파일이 골라져 있음.
    pub(super) fn open_indexold_from_listing(&mut self) {
        let Some(l) = self.listing.clone() else { return };
        let Some(kind) = OldKind::of(&l.path) else {
            self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: t!("목차를 넣을 수 없는 형식이에요").into(), lines: vec![t!("목차 넣기는 ZIP·7Z·RAR 파일에만 쓸 수 있어요").into()], reveal: None });
            return;
        };
        self.indexold = Some(IndexOld::new(vec![OldItem { path: l.path.clone(), kind, probe: None, on: true, want_on: true }]));
    }

    /// 찾기 화면에서 (목차 없이 읽은 압축 파일들). `pre_on`: 한 줄 메뉴에서 누른 그 한 줄만 골라 둠
    pub(super) fn open_indexold_from_rows(&mut self, rows: &[hamsooni_zip::tidy::Row], which: &[usize], pre_on: bool) {
        let items: Vec<OldItem> = which
            .iter()
            .filter_map(|i| rows.get(*i))
            .filter_map(|r| Some(OldItem { path: r.path.clone(), kind: OldKind::of(&r.path)?, probe: None, on: pre_on, want_on: pre_on }))
            .collect();
        // 하나뿐이면 고르는 칸이 없으므로 그 파일이 골라진 채로 (넣기는 사용자가 「목차 넣기」를 눌러야 시작)
        let mut items = items;
        if items.len() == 1 {
            items[0].on = true;
            items[0].want_on = true;
        }
        if !items.is_empty() {
            self.indexold = Some(IndexOld::new(items));
        }
    }

    pub(super) fn indexold_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut st) = self.indexold.take() else { return };
        if st.poll() || st.probing() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let expert = self.settings.mode == hamsooni_zip::settings::UiMode::Expert;
        let busy = self.job.is_some();
        let tmp_path = self.tmp.path().to_path_buf();
        let mut open = true;
        let mut go = false;
        let mut no = false;
        let ok = std::cell::Cell::new(false);
        let many = st.items.len() > 1;
        widgets::dialog(ctx, t!("목차 넣기"), 540.0).open(&mut open).show(ctx, |ui| widgets::dialog_scroll_footer(ui, |ui| {
            ui.add(egui::Label::new(t!("목차가 없는 옛 압축 파일에 목차를 넣어요. 목차가 든 새 ZIP을 만들어요.")).wrap());
            ui.add(egui::Label::new(RichText::new(t!("원본은 그대로 두고, 같은 폴더에 새 파일을 만들어요.")).color(p.subtext)).wrap());
            let small_too = st.small_too;
            if many {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button(t!("모두 고르기")).clicked() {
                        for it in st.items.iter_mut() {
                            it.want_on = true;
                            it.on = usable(it, small_too).is_ok();
                        }
                    }
                    if ui.small_button(t!("모두 빼기")).clicked() {
                        for it in st.items.iter_mut() {
                            it.want_on = false;
                            it.on = false;
                        }
                    }
                });
            }
            widgets::section_break(ui, false);
            for it in st.items.iter_mut() {
                let u = usable(it, small_too).map(|p| p.clone());
                it.on = u.is_ok() && it.want_on;
                ui.horizontal_wrapped(|ui| {
                    if many {
                        let tip = u.as_ref().err().cloned().unwrap_or_default();
                        if ui.add_enabled(u.is_ok(), egui::Checkbox::without_text(&mut it.on)).on_disabled_hover_text(tip).changed() {
                            it.want_on = it.on;
                        }
                    }
                    let name = RichText::new(file_name(&it.path)).strong();
                    ui.add(egui::Label::new(if u.is_ok() { name } else { name.color(p.subtext) }).wrap());
                    let size = it.probe.as_ref().and_then(|r| r.as_ref().ok()).map(|p| p.size).unwrap_or(0);
                    ui.label(RichText::new(format!("{} · {}", it.kind.label(), human_size(size))).small().color(p.subtext));
                    if u.as_ref().is_ok_and(|p| p.locked) {
                        ui.label(RichText::new(t!("암호 있음")).small().color(p.subtext));
                    }
                });
                let line = match &u {
                    Ok(_) => t!("새 파일: {a0}", a0 = file_name(&io::out_path(&it.path))),
                    Err(why) => why.clone(),
                };
                ui.add(egui::Label::new(RichText::new(line).small().color(p.subtext)).wrap());
            }
            let sel: Vec<(&OldItem, Probe)> = st.items.iter().filter(|i| i.on).filter_map(|i| usable(i, small_too).ok().map(|p| (i, p.clone()))).collect();
            if many {
                ui.add_space(2.0);
                ui.label(RichText::new(t!("고른 파일 {a0}개", a0 = sel.len())).small().color(p.subtext));
            }
            widgets::section_break(ui, false);
            if st.probing() {
                ui.label(RichText::new(t!("살펴보는 중…")).color(p.subtext));
            }
            // 시간·크기·공간 (종류로 가늠한 값이라 달라질 수 있음)
            if sel.iter().any(|(i, _)| i.kind != OldKind::Zip) {
                ui.add(egui::Label::new(t!("7Z·RAR 파일은 풀어서 ZIP으로 다시 만들어요. 시간이 더 걸리고, 새 ZIP의 크기는 원본과 달라질 수 있어요.")).wrap());
            }
            let mut no_space = false;
            if !sel.is_empty() {
                let low: u64 = sel.iter().map(|(_, p)| p.est_low).sum();
                let high: u64 = sel.iter().map(|(_, p)| p.est_high).sum();
                let secs: u64 = sel.iter().map(|(_, p)| p.secs).sum();
                let need = high + sel.iter().map(|(_, p)| p.unpacked).max().unwrap_or(0);
                ui.add(egui::Label::new(RichText::new(t!("예상 크기: 새 파일 {a0}", a0 = hamsooni_zip::sizeguess::range_text(low, high))).color(p.subtext)).wrap());
                ui.add(egui::Label::new(RichText::new(t!("예상 시간: {a0} (PC 상태에 따라 달라져요)", a0 = hamsooni_zip::sizeguess::secs_text(secs))).color(p.subtext)).wrap());
                ui.add(egui::Label::new(RichText::new(t!("필요한 빈 공간: {a0}쯤 (임시 파일 포함)", a0 = human_size(need))).color(p.subtext)).wrap());
                // 시작 전에 막음: 고른 것이 바뀔 때만 다시 잰다
                let key: Vec<bool> = st.items.iter().map(|i| i.on).collect();
                if st.space.as_ref().is_none_or(|(k, s, _)| *k != key || *s != small_too) {
                    let list: Vec<(&Path, &Probe)> = sel.iter().map(|(i, p)| (i.path.as_path(), p)).collect();
                    let r = match io::check_space_all(&list, &tmp_path) {
                        Err(Error::NoSpace { need, free }) => Err((need, free)),
                        _ => Ok(()),
                    };
                    st.space = Some((key, small_too, r));
                }
                if let Some((_, _, Err((need, free)))) = &st.space {
                    no_space = true;
                    ui.add(egui::Label::new(RichText::new(t!("빈 공간이 모자라요. 필요한 공간 {a0}, 남은 공간 {a1}", a0 = human_size(*need), a1 = human_size(*free))).color(p.danger)).wrap());
                }
            }
            // 암호 파일: 암호가 있어야 목차를 만들 수 있음 (공개·비공개는 일반 모드에도 고름)
            let locked = sel.iter().any(|(_, p)| p.locked);
            let mut access_missing = false;
            let mut pw_empty = false;
            drop(sel);
            if locked {
                widgets::section_break(ui, false);
                ui.add(egui::Label::new(t!("암호가 있는 파일이 있어요. 암호를 넣어야 목차를 만들 수 있어요.")).wrap());
                widgets::pw_field(ui, &mut st.pw.0, t!("암호"), ui.available_width().min(250.0));
                pw_empty = st.pw.0.is_empty();
                if many {
                    ui.add(egui::Label::new(RichText::new(t!("같은 암호를 암호가 있는 모든 파일에 써요. 맞지 않는 파일은 건너뛰고 알려 드려요.")).small().color(p.subtext)).wrap());
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.selectable_label(st.public == Some(true), t!("목차 공개")).clicked() {
                        st.public = Some(true);
                    }
                    if ui.selectable_label(st.public == Some(false), t!("목차 비공개")).clicked() {
                        st.public = Some(false);
                    }
                });
                match st.public {
                    None => {
                        access_missing = true;
                        ui.label(RichText::new(t!("목차 공개 또는 목차 비공개를 고르세요")).color(p.danger));
                    }
                    Some(true) => {
                        ui.add(egui::Label::new(RichText::new(t!("목차 공개를 고르면, 암호를 모르더라도 목차와 메모가 보여요.")).color(p.subtext)).wrap());
                        ui.add(egui::Label::new(RichText::new(t!("이때 목차에는 SHA-256을 넣지 않아요.")).color(p.subtext)).wrap());
                    }
                    Some(false) => {
                        ui.add(egui::Label::new(RichText::new(t!("목차 비공개로 만들면, 파일 하나만 꺼낼 때도 시간이 더 걸릴 수 있어요.")).color(p.subtext)).wrap());
                    }
                }
            }
            if expert {
                widgets::section_break(ui, false);
                egui::CollapsingHeader::new(t!("자세히")).default_open(st.more_open).show(ui, |ui| {
                    ui.label(t!("메모"));
                    let te = egui::TextEdit::multiline(&mut st.memo).desired_rows(3).desired_width(ui.available_width().min(400.0));
                    if ui.add(te).changed() {
                        let max = hamsooni_zip::compress::AI_MEMO_MAX;
                        if st.memo.chars().count() > max {
                            st.memo = st.memo.chars().take(max).collect();
                        }
                    }
                    let n = st.memo.chars().count();
                    ui.label(RichText::new(hamsooni_zip::model::memo_char_count(n, hamsooni_zip::compress::AI_MEMO_MAX)).small().color(p.subtext));
                    widgets::on_off_row(ui, &mut st.small_too, t!("작은 압축 파일에도 목차 넣기")).on_hover_text(t!("기본으로 아주 작은 압축 파일은 일반 ZIP으로 만들어요. 켜면 작은 파일에도 목차를 넣어요."));
                });
            }
            let any = st.items.iter().any(|i| i.on);
            ok.set(any && !busy && !no_space && !(locked && (pw_empty || access_missing)));
        }, |ui| {
            let a = widgets::dialog_actions(ui, widgets::MainBtn::PrimaryIf(t!("목차 넣기"), ok.get()), &[], Some(t!("취소")));
            go = a.main && ok.get();
            no = a.cancel;
        }));
        if go {
            self.indexold_start(ctx, &st);
        } else if open && !no {
            self.indexold = Some(st);
        }
    }

    fn indexold_start(&mut self, ctx: &egui::Context, st: &IndexOld) {
        let srcs: Vec<PathBuf> = st.items.iter().filter(|i| i.on).map(|i| i.path.clone()).collect();
        let Some(first) = srcs.first().cloned() else { return };
        let any_locked = st.items.iter().filter(|i| i.on).any(|i| i.probe.as_ref().and_then(|r| r.as_ref().ok()).is_some_and(|p| p.locked));
        let opts = io::Opts {
            password: (any_locked && !st.pw.0.is_empty()).then(|| Secret::new(&st.pw.0)),
            access: if st.public == Some(false) { AiIndexAccess::Hidden } else { AiIndexAccess::Public },
            memo: st.memo.chars().take(hamsooni_zip::compress::AI_MEMO_MAX).collect(),
            small_too: st.small_too,
            threads: self.settings.threads_in_use() as usize,
            limits: Limits { zip_names: self.zip_names, ..Default::default() },
        };
        let label = if srcs.len() > 1 { t!("목차 넣는 중… 파일 {a0}개", a0 = srcs.len()) } else { t!("목차 넣는 중… {a0}", a0 = file_name(&first)) };
        self.job_src = srcs.clone();
        self.next_job_archive = Some(first.clone());
        self.start(ctx, "indexold", &label, first.parent().map(Path::to_path_buf), move |ctl, tmp| Done::IndexedOld(Ok(io::make_all(&srcs, &opts, &ctl, &tmp))));
    }

    /// 끝 안내: 만든 것·건너뛴 것을 파일마다 한 줄
    pub(super) fn on_indexed_old(&mut self, r: Result<Vec<ItemResult>, Error>) {
        let list = match r {
            Ok(v) => v,
            Err(e) => {
                self.error(t!("목차를 넣지 못했어요"), e.to_string());
                return;
            }
        };
        let made: Vec<(&ItemResult, &PathBuf, u64)> = list.iter().filter_map(|r| match &r.outcome { Outcome::Made { out, bytes } => Some((r, out, *bytes)), _ => None }).collect();
        let mut lines: Vec<String> = Vec::new();
        let total = list.len();
        if total == 1 {
            match &list[0].outcome {
                Outcome::Made { out, bytes } => {
                    lines.push(t!("새 파일: {a0} ({a1})", a0 = file_name(out), a1 = human_size(*bytes)));
                    lines.push(t!("원본 파일은 그대로 있어요: {a0}", a0 = file_name(&list[0].src)));
                }
                Outcome::Skipped(s) => lines.push(io::skip_text(s)),
            }
        } else {
            for r in list.iter().take(8) {
                lines.push(match &r.outcome {
                    Outcome::Made { out, .. } => t!("✓ {a0} → {a1}", a0 = file_name(&r.src), a1 = file_name(out)),
                    Outcome::Skipped(s) => t!("건너뜀 {a0}: {a1}", a0 = file_name(&r.src), a1 = io::skip_text(s)),
                });
            }
            if total > 8 {
                lines.push(t!("… 외 {a0}개", a0 = total - 8));
            }
            if !made.is_empty() {
                lines.push(t!("원본 파일은 모두 그대로 있어요").into());
            }
        }
        let cancelled = list.iter().any(|r| matches!(r.outcome, Outcome::Skipped(io::Skip::Cancelled)));
        let (kind, title): (NoticeKind, String) = if made.is_empty() {
            if cancelled { (NoticeKind::Info, t!("취소했어요").into()) } else { (NoticeKind::Error, t!("목차를 넣지 못했어요").into()) }
        } else if made.len() == total {
            (NoticeKind::Ok, t!("목차를 넣었어요").into())
        } else {
            (NoticeKind::Ok, t!("목차를 넣었어요 ({a0}/{a1}개)", a0 = made.len(), a1 = total))
        };
        if !made.is_empty() {
            lines.push(t!("이제 「압축 속 파일 찾기」에서 이 파일의 목차를 바로 읽어요").into());
        }
        let reveal = made.first().map(|(_, out, _)| (*out).clone());
        self.indexold_offer = (!made.is_empty()).then(|| title.clone());
        self.set_notice(Notice { details: None, kind, title, lines, reveal });
    }
}
