//! 마우스·키보드 조작 자동 검사 (시험 전용, `HZ_UI_MOUSE=보고서.txt` 일 때만 켜짐).
//! 모든 장면(본 창·대화상자)에 진짜 입력 사건을 넣는다: 휠 내리기·올리기, 가운데 단추, 빈 곳 누르기, 빠른 연타,
//! 제목 줄·본문 끌기, 창 크기 바꾸기(최소·크게·최대화·원래대로), Tab, 접기·펴기 뒤 휠, 배율 바꾸기, Enter, Esc.
//! 단계마다 대화상자 크기를 재서 줄어듦(SHRINK)·커짐(GROW)·사라짐(MISSING)·화면 밖(OFFSCREEN)을 적고,
//! 글자 줄이 잘라냄 칸에 반만 걸리면 HALFCUT 을 적고,
//! 상태 배지가 한 줄이 아니거나 잘리거나 단어 중간에서 줄바꿈되면 BADGE 를 적고,
//! 글이 단어 중간에서 줄바꿈되면 NO-MIDWORD-BREAK 를 적고,
//! 사진(`HZ_UI_MOUSE_SHOTS=폴더`)으로 제목 띠가 창 오른쪽 끝·모서리까지 칠해졌는지(HEADER),
//! 창 크기를 바꿨다 되돌린 뒤 모양이 처음과 같은지(LAYOUT) 본다. 오른쪽 위 모서리 확대 사진도 남긴다.
//! `HZ_UI_MOUSE_QUICK=1` 이면 제목 띠·크기 바꾸기·배율만 본다(색 테마 전부 돌릴 때). 평소에는 아무 일도 하지 않는다.
//! `HZ_UI_MOUSE_COMBO=1` 이면 처음 크기와 가장 작은 크기에서 펼침 목록을 하나씩 열고 골랐다가 되돌린다(COMBO).
use super::*;
use egui::{Event, Key, Pos2, Rect};
use std::collections::VecDeque;
use std::io::Write;

const SCENES: &[&str] = &[
    "main", "mainleft", "about", "aboutdl", "aboutname", "abouttmp", "addclash", "avscan", "avscanclean", "avscanunavailable", "batchpw", "batchtested", "cloudextracted", "cloudopen",
    "compareask", "comparedeep", "comparediff", "comparefail", "comparepw", "comparesame", "comparesaved", "comparing", "compress", "compress7z", "compressai", "compressdev", "compressedreceipt",
    "compressest", "compressesting", "compressestmail", "compressestmedia", "compressestnone", "compressexpert", "compressname", "compresspw", "compressreceipt", "compresssave", "compresssecure", "compresssend", "compresssendbad",
    "compresszipcrypto", "compresszipko", "compresszippw", "concatzip", "confirmbig", "confirmmany", "confirmratio", "convert", "damaged", "delete", "devexcluded", "diag", "done7zbig",
    "done7zsplit", "downgrade", "drop", "dropask", "dropask2", "easy", "easydamaged", "easypack", "edited", "edited1", "mascot", "error",
    "extractedmerge", "extractedskip", "firstrun", "firstrun1", "firstrun2", "firstrun2imp", "firstrun3", "firstrunlang", "firstrunmode", "hashes", "help", "helpcleaninfo",
    "helpreceipt", "helpresults", "helpsafety", "helpscreeninfo", "helpsecure", "helpsmart", "helptoolbar", "helpupdates", "i18nnames", "idea", "ideamedia", "license",
    "lockcreate", "lockedskip", "lockunlock", "menu0", "menu1", "menu2", "menu3", "menu4", "merge", "missingpiece", "mixeddrop", "modify7zrefuse",
    "moved", "movedinstall", "newhome", "notice", "open", "password", "previewbig", "previewdocpw", "previewimage", "previewother", "previewpw", "previewtext",
    "progress", "progresspaused", "props", "receiptbad", "receiptdiff", "receiptfail", "receiptmissing", "receiptsame", "remove", "removed", "renameone", "renumber",
    "repaired", "repairednopw", "rescued", "results", "results100k", "riskydetails", "riskyopen", "saveproblem", "saveproblemeasy", "saveproblemro", "sched", "schedack",
    "schedcal", "schedfailed", "scheddrivegone", "schedform", "schedformpw", "schedformpwoff", "schedformexpert", "schedformexpertoff", "schedformoff", "schedformover", "schedformtimes", "schedmissed", "schednotify", "schedportable", "sendcheck",
    "sesunsupported", "specialresults", "specialskip", "setexport", "setimport", "setreset", "settings", "settingsidea", "settingslang", "settingslocked", "settingslockedtop", "settingsparked", "settingssave", "settingssaverename", "settingsthreads",
    "settingsthreadwarn", "settingstidy", "settingstidymode", "delallownet", "delallowusb", "sfx", "splitask", "tbcompress", "tbextract", "tbmore", "terms", "tidyconfirm", "tidydone", "tidyempty", "tidyfilter",
    "tidyfind", "tidyfinding", "tidyfindnone", "tidyfindplain", "indexold", "indexoldpw", "indexoldexpert", "indexoldmany", "indexoldmanynone", "indexoldspace", "indexolddone", "indexolddonemany", "tidyformat", "tidynet", "tidynetblocked", "tidynetstart", "tidyresult", "tidysched", "tidysearch", "tidyserverwarn", "tidystart", "tidyusb", "tidyusbnet",
    "tidywarn", "tipextract", "tiptest", "trashoffer", "update", "verified", "verifyfail", "zipcryptodone", "zipnames", "zipnameswestern",
    "help:smart", "help:secure", "help:receipt",
];

/// 스토어판에는 없는 화면
#[cfg(feature = "store")]
const PORTABLE_ONLY: &[&str] = &["newhome", "update", "moved", "movedinstall", "downgrade", "aboutdl", "schedportable"];


#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Show,
    Base,
    WheelDown,
    WheelUp,
    Middle,
    Gaps,
    Rapid,
    DragTitle,
    DragFarBR,
    DragFarTL,
    DragBack,
    DragBody,
    Tab,
    ResizeMin,
    ResizeBig,
    Maximize,
    Unmaximize,
    Restore,
    Fold,
    FoldWheel,
    Unfold,
    UnfoldWheel,
    Dpi,
    DpiBack,
    Enter,
    Esc,
    ComboScroll,
    ComboOpen,
    ComboPick,
    ComboReopen,
    ComboBack,
}

const STEPS: &[Step] = &[
    Step::Show, Step::Base, Step::WheelDown, Step::WheelUp, Step::Middle, Step::Gaps, Step::Rapid, Step::DragTitle, Step::DragFarBR, Step::DragFarTL, Step::DragBack, Step::DragBody, Step::Tab,
    Step::ResizeMin, Step::ResizeBig, Step::Maximize, Step::Unmaximize, Step::Restore, Step::Fold, Step::FoldWheel, Step::Unfold, Step::UnfoldWheel,
    Step::Dpi, Step::DpiBack, Step::Enter, Step::Esc,
];

const QUICK_STEPS: &[Step] = &[Step::Show, Step::Base, Step::WheelDown, Step::WheelUp, Step::Tab, Step::ResizeMin, Step::Restore, Step::Dpi, Step::DpiBack];

/// 가장 작은 창·작은 화면 검사 (`HZ_UI_MOUSE_FIT=1`): 처음 크기와 가장 작은 크기에서 창이 화면 안에 드는지만 본다
const FIT_STEPS: &[Step] = &[Step::Show, Step::Base, Step::ResizeMin];

/// 펼침 목록 검사 (`HZ_UI_MOUSE_COMBO=1`): 목록마다 열기·다른 것 고르기·다시 열기·처음 것으로 되돌리기를 처음 크기와 가장 작은 크기에서
const COMBO_STEPS: &[Step] = &[
    Step::Show, Step::Base, Step::ComboScroll, Step::ComboOpen, Step::ComboPick, Step::ComboReopen, Step::ComboBack,
    Step::ResizeMin, Step::ComboScroll, Step::ComboOpen, Step::ComboPick, Step::ComboReopen, Step::ComboBack, Step::Restore, Step::Esc,
];

/// 제목 띠가 없는 장면: 햄순이 사진(정보 창 위에 덮어 그림)
const NO_HEADER: &[&str] = &["mascot"];

/// 단계마다 기다리는 화면 수와 시간(ms): 입력을 다 넣고, 창이 나타나고 사라지는 움직임·배치가 가라앉을 때까지
fn wait_of(s: Step) -> (u32, u128) {
    match s {
        Step::Show => (12, 600),
        Step::ResizeMin | Step::ResizeBig | Step::Maximize | Step::Unmaximize | Step::Restore | Step::Dpi | Step::DpiBack => (14, 400),
        Step::ComboScroll | Step::ComboOpen | Step::ComboPick | Step::ComboReopen | Step::ComboBack => (10, 300),
        Step::WheelDown | Step::WheelUp | Step::FoldWheel | Step::UnfoldWheel => (16, 400),
        _ => (10, 200),
    }
}

pub(super) struct Mouse {
    out: PathBuf,
    shots: Option<PathBuf>,
    scenes: Vec<String>,
    steps: &'static [Step],
    idx: usize,
    step: usize,
    frame: u32,
    lines: Vec<String>,
    inject: VecDeque<Vec<Event>>,
    base: Option<Rect>,
    reference: Option<Rect>,
    folded: bool,
    gaps: Vec<Pos2>,
    window: Option<egui::Vec2>,
    ppp: f32,
    shot_pending: Option<(String, Option<Rect>)>,
    since: std::time::Instant,
    title_h: f32,
    base_img: Option<(egui::ColorImage, Rect)>,
    combo: ComboRun,
    toolbar: String,
    /// 제목 줄 끌기 단계를 넣기 직전의 창 영역과, 끌고 나면 있어야 할 왼쪽 위 (화면 안으로 눌러 담은 값)
    drag_expect: Option<(Rect, Pos2)>,
}

/// 펼침 목록 검사 중인 것: 몇 번째 목록인지, 처음 값과 처음 고른 칸 순서
#[derive(Default)]
struct ComboRun {
    i: usize,
    n: usize,
    value: String,
    orig: Option<usize>,
    skip: bool,
    empty: bool,
    tries: u32,
    again: bool,
}

impl Mouse {
    pub(super) fn from_env() -> Option<Self> {
        let out = PathBuf::from(std::env::var_os("HZ_UI_MOUSE")?);
        let mut scenes: Vec<String> = SCENES.iter().map(|s| s.to_string()).collect();
        #[cfg(feature = "store")]
        scenes.retain(|s| !PORTABLE_ONLY.contains(&s.as_str()));
        if let Ok(only) = std::env::var("HZ_UI_MOUSE_SCENES") {
            let want: Vec<&str> = only.split(',').collect();
            scenes.retain(|s| want.contains(&s.as_str()));
        }
        let shots = std::env::var_os("HZ_UI_MOUSE_SHOTS").map(PathBuf::from);
        if let Some(d) = &shots {
            if let Err(e) = std::fs::create_dir_all(d.join("corner")) {
                eprintln!("mouse: shots folder {}: {e}", d.display());
            }
        }
        let steps = if std::env::var_os("HZ_UI_MOUSE_COMBO").is_some() {
            COMBO_STEPS
        } else if std::env::var_os("HZ_UI_MOUSE_FIT").is_some() {
            FIT_STEPS
        } else if std::env::var_os("HZ_UI_MOUSE_QUICK").is_some() {
            QUICK_STEPS
        } else {
            STEPS
        };
        Some(Mouse {
            out, shots, scenes, steps, idx: 0, step: 0, frame: 0, lines: vec![], inject: VecDeque::new(), base: None, reference: None, folded: false,
            gaps: vec![], window: None, ppp: 1.0, shot_pending: None, since: std::time::Instant::now(), title_h: 40.0, base_img: None,
            combo: ComboRun::default(), toolbar: "text".into(), drag_expect: None,
        })
    }

    fn tag(&self) -> String {
        format!("{}\t{}\t{}\t{}", hamsooni_zip::i18n::lang(), self.ppp, theme_tag(), self.scenes[self.idx])
    }

    fn file_stem(&self, name: &str) -> String {
        format!(
            "{}_{}_{}_{}_{}-{name}",
            hamsooni_zip::i18n::lang(),
            (self.ppp * 100.0).round(),
            theme_tag(),
            self.toolbar,
            self.scenes[self.idx].replace(':', "-")
        )
    }
}

fn theme_tag() -> String {
    std::env::var("HZ_UI_MOUSE_THEME").unwrap_or_else(|_| "default".into())
}

/// 맨 위에 보이는 대화상자(가운데 층)의 그린 사각형.
/// 영역(`area_rect`)이 그린 카드보다 크면, 그 빈 칸이 뒤 창의 클릭·호버를 가로채므로
/// 화면 안·크기 비교는 그린 카드 기준으로 한다.
fn top_dialog(ctx: &egui::Context) -> Option<Rect> {
    let (id, area) = ctx.memory(|m| {
        let a = m.areas();
        let top = m.layer_ids().filter(|l| l.order == egui::Order::Middle && a.is_visible(l)).last()?;
        Some((top.id, m.area_rect(top.id)?))
    })?;
    Some(painted_dialog_rect(ctx, id, area))
}

/// 이 층의 둥근 창 테두리 중 가장 큰 것. 없으면 `area`.
fn painted_dialog_rect(ctx: &egui::Context, id: egui::Id, area: Rect) -> Rect {
    let layer = egui::LayerId::new(egui::Order::Middle, id);
    let mut best: Option<Rect> = None;
    ctx.graphics(|g| {
        let Some(pl) = g.get(layer) else { return };
        for cs in pl.all_entries() {
            walk_painted_frame(&cs.shape, area, &mut best);
        }
    });
    best.unwrap_or(area)
}

fn walk_painted_frame(s: &egui::Shape, area: Rect, best: &mut Option<Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_painted_frame(x, area, best)),
        egui::Shape::Rect(r) => {
            let cr = r.corner_radius;
            if cr.nw == 0 && cr.ne == 0 && cr.sw == 0 && cr.se == 0 {
                return;
            }
            if r.fill.a() < 200 {
                return;
            }
            let rect = r.rect;
            if rect.width() >= area.width() * 0.8 && rect.height() >= 40.0 && (rect.left() - area.left()).abs() <= 3.0 {
                *best = Some(best.map_or(rect, |b| if rect.area() > b.area() { rect } else { b }));
            }
        }
        _ => {}
    }
}

fn wheel(pos: Pos2, dy: f32) -> Vec<Event> {
    vec![Event::PointerMoved(pos), Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, dy), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE }]
}

fn wheel_point(pos: Pos2, dy: f32) -> Vec<Event> {
    vec![Event::PointerMoved(pos), Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, dy), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE }]
}

fn press(pos: Pos2, button: egui::PointerButton, pressed: bool) -> Event {
    Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE }
}

fn click(pos: Pos2, button: egui::PointerButton) -> [Vec<Event>; 2] {
    [vec![Event::PointerMoved(pos), press(pos, button, true)], vec![press(pos, button, false), Event::PointerGone]]
}

fn key(k: Key) -> [Vec<Event>; 2] {
    let ev = |pressed| Event::Key { key: k, physical_key: Some(k), pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    [vec![ev(true)], vec![ev(false)]]
}

fn drag(from: Pos2, by: egui::Vec2) -> Vec<Vec<Event>> {
    let mut v = vec![vec![Event::PointerMoved(from), press(from, egui::PointerButton::Primary, true)]];
    for i in 1..=6 {
        v.push(vec![Event::PointerMoved(from + by * (i as f32 / 6.0))]);
    }
    v.push(vec![press(from + by, egui::PointerButton::Primary, false)]);
    v.push(vec![Event::PointerGone]);
    v
}

/// 대화상자 안에서 누를 수 있는 것이 없는 빈 곳 (제목 줄 제외)
fn gap_points(ctx: &egui::Context, r: Rect) -> Vec<Pos2> {
    let hot: Vec<Rect> = ctx.interactive_rects_last_pass().into_iter().filter(|x| x.area() < r.area() * 0.4).collect();
    let inner = Rect::from_min_max(r.min + egui::vec2(16.0, 48.0), r.max - egui::vec2(16.0, 16.0));
    let mut out = vec![];
    if !inner.is_positive() {
        return out;
    }
    for j in 0..8 {
        for i in 0..6 {
            let p = egui::pos2(inner.left() + inner.width() * (i as f32 + 0.5) / 6.0, inner.top() + inner.height() * (j as f32 + 0.5) / 8.0);
            if !hot.iter().any(|h| h.expand(4.0).contains(p)) {
                out.push(p);
            }
        }
    }
    out
}

/// 그려진 글자 중 `label` 인 것의 가운데 (접기·펴기 단추 찾기)
fn find_text(ctx: &egui::Context, label: &str, within: Rect) -> Option<Pos2> {
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut hit = None;
    ctx.graphics(|g| {
        for l in &layers {
            let Some(pl) = g.get(*l) else { continue };
            for cs in pl.all_entries() {
                find_in(&cs.shape, label, within, &mut hit);
            }
        }
    });
    hit
}

fn find_in(s: &egui::Shape, label: &str, within: Rect, hit: &mut Option<Pos2>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| find_in(x, label, within, hit)),
        egui::Shape::Text(t) if t.galley.text() == label => {
            let r = t.galley.rect.translate(t.pos.to_vec2());
            if within.contains(r.center()) {
                *hit = Some(r.center());
            }
        }
        _ => {}
    }
}

fn find_any(ctx: &egui::Context, labels: &[&'static str], within: Rect) -> Option<Pos2> {
    labels.iter().find_map(|l| find_text(ctx, hamsooni_zip::i18n::tr(l), within))
}

fn find_text_rect(ctx: &egui::Context, label: &str, within: Rect) -> Option<Rect> {
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut hit = None;
    ctx.graphics(|g| {
        for l in &layers {
            let Some(pl) = g.get(*l) else { continue };
            for cs in pl.all_entries() {
                find_in_rect(&cs.shape, label, within, &mut hit);
            }
        }
    });
    hit
}

fn find_in_rect(s: &egui::Shape, label: &str, within: Rect, hit: &mut Option<Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| find_in_rect(x, label, within, hit)),
        egui::Shape::Text(t) if t.galley.text() == label => {
            let r = t.galley.rect.translate(t.pos.to_vec2());
            if within.contains(r.center()) {
                *hit = Some(r);
            }
        }
        _ => {}
    }
}


/// 반만 잘린 글자 줄
fn half_cut_line(ctx: &egui::Context, within: Rect) -> Option<String> {
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut hit = None;
    ctx.graphics(|g| {
        for l in &layers {
            let Some(pl) = g.get(*l) else { continue };
            for cs in pl.all_entries() {
                walk_half_cut(&cs.shape, cs.clip_rect, within, &mut hit);
            }
        }
    });
    hit
}

fn walk_half_cut(s: &egui::Shape, clip: Rect, within: Rect, hit: &mut Option<String>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_half_cut(x, clip, within, hit)),
        egui::Shape::Text(t) => {
            let text = t.galley.text().trim();
            if text.is_empty() || hit.is_some() {
                return;
            }
            let r = t.galley.rect.translate(t.pos.to_vec2());
            if r.height() < 6.0 || !within.intersects(r) {
                return;
            }
            // 뒤 창(왼쪽 목록 등)의 잘림 칸이 대화상자와 겹쳐도, 그 글자는 이 검사에서 빼 둔다.
            if clip.left() < within.left() - 2.0 || clip.right() > within.right() + 2.0 {
                return;
            }
            let vis = r.intersect(clip);
            if !vis.is_positive() {
                return;
            }
            // 칸보다 큰 줄은 스크롤 끝으로 본다
            if clip.height() + 0.5 < r.height() {
                return;
            }
            let cut = (r.height() - vis.height()).max(0.0);
            if cut >= 2.5 && vis.height() >= 3.0 && cut / r.height() >= 0.25 && vis.height() / r.height() >= 0.25 {
                let shown: String = text.chars().take(80).collect();
                *hit = Some(format!("{shown}\t{} in clip {}", fmt(r), fmt(clip)));
            }
        }
        _ => {}
    }
}

/// 상태 배지 줄바꿈·잘림
fn badge_wrap_or_clip(ctx: &egui::Context, within: Rect) -> Option<String> {
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut badges: Vec<Rect> = Vec::new();
    let mut texts: Vec<(String, Rect, Rect, usize)> = Vec::new();
    ctx.graphics(|g| {
        for l in &layers {
            let Some(pl) = g.get(*l) else { continue };
            for cs in pl.all_entries() {
                walk_badge_shapes(&cs.shape, cs.clip_rect, within, &mut badges, &mut texts);
            }
        }
    });
    for (text, r, clip, rows) in texts {
        let in_badge = badges.iter().any(|b| {
            b.height() <= 80.0 && (b.contains(r.center()) || (b.intersects(r) && r.height() <= b.height() + 4.0))
        });
        if !in_badge {
            continue;
        }
        let shown: String = text.chars().take(80).collect();
        if rows > 1 {
            return Some(format!("{shown}\tlines={rows} {} wrapped", fmt(r)));
        }
        let vis = r.intersect(clip);
        let cut_h = (r.height() - vis.height()).max(0.0);
        let cut_w = (r.width() - vis.width()).max(0.0);
        if !vis.is_positive() || cut_h >= 1.5 || cut_w >= 1.5 {
            return Some(format!("{shown}\t{} clipped by {}", fmt(r), fmt(clip)));
        }
    }
    None
}


/// 단어 중간 줄바꿈
fn midword_break_in(ctx: &egui::Context, within: Rect) -> Option<String> {
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut hit = None;
    ctx.graphics(|g| {
        for l in &layers {
            let Some(pl) = g.get(*l) else { continue };
            for cs in pl.all_entries() {
                walk_midword(&cs.shape, cs.clip_rect, within, &mut hit);
            }
        }
    });
    hit
}

fn walk_midword(s: &egui::Shape, clip: Rect, within: Rect, hit: &mut Option<String>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_midword(x, clip, within, hit)),
        egui::Shape::Text(t) => {
            if hit.is_some() {
                return;
            }
            let r = t.galley.rect.translate(t.pos.to_vec2());
            if !within.intersects(r) {
                return;
            }
            if clip.left() < within.left() - 2.0 || clip.right() > within.right() + 2.0 {
                return;
            }
            if let Some((a, b)) = super::tidy::midword_in_galley(&t.galley) {
                let shown: String = t.galley.text().chars().take(80).collect();
                *hit = Some(format!("{shown}	{a} / {b}"));
            }
        }
        _ => {}
    }
}

fn walk_badge_shapes(s: &egui::Shape, clip: Rect, within: Rect, badges: &mut Vec<Rect>, texts: &mut Vec<(String, Rect, Rect, usize)>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_badge_shapes(x, clip, within, badges, texts)),
        egui::Shape::Rect(r) => {
            let cr = r.corner_radius;
            let rounded = cr.nw >= 6 && cr.ne >= 6 && cr.sw >= 6 && cr.se >= 6;
            if rounded && r.rect.height() <= 80.0 && r.rect.width() <= 280.0 && r.rect.width() >= 16.0 && within.intersects(r.rect) {
                badges.push(r.rect);
            }
        }
        egui::Shape::Text(t) => {
            let text = t.galley.text().trim();
            if text.is_empty() {
                return;
            }
            let r = t.galley.rect.translate(t.pos.to_vec2());
            if !within.intersects(r) {
                return;
            }
            if clip.left() < within.left() - 2.0 || clip.right() > within.right() + 2.0 {
                return;
            }
            let rows = t.galley.rows.len();
            texts.push((text.to_string(), r, clip, rows));
        }
        _ => {}
    }
}

fn find_round_containing(ctx: &egui::Context, inner: Rect, within: Rect) -> Option<Rect> {
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut best: Option<Rect> = None;
    ctx.graphics(|g| {
        for l in &layers {
            let Some(pl) = g.get(*l) else { continue };
            for cs in pl.all_entries() {
                walk_round(&cs.shape, inner, within, &mut best);
            }
        }
    });
    best
}

fn walk_round(s: &egui::Shape, inner: Rect, within: Rect, best: &mut Option<Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_round(x, inner, within, best)),
        egui::Shape::Rect(r) => {
            let cr = r.corner_radius;
            let rounded = cr.nw > 0 || cr.ne > 0 || cr.sw > 0 || cr.se > 0;
            if !rounded {
                return;
            }
            let rect = r.rect;
            if within.contains(rect.center()) && rect.contains(inner.center()) && best.is_none_or(|b| rect.area() < b.area()) {
                *best = Some(rect);
            }
        }
        _ => {}
    }
}

/// 첫 실행 모드 단추: 같은 줄에서 윗변·높이·폭이 같고, 제목 글도 같은 높이에서 시작한다.
fn mode_buttons_align(ctx: &egui::Context, dlg: Rect) -> Option<String> {
    let labels = [
        hamsooni_zip::i18n::tr("쉬운 모드"),
        hamsooni_zip::i18n::tr("일반 모드"),
        hamsooni_zip::i18n::tr("상세 모드"),
    ];
    let mut texts = Vec::new();
    let mut cards = Vec::new();
    for lab in labels {
        let t = find_text_rect(ctx, lab, dlg)?;
        let c = find_round_containing(ctx, t, dlg)?;
        texts.push(t);
        cards.push(c);
    }
    for i in 1..cards.len() {
        if (cards[0].width() - cards[i].width()).abs() > 1.0 {
            return Some(format!("mode buttons width {:.1} vs {:.1}", cards[0].width(), cards[i].width()));
        }
        if (cards[0].height() - cards[i].height()).abs() > 1.0 {
            return Some(format!("mode buttons height {:.1} vs {:.1}", cards[0].height(), cards[i].height()));
        }
    }
    for i in 0..cards.len() {
        for j in i + 1..cards.len() {
            if (cards[i].top() - cards[j].top()).abs() <= 1.0 {
                if (texts[i].top() - texts[j].top()).abs() > 1.0 {
                    return Some(format!("mode label top {:.1} vs {:.1}", texts[i].top(), texts[j].top()));
                }
            } else {
                let (upper, lower) = if cards[i].top() < cards[j].top() {
                    (cards[i], cards[j])
                } else {
                    (cards[j], cards[i])
                };
                if lower.top() + 1.0 < upper.bottom() {
                    return Some(format!(
                        "mode buttons overlap rows {:.1}..{:.1} vs {:.1}",
                        upper.top(),
                        upper.bottom(),
                        lower.top()
                    ));
                }
            }
        }
    }
    None
}


fn px(img: &egui::ColorImage, x: f32, y: f32, ppp: f32) -> Option<egui::Color32> {
    let (w, h) = (img.size[0] as i64, img.size[1] as i64);
    let (px, py) = ((x * ppp).floor() as i64, (y * ppp).floor() as i64);
    (px >= 0 && py >= 0 && px < w && py < h).then(|| img.pixels[(py * w + px) as usize])
}

fn far(a: egui::Color32, b: egui::Color32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.r(), b.r()).max(d(a.g(), b.g())).max(d(a.b(), b.b())) > 24
}

/// 제목 띠 검사: 띠 색(왼쪽 안쪽)을 기준으로, 띠 높이 안의 줄마다 오른쪽 끝 몇 점이 띠 색인지.
/// 위 둥근 모서리 줄은 모서리 바깥(곡선 밖)만 빼고 본다. 흰 줄·배경색이 끼면 그 위치를 돌려준다
fn header_gap(img: &egui::ColorImage, r: Rect, ppp: f32, radius: f32, title_h: f32) -> Option<String> {
    let band = px(img, r.left() + 24.0, r.top() + 10.0, ppp)?;
    // 띠 높이: 왼쪽 안쪽에서 아래로 띠 색이 이어지는 만큼 (제목 줄 높이까지만)
    let mut bottom = r.top() + 10.0;
    while bottom < r.top() + title_h - 1.0 && px(img, r.left() + 24.0, bottom + 1.0, ppp).is_some_and(|c| !far(c, band)) {
        bottom += 1.0;
    }
    if bottom - r.top() < 16.0 {
        return None;
    }
    let mut y = r.top() + 3.0;
    while y < bottom - 2.0 {
        // 둥근 모서리 안쪽에서 테두리와 그 옆 반 점(안티에일리어싱)은 뺀다
        let dy = (r.top() + radius - y).max(0.0);
        let inset = radius - (radius * radius - dy * dy).max(0.0).sqrt() + 3.0;
        for k in 0..3 {
            let x = r.right() - inset - k as f32 * 2.0;
            if let Some(c) = px(img, x, y, ppp) {
                if far(c, band) {
                    return Some(format!("y+{:.0} x=right-{:.0} band={:?} got={:?}", y - r.top(), r.right() - x, band, c));
                }
            }
        }
        y += 2.0;
    }
    None
}

/// 오른쪽 위 모서리 확대 사진 (4배)
fn save_corner(path: &Path, img: &egui::ColorImage, r: Rect, ppp: f32) {
    let (w, h) = (img.size[0], img.size[1]);
    let x0 = (((r.right() - 70.0) * ppp).max(0.0) as usize).min(w.saturating_sub(1));
    let y0 = (((r.top() - 6.0) * ppp).max(0.0) as usize).min(h.saturating_sub(1));
    let x1 = (((r.right() + 6.0) * ppp) as usize).min(w);
    let y1 = (((r.top() + 56.0) * ppp) as usize).min(h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut out = egui::ColorImage::new([cw * 4, ch * 4], vec![egui::Color32::BLACK; cw * ch * 16]);
    for y in 0..ch * 4 {
        for x in 0..cw * 4 {
            out.pixels[y * cw * 4 + x] = img.pixels[(y0 + y / 4) * w + x0 + x / 4];
        }
    }
    if let Err(e) = uitest::save_png(path, &out) {
        eprintln!("mouse: {}: {e}", path.display());
    }
}

/// 같은 크기 창에서 두 사진의 대화상자 부분이 얼마나 다른지 (다른 점의 비율)
fn diff_ratio(a: &egui::ColorImage, b: &egui::ColorImage, r: Rect, ppp: f32) -> Option<f32> {
    if a.size != b.size {
        return None;
    }
    let (mut n, mut bad) = (0u32, 0u32);
    let mut y = r.top() + 2.0;
    while y < r.bottom() - 2.0 {
        let mut x = r.left() + 2.0;
        while x < r.right() - 2.0 {
            if let (Some(p), Some(q)) = (px(a, x, y, ppp), px(b, x, y, ppp)) {
                n += 1;
                if far(p, q) {
                    bad += 1;
                }
            }
            x += 3.0;
        }
        y += 3.0;
    }
    (n > 0).then(|| bad as f32 / n as f32)
}

/// 접근성 트리에서 본 펼침 목록(`combo`)과 고를 수 있는 칸(`toggled` 가 있는 단추)
#[derive(Clone, Debug)]
struct SpyNode {
    combo: bool,
    rect: Rect,
    label: String,
    value: String,
    selected: bool,
    enabled: bool,
    group: u64,
}

const SPY_ID: &str = "hz-mouse-combo-spy";
const SPY_WIN_ID: &str = "hz-mouse-combo-spy-win";

/// 펼침 목록 검사 때만 붙는다: 화면마다 접근성 트리에서 펼침 목록과 고르는 칸을 적어 둔다
pub(super) struct ComboSpy;

impl egui::Plugin for ComboSpy {
    fn debug_name(&self) -> &'static str {
        "mouse-combo-spy"
    }

    fn output_hook(&mut self, ctx: &egui::Context, out: &mut egui::FullOutput) {
        use egui::accesskit::{Role, Toggled};
        let Some(u) = out.platform_output.accesskit_update.as_ref() else { return };
        let mut parent = std::collections::HashMap::new();
        for (id, n) in &u.nodes {
            for c in n.children() {
                parent.insert(*c, *id);
            }
        }
        // 맨 위 층(창·떠 있는 목록) 하나로 묶기: 뿌리 바로 아래 조상
        let group = |id: egui::accesskit::NodeId| {
            let mut cur = id;
            while let Some(p) = parent.get(&cur).filter(|p| parent.contains_key(p)) {
                cur = *p;
            }
            cur.0
        };
        let mut nodes = vec![];
        let mut windows = vec![];
        for (id, n) in &u.nodes {
            let combo = n.role() == Role::ComboBox;
            let item = n.role() == Role::Button && n.toggled().is_some();
            let window = n.role() == Role::Window || n.role() == Role::Dialog;
            let Some(b) = n.bounds().filter(|_| combo || item || window) else { continue };
            let rect = Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32));
            if window {
                windows.push((id.0, rect));
            }
            if combo || item {
                nodes.push(SpyNode {
                    combo,
                    rect,
                    label: n.label().unwrap_or_default().to_string(),
                    value: n.value().unwrap_or_default().to_string(),
                    selected: n.toggled() == Some(Toggled::True),
                    enabled: !n.is_disabled(),
                    group: group(*id),
                });
            }
        }
        nodes.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()).then(a.rect.left().total_cmp(&b.rect.left())));
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new(SPY_ID), nodes);
            d.insert_temp(egui::Id::new(SPY_WIN_ID), windows);
        });
    }
}

fn spy(ctx: &egui::Context) -> Vec<SpyNode> {
    ctx.data(|d| d.get_temp::<Vec<SpyNode>>(egui::Id::new(SPY_ID))).unwrap_or_default()
}

fn spy_windows(ctx: &egui::Context) -> Vec<(u64, Rect)> {
    ctx.data(|d| d.get_temp::<Vec<(u64, Rect)>>(egui::Id::new(SPY_WIN_ID))).unwrap_or_default()
}

/// 펼침 목록을 찾을 곳: 맨 위 대화상자(본 창이면 화면 전체)
fn combo_area(ctx: &egui::Context, dlg: Option<Rect>, main: bool) -> Rect {
    if main { ctx.content_rect() } else { dlg.unwrap_or_else(|| ctx.content_rect()) }
}

/// 고를 수 있을 만큼 보이는 겹침 (스크롤로 잘린 칸은 잘린 부분만)
fn clickable_part(combo: Rect, visible: Rect) -> Option<Rect> {
    let v = combo.intersect(visible);
    (v.width() >= 12.0 && v.height() >= 12.0).then_some(v)
}

/// 맨 위 대화상자에 속하는 창 번호 (접근성 나무의 창·대화상자)
fn dialog_group(windows: &[(u64, Rect)], dlg: Rect) -> Option<u64> {
    windows
        .iter()
        .filter(|(_, r)| r.intersects(dlg) && r.intersect(dlg).area() >= dlg.area() * 0.4)
        .min_by(|a, b| {
            let da = (a.1.center() - dlg.center()).length_sq();
            let db = (b.1.center() - dlg.center()).length_sq();
            da.total_cmp(&db)
        })
        .map(|(g, _)| *g)
}

/// 이 대화상자의 펼침 목록인지: 같은 창이거나, 창 번호를 못 얻으면 가로로 겹치고 위·아래(스크롤) 또는 이 창 층
fn combo_in_dialog(combo: Rect, group: u64, dlg: Rect, dialog_group: Option<u64>, dlg_layer: Option<egui::LayerId>, at: Option<egui::LayerId>) -> bool {
    if let Some(g) = dialog_group {
        return group == g;
    }
    if !dlg.x_range().contains(combo.center().x) {
        return false;
    }
    // 스크롤로 대화상자 위·아래에 있는 같은 창의 목록
    if combo.bottom() <= dlg.top() + 1.0 || combo.top() >= dlg.bottom() - 1.0 {
        return true;
    }
    // 대화상자와 겹치면, 그 자리의 맨 위 층이 이 대화상자 층일 때만 (아래 창의 목록은 제외)
    match (dlg_layer, at) {
        (Some(d), Some(a)) => d == a,
        _ => false,
    }
}

/// 그 곳의 쓸 수 있는 펼침 목록 (스크롤로 가려진 것도 포함, 위에서 아래 순서)
fn combo_list(ctx: &egui::Context, within: Rect) -> Vec<SpyNode> {
    let owner = dialog_group(&spy_windows(ctx), within);
    let dlg_layer = ctx.layer_id_at(within.center());
    spy(ctx).into_iter().filter(|n| {
        n.combo
            && n.enabled
            && combo_in_dialog(n.rect, n.group, within, owner, dlg_layer, clickable_part(n.rect, within).and_then(|p| ctx.layer_id_at(p.center())))
    }).collect()
}

/// 지금 누를 수 있게 보이는지 (스크롤 밖·다른 창 아래면 아님)
fn is_shown(ctx: &egui::Context, r: Rect, visible: Rect) -> bool {
    let Some(part) = clickable_part(r, visible) else { return false };
    let top = ctx.layer_id_at(part.center());
    let hit = ctx.interactive_rects_last_pass().into_iter().any(|x| x.intersect(part).area() >= part.area() * 0.5);
    hit && top.is_some_and(|l| l.order != egui::Order::Foreground)
}

/// 열린 펼침 목록 창 (맨 위 앞층)
fn popup_rect(ctx: &egui::Context) -> Option<Rect> {
    ctx.memory(|m| {
        let a = m.areas();
        let top = m.layer_ids().filter(|l| l.order == egui::Order::Foreground && a.is_visible(l) && l.id != egui::Id::new("hz-mascot")).last()?;
        m.area_rect(top.id)
    })
}

/// 열린 목록 안의 고르는 칸 (위에서 아래 순서, 스크롤로 가려진 것도 포함).
/// 목록을 연 창이 아닌 층 가운데, 고르는 칸이 모두 목록 폭 안에 있는 층
fn popup_items(ctx: &egui::Context, pop: Rect, owner: u64) -> Vec<SpyNode> {
    let all: Vec<SpyNode> = spy(ctx).into_iter().filter(|n| !n.combo && n.group != owner).collect();
    let inside = |g: u64| all.iter().filter(|n| n.group == g).all(|n| pop.x_range().contains(n.rect.center().x));
    // 가운데가 목록 안에 가장 많이 있는 층을 고름 (아래 창의 「내 PC」 같은 칸을 목록으로 착각하지 않게)
    let mut best: Option<(u64, usize)> = None;
    let mut seen = std::collections::HashSet::new();
    for n in &all {
        if !pop.contains(n.rect.center()) || !seen.insert(n.group) {
            continue;
        }
        if !inside(n.group) {
            continue;
        }
        let hit = all.iter().filter(|x| x.group == n.group && pop.contains(x.rect.center())).count();
        if best.is_none_or(|(_, c)| hit > c) {
            best = Some((n.group, hit));
        }
    }
    let Some((g, _)) = best else { return vec![] };
    all.into_iter().filter(|n| n.group == g).collect()
}

fn fmt_pos(p: Pos2) -> String {
    format!("{:.0},{:.0}", p.x, p.y)
}

fn fmt(r: Rect) -> String {
    format!("{:.0},{:.0}-{:.0},{:.0}", r.min.x, r.min.y, r.max.x, r.max.y)
}

impl App {
    /// 이번 화면에 넣을 입력 사건
    pub(super) fn mouse_inject(&mut self, raw: &mut egui::RawInput) {
        if let Some(m) = &mut self.mouse {
            if let Some(evs) = m.inject.pop_front() {
                raw.events.extend(evs);
            }
        }
    }

    /// 프레임 시작: 받은 사진을 저장·검사하고, 단계 시작 때 입력을 줄 세운다
    pub(super) fn mouse_begin(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.mouse.take() else { return };
        m.toolbar = if self.settings.icon_toolbar { "icon" } else { "text" }.into();
        ctx.request_repaint();
        if m.steps == COMBO_STEPS {
            ctx.enable_accesskit();
        }
        for e in ctx.input(|i| i.raw.events.clone()) {
            let Event::Screenshot { image, .. } = e else { continue };
            let Some((name, dlg)) = m.shot_pending.take() else { continue };
            let ppp = ctx.pixels_per_point();
            let tag = m.tag();
            if let Some(d) = &m.shots {
                let p = d.join(format!("{}.png", m.file_stem(&name)));
                if let Err(e) = uitest::save_png(&p, &image) {
                    eprintln!("mouse: {}: {e}", p.display());
                }
                if let Some(r) = dlg {
                    save_corner(&d.join("corner").join(format!("{}.png", m.file_stem(&name))), &image, r, ppp);
                }
            }
            // 사진만 띄우는 장면(제목 띠 없음)은 띠 검사를 하지 않는다
            let photo = m.scenes.get(m.idx).is_some_and(|s| NO_HEADER.contains(&s.as_str()));
            // 작은 안내 창(ⓘ)이 모서리를 덮고 있으면 그 아래 띠는 잴 수 없다
            if let Some(r) = dlg.filter(|_| !photo && !egui::Popup::is_any_open(ctx)) {
                let radius = ctx.global_style().visuals.window_corner_radius.ne as f32;
                if let Some(why) = header_gap(&image, r, ppp, radius, m.title_h) {
                    m.lines.push(format!("{tag}\t{name}\tHEADER\t{why}\t{}", fmt(r)));
                }
                if name == "pre" {
                    m.base_img = Some(((*image).clone(), r));
                } else if name == "restore" {
                    if let Some((b, br)) = &m.base_img {
                        if (br.width() - r.width()).abs() <= 3.0 && (br.height() - r.height()).abs() <= 3.0 {
                            let moved = r.min - br.min;
                            if moved.length() <= 1.0 {
                                if let Some(f) = diff_ratio(b, &image, r, ppp) {
                                    if f > 0.03 {
                                        m.lines.push(format!("{tag}\trestore\tLAYOUT\t{:.1}% of dialog pixels differ from before the resize", f * 100.0));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if m.frame == 0 && m.shot_pending.is_none() {
            m.since = std::time::Instant::now();
            let step = m.steps[m.step];
            let dlg = top_dialog(ctx);
            let center = dlg.map(|r| r.center()).unwrap_or_else(|| ctx.content_rect().center());
            // 휠로 내용이 움직였으니 빈 곳은 지금 화면에서 다시 찾는다 (예전 자리에 탭·단추가 와 있을 수 있음)
            if let (Some(r), Step::Gaps | Step::Rapid | Step::DragBody) = (dlg, step) {
                m.gaps = gap_points(ctx, r);
            }
            match step {
                Step::Show => {
                    self.audit_reset();
                    egui::Popup::close_all(ctx);
                    m.combo = ComboRun::default();
                    m.base = None;
                    m.reference = None;
                    m.folded = false;
                    m.base_img = None;
                    // 배율은 HZ_UI_PPP 로 정한 값을 장면마다 다시 건다 (앞 장면의 배율 바꾸기 단계가 남기지 않게)
                    m.ppp = std::env::var("HZ_UI_PPP").ok().and_then(|v| v.trim().parse().ok()).unwrap_or_else(|| ctx.pixels_per_point());
                    ctx.set_pixels_per_point(m.ppp);
                    let style = ctx.global_style();
                    let head = ctx.fonts_mut(|f| f.row_height(&egui::TextStyle::Heading.resolve(&style)));
                    m.title_h = head + style.spacing.window_margin.sum().y;
                    // 시험 창 시작 크기
                    if let Some(sz) = uitest::env_inner_size() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(sz.x.min(uitest::MIN_W), sz.y.min(uitest::MIN_H))));
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(sz));
                        m.window = Some(sz);
                    } else {
                        m.window = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
                    }
                    let s = m.scenes[m.idx].clone();
                    if let Some(h) = s.strip_prefix("help:") {
                        self.open_help(None);
                        self.help_topic = audit::help_id(h);
                    } else if s == "open" {
                        if let Some(p) = std::env::var_os("HZ_UI_MOUSE_ARCHIVE") {
                            self.open_path(ctx, PathBuf::from(p));
                        }
                    } else if s != "main" {
                        self.show_scenario(ctx, &s);
                    }
                }
                Step::Base => {}
                Step::WheelDown => (0..8).for_each(|_| m.inject.push_back(wheel(center, -3.0))),
                Step::WheelUp => (0..10).for_each(|_| m.inject.push_back(wheel(center, 3.0))),
                Step::FoldWheel | Step::UnfoldWheel => {
                    (0..8).for_each(|_| m.inject.push_back(wheel(center, -3.0)));
                    (0..10).for_each(|_| m.inject.push_back(wheel(center, 3.0)));
                }
                Step::Middle => m.inject.extend(click(center, egui::PointerButton::Middle)),
                Step::Gaps => {
                    for p in m.gaps.iter().take(4) {
                        m.inject.extend(click(*p, egui::PointerButton::Primary));
                    }
                }
                Step::Rapid => {
                    if let Some(p) = m.gaps.first().copied() {
                        for _ in 0..6 {
                            m.inject.extend(click(p, egui::PointerButton::Primary));
                        }
                    }
                }
                Step::DragTitle | Step::DragFarBR | Step::DragFarTL | Step::DragBack => {
                    m.drag_expect = None;
                    if let Some(r) = dlg {
                        // 제목 줄을 잡고 끈다. 대화상자는 끈 만큼 옮겨져야 하고(화면 밖으로는 못 나감),
                        // 멀리 끌면 화면 안 구석에 붙고, 되돌려 끌면 처음 자리로 돌아와야 한다.
                        let by = match step {
                            Step::DragTitle => egui::vec2(60.0, 40.0),
                            Step::DragFarBR => egui::vec2(4000.0, 3000.0),
                            Step::DragFarTL => egui::vec2(-4000.0, -3000.0),
                            _ => m.base.map(|b| b.min - r.min).unwrap_or(egui::Vec2::ZERO),
                        };
                        m.drag_expect = Some((r, crate::widgets::dialog_on_screen_pos(r.min + by, r.size(), ctx.content_rect())));
                        m.inject.extend(drag(egui::pos2(r.left() + 40.0, r.top() + 18.0), by));
                    }
                }
                Step::DragBody => {
                    if let Some(p) = m.gaps.get(m.gaps.len() / 2).copied() {
                        m.inject.extend(drag(p, egui::vec2(0.0, -120.0)));
                    }
                }
                Step::Tab => (0..8).for_each(|_| m.inject.extend(key(Key::Tab))),
                Step::ResizeMin => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(uitest::MIN_W, uitest::MIN_H))),
                Step::ResizeBig => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 1000.0))),
                Step::Maximize => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)),
                Step::Unmaximize => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false)),
                Step::Restore => {
                    if let Some(s) = m.window {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(s));
                    }
                }
                Step::Fold | Step::Unfold => {
                    let fold = [t!("접기")];
                    let unfold = [t!("💡 햄순이 생각"), t!("햄순이 생각 💡")];
                    let labels: &[&str] = if step == Step::Fold { &fold } else { &unfold };
                    m.folded = false;
                    if let Some(p) = dlg.and_then(|r| find_any(ctx, labels, r)) {
                        m.folded = true;
                        m.inject.extend(click(p, egui::PointerButton::Primary));
                    }
                }
                Step::Dpi => ctx.set_pixels_per_point(m.ppp + 0.25),
                Step::DpiBack => ctx.set_pixels_per_point(m.ppp),
                Step::Enter => m.inject.extend(key(Key::Enter)),
                Step::Esc => m.inject.extend(key(Key::Escape)),
                Step::ComboScroll | Step::ComboOpen | Step::ComboReopen | Step::ComboPick | Step::ComboBack => {
                    let within = combo_area(ctx, dlg, m.scenes[m.idx] == "main");
                    let list = combo_list(ctx, within);
                    if !m.combo.again {
                        m.combo.tries = 0;
                    }
                    m.combo.again = false;
                    if step == Step::ComboScroll && m.combo.tries == 0 && m.combo.i == 0 {
                        m.combo.n = list.len();
                    }
                    let c = list.get(m.combo.i).cloned();
                    let pop = popup_rect(ctx).filter(|_| egui::Popup::is_any_open(ctx));
                    if step == Step::ComboScroll && m.combo.tries == 0 {
                        egui::Popup::close_all(ctx);
                    }
                    let wheel_at = egui::pos2(within.center().x, within.top() + within.height() * 0.55);
                    match (step, c) {
                        (Step::ComboScroll | Step::ComboReopen, Some(c)) if !is_shown(ctx, c.rect, within) && m.combo.tries < 16 && (step == Step::ComboScroll || !m.combo.skip) => {
                            // 점 단위로 필요한 만큼 굴려 보이게 한다 (보일 때까지 이 단계를 되풀이)
                            let dy = within.center().y - c.rect.center().y;
                            m.inject.push_back(wheel_point(wheel_at, dy));
                            m.combo.again = true;
                        }
                        (Step::ComboOpen, c) => {
                            m.combo.orig = None;
                            m.combo.empty = false;
                            m.combo.skip = c.as_ref().is_none_or(|c| !is_shown(ctx, c.rect, within));
                            if let Some(c) = c.filter(|_| !m.combo.skip) {
                                m.combo.value = c.value.clone();
                                egui::Popup::close_all(ctx);
                                if let Some(part) = clickable_part(c.rect, within) {
                                    m.inject.extend(click(part.center(), egui::PointerButton::Primary));
                                }
                            }
                        }
                        (Step::ComboReopen, Some(c)) if !m.combo.skip => {
                            egui::Popup::close_all(ctx);
                            if let Some(part) = clickable_part(c.rect, within) {
                                m.inject.extend(click(part.center(), egui::PointerButton::Primary));
                            }
                        }
                        (Step::ComboPick | Step::ComboBack, Some(c)) if !m.combo.skip => {
                            if let Some(pop) = pop {
                                let items = popup_items(ctx, pop, c.group);
                                if step == Step::ComboPick && m.combo.tries == 0 {
                                    m.combo.orig = items.iter().position(|n| n.selected);
                                    m.combo.empty = items.is_empty();
                                }
                                let target = if step == Step::ComboPick {
                                    items.iter().position(|n| !n.selected && n.enabled && pop.contains_rect(n.rect))
                                } else {
                                    m.combo.orig
                                };
                                match target.and_then(|k| items.get(k)) {
                                    Some(it) if pop.contains_rect(it.rect) => m.inject.extend(click(it.rect.center(), egui::PointerButton::Primary)),
                                    Some(it) if m.combo.tries < 12 => {
                                        let dy = if it.rect.center().y > pop.center().y { -1.0 } else { 1.0 };
                                        m.inject.push_back(wheel(pop.center(), dy));
                                        m.combo.again = true;
                                    }
                                    _ => egui::Popup::close_all(ctx),
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        self.mouse = Some(m);
    }

    /// 프레임 끝: 단계가 끝났으면 크기를 재서 적고 다음 단계로
    pub(super) fn mouse_end(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.mouse.take() else { return };
        if m.shot_pending.is_some() {
            self.mouse = Some(m);
            return;
        }
        m.frame += 1;
        let step = m.steps[m.step];
        let (frames, ms) = wait_of(step);
        if m.frame < frames || m.since.elapsed().as_millis() < ms || !m.inject.is_empty() {
            self.mouse = Some(m);
            return;
        }
        if step == Step::Show {
            if let Some(want) = uitest::env_inner_size() {
                let cur = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
                if let Some(sz) = cur {
                    if ((sz.x - want.x).abs() > 8.0 || (sz.y - want.y).abs() > 8.0) && m.frame < 48 {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
                        self.mouse = Some(m);
                        return;
                    }
                }
            }
        }
        let tag = m.tag();
        let scene_is_main = m.scenes[m.idx] == "main";
        let dlg = top_dialog(ctx);
        let screen = ctx.content_rect();
        let mut shot: Option<&str> = None;
        let mut verdict = String::from("OK");
        // 창을 줄였다 되돌리면 스크롤 칸이 줄 단위로 맞춰져(반만 걸린 줄을 빼므로) 높이가 한 줄(가장 높은 줄 기준 40점) 안에서 달라질 수 있다. 휠·접기 단계는 엄격하게 3점
        let slack = if matches!(step, Step::Restore | Step::DpiBack) { 40.0 } else { 3.0 };
        let same_as = |a: Rect, b: Rect| (a.width() - b.width()).abs() <= 3.0 && (a.height() - b.height()).abs() <= slack;
        match (dlg, scene_is_main) {
            // Enter·Esc 는 대화상자를 닫을 수 있다 (닫혀도 정상, 멈추거나 죽지만 않으면 됨)
            (None, false) if matches!(step, Step::Enter | Step::Esc) => verdict = "OK\tclosed".into(),
            (None, false) if step != Step::Show && m.base.is_some() => verdict = "MISSING".into(),
            (Some(r), false) => {
                if step == Step::Base {
                    m.base = Some(r);
                    m.reference = Some(r);
                    m.gaps = gap_points(ctx, r);
                    shot = Some("base");
                }
                if step != Step::Dpi && !screen.expand(1.0).contains_rect(r) {
                    verdict = format!("OFFSCREEN\t{}", fmt(r));
                }
                match step {
                    Step::WheelDown | Step::WheelUp | Step::Middle | Step::Gaps | Step::Rapid | Step::DragTitle | Step::DragFarBR | Step::DragFarTL | Step::DragBack | Step::DragBody | Step::Tab | Step::Restore | Step::DpiBack => {
                        if let Some(b) = m.reference {
                            if !same_as(r, b) {
                                verdict = format!("{}\t{} -> {}", if r.height() < b.height() { "SHRINK" } else { "GROW" }, fmt(b), fmt(r));
                            }
                        }
                        if step == Step::Restore {
                            shot = Some("restore");
                        }
                        if step == Step::WheelDown {
                            shot = Some("wheel");
                        }
                        if step == Step::Tab {
                            shot = Some("pre");
                        }
                    }
                    Step::ResizeMin => shot = Some("min"),
                    Step::ResizeBig => shot = Some("big"),
                    Step::Dpi => shot = Some("dpi"),
                    Step::Fold | Step::Unfold => {
                        if m.folded {
                            if let Some(b) = m.base {
                                if r.height() < (b.height() * 0.5).min(screen.height() * 0.5) {
                                    verdict = format!("SHRINK\t{} -> {}", fmt(b), fmt(r));
                                }
                            }
                            m.reference = Some(r);
                            shot = Some(if step == Step::Fold { "fold" } else { "unfold" });
                        }
                    }
                    Step::FoldWheel | Step::UnfoldWheel if m.folded => {
                        if let Some(b) = m.reference {
                            if !same_as(r, b) {
                                verdict = format!("{}\t{} -> {}", if r.height() < b.height() { "SHRINK" } else { "GROW" }, fmt(b), fmt(r));
                            }
                        }
                        shot = Some(if step == Step::FoldWheel { "fold-wheel" } else { "unfold-wheel" });
                    }
                    _ => {}
                }
                // 제목 줄 끌기: 실제로 그 자리로 옮겨졌는지 (예전엔 창이 꼼짝 않아도 크기·화면 안만 보고 통과했음)
                let photo = m.scenes.get(m.idx).is_some_and(|s| NO_HEADER.contains(&s.as_str()));
                if matches!(step, Step::DragTitle | Step::DragFarBR | Step::DragFarTL | Step::DragBack) && !photo {
                    if let Some((from, want)) = m.drag_expect {
                        let gone = r.min - from.min;
                        let need = want - from.min;
                        // 끌어 옮긴 뒤 창 자리가 화면 안으로 눌러 담은 기대 자리(want)와 4점 넘게 다르면 NOMOVE (창이 꼼짝 않은 경우도 여기 걸림)
                        if (r.min - want).length() > 4.0 {
                            let why = format!("NOMOVE\twanted {} got {} (moved {:.0},{:.0} of {:.0},{:.0})", fmt_pos(want), fmt_pos(r.min), gone.x, gone.y, need.x, need.y);
                            verdict = if verdict == "OK" { why } else { format!("{verdict}\t{why}") };
                        }
                    }
                }
            }
            _ => {
                if step == Step::Base {
                    shot = Some("base");
                    m.gaps = gap_points(ctx, screen.shrink(60.0));
                }
                if matches!(step, Step::ResizeMin | Step::Restore | Step::Dpi) {
                    shot = Some(match step {
                        Step::ResizeMin => "min",
                        Step::Restore => "restore",
                        _ => "dpi",
                    });
                }
            }
        }
        if matches!(step, Step::ComboScroll | Step::ComboOpen | Step::ComboPick | Step::ComboReopen | Step::ComboBack) {
            let within = combo_area(ctx, dlg, scene_is_main);
            let size = if m.steps[..m.step].contains(&Step::ResizeMin) { "min-" } else { "" };
            let i = m.combo.i;
            let now = combo_list(ctx, within).get(i).cloned();
            let pop = popup_rect(ctx).filter(|_| egui::Popup::is_any_open(ctx));
            // 아직 굴리는 중이거나, 열리지 않아 한 번 더 누를 때는 줄을 적지 않고 같은 단계를 되풀이
            if !m.combo.again && matches!(step, Step::ComboOpen | Step::ComboReopen) && !m.combo.skip && pop.is_none() && m.combo.tries < 2 {
                m.combo.again = true;
            }
            if m.combo.again {
                m.combo.tries += 1;
                m.frame = 0;
                self.mouse = Some(m);
                return;
            }
            let mut notes: Vec<String> = vec![];
            let mut bad: Option<String> = None;
            match step {
                Step::ComboScroll if i == 0 => notes.push(format!("combos={}", m.combo.n)),
                Step::ComboOpen if m.combo.skip => match &now {
                    None if m.combo.n > 0 => notes.push(format!("combo {i} gone")),
                    Some(c) => bad = Some(format!("combo {i} cannot be reached {}", fmt(c.rect))),
                    None => {}
                },
                Step::ComboOpen | Step::ComboReopen if !m.combo.skip => match (pop, &now) {
                    (Some(pr), Some(c)) => {
                        let items = popup_items(ctx, pr, c.group);
                        if !screen.expand(1.0).contains_rect(pr) {
                            bad = Some(format!("combo {i} list off screen {}", fmt(pr)));
                        } else if let Some(n) = items.iter().find(|n| n.rect.right() > pr.right() + 1.0 || n.rect.left() < pr.left() - 1.0) {
                            bad = Some(format!("combo {i} item cut: {}", n.label));
                        } else if find_text_rect(ctx, &c.value, c.rect.expand(2.0)).is_some_and(|t| t.right() > c.rect.right() + 1.0) {
                            bad = Some(format!("combo {i} text cut: {}", c.value));
                        }
                        if step == Step::ComboOpen {
                            notes.push(format!("combo {}/{} items={}", i + 1, m.combo.n, items.len()));
                            if items.is_empty() {
                                notes.push("no choices".into());
                            }
                            shot = Some(if size.is_empty() { "combo-open" } else { "min-combo-open" });
                        }
                    }
                    _ => bad = Some(format!("combo {i} did not open")),
                },
                Step::ComboPick if !m.combo.skip && !m.combo.empty => match &now {
                    None => bad = Some(format!("combo {i} gone after pick")),
                    Some(c) if pop.is_some() => bad = Some(format!("combo {i} list stayed open ({})", c.value)),
                    Some(c) if c.value == m.combo.value => notes.push(format!("combo {i} one choice")),
                    Some(c) => {
                        notes.push(format!("combo {i} {} -> {}", m.combo.value, c.value));
                        if m.combo.orig.is_none() {
                            notes.push("nothing was selected before".into());
                        }
                        shot = Some(if size.is_empty() { "combo-picked" } else { "min-combo-picked" });
                    }
                },
                Step::ComboBack if !m.combo.skip && !m.combo.empty && m.combo.orig.is_some() && now.as_ref().is_none_or(|c| c.value != m.combo.value) => {
                    bad = Some(format!("combo {i} not back to {}", m.combo.value));
                }
                _ => {}
            }
            if matches!(step, Step::ComboPick | Step::ComboBack) {
                egui::Popup::close_all(ctx);
            }
            for n in notes {
                verdict = format!("{verdict}\t{n}");
            }
            if let Some(why) = bad {
                verdict = if verdict == "OK" { format!("COMBO\t{why}") } else { format!("{verdict}\tCOMBO\t{why}") };
            }
        }
        if m.scenes.get(m.idx).is_some_and(|s| s == "firstrunmode") {
            if let Some(r) = dlg {
                if matches!(step, Step::Base | Step::ResizeMin | Step::Restore | Step::DpiBack) {
                    if let Some(why) = mode_buttons_align(ctx, r) {
                        if verdict == "OK" || verdict.starts_with("OK\t") {
                            verdict = format!("ALIGN\t{why}");
                        } else {
                            verdict = format!("{verdict}\tALIGN\t{why}");
                        }
                    }
                }
            }
        }
        if matches!(step, Step::Base | Step::ResizeMin | Step::Restore | Step::DpiBack) {
            let area = dlg.filter(|_| !scene_is_main).unwrap_or(screen);
            if let Some(why) = half_cut_line(ctx, area) {
                if verdict == "OK" || verdict.starts_with("OK\t") {
                    verdict = format!("HALFCUT\t{why}");
                } else {
                    verdict = format!("{verdict}\tHALFCUT\t{why}");
                }
            }
            if let Some(why) = badge_wrap_or_clip(ctx, area) {
                if verdict == "OK" || verdict.starts_with("OK\t") {
                    verdict = format!("BADGE\t{why}");
                } else {
                    verdict = format!("{verdict}\tBADGE\t{why}");
                }
            }
            if let Some(why) = midword_break_in(ctx, area) {
                if verdict == "OK" || verdict.starts_with("OK	") {
                    verdict = format!("NO-MIDWORD-BREAK	{why}");
                } else {
                    verdict = format!("{verdict}	NO-MIDWORD-BREAK	{why}");
                }
            }
        }
        if step != Step::Show {
            m.lines.push(format!("{tag}\t{:?}\t{verdict}", step));
        }
        if let (Some(name), Some(_)) = (shot, m.shots.as_ref()) {
            let name = if name.contains("combo") { format!("{name}{}", m.combo.i) } else { name.to_string() };
            m.shot_pending = Some((name, if scene_is_main { None } else { dlg }));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        m.frame = 0;
        m.step += 1;
        if step == Step::ComboBack {
            if m.combo.i + 1 < m.combo.n {
                m.combo.i += 1;
                m.step -= 5;
            } else {
                m.combo.i = 0;
            }
            egui::Popup::close_all(ctx);
        }
        if m.step >= m.steps.len() {
            m.step = 0;
            m.idx += 1;
            // 장면마다 결과를 덧붙여 두어, 중간에 멈춰도 거기까지는 남는다
            let done = m.idx >= m.scenes.len();
            if done {
                m.lines.push(format!("DONE\t{}\t{}\t{}", hamsooni_zip::i18n::lang(), m.ppp, theme_tag()));
            }
            let lines = std::mem::take(&mut m.lines);
            let wrote = std::fs::OpenOptions::new().create(true).append(true).open(&m.out).and_then(|mut f| lines.iter().try_for_each(|l| writeln!(f, "{l}")));
            if let Err(e) = wrote {
                eprintln!("mouse: report {}: {e}", m.out.display());
            }
            if done {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
        self.mouse = Some(m);
    }
}

#[cfg(test)]
mod combo_reach_tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    }

    /// 고를 수 있을 만큼 보이는 겹침만 인정 (12점 미만은 없음)
    #[test]
    fn clickable_part_requires_enough_overlap() {
        let vis = r(0.0, 0.0, 200.0, 100.0);
        let ok = r(0.0, 80.0, 80.0, 40.0);
        assert_eq!(clickable_part(ok, vis).map(|p| p.height()), Some(20.0));
        let sliver = r(0.0, 95.0, 80.0, 20.0);
        assert!(clickable_part(sliver, vis).is_none());
        assert!(clickable_part(r(0.0, 200.0, 80.0, 20.0), vis).is_none());
    }

    /// 가장 많이 겹치고 가운데가 가까운 창 번호
    #[test]
    fn dialog_group_picks_overlapping_window() {
        let dlg = r(100.0, 50.0, 200.0, 300.0);
        let wins = vec![(1, r(0.0, 0.0, 800.0, 600.0)), (2, dlg)];
        assert_eq!(dialog_group(&wins, dlg), Some(2));
        assert_eq!(dialog_group(&[(1, r(0.0, 0.0, 10.0, 10.0))], dlg), None);
        let slim = r(100.0, 50.0, 200.0, 50.0);
        assert_eq!(dialog_group(&[(3, slim)], dlg), None);
    }

    /// 아래 창의 펼침 목록은 위 대화상자에 속하지 않음
    #[test]
    fn combo_under_other_dialog_is_excluded() {
        let dlg = r(100.0, 50.0, 200.0, 300.0);
        let combo = r(120.0, 200.0, 160.0, 24.0);
        assert!(!combo_in_dialog(combo, 1, dlg, Some(2), None, None));
        assert!(combo_in_dialog(combo, 2, dlg, Some(2), None, None));
    }

    /// 스크롤로 대화상자 위·아래에 있는 같은 창의 목록은 포함
    #[test]
    fn scrolled_combo_below_dialog_is_included() {
        let dlg = r(100.0, 50.0, 200.0, 300.0);
        let below = r(120.0, 360.0, 160.0, 24.0);
        let above = r(120.0, 10.0, 160.0, 24.0);
        assert!(combo_in_dialog(below, 1, dlg, None, None, None));
        assert!(combo_in_dialog(above, 1, dlg, None, None, None));
        let side = r(400.0, 100.0, 160.0, 24.0);
        assert!(!combo_in_dialog(side, 1, dlg, None, None, None));
    }
}
