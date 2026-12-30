//! 「압축 파일 정리」 창 — 쌓여 있는 압축 파일을 찾아 무엇이 들었는지 알려 주고, 고른 것만 휴지통으로.
//! 저절로 지우는 것 없음 · 처음부터 체크된 줄 없음 · 휴지통으로만 · 목록은 메모리에만 (창을 닫으면 사라짐)
use super::*;
use hamsooni_zip::tidy::kinds::{Guess, Kind};
use hamsooni_zip::tidy::protect::ProtectSet;
use hamsooni_zip::tidy::{self as td, Check, Event, Judge, NotSent, Note, Row as TRow, ScanStats, Summary};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// 정렬
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum TSort {
    Size,
    Date,
    Name,
    /// 형식별 (같은 형식 안에서는 큰 것부터)
    Format,
}

/// 걸러 보기
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum TFilter {
    All,
    Extracted,
    Dups,
    Photo,
    Video,
    Doc,
    Old,
    Big,
    /// 압축 형식 하나만
    Fmt(td::Fmt),
}

pub(super) struct Root {
    pub path: PathBuf,
    pub label: String,
    pub on: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stage {
    Start,
    Searching,
    Done,
}

/// 지우기 전에 묻는 창
pub(super) enum Ask {
    /// 프로그램 폴더·보호된 파일이 섞였을 때 먼저 (확인 칸은 매번 빈 채로)
    Warn { idxs: Vec<usize>, ack: bool },
    /// 휴지통으로 보낼까요? (B = 이미 푼 것 정리: 보내기 전에 정밀 검사)
    /// `net` = 네트워크 폴더에 있어 휴지통 없이 영구 삭제될 개수, `usb` = 「USB 지우기 막기」를 꺼서 영구 삭제될 휴지통 없는 로컬·이동식 줄 개수,
    /// `net_ok` = 사용자가 직접 켠 「영구히 지워져요」(net+usb 개수 입력, 늘 꺼진 채 시작)
    Confirm { idxs: Vec<usize>, bulk_b: bool, no_bin: usize, bytes: u64, net: usize, usb: usize, net_ok: bool, net_typed: String },
    /// 설정 「NAS·서버 폴더 지우기 막기」가 켜져 있어 아무것도 지우지 않음 (설정 열기·닫기만)
    NetBlocked,
}

enum WorkEv {
    Step,
    Sent(usize),
    /// 내용이 달라 그대로 둠 (다시 판정한 결과와 함께)
    Kept(usize, Judge),
    Failed,
}

struct Work {
    rx: Receiver<WorkEv>,
    ctl: Control,
    total: usize,
    done: usize,
    eta: super::eta::Eta,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Outcome {
    pub sent: usize,
    pub sent_bytes: u64,
    pub kept: usize,
    pub failed: usize,
}

/// 찾기 칸 id (↑↓·Enter 를 찾기 칸에서도 받으려고)
const FIND_TEXT_ID: &str = "tidy-find-text";

/// 표 줄 기하 (줄 겹침·같은 줄 칸 정렬 검사)
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(super) struct TidyRowGeom {
    #[allow(dead_code)]
    pub i: usize,
    pub row: egui::Rect,
    pub check: egui::Rect,
    pub name: egui::Rect,
    pub sum: Option<egui::Rect>,
    pub status: egui::Rect,
    pub size: egui::Rect,
    pub date: egui::Rect,
    pub loc: egui::Rect,
    pub loc_icon: egui::Rect,
    pub loc_text: egui::Rect,
}

#[cfg(test)]
thread_local! {
    pub(super) static LAST_TIDY_ROWS: std::cell::RefCell<Vec<TidyRowGeom>> = const { std::cell::RefCell::new(Vec::new()) };
    /// 표 카드 안쪽(줄이 그려지는 클립). 요약이 카드 아래 모서리에 잘리는지 검사할 때 씀.
    pub(super) static LAST_TIDY_CARD: std::cell::RefCell<egui::Rect> = const { std::cell::RefCell::new(egui::Rect::NOTHING) };
    /// 아래 단추 자리. 표 줄·요약이 단추와 겹치는지 검사할 때 씀.
    pub(super) static LAST_TIDY_FOOTER: std::cell::RefCell<Vec<egui::Rect>> = const { std::cell::RefCell::new(Vec::new()) };
}

const TIDY_MIN_WIN_H: f32 = 410.0;
const TIDY_COMPACT_H: f32 = 450.0;
const TIDY_CARD_TOP: f32 = 6.0;
const TIDY_CARD_BOTTOM: f32 = 12.0;
const TIDY_TABLE_HEAD: f32 = 24.0;

/// `text` 가 원래 글의 `base` 바이트에서 시작할 때, 맞은 곳(`marks`, 원래 글 기준)만 `strong` 으로
pub(super) fn marked_job(text: &str, base: usize, marks: &[(usize, usize)], plain: &egui::TextFormat, strong: &egui::TextFormat) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let end = base + text.len();
    let mut at = 0;
    for &(a, b) in marks {
        let (a, b) = (a.max(base), b.min(end));
        if a >= b {
            continue;
        }
        let (a, b) = (a - base, b - base);
        if a < at || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
            continue;
        }
        job.append(&text[at..a], 0.0, plain.clone());
        job.append(&text[a..b], 0.0, strong.clone());
        at = b;
    }
    job.append(&text[at..], 0.0, plain.clone());
    job
}

/// plan2 1: 압축 파일 속 파일 이름으로 찾기 (메모리에만, 저장하지 않음)
#[derive(Default)]
pub(super) struct Find {
    pub text: String,
    /// 마지막으로 고친 때 (0.4초 뒤 찾기)
    pub edited: Option<Instant>,
    run: Option<(Control, Receiver<td::search::Ev>)>,
    pub hits: Vec<td::search::Hit>,
    /// 압축 파일 줄 번호 → 암호·깨짐 표시
    pub row_notes: HashMap<usize, td::search::SearchNote>,
    pub progress: (usize, usize),
    /// 남은 시간 가늠
    pub eta: super::eta::Eta,
    pub stats: Option<td::search::Stats>,
    /// 지금 보이는 결과의 질문 (비었으면 찾기 화면이 아님)
    pub shown: String,
    /// ↑↓ 로 고른 줄 (결과 목록에서의 번호). Enter 로 그 위치로 감
    pub cur: Option<usize>,
    /// 찾기 칸에서 Enter: 이번 화면에서 고른 결과로 감
    pub go: bool,
}

impl Find {
    pub(super) fn active(&self) -> bool {
        !self.shown.is_empty()
    }
    pub(super) fn busy(&self) -> bool {
        self.run.is_some() || self.edited.is_some()
    }
    fn cancel(&mut self) {
        if let Some((c, _)) = self.run.take() {
            c.cancel();
        }
    }
    pub(super) fn clear(&mut self) {
        self.cancel();
        self.edited = None;
        self.hits.clear();
        self.row_notes.clear();
        self.stats = None;
        self.shown.clear();
        self.progress = (0, 0);
        self.cur = None;
        self.go = false;
    }
}

pub(super) struct TidyWin {
    pub stage: Stage,
    pub roots: Vec<Root>,
    pub add_msg: Option<String>,
    /// 네트워크 폴더 주소 입력 칸
    pub net_text: String,
    /// 설정 「NAS·서버 폴더 지우기 막기」 (기본 켜짐, 앱이 매 화면 맞춰 둠)
    pub net_block: bool,
    /// 설정 「USB 지우기 막기」 (기본 켜짐, 앱이 매 화면 맞춰 둠)
    pub usb_block: bool,
    /// 서버 전체·공유 맨 위·드라이브 맨 위·프로그램 폴더를 찾기 전에 묻는 창
    pub server_warn: bool,
    /// 우클릭 찾기: 폴더 깊이 제한 없이
    pub unlimited_depth: bool,
    pub rows: Vec<TRow>,
    /// 휴지통으로 보낸 줄 (목록에서 숨김)
    pub gone: Vec<bool>,
    pub checked: BTreeSet<usize>,
    rx: Option<Receiver<Event>>,
    ctl: Control,
    pub cur_root: usize,
    pub stats: Option<ScanStats>,
    /// 요약·판정이 끝난 줄 수
    pub summarized: usize,
    /// 찾기·판정 시간 (지난 시간, 남은 시간 가늠)
    pub scan_eta: super::eta::Eta,
    pub sort: TSort,
    pub filter: TFilter,
    pub ask: Option<Ask>,
    work: Option<Work>,
    pub outcome: Option<Outcome>,
    announced: bool,
    protect: Arc<ProtectSet>,
    /// 같은 파일 묶음 번호 → 개수
    pub dup_n: HashMap<u32, usize>,
    /// 화면 시험용: 시간을 멈춘 그림
    pub frozen: bool,
    pub find: Find,
    /// plan2 2: [고른 두 개 비교]
    pub want_compare: Option<(PathBuf, PathBuf)>,
    /// 「목차 넣기…」를 누른 압축 파일들 (줄 번호, 한 줄 메뉴면 그 줄을 골라 둠)
    pub want_index_old: Option<(Vec<usize>, bool)>,
    /// 메뉴에서 「압축 속 파일 찾기」로 열었음: 다 찾으면 찾기 칸에 커서
    pub want_find: bool,
    /// 「멈추기」↔「다시 찾기」로 글자가 바뀐 직후, 두 번 눌러 다시 시작되지 않게 잠시 막음
    search_flip_until: Option<Instant>,
    /// 표 두 줄 자리 때문에 위 줄을 접었을 때, 「고르기」를 아래 줄에 둔다
    pick_in_footer: bool,
}

impl TidyWin {
    pub(super) fn new() -> Self {
        let place = |p: Place| hamsooni_zip::localfs::place_path(p);
        let mut roots = Vec::new();
        for (pl, label) in [(Place::Downloads, t!("다운로드")), (Place::Desktop, t!("바탕화면")), (Place::Documents, t!("문서"))] {
            if let Some(path) = place(pl).filter(|p| p.is_dir()) {
                roots.push(Root { path, label: label.into(), on: true });
            }
        }
        TidyWin {
            stage: Stage::Start,
            roots,
            add_msg: None,
            net_text: String::new(),
            net_block: true,
            usb_block: true,
            server_warn: false,
            unlimited_depth: false,
            rows: Vec::new(),
            gone: Vec::new(),
            checked: BTreeSet::new(),
            rx: None,
            ctl: Control::new(),
            cur_root: 0,
            stats: None,
            summarized: 0,
            scan_eta: super::eta::Eta::new(),
            sort: TSort::Size,
            filter: TFilter::All,
            ask: None,
            work: None,
            outcome: None,
            announced: false,
            protect: Arc::new(ProtectSet::from_system()),
            dup_n: HashMap::new(),
            frozen: false,
            find: Find::default(),
            want_compare: None,
            want_index_old: None,
            want_find: false,
            search_flip_until: None,
            pick_in_footer: false,
        }
    }

    /// 화면 시험용: 찾기 대상 폴더를 바꿈
    pub(super) fn set_roots(&mut self, roots: Vec<(PathBuf, String)>) {
        self.roots = roots.into_iter().map(|(path, label)| Root { path, label, on: true }).collect();
    }

    pub(super) fn running(&self) -> bool {
        self.rx.is_some() || self.work.is_some()
    }

    /// [+ 폴더 더하기]
    pub(super) fn add_root(&mut self, p: PathBuf) {
        self.add_msg = None;
        if td::can_add_root(&p, &self.protect).is_err() {
            self.add_msg = Some(t!("윈도우나 설치된 프로그램이 쓰는 폴더라 찾을 수 없어요").into());
            return;
        }
        if self.roots.iter().any(|r| r.path == p) {
            return;
        }
        let label = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
        self.roots.push(Root { path: p, label, on: true });
    }

    /// [찾기 시작] / [다시 찾기]
    pub(super) fn start(&mut self) {
        let roots: Vec<PathBuf> = self.roots.iter().filter(|r| r.on).map(|r| r.path.clone()).collect();
        if roots.is_empty() {
            return;
        }
        self.rows.clear();
        self.gone.clear();
        self.checked.clear();
        self.dup_n.clear();
        self.stats = None;
        self.summarized = 0;
        self.outcome = None;
        self.announced = false;
        self.cur_root = 0;
        self.stage = Stage::Searching;
        self.arm_search_flip();
        self.scan_eta = super::eta::Eta::new();
        let (tx, rx) = channel();
        let ctl = Control::new();
        self.ctl = ctl.clone();
        self.rx = Some(rx);
        let protect = self.protect.clone();
        let opts = td::ScanOpts { unlimited_depth: self.unlimited_depth, allow_wide: self.unlimited_depth };
        let spawned = std::thread::Builder::new().name("hz-tidy".into()).spawn(move || {
            platform::lower_current_thread_priority();
            let t0 = std::time::Instant::now();
            let mut send = |e: Event| {
                let _ = tx.send(e);
            };
            let r = (|| -> Result<ScanStats, Error> {
                let (rows, stats) = td::find_rows_with(&roots, &protect, &ctl, &mut send, opts)?;
                td::summarize_rows(&rows, &ctl, &mut send)?;
                let g = td::find_dups(&rows, false, &ctl)?;
                if !g.is_empty() {
                    send(Event::Dups(g));
                }
                Ok(stats)
            })();
            let mut stats = r.unwrap_or_default();
            stats.ms = t0.elapsed().as_millis() as u64;
            send(Event::Done(stats));
        });
        if spawned.is_err() {
            self.rx = None;
            self.stage = Stage::Done;
            self.stats = Some(ScanStats::default());
        }
    }

    pub(super) fn stop(&mut self) {
        self.find.cancel();
        self.ctl.cancel();
        if let Some(w) = &self.work {
            w.ctl.cancel();
        }
    }

    fn arm_search_flip(&mut self) {
        self.search_flip_until = Some(Instant::now() + Duration::from_millis(500));
    }

    fn search_flip_blocked(&self) -> bool {
        self.search_flip_until.is_some_and(|t| Instant::now() < t)
    }

    /// plan2 1: 압축 파일 속 이름 찾기 시작 (이전 찾기는 취소). 남아 있는 줄의 목록만 다시 읽음
    pub(super) fn start_find(&mut self) {
        self.find.cancel();
        self.find.hits.clear();
        self.find.row_notes.clear();
        self.find.cur = None;
        self.find.stats = None;
        self.find.shown = self.find.text.trim().to_string();
        let Some(q) = td::search::Query::parse(&self.find.text) else {
            self.find.shown.clear();
            return;
        };
        let mut name_hits = Vec::new();
        let targets: Vec<td::search::Target> = self.live().map(|(i, r)| {
            name_hits.extend(td::search::name_folder_hits(&r.path, &r.root, i, &q));
            td::search::Target { row: i, path: r.path.clone(), cloud: r.cloud }
        }).collect();
        self.find.hits = name_hits;
        let seeded: Vec<(usize, td::search::SearchNote)> = self.live().filter_map(|(i, r)| {
            if r.note == Some(Note::NamesHidden) {
                Some((i, td::search::SearchNote::NamesLocked))
            } else if matches!(r.note, Some(Note::Damaged | Note::Failed)) {
                Some((i, td::search::SearchNote::Broken))
            } else if r.summary.as_ref().is_some_and(|s| s.content_locked) {
                Some((i, td::search::SearchNote::Encrypted))
            } else {
                None
            }
        }).collect();
        for (i, n) in seeded {
            self.find.row_notes.insert(i, n);
        }
        self.find.progress = (0, targets.len());
        self.find.eta = super::eta::Eta::new();
        let ctl = Control::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let c2 = ctl.clone();
        let ok = std::thread::Builder::new().name("hz-tidy-find".into()).spawn(move || td::search::search(&targets, &q, &c2, &tx)).is_ok();
        if ok {
            self.find.run = Some((ctl, rx));
        }
    }

    fn poll_find(&mut self) {
        if self.find.edited.is_some_and(|t| t.elapsed() >= Duration::from_millis(td::search::DEBOUNCE_MS)) {
            self.find.edited = None;
            self.start_find();
        }
        let Some((_, rx)) = &self.find.run else { return };
        let mut fin = false;
        let mut got = false;
        loop {
            match rx.try_recv() {
                Ok(td::search::Ev::Progress { done, total }) => self.find.progress = (done, total),
                Ok(td::search::Ev::Hits(h)) => {
                    self.find.hits.extend(h);
                    got = true;
                }
                Ok(td::search::Ev::Note { row, note }) => {
                    let e = self.find.row_notes.entry(row);
                    match e {
                        std::collections::hash_map::Entry::Vacant(v) => {
                            v.insert(note);
                        }
                        std::collections::hash_map::Entry::Occupied(mut o) => {
                            let n = o.get().stronger(note);
                            o.insert(n);
                        }
                    }
                    got = true;
                }
                Ok(td::search::Ev::Done(st)) => {
                    diag::record("tidy_find", &[("archives", Field::Num(self.find.progress.1 as u64)), ("hits", Field::Num(st.hits as u64)), ("ms", Field::Num(st.ms))]);
                    self.find.stats = Some(st);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    fin = true;
                    break;
                }
            }
        }
        if got {
            // 넓은 압축 파일 순서(정리 창 순서)대로, 그 안에서는 이름 순
            self.find.hits.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.row.cmp(&b.row)).then_with(|| a.entry.cmp(&b.entry)));
        }
        if fin {
            self.find.run = None;
        }
    }

    /// 찾는 중 받은 것을 반영
    pub(super) fn poll(&mut self) {
        self.poll_find();
        if let Some(rx) = self.rx.take() {
            let mut done = None;
            let mut n = 0;
            loop {
                match rx.try_recv() {
                    Ok(Event::Row(r)) => {
                        self.rows.push(*r);
                        self.gone.push(false);
                    }
                    Ok(Event::Progress { root, .. }) => self.cur_root = root,
                    Ok(Event::Update { idx, summary, note, judge, judge_base, judge_rels }) => {
                        if let Some(r) = self.rows.get_mut(idx) {
                            r.summary = summary;
                            r.note = note;
                            r.judge = judge;
                            r.judge_base = judge_base;
                            r.judge_rels = judge_rels;
                        }
                        self.summarized += 1;
                    }
                    Ok(Event::Dups(groups)) => self.apply_dups(groups),
                    Ok(Event::Done(s)) => done = Some(s),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        done.get_or_insert_with(ScanStats::default);
                        break;
                    }
                }
                n += 1;
                if n > 20_000 {
                    break;
                }
            }
            if done.is_none() {
                self.rx = Some(rx);
            }
            if let Some(s) = done {
                self.stats = Some(s);
                self.stage = Stage::Done;
                self.arm_search_flip();
                let extracted = self.rows.iter().filter(|r| matches!(r.live_judge(), Judge::Extracted { .. })).count();
                diag::record(
                    "tidy_scan",
                    &[("found", Field::Num(self.rows.len() as u64)), ("extracted", Field::Num(extracted as u64)), ("dups", Field::Num(self.dup_n.len() as u64)), ("skipped", Field::Num(s.unreadable)), ("ms", Field::Num(s.ms))],
                );
            }
        }
        if let Some(w) = &mut self.work {
            let mut fin = false;
            loop {
                match w.rx.try_recv() {
                    Ok(WorkEv::Step) => w.done += 1,
                    Ok(WorkEv::Sent(i)) => {
                        let o = self.outcome.get_or_insert_with(Outcome::default);
                        o.sent += 1;
                        o.sent_bytes += self.rows[i].size;
                        self.gone[i] = true;
                        self.checked.remove(&i);
                    }
                    Ok(WorkEv::Kept(i, j)) => {
                        self.outcome.get_or_insert_with(Outcome::default).kept += 1;
                        self.rows[i].judge = j;
                        self.checked.remove(&i);
                    }
                    Ok(WorkEv::Failed) => self.outcome.get_or_insert_with(Outcome::default).failed += 1,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        fin = true;
                        break;
                    }
                }
            }
            if fin {
                self.outcome.get_or_insert_with(Outcome::default);
                self.work = None;
                let o = self.outcome.unwrap_or_default();
                diag::record("tidy_recycle", &[("sent", Field::Num(o.sent as u64)), ("kept", Field::Num(o.kept as u64)), ("failed", Field::Num(o.failed as u64))]);
            }
        }
    }

    fn apply_dups(&mut self, groups: Vec<Vec<usize>>) {
        for (g, idxs) in groups.into_iter().enumerate() {
            self.dup_n.insert(g as u32, idxs.len());
            for (k, i) in idxs.iter().enumerate() {
                if let Some(r) = self.rows.get_mut(*i) {
                    r.dup = Some(g as u32);
                    r.keep = k == 0;
                }
            }
        }
    }

    fn live(&self) -> impl Iterator<Item = (usize, &TRow)> {
        self.rows.iter().enumerate().filter(|(i, _)| !self.gone[*i])
    }

    /// [이미 푼 것 정리] 대상 (프로그램 폴더·보호된 파일·클라우드 빼고)
    pub(super) fn bulk_b(&self) -> Vec<usize> {
        self.live().filter(|(_, r)| matches!(r.live_judge(), Judge::Extracted { .. }) && !r.excluded_from_bulk()).map(|(i, _)| i).collect()
    }

    /// [같은 파일 정리] 가 고를 줄 (남길 것 빼고)
    pub(super) fn bulk_dup(&self) -> Vec<usize> {
        self.live().filter(|(_, r)| r.dup.is_some() && !r.keep && !r.excluded_from_bulk()).map(|(i, _)| i).collect()
    }

    fn kind_has(r: &TRow, k: Kind) -> bool {
        r.summary.as_ref().is_some_and(|s| s.top.first().is_some_and(|(x, _)| *x == k))
    }

    /// 보이는 줄 (걸러 보기 + 정렬)
    pub(super) fn view(&self) -> Vec<usize> {
        let now = std::time::SystemTime::now();
        let year = Duration::from_secs(365 * 86_400);
        let mut v: Vec<usize> = self
            .live()
            .filter(|(_, r)| match self.filter {
                TFilter::All => true,
                TFilter::Extracted => !matches!(r.live_judge(), Judge::None),
                TFilter::Dups => r.dup.is_some(),
                TFilter::Photo => Self::kind_has(r, Kind::Photo),
                TFilter::Video => Self::kind_has(r, Kind::Video),
                TFilter::Doc => Self::kind_has(r, Kind::Doc),
                TFilter::Old => r.modified.and_then(|m| now.duration_since(m).ok()).is_some_and(|d| d > year),
                TFilter::Big => r.size > (1 << 30),
                TFilter::Fmt(f) => td::fmt_of(&r.path) == f,
            })
            .map(|(i, _)| i)
            .collect();
        match self.sort {
            TSort::Size => v.sort_by(|a, b| self.rows[*b].size.cmp(&self.rows[*a].size)),
            TSort::Date => v.sort_by(|a, b| self.rows[*a].modified.cmp(&self.rows[*b].modified)),
            // 본 창 목록처럼 숫자는 크기로 (사진2 < 사진10)
            TSort::Name => v.sort_by(|a, b| hamsooni_zip::browse::natural_cmp(&self.rows[*a].name(), &self.rows[*b].name())),
            TSort::Format => v.sort_by(|a, b| td::fmt_of(&self.rows[*a].path).cmp(&td::fmt_of(&self.rows[*b].path)).then(self.rows[*b].size.cmp(&self.rows[*a].size))),
        }
        // 화면 시험: ! 설명을 열려면 「풀어 둔 폴더가 있는 것 같아요」 줄이 보여야 함 (기본 크기 정렬이면 아래로 내려감)
        if std::env::var("HZ_UI_TIDY_OPEN").ok().as_deref() == Some("reason-warn") {
            v.sort_by_key(|&i| {
                if self.rows.get(i).is_some_and(|r| matches!(r.judge, Judge::FolderOnly { .. })) {
                    0
                } else {
                    1
                }
            });
        }
        v
    }

    /// 고른 줄 → 묻는 창 (프로그램 폴더·보호된 파일이 있으면 경고부터)
    pub(super) fn ask_selected(&mut self) {
        let idxs: Vec<usize> = self.checked.iter().copied().filter(|i| !self.gone[*i]).collect();
        if idxs.is_empty() {
            return;
        }
        if self.blocked_net(&idxs) {
            self.ask = Some(Ask::NetBlocked);
        } else if idxs.iter().any(|i| self.rows[*i].program_dir || self.rows[*i].guarded || self.rows[*i].sched.is_some()) {
            self.ask = Some(Ask::Warn { idxs, ack: false });
        } else {
            self.ask = Some(self.confirm_for(idxs, false));
        }
    }

    /// 지우기 막기가 켜져 있는데 NAS·서버(네트워크) 폴더의 줄이 섞였나
    pub(super) fn blocked_net(&self, idxs: &[usize]) -> bool {
        self.net_block && idxs.iter().any(|i| self.rows.get(*i).is_some_and(|r| std::iter::once(&r.path).chain(r.parts.iter()).any(|p| platform::is_network_path(p))))
    }

    /// 찾기 시작 (넓은 위치는 먼저 한 번 물어봄)
    pub(super) fn start_checked(&mut self) {
        if self.roots.iter().any(|r| r.on && matches!(td::ctxfind::start_kind(&r.path, &self.protect), td::ctxfind::Start::Ask(_))) {
            self.server_warn = true;
        } else {
            self.start();
        }
    }

    pub(super) fn confirm_for(&self, idxs: Vec<usize>, bulk_b: bool) -> Ask {
        if self.blocked_net(&idxs) {
            return Ask::NetBlocked;
        }
        let bytes = idxs.iter().map(|i| self.rows[*i].size).sum();
        // 휴지통이 없는 곳·클라우드에만 있는 것은 보내지 않음 (바로 지워지거나 다른 기기에서도 지워지므로)
        let net = idxs.iter().filter(|i| !self.rows[**i].cloud && td::no_recycle_bin(&self.rows[**i]) && td::on_network(&self.rows[**i])).count();
        // 「USB 지우기 막기」를 끈 때만: 휴지통 없는 로컬·이동식 줄도 영구 삭제 확인으로 (켜져 있으면 지금처럼 그대로 둠)
        let usb = if self.usb_block { 0 } else { idxs.iter().filter(|i| td::on_local_no_bin(&self.rows[**i])).count() };
        let no_bin = idxs.iter().filter(|i| self.rows[**i].cloud || td::no_recycle_bin(&self.rows[**i])).count() - net - usb;
        Ask::Confirm { idxs, bulk_b, no_bin, bytes, net, usb, net_ok: false, net_typed: String::new() }
    }

    /// 형식별 개수·크기 (지금 남은 줄)
    pub(super) fn fmt_counts(&self) -> Vec<(td::Fmt, usize, u64)> {
        let mut m: std::collections::BTreeMap<td::Fmt, (usize, u64)> = Default::default();
        for (_, r) in self.live() {
            let e = m.entry(td::fmt_of(&r.path)).or_default();
            e.0 += 1;
            e.1 += r.size;
        }
        m.into_iter().map(|(f, (n, b))| (f, n, b)).collect()
    }

    /// 네트워크 폴더 주소를 글로 더하기 (\\서버\공유 또는 연결된 드라이브). 연결 확인은 찾을 때 (화면이 멈추지 않게)
    pub(super) fn add_network_root(&mut self, text: &str) {
        let s = text.trim().trim_matches('"');
        if s.is_empty() {
            return;
        }
        let p = PathBuf::from(s);
        if !platform::is_network_path(&p) {
            self.add_msg = Some(t!("네트워크 폴더 주소가 아니에요 (예: {a0} 또는 연결된 {a1})", a0 = r"\\NAS\backup", a1 = r"Z:\"));
            return;
        }
        self.add_root(p);
    }

    /// 휴지통으로 보내기 시작 (B 면 줄마다 정밀 검사 먼저). 하나씩, 취소하면 그 자리에서 멈춤
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn run(&mut self, idxs: Vec<usize>, bulk_b: bool) {
        self.run_ex(idxs, bulk_b, false);
    }

    /// `net_ok`: 네트워크 폴더(휴지통 없음)의 줄은, 바로 앞에서 풀린 폴더와 CRC 대조가 맞을 때만 영구 삭제.
    /// 「USB 지우기 막기」가 꺼져 있으면 휴지통 없는 로컬·이동식 줄도 같은 조건으로 (켜져 있으면 늘 그대로)
    pub(super) fn run_ex(&mut self, idxs: Vec<usize>, bulk_b: bool, net_ok: bool) {
        let (tx, rx) = channel();
        let ctl = Control::new();
        let rows: Vec<(usize, TRow)> = idxs.iter().map(|i| (*i, self.rows[*i].clone())).collect();
        let protect = self.protect.clone();
        let c2 = ctl.clone();
        self.outcome = Some(Outcome::default());
        let total = rows.len();
        let usb_ok = net_ok && !self.usb_block;
        let spawned = std::thread::Builder::new().name("hz-tidy-recycle".into()).spawn(move || {
            platform::lower_current_thread_priority();
            for (i, r) in rows {
                if c2.is_cancelled() {
                    break;
                }
                let net = net_ok && !r.cloud && td::no_recycle_bin(&r) && td::on_network(&r);
                let usb = usb_ok && !net && td::on_local_no_bin(&r);
                let ev = if net || usb {
                    // 네트워크·USB: 연결이 끊기면(뽑히면) 읽기 오류 → 그대로 둠 (지우지 않음)
                    match td::verify_extracted(&r, &c2) {
                        Ok(Check::Same { size, modified }) => match if net { td::delete_network_row(&r, &protect, (size, modified)) } else { td::delete_local_no_bin_row(&r, &protect, (size, modified)) } {
                            Ok(()) => WorkEv::Sent(i),
                            Err(NotSent::Changed) => WorkEv::Kept(i, Judge::None),
                            Err(_) => WorkEv::Failed,
                        },
                        Ok(_) => WorkEv::Kept(i, r.judge.clone()),
                        Err(_) if c2.is_cancelled() => break,
                        Err(_) => WorkEv::Failed,
                    }
                } else if td::should_verify_before_recycle(&r, bulk_b) {
                    match td::verify_extracted(&r, &c2) {
                        Ok(Check::Same { size, modified }) => match td::recycle_row(&r, &protect, (size, modified)) {
                            Ok(()) => WorkEv::Sent(i),
                            Err(NotSent::Changed) => WorkEv::Kept(i, Judge::None),
                            Err(_) => WorkEv::Failed,
                        },
                        Ok(Check::ArchiveChanged) => {
                            // 바뀐 압축 파일은 다시 판정만 하고 그대로 둔다
                            let j = hamsooni_zip::open::open_archive_ex(&r.path, None, &td::tidy_limits()).map(|l| td::judge(&r.path, &l.entries)).unwrap_or(Judge::None);
                            WorkEv::Kept(i, j)
                        }
                        Ok(_) => WorkEv::Kept(i, Judge::None),
                        Err(_) => break, // 취소
                    }
                } else {
                    match td::recycle_row(&r, &protect, (r.size, r.modified)) {
                        Ok(()) => WorkEv::Sent(i),
                        Err(_) => WorkEv::Failed,
                    }
                };
                let _ = tx.send(ev);
                let _ = tx.send(WorkEv::Step);
            }
        });
        if spawned.is_ok() {
            self.work = Some(Work { rx, ctl, total, done: 0, eta: super::eta::Eta::new() });
        }
    }
}

// ───────────── 글자 ─────────────

fn kind_count(k: Kind, n: u64) -> String {
    match k {
        Kind::Photo => t!("사진 {a0}장", a0 = n),
        Kind::Video => t!("영상 {a0}개", a0 = n),
        Kind::Music => t!("음악 {a0}곡", a0 = n),
        Kind::Doc => t!("문서 {a0}개", a0 = n),
        Kind::Program => t!("프로그램 {a0}개", a0 = n),
        Kind::Archive => t!("압축 파일 {a0}개", a0 = n),
        Kind::Code => t!("소스 코드 {a0}개", a0 = n),
        Kind::Other => t!("그 밖 {a0}개", a0 = n),
    }
}

fn period_text(p: &(td::Ym, td::Ym)) -> String {
    let (a, b) = p;
    if a.year == b.year && a.month == b.month {
        t!("{a0}년 {a1}월", a0 = a.year, a1 = a.month)
    } else if a.year == b.year {
        t!("{a0}년 {a1}월~{a2}월", a0 = a.year, a1 = a.month, a2 = b.month)
    } else {
        t!("{a0}년~{a1}년", a0 = a.year, a1 = b.year)
    }
}

/// 한 줄 요약: '사진 340장, 영상 12개 · 2019년 3월~8월 · 2.1GB'
pub(super) fn summary_line(s: &Summary) -> String {
    let mut first = match &s.single {
        Some(n) => n.clone(),
        None => {
            let mut k: Vec<String> = s.top.iter().map(|(k, n)| kind_count(*k, *n)).collect();
            if s.other > 0 {
                k.push(t!("외 {a0}개", a0 = s.other));
            }
            k.join(", ")
        }
    };
    if s.content_locked {
        first = format!("🔒 {first}");
    }
    let mut parts = vec![first];
    if let Some(p) = &s.period {
        parts.push(period_text(p));
    }
    parts.push(human_size(s.unpacked));
    parts.join(" · ")
}

/// 한·일 글자(사이에서는 줄을 바꿀 수 있음)
pub(super) fn is_cjk_char(c: char) -> bool {
    matches!(c,
        '\u{2E80}'..='\u{2EFF}'
        | '\u{3000}'..='\u{303F}'
        | '\u{3040}'..='\u{30FF}'
        | '\u{31F0}'..='\u{31FF}'
        | '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FE10}'..='\u{FE1F}'
        | '\u{FE30}'..='\u{FE4F}'
        | '\u{FF00}'..='\u{FFEF}'
        | '\u{20000}'..='\u{2FA1F}'
    )
}

pub(super) fn midword_break_at(prev: char, next: char) -> bool {
    if is_cjk_char(prev) || is_cjk_char(next) {
        return false;
    }
    if prev.is_whitespace() || next.is_whitespace() || prev == '…' || next == '…' {
        return false;
    }
    let glue = |c: char| matches!(c, '-' | '–' | '\'' | '’' | '.');
    (prev.is_alphanumeric() && next.is_alphanumeric())
        || (prev.is_ascii_digit() && (glue(next) || next == ','))
        || ((glue(prev) || prev == ',') && next.is_ascii_digit())
}

pub(super) fn midword_in_galley(g: &egui::Galley) -> Option<(String, String)> {
    if g.rows.len() < 2 {
        return None;
    }
    let src = g.text();
    let mut at = 0usize;
    for i in 0..g.rows.len() - 1 {
        let a = g.rows[i].text();
        let b = g.rows[i + 1].text();
        if a.is_empty() || b.is_empty() {
            continue;
        }
        let Some(rel) = src[at..].find(&a) else { continue };
        let a_end = at + rel + a.len();
        let Some(rel_b) = src[a_end..].find(&b) else { continue };
        let between = &src[a_end..a_end + rel_b];
        at = a_end + rel_b;
        if between.chars().any(|c| c.is_whitespace())
            || a.chars().last().is_some_and(|c| c.is_whitespace())
            || b.chars().next().is_some_and(|c| c.is_whitespace())
        {
            continue;
        }
        let a_chk = a.trim_end().trim_end_matches('…');
        let b_chk = b.trim_start().trim_start_matches('…');
        let (Some(prev), Some(next)) = (a_chk.chars().last(), b_chk.chars().next()) else { continue };
        if midword_break_at(prev, next) {
            return Some((a_chk.to_string(), b_chk.to_string()));
        }
    }
    None
}

fn ellipsize_to(s: &str, width: f32, measure: &mut impl FnMut(&str) -> f32) -> String {
    if measure(s) <= width {
        return s.to_string();
    }
    let ell = "…";
    if measure(ell) > width {
        return ell.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().copied().collect::<String>() + ell;
        if measure(&t) <= width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let prefix: String = chars[..lo].iter().copied().collect();
    format!("{}{ell}", prefix.trim_end())
}

fn detail_tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let c = text[i..].chars().next().unwrap();
        let n = c.len_utf8();
        if c.is_whitespace() {
            let mut j = i + n;
            while j < text.len() {
                let d = text[j..].chars().next().unwrap();
                if !d.is_whitespace() {
                    break;
                }
                j += d.len_utf8();
            }
            out.push(&text[i..j]);
            i = j;
        } else if is_cjk_char(c) {
            out.push(&text[i..i + n]);
            i += n;
        } else {
            let mut j = i + n;
            while j < text.len() {
                let d = text[j..].chars().next().unwrap();
                if d.is_whitespace() || is_cjk_char(d) {
                    break;
                }
                j += d.len_utf8();
            }
            out.push(&text[i..j]);
            i = j;
        }
    }
    out
}

/// 이름 칸 상세
pub(super) fn wrap_detail_at_words(text: &str, max_rows: usize, width: f32, measure: &mut impl FnMut(&str) -> f32) -> (String, bool) {
    let max_rows = max_rows.max(1);
    if text.is_empty() {
        return (String::new(), false);
    }
    if max_rows == 1 || measure(text) <= width {
        let shown = if measure(text) <= width { text.to_string() } else { ellipsize_to(text, width, measure) };
        let cut = shown != text;
        return (shown, cut);
    }
    if let Some((pre, post)) = text.rsplit_once(" — ") {
        if !pre.is_empty() && !post.is_empty() {
            if measure(post) <= width {
                let line1 = if measure(pre) <= width { pre.to_string() } else { ellipsize_to(pre, width, measure) };
                return (format!("{line1}\n{post}"), line1 != pre);
            }
            let (shown, cut) = wrap_detail_tokens(post, max_rows, width, measure);
            if !cut {
                return (shown, true);
            }
        }
    }
    wrap_detail_tokens(text, max_rows, width, measure)
}

fn wrap_detail_tokens(text: &str, max_rows: usize, width: f32, measure: &mut impl FnMut(&str) -> f32) -> (String, bool) {
    let tokens = detail_tokens(text);
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut truncated = false;
    let mut rest_from = 0usize;
    for (ti, tok) in tokens.iter().copied().enumerate() {
        rest_from = ti;
        let cand = format!("{cur}{tok}");
        let fits = measure(&cand) <= width;
        if fits || cur.is_empty() {
            if cur.is_empty() && !fits {
                let left = tokens[ti..].concat();
                lines.push(ellipsize_to(&left, width, measure));
                truncated = true;
                cur.clear();
                rest_from = tokens.len();
                break;
            }
            cur = cand;
            continue;
        }
        if lines.len() + 1 >= max_rows {
            let left = format!("{cur}{}", tokens[ti..].concat());
            lines.push(ellipsize_to(left.trim_start(), width, measure));
            truncated = true;
            cur.clear();
            rest_from = tokens.len();
            break;
        }
        if !cur.trim().is_empty() {
            lines.push(cur);
        }
        cur = tok.trim_start().to_string();
        rest_from = ti + 1;
    }
    if !truncated && !cur.is_empty() {
        if lines.len() + 1 > max_rows {
            let last = ellipsize_to(&cur, width, measure);
            truncated = last != cur;
            if let Some(l) = lines.last_mut() {
                *l = ellipsize_to(&format!("{l}{cur}"), width, measure);
            } else {
                lines.push(last);
            }
        } else {
            lines.push(cur.trim_end().to_string());
        }
    } else if !truncated && rest_from < tokens.len() {
        let left = tokens[rest_from..].concat();
        if !left.trim().is_empty() {
            truncated = true;
        }
    }
    (lines.join("\n"), truncated || lines.join("\n") != text)
}

pub(super) fn guess_text(g: Guess) -> &'static str {
    match g {
        Guess::CameraPhotos => t!("카메라 사진으로 보여요"),
        Guess::Screenshots => t!("화면 캡처로 보여요"),
        Guess::Installer => t!("프로그램 설치 파일로 보여요"),
        Guess::DevProject => t!("개발 프로젝트로 보여요"),
    }
}

pub(super) fn note_text(n: Note) -> String {
    match n {
        Note::NamesHidden => t!("이름도 잠겨 있어 안은 못 봤어요").into(),
        Note::Damaged => t!("파일이 손상된 것 같아요").into(),
        Note::CloudOnly => t!("클라우드에만 있어요 (내려받지 않았어요)").into(),
        Note::PartsMissing { have, want } => t!("조각이 모자라요 ({a0}개 중 {a1}개)", a0 = want, a1 = have),
        Note::Failed => t!("요약을 만들지 못했어요").into(),
        Note::Empty => t!("빈 압축 파일이에요").into(),
    }
}

/// '8개월 전'
/// 정리 목록 날짜 칸: 정확한 시각(목록과 같은 YYYY-MM-DD HH:MM)이 본문, 「얼마 전」은 보조
pub(super) fn date_texts(m: Option<std::time::SystemTime>) -> (String, String) {
    let exact = m.map(|t| hamsooni_zip::platform::system_time_to_stamp(t).to_string()).unwrap_or_default();
    (exact, ago(m))
}

pub(super) fn ago(m: Option<std::time::SystemTime>) -> String {
    let Some(d) = m.and_then(|m| std::time::SystemTime::now().duration_since(m).ok()) else { return String::new() };
    let days = d.as_secs() / 86_400;
    if days < 1 {
        t!("오늘").into()
    } else if days < 31 {
        t!("{a0}일 전", a0 = days)
    } else if days < 360 {
        t!("{a0}개월 전", a0 = days / 30)
    } else {
        // 360~364일이 「12개월 전」으로 나오던 것 → 「1년 전」
        t!("{a0}년 전", a0 = (days / 365).max(1))
    }
}

/// 찾을 곳 이름 (다운로드 폴더 보는 중)
fn root_label(w: &TidyWin, i: usize) -> String {
    let on: Vec<&Root> = w.roots.iter().filter(|r| r.on).collect();
    on.get(i).map(|r| r.label.clone()).unwrap_or_default()
}

fn badge(ui: &mut egui::Ui, text: &str, fill: egui::Color32, fg: egui::Color32) {
    badge_tip(ui, text, None, fill, fg);
}

fn badge_tip(ui: &mut egui::Ui, text: &str, tip: Option<&str>, fill: egui::Color32, fg: egui::Color32) {
    // 상태 배지. tip 이 있으면 그걸 호버로, 없으면 글자가 줄었을 때만 배지 글을 호버로
    let small = egui::TextStyle::Small.resolve(ui.style());
    let full_w = ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), small.clone(), fg).size().x);
    let inner = egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(6, 1)).show(ui, |ui| {
        ui.set_max_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(text).small().color(fg)).truncate().selectable(false));
    });
    if let Some(tip) = tip.filter(|s| !s.is_empty()) {
        inner.response.on_hover_text(tip);
    } else if full_w > (inner.response.rect.width() - 12.0).max(0.0) + 0.5 {
        inner.response.on_hover_text(text);
    }
}

fn tidy_reason_folder_name(folder: &Path) -> String {
    folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| t!("이 폴더").into())
}

fn tidy_reason_why(warn: bool, folder: &str, n: u64) -> String {
    if warn {
        t!("「{a0}」 폴더에 같은 이름·같은 크기 파일 {a1}개가 있어요.", a0 = folder, a1 = n)
    } else {
        t!("「{a0}」 폴더에 압축 안 파일 {a1}개가 모두 같은 위치·같은 크기로 있어요.", a0 = folder, a1 = n)
    }
}

pub(super) fn tidy_reason_plain(warn: bool, folder: &str, n: u64) -> String {
    let why = tidy_reason_why(warn, folder, n);
    let trash = t!("휴지통으로 보내므로 되살릴 수 있어요.").to_string();
    let scope = t!("다른 곳으로 옮기거나 이름을 바꾼 폴더는 알아보지 못해요").to_string();
    if warn {
        [
            t!("왜 이렇게 보였는지").to_string(),
            why,
            t!("확인할 수 없는 것").to_string(),
            t!("이 형식은 검사값이 없어서 내용이 같은지는 알 수 없어요. 그래서 한꺼번에 고르기에서 빠져요.").to_string(),
            t!("지우기 전에").to_string(),
            t!("직접 열어 보고 지워 주세요.").to_string(),
            trash,
            scope,
        ]
        .join("\n")
    } else {
        [
            t!("왜 이렇게 보였는지").to_string(),
            why,
            t!("아직 확인 안 한 것").to_string(),
            t!("지금은 이름과 크기만 봤어요. 우연히 같은 크기의 다른 파일일 수도 있어요.").to_string(),
            t!("지우기 전에 하는 것").to_string(),
            t!("휴지통으로 보내기 직전에 파일을 하나하나 열어 내용 검사값을 맞춰 봐요. 하나라도 다르면 보내지 않아요.").to_string(),
            t!("풀고 나서 고친 파일이 있으면 「내용이 달라서 그대로 뒀어요」로 보고 보내지 않아요.").to_string(),
            trash,
            scope,
        ]
        .join("\n")
    }
}

fn tidy_reason_body(ui: &mut egui::Ui, p: &Palette, warn: bool, folder: &str, n: u64) {
    let body = egui::TextStyle::Body.resolve(ui.style());
    // 짧은 화면에서 제목·마지막 줄이 잘리지 않게, 본문은 조금 작게, 칸 사이는 좁힌다.
    let body_sz = (body.size - 1.0).max(11.0);
    let body_font = egui::FontId::new(body_sz, body.family.clone());
    let head = egui::FontId::new((body_sz + 1.0).clamp(body_sz, body_sz + 1.5), body.family.clone());
    let section = |ui: &mut egui::Ui, title: &str, lines: &[&str]| {
        ui.add(egui::Label::new(RichText::new(title).font(head.clone()).color(p.accent)).wrap());
        ui.add_space(1.0);
        let y = ui.cursor().top();
        ui.painter().hline(ui.available_rect_before_wrap().x_range(), y, Stroke::new(1.0, p.border));
        ui.add_space(2.0);
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                ui.add_space(1.0);
            }
            ui.add(egui::Label::new(RichText::new(*line).font(body_font.clone()).color(p.text)).wrap());
        }
    };
    let why = tidy_reason_why(warn, folder, n);
    let trash = t!("휴지통으로 보내므로 되살릴 수 있어요.").to_string();
    let scope = t!("다른 곳으로 옮기거나 이름을 바꾼 폴더는 알아보지 못해요").to_string();
    section(ui, t!("왜 이렇게 보였는지"), &[why.as_str()]);
    ui.add_space(3.0);
    if warn {
        let unknown = t!("이 형식은 검사값이 없어서 내용이 같은지는 알 수 없어요. 그래서 한꺼번에 고르기에서 빠져요.").to_string();
        let open = t!("직접 열어 보고 지워 주세요.").to_string();
        section(ui, t!("확인할 수 없는 것"), &[unknown.as_str()]);
        ui.add_space(3.0);
        section(ui, t!("지우기 전에"), &[open.as_str(), trash.as_str()]);
    } else {
        let unchecked = t!("지금은 이름과 크기만 봤어요. 우연히 같은 크기의 다른 파일일 수도 있어요.").to_string();
        let before = t!("휴지통으로 보내기 직전에 파일을 하나하나 열어 내용 검사값을 맞춰 봐요. 하나라도 다르면 보내지 않아요.").to_string();
        let changed = t!("풀고 나서 고친 파일이 있으면 「내용이 달라서 그대로 뒀어요」로 보고 보내지 않아요.").to_string();
        section(ui, t!("아직 확인 안 한 것"), &[unchecked.as_str()]);
        ui.add_space(3.0);
        section(ui, t!("지우기 전에 하는 것"), &[before.as_str(), changed.as_str(), trash.as_str()]);
    }
    ui.add_space(3.0);
    ui.add(egui::Label::new(RichText::new(scope).font(body_font).color(p.subtext)).wrap());
}

/// 찾는 중 상태 줄 끝의 ⓘ: 풀어 둔 폴더는 압축 파일과 같은 폴더(이름, 이름 (2)~(9), 최상위 폴더 하나)만 본다.
/// 단추 기본 높이만큼 상태 줄이 커지면 853×432 에서 걸러 보기 줄이 접히므로, 작은 글자 줄 높이에 맞춘다.
fn tidy_scope_mark(ui: &mut egui::Ui) {
    let tip = t!("풀어 둔 폴더는 압축 파일과 같은 폴더에 있을 때만 알아봐요").to_string();
    let r = ui.push_id("hz-tidy-scope", |ui| {
        let h = ui.fonts_mut(|f| f.row_height(&egui::TextStyle::Small.resolve(ui.style())));
        ui.spacing_mut().button_padding = egui::vec2(1.0, 0.0);
        ui.spacing_mut().interact_size.y = h;
        widgets::info_mark(ui, &tip)
    }).inner;
    let open_key = std::env::var("HZ_UI_TIDY_OPEN").ok().unwrap_or_default();
    if open_key == "scope" && !ui.is_sizing_pass() {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r));
    }
}

/// 이미 풀림·푼 폴더 같음 안내. ⓘ 와 ! 두 가지를 미리보기에서 비교할 수 있게 둠.
/// 가리키면 설명이 뜨고, 누르거나 Enter·Space 로도 작은 팝업을 연다 (터치용).
fn tidy_reason_mark(ui: &mut egui::Ui, p: &Palette, warn: bool, folder: &Path, n: u64, row: usize) {
    let name = tidy_reason_folder_name(folder);
    let plain = tidy_reason_plain(warn, &name, n);
    let glyph = if warn { "!" } else { "ⓘ" };
    let color = if warn { p.danger } else { p.subtext };
    let mut r = ui
        .push_id(("hz-tidy-reason", row, warn), |ui| {
            let txt = if warn {
                RichText::new(glyph).small().strong().color(color)
            } else {
                RichText::new(glyph).small().color(color)
            };
            ui.add(egui::Button::new(txt).frame(false))
        })
        .inner;
    let id = egui::Popup::default_response_id(&r);
    let open_key = std::env::var("HZ_UI_TIDY_OPEN").ok().unwrap_or_default();
    let force = ((open_key == "reason-info" && !warn) || (open_key == "reason-warn" && warn)) && !ui.is_sizing_pass();
    if force {
        egui::Popup::open_id(ui.ctx(), id);
    }
    if !egui::Popup::is_id_open(ui.ctx(), id) && !ui.is_sizing_pass() {
        let name_h = name.clone();
        let p_h = p.clone();
        r = r.on_hover_ui(move |ui| {
            ui.set_max_width(360.0);
            tidy_reason_body(ui, &p_h, warn, &name_h, n);
        });
    }
    if !ui.is_sizing_pass() {
        let name_p = name.clone();
        let p_p = p.clone();
        let screen = ui.ctx().content_rect();
        let below = (screen.bottom() - r.rect.bottom()).max(0.0);
        let above = (r.rect.top() - screen.top()).max(0.0);
        // 짧은 창에서는 아래가 모자라면 위로 열어 제목과 마지막 줄이 창 밖으로 잘리지 않게 한다.
        let align = if below >= 240.0 || below >= above {
            egui::RectAlign::BOTTOM_START
        } else {
            egui::RectAlign::TOP_START
        };
        egui::Popup::from_toggle_button_response(&r)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .align(align)
            .width(360.0)
            .show(move |ui| {
                ui.set_max_width(360.0);
                tidy_reason_body(ui, &p_p, warn, &name_p, n);
            });
    }
    widgets::named(r, &plain);
}

/// 찾는 중 그림 (assets/tidy/hamster_search_*.png)
fn search_texture(ctx: &egui::Context, px: f32) -> Option<egui::TextureHandle> {
    let (id, bytes): (&'static str, &'static [u8]) = if px <= 72.0 {
        ("hz-tidy-search64", include_bytes!("../../assets/tidy/hamster_search_64.png"))
    } else if px <= 150.0 {
        ("hz-tidy-search128", include_bytes!("../../assets/tidy/hamster_search_128.png"))
    } else {
        ("hz-tidy-search256", include_bytes!("../../assets/tidy/hamster_search_256.png"))
    };
    let key = egui::Id::new(id);
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(t);
    }
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.to_rgba8();
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    let t = ctx.load_texture(id, ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    Some(t)
}

fn search_hamster(ui: &mut egui::Ui, size: f32) {
    let ppp = ui.ctx().pixels_per_point();
    if let Some(t) = search_texture(ui.ctx(), size * ppp) {
        ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(size, size)));
    }
}

/// 화면 찍기용: 정리 걸러 보기 값을 환경 변수로 맞춘다 (HZ_UI_SHOW 가 있을 때만).
fn apply_tidy_ui_preview(w: &mut TidyWin) {
    if std::env::var("HZ_UI_SHOW").ok().filter(|s| !s.is_empty()).is_none() {
        return;
    }
    if let Ok(f) = std::env::var("HZ_UI_TIDY_FILTER") {
        w.filter = match f.as_str() {
            "photo" => TFilter::Photo,
            "video" => TFilter::Video,
            "doc" => TFilter::Doc,
            "extracted" => TFilter::Extracted,
            "dups" => TFilter::Dups,
            "old" => TFilter::Old,
            "big" => TFilter::Big,
            "all" => TFilter::All,
            _ => w.filter,
        };
    }
    if let Ok(s) = std::env::var("HZ_UI_TIDY_CHECK") {
        w.checked.clear();
        for part in s.split(',') {
            if let Ok(i) = part.trim().parse::<usize>() {
                if i < w.rows.len() && !w.gone.get(i).copied().unwrap_or(true) {
                    w.checked.insert(i);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum TidyGlyph {
    Sort,
    All,
    Status,
    Extracted,
    Dups,
    Kind,
    Photo,
    Video,
    Doc,
    Cond,
    Old,
    Big,
    /// 줄 고르기
    Pick,
}

fn paint_tidy_glyph(painter: &egui::Painter, r: egui::Rect, glyph: TidyGlyph, c: egui::Color32, acc: egui::Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let s = r.width() / 16.0;
    let o = egui::pos2(snap(r.min.x), snap(r.min.y));
    let p = |x: f32, y: f32| egui::pos2(o.x + x * s, o.y + y * s);
    let w = (1.4 * s).max(1.0);
    let st = Stroke::new(w, c);
    let sa = Stroke::new(w, acc);
    let line = |a: egui::Pos2, b: egui::Pos2, st: Stroke| painter.line_segment([a, b], st);
    let poly = |pts: Vec<egui::Pos2>, st: Stroke| painter.add(egui::Shape::line(pts, st));
    let rr = |a: egui::Pos2, b: egui::Pos2, st: Stroke| {
        painter.rect_stroke(egui::Rect::from_two_pos(a, b), CornerRadius::same((1.4 * s) as u8), st, egui::StrokeKind::Middle);
    };
    match glyph {
        TidyGlyph::Sort => {
            line(p(3.0, 4.0), p(13.0, 4.0), st);
            line(p(3.0, 8.0), p(10.5, 8.0), st);
            line(p(3.0, 12.0), p(7.5, 12.0), sa);
        }
        TidyGlyph::All => {
            rr(p(3.0, 3.0), p(7.2, 7.2), st);
            rr(p(8.8, 3.0), p(13.0, 7.2), st);
            rr(p(3.0, 8.8), p(7.2, 13.0), st);
            rr(p(8.8, 8.8), p(13.0, 13.0), sa);
        }
        TidyGlyph::Status | TidyGlyph::Extracted => {
            painter.circle_stroke(p(8.0, 8.0), 6.0 * s, st);
            poly(vec![p(5.0, 8.2), p(7.1, 10.4), p(11.3, 5.8)], sa);
        }
        TidyGlyph::Dups => {
            rr(p(4.5, 3.5), p(13.0, 12.0), st);
            rr(p(3.0, 5.0), p(11.5, 13.5), sa);
        }
        TidyGlyph::Kind | TidyGlyph::Photo => {
            rr(p(2.5, 4.0), p(13.5, 12.5), st);
            painter.circle_filled(p(6.0, 7.0), 1.2 * s, acc);
            poly(vec![p(3.5, 12.0), p(7.0, 8.5), p(9.2, 10.5), p(11.0, 8.8), p(13.0, 12.0)], sa);
        }
        TidyGlyph::Video => {
            rr(p(2.5, 4.0), p(13.5, 12.5), st);
            painter.add(egui::Shape::convex_polygon(
                vec![p(6.4, 6.2), p(6.4, 10.6), p(11.2, 8.4)],
                acc,
                Stroke::NONE,
            ));
        }
        TidyGlyph::Doc => {
            poly(vec![p(4.0, 13.0), p(4.0, 3.0), p(9.5, 3.0), p(12.0, 5.5), p(12.0, 13.0), p(4.0, 13.0)], st);
            line(p(9.5, 3.0), p(9.5, 5.5), st);
            line(p(9.5, 5.5), p(12.0, 5.5), st);
            line(p(6.0, 8.5), p(10.2, 8.5), sa);
            line(p(6.0, 10.8), p(10.2, 10.8), sa);
        }
        TidyGlyph::Cond => {
            poly(vec![p(3.0, 3.5), p(13.0, 3.5), p(9.2, 8.2), p(9.2, 13.0), p(6.8, 11.6), p(6.8, 8.2), p(3.0, 3.5)], sa);
        }
        TidyGlyph::Old => {
            painter.circle_stroke(p(8.0, 8.5), 6.0 * s, st);
            line(p(8.0, 8.5), p(8.0, 5.2), sa);
            line(p(8.0, 8.5), p(11.0, 9.8), sa);
        }
        TidyGlyph::Big => {
            rr(p(3.0, 5.0), p(13.0, 13.0), st);
            line(p(5.5, 3.5), p(10.5, 3.5), sa);
            line(p(5.5, 3.5), p(7.0, 2.0), sa);
            line(p(10.5, 3.5), p(9.0, 2.0), sa);
        }
        TidyGlyph::Pick => {
            rr(p(2.5, 3.0), p(6.5, 7.0), st);
            line(p(3.2, 5.2), p(4.4, 6.4), sa);
            line(p(4.4, 6.4), p(6.2, 3.6), sa);
            rr(p(2.5, 9.0), p(6.5, 13.0), st);
            line(p(8.0, 5.0), p(13.5, 5.0), st);
            line(p(8.0, 11.0), p(13.5, 11.0), st);
        }
    }
}

fn paint_drop_caret(painter: &egui::Painter, ctr: egui::Pos2, c: egui::Color32) {
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(ctr.x - 3.4, ctr.y - 1.6),
            egui::pos2(ctr.x + 3.4, ctr.y - 1.6),
            egui::pos2(ctr.x, ctr.y + 2.2),
        ],
        c,
        Stroke::NONE,
    ));
}

fn sort_label(s: TSort) -> String {
    match s {
        TSort::Size => t!("크기").to_string(),
        TSort::Date => t!("날짜").to_string(),
        TSort::Name => t!("이름").to_string(),
        TSort::Format => t!("형식").to_string(),
    }
}

fn filter_label(f: TFilter) -> String {
    match f {
        TFilter::All => t!("전체").to_string(),
        TFilter::Extracted => t!("풀어 둔 폴더").to_string(),
        TFilter::Dups => t!("같은 파일").to_string(),
        TFilter::Photo => t!("사진").to_string(),
        TFilter::Video => t!("영상").to_string(),
        TFilter::Doc => t!("문서").to_string(),
        TFilter::Old => t!("1년 넘은 것").to_string(),
        TFilter::Big => t!("1 GB 넘는 것").to_string(),
        TFilter::Fmt(_) => String::new(),
    }
}

/// 정렬·걸러 보기 줄. 글자·아이콘 도구 막대 모두 아이콘+이름 드롭다운.
fn popup_choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: egui::Id,
    current: &mut T,
    items: impl IntoIterator<Item = (T, String)>,
) {
    let items: Vec<(T, String)> = items.into_iter().collect();
    if items.is_empty() {
        return;
    }
    let just_opened = ui.memory(|m| m.data.get_temp::<bool>(id.with("just-opened")).unwrap_or(false));
    let mut hi = ui.memory(|m| m.data.get_temp::<usize>(id.with("hi")).unwrap_or(0));
    hi = hi.min(items.len() - 1);
    if !just_opened {
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            hi = (hi + 1) % items.len();
            ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
            });
        } else if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            hi = if hi == 0 { items.len() - 1 } else { hi - 1 };
            ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
            });
        }
    }
    ui.memory_mut(|m| m.data.insert_temp(id.with("hi"), hi));
    let confirm = !just_opened
        && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
    if confirm {
        ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            i.consume_key(egui::Modifiers::NONE, egui::Key::Space);
        });
    }
    for (i, (val, label)) in items.into_iter().enumerate() {
        let r = ui.selectable_label(*current == val || i == hi, label);
        if r.clicked() || (i == hi && confirm) {
            *current = val;
            ui.close();
        }
    }
}

fn sort_filter_bar(ui: &mut egui::Ui, w: &mut TidyWin, p: &Palette) {
    ui.spacing_mut().item_spacing.x = 4.0;
    let open_key = std::env::var("HZ_UI_TIDY_OPEN").ok().unwrap_or_default();

    let sort_text = sort_label(w.sort);
    tidy_drop(
        ui,
        p,
        "sort",
        &sort_text,
        &format!("{}: {}", t!("정렬"), sort_text),
        TidyGlyph::Sort,
        false,
        open_key == "sort",
        |ui| {
            popup_choose(
                ui,
                egui::Id::new(("hz-tidy-drop", "sort")),
                &mut w.sort,
                [
                    (TSort::Size, sort_label(TSort::Size)),
                    (TSort::Date, sort_label(TSort::Date)),
                    (TSort::Name, sort_label(TSort::Name)),
                    (TSort::Format, sort_label(TSort::Format)),
                ],
            );
        },
    );

    ui.add_space(6.0);
    ui.label(RichText::new(t!("보기:")).color(p.subtext));
    ui.add_space(2.0);

    let all_on = matches!(w.filter, TFilter::All);
    if all_chip(ui, p, all_on).clicked() {
        w.filter = TFilter::All;
    }

    let status_sel = match w.filter {
        TFilter::Extracted | TFilter::Dups => Some(w.filter),
        _ => None,
    };
    let status_text = match status_sel {
        Some(f) => t!("상태: {a0}", a0 = filter_label(f)).to_string(),
        None => t!("상태").to_string(),
    };
    let status_glyph = match status_sel {
        Some(TFilter::Dups) => TidyGlyph::Dups,
        Some(TFilter::Extracted) => TidyGlyph::Extracted,
        _ => TidyGlyph::Status,
    };
    tidy_drop(
        ui,
        p,
        "status",
        &status_text,
        &status_text,
        status_glyph,
        status_sel.is_some(),
        open_key == "status",
        |ui| {
            popup_choose(
                ui,
                egui::Id::new(("hz-tidy-drop", "status")),
                &mut w.filter,
                [
                    (TFilter::Extracted, filter_label(TFilter::Extracted)),
                    (TFilter::Dups, filter_label(TFilter::Dups)),
                ],
            );
        },
    );

    let kind_sel = match w.filter {
        TFilter::Photo | TFilter::Video | TFilter::Doc => Some(w.filter),
        _ => None,
    };
    let kind_text = match kind_sel {
        Some(f) => t!("종류: {a0}", a0 = filter_label(f)).to_string(),
        None => t!("종류").to_string(),
    };
    let kind_glyph = match kind_sel {
        Some(TFilter::Photo) => TidyGlyph::Photo,
        Some(TFilter::Video) => TidyGlyph::Video,
        Some(TFilter::Doc) => TidyGlyph::Doc,
        _ => TidyGlyph::Kind,
    };
    tidy_drop(
        ui,
        p,
        "kind",
        &kind_text,
        &kind_text,
        kind_glyph,
        kind_sel.is_some(),
        open_key == "kind",
        |ui| {
            popup_choose(
                ui,
                egui::Id::new(("hz-tidy-drop", "kind")),
                &mut w.filter,
                [
                    (TFilter::Photo, filter_label(TFilter::Photo)),
                    (TFilter::Video, filter_label(TFilter::Video)),
                    (TFilter::Doc, filter_label(TFilter::Doc)),
                ],
            );
        },
    );

    let cond_sel = match w.filter {
        TFilter::Old | TFilter::Big => Some(w.filter),
        _ => None,
    };
    let cond_text = match cond_sel {
        Some(f) => t!("조건: {a0}", a0 = filter_label(f)).to_string(),
        None => t!("조건").to_string(),
    };
    let cond_glyph = match cond_sel {
        Some(TFilter::Old) => TidyGlyph::Old,
        Some(TFilter::Big) => TidyGlyph::Big,
        _ => TidyGlyph::Cond,
    };
    tidy_drop(
        ui,
        p,
        "cond",
        &cond_text,
        &cond_text,
        cond_glyph,
        cond_sel.is_some(),
        open_key == "cond",
        |ui| {
            popup_choose(
                ui,
                egui::Id::new(("hz-tidy-drop", "cond")),
                &mut w.filter,
                [
                    (TFilter::Old, filter_label(TFilter::Old)),
                    (TFilter::Big, filter_label(TFilter::Big)),
                ],
            );
        },
    );

    ui.add_space(8.0);
    tidy_pick_drop(ui, w, p, &open_key);
}

fn tidy_pick_drop(ui: &mut egui::Ui, w: &mut TidyWin, p: &Palette, open_key: &str) {
    let pick_text = t!("고르기").to_string();
    let dups = w.bulk_dup();
    let extracted = w.bulk_b();
    let has_checked = !w.checked.is_empty();
    let force_open = (open_key == "pick" || open_key == "pick-hover") && !ui.is_sizing_pass();
    tidy_drop(
        ui,
        p,
        "pick",
        &pick_text,
        &pick_text,
        TidyGlyph::Pick,
        has_checked,
        force_open,
        |ui| {
            let menu_w = (ui.ctx().content_rect().width() - 32.0).clamp(160.0, 360.0);
            ui.set_max_width(menu_w);
            ui.add_enabled_ui(!dups.is_empty(), |ui| {
                if ui.add(egui::Button::selectable(false, t!("같은 파일 고르기")).wrap()).clicked() {
                    w.checked.extend(dups.iter().copied());
                    ui.close();
                }
            });
            ui.add_enabled_ui(!extracted.is_empty(), |ui| {
                let pick_tip = t!("압축 파일과 같은 폴더에 풀어 둔 것만 골라요").to_string();
                let r = ui.add(egui::Button::selectable(false, t!("같은 폴더에 풀어 둔 것 고르기")).wrap()).on_hover_text(&pick_tip);
                if open_key == "pick-hover" && !ui.is_sizing_pass() {
                    let pos = r.rect.left_bottom() + egui::vec2(0.0, 4.0);
                    egui::Area::new(egui::Id::new("hz-tidy-pick-hover"))
                        .fixed_pos(pos)
                        .order(egui::Order::Foreground)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| {
                                ui.set_max_width(280.0);
                                ui.add(egui::Label::new(&pick_tip).wrap());
                            });
                        });
                }
                if r.clicked() {
                    w.checked.clear();
                    w.checked.extend(extracted.iter().copied());
                    ui.close();
                }
            });
            ui.add_enabled_ui(has_checked, |ui| {
                if ui.add(egui::Button::selectable(false, t!("모두 해제")).wrap()).clicked() {
                    w.checked.clear();
                    ui.close();
                }
            });
        },
    );
}

/// 지금 폭에서 걸러 보기 줄(고르기 포함)이 차지하는 높이
fn measure_sort_filter_bar_h(ui: &mut egui::Ui, w: &mut TidyWin, p: &Palette) -> f32 {
    widgets::with_offscreen_measure(|| {
        let width = ui.available_width().max(1.0);
        let rect = egui::Rect::from_min_size(egui::pos2(-10000.0, -10000.0), egui::vec2(width, 4000.0));
        let mut child = ui.new_child(
            // 이 Ui 는 높이만 재고 버린다. 부모와 같은 auto-id 를 쓰면 단추 id 가 겹치므로
            // 별도의 Id 를 준다. 목록을 여기서 열지 않는 것은 tidy_drop 의 sizing/invisible 가드.
            egui::UiBuilder::new()
                .id(egui::Id::new("hz-tidy-measure-filter-bar"))
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min))
                .sizing_pass()
                .invisible(),
        );
        child.set_clip_rect(rect);
        child.horizontal_wrapped(|ui| {
            // horizontal_wrapped 가 부모 Id 를 안 이어 받으면 auto-id 가 실제 줄/목록과 겹칠 수 있다.
            ui.push_id("hz-tidy-measure-filter-bar-inner", |ui| sort_filter_bar(ui, w, p));
        });
        child.min_size().y.max(24.0)
    })
}

fn all_chip(ui: &mut egui::Ui, p: &Palette, on: bool) -> egui::Response {
    let label = t!("전체");
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size), p.text));
    let w = 8.0 + 14.0 + 4.0 + galley.size().x + 8.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 24.0), Sense::click());
    let resp = widgets::named(resp, &label);
    paint_drop_bg(ui, p, rect, resp.hovered() || resp.has_focus(), on, false);
    if ui.is_rect_visible(rect) {
        let ir = egui::Rect::from_center_size(egui::pos2(rect.left() + 8.0 + 7.0, rect.center().y), egui::vec2(14.0, 14.0));
        paint_tidy_glyph(ui.painter(), ir, TidyGlyph::All, if on { p.accent } else { p.text }, p.accent);
        let tp = egui::pos2(rect.left() + 8.0 + 14.0 + 4.0, rect.center().y - galley.size().y * 0.5);
        ui.painter().galley(tp, galley, p.text);
    }
    resp
}

fn paint_drop_bg(ui: &egui::Ui, p: &Palette, rect: egui::Rect, hot: bool, on: bool, open: bool) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let cr = CornerRadius::same(6);
    let painter = ui.painter();
    if on || open {
        painter.rect_filled(rect, cr, p.accent_soft);
    } else if hot {
        painter.rect_filled(rect, cr, p.hover);
    } else {
        painter.rect_filled(rect, cr, p.button);
        painter.rect_stroke(rect, cr, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    }
    if open {
        painter.rect_stroke(rect, cr, Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
    }
}

fn tidy_drop(
    ui: &mut egui::Ui,
    p: &Palette,
    key: &str,
    label: &str,
    tip: &str,
    glyph: TidyGlyph,
    on: bool,
    force_open: bool,
    add: impl FnOnce(&mut egui::Ui),
) {
    let id = egui::Id::new(("hz-tidy-drop", key));
    let open = egui::Popup::is_id_open(ui.ctx(), id) || force_open;
    let icon_s = 14.0;
    let caret = 10.0;
    let h = 24.0;
    let galley = ui.fonts_mut(|f| {
        f.layout_no_wrap(label.to_string(), egui::FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size), p.text)
    });
    let width = 8.0 + icon_s + 4.0 + galley.size().x + 6.0 + caret + 6.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, h), Sense::click());
    let resp = widgets::named(resp, tip);
    if resp.hovered() {
        resp.request_focus();
    }
    paint_drop_bg(ui, p, rect, resp.hovered() || resp.has_focus(), on, open);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let mut x = rect.left() + 8.0;
        let ir = egui::Rect::from_center_size(egui::pos2(x + icon_s * 0.5, rect.center().y), egui::vec2(icon_s, icon_s));
        paint_tidy_glyph(painter, ir, glyph, if on || open { p.accent } else { p.text }, p.accent);
        x += icon_s + 4.0;
        let tp = egui::pos2(x, rect.center().y - galley.size().y * 0.5);
        painter.galley(tp, galley, p.text);
        paint_drop_caret(painter, egui::pos2(rect.right() - 8.0, rect.center().y + 0.5), if on || open { p.accent } else { p.subtext });
    }
    // 열고 닫기는 Popup::menu 가 단추 클릭을 처리함. 여기서 한 번 더 토글하면 바로 닫힌다.
    // 목록 id 는 전역이라, 높이 측정 패스(또는 창의 sizing pass)에서 같은 Popup::menu 를
    // 한 번 더 돌리면 창 왼쪽 위에 잔상이 생기고 "Second use of widget ID" 가 뜬다.
    // 단추 폭만 재면 되므로 실제 패스에서만 목록을 연다.
    // 대화상자 본문·아래줄·걸러 보기 줄 높이 재기는 화면 밖(-10000) 자식에서 돌아간다.
    // 안쪽 Ui 는 sizing/invisible/clip 이 안 이어질 수 있어, 단추 자리와 측정 깃발로 목록을 막는다.
    let offscreen_measure = widgets::is_measuring_offscreen()
        || ui.max_rect().min.x < -5000.0 || ui.clip_rect().min.x < -5000.0
        || rect.min.x < -5000.0 || rect.min.y < -5000.0;
    if offscreen_measure || ui.is_sizing_pass() || !ui.is_visible() {
        return;
    }
    let was_open = egui::Popup::is_id_open(ui.ctx(), id);
    if force_open {
        egui::Popup::open_id(ui.ctx(), id);
    }
    let key_opened = !force_open
        && resp.has_focus()
        && !was_open
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter));
    if key_opened {
        // 이미 열린 목록에서는 Space·Enter 가 항목을 고르도록 두고, 닫기만 하지 않음
        egui::Popup::open_id(ui.ctx(), id);
    }
    let just_opened = !was_open && (egui::Popup::is_id_open(ui.ctx(), id) || force_open);
    ui.ctx().memory_mut(|m| {
        m.data.insert_temp(id.with("just-opened"), just_opened);
        if just_opened {
            m.data.insert_temp(id.with("hi"), 0usize);
        }
    });
    let _ = egui::Popup::menu(&resp).id(id).show(add);
    // 단추가 포커스를 가진 채 Space·Enter 를 누르면 위에서 목록을 연 뒤, Popup::menu 가 같은 키를 누름으로 보고 다시 닫는다.
    // 키보드로 연 목록이 그 때문에 닫혔으면 다시 연다.
    if key_opened && !egui::Popup::is_id_open(ui.ctx(), id) {
        egui::Popup::open_id(ui.ctx(), id);
    }
}


impl App {
    /// 도구 막대 [압축 파일 정리]
    pub(super) fn open_tidy(&mut self) {
        if self.tidy.is_none() {
            self.tidy = Some(TidyWin::new());
        }
        self.tidy_shown = true;
        diag::record("tidy_open", &[]);
    }

    /// 도구 ▸ 압축 속 파일 찾기: 정리 창을 열고, 아직 안 찾았으면 찾기부터 시작, 다 찾으면 찾기 칸에 커서
    pub(super) fn open_tidy_find(&mut self) {
        self.open_tidy();
        if let Some(w) = self.tidy.as_mut() {
            w.want_find = true;
            if w.stage == Stage::Start && !w.roots.is_empty() {
                w.start_checked();
            }
        }
    }

    /// 탐색기 「이 폴더에서 해바라기씨 찾기」: 그 폴더만, 깊이 제한 없이
    pub(super) fn open_ctx_tidy_find(&mut self, paths: Vec<std::path::PathBuf>) {
        use td::ctxfind::{Start, start_kind};
        self.open_tidy();
        let Some(w) = self.tidy.as_mut() else { return };
        w.roots.clear();
        w.unlimited_depth = true;
        w.want_find = true;
        let mut refused = false;
        for p in paths {
            if p.as_os_str().is_empty() {
                continue;
            }
            match start_kind(&p, &w.protect) {
                Start::RefuseWindows => refused = true,
                Start::Ready | Start::Ask(_) => {
                    if !w.roots.iter().any(|r| r.path == p) {
                        let label = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
                        w.roots.push(Root { path: p, label, on: true });
                    }
                }
            }
        }
        if w.roots.is_empty() {
            self.tidy = None;
            self.tidy_shown = false;
            self.error(t!("윈도우 폴더는 안전을 위해 찾을 수 없어요"), String::new());
            return;
        }
        if refused {
            self.error(t!("윈도우 폴더는 안전을 위해 찾을 수 없어요"), String::new());
        }
        if let Some(w) = self.tidy.as_mut() {
            w.start_checked();
        }
    }

    pub(super) fn tidy_window(&mut self, ctx: &egui::Context, p: &Palette) {
        // 세부 조정은 상세 모드에서만 (다른 모드는 늘 기본값)
        let expert = self.settings.mode == hamsooni_zip::settings::UiMode::Expert;
        td::set_tune(if expert { self.settings.tidy_tune } else { td::Tune::default() });
        let net_block = self.settings.net_delete_block;
        let usb_block = self.settings.usb_delete_block;
        let Some(w) = self.tidy.as_mut() else { return };
        w.net_block = net_block;
        w.usb_block = usb_block;
        w.poll();
        if (w.running() || w.find.busy()) && !w.frozen {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if w.search_flip_until.is_some_and(|t| Instant::now() < t) {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        self.tidy_release_sent();
        if !self.tidy_shown {
            return;
        }
        let busy = self.job.is_some();
        let mut open = true;
        let mut close = false;
        let mut open_arch: Option<(PathBuf, Option<String>)> = None;
        let mut pick_folder = false;
        let mut help = false;
        let title = t!("압축 파일 정리");
        // 짧은 화면에서도 창 전체를 스크롤하지 않음. 본문만 스크롤하고 아래 단추는 고정
        widgets::dialog(ctx, title, 1040.0).open(&mut open).show(ctx, |ui| {
            let Some(w) = self.tidy.as_mut() else { return };
            match w.stage {
                Stage::Start => {
                    let can = !busy && w.roots.iter().any(|r| r.on);
                    let mut start = false;
                    widgets::dialog_scroll_footer(
                        ui,
                        |ui| {
                            ui.horizontal(|ui| {
                                search_hamster(ui, 64.0);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(t!("압축 파일 정리")).size(18.0).strong());
                                    ui.label(RichText::new(t!("쌓여 있는 압축 파일을 찾아서 무엇이 들었는지 알려 드려요.")).color(p.subtext));
                                });
                            });
                            ui.add_space(8.0);
                            ui.label(RichText::new(t!("찾을 곳")).strong());
                            for r in &mut w.roots {
                                let net = if platform::is_network_path(&r.path) { format!(" {}", t!("🌐 네트워크")) } else { String::new() };
                                widgets::check(ui, &mut r.on, widgets::path_rich(format!("{} — {}{net}", r.label, r.path.display())));
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(t!("+ 폴더 더하기")).clicked() {
                                    pick_folder = true;
                                }
                            });
                            // NAS·서버 폴더 (\\서버\공유, 연결된 드라이브)
                            ui.horizontal_wrapped(|ui| {
                                let r = ui.add(egui::TextEdit::singleline(&mut w.net_text).hint_text(widgets::path_rich(t!("네트워크 폴더 (예: {a0})", a0 = r"\\NAS\backup"))).font(widgets::path_font_id(ui)).desired_width(380.0));
                                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if ui.button(t!("+ 네트워크 폴더")).clicked() || enter {
                                    let s = std::mem::take(&mut w.net_text);
                                    w.add_network_root(&s);
                                }
                            });
                            if w.roots.iter().any(|r| r.on && platform::is_network_path(&r.path)) {
                                ui.label(RichText::new(t!("네트워크 폴더는 느릴 수 있어요. 연결이 끊긴 곳은 건너뛰고 개수를 알려 드려요. 언제든 멈출 수 있어요")).small().color(p.subtext));
                            }
                            if let Some(m) = &w.add_msg {
                                ui.label(widgets::rich_for_maybe_path(m).color(p.danger));
                            }
                            ui.add_space(6.0);
                            ui.horizontal_top(|ui| {
                                ui.label(RichText::new(t!("고른 것만 휴지통으로 보내요")).small().color(p.subtext));
                                widgets::info_mark(ui, t!("이름과 크기만 보고, 지우는 것은 고른 것만 휴지통으로 보내요. 찾은 목록은 어디에도 저장하지 않아요"));
                            });
                            if busy {
                                ui.label(RichText::new(t!("다른 작업이 끝난 뒤에 찾을 수 있어요")).color(p.subtext));
                            }
                        },
                        |ui| {
                            let a = widgets::dialog_actions(ui, widgets::MainBtn::PrimaryIf(t!("찾기 시작"), can), &[(t!("? 도움말"), true)], Some(t!("닫기")));
                            start = a.main;
                            help = a.extra == Some(0);
                            close = a.cancel;
                        },
                    );
                    if start {
                        w.start_checked();
                    }
                }
                Stage::Searching | Stage::Done => {
                    Self::tidy_results(ui, w, p, busy, &mut open_arch, &mut close);
                }
            }
        });
        if pick_folder {
            if let Some(d) = super::nativedlg::FileDialog::new().set_title(t!("찾을 폴더 고르기")).pick_folder() {
                if let Some(w) = self.tidy.as_mut() {
                    w.add_root(d);
                }
            }
        }
        if help {
            self.open_help(Some("tidy"));
        }
        if let Some((a, c)) = self.tidy.as_mut().and_then(|w| w.want_compare.take()) {
            self.open_compare(a, c);
        }
        if let Some(which) = self.tidy.as_mut().and_then(|w| w.want_index_old.take()) {
            // 찾기 아래 줄에서 누르면 고른 것이 없는 채로 (사용자가 직접 고름), 한 줄의 메뉴에서 누르면 그 한 줄만 골라 둠
            let rows = self.tidy.as_ref().map(|w| w.rows.clone()).unwrap_or_default();
            self.open_indexold_from_rows(&rows, &which.0, which.1);
        }
        self.tidy_ask_window(ctx, p);
        if let Some((a, entry)) = open_arch {
            self.tidy_shown = false;
            // plan2 1 + 위치로 가기 — 그 압축 파일을 열고 그 파일이 있는 폴더로 가서 골라 둠 (정리 창은 숨김: 메뉴에서 다시 열면 결과 그대로)
            match entry {
                Some(e) => {
                    diag::record("tidy_find_goto", &[]);
                    self.goto_entry(ctx, a, e);
                }
                None => self.open_path(ctx, a),
            }
        }
        if !open || close {
            if let Some(w) = self.tidy.as_mut() {
                w.stop();
            }
            self.tidy = None;
            self.tidy_shown = false;
        }
    }

    fn tidy_results(ui: &mut egui::Ui, w: &mut TidyWin, p: &Palette, busy: bool, open_arch: &mut Option<(PathBuf, Option<String>)>, close: &mut bool) {
        apply_tidy_ui_preview(w);
        // 찾기 칸이 없는 화면(검색 중·작은 창)에서만 예전 포커스·글자 커서를 놓는다
        let compact = ui.ctx().content_rect().height() <= TIDY_COMPACT_H;
        if w.stage != Stage::Done || compact {
            let find_id = egui::Id::new(FIND_TEXT_ID);
            ui.ctx().memory_mut(|m| {
                if m.focused() == Some(find_id) {
                    m.surrender_focus(find_id);
                }
            });
        }
        let searching = w.stage == Stage::Searching;
        let live = w.gone.iter().filter(|g| !**g).count();
        let total: u64 = w.live().map(|(_, r)| r.size).sum();
        let foot_id = ui.id().with("tidy-results-foot");
        // 아래 단추
        let foot_h = widgets::measure_footer(ui, |ui| {
            Self::tidy_buttons(ui, w, p, busy, searching, live, total, close);
        });
        ui.ctx().data_mut(|d| d.insert_temp(foot_id, foot_h));
        let body_line = ui.fonts_mut(|f| f.row_height(&egui::TextStyle::Body.resolve(ui.style())));
        let small_line = ui.fonts_mut(|f| f.row_height(&egui::TextStyle::Small.resolve(ui.style())));
        let gap_y = ui.spacing().item_spacing.y;
        let two_line = body_line + 2.0 + small_line * 2.0;
        let normal_row = body_line + 2.0 + small_line;
        let min_table = TIDY_TABLE_HEAD + TIDY_CARD_TOP + TIDY_CARD_BOTTOM + two_line + 2.0 * normal_row + 2.0 * gap_y;
        let min_two = TIDY_TABLE_HEAD + TIDY_CARD_TOP + TIDY_CARD_BOTTOM + 2.0 * two_line + 2.0 * gap_y + 8.0;
        let table_need = min_table.max(min_two);
        let reserve = (foot_h + ui.spacing().item_spacing.y * 2.0 + 2.0).max(32.0);
        widgets::dialog_body_reserve_ex(ui, reserve, false, |ui| {
        // 상태 줄
        let tight = ui.ctx().content_rect().height() <= TIDY_MIN_WIN_H;
        let face = if tight { 22.0 } else if compact { 28.0 } else { 40.0 };
        ui.horizontal(|ui| {
            if searching {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(face, face), Sense::hover());
                let t = if w.frozen { 0.4 } else { ui.input(|i| i.time) };
                wheel::paint(ui.painter(), rect.center(), face * 0.5, t, p);
            } else if live == 0 {
                search_hamster(ui, face);
            } else {
                widgets::hamster(ui, face);
            }
            ui.vertical(|ui| {
                use hamsooni_zip::tone::{plain, say, Moment};
                let finding = w.find.active();
                let (fd, ft) = w.find.progress;
                let (m, info) = if finding && w.find.stats.is_none() {
                    (Moment::Searching, format!("{} · {}", t!("압축 파일 {a0}/{a1}개 살펴봄", a0 = fd, a1 = ft), w.find.eta.line(fd as u64, ft as u64)))
                } else if finding && w.find.hits.iter().all(|h| w.gone[h.row]) {
                    (Moment::SearchEmpty, t!("압축 파일 {a0}개를 살펴봤어요", a0 = ft))
                } else if finding {
                    let n = w.find.hits.iter().filter(|h| !w.gone[h.row]).count();
                    let archives = w.find.hits.iter().filter(|h| !w.gone[h.row]).map(|h| h.row).collect::<BTreeSet<_>>().len();
                    (Moment::Found(n), t!("압축 파일 {a0}개에서", a0 = archives))
                } else if searching {
                    // 폴더를 다 돌기 전에는 전체 개수를 몰라 지난 시간만, 판정이 남았으면 판정 진행과 남은 시간
                    let (judged, rows) = (w.summarized as u64, w.rows.len() as u64);
                    let tail = if rows > 0 && judged < rows { format!("{} · {}", t!("확인 {a0}/{a1}", a0 = judged, a1 = rows), w.scan_eta.line(judged, rows)) } else { w.scan_eta.line(judged, 0) };
                    (Moment::TidySearching, format!("{} · {}", t!("압축 파일 {a0}개 찾음 · {a1} 폴더 보는 중", a0 = live, a1 = root_label(w, w.cur_root)), tail))
                } else if live == 0 && w.outcome.is_none() {
                    (Moment::TidyEmpty, t!("압축 파일 0개").to_string())
                } else {
                    (Moment::TidyFound(live, human_size(total)), t!("압축 파일 {a0}개 · {a1}", a0 = live, a1 = human_size(total)))
                };
                // 화면 읽기 프로그램에는 평범한 말
                let speak = plain(&m);
                let title_size = if tight { 15.0 } else { 16.0 };
                let show_scope = searching && !finding;
                if tight {
                    ui.horizontal(|ui| {
                        let info_w = if show_scope { 40.0 } else { 22.0 };
                        let tw = (ui.available_width() - info_w - ui.spacing().item_spacing.x).max(40.0);
                        ui.set_max_width(tw + info_w + ui.spacing().item_spacing.x);
                        let r = ui.add(egui::Label::new(RichText::new(say(&m)).size(title_size).strong()).truncate().selectable(false));
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &speak));
                        r.on_hover_text(say(&m));
                        ui.add(egui::Label::new(RichText::new("ⓘ").small().color(p.subtext)).selectable(false).sense(Sense::hover())).on_hover_text(&info);
                        if show_scope {
                            tidy_scope_mark(ui);
                        }
                    });
                } else {
                    let r = ui.add(egui::Label::new(RichText::new(say(&m)).size(title_size).strong()).selectable(false));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &speak));
                    // 이 줄은 작은 글자(+ⓘ)뿐이다. horizontal 은 만들 때 바깥 interact_size.y(테마 30점)로 줄 높이를 잡아,
                    // 안에서 바꾸면 늦는다. 바깥에서 작은 글자 줄 높이로 맞춰야 release 의 그냥 label 과 같은 높이가 된다
                    // (예전엔 찾은 뒤 이 줄이 6.5점 커져 걸러 보기 줄이 아래로 밀렸음).
                    ui.scope(|ui| {
                        let h = ui.fonts_mut(|f| f.row_height(&egui::TextStyle::Small.resolve(ui.style())));
                        ui.spacing_mut().interact_size.y = h;
                        ui.horizontal(|ui| {
                            if show_scope {
                                ui.spacing_mut().button_padding.y = 0.0;
                            }
                            let info_font = egui::TextStyle::Small.resolve(ui.style());
                            let mark_w = if show_scope { 18.0 } else { 0.0 };
                            let info_w = (ui.available_width() - mark_w - if show_scope { ui.spacing().item_spacing.x } else { 0.0 }).max(1.0);
                            let info_rows = if compact { 1 } else { 2 };
                            let mut meas = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), info_font.clone(), p.subtext).size().x);
                            let (info_shown, info_cut) = wrap_detail_at_words(&info, info_rows, info_w, &mut meas);
                            let info_l = egui::Label::new(RichText::new(&info_shown).small().color(p.subtext)).selectable(false);
                            let resp = ui.add(info_l);
                            if info_cut || info_shown != info {
                                resp.on_hover_text(&info);
                            }
                            if show_scope {
                                tidy_scope_mark(ui);
                            }
                        });
                    });
                }
            });
        });
        // 형식·정렬·찾기
        // 걸러 보기 드롭다운 줄은 extras 밖에 그려지므로, 표 두 줄 자리를 빼 둘 때 이 높이도 함께 뺀다.
        let filter_bar_h = if !w.find.active() {
            24.0 + ui.spacing().item_spacing.y
        } else {
            0.0
        };
        let extras_h = {
            let left = (ui.clip_rect().bottom() - ui.cursor().top()).max(0.0);
            let left = if compact {
                left
            } else {
                let screen_bottom = ui.ctx().content_rect().shrink(12.0).bottom() - ui.spacing().window_margin.bottomf();
                left.min((screen_bottom - ui.cursor().top()).max(0.0))
            };
            // 짧은 화면은 안내 줄을 접어 표 두 줄을 남긴다.
            if compact {
                0.0
            } else if left.is_finite() {
                (left - table_need - filter_bar_h).max(0.0)
            } else {
                88.0
            }
        };
        if extras_h >= (small_line + 4.0) {
            egui::ScrollArea::vertical()
                .id_salt("tidy-results-head")
                .max_height(extras_h)
                .min_scrolled_height(0.0)
                .auto_shrink([false, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| {
                let finding = w.find.active();
                if let Some(st) = w.find.stats.as_ref().filter(|_| finding) {
                    if st.too_many {
                        ui.label(RichText::new(t!("너무 많아요. 낱말을 더 넣어 주세요 (1,000개까지만 보여 드려요)")).small().color(p.subtext));
                    }
                    if st.index_locked > 0 {
                        ui.label(RichText::new(t!("목차가 잠겨 있어요")).small().color(p.subtext));
                    }
                    if st.locked > 0 {
                        ui.label(RichText::new(t!("암호 때문에 못 본 압축 파일 {a0}개", a0 = st.locked)).small().color(p.subtext));
                    }
                    if st.nested > 0 {
                        ui.label(RichText::new(t!("압축 파일 안의 압축 파일은 보지 않았어요")).small().color(p.subtext));
                    }
                    if st.cloud > 0 {
                        ui.label(RichText::new(t!("클라우드에만 있는 {a0}개는 건너뛰었어요", a0 = st.cloud)).small().color(p.subtext));
                    }
                    if st.failed > 0 {
                        ui.label(RichText::new(t!("열 수 없는 파일 {a0}개는 건너뛰었어요", a0 = st.failed)).small().color(p.subtext));
                    }
                    if !st.plain_rows.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(t!("목차가 없는 압축 파일 {a0}개", a0 = st.plain_rows.len())).small().color(p.subtext));
                            if ui.small_button(t!("목차 넣기…")).on_hover_text(t!("고른 파일에만 목차를 넣어요. 누르면 어느 파일에 넣을지 고르는 창이 열려요")).clicked() {
                                w.want_index_old = Some((st.plain_rows.clone(), false));
                            }
                        });
                    }
                }
                if let Some(s) = w.stats.filter(|_| !finding) {
                    if s.unreadable > 0 {
                        ui.label(RichText::new(t!("열 수 없는 파일 {a0}개는 건너뛰었어요", a0 = s.unreadable)).small().color(p.subtext));
                    }
                    if s.truncated {
                        ui.label(RichText::new(t!("너무 많아서 5,000개까지만 보여 드려요")).small().color(p.subtext));
                    }
                }
                if let Some(o) = w.outcome {
                    if w.work.is_none() {
                        let line = t!("휴지통으로 보냈어요: {a0}개 ({a1}) / 내용이 달라서 그대로 뒀어요: {a2}개 / 보내지 못했어요: {a3}개", a0 = o.sent, a1 = human_size(o.sent_bytes), a2 = o.kept, a3 = o.failed);
                        let hint = t!("휴지통을 비워야 디스크 공간이 늘어나요. 되돌리려면 휴지통에서 복원하세요");
                        if ui.ctx().content_rect().height() <= TIDY_COMPACT_H {
                            ui.add(egui::Label::new(RichText::new(&line).small().strong()).truncate()).on_hover_text(format!("{line}\n{hint}"));
                        } else {
                            egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(line).strong());
                                ui.label(RichText::new(hint).small().color(p.subtext));
                            });
                        }
                    }
                }
                if let Some(wk) = &mut w.work {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::ProgressBar::new(if wk.total == 0 { 0.0 } else { wk.done as f32 / wk.total as f32 }).desired_width(260.0).text(format!("{} / {}", wk.done, wk.total)));
                        if ui.button(t!("멈추기")).clicked() {
                            wk.ctl.cancel();
                        }
                        let line = wk.eta.line(wk.done as u64, wk.total as u64);
                        ui.label(RichText::new(line).small().color(p.subtext));
                    });
                }
                if !compact && !w.find.active() {
                    let counts = w.fmt_counts();
                    if counts.len() > 1 || counts.iter().any(|(f, _, _)| *f != td::Fmt::Zip) {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (i, (f, n, b)) in counts.iter().enumerate() {
                                if i > 0 {
                                    ui.label(RichText::new("·").small().color(p.subtext));
                                }
                                let on = w.filter == TFilter::Fmt(*f);
                                let txt = t!("{a0} {a1}개 {a2}", a0 = f.label(), a1 = n, a2 = human_size(*b));
                                if ui.selectable_label(on, RichText::new(txt).small()).on_hover_text(t!("이 형식만 보기")).clicked() {
                                    w.filter = if on { TFilter::All } else { TFilter::Fmt(*f) };
                                }
                            }
                        });
                    }
                }
            });
        }
        if !w.find.active() {
            // 짧은 화면에서 드롭다운 줄이 표 둘째 줄을 밀어내지 않게, 남은 칸이 부족하면 줄을 접는다.
            let left = (ui.clip_rect().bottom() - ui.cursor().top()).max(0.0);
            let one_line = body_line + 2.0 + small_line;
            let min_rows = TIDY_TABLE_HEAD + TIDY_CARD_TOP + 6.0 + 2.0 * one_line + 2.0 * gap_y + 8.0;
            // 410점 이하라도 표 두 줄 자리가 남으면 걸러 보기 줄을 보여 준다.
            // 줄이 접히며 높이가 커져 둘째 줄을 밀어내면, 한 줄짜리 「고르기」만 남긴다.
            let pick_h = 24.0 + ui.spacing().item_spacing.y;
            let bar_h = if left >= min_rows + pick_h + 4.0 {
                measure_sort_filter_bar_h(ui, w, p)
            } else {
                filter_bar_h
            };
            w.pick_in_footer = false;
            if left >= min_rows + bar_h + 4.0 {
                ui.horizontal_wrapped(|ui| {
                    sort_filter_bar(ui, w, p);
                });
            } else if left >= min_rows + pick_h + 4.0 {
                ui.horizontal(|ui| {
                    let open_key = std::env::var("HZ_UI_TIDY_OPEN").ok().unwrap_or_default();
                    tidy_pick_drop(ui, w, p, &open_key);
                });
            } else {
                w.pick_in_footer = true;
            }
        }
        if !compact && w.stage == Stage::Done {
            ui.horizontal(|ui| {
                let clear = 28.0;
                let gap = ui.spacing().item_spacing.x;
                let field_w = (ui.available_width() - clear - gap).clamp(80.0, 380.0);
                let r = ui.add(egui::TextEdit::singleline(&mut w.find.text).id(egui::Id::new(FIND_TEXT_ID)).hint_text(t!("압축 파일 속 파일 이름으로 찾기")).desired_width(field_w));
                let r = widgets::named_input(r, t!("압축 파일 속 파일 이름으로 찾기"));
                if std::mem::take(&mut w.want_find) {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && w.find.active() && !w.find.hits.is_empty() {
                    w.find.go = true;
                }
                if r.changed() {
                    if w.find.text.trim().is_empty() {
                        w.find.clear();
                    } else {
                        w.find.edited = Some(Instant::now());
                    }
                }
                if !w.find.text.is_empty() && widgets::named(ui.button("×"), t!("찾기 지우기")).on_hover_text(t!("찾기 지우기")).clicked() {
                    w.find.text.clear();
                    w.find.clear();
                }
            });
            ui.label(RichText::new(t!("예: 보고서 2024 · *.pdf")).small().color(p.subtext));
        }
        // 표: 제목·정렬·찾기 아래부터 본문 아래(단추 자리 위)까지를 씀.
        // 짧은 화면은 예전처럼 본문 클립 남은 높이를 써서 두 줄·아래 단추가 잘리지 않게 한다.
        // 큰 화면은 본문 클립이 가짜로 길거나 본창이 더 크면 본창 높이를 써서 창이 같이 커지게 한다.
        // (이미 dialog_body_reserve_ex 안이므로 reserve 를 다시 빼지 않는다)
        let clip_remain = (ui.clip_rect().bottom() - ui.cursor().top()).max(0.0);
        let table_band = if compact {
            let remain = if clip_remain.is_finite() && clip_remain > 0.0 && clip_remain < 800.0 { clip_remain } else { min_table };
            remain.max(min_two)
        } else {
            let screen_bottom = ui.ctx().content_rect().shrink(12.0).bottom()
                - ui.spacing().window_margin.bottomf();
            let screen_remain = (screen_bottom - ui.cursor().top()).max(0.0);
            let sane = |v: f32| v.is_finite() && v > 0.0 && v < 4000.0;
            if sane(clip_remain) && clip_remain < 800.0 {
                if sane(screen_remain) && screen_remain > clip_remain + 16.0 { screen_remain } else { clip_remain }
            } else if sane(screen_remain) {
                screen_remain.max(min_table)
            } else {
                min_table
            }
        };
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), table_band), egui::Layout::top_down(egui::Align::Min), |ui| {
            if w.find.active() {
                Self::tidy_find_table(ui, w, p, open_arch);
            } else {
                Self::tidy_table(ui, w, p, open_arch);
            }
        });
        });
        ui.separator();
        widgets::measured_footer(ui, foot_id, |ui| {
            Self::tidy_buttons(ui, w, p, busy, searching, live, total, close);
        });
    }

    /// plan2 1 + 찾은 파일 목록. 줄마다 [종류 아이콘] 파일 이름(크게, 맞은 곳 강조) / 압축 파일 속 폴더(작고 흐리게) · 압축 파일 이름 · [위치로 가기].
    /// 위치로 가기 = 단추 · 줄 두 번 누르기 · ↑↓ 로 고른 뒤 Enter → 그 압축 파일을 본 창에 열고 그 폴더로 가서 그 파일을 골라 둠 (이 창은 숨김)
    fn tidy_find_table(ui: &mut egui::Ui, w: &mut TidyWin, p: &Palette, open_arch: &mut Option<(PathBuf, Option<String>)>) {
        let table_h = ui.available_height().max(72.0);
        let hits: Vec<td::search::Hit> = w.find.hits.iter().filter(|h| !w.gone[h.row]).cloned().collect();
        let mut index_one: Option<usize> = None;
        // 목차 넣기는 찾기가 끝난 뒤 「목차 없이 읽은 ZIP·7Z·RAR」 줄에만 (목차 ZIP의 이름 일치·TAR 등은 빼기)
        let plain_rows: Vec<usize> = w.find.stats.as_ref().map(|s| s.plain_rows.clone()).unwrap_or_default();
        // ↑↓ (찾기 칸에 있거나 아무 데도 없을 때): 고른 줄 옮기기
        let ctx = ui.ctx().clone();
        let focus_ok = ctx.memory(|m| m.focused().is_none_or(|f| f == egui::Id::new(FIND_TEXT_ID)));
        if focus_ok && !hits.is_empty() {
            let n = hits.len();
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                w.find.cur = Some(w.find.cur.map_or(0, |c| (c + 1).min(n - 1)));
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                w.find.cur = Some(w.find.cur.map_or(0, |c| c.saturating_sub(1)));
            }
            if w.find.cur.is_some() && ctx.memory(|m| m.focused().is_none()) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                w.find.go = true;
            }
        }
        if let Some(c) = w.find.cur {
            if c >= hits.len() {
                w.find.cur = None;
            }
        }
        if std::mem::take(&mut w.find.go) {
            if let Some(h) = hits.get(w.find.cur.unwrap_or(0)) {
                let inner = (h.kind == td::search::HitKind::Entry).then(|| h.entry.clone());
                *open_arch = Some((w.rows[h.row].path.clone(), inner));
            }
        }
        let go_label = t!("위치로 가기");
        let small = egui::TextStyle::Small.resolve(ui.style());
        let go_w = ui.fonts_mut(|f| f.layout_no_wrap(go_label.to_string(), egui::TextStyle::Button.resolve(ui.style()), egui::Color32::WHITE).size().x) + ui.spacing().button_padding.x * 2.0 + 10.0;
        let scroll_to = w.find.cur;
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(12)).inner_margin(Margin { left: 6, right: 6, top: 6, bottom: 12 }).show(ui, |ui| {
            ui.set_height(table_h - 14.0);
            #[cfg(test)]
            LAST_TIDY_CARD.with(|c| *c.borrow_mut() = ui.max_rect().intersect(ui.clip_rect()));
            ui.set_width(ui.available_width());
            // 좁은 창(최소 560점)에서 표가 창 밖으로 나가지 않게 칸 최소 폭을 남은 폭에 맞춘다
            let rest = ui.available_width() - 30.0 - go_w - ui.spacing().item_spacing.x * 6.0 - 12.0;
            let find_folder_min = (rest * 0.25).clamp(40.0, 90.0);
            let find_name_min = (rest - find_folder_min).clamp(60.0, 180.0);
            let mut tb = TableBuilder::new(ui)
                .id_salt("tidy-find")
                .striped(true)
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .min_scrolled_height(60.0)
                .max_scroll_height(table_h - 50.0)
                .column(Column::exact(30.0))
                .column(Column::remainder().at_least(find_name_min).clip(true))
                .column(Column::initial(190.0_f32.min(find_folder_min * 2.0)).at_least(find_folder_min).clip(true))
                .column(Column::exact(go_w));
            if let Some(c) = scroll_to {
                tb = tb.scroll_to_row(c, None);
            }
            tb.header(24.0, |mut h| {
                h.col(|_| {});
                h.col(|ui| {
                    ui.label(RichText::new(t!("이름")).strong().color(p.subtext));
                });
                h.col(|ui| {
                    ui.label(RichText::new(t!("압축 파일")).strong().color(p.subtext));
                });
                h.col(|_| {});
            })
            .body(|body| {
                body.rows(44.0, hits.len(), |mut row| {
                    let i = row.index();
                    let h = &hits[i];
                    let r = &w.rows[h.row];
                    row.set_selected(w.find.cur == Some(i));
                    let (dir, name) = match h.entry.trim_end_matches('/').rsplit_once('/') {
                        Some((d, n)) => (d.to_string(), n.to_string()),
                        None => (String::new(), h.entry.trim_end_matches('/').to_string()),
                    };
                    let name_at = h.entry.trim_end_matches('/').len() - name.len();
                    let is_dir = h.entry.ends_with('/');
                    row.col(|ui| {
                        widgets::file_icon(ui, is_dir, &hamsooni_zip::browse::ext_of(&name), &name);
                    });
                    row.col(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let body_f = egui::TextStyle::Body.resolve(ui.style());
                            let plain = egui::TextFormat { font_id: body_f.clone(), color: p.text, ..Default::default() };
                            let strong = egui::TextFormat { font_id: body_f, color: p.accent, underline: Stroke::new(1.0, p.accent), ..Default::default() };
                            let mut job = marked_job(&name, name_at, &h.marks, &plain, &strong);
                            job.wrap = egui::text::TextWrapping { max_width: ui.available_width(), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                            ui.add(egui::Label::new(job).selectable(false)).on_hover_text(&h.entry);
                            if !dir.is_empty() {
                                let dim = egui::TextFormat { font_id: small.clone(), color: p.subtext, ..Default::default() };
                                let dim_mark = egui::TextFormat { font_id: small.clone(), color: p.accent, ..Default::default() };
                                let mut job = marked_job(&dir, 0, &h.marks, &dim, &dim_mark);
                                job.wrap = egui::text::TextWrapping { max_width: ui.available_width(), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                                ui.add(egui::Label::new(job).selectable(false));
                            }
                        });
                    });
                    row.col(|ui| {
                        ui.horizontal(|ui| {
                            // 배지·목차를 먼저 자리를 잡아, 좁은 창에서 이름이 줄고 배지는 잘리지 않게
                            let note = w.find.row_notes.get(&h.row);
                            let badge_text = note.map(|n| match n {
                                td::search::SearchNote::Encrypted => t!("암호 있음"),
                                td::search::SearchNote::NamesLocked => t!("이름 잠김"),
                                td::search::SearchNote::Broken => t!("열 수 없어요"),
                            });
                            let gap = ui.spacing().item_spacing.x;
                            let mut reserve = 0.0;
                            if h.indexed {
                                reserve += ui.fonts_mut(|f| f.layout_no_wrap(t!("목차 있음").to_string(), small.clone(), p.subtext).size().x) + gap;
                            }
                            if let Some(text) = badge_text {
                                let tw = ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), small.clone(), p.subtext).size().x);
                                reserve += tw + 14.0 + gap;
                            }
                            let name_w = (ui.available_width() - reserve).max(16.0);
                            ui.allocate_ui_with_layout(egui::vec2(name_w, ui.available_height()), Layout::left_to_right(Align::Center), |ui| {
                                widgets::filename_label(ui, &r.name(), |s| RichText::new(s).color(p.subtext), true)
                                    .on_hover_text(widgets::path_rich(r.path.display().to_string()));
                            });
                            if h.indexed {
                                ui.label(RichText::new(t!("목차 있음")).small().color(p.subtext));
                            }
                            if let Some(n) = note {
                                match n {
                                    td::search::SearchNote::Encrypted => badge(ui, t!("암호 있음"), p.stripe, p.subtext),
                                    td::search::SearchNote::NamesLocked => badge_tip(ui, t!("이름 잠김"), Some(t!("이름도 잠겨 있어 안은 못 봤어요")), p.stripe, p.subtext),
                                    td::search::SearchNote::Broken => badge(ui, t!("열 수 없어요"), p.stripe, p.subtext),
                                }
                            }
                        });
                    });
                    let mut go = false;
                    row.col(|ui| {
                        let b = widgets::named(ui.small_button(go_label), &format!("{go_label}: {name}"));
                        if b.on_hover_text(t!("이 압축 파일을 열고 이 파일이 있는 폴더로 가서 골라 둬요")).clicked() {
                            go = true;
                        }
                    });
                    let resp = row.response();
                    if resp.clicked() {
                        w.find.cur = Some(i);
                    }
                    // 탐색기는 사용자가 고를 때만 (오른쪽 클릭 메뉴) — 기본은 늘 햄순이 본 창
                    resp.context_menu(|ui| {
                        if ui.button(go_label).clicked() {
                            go = true;
                        }
                        if ui.button(t!("탐색기에서 폴더 열기")).on_hover_text(t!("이 압축 파일이 있는 폴더를 탐색기로 열고 압축 파일을 골라 둬요")).clicked() {
                            platform::reveal_in_file_manager(&r.path);
                        }
                        if plain_rows.binary_search(&h.row).is_ok() && ui.button(t!("이 압축 파일에 목차 넣기…")).on_hover_text(t!("목차가 든 새 ZIP을 옆에 만들어요. 원본은 그대로예요")).clicked() {
                            index_one = Some(h.row);
                        }
                    });
                    if go || resp.double_clicked() {
                        let inner = (h.kind == td::search::HitKind::Entry).then(|| h.entry.clone());
                        *open_arch = Some((r.path.clone(), inner));
                    }
                });
            });
        });
        if let Some(i) = index_one {
            w.want_index_old = Some((vec![i], true));
        }
    }

    fn tidy_table(ui: &mut egui::Ui, w: &mut TidyWin, p: &Palette, open_arch: &mut Option<(PathBuf, Option<String>)>) {
        let view = w.view();
        // 아래 단추는 고정되어 있으므로, 남은 본문 높이만큼만 표를 씀.
        // 큰 화면에서는 칸을 키워 창이 같이 커지게 하고, 줄이 지금 클립 밖으로 나가지 않게 보이는 높이는 클립에 맞춘다.
        let compact = ui.ctx().content_rect().height() <= TIDY_COMPACT_H;
        let clip_h = (ui.clip_rect().bottom() - ui.cursor().top()).max(0.0);
        let alloc_h = ui.available_height().max(72.0);
        let table_h = if compact {
            // 클립보다 큰 값을 쓰면 두 줄 요약이 들어간다고 착각하고, 실제 카드는 클립에서 잘린다.
            (if clip_h.is_finite() && clip_h > 8.0 && clip_h < 4000.0 { clip_h } else { alloc_h }).max(72.0)
        } else if clip_h.is_finite() && clip_h > 8.0 && clip_h < 4000.0 {
            clip_h.max(72.0)
        } else {
            alloc_h
        };
        // 본문 세로 막대는 dialog_body_reserve_ex 에서 숨긴다 (표 폭이 줄어 이름이 … 로 잘리지 않게).
        let fill_h = if compact { table_h } else { alloc_h.max(table_h) };
        let card_bottom = if compact { 6.0 } else { TIDY_CARD_BOTTOM };
        let card_margin = Margin { left: 6, right: 6, top: 6, bottom: if compact { 6 } else { 12 } };
        let inner_avail_plan = (table_h - TIDY_CARD_TOP - card_bottom - TIDY_TABLE_HEAD).max(0.0);
        let inner_fill = (fill_h - TIDY_CARD_TOP - card_bottom - TIDY_TABLE_HEAD).max(0.0);
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(12)).inner_margin(card_margin).show(ui, |ui| {
            // 짧은 화면에서 8점을 또 빼면 둘째 줄 요약이 카드 아래로 2점 넘어간다.
            ui.set_max_height(if compact { table_h.max(64.0) } else { (table_h - 8.0).max(64.0) });
            let body = egui::TextStyle::Body.resolve(ui.style());
            let tw = |s: String| ui.fonts_mut(|f| f.layout_no_wrap(s, body.clone(), egui::Color32::WHITE).size().x);
            let mut w_size = [t!("크기").to_string(), "1023.9 MB".into()].into_iter().map(&tw).fold(0.0f32, f32::max) + 16.0;
            let small = egui::TextStyle::Small.resolve(ui.style());
            let sw = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), small.clone(), egui::Color32::WHITE).size().x);
            // 상태 칸 폭
            let w_status = [t!("풀어 둔 폴더가 있어요"), t!("풀어 둔 폴더가 있는 것 같아요"), t!("⚠ 프로그램 폴더"), t!("클라우드"), t!("암호"), t!("암호 있음")]
                .into_iter()
                .map(sw)
                .chain([sw(&t!("같은 파일 {a0}개 · 남길 것", a0 = 3)), sw(t!("상태"))])
                .fold(0.0f32, f32::max)
                + 40.0;
            let w_date_need = [t!("날짜").to_string(), "2026-12-31 23:59".into(), t!("{a0}개월 전", a0 = 11)].into_iter().map(&tw).fold(0.0f32, f32::max) + 16.0;
            let folder_head = tw(t!("위치").to_string()) + 16.0;
            // 좁은 창(최소 560점): 상태 칸은 한 줄 배지가 들어가게 최소 폭을 남기고, 이름·폴더 칸의 최소 폭을 남은 폭에 맞춘다 (창이 화면 밖으로 넘치지 않게)
            // 위치 제목(예: 「Расположение」)이 칸보다 길면 다른 칸을 조금 줄여 제목이 … 로 줄여지지 않게
            let avail = ui.available_width();
            let spacing = ui.spacing().item_spacing.x * 6.0;
            let mark_need = sw("ⓘ").max(sw("!")) + 8.0;
            let long_badge = [t!("풀어 둔 폴더가 있어요"), t!("풀어 둔 폴더가 있는 것 같아요")].into_iter().map(sw).fold(0.0f32, f32::max);
            // 배지 안쪽 여백(6+6)과 ⓘ 옆 간격을 포함해, 긴 FolderOnly 문구가 … 로 줄여지지 않게
            let badge_need = long_badge + 24.0 + mark_need;
            // 지금 보이는 줄의 배지만 바닥으로 둔다. 아래쪽 FolderOnly 폭을 미리 빼면
            // 853에서 첫 줄 사진 요약(「카메라 사진으로 보여요」)이 … 로 줄여진다.
            let status_floor = {
                let take = if compact { 3usize } else { view.len() };
                let mut floor = 90.0f32;
                for &i in view.iter().take(take) {
                    let r = &w.rows[i];
                    let mut need = 0.0f32;
                    match r.live_judge() {
                        Judge::Extracted { .. } => {
                            need = need.max(sw(&t!("풀어 둔 폴더가 있어요")) + 24.0 + mark_need);
                        }
                        Judge::FolderOnly { .. } => {
                            need = need.max(sw(&t!("풀어 둔 폴더가 있는 것 같아요")) + 24.0 + mark_need);
                        }
                        Judge::None => {}
                    }
                    if let Some(g) = r.dup {
                        let n = w.dup_n.get(&g).copied().unwrap_or(2);
                        let s = if r.keep {
                            t!("같은 파일 {a0}개 · 남길 것", a0 = n)
                        } else {
                            t!("같은 파일 {a0}개", a0 = n)
                        };
                        need = need.max(sw(&s) + 24.0);
                    }
                    if r.summary.as_ref().is_some_and(|s| s.content_locked) || r.note == Some(Note::NamesHidden) {
                        need = need.max(sw(&t!("암호")) + 24.0);
                    }
                    if r.cloud {
                        need = need.max(sw(&t!("클라우드")) + 24.0);
                    }
                    if r.program_dir || r.guarded {
                        need = need.max(sw(&t!("⚠ 프로그램 폴더")) + 24.0);
                    }
                    floor = floor.max(need);
                }
                floor.min(badge_need.max(90.0))
            };
            let status_cap = (avail * 0.50).max(status_floor);
            let mut w_status = w_status.max(status_floor).min(status_cap);
            let mut w_date = w_date_need;
            let mut rest = avail - 26.0 - w_status - w_size - w_date - spacing;
            if rest < folder_head + 60.0 {
                let floor = status_floor;
                let give = (folder_head + 60.0 - rest).min((w_status - floor).max(0.0));
                w_status -= give;
                rest += give;
            }
            if rest < folder_head + 60.0 {
                let give = (folder_head + 60.0 - rest).min((w_date - 50.0).max(0.0));
                w_date -= give;
                rest += give;
            }
            let name_min = (rest - folder_head).clamp(60.0, 200.0);
            let folder_min = folder_head.max(40.0).min((rest - 60.0).max(folder_head.min(rest).max(40.0)));
            let loc_icon = 30.0 + 4.0 + 8.0;
            let path_fid = widgets::path_font_id(ui);
            let loc_name_w = view.iter().map(|&i| {
                let full = w.rows[i].path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                let dir = full.rsplit(['/', '\\']).find(|c| !c.is_empty()).unwrap_or(&full);
                ui.fonts_mut(|f| f.layout_no_wrap(dir.to_string(), path_fid.clone(), egui::Color32::WHITE).size().x)
            }).fold(0.0f32, f32::max);
            let folder_need = (loc_icon + loc_name_w).max(folder_min);
            let mut folder_col = folder_min.max(150.0_f32.min(folder_min.max(rest * 0.4)));
            if folder_need > folder_col {
                let bump = (folder_need - folder_col).min(8.0).min((rest - name_min - folder_col).max(0.0));
                folder_col += bump;
            }
            let cell_line = |r: &TRow| -> String {
                match (&r.summary, r.note) {
                    (Some(s), _) => {
                        let mut l = summary_line(s);
                        if let Some(g) = s.guess {
                            l = format!("{l} — {}", guess_text(g));
                        }
                        l
                    }
                    (None, Some(n)) => note_text(n),
                    (None, None) => t!("살펴보는 중…").into(),
                }
            };

            // 이름 칸 폭은 TableBuilder 와 같게 잰다 (스크롤 막대 + 칸 사이 간격 5개).
            // 요약 갤리는 그 폭으로 한 번만 짜서, 줄 높이와 그리는 데 같이 쓴다.
            let table_avail = ui.available_rect_before_wrap().width() - ui.spacing().scroll.allocated_width();
            let gap = ui.spacing().item_spacing.x;
            // name_min 으로 올리면 칸 합이 표를 넘어 가로 막대가 생기고, 짧은 화면에서 둘째 줄이 숨는다.
            let mut name_col = (table_avail - 26.0 - w_status - w_size - w_date - folder_col - gap * 5.0).max(1.0);
            let size_min = view
                .iter()
                .map(|&i| tw(human_size(w.rows[i].size)))
                .chain(std::iter::once(tw(t!("크기").to_string())))
                .fold(50.0f32, f32::max)
                + 4.0;
            let meas_small = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), small.clone(), egui::Color32::WHITE).size().x);
            let mut guess_need = 0.0f32;
            for &i in &view {
                let line = cell_line(&w.rows[i]);
                let Some((_, post)) = line.rsplit_once(" — ") else { continue };
                // 요약을 두 줄로 쓸 때 둘째 줄은 추측 문구 전체다. 문구만 두 줄에 넣는 폭으로 재면
                // 날짜·크기와 한 줄에 겹쳐 「On dirait…」처럼 잘린다.
                guess_need = guess_need.max(meas_small(post) + 4.0);
            }
            if guess_need > name_col {
                let mut want = guess_need - name_col;
                let take = want.min((folder_col - folder_min).max(0.0));
                folder_col -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_status - status_floor).max(0.0));
                w_status -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_date - 50.0).max(0.0));
                w_date -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_size - size_min).max(0.0));
                w_size -= take;
                name_col += take;
                want -= take;
                // 853·큰 글자에서 사진 요약이 들어가게, 위치 제목 글자 폭까지만 칸을 더 줄인다.
                if want > 0.5 && ui.ctx().content_rect().width() >= 700.0 {
                    let hard = (folder_head - 16.0).max(40.0);
                    let take = want.min((folder_col - hard).max(0.0));
                    folder_col -= take;
                    name_col += take;
                }
            }
            // 짧은 화면(560)에서 이름 칸 바닥을 높인다. 예전에는 de·ru처럼 배지·위치 제목이
            // 길 때 이름이 「…z」 정도로만 남아 읽을 수 없었다. 위치 칸은 아이콘만 남겨도 되고,
            // 상태 배지 최소 폭과 이름 칸이 상태 칸을 넘지 않는 조건은 그대로 둔다.
            // 표가 실제로 좁은지로 본다. content_rect 가 시험·창 크기와 어긋나면 560에서도 바닥 60을 쓰게 된다.
            let tight_w = table_avail < 700.0;
            let name_floor = if tight_w { 100.0 } else { 60.0 };
            let folder_hard = if tight_w { loc_icon.max(40.0) } else { folder_min };
            let date_hard = if tight_w { 32.0 } else { 50.0 };
            let size_hard = if tight_w { 32.0 } else { size_min };
            // 짧은 이름(「회사 자료.7z」, 「큰 자료.7z.001」 등)이 853에서 그대로 들어가게.
            // 큰 글자에서는 이름 폭이 220점을 넘어도, 조각 안내를 붙인 짧은 이름은 칸이 필요함.
            // 560처럼 정말 좁을 때는 배지 폭을 지키느라 이름은 줄일 수 있다.
            let mut short_name_need = 0.0f32;
            for &i in &view {
                let r = &w.rows[i];
                let n = r.name();
                if n.contains('/') || n.contains('\\') || n.chars().count() > 24 {
                    continue;
                }
                let mut need = ui.fonts_mut(|f| f.layout_no_wrap(n.to_string(), body.clone(), egui::Color32::WHITE).size().x);
                if r.parts.len() > 1 {
                    let extra = format!("  {}", t!("(조각 {a0}개)", a0 = r.parts.len()));
                    need += ui.fonts_mut(|f| f.layout_no_wrap(extra, body.clone(), egui::Color32::WHITE).size().x);
                }
                short_name_need = short_name_need.max(need + 4.0);
            }
            if short_name_need > name_col && ui.ctx().content_rect().width() >= 700.0 {
                let mut want = short_name_need - name_col;
                let take = want.min((folder_col - folder_min).max(0.0));
                folder_col -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_date - 50.0).max(0.0));
                w_date -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_status - status_floor).max(0.0));
                w_status -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_size - size_min).max(0.0));
                w_size -= take;
                name_col += take;
                want -= take;
                if want > 0.5 {
                    let hard = (folder_head - 16.0).max(40.0);
                    let take = want.min((folder_col - hard).max(0.0));
                    folder_col -= take;
                    name_col += take;
                }
            }
            if name_col < name_floor {
                let mut want = name_floor - name_col;
                let take = want.min((folder_col - folder_hard).max(0.0));
                folder_col -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_date - date_hard).max(0.0));
                w_date -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_size - size_hard).max(0.0));
                w_size -= take;
                name_col += take;
                want -= take;
                let take = want.min((w_status - status_floor).max(0.0));
                w_status -= take;
                name_col += take;
            }
            // 칸을 주고받은 뒤에도 합이 표를 넘지 않게. 이름 칸은 name_floor 아래로 다시 줄이지 않는다.
            let budget = (table_avail - gap * 5.0).max(0.0);
            let used = 26.0 + name_col + w_status + w_size + w_date + folder_col;
            if used > budget + 0.5 {
                let mut overflow = used - budget;
                let take = overflow.min((folder_col - folder_hard).max(0.0));
                folder_col -= take;
                overflow -= take;
                let take = overflow.min((w_date - date_hard).max(0.0));
                w_date -= take;
                overflow -= take;
                let take = overflow.min((w_size - size_hard).max(0.0));
                w_size -= take;
                overflow -= take;
                let take = overflow.min((w_status - status_floor).max(0.0));
                w_status -= take;
                overflow -= take;
                let take = overflow.min((name_col - name_floor).max(0.0));
                name_col -= take;
            }
            let wrap_w = name_col.max(1.0);
            let name_gap = 2.0; // 이름 칸 vertical item_spacing.y
            let body_h = ui.fonts_mut(|f| f.row_height(&body));
            let lh = ui.fonts_mut(|f| f.row_height(&small));
            let row_gap = ui.spacing().item_spacing.y;
            let two_line = body_h + name_gap + lh * 2.0;
            let two_need_2 = two_line * 2.0 + row_gap;
            // 짧은 화면에서 두 줄 요약이 '겨우 들어간다'고 보면 카드 가장자리에 2점 정도 넘친다.
            // 853×432 는 compact 이지만 tight(≤410) 는 아님. 걸러 보기 줄을 되살린 뒤
            // compact 전체에서 요약을 한 줄로 접으면 글자2 에서 「카메라 사진으로 보여요」가 사라짐.
            let sum_rows = if ui.ctx().content_rect().height() <= TIDY_MIN_WIN_H && inner_avail_plan < two_need_2 + 8.0 {
                1
            } else {
                2
            };
            let mut name_galleys: Vec<Arc<egui::Galley>> = Vec::with_capacity(view.len());
            let mut name_fulls: Vec<String> = Vec::with_capacity(view.len());
            let mut sum_galleys: Vec<Option<Arc<egui::Galley>>> = Vec::with_capacity(view.len());
            let mut row_heights: Vec<f32> = Vec::with_capacity(view.len());
            for &i in &view {
                let rr = &w.rows[i];
                let n = rr.name();
                let extra = {
                    let mut e = String::new();
                    if rr.parts.len() > 1 {
                        e.push_str("  ");
                        e.push_str(&t!("(조각 {a0}개)", a0 = rr.parts.len()));
                    }
                    if rr.receipt {
                        e.push_str("  ");
                        e.push_str(t!("📋 압축영수증 있음"));
                    }
                    e
                };
                let full = format!("{n}{extra}");
                name_fulls.push(full.clone());
                let extra_w = if extra.is_empty() {
                    0.0
                } else {
                    ui.fonts_mut(|f| f.layout_no_wrap(extra.clone(), body.clone(), p.text).size().x)
                };
                let name_w = ui.fonts_mut(|f| f.layout_no_wrap(n.to_string(), body.clone(), p.text).size().x);
                // 칸이 조금 좁아져도, 이름만으로 들어가면 이름은 그대로 두고 영수증 쪽을 줄인다.
                // (아래 줄이 커지며 본문에 세로 막대가 생기면 표 폭이 줄어, 92ee6a6 에서 들어가던
                // 「회사 자료.7z」이 「회…자료.7z」로 잘렸다.)
                let meas = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), body.clone(), p.text).size().x);
                let parts_extra = if rr.parts.len() > 1 {
                    format!("  {}", t!("(조각 {a0}개)", a0 = rr.parts.len()))
                } else {
                    String::new()
                };
                let shown = if name_w + extra_w <= wrap_w {
                    format!("{n}{extra}")
                } else if name_w + meas(&parts_extra) <= wrap_w {
                    // 이름은 그대로, 조각 안내는 줄이지 않음. 영수증만 빼요.
                    format!("{n}{parts_extra}")
                } else {
                    // 조각 안내를 남기고 이름만 줄여요.
                    let name_room = (wrap_w - meas(&parts_extra)).max(16.0);
                    format!("{}{parts_extra}", widgets::elide_filename_keep_suffix_strong(ui, &n, name_room))
                };
                let name_gy = egui::WidgetText::from(RichText::new(shown).strong()).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    wrap_w,
                    egui::TextStyle::Body,
                );
                let mut need = name_gy.size().y;
                name_galleys.push(name_gy);
                let line = cell_line(rr);
                if !line.is_empty() {
                    let mut meas = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), small.clone(), p.subtext).size().x);
                    let (shown_s, _cut) = wrap_detail_at_words(&line, sum_rows, wrap_w, &mut meas);
                    let mut job = egui::text::LayoutJob::single_section(shown_s, egui::TextFormat { font_id: small.clone(), color: p.subtext, ..Default::default() });
                    job.wrap = egui::text::TextWrapping { max_width: wrap_w, max_rows: sum_rows, break_anywhere: false, overflow_character: Some('…') };
                    let gy = ui.fonts_mut(|f| f.layout_job(job));
                    need += name_gap + gy.size().y;
                    sum_galleys.push(Some(gy));
                } else {
                    sum_galleys.push(None);
                }
                let mut badge_h = 0.0f32;
                let mut badges = 0usize;
                match &rr.live_judge() {
                    Judge::Extracted { .. } | Judge::FolderOnly { .. } => badges += 1,
                    Judge::None => {}
                }
                if rr.dup.is_some() { badges += 1; }
                if rr.summary.as_ref().is_some_and(|s| s.content_locked) || rr.note == Some(Note::NamesHidden) { badges += 1; }
                if rr.cloud { badges += 1; }
                if rr.program_dir || rr.guarded { badges += 1; }
                if rr.sched.is_some() { badges += 1; }
                if badges > 0 {
                    badge_h = if badges == 1 {
                        lh + 2.0
                    } else {
                        // ! + 풀어 둔 폴더 + ⚠ 프로그램 폴더 두 줄이 반만 보이지 않게
                        badges as f32 * (lh + 8.0) + 2.0 * (badges.saturating_sub(1) as f32) + 4.0
                    };
                }
                let date_h = body_h + 1.0 + lh;
                row_heights.push(need.max(badge_h).max(date_h).max(24.0));
            }
            let gap = ui.spacing().item_spacing.y;
            let inner_avail = inner_avail_plan;
            let mut fit = 0.0f32;
            for (i, h) in row_heights.iter().copied().enumerate() {
                let next = fit + h + if i > 0 { gap } else { 0.0 };
                let slack = if i == 0 { 0.5 } else { 2.0 };
                if next > inner_avail - slack {
                    break;
                }
                fit = next;
            }
            // 보이는 줄은 끝까지 들어가게 맞춘다. 큰 화면의 카드는 남은 칸을 채운다.
            let scroll_h = if fit > 0.0 { fit } else { inner_avail.max(72.0) };
            let body_h = if compact {
                (TIDY_TABLE_HEAD + scroll_h).max(64.0)
            } else {
                (TIDY_TABLE_HEAD + inner_fill.max(inner_avail).max(scroll_h)).max(64.0)
            };
            ui.set_min_height(body_h);
            ui.set_max_height(body_h);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), body_h), Layout::top_down(Align::Min), |ui| {
            ui.set_min_height(body_h);
            ui.set_max_height(body_h);
            TableBuilder::new(ui)
                .id_salt("tidy-tbl-v2")
                .striped(true)
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Min))
                .min_scrolled_height(scroll_h)
                .max_scroll_height(scroll_h)
                .column(Column::exact(26.0))
                .column(Column::exact(name_col).clip(true))
                .column(Column::exact(w_status))
                .column(Column::exact(w_size))
                .column(Column::exact(w_date))
                .column(Column::exact(folder_col).clip(true))
                .header(24.0, |mut h| {
                    h.col(|_| {});
                    h.col(|ui| {
                        ui.label(RichText::new(t!("이름 · 든 것")).strong().color(p.subtext));
                    });
                    h.col(|ui| {
                        ui.label(RichText::new(t!("상태")).strong().color(p.subtext));
                    });
                    h.col(|ui| {
                        ui.label(RichText::new(t!("크기")).strong().color(p.subtext));
                    });
                    h.col(|ui| {
                        ui.label(RichText::new(t!("날짜")).strong().color(p.subtext));
                    });
                    h.col(|ui| {
                        ui.label(RichText::new(t!("위치")).strong().color(p.subtext));
                    });
                })
                .body(|body| {
                    #[cfg(test)]
                    LAST_TIDY_ROWS.with(|v| v.borrow_mut().clear());
                    body.heterogeneous_rows(row_heights.iter().copied(), |mut row| {

                        let row_i = row.index();
                        let i = view[row_i];
                        let r = &w.rows[i];
                        let name = r.name();
                        let mut on = w.checked.contains(&i);
                        let mut check_r = egui::Rect::NOTHING;
                        let mut name_r = egui::Rect::NOTHING;
                        let mut sum_r: Option<egui::Rect> = None;
                        let mut status_r = egui::Rect::NOTHING;
                        let mut size_r = egui::Rect::NOTHING;
                        let mut date_r = egui::Rect::NOTHING;
                        let mut loc_r = egui::Rect::NOTHING;
                        #[cfg(test)]
                        let mut loc_icon_r = egui::Rect::NOTHING;
                        #[cfg(test)]
                        let mut loc_text_r = egui::Rect::NOTHING;
                        #[cfg(test)]
                        let mut row_cell = egui::Rect::NOTHING;
                        row.col(|ui| {
                            #[cfg(test)]
                            { row_cell = row_cell.union(ui.max_rect()); }
                            let resp = widgets::check(ui, &mut on, "");
                            let label = t!("고르기: {a0}", a0 = name);
                            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, &label));
                            check_r = resp.rect;
                        });
                        row.col(|ui| {
                            // 칸의 맨 위에, 줄 높이를 잴 때 쓴 갤리 그대로 그린다.
                            #[cfg(test)]
                            { row_cell = row_cell.union(ui.max_rect()); }
                            let cell = ui.max_rect();
                            let origin = cell.left_top();
                            let name_w = cell.width().max(1.0);
                            let name_gy = name_galleys[row_i].clone();
                            let full = &name_fulls[row_i];
                            let shown = name_gy.text().to_string();
                            // 갤리가 칸보다 넓어도 상태 칸 위로 넘치지 않게
                            let nsz = name_gy.size();
                            let mut resp = ui.put(
                                egui::Rect::from_min_size(origin, egui::vec2(nsz.x.min(name_w), nsz.y)),
                                egui::Label::new(name_gy.clone()).selectable(false).sense(egui::Sense::hover()),
                            );
                            if shown != *full {
                                resp = resp.on_hover_text(full);
                            }
                            name_r = resp.rect.intersect(cell);
                            if let Some(gy) = sum_galleys[row_i].clone() {
                                let sum_pos = egui::pos2(origin.x, origin.y + name_gy.size().y + name_gap);
                                let full_s = cell_line(r);
                                let shown_s = gy.text().to_string();
                                let gsz = gy.size();
                                let mut lab = ui.put(
                                    egui::Rect::from_min_size(sum_pos, egui::vec2(gsz.x.min(name_w), gsz.y)),
                                    egui::Label::new(gy.clone()).selectable(false).sense(egui::Sense::hover()),
                                );
                                if shown_s.replace('\n', "") != full_s.replace('\n', "") || gy.elided {
                                    lab = lab.on_hover_text(&full_s);
                                }
                                sum_r = Some(lab.rect);
                            }
                        });
                        row.col(|ui| {
                            #[cfg(test)]
                            { row_cell = row_cell.union(ui.max_rect()); }
                            // 배지 (글자로도 읽힘). 한 줄만, 칸이 좁으면 … 과 툴팁.
                            // 한 줄에 하나씩 (가로로 이으면 좁은 칸에서 잘림)
                            status_r = ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(3.0, 2.0);
                                let shown = r.live_judge();
                                match &shown {
                                    Judge::Extracted { folder, files } => {
                                        ui.horizontal(|ui| {
                                            badge(ui, t!("풀어 둔 폴더가 있어요"), p.ok, egui::Color32::WHITE);
                                            tidy_reason_mark(ui, p, false, folder, *files, i);
                                        });
                                    }
                                    Judge::FolderOnly { folder, files } => {
                                        ui.horizontal(|ui| {
                                            badge(ui, t!("풀어 둔 폴더가 있는 것 같아요"), p.stripe, p.subtext);
                                            tidy_reason_mark(ui, p, true, folder, *files, i);
                                        });
                                    }
                                    Judge::None => {}
                                }
                                if let Some(g) = r.dup {
                                    let n = w.dup_n.get(&g).copied().unwrap_or(2);
                                    badge(ui, &if r.keep { t!("같은 파일 {a0}개 · 남길 것", a0 = n) } else { t!("같은 파일 {a0}개", a0 = n) }, egui::Color32::from_rgb(70, 120, 220), egui::Color32::WHITE);
                                }
                                if r.summary.as_ref().is_some_and(|s| s.content_locked) || r.note == Some(Note::NamesHidden) {
                                    badge(ui, t!("암호 있음"), p.stripe, p.subtext);
                                }
                                if r.cloud {
                                    badge(ui, t!("클라우드"), p.stripe, p.subtext);
                                }
                                if r.program_dir || r.guarded {
                                    badge(ui, t!("⚠ 프로그램 폴더"), p.stripe, p.danger);
                                }
                                if let Some(n) = &r.sched {
                                    // ⓘ 폭을 뺀 나머지로 배지를 한 줄에 두고, 길면 … 로 줄임
                                    ui.horizontal(|ui| {
                                        let mark = ui.fonts_mut(|f| f.layout_no_wrap("ⓘ".into(), egui::TextStyle::Small.resolve(ui.style()), egui::Color32::WHITE).size().x) + ui.spacing().item_spacing.x + 4.0;
                                        ui.allocate_ui_with_layout(egui::vec2((ui.available_width() - mark).max(32.0), ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                                            badge(ui, &t!("예약 백업({a0})", a0 = n), p.stripe, p.subtext);
                                        });
                                        widgets::info_mark(ui, t!("파일 이름이 저장된 예약의 이름 모양과 같으면 표시해요. 찾는 동안에만 이름을 비교하고, 따로 기록하거나 계속 지켜보지 않아요. 이름만 같은 다른 파일도 표시될 수 있어요"));
                                    });
                                }
                            }).response.rect;
                        });
                        row.col(|ui| {
                            #[cfg(test)]
                            { row_cell = row_cell.union(ui.max_rect()); }
                            size_r = ui.add(egui::Label::new(human_size(r.size)).selectable(false)).rect;
                        });
                        row.col(|ui| {
                            #[cfg(test)]
                            { row_cell = row_cell.union(ui.max_rect()); }
                            let (exact, rel) = date_texts(r.modified);
                            date_r = ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                if !exact.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(exact).color(p.subtext)).selectable(false));
                                }
                                if !rel.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(rel).small().color(p.subtext)).selectable(false));
                                }
                            }).response.rect;
                        });
                        row.col(|ui| {
                            #[cfg(test)]
                            { row_cell = row_cell.union(ui.max_rect()); }
                            let full = r.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                            let dir = full.rsplit(['/', '\\']).find(|c| !c.is_empty()).unwrap_or(&full).to_string();
                            // 📁 는 경로 글꼴(hz-path)에 글자가 없어 □ 로 보인다. 그린 폴더 아이콘 + 이름만 경로 글꼴로.
                            let inner = ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                #[cfg(test)]
                                let icon_min = ui.cursor().min;
                                widgets::file_icon(ui, true, "", &dir);
                                #[cfg(test)]
                                {
                                    loc_icon_r = egui::Rect::from_min_size(icon_min, egui::vec2(30.0, 20.0));
                                }
                                // 남은 폭은 이름 칸에만 적용. 가로 Ui 전체에 set_max_width 하면
                                // 이름이 폴더 아이콘 아래(주황 바탕)로 줄바꿈된다.
                                ui.scope(|ui| {
                                    ui.set_max_width(ui.available_width().max(8.0));
                                    let r = ui.add(egui::Label::new(widgets::path_rich(&dir).color(p.subtext)).truncate().selectable(false));
                                    #[cfg(test)]
                                    {
                                        loc_text_r = r.rect;
                                    }
                                    let _ = r;
                                });
                            });
                            let b = inner.response.interact(egui::Sense::click()).on_hover_text(widgets::path_rich(&full));
                            if b.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if b.clicked() {
                                platform::reveal_in_file_manager(&r.path);
                            }
                            loc_r = b.rect;
                        });
                        let resp = row.response();
                        #[cfg(test)]
                        LAST_TIDY_ROWS.with(|v| v.borrow_mut().push(TidyRowGeom {
                            i,
                            // row.response() 는 이전 프레임 자리를 돌려줄 수 있어, 이번 프레임에 그린 칸을 줄 높이로 쓴다.
                            row: if row_cell.is_finite() && row_cell.height() > 0.0 { row_cell } else { resp.rect },
                            check: check_r,
                            name: name_r,
                            sum: sum_r,
                            status: status_r,
                            size: size_r,
                            date: date_r,
                            loc: loc_r,
                            loc_icon: loc_icon_r,
                            loc_text: loc_text_r,
                        }));
                        if resp.double_clicked() {
                            *open_arch = Some((r.path.clone(), None));
                        }
                        if on != w.checked.contains(&i) {
                            if on {
                                w.checked.insert(i);
                            } else {
                                w.checked.remove(&i);
                            }
                        }
                    });
                });
            });
            #[cfg(test)]
            LAST_TIDY_CARD.with(|c| *c.borrow_mut() = ui.min_rect().intersect(ui.clip_rect()));
        });
    }

    fn tidy_buttons(ui: &mut egui::Ui, w: &mut TidyWin, p: &Palette, busy: bool, searching: bool, live: usize, total: u64, close: &mut bool) {
        // 아래 단추들 (mockup/tidy-footer-regroup-20261129: 한 줄, 숨은 스크롤 없음, 「닫기」는 오른쪽)
        let ctx = ui.ctx().clone();
        let running = w.running();
        let mut announce = None;
        let n_checked = w.checked.len();
        ui.add_space(4.0);
        #[cfg(test)]
        LAST_TIDY_FOOTER.with(|v| v.borrow_mut().clear());
        let blocked = w.search_flip_blocked();
        let close_s = t!("닫기").to_string();
        let label = if searching { t!("멈추기") } else { t!("다시 찾기") };
        let full = t!("고른 것 휴지통으로 ({a0}개)", a0 = n_checked).to_string();
        let pick_s = t!("고르기").to_string();
        let meas_btn = |ui: &mut egui::Ui, s: &str| {
            let font = egui::TextStyle::Body.resolve(ui.style());
            let tw = ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), font, egui::Color32::WHITE).size().x);
            tw + ui.spacing().button_padding.x * 2.0 + 4.0
        };
        let clip_right = ui.clip_rect().max.x;
        let left_x = ui.next_widget_position().x;
        let avail = (clip_right - left_x).max(0.0);
        let fit = |ui: &mut egui::Ui| {
            let gap = ui.spacing().item_spacing.x;
            let mut need = meas_btn(ui, label)
                + meas_btn(ui, t!("비교"))
                + meas_btn(ui, &full)
                + meas_btn(ui, &close_s)
                + gap * 3.0;
            if w.pick_in_footer {
                need += meas_btn(ui, &pick_s) + 12.0 + gap;
            }
            need <= avail
        };
        // 한 줄에 들어갈 때는 보통 패딩·간격을 유지하고, 넘칠 때만 줄인다 (de·ru).
        if !fit(ui) {
            ui.spacing_mut().button_padding.x = 4.0;
            ui.spacing_mut().item_spacing.x = 2.0;
        }
        if !fit(ui) {
            ui.spacing_mut().button_padding.x = 2.0;
            ui.spacing_mut().item_spacing.x = 1.0;
        }
        let close_w = meas_btn(ui, &close_s);
        let add_left = |ui: &mut egui::Ui, w: &mut TidyWin| {
            let enabled = if searching { !blocked } else { !running && !busy && !blocked };
            let r = crate::widgets::add_enabled(ui, enabled, egui::Button::new(RichText::new(label.to_string())));
            #[cfg(test)]
            LAST_TIDY_FOOTER.with(|v| v.borrow_mut().push(r.rect));
            if r.clicked() {
                if searching {
                    w.stop();
                } else {
                    w.start();
                }
            }
            let r = crate::widgets::add_enabled(ui, n_checked == 2, egui::Button::new(RichText::new(t!("비교").to_string())));
            let r = r.on_hover_text(t!("두 압축 파일에 든 것이 무엇이 다른지 보여 줘요"));
            #[cfg(test)]
            LAST_TIDY_FOOTER.with(|v| v.borrow_mut().push(r.rect));
            if r.clicked() {
                let mut it = w.checked.iter();
                if let (Some(a), Some(c)) = (it.next(), it.next()) {
                    w.want_compare = Some((w.rows[*a].path.clone(), w.rows[*c].path.clone()));
                }
            }
            let r = crate::widgets::add_enabled(ui, !running && !busy && n_checked > 0, egui::Button::new(RichText::new(&full)));
            let r = if n_checked == 0 {
                r.on_disabled_hover_text(t!("먼저 지울 파일에 체크해 주세요"))
            } else if busy {
                r.on_disabled_hover_text(t!("다른 작업이 끝난 뒤에 휴지통으로 보낼 수 있어요"))
            } else {
                r.on_hover_text(&full)
            };
            #[cfg(test)]
            LAST_TIDY_FOOTER.with(|v| v.borrow_mut().push(r.rect));
            if r.clicked() {
                w.ask_selected();
            }
            if w.pick_in_footer {
                let open_key = std::env::var("HZ_UI_TIDY_OPEN").ok().unwrap_or_default();
                tidy_pick_drop(ui, w, p, &open_key);
            }
        };
        // 같은 줄에 두고 남는 칸을 「닫기」 앞에 넣어 오른쪽 끝에 둔다. right_to_left 는 대화 창 안 4000점 칸에서 창이 커질 수 있어 쓰지 않음.
        // 남은 칸은 available_width(창)가 아니라 clip_rect(대화 창) 오른쪽을 본다.
        ui.horizontal(|ui| {
            add_left(ui, w);
            let gap = ui.spacing().item_spacing.x;
            let x = ui.next_widget_position().x;
            let remain = (ui.clip_rect().max.x - x).max(0.0);
            ui.add_space((remain - close_w - gap).max(0.0));
            let r = ui.add(egui::Button::new(RichText::new(t!("닫기").to_string())));
            #[cfg(test)]
            LAST_TIDY_FOOTER.with(|v| v.borrow_mut().push(r.rect));
            if r.clicked() {
                *close = true;
            }
        });

                if w.stage == Stage::Done && !w.announced {
            w.announced = true;
            announce = Some(if live == 0 { t!("압축 파일 0개").to_string() } else { t!("압축 파일 {a0}개 · {a1}", a0 = live, a1 = human_size(total)) });
        }
        // 다 찾았을 때 한 번만 화면 읽기 프로그램에 알림
        if let Some(a) = announce {
            ctx.output_mut(|o| o.events.push(egui::output::OutputEvent::ValueChanged(egui::WidgetInfo::labeled(egui::WidgetType::Label, true, a))));
        }
    }

    /// 경고·확인 창 (취소가 기본)
    fn tidy_ask_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let busy = self.job.is_some();
        let Some(w) = self.tidy.as_mut() else { return };
        if w.server_warn {
            // 서버 전체·공유 맨 위 → 한 번 묻기 (막지는 않음)
            let mut open = true;
            let (mut go, mut pick) = (false, false);
            let wide: Vec<&Root> = w.roots.iter().filter(|r| r.on && matches!(td::ctxfind::start_kind(&r.path, &w.protect), td::ctxfind::Start::Ask(_))).collect();
            let only_server = wide.iter().all(|r| matches!(td::ctxfind::start_kind(&r.path, &w.protect), td::ctxfind::Start::Ask(td::ctxfind::Wide::ServerRoot)));
            let title = if only_server { t!("서버 전체를 찾을까요?") } else { t!("이 위치를 찾을까요?") };
            let body = if only_server {
                t!("서버 전체를 찾으면 아주 오래 걸리고 네트워크에도 부담이 갈 수 있어요. 필요한 폴더만 고르는 것을 추천해요")
            } else {
                t!("이 위치는 범위가 넓어 오래 걸릴 수 있어요. 필요한 폴더만 고르는 것을 추천해요")
            };
            widgets::dialog(ctx, title, 480.0).open(&mut open).show(ctx, |ui| {
                widgets::dialog_body(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(body).strong()).wrap());
                    for r in &wide {
                        ui.label(widgets::path_rich(format!("🌐 {}", r.path.display())).small().color(p.subtext));
                    }
                    ui.label(RichText::new(t!("찾는 중에도 언제든 멈출 수 있어요")).small().color(p.subtext));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let c = ui.add(widgets::primary_button(t!("폴더 고르기")));
                        c.request_focus();
                        if c.clicked() {
                            pick = true;
                        }
                        if ui.button(t!("그래도 찾기")).clicked() {
                            go = true;
                        }
                    });
                })
            });
            if go {
                w.server_warn = false;
                w.start();
            } else if pick || !open {
                w.server_warn = false;
            }
            return;
        }
        let Some(ask) = w.ask.as_mut() else { return };
        let mut open = true;
        let mut cancel = false;
        let mut go: Option<(Vec<usize>, bool, bool)> = None;
        let mut to_confirm: Option<Vec<usize>> = None;
        let rows = &w.rows;
        let mut open_settings = false;
        match ask {
            Ask::NetBlocked => {
                // 본문 + 아래 단추 줄 (단추를 본문 안에 두면 짧은 창도 화면 높이만큼 빈 칸이 남았음)
                widgets::dialog(ctx, t!("NAS·서버 폴더 지우기 막기"), 620.0).open(&mut open).show(ctx, |ui| {
                    widgets::dialog_fit_footer(
                        ui,
                        |ui| {
                            ui.horizontal(|ui| {
                                widgets::hamster(ui, 36.0);
                                ui.add(egui::Label::new(RichText::new(t!("NAS·서버 폴더는 지우기가 막혀 있어요. 설정에서 바꾼 뒤 쓸 수 있어요")).strong()).wrap());
                            });
                            ui.label(RichText::new(t!("아무것도 지우지 않았어요")).small().color(p.subtext));
                        },
                        |ui| {
                            let a = widgets::dialog_actions_with(
                                ui,
                                widgets::MainBtn::Primary(t!("설정 열기")),
                                &[],
                                Some(t!("닫기")),
                                widgets::DialogActionOpts { focus_cancel: true, ..Default::default() },
                            );
                            if a.main {
                                open_settings = true;
                                cancel = true;
                            } else if a.cancel {
                                cancel = true;
                            }
                        },
                    )
                });
            }
            Ask::Warn { idxs, ack } => {
                let prog = idxs.iter().any(|i| rows[*i].program_dir || rows[*i].guarded);
                let sched = idxs.iter().any(|i| rows[*i].sched.is_some());
                widgets::dialog(ctx, t!("휴지통으로 보낼까요?"), 520.0).open(&mut open).show(ctx, |ui| {
                    widgets::dialog_body(ui, |ui| {
                        if prog {
                            ui.label(RichText::new(t!("⚠ 프로그램이 쓰는 파일일 수 있어요")).strong().color(p.danger));
                            ui.label(t!("고른 것 중에 프로그램 폴더 안에 있거나 읽기 전용·숨김인 압축 파일이 있어요. 프로그램이 쓰는 파일이면 지웠을 때 그 프로그램이 망가질 수 있어요"));
                            ui.add_space(4.0);
                            for i in idxs.iter().filter(|i| rows[**i].program_dir || rows[**i].guarded).take(20) {
                                ui.add(egui::Label::new(widgets::path_rich(rows[*i].path.display().to_string()).small()).wrap());
                            }
                            ui.add_space(6.0);
                        }
                        if sched {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(t!("⚠ 예약 압축이 만든 백업이에요")).strong().color(p.danger));
                                widgets::info_mark(ui, t!("파일 이름이 저장된 예약의 이름 모양과 같으면 표시해요. 찾는 동안에만 이름을 비교하고, 따로 기록하거나 계속 지켜보지 않아요. 이름만 같은 다른 파일도 표시될 수 있어요"));
                            });
                            ui.add(egui::Label::new(t!("고른 것 중에 예약 압축이 만든 백업 파일이 있어요. 지우면 그 예약의 보관본이 줄어요. 휴지통에서 꺼내면 되돌릴 수 있어요")).wrap());
                            ui.add_space(4.0);
                            for i in idxs.iter().filter(|i| rows[**i].sched.is_some()).take(20) {
                                let n = rows[*i].sched.as_deref().unwrap_or_default();
                                ui.add(egui::Label::new(widgets::path_rich(format!("{} — {}", rows[*i].path.display(), t!("예약 백업({a0})", a0 = n))).small()).wrap());
                            }
                            ui.add_space(6.0);
                        }
                        widgets::check(ui, ack, t!("알고 있어요. 그래도 휴지통으로 보낼게요"));
                        ui.add_space(6.0);
                        let a = widgets::dialog_actions(ui, widgets::MainBtn::PrimaryIf(t!("다음"), *ack), &[], Some(t!("취소")));
                        if a.main {
                            to_confirm = Some(idxs.clone());
                        }
                        if a.cancel {
                            cancel = true;
                        }
                    })
                });
            }
            Ask::Confirm { idxs, bulk_b, no_bin, bytes, net, usb, net_ok, net_typed } => {
                widgets::dialog(ctx, t!("휴지통으로 보낼까요?"), 520.0).open(&mut open).show(ctx, |ui| {
                    widgets::dialog_body(ui, |ui| {
                        ui.label(RichText::new(t!("압축 파일 {a0}개({a1})를 휴지통으로 보낼까요?", a0 = idxs.len(), a1 = human_size(*bytes))).strong());
                        // 「이미 푼 것 정리」뿐 아니라, 고른 줄 가운데 「풀어 둔 폴더가 있어요」가 있으면 내용 대조를 알린다
                        if *bulk_b || idxs.iter().any(|i| matches!(rows[*i].judge, Judge::Extracted { .. })) {
                            ui.horizontal_top(|ui| {
                                ui.label(RichText::new(t!("보내기 전에 파일 내용을 다시 대조해요")).small().color(p.subtext));
                                widgets::info_mark(ui, t!("보내기 직전에 풀린 폴더의 파일 내용을 하나씩 다시 대조해요. 하나라도 다르면 그 압축 파일은 그대로 둬요"));
                            });
                        }
                        if *no_bin > 0 {
                            ui.add(egui::Label::new(RichText::new(t!("이 중 {a0}개는 휴지통에 넣을 수 없는 곳(USB·네트워크 드라이브)이나 클라우드에만 있어서 지우지 않고 그대로 둬요", a0 = *no_bin)).color(p.subtext).strong()).wrap());
                        }
                        if *net > 0 {
                            // 네트워크 폴더는 휴지통이 없음 → 직접 켜야만 영구 삭제 (기본 꺼짐)
                            ui.add(egui::Label::new(RichText::new(t!("이 중 {a0}개는 네트워크 폴더에 있어요. 네트워크 폴더에는 휴지통이 없어서 지우면 되돌릴 수 없어요", a0 = *net)).color(p.danger).strong()).wrap());
                        }
                        if *usb > 0 {
                            // 「USB 지우기 막기」를 끈 경우만: 휴지통 없는 로컬·이동식 드라이브도 직접 켜야만 영구 삭제
                            ui.add(egui::Label::new(RichText::new(t!("이 중 {a0}개는 USB처럼 휴지통이 없는 곳에 있어요. 지우면 되돌릴 수 없어요", a0 = *usb)).color(p.danger).strong()).wrap());
                        }
                        let perm = *net + *usb;
                        if perm > 0 {
                            ui.add(egui::Label::new(t!("영구히 지워도 되면 지울 개수({a0})를 숫자로 입력해 주세요", a0 = perm)).wrap());
                            ui.horizontal_wrapped(|ui| {
                                ui.add(egui::TextEdit::singleline(net_typed).desired_width(60.0).char_limit(8).hint_text(perm.to_string()));
                                if *usb == 0 {
                                    widgets::info_mark(ui, t!("풀린 폴더와 내용이 같은 것만 지워요. 네트워크 폴더에는 휴지통이 없어서 지운 것을 되돌릴 수 없어요. 개수를 직접 입력해야 켜져요"));
                                } else {
                                    widgets::info_mark(ui, t!("풀린 폴더와 내용이 같은 것만 지워요. 휴지통이 없는 곳이라 지운 것을 되돌릴 수 없어요. 개수를 직접 입력해야 켜져요"));
                                }
                            });
                            *net_ok = net_typed.trim() == perm.to_string();
                            if !*net_ok {
                                if *usb == 0 {
                                    ui.label(RichText::new(t!("켜지 않으면 네트워크 폴더의 파일은 그대로 둬요")).small().color(p.subtext));
                                } else {
                                    ui.label(RichText::new(t!("켜지 않으면 휴지통이 없는 곳의 파일은 그대로 둬요")).small().color(p.subtext));
                                }
                            }
                        }
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                            for i in idxs.iter() {
                                let r = &rows[*i];
                                ui.add(egui::Label::new(RichText::new(format!("{} — {}", r.name(), human_size(r.size))).small()).wrap());
                            }
                        });
                        ui.add_space(6.0);
                        let ready = !busy && widgets::unlocked(ui, "tidy-send");
                        let a = widgets::dialog_actions_with(
                            ui,
                            widgets::MainBtn::PrimaryIf(t!("휴지통으로 보내기"), ready),
                            &[],
                            Some(t!("취소")),
                            widgets::DialogActionOpts {
                                main_hover: if ready { None } else { Some(t!("다른 작업이 끝난 뒤에 휴지통으로 보낼 수 있어요")) },
                                focus_cancel: true,
                                ..Default::default()
                            },
                        );
                        if a.main {
                            go = Some((idxs.clone(), *bulk_b, *net_ok));
                        }
                        if a.cancel {
                            cancel = true;
                        }
                    })
                });
            }
        }
        if !open || cancel {
            w.ask = None;
        }
        if open_settings {
            self.settings_open = true;
            self.settings_jump_tidy = true;
        }
        if let Some(idxs) = to_confirm {
            w.ask = Some(w.confirm_for(idxs, false));
        }
        if let Some((idxs, b, net_ok)) = go {
            w.ask = None;
            self.tidy_send_ex(idxs, b, net_ok);
        }
    }

    /// 휴지통으로 보내기 시작 (충돌 시험): 본 창이 작업 중이면 보내지 않는다 —
    /// 그 작업(풀기·파일 넣기·검사…)이 이 압축 파일을 쓰고 있을 수 있어서. 예전에는 작업 중에도 보내고 열린 목록을 비웠다
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn tidy_send(&mut self, idxs: Vec<usize>, bulk_b: bool) -> bool {
        self.tidy_send_ex(idxs, bulk_b, false)
    }

    pub(super) fn tidy_send_ex(&mut self, idxs: Vec<usize>, bulk_b: bool, net_ok: bool) -> bool {
        if self.job.is_some() {
            return false;
        }
        let Some(w) = self.tidy.as_mut() else { return false };
        if w.running() || idxs.iter().any(|i| *i >= w.rows.len()) {
            return false;
        }
        // 열린 목록이 보낼 파일을 잡고 있으면 먼저 놓는다
        if self.listing.as_ref().is_some_and(|l| idxs.iter().any(|i| l.parts.paths.contains(&w.rows[*i].path))) {
            self.listing = None;
            self.sel.clear();
            self.pv = None;
        }
        let Some(w) = self.tidy.as_mut() else { return false };
        w.run_ex(idxs, bulk_b, net_ok);
        true
    }

    /// 보내는 동안 본 창에서 그 압축 파일을 다시 열었으면, 보낸 뒤 목록을 놓는다 (작업 중이 아닐 때)
    fn tidy_release_sent(&mut self) {
        let (Some(w), Some(l)) = (self.tidy.as_ref(), self.listing.as_ref()) else { return };
        if self.job.is_some() {
            return;
        }
        if w.rows.iter().zip(&w.gone).any(|(r, g)| *g && l.parts.paths.contains(&r.path)) {
            self.listing = None;
            self.sel.clear();
            self.pv = None;
        }
    }
}

/// 화면 시험용 가짜 결과 줄
#[allow(clippy::too_many_arguments)]
pub(super) fn fake_row(dir: &Path, name: &str, size: u64, days_ago: u64, summary: Option<Summary>, note: Option<Note>, judge: Judge, dup: Option<u32>) -> TRow {
    TRow {
        path: dir.join(name),
        parts: vec![dir.join(name)],
        size,
        modified: Some(std::time::SystemTime::now() - Duration::from_secs(days_ago * 86_400)),
        root: dir.to_path_buf(),
        cloud: note == Some(Note::CloudOnly),
        program_dir: false,
        guarded: false,
        summary,
        note,
        judge,
        judge_base: None,
        judge_rels: Vec::new(),
        dup,
        keep: false,
        receipt: name == "회사 자료.7z",
        sched: None,
    }
}

impl TidyWin {
    /// 화면 시험용: 찾기를 마친 모습
    pub(super) fn fake_done(&mut self, rows: Vec<TRow>) {
        self.rows = rows;
        self.gone = vec![false; self.rows.len()];
        let mut groups: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, r) in self.rows.iter().enumerate() {
            if let Some(g) = r.dup {
                groups.entry(g).or_default().push(i);
            }
        }
        let mut g: Vec<Vec<usize>> = groups.into_values().collect();
        g.sort();
        self.apply_dups(g);
        self.stage = Stage::Done;
        self.stats = Some(ScanStats { unreadable: 3, truncated: false, ms: 0 });
        self.announced = true;
        self.frozen = true;
    }
    pub(super) fn fake_searching(&mut self, rows: Vec<TRow>) {
        self.fake_done(rows);
        self.stage = Stage::Searching;
        self.stats = None;
    }
}

impl App {
    /// 화면 시험 장면 (가짜 줄, 디스크는 건드리지 않음)
    pub(super) fn tidy_scene(&mut self, s: &str) {
        use hamsooni_zip::tidy::Ym;
        let mut w = TidyWin::new();
        w.set_roots(vec![(PathBuf::from("D:\\내 자료\\다운로드"), t!("다운로드").into()), (PathBuf::from("D:\\내 자료\\바탕화면"), t!("바탕화면").into()), (PathBuf::from("D:\\내 자료\\문서"), t!("문서").into())]);
        let dir = PathBuf::from("D:\\내 자료\\다운로드");
        let sum = |top: Vec<(Kind, u64)>, other: u64, from: (u16, u8), to: (u16, u8), size: u64, guess: Option<Guess>| Summary {
            top,
            other,
            single: None,
            period: Some((Ym { year: from.0, month: from.1 }, Ym { year: to.0, month: to.1 })),
            unpacked: size,
            guess,
            content_locked: false,
            files: 1,
        };
        let mut rows = vec![
            fake_row(&dir, "제주 여행 사진.zip", 2_100 << 20, 240, Some(sum(vec![(Kind::Photo, 340), (Kind::Video, 12)], 0, (2019, 3), (2019, 8), 2_300 << 20, Some(Guess::CameraPhotos))), None, Judge::Extracted { folder: dir.join("제주 여행 사진"), files: 352 }, None),
            fake_row(&dir, "회사 자료.7z", 640 << 20, 30, Some(sum(vec![(Kind::Doc, 120), (Kind::Photo, 8)], 14, (2023, 11), (2023, 11), 900 << 20, None)), None, Judge::None, Some(0)),
            fake_row(&dir, "회사 자료 (1).7z", 640 << 20, 20, Some(sum(vec![(Kind::Doc, 120), (Kind::Photo, 8)], 14, (2023, 11), (2023, 11), 900 << 20, None)), None, Judge::None, Some(0)),
            fake_row(&dir, "프로그램 설치.zip", 88 << 20, 800, Some(sum(vec![(Kind::Program, 3), (Kind::Other, 40)], 0, (2018, 1), (2021, 6), 120 << 20, Some(Guess::Installer))), None, Judge::FolderOnly { folder: dir.join("프로그램 설치"), files: 43 }, None),
            fake_row(&dir, "비밀 문서.7z", 12 << 20, 400, None, Some(Note::NamesHidden), Judge::None, None),
            fake_row(&dir, "백업.zip", 3_200 << 20, 100, None, Some(Note::CloudOnly), Judge::None, None),
            fake_row(&dir, "큰 자료.7z.001", 4_000 << 20, 60, None, Some(Note::PartsMissing { have: 4, want: 5 }), Judge::None, None),
        ];
        rows[6].parts = (1..=4).map(|i| dir.join(format!("큰 자료.7z.00{i}"))).collect();
        rows[3].program_dir = true;
        match s {
            "tidystart" | "tidynetstart" | "tidyserverwarn" => {}
            "tidysearch" => {
                let mut show = rows[..3].to_vec();
                // 찾는 중 장면은 앞 3줄만 넣음. ! 설명을 열려면 「프로그램 설치」(푼 폴더 같음) 줄이 있어야 함.
                if std::env::var("HZ_UI_TIDY_OPEN").ok().as_deref() == Some("reason-warn") {
                    show = vec![rows[3].clone(), rows[0].clone(), rows[1].clone()];
                }
                w.fake_searching(show);
                w.scan_eta = super::eta::Eta::fake(42.0, 3.0);
            }
            "tidyempty" => w.fake_done(vec![]),
            _ => w.fake_done(rows),
        }
        if s == "tidyfilter" {
            w.filter = TFilter::Extracted;
        }
        if s == "tidyformat" {
            w.filter = TFilter::Fmt(td::Fmt::SevenZ);
            w.sort = TSort::Format;
        }
        if s == "tidynetblocked" {
            w.ask = Some(Ask::NetBlocked);
        }
        if s == "tidyserverwarn" {
            let mut roots: Vec<(PathBuf, String)> = w.roots.iter().map(|r| (r.path.clone(), r.label.clone())).collect();
            roots.push((PathBuf::from(r"\\NAS"), r"\\NAS".into()));
            w.set_roots(roots);
            w.server_warn = true;
        }
        if s == "tidynetstart" {
            let mut roots: Vec<(PathBuf, String)> = w.roots.iter().map(|r| (r.path.clone(), r.label.clone())).collect();
            roots.push((PathBuf::from(r"\\NAS\백업"), r"\\NAS\백업".into()));
            w.set_roots(roots);
        }
        if s == "tidynet" {
            let mut roots: Vec<(PathBuf, String)> = w.roots.iter().map(|r| (r.path.clone(), r.label.clone())).collect();
            roots.push((PathBuf::from(r"\\NAS\백업"), r"\\NAS\백업".into()));
            w.set_roots(roots);
            let b = w.bulk_b();
            w.ask = Some(Ask::Confirm { bytes: b.iter().map(|i| w.rows[*i].size).sum(), idxs: b, bulk_b: true, no_bin: 0, net: 2, usb: 0, net_ok: false, net_typed: String::new() });
        }
        // 「USB 지우기 막기」를 끈 확인 창: USB 줄만 / NAS 줄과 섞인 경우 (켜짐은 tidyconfirm 의 「그대로 둬요」 줄)
        if s == "tidyusb" || s == "tidyusbnet" {
            let b = w.bulk_b();
            let net = usize::from(s == "tidyusbnet");
            w.ask = Some(Ask::Confirm { bytes: b.iter().map(|i| w.rows[*i].size).sum(), idxs: b, bulk_b: true, no_bin: 0, net, usb: 1, net_ok: false, net_typed: String::new() });
        }
        if s == "tidysched" {
            w.rows[1].sched = Some("회사 자료".into());
            w.checked.insert(1);
            w.ask = Some(Ask::Warn { idxs: vec![1], ack: false });
        }
        if s == "tidywarn" {
            w.checked.insert(3);
            w.ask = Some(Ask::Warn { idxs: vec![3], ack: false });
        }
        if s == "tidyconfirm" {
            let b = w.bulk_b();
            w.ask = Some(Ask::Confirm { bytes: b.iter().map(|i| w.rows[*i].size).sum(), idxs: b, bulk_b: true, no_bin: 1, net: 0, usb: 0, net_ok: false, net_typed: String::new() });
        }
        if s == "tidyresult" {
            w.gone[0] = true;
            w.outcome = Some(Outcome { sent: 21, sent_bytes: 7_600 << 20, kept: 2, failed: 0 });
        }
        if s.starts_with("tidyfind") {
            use td::search::{Hit, Stats};
            w.find.text = "보고서 2024".into();
            w.find.shown = w.find.text.clone();
            let mk = |row: usize, e: &str| {
                Hit { row, entry: e.into(), marks: td::search::Query::parse("보고서 2024").and_then(|q| q.matches(e)).unwrap_or_default(), indexed: false, kind: td::search::HitKind::Entry }
            };
            w.find.hits = vec![
                mk(1, "회사 자료/2024년/1분기/영업 실적 보고서 2024 최종 수정본 (팀장님 확인 후 다시 고친 것).hwp"),
                mk(1, "회사 자료/2024년/보고서 2024 요약.pdf"),
                mk(2, "회사 자료/2024년/보고서 2024 요약.pdf"),
            ];
            match s {
                "tidyfinding" => w.find.progress = (24, 300),
                "tidyfindnone" => {
                    w.find.hits.clear();
                    w.find.progress = (7, 7);
                    w.find.stats = Some(Stats { locked: 1, index_locked: 1, nested: 1, cloud: 1, failed: 1, plain_rows: vec![], too_many: false, hits: 0, ms: 5 });
                }
                _ => {
                    w.find.progress = (7, 7);
                    w.find.stats = Some(Stats { locked: 1, index_locked: 0, nested: 2, cloud: 1, failed: 0, plain_rows: if s == "tidyfindplain" { vec![0, 1, 2] } else { vec![] }, too_many: true, hits: 3, ms: 5 });
                    // 이름 일치 + 배지 보기 (초안 사진)
                    let name = "비밀 문서.7z";
                    w.find.hits.insert(0, Hit {
                        row: 4,
                        entry: name.into(),
                        marks: td::search::Query::parse("비밀").and_then(|q| q.matches(name)).unwrap_or_default(),
                        indexed: false,
                        kind: td::search::HitKind::Name,
                    });
                    w.find.row_notes.insert(1, td::search::SearchNote::Encrypted);
                    w.find.row_notes.insert(4, td::search::SearchNote::NamesLocked);
                }
            }
        }
        if !matches!(s, "tidystart" | "tidynetstart" | "tidyserverwarn") {
            w.cur_root = 0;
        }
        self.tidy = Some(w);
        self.tidy_shown = true;
    }
}

#[cfg(test)]
mod wrap_detail_tests {
    use super::{is_cjk_char, midword_break_at, wrap_detail_at_words};

    fn ch(s: &str) -> f32 {
        s.chars().count() as f32
    }

    #[test]
    fn wrap_detail_keeps_cyrillic_words() {
        let s = "фото: 340, видео: 12 · 3-8,201 документы: 120, фото: 8";
        let (out, cut) = wrap_detail_at_words(s, 2, 18.0, &mut ch);
        assert!(out.lines().count() <= 2, "{out:?}");
        for (a, b) in out.lines().zip(out.lines().skip(1)) {
            let a = a.trim_end().trim_end_matches('…');
            let b = b.trim_start().trim_start_matches('…');
            if let (Some(p), Some(n)) = (a.chars().last(), b.chars().next()) {
                assert!(!midword_break_at(p, n), "mid-word {a:?} / {b:?}");
            }
        }
        assert!(!out.contains("документ\nы"), "{out:?}");
        assert!(cut || out == s);
        assert!(out.contains('…') || out.chars().count() <= 36, "{out:?}");
    }

    #[test]
    fn wrap_detail_allows_cjk_between_characters() {
        let s = "文档 120 个 · 3-8,201";
        let (out, _) = wrap_detail_at_words(s, 2, 8.0, &mut ch);
        assert!(out.lines().count() <= 2, "{out:?}");
        assert!(is_cjk_char('文') && is_cjk_char('档'));
        assert!(!out.replace('…', "").contains("3-\n8"), "{out:?}");
    }

    #[test]
    fn wrap_detail_keeps_hangul_words() {
        let s = "카메라 사진으로 보여요";
        assert!(!is_cjk_char('보') && !is_cjk_char('여'));
        let (out, _) = wrap_detail_at_words(s, 2, 6.0, &mut ch);
        assert!(out.lines().count() <= 2, "{out:?}");
        assert!(!out.contains("보\n여요") && !out.contains("보여\n요"), "{out:?}");
        for (a, b) in out.lines().zip(out.lines().skip(1)) {
            if a.chars().last().is_some_and(|c| c.is_whitespace())
                || b.chars().next().is_some_and(|c| c.is_whitespace())
            {
                continue;
            }
            let a = a.trim_end().trim_end_matches('…');
            let b = b.trim_start().trim_start_matches('…');
            if let (Some(p), Some(n)) = (a.chars().last(), b.chars().next()) {
                assert!(!midword_break_at(p, n), "mid-word {a:?} / {b:?}");
            }
        }
    }

    #[test]
    fn wrap_detail_ellipsizes_a_long_word() {
        let s = "документыдокументыдокументы";
        let (out, cut) = wrap_detail_at_words(s, 2, 8.0, &mut ch);
        assert!(cut);
        assert!(out.ends_with('…'), "{out:?}");
        assert!(out.lines().count() <= 2, "{out:?}");
        if let Some((a, b)) = out.lines().next().and_then(|a| out.lines().nth(1).map(|b| (a, b))) {
            let a = a.trim_end_matches('…');
            let b = b.trim_start_matches('…');
            if let (Some(p), Some(n)) = (a.chars().last(), b.chars().next()) {
                assert!(!midword_break_at(p, n), "{out:?}");
            }
        }
    }
}
