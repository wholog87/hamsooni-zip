use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Align, CornerRadius, Layout, Margin, RichText, Sense, Stroke};
use egui_extras::{Column, TableBuilder};
use hamsooni_zip::browse::{list_rows, parent_of, Row, SortKey};
use hamsooni_zip::compress::{compress, AiIndexAccess, CompressOptions, CompressReport, Format, Level, Method};
use hamsooni_zip::limits::Limits;
use hamsooni_zip::extract::{extract_listing, ExtractOptions, ExtractReport};
use hamsooni_zip::model::{human_size, Control};
use hamsooni_zip::open::ArchiveListing;
use hamsooni_zip::secret::Secret;
use hamsooni_zip::desktop;
use hamsooni_zip::{t, tp};
use zeroize::Zeroize;
use hamsooni_zip::tempdir::TempRoot;
use hamsooni_zip::diag::{self, Field};
use hamsooni_zip::{platform, Error};

mod about;
mod actions;
mod audit;
mod mouse;
mod batch3;
mod chrome;
mod noticelog_ui;
mod eta;
mod avscan_ui;
mod compare_ui;
mod content;
mod compress_ui;
mod dialogs;
mod nativedlg;
mod done;
mod easy;
mod idea;
mod settings_idea;
mod core_text;
mod keys;
mod list;
mod local;
mod menubar;
mod merge;
mod addclash;
#[cfg(not(feature = "store"))]
mod newhome_ui;
mod pane;
mod results_ui;
mod risky_ui;
mod tidy;
#[cfg(test)]
pub(crate) mod state_tests;
#[cfg(test)]
mod quickzip_tests;
mod safety;
mod setmove;
mod sendcheck_ui;
mod props_ui;
mod quickzip_ui;
pub(crate) use quickzip_ui::WINDOW_SIZE as QUICK_WINDOW_SIZE;
mod rename_ui;
mod indexold_ui;
mod undo_ui;
mod note_toast;
mod splitask;
mod tools;
mod savefolder;
mod schedule_ui;
mod schedule_cal;
#[cfg(not(feature = "store"))]
mod moved_ui;
#[cfg(not(feature = "store"))]
#[path = "app/install_ui.rs"]
mod seam;
#[cfg(feature = "store")]
#[path = "app/store_ui.rs"]
mod seam;
mod assoc_icons;
mod lock_ui;
mod pw_idle;
mod uitest;
mod wheel;
use local::{apply_click, ArchDrag, LocalDrag};
use tools::{OpenWithDlg, RetryOp};

struct DocHost {
    child: std::process::Child,
    run: TempRun,
}
use safety::{AfterEdit, Allow, Then};
use hamsooni_zip::tempdir::TempRun;

use std::collections::BTreeSet;
use hamsooni_zip::localfs::{LocalEntry, Place};
use crate::theme::{self, Palette};
use crate::widgets;

/// 열 수 있는 확장자 (분할 조각 포함)
const ALL_EXTS: &[&str] = &[
    "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "iso", "001", "002", "003", "z01", "z02", "r00", "r01", "a00", "a01", "cab", "lzh", "lha", "arj", "wim", "esd", "cpio", "rpm", "deb", "xar", "pkg",
    "dmg", "msi", "chm", "vhd", "vhdx", "vmdk", "vdi", "qcow2", "img", "z", "lz", "lzma", "lz4", "taz", "tlz", "apk", "ipa", "jar", "war", "epub", "udf",
];

/// 프로그램이 시작될 때 무엇을 할지 (명령줄/탐색기 메뉴에서 옴)
#[derive(Clone)]
pub enum Startup {
    /// 인자만 온 것: exe 아이콘·바탕 화면 바로 가기에 끌어다 놓은 파일 (압축 파일이면 바로 알맞게 풀기)
    Paths(Vec<PathBuf>),
    /// 파일 연결로 두 번 눌러 연 것 (`--open`)
    Open(Vec<PathBuf>),
    Ctx(hamsooni_zip::ctxmenu::Verb, Vec<PathBuf>),
    UninstallGui,
    /// 예약 압축이 실패해 알림으로 열림 (`--schedule-report`)
    Schedules,
    /// 자동 풀기(SFX) exe 를 직접 실행했을 때: 자기 자신을 연다
    Sfx(PathBuf),
}

struct BatchItem {
    path: PathBuf,
    mode: hamsooni_zip::extract::Mode,
}

/// 여러 압축 파일 풀기 (하나씩 차례로, 각각 자기 폴더 옆에)
struct Batch {
    queue: VecDeque<BatchItem>,
    total: usize,
    placed: Vec<PathBuf>,
    ok: usize,
    failed: Vec<(String, String)>,
    /// 항목별 결과: 압축 파일마다 「이름 › 경로」
    rows: hamsooni_zip::results::ResultList,
    /// 실패는 아니지만 알릴 것 (손상된 파일을 빼고 풀었음·이름을 바꿨음)
    notes: Vec<String>,
    pw: Option<Secret>,
    /// 입력한 암호를 남은 압축 파일에도 쓸지 (기본 예, 메모리에만)
    keep_pw: bool,
    /// 암호를 직접 입력한 압축 파일 (그 밖의 파일에서 틀리면 '앞 암호가 안 맞음'으로 안내)
    pw_typed_for: Option<PathBuf>,
    carried_failed: bool,
    /// 풀지 않고 검사만 (결과는 「자세히」 창에 압축 파일마다 한 줄)
    test: bool,
    /// 쉬운 모드에서 시작한 풀기 (원본 옆에 쓸 수 없으면 바탕 화면, 끝 알림을 쉬운 말로)
    easy: bool,
    /// 여러 압축 파일을 한 폴더에 풀 때 그 폴더 (없으면 각 압축 파일 옆)
    into: Option<PathBuf>,
    /// 원본 옆에도 바탕 화면에도 풀 수 없어 사용자에게 물어 고른 폴더 (남은 압축 파일에도 같은 곳, 다시 묻지 않음)
    picked: Option<PathBuf>,
}

enum Done {
    Batch(BatchItem, Result<ExtractReport, Error>),
    Opened(Result<ArchiveListing, Error>),
    Extracted(Result<(ExtractReport, PathBuf), Error>),
    Compressed(Result<CompressReport, Error>),
    /// 옛 압축 파일에 목차 넣기 (파일마다 결과)
    IndexedOld(Result<Vec<hamsooni_zip::indexold::ItemResult>, Error>),
    Modified(Result<hamsooni_zip::modify::ModifyReport, Error>),
    Tested(Result<ExtractReport, Error>),
    Previewed(Result<(PathBuf, TempRun), Error>),
    OpenedWith(Result<(Vec<PathBuf>, TempRun, usize), Error>),
    DocPreview(Result<(PathBuf, TempRun), Error>),
    /// ZIP 고치기
    Repaired(Result<hamsooni_zip::ziprepair::RepairReport, Error>),
    /// 열린 압축 파일(조각마다)의 SHA-256
    Hashed(Result<Vec<(PathBuf, String)>, Error>),
    /// plan2 5: 끌어다 놓은 영수증 검사
    Receipt(PathBuf, Result<hamsooni_zip::receipt::Check, Error>),
    /// xx: 백신으로 검사 (압축 파일 이름, 결과)
    AvScanned(String, avscan_ui::AvResult),
}

/// 작업 중에만 존재하는 상태. 작업 스레드는 일이 끝나면 스스로 종료 (상주 스레드 없음).
struct Job {
    rx: Receiver<Done>,
    ctl: Control,
    label: String,
    kind: &'static str,
    started: std::time::Instant,
    /// 풀기 세부 단계 회색 줄 (보여 주는 글과 마지막으로 바꾼 때)
    step_view: StepView,
    /// 속도·남은 시간
    meter: RateMeter,
}

/// 풀기 진행 줄 아래 회색 작은 글씨 한 줄. 실제 코드가 들어간 단계(`Control::step`)만 보여 준다.
#[derive(Default)]
struct StepView {
    text: Option<String>,
    changed: Option<std::time::Instant>,
}

/// 글씨를 바꾸는 가장 짧은 간격 (0.3~0.5초 사이)
const STEP_REFRESH: Duration = Duration::from_millis(400);
/// 이보다 빨리 끝나는 작업에서는 아예 보이지 않음
const STEP_HIDE_UNDER: Duration = Duration::from_secs(1);

/// 세부 단계 이름 (없는 단계는 None — 하지 않는 일을 보여 주지 않음)
fn step_text(step: hamsooni_zip::model::Step, done: u64, total: u64) -> Option<String> {
    use hamsooni_zip::model::Step;
    Some(match step {
        Step::None => return None,
        Step::Write => t!("파일 쓰는 중 {a0}/{a1}", a0 = done.min(total), a1 = total).to_string(),
        Step::Test => t!("내용을 확인하는 중 {a0}/{a1}", a0 = done.min(total), a1 = total).to_string(),
        Step::CloseWait => t!("파일을 마무리하는 중").to_string(),
        Step::FolderTimes => t!("폴더 날짜를 맞추는 중").to_string(),
        Step::Place => t!("제자리로 옮기는 중").to_string(),
        Step::Motw => t!("인터넷에서 받은 파일 표시를 붙이는 중").to_string(),
        Step::Attrs => t!("파일 속성을 되돌리는 중").to_string(),
        Step::AvCheck => t!("백신 검사 결과를 확인하는 중").to_string(),
        Step::Cleanup => t!("임시 파일을 정리하는 중").to_string(),
        Step::Scan => t!("파일 목록을 읽는 중").to_string(),
        Step::Flush => t!("디스크에 저장하는 중").to_string(),
        Step::Split => t!("조각으로 나누는 중").to_string(),
        Step::Salvage => t!("살릴 수 있는 항목을 찾는 중…").to_string(),
    })
}

impl StepView {
    /// 지금 보여 줄 글. 작업이 1초를 넘기기 전에는 None, 글은 STEP_REFRESH 에 한 번까지만 바뀐다.
    fn tick(&mut self, ctl: &Control, elapsed: Duration, now: std::time::Instant) -> Option<&str> {
        use std::sync::atomic::Ordering::Relaxed;
        if elapsed < STEP_HIDE_UNDER {
            return None;
        }
        if self.changed.is_none_or(|c| now.duration_since(c) >= STEP_REFRESH) {
            let cur = step_text(ctl.step(), ctl.files_done.load(Relaxed), ctl.files_total.load(Relaxed));
            if cur != self.text || self.changed.is_none() {
                self.text = cur;
                self.changed = Some(now);
            }
        }
        self.text.as_deref()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum NoticeKind {
    Ok,
    Error,
    /// 사용자가 직접 취소한 경우: 오류가 아니므로 빨간 카드·빨간 작업 표시줄을 쓰지 않는다
    Info,
}

/// 작업 실패 알림. 사용자가 취소했으면 오류(빨강)가 아니라 안내(Info)로, 같은 말을 두 번 쓰지 않는다.
fn failure_notice(e: &Error, failed_title: &str) -> Notice {
    if matches!(e, Error::Cancelled) {
        Notice { details: None, kind: NoticeKind::Info, title: t!("취소했어요").into(), lines: vec![], reveal: None }
    } else {
        Notice { details: None, kind: NoticeKind::Error, title: failed_title.into(), lines: vec![e.to_string()], reveal: None }
    }
}


/// 작업 표시줄 막대 상태: 작업 중이면 진행, 오류 알림이면 빨강, 그 외(취소 안내 포함)는 없음
fn taskbar_bar(job_fraction: Option<f32>, notice: Option<NoticeKind>) -> crate::taskbar::Bar {
    match (job_fraction, notice) {
        (Some(f), _) => crate::taskbar::Bar::Progress((f.clamp(0.0, 1.0) * 1000.0) as u16),
        (None, Some(NoticeKind::Error)) => crate::taskbar::Bar::Error,
        _ => crate::taskbar::Bar::None,
    }
}

struct Notice {
    kind: NoticeKind,
    title: String,
    lines: Vec<String>,
    reveal: Option<PathBuf>,
    /// 풀기 결과 목록: 있으면 「자세히」 단추 (실패·건너뜀이 있거나 설정을 켰을 때)
    details: Option<std::sync::Arc<hamsooni_zip::results::ResultList>>,
}

/// 암호 입력칸: 버려질 때 0 으로 덮어쓴다.
/// 처음부터 넉넉한 자리로 만들어, 글자가 늘 때 버퍼를 옮기며 덮이지 않은 예전 조각을 남기지 않는다.
struct PwField(String);

/// 암호 칸 자리 (글자 수가 아니라 바이트. 이보다 길면 한 번 옮겨지지만 드묾)
const PW_FIELD_CAP: usize = 256;

impl Default for PwField {
    fn default() -> Self {
        PwField(String::with_capacity(PW_FIELD_CAP))
    }
}

impl Drop for PwField {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl PwField {
    fn take_secret(&mut self) -> Secret {
        let s = Secret::new(&self.0);
        self.0.zeroize();
        self.0.clear();
        s
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SplitChoice {
    None,
    /// 메일용 — 조각 크기는 고른 메일 서비스(`PendingCompress::mail`)로: 10MB급 9MB / 지메일·아웃룩 13MB
    Email,
    Mb10,
    Mb100,
    /// FAT32 USB (파일 하나 4GB 미만 → 4095MB)
    Fat32,
    Custom,
}

/// 압축 설정 창 (파일을 고르거나 끌어다 놓은 뒤 나타남)
struct PendingCompress {
    inputs: Vec<PathBuf>,
    format: Format,
    method: Method,
    level: Level,
    pw: PwField,
    pw2: PwField,
    /// 「암호 걸기」 체크 (끄면 입력한 암호는 쓰지 않고 지움)
    use_pw: bool,
    solid: bool,
    hide_names: bool,
    split: SplitChoice,
    custom_mb: String,
    /// 변환이면 원본 압축 파일 (저장 위치를 고른 뒤 형식만 바꿔 새로 만듦)
    convert_from: Option<PathBuf>,
    /// ZIP 을 자동 풀기 exe 로 만들기
    sfx: bool,
    /// ZIP 항목 이름을 CP949 로 저장 (윈도우 기본 압축 폴더 호환)
    legacy_names: bool,
    /// ZIP 암호를 옛 방식(ZipCrypto)으로: 윈도우 탐색기에서도 열리지만 약함 (기본 꺼짐 = AES-256)
    zip_crypto: bool,
    /// 목차 ZIP (ZIP 일 때만, 옵션 필드명은 ai_zip): 맨 앞 목차 파일 + 파일마다 따로 압축. 나누기는 함께 못 씀. 암호는 상세 모드에서 목차 공개/비공개와 AES-256만
    ai_zip: bool,
    /// 상세 모드에서 암호를 쓸 때 목차 공개/비공개. None 이면 아직 고르지 않음 (기본값 없음)
    ai_index_access: Option<AiIndexAccess>,
    /// 목차에 붙는 메모 (최대 AI_MEMO_MAX 자)
    ai_memo: String,
    /// 상세: 작아서 보통 ZIP으로 넘어가는 경우에도 목차를 넣기
    ai_index_always: bool,
    /// 「압축 파일 정보 지우기」 (설정의 기본값에서 시작)
    clean_info: bool,
    /// 그때 지울 것 (설정에서 기억한 것에서 시작)
    clean_items: hamsooni_zip::cleaninfo::CleanOpts,
    /// 여러 코어로 만들기 (설정에서 시작)
    fast: bool,
    /// 이미 압축된 파일은 그대로 담기 (설정에서 시작)
    keep_compressed: bool,
    /// 이름 뒤에 오늘 날짜 (설정에서 시작, 고른 것을 기억)
    name_date: bool,
    /// 「 보내기 좋게」 (Deflate ZIP + 정보 지우기 + 메일용 나누기).
    /// 창의 값에서 매 화면 다시 셈 (`mail_ready`) — 위 칩·왼쪽 나누기· 목적 단추가 늘 같은 것을 가리킴
    send: bool,
    /// 넣을 것 안에서 찾은 개발 폴더, 한도에 걸려 다 못 봤는지, 빼기로 했는지 (기본 꺼짐 — 묻기만)
    dev: Vec<hamsooni_zip::devdirs::DevDir>,
    dev_cut: bool,
    dev_exclude: bool,
    /// plan2 4: 내용으로 지은 이름 제안 조각(설정에서 끄지 않았고 기본 이름이 의미 없을 때만)과, 그 제안을 쓰기로 했는지
    name_hint: Option<hamsooni_zip::namesuggest::Parts>,
    name_pick: bool,
    /// plan2 3: 결과 크기 가늠
    est: compress_ui::EstState,
    /// plan2 5: 영수증 수준 (0 끔·1 요약만·2 파일 목록·3 파일별 SHA-256). 설정 값에서 시작, 이 압축에만
    receipt: u8,
    /// 암호 압축에 「파일 목록」·「파일별 SHA-256」을 경고를 보고 그래도 켰는지 (이번 압축에만)
    receipt_pw_ok: bool,
    /// 경고 확인 창을 띄울 단계 (2·3)
    receipt_ask: Option<u8>,
    /// 메일용 나누기의 메일 서비스 갈래 (설정에서 시작, 바꾸면 기억)
    mail: hamsooni_zip::settings::MailKind,
    /// 저장 위치 (설정의 기본값에서 시작: 매번 묻기·원본과 같은 폴더·즐겨찾기). 이 압축에만
    save_to: hamsooni_zip::savedest::SaveDefault,
}

impl PendingCompress {
    /// 지금 보여 줄 제안 이름 (정보 지우기에서 시각을 지우면 시기 조각 없이)
    fn suggestion(&self) -> Option<String> {
        if self.convert_from.is_some() {
            return None;
        }
        self.name_hint.as_ref()?.name(self.clean_opts().time)
    }
    fn clean_opts(&self) -> hamsooni_zip::cleaninfo::CleanOpts {
        if self.clean_info {
            self.clean_items
        } else {
            hamsooni_zip::cleaninfo::CleanOpts::NONE
        }
    }
}

enum AskFor {
    Batch(PathBuf, hamsooni_zip::extract::Mode),
    Open(PathBuf),
    Extract(Option<PathBuf>),
    /// 고치기/검사/열어 보기 중 암호가 필요해서 물은 것 (받으면 마지막 일을 다시 함)
    Retry,
    /// 비공개 목차 ZIP 고치기에 암호가 필요함
    Repair(PathBuf),
}

/// 암호 입력 창
struct PwAsk {
    what: AskFor,
    input: PwField,
    wrong: bool,
}

pub struct App {
    tmp: TempRoot,
    listing: Option<Arc<ArchiveListing>>,
    cwd: String,
    query: String,
    content_search: bool,
    content_hits: BTreeSet<String>,
    content_job: Option<content::ContentJob>,
    content_status: Option<String>,
    content_locked: Vec<String>,
    content_pw: Option<content::ContentPw>,
    content_stats: content::ContentStats,
    sort: (SortKey, bool),
    rows: Vec<Row>,
    rows_dirty: bool,
    table_gen: u64,
    /// 압축 파일 창에서 고른 항목들 (압축 안의 전체 경로)
    sel: BTreeSet<String>,
    sel_anchor: Option<usize>,
    /// 키보드 Shift 고르기의 기준 줄
    key_anchor: Option<usize>,
    /// 키보드로 고른 줄까지 목록을 굴림 (한 번)
    scroll_to_row: Option<usize>,
    /// 다음 고치기(파일 넣기)에 「압축 파일 정보 지우기」를 쓰지 않음 (열어 본 파일 다시 넣기: 남의 압축 파일 주석을 지우지 않게)
    modify_plain: bool,
    /// 풀기 결과 창 (메모리에만)
    results_win: Option<results_ui::ResultsWin>,
    // ---- 왼쪽 내 PC 창
    local_dir: Option<PathBuf>,
    local_rows: Vec<LocalEntry>,
    local_err: Option<String>,
    local_trunc: bool,
    local_dirty: bool,
    local_sel: BTreeSet<PathBuf>,
    local_anchor: Option<usize>,
    local_scroll_gen: u64,
    last_sel: Option<Vec<String>>,
    batch: Option<Batch>,
    batch_continue: bool,
    batch_next_pending: bool,
    dark: bool,
    method: Method,
    level: Level,
    /// 압축 설정 창의 '한글 이름 호환' 기본값 (이번 실행 동안만 기억)
    legacy_names: bool,
    job: Option<Job>,
    notice: Option<Notice>,
    /// 같은 긴급 안내가 이어진 횟수 (1이면 숫자를 붙이지 않음)
    notice_repeat: u32,
    prior_reports: usize,
    notice_log: hamsooni_zip::noticelog::Log,
    notice_list_open: bool,
    about_open: bool,
    /// 숨은 그림: 정보 창 로고를 누른 수와 마지막으로 누른 시각(초), 사진이 떠 있는지, 사진 그림
    mascot_clicks: u8,
    mascot_last: f64,
    mascot_open: bool,
    mascot_tex: Option<egui::TextureHandle>,
    license_open: bool,
    terms_open: bool,
    pending: Option<PendingCompress>,
    split_ask: Option<splitask::SplitAsk>,
    send_check: Option<sendcheck_ui::SendCheck>,
    rename_ui: Option<rename_ui::RenameUi>,
    /// 옛 압축 파일에 목차 넣기 확인 창
    indexold: Option<indexold_ui::IndexOld>,
    /// 목차를 넣은 뒤 안내 카드(이 제목)에 「압축 속 파일 찾기」 단추를 붙임
    indexold_offer: Option<String>,
    props_win: Option<hamsooni_zip::props::Props>,
    pv_pin: bool,
    #[cfg(not(feature = "store"))]
    moved_ask: Option<hamsooni_zip::desktop::Moved>,
    #[cfg(not(feature = "store"))]
    os_drift: Option<hamsooni_zip::desktop::DesktopDrift>,
    #[cfg(not(feature = "store"))]
    exe_place: Option<hamsooni_zip::desktop::Place>,
    /// 풀기를 마치고 폴더를 연 마지막 자리 (시험에서 확인)
    opened_after: Option<PathBuf>,
    /// 다음 `start_batch` 가 쓸 공통 대상 폴더
    batch_into: Option<PathBuf>,
    undo: Option<undo_ui::UndoToast>,
    /// 한 줄 안내 (놓은 파일을 받지 못함 · 압축 파일이 밖에서 바뀜)
    note_toast: Option<note_toast::NoteToast>,
    /// 지금 보는 압축 파일을 열 때의 크기·수정 시각 · 지난 프레임의 창 초점 (밖에서 바뀐 것 알리기)
    open_stamp: Option<note_toast::Stamp>,
    was_focused: Option<bool>,
    /// 이번 압축이 나눠 압축이면 Some(메일용인지) — 끝난 알림에 실제 개수
    split_note: Option<bool>,
    /// 쉬운 모드 창들 (압축 고르기·물어보기)과 아이콘에 놓은 압축 파일 묻기
    easy: easy::EasyState,
    ask: Option<PwAsk>,
    /// 이번 실행 동안만 기억하는 열기/풀기용 암호 (다른 압축 파일을 열면 지움)
    session_pw: Option<Secret>,
    /// 기억한 암호를 마지막으로 쓴(입력이 있던) 때. 15분 지나면 잊음 (pw_idle.rs)
    pw_last_use: std::time::Instant,
    /// 미리 보기 창 상태
    pv: Option<pane::Pv>,
    /// 설치된 복사본보다 이 exe 가 새것(Greater)/옛것(Less)이면 안내 카드
    #[cfg(not(feature = "store"))]
    upd: Option<std::cmp::Ordering>,
    /// 「새 집」 알림 카드 (무설치판, 켤 때·작업 뒤에만 계산)
    #[cfg(not(feature = "store"))]
    newhome: bool,
    #[cfg(not(feature = "store"))]
    downgrade_ask: bool,
    /// 다 푼 압축 파일(조각 모두)을 휴지통으로 보낼지 물을 때 그 파일들
    trash_offer: Option<Vec<PathBuf>>,
    /// 방금 만든 압축 파일의 SHA-256 (알림의 단추로 엶) / 지금 보여 주는 SHA-256 창
    hash_offer: Option<Vec<(PathBuf, String)>>,
    hash_view: Option<Vec<(PathBuf, String)>>,
    /// 「형식별 상태 보기」로 읽은 아이콘 상태 (누를 때만 읽음)
    icon_status: Option<Vec<desktop::ExtIcon>>,
    last_open: Option<PathBuf>,
    last_dest: Option<Option<PathBuf>>,
    #[cfg(not(feature = "store"))]
    desk: desktop::Status,
    /// 0=전체 설치, 1=부분 설치, 2=무설치(포터블)
    #[cfg(not(feature = "store"))]
    install_offer: u8,
    #[cfg(not(feature = "store"))]
    partial_program: bool,
    #[cfg(not(feature = "store"))]
    partial_shortcut: bool,
    #[cfg(not(feature = "store"))]
    partial_ctx: bool,
    /// 설치할 때 윈도우 11 새 메뉴에도 넣기 (기본 꺼짐)
    #[cfg(not(feature = "store"))]
    win11_menu: bool,
    #[cfg(not(feature = "store"))]
    remove_open: bool,
    #[cfg(not(feature = "store"))]
    remove_settings: bool,
    #[cfg(not(feature = "store"))]
    remove_exe: bool,
    #[cfg(not(feature = "store"))]
    remove_report: Option<Vec<String>>,
    /// 한가해진 뒤 작업 집합을 한 번 비울 시각 (시작 직후, 열기/풀기/압축이 끝난 직후)
    trim_at: Option<std::time::Instant>,
    // ---- 압축 파일 도구
    preview_runs: Vec<TempRun>,
    last_retry: Option<RetryOp>,
    open_with_dlg: Option<OpenWithDlg>,
    open_as_music: bool,
    doc_hosts: Vec<DocHost>,
    after_open: Option<Notice>,
    keep_cwd: Option<String>,
    /// plan2 1: 이 압축 파일이 열리면 이 항목을 골라 둠 (정리 창의 찾기에서 두 번 누름)
    select_after_open: Option<(PathBuf, String)>,
    /// plan2 2: 두 압축 파일 비교 창
    compare: Option<compare_ui::CompareWin>,
    /// plan2 5: 다음에 시작할 압축에 붙일 영수증 수준 (시작하면 0 으로)
    receipt_next: u8,
    /// 이번 압축의 영수증에 암호 압축이어도 자세한 단계를 허락했는지
    receipt_detail_ok: bool,
    /// 짝을 못 찾은 영수증 (영수증 경로, 못 찾은 이름들) — 「어느 파일과 맞춰 볼까요?」
    receipt_pick: Option<(PathBuf, Vec<String>)>,
    /// 고른 파일로 다시 맞춰 보는 중 (또 못 찾아도 다시 묻지 않음)
    receipt_picking: bool,
    /// xx: 악성코드 검사 결과 창
    avscan: Option<avscan_ui::AvWin>,
    confirm_del: Option<Vec<String>>,
    drop_choice: Option<Vec<PathBuf>>,
    /// 압축 파일과 다른 파일을 섞어 놓았을 때 (압축 파일들, 나머지)
    mixed_drop: Option<(Vec<PathBuf>, Vec<PathBuf>)>,
    /// 일반 모드 창에 압축 파일만 놓았을 때 「풀기 / 새 압축 파일로 만들기」 묻기
    drop_ask: Option<Vec<PathBuf>>,
    /// 지정 저장 폴더를 찾을 수 없거나 쓸 수 없을 때 묻기
    save_problem: Option<savefolder::SaveProblem>,
    /// 쉬운 모드에서 이번 한 번만 쓸 저장 위치 (묻는 창에서 고른 것)
    save_once: Option<hamsooni_zip::savedest::SaveDefault>,
    /// 설정에서 이름을 바꾸는 즐겨찾기 (번호, 고치는 글)
    save_rename: Option<(usize, String)>,
    /// 설정의 즐겨찾기 알림 (이미 있는 폴더 등)
    save_note: Option<String>,
    /// 일반·쉬운 모드에서 상세 모드 코어 수(33+)를 바꾸기 전 안내 (적힌 값, 고른 값)
    thread_warn: Option<(u16, u16)>,
    /// 예약 압축 창
    sched: schedule_ui::SchedUi,
    /// 설정 잠금
    lock: lock_ui::LockUi,
    /// 연 압축 파일의 '주의할 파일' (그 압축 파일 경로와 함께)
    risk: Option<(PathBuf, Arc<hamsooni_zip::risky::RiskReport>)>,
    risk_hidden: bool,
    risk_win: bool,
    risk_win_next: bool,
    /// 암호를 푼 뒤에 주의할 파일이 더 보임
    risk_after_unlock: bool,
    /// 압축 파일 정리 창 (닫으면 목록째 버림) / 지금 보이는지 (압축 파일을 열러 잠시 숨김)
    tidy: Option<tidy::TidyWin>,
    tidy_shown: bool,
    sfx_self: Option<PathBuf>,
    /// 끌어내기 뒤 egui 에게 '버튼 뗌'을 알릴 위치
    release_pending: Option<egui::Pos2>,
    /// 화면 배치 시험용 훅 (환경 변수가 없으면 아무 일도 안 함)
    hook: uitest::Hook,
    /// 글자 잘림 자동 검사 (HZ_UI_AUDIT 일 때만)
    audit: Option<audit::Audit>,
    /// 장면마다 되돌릴 처음 상태 (자동 검사 때만)
    scene_base: Option<audit::SceneBase>,
    /// 마우스 조작 자동 검사 (HZ_UI_MOUSE 일 때만)
    mouse: Option<mouse::Mouse>,
    /// 지금 작업의 원본·저장 위치 (실패했을 때 드라이브가 빠진 쪽을 알리려고)
    job_src: Vec<PathBuf>,
    /// 다음 작업이 만드는 압축 파일 (「실행 중」 표시에 적어, 갑자기 꺼졌을 때 무엇을 만들던 중이었는지 알려 줌)
    next_job_archive: Option<PathBuf>,
    job_dest: Option<PathBuf>,
    /// 드라이브가 빠져 지우지 못한 임시 파일을 다시 지워 본 때
    pending_check: std::time::Instant,
    /// 왼쪽 '내 PC' 창 보이기: None = 창 폭에 맞춰 자동(좁으면 접힘), Some = 사용자가 고른 값
    left_open: Option<bool>,
    // ---- 설정·첫 실행·도움말·진단 미리 보기
    settings: hamsooni_zip::settings::Settings,
    sys_dark: bool,
    first_run: Option<batch3::FirstRun>,
    settings_open: bool,
    /// 설정 창 왼쪽 목록(또는 좁은 화면의 위 목록)에서 고른 칸
    settings_page: batch3::SettingsPage,
    /// 설정 창 「햄순이 생각」에 지금 보여 주는 설명
    settings_idea_text: settings_idea::Text,
    /// 위 설명을 보여 준 설정 쪽 (다른 쪽으로 넘어가면 그 쪽의 기본 설명을 보이려고)
    settings_idea_page: batch3::SettingsPage,
    /// 왼쪽 즐겨찾기 「더 보기」
    fav_more: bool,
    /// 이름 고치는 즐겨찾기 칸
    fav_rename: Option<usize>,
    fav_rename_buf: String,
    /// 설정을 열 때 「압축 파일 정리」 칸으로 스크롤
    settings_jump_tidy: bool,
    /// 「…지우기 막기」를 끄기(지우기 켜기) 전에 띄우는 설명 창. 「지우기 켜기」를 눌러야만 값이 바뀜
    del_allow_ask: Option<batch3::DelAllow>,
    setmove: setmove::SetMove,
    help_open: bool,
    help_topic: Option<&'static str>,
    help_tab: u8,
    diag_preview: Option<String>,
    /// 화면 시험용: 언어 펼침 목록을 연 채로
    lang_combo_open: u8,
    /// 작업 표시줄 진행 막대
    tb: crate::taskbar::Taskbar,
    /// 정보 창의 이름 이야기를 처음부터 펼칠지 (화면 확인용)
    story_default: bool,
    // ---- 물어보고 다시 하기 · 고친 임시 파일
    /// 다음 풀기 작업에 줄 허락 (작업 결과를 받으면 allow_last 로 옮겨지고 비워짐)
    zip_names: hamsooni_zip::zipname::NameEncoding,
    /// 다음 풀기를 '기존 폴더에 합쳐 풀기'로 (같은 이름 파일 처리 방법 포함) / 마지막 풀기의 그 설정 (다시 하기용)
    next_merge: Option<hamsooni_zip::extract::MergeChoices>,
    last_merge: Option<hamsooni_zip::extract::MergeChoices>,
    merge_ask: Option<merge::MergeAsk>,
    add_ask: Option<addclash::AddClashAsk>,
    allow: Allow,
    allow_last: Allow,
    confirm: Option<safety::Confirm>,
    edit_ask: Option<safety::EditAsk>,
    edit_flow: Option<safety::EditFlow>,
    /// 고친 파일을 다 정리했으니 창 닫기를 막지 않음
    close_ok: bool,
    /// 탐색기 「바로 ZIP 압축」의 작은 진행 창 (이 창일 때만)
    quick: Option<quickzip_ui::QuickRun>,
    /// 도구 막대 한 줄에 필요한 너비 (언어·글자 크기마다 달라서 지난 프레임에 잰 값)
    /// +F·메뉴 「이름 검색」: 다음 화면에서 검색 칸에 커서
    focus_search: bool,
    /// 화면 시험: 이 도구 막대 단추의 풍선 도움말을 늘 띄움
    ui_tip: Option<menubar::Tb>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, tmp: TempRoot, startup: Startup, prior_reports: usize) -> Self {
        crate::renderpick::log_presented(cc);
        Self::with_ctx(&cc.egui_ctx, tmp, startup, prior_reports)
    }

    /// 창 없이도 만들 수 있게 (화면 상태 시험용)
    pub(crate) fn with_ctx(egui_ctx: &egui::Context, tmp: TempRoot, startup: Startup, prior_reports: usize) -> Self {
        let sys_dark = egui_ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false);
        let settings = hamsooni_zip::settings::Settings::load();
        theme::set_color(settings.theme);
        let dark = batch3::dark_for(settings.brightness, sys_dark);
        theme::set_font_size(settings.font_size);
        theme::refresh_text_scale();
        hamsooni_zip::limits::set_keep_mac_files(settings.keep_mac_files);
        hamsooni_zip::expert::apply(settings.mode, settings.expert_tune);
        hamsooni_zip::tone::set_cute(settings.cute_tone);
        hamsooni_zip::clockfmt::apply(settings.clock_pref);
        hamsooni_zip::zippar::set_user_threads(settings.threads_in_use() as usize);
        let lang = hamsooni_zip::settings::effective_lang(&settings.lang);
        hamsooni_zip::i18n::set_lang(&lang);
        theme::install_fonts_for(egui_ctx, &lang);
        theme::apply(egui_ctx, dark);
        // 화면 읽기 프로그램에 넘기는 이름에서 그림 글자 빼기. 같은 종류는 한 번만 붙는다
        egui_ctx.add_plugin(widgets::SpokenNames);
        if std::env::var_os("HZ_UI_MOUSE_COMBO").is_some() {
            egui_ctx.add_plugin(mouse::ComboSpy);
        }
        // 첫 실행 안내: 그냥 실행했을 때만 (파일을 열거나 탐색기 메뉴로 실행했으면 다음 번에)
        let plain = matches!(&startup, Startup::Paths(p) if p.is_empty());
        let first_run = (plain && !settings.first_run_done).then(batch3::FirstRun::new);
        let mut app = App {
            tmp,
            listing: None,
            cwd: String::new(),
            query: String::new(),
            content_search: false,
            content_hits: BTreeSet::new(),
            content_job: None,
            content_status: None,
            content_locked: Vec::new(),
            content_pw: None,
            content_stats: Default::default(),
            sort: (SortKey::Name, true),
            rows: Vec::new(),
            rows_dirty: true,
            table_gen: 0,
            sel: BTreeSet::new(),
            sel_anchor: None,
            key_anchor: None,
            scroll_to_row: None,
            modify_plain: false,
            results_win: None,
            local_dir: hamsooni_zip::localfs::place_path(Place::Desktop).filter(|d| d.is_dir()).or_else(|| hamsooni_zip::localfs::place_path(Place::Home)),
            local_rows: Vec::new(),
            local_err: None,
            local_trunc: false,
            local_dirty: true,
            local_sel: BTreeSet::new(),
            local_anchor: None,
            local_scroll_gen: 0,
            last_sel: None,
            batch: None,
            batch_continue: false,
            batch_next_pending: false,
            dark,
            method: settings.zip_method_in_use(),
            level: settings.level.unwrap_or(Level::Normal),
            legacy_names: false,
            job: None,
            notice: None,
            notice_repeat: 1,
            prior_reports,
            notice_log: Default::default(),
            notice_list_open: false,
            about_open: false,
            mascot_clicks: 0,
            mascot_last: 0.0,
            mascot_open: false,
            mascot_tex: None,
            license_open: false,
            terms_open: false,
            pending: None,
            ask: None,
            session_pw: None,
            pw_last_use: std::time::Instant::now(),
            pv: None,
            #[cfg(not(feature = "store"))]
            downgrade_ask: false,
            trash_offer: None,
            hash_offer: None,
            hash_view: None,
            #[cfg(not(feature = "store"))]
            upd: if std::env::var_os("HZ_UI_SHOW").is_some() { None } else { desktop::cleanup_update_leftovers(); desktop::update_offer().filter(|o| o.is_ne()) },
            #[cfg(not(feature = "store"))]
            newhome: false,
            icon_status: None,
            last_open: None,
            last_dest: None,
            #[cfg(not(feature = "store"))]
            desk: desktop::Status::default(),
            #[cfg(not(feature = "store"))]
            install_offer: 0,
            #[cfg(not(feature = "store"))]
            partial_program: true,
            #[cfg(not(feature = "store"))]
            partial_shortcut: true,
            #[cfg(not(feature = "store"))]
            partial_ctx: true,
            #[cfg(not(feature = "store"))]
            win11_menu: false,
            #[cfg(not(feature = "store"))]
            remove_open: false,
            #[cfg(not(feature = "store"))]
            remove_settings: true,
            #[cfg(not(feature = "store"))]
            remove_exe: false,
            #[cfg(not(feature = "store"))]
            remove_report: None,
            trim_at: Some(std::time::Instant::now() + Duration::from_millis(2000)),
            preview_runs: Vec::new(),
            last_retry: None,
            open_with_dlg: None,
            open_as_music: false,
            doc_hosts: Vec::new(),
            after_open: None,
            keep_cwd: None,
            select_after_open: None,
            compare: None,
            receipt_next: 0,
            receipt_detail_ok: false,
            receipt_pick: None,
            receipt_picking: false,
            split_ask: None,
            send_check: None,
            rename_ui: None,
            indexold: None,
            indexold_offer: None,
            props_win: None,
            pv_pin: false,
            #[cfg(not(feature = "store"))]
            moved_ask: None,
            #[cfg(not(feature = "store"))]
            os_drift: None,
            opened_after: None,
            batch_into: None,
            #[cfg(not(feature = "store"))]
            exe_place: std::env::current_exe().ok().and_then(|e| hamsooni_zip::desktop::unstable_location(&e)),
            undo: None,
            note_toast: None,
            open_stamp: None,
            was_focused: None,
            split_note: None,
            easy: Default::default(),
            avscan: None,
            confirm_del: None,
            hook: uitest::Hook::from_env(),
            audit: audit::Audit::from_env(),
            scene_base: None,
            mouse: mouse::Mouse::from_env(),
            job_src: Vec::new(),
            next_job_archive: None,
            job_dest: None,
            pending_check: std::time::Instant::now(),
            left_open: None,
            drop_choice: None,
            mixed_drop: None,
            drop_ask: None,
            save_problem: None,
            save_once: None,
            save_rename: None,
            save_note: None,
            thread_warn: None,
            sched: Default::default(),
            lock: Default::default(),
            risk: None,
            risk_hidden: false,
            risk_win: false,
            risk_win_next: false,
            risk_after_unlock: false,
            tidy: None,
            tidy_shown: false,
            sfx_self: None,
            release_pending: None,
            settings,
            sys_dark,
            first_run,
            settings_open: false,
            settings_page: batch3::SettingsPage::default(),
            settings_idea_text: settings_idea::Text::default(),
            settings_idea_page: batch3::SettingsPage::default(),
            fav_more: false,
            fav_rename: None,
            fav_rename_buf: String::new(),
            settings_jump_tidy: false,
            del_allow_ask: None,
            setmove: Default::default(),
            help_open: false,
            help_topic: None,
            help_tab: 0,
            diag_preview: None,
            lang_combo_open: 0,
            tb: Default::default(),
            story_default: false,
            zip_names: Default::default(),
            next_merge: None,
            last_merge: None,
            merge_ask: None,
            add_ask: None,
            allow: Allow::default(),
            allow_last: Allow::default(),
            confirm: None,
            edit_ask: None,
            edit_flow: None,
            close_ok: false,
            quick: None,
            focus_search: false,
            ui_tip: None,
        };
        app.newhome_startup();
        app.lock_startup_notice();
        app.settings_load_notice();
        let ctx = egui_ctx.clone();
        // 놓친 예약 압축이 있으면 물어봄 (알림으로 열렸을 때는 목록만)
        if !matches!(startup, Startup::Schedules) {
            app.sched.find_missed();
        }
        // 평소처럼 켰을 때만 (파일 열기·오른쪽 클릭 메뉴로 켠 때는 그 일을 먼저) 못 본 실패 기록을 첫 화면에
        if matches!(&startup, Startup::Paths(p) if p.is_empty()) {
            app.moved_startup();
            app.drift_startup();
        }
        if app.notice.is_none() {
            if let Some(issue) = hamsooni_zip::tempdir::probe_app_place() {
                app.notice = Some(Notice {
                    details: None,
                    kind: NoticeKind::Error,
                    title: t!("설정 폴더를 쓸 수 없어요. 작업이 실패할 수 있어요").into(),
                    lines: vec![t!("설정 폴더: {a0}", a0 = issue.path.display())],
                    reveal: None,
                });
            }
        }
        if matches!(&startup, Startup::Paths(p) if p.is_empty()) || matches!(startup, Startup::Schedules) {
            app.sched.failed = hamsooni_zip::schedule::unseen_failures();
        }
        app.notice_log_startup();
        match startup {
            Startup::Paths(p) => app.icon_drop(&ctx, p),
            Startup::Open(p) => app.open_args(&ctx, p),
            Startup::Sfx(p) => {
                app.sfx_self = Some(p.clone());
                app.open_path(&ctx, p);
            }
            Startup::Schedules => app.open_schedules(),
            Startup::UninstallGui => app.uninstall_gui_start(),
            Startup::Ctx(verb, paths) => {
                use hamsooni_zip::ctxmenu::Verb;
                use hamsooni_zip::extract::Mode;
                match verb {
                    Verb::Compress => app.compress_paths(&ctx, paths),
                    Verb::QuickZip => app.quick_zip(&ctx, paths),
                    Verb::Open => app.handle_paths(&ctx, paths),
                    Verb::ExtractHere => app.start_batch(&ctx, paths, Mode::Smart),
                    Verb::ExtractFolder => app.start_batch(&ctx, paths, Mode::AlwaysFolder),
                    Verb::ExtractTo => app.extract_many_into_one(&ctx, paths),
                    Verb::Test => app.start_batch_test(&ctx, paths),
                    Verb::TidyFind => app.open_ctx_tidy_find(paths),
                }
            }
        }
        app
    }

    fn rebuild_rows(&mut self) {
        if !self.rows_dirty {
            return;
        }
        self.rows = match &self.listing {
            Some(l) => {
                let mut rows = list_rows(&l.entries, &self.cwd, &self.query, self.sort.0, self.sort.1);
                if self.content_search && !self.query.trim().is_empty() && !self.content_hits.is_empty() {
                    hamsooni_zip::browse::add_search_paths(&l.entries, &mut rows, &self.content_hits);
                    hamsooni_zip::browse::sort_rows(&mut rows, self.sort.0, self.sort.1);
                }
                rows
            }
            None => Vec::new(),
        };
        self.rows_dirty = false;
    }

    fn go_to(&mut self, dir: &str) {
        diag::record("navigate", &[("depth", Field::Num(dir.split('/').filter(|s| !s.is_empty()).count() as u64))]);
        self.cwd = dir.to_string();
        self.query.clear();
        self.cancel_content_search();
        self.sel.clear();
        self.sel_anchor = None;
        self.rows_dirty = true;
        self.table_gen += 1; // 스크롤 위치 초기화
    }
}

/// 설정 창의 한 항목: 이름(작은 글씨) 한 줄 + 고르는 곳(폭이 모자라면 다음 줄로 내려감)
fn form_field(ui: &mut egui::Ui, p: &Palette, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let _ = section_head(ui, p, label);
    ui.horizontal_wrapped(add);
}

/// 묶음 제목 — 얇은 구분선 + 조금 크고 굵은 본문색 글자 (내용과 구분되게, 화면마다 같게)
/// 칸 맨 위(첫 구역)에는 구분선을 그리지 않음. 위에 이미 창 구분선이 있으면 두 줄로 보여요.
fn section_head(ui: &mut egui::Ui, p: &Palette, label: &str) -> egui::Response {
    // 구역 사이 구분선과 여백은 공통 도우미 (설정·아이디어·잠금·저장 위치 등)
    let first = ui.cursor().min.y <= ui.max_rect().min.y + 1.0;
    widgets::section_break(ui, first);
    ui.label(RichText::new(label).size(14.5).strong().color(p.text))
}

#[cfg(test)]
mod first_section_tests {
    use super::*;
    use eframe::egui::{self, vec2};

    /// 설정 본문처럼 칸 맨 위 첫 제목은 위에 구분선을 그리지 않음
    #[test]
    fn first_section_head_skips_the_top_break() {
        let _lang = crate::app::state_tests::env_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(480.0, 400.0))),
            ..Default::default()
        };
        let mut first_h = None;
        let mut second_h = None;
        let run = |ctx: &egui::Context, raw: egui::RawInput, first_h: &mut Option<f32>, second_h: &mut Option<f32>| {
            ctx.run_ui(raw, |ui| {
                ui.set_width(400.0);
                let p = Palette::get(ui);
                let y0 = ui.cursor().min.y;
                let _ = section_head(ui, &p, "테마");
                let y1 = ui.cursor().min.y;
                let _ = section_head(ui, &p, "글자 크기");
                let y2 = ui.cursor().min.y;
                *first_h = Some(y1 - y0);
                *second_h = Some(y2 - y1);
            })
            .textures_delta
            .clear();
        };
        run(&ctx, raw.clone(), &mut first_h, &mut second_h);
        run(&ctx, raw, &mut first_h, &mut second_h);
        let a = first_h.expect("첫 제목 높이");
        let b = second_h.expect("둘째 제목 높이");
        assert!(
            b > a + 8.0,
            "첫 제목 위에는 구분선이 없어야 해요 (첫 {a:.1}, 다음 {b:.1})"
        );
    }
}

// -------------------------------------------------------------------- 그리기


impl App {
    /// 사용자의 답을 기다리는 창이 떠 있는지 (놓기·새 작업이 그 창을 덮어쓰지 않게)
    /// 열린 압축 파일에 압축영수증을 넣지 않음 (맞춰 보기에 쓰인 뒤 남은 끌어다 놓기)
    fn drop_paths_without_receipts_if_open(listing_open: bool, dropped: Vec<PathBuf>) -> Vec<PathBuf> {
        if !listing_open {
            return dropped;
        }
        dropped.into_iter().filter(|p| !hamsooni_zip::receipt::looks_like(p)).collect()
    }

    pub(crate) fn asking(&self) -> bool {
        self.pending.is_some()
            || self.ask.is_some()
            || self.confirm.is_some()
            || self.merge_ask.is_some()
            || self.add_ask.is_some()
            || self.edit_ask.is_some()
            || self.drop_choice.is_some()
            || self.mixed_drop.is_some()
            || self.drop_ask.is_some()
            || self.save_problem.is_some()
            || self.easy.asking()
            || self.confirm_del.is_some()
            || self.rename_ui.is_some()
            || self.indexold.is_some()
            || self.install_dialog_open()
            || self.first_run.is_some()
            || self.open_with_dlg.is_some()
            || self.tidy.as_ref().is_some_and(|w| self.tidy_shown && w.ask.is_some())
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // 글꼴 아틀라스(CPU 쪽 RGBA)가 GPU 최대 텍스처 폭(보통 16384)만큼 넓어지지 않도록 2048 로 제한
        if hamsooni_zip::mem::lab("tex2048") {
            raw_input.max_texture_side = Some(2048);
        }
        if let Some(pos) = self.release_pending.take() {
            raw_input.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
            raw_input.events.push(egui::Event::PointerGone);
        }
        self.mouse_inject(raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // 작업 표시줄: 작업 중 진행률, 오류 안내가 떠 있으면 빨강 (바뀔 때만 호출)
        let bar = taskbar_bar(self.job.as_ref().map(|j| bar_fraction(j.ctl.fraction())), self.notice.as_ref().map(|n| n.kind));
        self.tb.set(frame, bar);
        crate::sessionend::install_once(frame);
        crate::capguard::remember(frame);
        crate::capguard::begin_frame();
        self.ui_hook(&ctx);
        let _ = theme::sync_text_scale(&ctx, self.dark);
        self.audit_begin(&ctx);
        // 드라이브가 빠져 지우지 못한 임시 파일: 쉬는 동안 5초마다 다시 지워 본다 (USB 를 다시 꽂으면 지워짐)
        if self.job.is_none() && self.pending_check.elapsed() >= std::time::Duration::from_secs(5) {
            self.pending_check = std::time::Instant::now();
            if self.tmp.has_pending() {
                self.tmp.retry_pending();
            }
        }
        self.mouse_begin(&ctx);
        self.poll_job(&ctx);
        if self.quick.is_some() {
            self.quick_frame(ui, &ctx);
            self.audit_end(&ctx);
            self.mouse_end(&ctx);
            crate::renderpick::maybe_blank_fallback(frame, &ctx);
            return;
        }
        self.pw_idle_tick(&ctx, std::time::Instant::now());
        self.check_outside_change(&ctx);
        self.poll_content_search();
        self.rescued_notice();
        self.keyboard(&ctx);
        // 대화상자가 떠 있으면 뒤 메뉴·도구 막대·목록 클릭을 막음 (키·닫기는 그대로)
        widgets::block_pointer_behind_dialogs(&ctx);
        // 첫 실행 안내 중 프로그램 닫기: 모드 쪽을 본 뒤면 고른 모드를 저장
        if ctx.input(|i| i.viewport().close_requested()) && self.first_run.as_ref().is_some_and(|f| f.ask_mode && f.shown_index() > 0) {
            self.save_settings();
        }
        // 창 닫기: 열기로 꺼낸 파일을 고쳤으면 먼저 물어봄
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_ok && self.edit_guard(AfterEdit::Close) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.batch_next_pending {
            self.batch_next_pending = false;
            self.batch_next(&ctx);
        }
        // 메모리: 작업이 끝나고 잠잠해지면 작업 집합을 한 번만 비움 (이후 일정 시간 뒤 한 번 더 깨우는 것 외에 타이머 없음)
        if let Some(t) = self.trim_at {
            let now = std::time::Instant::now();
            if self.job.is_some() {
                self.trim_at = None;
            } else if now >= t {
                self.trim_at = None;
                if hamsooni_zip::mem::lab("trim") {
                    hamsooni_zip::mem::trim_working_set();
                }
            } else {
                ctx.request_repaint_after(t - now);
            }
        }

        // 끌어다 놓기
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        // 충돌 시험: 묻는 창(압축 설정·암호·확인 …)이 떠 있으면 새로 놓은 것은 받지 않는다
        // (예전: 압축 설정 창에 암호를 넣는 중에 파일을 또 놓으면 창이 새것으로 바뀌어 넣던 설정이 사라졌음)
        // 우리 임시 폴더에서 온 것(창 밖으로 끌어냈다가 도로 놓음)은 조용히 무시
        let own = !dropped.is_empty() && dropped.iter().all(|p| p.starts_with(self.tmp.path()));
        if own {
            diag::record("drop_own_temp", &[("count", Field::Num(dropped.len() as u64))]);
        } else if !dropped.is_empty() && self.asking() {
            diag::record("drop_while_asking", &[("count", Field::Num(dropped.len() as u64))]);
            // 말없이 버리지 않고 까닭을 한 줄로 알린다 (작업 중이면 그 까닭이 먼저)
            self.note_drop_ignored(&ctx, if self.job.is_some() { note_toast::DropWhy::Busy } else { note_toast::DropWhy::Dialog });
        } else if !dropped.is_empty() {
            diag::record("drop", &[("count", Field::Num(dropped.len() as u64))]);
            // 압축영수증 하나(+압축 파일)를 놓으면 맞춰 봄. 여러 장이거나 짝이 안 맞으면 예전 끌어다 놓기
            if self.try_drop_receipt(&ctx, &dropped) {
                // 맞춰 보기만 하고, 열린 압축 파일에 영수증을 넣지 않음
            } else if self.easy_on() {
                self.easy_drop(&ctx, Self::drop_paths_without_receipts_if_open(self.listing.is_some(), dropped));
            } else {
                self.window_drop(&ctx, Self::drop_paths_without_receipts_if_open(self.listing.is_some(), dropped));
            }
        }
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100)); // 작업 중에만 진행률 갱신
            diag::tick(); // 60초 이상 진행이 없으면 메모리에만 '정지' 스냅샷
        }

        let p = Palette::of(self.dark);
        let mut dropped_local: Option<Vec<PathBuf>> = None;
        self.toolbar(ui, &ctx, &p);
        self.statusbar(ui, &p);
        self.rebuild_rows();
        let win_w = ctx.content_rect().width();
        let easy = self.easy_on();
        let show_left = self.left_open.unwrap_or(win_w >= 820.0) && !easy;
        if !easy {
            self.preview_pane(ui, &ctx, &p);
        }
        if show_left {
            egui::Panel::left("local-pane")
                .resizable(true)
                .default_size((win_w * 0.3).clamp(200.0, 330.0))
                .size_range(180.0..=(win_w * 0.5).clamp(200.0, 560.0))
                .frame(egui::Frame::new().fill(p.bg).stroke(Stroke::new(1.0, p.border)).inner_margin(Margin::symmetric(10, 10)))
                .show(ui, |ui| self.local_pane(ui, &p));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(Margin::symmetric(14, 10))).show(ui, |ui| {
            self.update_card(ui, &p);
            self.newhome_card(ui, &p);
            self.notice_card(ui, &p);
            if easy {
                // 쉬운 모드: 큰 [압축하기]·[풀기]와 끌어다 놓는 칸만
                self.easy_home(ui, &ctx, &p);
            } else if self.listing.is_some() {
                self.hidden_before_strip(ui, &p);
                self.outer_trailer_strip(ui, &p);
                self.stream_cut_strip(ui, &p);
                self.entry_cap_strip(ui, &p);
                self.risk_strip(ui, &p);
                self.breadcrumb(ui, &p);
                self.table(ui, &p);
            } else {
                self.empty_state(ui, &p);
            }
            // 내 PC 창에서 끌어 온 파일을 압축 파일 창에 놓기
            let rect = ui.max_rect();
            if egui::DragAndDrop::has_payload_of_type::<LocalDrag>(&ctx) {
                let over = ctx.input(|i| i.pointer.latest_pos()).is_some_and(|q| rect.contains(q));
                if over {
                    ui.painter().rect_stroke(rect.shrink(2.0), CornerRadius::same(12), Stroke::new(2.5, p.accent), egui::StrokeKind::Inside);
                    if ctx.input(|i| i.pointer.any_released()) {
                        if let Some(d) = egui::DragAndDrop::take_payload::<LocalDrag>(&ctx) {
                            dropped_local = Some(d.paths.clone());
                        }
                    }
                }
            }
        });
        if let Some(paths) = dropped_local {
            self.add_or_compress(&ctx, paths);
        }
        self.drag_ghost(&ctx, &p);
        self.drag_out_check(&ctx);
        widgets::dim_background(&ctx, egui::Color32::from_black_alpha(if p.dark { 110 } else { 80 }));
        self.about_window(&ctx, &p);
        self.license_window(&ctx, &p);
        self.terms_window(&ctx, &p);
        self.compress_window(&ctx, &p);
        self.split_ask_window(&ctx, &p);
        self.send_check_window(&ctx, &p);
        self.rename_window(&ctx, &p);
        self.moved_window(&ctx, &p);
        self.drift_window(&ctx, &p);
        self.props_window(&ctx, &p);
        self.content_pw_window(&ctx, &p);
        self.undo_toast(&ctx, &p);
        self.note_toast_ui(&ctx, &p);
        self.password_window(&ctx, &p);
        self.remove_window(&ctx, &p);
        self.confirm_delete_window(&ctx, &p);
        self.downgrade_window(&ctx, &p);
        self.hash_window(&ctx, &p);
        self.drop_choice_window(&ctx, &p);
        self.mixed_drop_window(&ctx, &p);
        self.drop_ask_window(&ctx, &p);
        self.save_problem_window(&ctx, &p);
        self.notice_list_window(&ctx, &p);
        self.schedules_window(&ctx, &p);
        self.lock_window(&ctx, &p);
        self.easy_windows(&ctx, &p);
        self.receipt_pick_window(&ctx, &p);
        self.easy_tick(&ctx);
        self.risk_window(&ctx, &p);
        self.tidy_window(&ctx, &p);
        self.compare_window(&ctx, &p);
        // 찾기 창에서 열 수 있어 찾기 창 다음에 그림 (가려지지 않게)
        self.indexold_window(&ctx, &p);
        self.avscan_window(&ctx, &p);
        self.confirm_window(&ctx, &p);
        self.merge_window(&ctx, &p);
        self.add_clash_window(&ctx, &p);
        self.results_window(&ctx, &p);
        self.edit_window(&ctx, &p);
        self.settings_window(&ctx, &p);
        self.del_allow_window(&ctx, &p);
        self.setmove_windows(&ctx, &p);
        self.reap_doc_hosts();
        self.open_with_window(&ctx, &p);
        self.help_window(&ctx, &p);
        self.diag_preview_window(&ctx, &p);
        self.first_run_window(&ctx, &p);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) || self.hook.shows("drophover") {
            drop_overlay(&ctx, &p, self.easy_on());
        }
        self.audit_end(&ctx);
        self.mouse_end(&ctx);
        crate::renderpick::maybe_blank_fallback(frame, &ctx);
    }
}

/// 끌어다 놓는 중 덮개: 아래 화면(원래 안내 문구 등)은 바탕색으로 덮어 흐리게 하고
/// 「여기에 놓으세요!」는 둥근 네모 틀(밝은 모드 흰색, 어두운 모드 진한 회색, 테마 색 테두리 = 기본 분홍) 안에 줄바꿈해 그린다.
fn drop_overlay(ctx: &egui::Context, p: &Palette, easy: bool) {
    use egui::Color32;
    let r = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
    painter.rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(p.bg.r(), p.bg.g(), p.bg.b(), if p.dark { 200 } else { 190 }));
    painter.rect_filled(r, CornerRadius::ZERO, p.accent_soft);
    let pad = egui::vec2(28.0, 20.0);
    let max_w = (r.width() - 48.0 - pad.x * 2.0).clamp(120.0, 520.0);
    // 쉬운 모드는 쉬운 모드에서 실제로 하는 일대로
    let msg = if easy { t!("여기에 놓으세요! 압축 파일이면 풀지 압축할지 물어보고, 다른 파일·폴더는 압축해요") } else { t!("여기에 놓으세요! (압축 파일은 열기, 그 밖의 파일·폴더는 압축)") };
    let mut job = egui::text::LayoutJob::simple(msg.to_string(), egui::FontId::proportional(20.0), p.text, max_w);
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    let frame = egui::Rect::from_center_size(r.center(), galley.size() + pad * 2.0);
    let fill = if p.dark { Color32::from_rgb(44, 44, 48) } else { Color32::WHITE };
    painter.rect(frame, CornerRadius::same(16), fill, egui::Stroke::new(2.5, p.accent), egui::StrokeKind::Inside);
    painter.galley(egui::pos2(frame.center().x, frame.top() + pad.y), galley, p.text);
}

/// 처리 속도와 남은 시간 (시작 1초 뒤부터, 평균 속도 기준)
fn job_rate(job: &mut Job) -> Option<String> {
    let done = job.ctl.done.load(std::sync::atomic::Ordering::Relaxed);
    let total = job.ctl.total.load(std::sync::atomic::Ordering::Relaxed);
    job.meter.line_at(std::time::Instant::now(), job.ctl.phase(), done, total, job.ctl.is_paused())
}

/// 진행 막대 채움: 작업이 정말 끝나기 전(마지막 내려 쓰기·이름 바꾸기 중)에는 100% 를 보이지 않는다
fn bar_fraction(f: f32) -> f32 {
    f.clamp(0.0, 0.99)
}

/// 속도·남은 시간: 지금 단계가 시작된 뒤의 최근 속도로 잰다 (작업 전체 평균이 아니라).
/// 단계가 바뀌면(예: 다 만든 파일을 USB로 옮기기) 처음부터 다시 잰다. 다 했는데 아직 끝나지 않았으면 「마무리하는 중…」
#[derive(Default)]
struct RateMeter {
    phase: u8,
    t0: Option<std::time::Instant>,
    last_t: f64,
    last_done: u64,
    rate: Option<f64>,
    last_eta: Option<f64>,
    paused_at: Option<std::time::Instant>,
}

impl RateMeter {
    fn line_at(&mut self, now: std::time::Instant, phase: u8, done: u64, total: u64, paused: bool) -> Option<String> {
        if self.t0.is_none() || phase != self.phase || done < self.last_done {
            *self = RateMeter { phase, t0: Some(now), ..Default::default() };
        }
        // 잠깐 멈춘 동안은 재지 않고, 다시 시작하면 멈춘 시간을 빼고 잼
        if paused {
            self.paused_at.get_or_insert(now);
            return None;
        }
        if let (Some(p), Some(t0)) = (self.paused_at.take(), self.t0.as_mut()) {
            *t0 += now.saturating_duration_since(p);
        }
        let t = now.duration_since(self.t0?).as_secs_f64();
        let dt = t - self.last_t;
        if dt >= 0.5 {
            let inst = done.saturating_sub(self.last_done) as f64 / dt;
            self.rate = Some(match self.rate {
                None => done as f64 / t.max(dt),
                Some(r) => r * 0.6 + inst * 0.4,
            });
            self.last_t = t;
            self.last_done = done;
        }
        if total <= 1 || done == 0 || t < 1.0 {
            return None;
        }
        if done >= total {
            return Some(t!("마무리하는 중…").to_string());
        }
        let r = self.rate.filter(|r| *r >= 1.0)?;
        let rem = total.saturating_sub(done) as f64 / r;
        let rem = smooth_eta(self.last_eta, rem);
        self.last_eta = Some(rem);
        Some(t!("{speed}/s · {left}", speed = human_size(r as u64), left = eta_text(rem)))
    }
}

/// 남은 시간이 한 번에 절반 아래·두 배 위로 뛰지 않게 함
fn smooth_eta(prev: Option<f64>, rem: f64) -> f64 {
    match prev {
        Some(p) if p > 0.0 && rem > 0.0 => rem.clamp(p * 0.5, p * 2.0),
        _ => rem,
    }
}

fn eta_text(secs: f64) -> String {
    let s = secs.ceil() as u64;
    if s < 60 {
        t!("약 {n}초 남음", n = s.max(1))
    } else if s < 3600 {
        t!("약 {m}분 {n}초 남음", m = s / 60, n = s % 60)
    } else {
        t!("약 {h}시간 {m}분 남음", h = s / 3600, m = (s % 3600) / 60)
    }
}

/// 덮어쓰기를 묻지 않은 이름: 이미 있으면 `이름 (2).exe` 처럼 비어 있는 이름으로
pub(crate) fn unique_out(out: PathBuf) -> PathBuf {
    match (out.parent(), out.file_name()) {
        (Some(d), Some(n)) if std::fs::symlink_metadata(&out).is_ok() => hamsooni_zip::extract::unique_path(d, &n.to_string_lossy(), false),
        _ => out,
    }
}

#[cfg(test)]
mod notice_tests {
    use super::*;
    use crate::taskbar::Bar;

    /// 다 했는데 아직 안 끝났으면(내려 쓰기·이름 바꾸기) 「약 1초 남음」에 멈춰 있지 않고 「마무리하는 중…」, 막대는 100% 전
    #[test]
    fn rate_meter_never_stalls_at_one_second_and_bar_stays_below_full() {
        let t0 = std::time::Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut m = RateMeter::default();
        let total = 100u64 << 20;
        // 처음 4초: 초당 10MB
        for i in 0..=8 {
            let s = i as f64 * 0.5;
            m.line_at(at(s), 0, (s * 10.0) as u64 * (1 << 20), total, false);
        }
        let mid = m.line_at(at(4.5), 0, 45 << 20, total, false).unwrap();
        assert!(mid.contains("/s"), "{mid}");
        // 다 읽었지만 아직 끝나지 않음: 10초 동안 「마무리하는 중…」, 1초 남음 아님
        for i in 0..20 {
            let l = m.line_at(at(10.0 + i as f64 * 0.5), 0, total, total, false).unwrap();
            assert_eq!(l, t!("마무리하는 중…"));
        }
        assert!(bar_fraction(1.0) < 1.0);
        // 다음 단계(USB로 옮기기)로 넘어가면 처음부터 잼: 속도는 이 단계의 쓰기 속도
        let mut l = None;
        for i in 0..=6 {
            l = m.line_at(at(30.0 + i as f64 * 0.5), hamsooni_zip::model::PHASE_SAVE, (i as u64) * (1 << 20), total, false);
        }
        let l = l.unwrap();
        assert!(l.contains(&human_size(2 << 20)), "쓰기 속도 초당 2MB 여야 함: {l}");
    }

    /// 잠깐 멈췄다 다시 시작해도 남은 시간이 부풀지 않는다: 멈춘 동안 속도를 깎지 않음
    #[test]
    fn rate_meter_ignores_pause_time() {
        let t0 = std::time::Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut m = RateMeter::default();
        let total = 200u64 << 20;
        let mb = |s: f64| (s * 10.0) as u64 * (1 << 20);
        let mut before = None;
        for i in 0..=8 {
            let s = i as f64 * 0.5;
            before = m.line_at(at(s), 0, mb(s), total, false);
        }
        let before = before.unwrap();
        for i in 1..=10 {
            assert_eq!(m.line_at(at(4.0 + i as f64 * 0.5), 0, mb(4.0), total, true), None, "멈춘 동안은 속도·남은 시간을 보이지 않음");
        }
        let mut after = None;
        for i in 1..=2 {
            let s = 4.0 + i as f64 * 0.5;
            after = m.line_at(at(5.0 + s), 0, mb(s), total, false);
        }
        let after = after.unwrap();
        assert!(after.contains(&human_size(10 << 20)), "다시 시작한 뒤 속도는 그대로 초당 10MB: {before} → {after}");
        let secs = |l: &str| -> u64 { l.rsplit('·').next().unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(u64::MAX) };
        assert!(secs(&after) <= secs(&before), "남은 시간이 늘면 안 됨: {before} → {after}");
    }

    #[test]
    fn eta_smooth_stays_within_double_or_half() {
        assert_eq!(smooth_eta(None, 10.0), 10.0);
        assert_eq!(smooth_eta(Some(10.0), 11.0), 11.0);
        assert_eq!(smooth_eta(Some(10.0), 100.0), 20.0);
        assert_eq!(smooth_eta(Some(10.0), 1.0), 5.0);
    }

    #[test]
    fn cancel_is_info_not_red() {
        // 실제 GUI 시험에서 찾음: 취소하면 빨간 오류 카드에 "취소했어요"가 두 번, 작업 표시줄도 빨강이었다
        let n = failure_notice(&Error::Cancelled, "풀지 못했어요");
        assert_eq!(n.kind, NoticeKind::Info);
        assert!(n.lines.is_empty());
        assert_eq!(taskbar_bar(None, Some(n.kind)), Bar::None);
        let e = failure_notice(&Error::Format("x".into()), "풀지 못했어요");
        assert_eq!(e.kind, NoticeKind::Error);
        assert_eq!(taskbar_bar(None, Some(e.kind)), Bar::Error);
        assert_eq!(taskbar_bar(Some(0.5), Some(NoticeKind::Error)), Bar::Progress(500));
        assert_eq!(taskbar_bar(Some(1.7), None), Bar::Progress(1000));
        assert_eq!(taskbar_bar(None, Some(NoticeKind::Ok)), Bar::None);
    }

    #[test]
    fn close_buttons_use_glyph_every_font_has() {
        // 실제 화면에서 ""(U+2715)는 맑은 고딕·Segoe UI 에 없어 네모(□)로 보였다 → "×"(U+00D7)
        let src = include_str!("app.rs");
        let bad = ['\u{2715}', '\u{2716}'];
        assert!(!src.lines().filter(|l| !l.contains("assert") && !l.trim_start().starts_with("//") && !l.contains("let bad")).any(|l| l.chars().any(|c| bad.contains(&c))));
    }
}


/// 경로의 마지막 이름 (윈도우 `\\` 와 `/` 둘 다 나눔 — 다른 PC 에서 받은 경로·화면 시험용 가짜 경로도)
pub(crate) fn base_name(p: &Path) -> String {
    let s = p.to_string_lossy();
    let t = s.trim_end_matches(['/', '\\']);
    t.rsplit(['/', '\\']).next().unwrap_or(t).to_string()
}

/// 경로에서 마지막 이름을 뺀 폴더 부분 (없으면 빈 글)
pub(crate) fn folder_part(p: &Path) -> String {
    let s = p.to_string_lossy();
    let t = s.trim_end_matches(['/', '\\']);
    match t.rfind(['/', '\\']) {
        Some(0) => t[..1].to_string(),
        Some(i) => t[..i].to_string(),
        None => String::new(),
    }
}

#[cfg(test)]
mod path_part_tests {
    use super::*;
    #[test]
    fn names_and_folders_both_separators() {
        let _lang = crate::app::state_tests::env_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        assert_eq!(base_name(Path::new("D:\\내 자료\\원본.zip")), "원본.zip");
        assert_eq!(folder_part(Path::new("D:\\내 자료\\원본.zip")), "D:\\내 자료");
        assert_eq!(base_name(Path::new("/tmp/a/b.zip")), "b.zip");
        assert_eq!(folder_part(Path::new("/tmp/a/b.zip")), "/tmp/a");
        assert_eq!(base_name(Path::new("b.zip")), "b.zip");
        assert_eq!(folder_part(Path::new("b.zip")), "");
        assert_eq!(base_name(Path::new("/tmp/폴더/")), "폴더");
    }
}

#[cfg(test)]
mod step_line_tests {
    use super::*;
    use hamsooni_zip::model::Step;
    use std::time::Instant;

    /// 1초 안에는 안 보이고, 그 뒤엔 실제 단계 글, 0.4초 안에는 바뀌지 않음
    #[test]
    fn hidden_then_throttled() {
        let _lang = crate::app::state_tests::env_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let ctl = Control::new();
        let mut v = StepView::default();
        let t0 = Instant::now();
        ctl.set_step(Step::Write);
        ctl.files_total.store(10, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(v.tick(&ctl, Duration::from_millis(900), t0), None);
        let first = v.tick(&ctl, Duration::from_millis(1000), t0).map(str::to_string);
        assert_eq!(first.as_deref(), step_text(Step::Write, 0, 10).as_deref());
        ctl.set_step(Step::Place);
        // 0.2초 뒤: 아직 그대로
        assert_eq!(v.tick(&ctl, Duration::from_millis(1200), t0 + Duration::from_millis(200)).map(str::to_string), first);
        // 0.4초 뒤: 바뀜
        let later = v.tick(&ctl, Duration::from_millis(1400), t0 + STEP_REFRESH).map(str::to_string);
        assert_eq!(later.as_deref(), step_text(Step::Place, 0, 0).as_deref());
        // 단계가 지워지면 글도 사라짐
        ctl.set_step(Step::None);
        assert_eq!(v.tick(&ctl, Duration::from_secs(3), t0 + STEP_REFRESH * 3), None);
    }

    #[test]
    fn refresh_window_is_in_range() {
        assert!(STEP_REFRESH >= Duration::from_millis(300) && STEP_REFRESH <= Duration::from_millis(500));
        assert_eq!(STEP_HIDE_UNDER, Duration::from_secs(1));
    }

    /// 단계마다 글이 있고(없음 제외), 12개 언어 모두 번역이 있음
    #[test]
    fn every_step_has_text_in_all_languages() {
        let keys: Vec<&str> = hamsooni_zip::i18n::KEYS.lines().collect();
        for s in Step::ALL {
            let t = step_text(s, 1, 2);
            assert_eq!(t.is_none(), s == Step::None, "{s:?}");
        }
        for k in ["파일 쓰는 중 {a0}/{a1}", "내용을 확인하는 중 {a0}/{a1}", "파일을 마무리하는 중", "폴더 날짜를 맞추는 중", "제자리로 옮기는 중", "인터넷에서 받은 파일 표시를 붙이는 중", "파일 속성을 되돌리는 중", "백신 검사 결과를 확인하는 중", "임시 파일을 정리하는 중", "파일 목록을 읽는 중", "디스크에 저장하는 중", "조각으로 나누는 중"] {
            let i = keys.iter().position(|x| *x == k).unwrap_or_else(|| panic!("키 없음: {k}"));
            for lang in ["de", "en", "es", "fr", "id", "ja", "pt", "ru", "vi", "zh-Hans", "zh-Hant"] {
                let f = hamsooni_zip::i18n::FILES.iter().find(|(c, _)| *c == lang).map(|(_, t)| *t).unwrap();
                let line = f.lines().nth(i).unwrap_or("");
                assert!(!line.trim().is_empty() && line != k, "{lang}: {k}");
                if k.contains("{a0}") {
                    assert!(line.contains("{a0}") && line.contains("{a1}"), "{lang}: {line}");
                }
            }
        }
    }
}
