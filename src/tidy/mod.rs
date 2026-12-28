//! 압축 파일 정리 — 쌓아 둔 압축 파일을 찾아 무엇이 들었는지 알려 주고, 고른 것만 휴지통으로.
//! 화면 코드 없음 (src/app/tidy.rs 가 화면). 안전 규칙 10가지
//!  1 스스로 지우지 않음(기본 체크 없음) · 2 휴지통으로만 · 3 같은 상대 경로+같은 크기 전부 일치 · 4 지우기 직전 CRC32 대조
//!  5 모르면 말하지 않음 · 6 읽기만(공유 읽기) · 7 흔적 없음(메모리만, 진단은 개수·시간만) · 8 클라우드 전용은 열지 않음
//!  9 링크·연결 지점 따라가지 않음 · 10 언제든 취소(취소하면 지우지 않음)
pub mod kinds;
pub mod protect;
pub mod search;
pub mod ctxfind;

use crate::error::{Error, Result};
use crate::model::{Control, EntryInfo, EntryKind, SIZE_UNKNOWN};
use kinds::{Guess, Kind};
use protect::ProtectSet;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// 찾기 대상 확장자 — 햄순이가 여는 형식 중 사용자가 '압축 파일'로 여기는 것만
/// (exe·iso·img·vhd·dmg·wim·msi·jar·apk·cab·docx 계열은 넣지 않음: 프로그램 부품·디스크 이미지라 정리 대상으로 보이면 위험)
pub const EXTS: &[&str] = &["zip", "zipx", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "lzh", "lha", "arj", "lz", "lzma", "lz4", "cpio"];
/// 하위 폴더 깊이·폴더당 항목·전체 압축 파일 상한
pub const MAX_DEPTH: usize = 4;
pub const MAX_PER_DIR: usize = 50_000;
pub const MAX_FOUND: usize = 5_000;
/// 한 줄 요약에 쓰는 최대 시간 (넘으면 포기하고 다음)
pub const SUMMARY_TIMEOUT: Duration = Duration::from_secs(2);

/// 상세 모드의 「정리 찾기 세부 조정」 (일반·쉬운 모드는 늘 기본값). 범위 밖 값은 잘라 씀
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tune {
    /// 폴더 깊이 (1‥=TUNE_DEPTH_MAX)
    pub depth: u8,
    /// 찾을 압축 파일 최대 개수 (TUNE_MAX_MIN‥=TUNE_MAX_MAX)
    pub max_found: u32,
    /// 네트워크 폴더를 천천히 읽기 (기본 켜짐: 폴더·파일 사이에 쉼)
    pub net_slow: bool,
    /// 파일 하나 목록 읽기 제한 시간(초) (1‥=TUNE_TIMEOUT_MAX)
    pub timeout_s: u8,
}
pub const TUNE_DEPTH_MAX: u8 = 12;
pub const TUNE_MAX_MIN: u32 = 100;
pub const TUNE_MAX_MAX: u32 = 50_000;
pub const TUNE_TIMEOUT_MAX: u8 = 60;
/// 이 값을 넘으면 설정 화면에 빨간 줄 「오래 걸릴 수 있어요」
pub const TUNE_WARN: Tune = Tune { depth: 6, max_found: 10_000, net_slow: true, timeout_s: 10 };
/// 네트워크를 천천히 읽을 때 폴더·파일 사이 쉼
pub const NET_SLOW_PAUSE: Duration = Duration::from_millis(25);
impl Default for Tune {
    fn default() -> Self {
        Tune { depth: MAX_DEPTH as u8, max_found: MAX_FOUND as u32, net_slow: true, timeout_s: SUMMARY_TIMEOUT.as_secs() as u8 }
    }
}
impl Tune {
    pub fn clamped(self) -> Tune {
        Tune { depth: self.depth.clamp(1, TUNE_DEPTH_MAX), max_found: self.max_found.clamp(TUNE_MAX_MIN, TUNE_MAX_MAX), net_slow: self.net_slow, timeout_s: self.timeout_s.clamp(1, TUNE_TIMEOUT_MAX) }
    }
    /// 오래 걸릴 수 있는 값인가 (항목별)
    pub fn heavy(self) -> [bool; 4] {
        [self.depth > TUNE_WARN.depth, self.max_found > TUNE_WARN.max_found, !self.net_slow, self.timeout_s > TUNE_WARN.timeout_s]
    }
}

/// 기본값과 다른 정리 찾기 세부 조정 (일반·쉬운 모드에서는 기본값으로 찾고 값은 그대로 둠)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parked {
    Depth { now: u8, default: u8 },
    MaxFound { now: u32, default: u32 },
    NetSlow { now: bool, default: bool },
    TimeoutS { now: u8, default: u8 },
}

impl Tune {
    pub fn parked_items(self) -> Vec<Parked> {
        let t = self.clamped();
        let d = Self::default();
        let mut v = Vec::new();
        if t.depth != d.depth {
            v.push(Parked::Depth { now: t.depth, default: d.depth });
        }
        if t.max_found != d.max_found {
            v.push(Parked::MaxFound { now: t.max_found, default: d.max_found });
        }
        if t.net_slow != d.net_slow {
            v.push(Parked::NetSlow { now: t.net_slow, default: d.net_slow });
        }
        if t.timeout_s != d.timeout_s {
            v.push(Parked::TimeoutS { now: t.timeout_s, default: d.timeout_s });
        }
        v
    }
    pub fn is_parked(self) -> bool {
        !self.parked_items().is_empty()
    }
}
static TUNE: std::sync::Mutex<Option<Tune>> = std::sync::Mutex::new(None);
/// 지금 쓸 값을 정함 (앱이 설정·모드가 바뀔 때마다 부름)
pub fn set_tune(t: Tune) {
    *TUNE.lock().unwrap_or_else(|e| e.into_inner()) = Some(t.clamped());
}
pub fn tune() -> Tune {
    TUNE.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default()
}
/// 서버 전체·공유 맨 위·연결된 네트워크 드라이브 맨 위처럼 아주 넓은 네트워크 시작점인가
pub fn is_server_root(p: &Path) -> bool {
    if !crate::platform::is_network_path(p) {
        return false;
    }
    let s = p.to_string_lossy().replace('/', "\\");
    let s = s.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{r}")).unwrap_or(s);
    if let Some(rest) = s.strip_prefix(r"\\") {
        return rest.split('\\').filter(|c| !c.is_empty()).count() <= 2;
    }
    let b = s.as_bytes();
    b.len() <= 3 && b.len() >= 2 && b[1] == b':'
}
/// 판정할 최대 항목 수
pub const MAX_JUDGE_ENTRIES: usize = 100_000;
/// 같은 파일 확인(SHA-256)을 저절로 하는 최대 크기
pub const DUP_AUTO_MAX: u64 = 4 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ym {
    pub year: u16,
    pub month: u8,
}

/// 한 줄 요약 (화면이 번역해서 '사진 340장, 영상 12개 · 2019년 3월~8월 · 2.1GB' 로 보여 줌)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// 많은 종류 2개까지 (개수)
    pub top: Vec<(Kind, u64)>,
    /// 나머지 개수 ('외 N개')
    pub other: u64,
    /// 파일이 하나뿐이면 그 이름 (제어 문자 뺌, 80자에서 자름)
    pub single: Option<String>,
    pub period: Option<(Ym, Ym)>,
    /// 풀면 크기 (모르는 항목은 0 으로)
    pub unpacked: u64,
    pub guess: Option<Guess>,
    /// 이름은 보이지만 내용에 암호
    pub content_locked: bool,
    pub files: u64,
}

/// 요약을 못 만든 까닭
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// 이름까지 암호로 숨김 (크기·날짜만)
    NamesHidden,
    Damaged,
    CloudOnly,
    PartsMissing { have: u32, want: u32 },
    Failed,
    Empty,
}

/// 「이미 풀었어요」 판정
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Judge {
    /// 아직 안 봄 / 판정 안 함
    None,
    /// 모든 파일이 같은 상대 경로·같은 크기로 있고, 모든 항목에 CRC32 가 있음 → [이미 푼 것 정리] 대상
    Extracted { folder: PathBuf, files: u64 },
    /// 이름·크기는 맞지만 검사값이 없는 형식 → '풀어 둔 폴더가 있는 것 같아요 (직접 확인해 주세요)'만
    FolderOnly { folder: PathBuf, files: u64 },
}

#[derive(Clone, Debug)]
pub struct Row {
    /// 첫 조각 (분할이 아니면 그 파일)
    pub path: PathBuf,
    /// 모든 조각 (분할이 아니면 하나)
    pub parts: Vec<PathBuf>,
    /// 조각 합계
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// 찾기 대상 폴더 (어느 폴더에서 찾았는지)
    pub root: PathBuf,
    pub cloud: bool,
    /// 2단계 경고: 프로그램 폴더 안으로 보임
    pub program_dir: bool,
    /// 읽기 전용·숨김 속성 ('보호된 파일')
    pub guarded: bool,
    pub summary: Option<Summary>,
    pub note: Option<Note>,
    pub judge: Judge,
    /// 판정에 쓴 기준 폴더·상대 경로·크기 (화면에서 파일이 아직 있는지 다시 볼 때)
    pub judge_base: Option<PathBuf>,
    pub judge_rels: Vec<(PathBuf, u64)>,
    /// 같은 파일 묶음 번호
    pub dup: Option<u32>,
    /// 묶음에서 남길 파일 (가장 오래된 것)
    pub keep: bool,
    /// plan2 5: 옆에 영수증이 있음 (압축 파일을 휴지통으로 보내도 영수증은 남김)
    pub receipt: bool,
    /// 예약 압축이 만든 모양의 이름이면 그 예약 이름 (찾을 때만 이름 모양으로 비교)
    pub sched: Option<String>,
}

impl Row {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
    /// 묶어 지우는 길(B·같은 파일)에서 늘 빠지는 줄
    pub fn excluded_from_bulk(&self) -> bool {
        self.program_dir || self.guarded || self.cloud || self.sched.is_some()
    }

    /// 화면에 쓰기 전에, 풀린 파일이 아직 제자리에 있는지 다시 본다.
    /// 다시 찾기 전이라도, 파일이 옮겨졌으면 배지를 내립니다. 저장된 `judge` 는 그대로 두어
    /// 휴지통으로 보낼 때 정밀 검사가 여전히 막게 합니다.
    pub fn live_judge(&self) -> Judge {
        match &self.judge {
            Judge::None => Judge::None,
            j @ (Judge::Extracted { .. } | Judge::FolderOnly { .. }) => {
                if self.judge_rels.is_empty() {
                    return j.clone();
                }
                let Some(base) = &self.judge_base else {
                    return j.clone();
                };
                if listed_present(base, &self.judge_rels) {
                    j.clone()
                } else {
                    Judge::None
                }
            }
        }
    }
}

/// 찾는 동안 화면에 보내는 것
#[derive(Debug)]
pub enum Event {
    /// 1단계에서 찾은 줄 (요약 없음)
    Row(Box<Row>),
    /// 지금 보는 폴더 (찾기 대상 중 몇 번째인지)
    Progress { found: usize, root: usize },
    /// 요약·판정이 끝난 줄
    Update { idx: usize, summary: Option<Summary>, note: Option<Note>, judge: Judge, judge_base: Option<PathBuf>, judge_rels: Vec<(PathBuf, u64)> },
    /// 같은 파일 묶음 (묶음마다 줄 번호들, 첫 번째가 남길 것)
    Dups(Vec<Vec<usize>>),
    Done(ScanStats),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanStats {
    /// 열 수 없어서(권한·잠김) 건너뛴 파일·폴더 수
    pub unreadable: u64,
    /// 상한에 걸려 여기까지만
    pub truncated: bool,
    pub ms: u64,
}

fn attrs_of(_md: &std::fs::Metadata) -> u32 {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        _md.file_attributes()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

fn is_link(md: &std::fs::Metadata) -> bool {
    md.file_type().is_symlink() || attrs_of(md) & 0x400 != 0
}

/// 분할 조각 이름 → (묶음 열쇠, 번호). 첫 조각 번호가 가장 작다
fn part_key(name: &str) -> Option<(String, u32)> {
    let low = name.to_lowercase();
    let (stem, ext) = low.rsplit_once('.')?;
    // x.7z.001
    if ext.len() >= 3 && ext.bytes().all(|b| b.is_ascii_digit()) {
        return Some((format!("{stem}#n"), ext.parse().ok()?));
    }
    // x.z01 … + x.zip(마지막)
    if ext.len() >= 3 && ext.starts_with('z') && ext[1..].bytes().all(|b| b.is_ascii_digit()) {
        return Some((format!("{stem}#z"), ext[1..].parse().ok()?));
    }
    // x.r00 … (x.rar 이 첫 조각 = 0, r00 = 1)
    if ext.len() >= 3 && ext.starts_with('r') && ext[1..].bytes().all(|b| b.is_ascii_digit()) {
        return Some((format!("{stem}#r"), ext[1..].parse::<u32>().ok()? + 1));
    }
    // x.part1.rar
    if ext == "rar" {
        if let Some((s2, p)) = stem.rsplit_once(".part") {
            if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                return Some((format!("{s2}#p"), p.parse().ok()?));
            }
        }
    }
    None
}

/// 조각 묶음의 머리 파일(x.zip · x.rar)이 속하는 묶음 열쇠와 번호
fn head_key(name: &str) -> Option<(String, u32, bool)> {
    let low = name.to_lowercase();
    let (stem, ext) = low.rsplit_once('.')?;
    match ext {
        // .zip 은 마지막 조각 (번호는 나중에 정함 → true)
        "zip" => Some((format!("{stem}#z"), u32::MAX, true)),
        "rar" => Some((format!("{stem}#r"), 0, false)),
        _ => None,
    }
}

fn has_ext(name: &str) -> bool {
    let low = name.to_lowercase();
    low.rsplit_once('.').is_some_and(|(s, e)| !s.is_empty() && EXTS.contains(&e))
}

struct Cand {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    attrs: u32,
    readonly: bool,
}

/// 한 폴더의 후보 파일들을 줄로 묶는다 (분할 조각은 한 줄)
/// (조각들, 모자라면 (있는 수, 있어야 할 수))
type Group = (Vec<Cand>, Option<(u32, u32)>);

fn group_dir(cands: Vec<Cand>) -> Vec<Group> {
    let mut groups: HashMap<String, Vec<(u32, Cand)>> = HashMap::new();
    let mut singles: Vec<Cand> = Vec::new();
    let mut heads: Vec<(String, u32, bool, Cand)> = Vec::new();
    for c in cands {
        let name = c.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some((k, n)) = part_key(&name) {
            groups.entry(k).or_default().push((n, c));
        } else if let Some((k, n, last)) = head_key(&name) {
            heads.push((k, n, last, c));
        } else if has_ext(&name) {
            singles.push(c);
        }
    }
    let mut out = Vec::new();
    for (k, n, last, c) in heads {
        match groups.get_mut(&k) {
            Some(g) => {
                let n = if last { g.iter().map(|(i, _)| *i).max().unwrap_or(0) + 1 } else { n };
                g.push((n, c));
            }
            None => out.push((vec![c], None)),
        }
    }
    for (k, mut g) in groups {
        g.sort_by_key(|(n, _)| *n);
        let first = if k.ends_with("#n") || k.ends_with("#p") || k.ends_with("#z") || k.ends_with("#e") { 1 } else { 0 };
        let mut want = g.last().map(|(n, _)| *n).unwrap_or(0).saturating_sub(first) + 1;
        let have = g.len() as u32;
        // .z01 … 만 있고 마지막 .zip 이 없으면 하나 더 모자람
        if k.ends_with("#z") && !g.iter().any(|(_, c)| c.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))) {
            want += 1;
        }
        let missing = (have < want).then_some((have, want));
        // 조각 하나뿐인 '.001'(나머지 없음)도 한 줄 (모자람 표시)
        out.push((g.into_iter().map(|(_, c)| c).collect(), missing));
    }
    for c in singles {
        out.push((vec![c], None));
    }
    out
}

/// 찾기 대상 폴더를 훑어 줄을 만든다 (1단계: 확장자·조각 묶기, 폴더 읽기뿐). `on` 으로 바로바로 보냄
/// 파일 이름이 저장된 예약의 이름 모양(`<앞부분> 날짜 시각.<확장자>`)과 맞으면 그 예약 이름
pub fn sched_name(scheds: &[crate::schedule::Schedule], path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    scheds.iter().find(|s| crate::schedule::name_matches(s, &name)).map(|s| s.name.clone())
}

/// 찾기 옵션. 기본값은 지금과 같다 (깊이 제한 있음).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanOpts {
    /// true 이면 폴더 깊이 제한 없이 찾음 (개수 상한은 그대로)
    pub unlimited_depth: bool,
    /// true 이면 한 번 확인한 프로그램 폴더·드라이브 맨 위도 찾음
    pub allow_wide: bool,
}

pub fn find_rows(roots: &[PathBuf], protect: &ProtectSet, ctl: &Control, on: &mut dyn FnMut(Event)) -> Result<(Vec<Row>, ScanStats)> {
    find_rows_with(roots, protect, ctl, on, ScanOpts::default())
}

/// 찾기 대상 폴더를 훑어 줄을 만든다 (1단계: 확장자·조각 묶기, 폴더 읽기뿐)
pub fn find_rows_with(roots: &[PathBuf], protect: &ProtectSet, ctl: &Control, on: &mut dyn FnMut(Event), opts: ScanOpts) -> Result<(Vec<Row>, ScanStats)> {
    let start = Instant::now();
    let mut rows: Vec<Row> = Vec::new();
    let mut stats = ScanStats::default();
    let temp_root = crate::tempdir::TempRoot::locate().path().to_path_buf();
    let temp_norm = protect::norm(&temp_root);
    let mut prog_cache: HashMap<PathBuf, bool> = HashMap::new();
    let scheds = crate::schedule::load();
    'roots: for (ri, root) in roots.iter().enumerate() {
        on(Event::Progress { found: rows.len(), root: ri });
        // 정션·링크로 막는 곳을 가리키는 폴더도 찾지 않음
        let root_kind = ctxfind::start_kind(root, protect);
        if matches!(root_kind, ctxfind::Start::RefuseWindows) {
            continue;
        }
        let wide = if opts.allow_wide {
            match root_kind {
                ctxfind::Start::Ask(w) => Some(w),
                _ => None,
            }
        } else {
            None
        };
        if ctxfind::still_blocked(protect.blocked_real(root), wide) {
            continue;
        }
        let tn = tune();
        let slow = tn.net_slow && crate::platform::is_network_path(root);
        let mut stack: Vec<(PathBuf, usize)> = vec![(root.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            ctl.check()?;
            if slow {
                // 네트워크는 한 폴더씩 쉬어 가며 (서버·공유기에 부담 덜 주게)
                std::thread::sleep(NET_SLOW_PAUSE);
            }
            let Ok(rd) = std::fs::read_dir(&dir) else {
                stats.unreadable += 1;
                continue;
            };
            let mut cands: Vec<Cand> = Vec::new();
            let mut subdirs: Vec<PathBuf> = Vec::new();
            for (n, e) in rd.enumerate() {
                if n >= MAX_PER_DIR {
                    stats.truncated = true;
                    break;
                }
                let Ok(e) = e else {
                    stats.unreadable += 1;
                    continue;
                };
                let p = e.path();
                let Ok(md) = std::fs::symlink_metadata(&p) else {
                    stats.unreadable += 1;
                    continue;
                };
                if is_link(&md) {
                    continue; // 규칙 9
                }
                let a = attrs_of(&md);
                let name = e.file_name().to_string_lossy().to_lowercase();
                if md.is_dir() {
                    let hidden_system = a & 0x6 == 0x6;
                    let skip_name = matches!(name.as_str(), "$recycle.bin" | "appdata" | "node_modules" | ".git");
                    let depth_limit = if opts.unlimited_depth { usize::MAX } else { tn.depth as usize };
                    if depth < depth_limit && !hidden_system && !skip_name && !ctxfind::still_blocked(protect.blocked(&p), wide) && protect::norm(&p) != temp_norm && !protect::norm(&p).starts_with(&format!("{temp_norm}/")) {
                        subdirs.push(p);
                    }
                } else if md.is_file() {
                    if name.ends_with(".crdownload") || name.ends_with(".part") || name.ends_with(".tmp") {
                        continue;
                    }
                    if !(has_ext(&name) || part_key(&name).is_some()) {
                        continue;
                    }
                    if ctxfind::still_blocked(protect.blocked_file(&p, a), wide) {
                        continue;
                    }
                    cands.push(Cand { path: p, size: md.len(), modified: md.modified().ok(), attrs: a, readonly: md.permissions().readonly() });
                }
            }
            let mut groups = group_dir(cands);
            groups.sort_by(|a, b| a.0[0].path.cmp(&b.0[0].path));
            for (g, missing) in groups {
                if rows.len() >= tn.max_found as usize {
                    stats.truncated = true;
                    break 'roots;
                }
                let first = &g[0];
                // 이 폴더뿐 아니라 찾기 대상 아래의 위쪽 폴더도 (게임\\data\\pak.zip 처럼 프로그램 폴더 안쪽 깊이 있는 것)
                let program_dir = dir.ancestors().take_while(|a| a.starts_with(root) && protect::norm(a) != protect::norm(root)).any(|a| *prog_cache.entry(a.to_path_buf()).or_insert_with(|| protect::looks_program_dir(a, root)));
                let cloud = g.iter().any(|c| crate::cloud::attrs_online_only(c.attrs) || crate::cloud::online_only(&c.path));
                let guarded = g.iter().any(|c| c.readonly || c.attrs & 0x2 != 0);
                let row = Row {
                    path: first.path.clone(),
                    parts: g.iter().map(|c| c.path.clone()).collect(),
                    size: g.iter().map(|c| c.size).sum(),
                    modified: g.iter().filter_map(|c| c.modified).max(),
                    root: root.clone(),
                    cloud,
                    program_dir,
                    guarded,
                    summary: None,
                    note: if cloud { Some(Note::CloudOnly) } else { missing.map(|(have, want)| Note::PartsMissing { have, want }) },
                    judge: Judge::None,
                    judge_base: None,
                    judge_rels: Vec::new(),
                    receipt: crate::receipt::exists_for(&first.path),
                    sched: sched_name(&scheds, &first.path),
                    dup: None,
                    keep: false,
                };
                on(Event::Row(Box::new(row.clone())));
                rows.push(row);
            }
            subdirs.sort();
            for d in subdirs.into_iter().rev() {
                stack.push((d, depth + 1));
            }
            on(Event::Progress { found: rows.len(), root: ri });
        }
    }
    stats.ms = start.elapsed().as_millis() as u64;
    Ok((rows, stats))
}

/// 정리 화면용 목록 읽기 상한: 임시 파일을 만들지 않음 (겹쳐 담긴 형식은 요약 포기)
pub fn tidy_limits() -> crate::limits::Limits {
    crate::limits::Limits { listing_cap_bytes: 64 << 20, listing_no_temp: true, ..Default::default() }
}

/// 목록 읽기 (2초 넘으면 포기). 암호는 묻지 않는다
pub(crate) fn read_listing(path: &Path) -> std::result::Result<crate::open::ArchiveListing, Note> {
    let (tx, rx) = std::sync::mpsc::channel();
    let p = path.to_path_buf();
    let spawned = std::thread::Builder::new().name("hz-tidy-list".into()).spawn(move || {
        crate::platform::lower_current_thread_priority();
        let _ = tx.send(crate::open::open_archive_ex(&p, None, &tidy_limits()));
    });
    if spawned.is_err() {
        return Err(Note::Failed);
    }
    let tn = tune();
    if tn.net_slow && crate::platform::is_network_path(path) {
        std::thread::sleep(NET_SLOW_PAUSE);
    }
    match rx.recv_timeout(Duration::from_secs(tn.timeout_s as u64)) {
        Ok(Ok(l)) => Ok(l),
        Ok(Err(Error::PasswordRequired | Error::WrongPassword)) => Err(Note::NamesHidden),
        Ok(Err(Error::Damaged(_) | Error::Format(_))) => Err(Note::Damaged),
        _ => Err(Note::Failed),
    }
}

fn clean_name(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_control() && !crate::risky::is_invisible(*c)).collect();
    if t.chars().count() > 80 {
        format!("{}…", t.chars().take(80).collect::<String>())
    } else {
        t
    }
}

/// 한 줄 요약 (목록만, 내용은 읽지 않음). `now` = 지금 (미래 시각 빼기용)
pub fn summarize(entries: &[EntryInfo], now: (u16, u8, u8)) -> std::result::Result<Summary, Note> {
    let files: Vec<&EntryInfo> = entries.iter().filter(|e| e.kind == EntryKind::File && !crate::extract::is_mac_junk(&e.path)).collect();
    if files.is_empty() {
        return Err(Note::Empty);
    }
    let mut count: HashMap<Kind, (u64, u64)> = HashMap::new();
    let mut total = 0u64;
    for e in &files {
        let sz = if e.size == SIZE_UNKNOWN { 0 } else { e.size };
        total = total.saturating_add(sz);
        let c = count.entry(kinds::kind_of(&e.path)).or_default();
        c.0 += 1;
        c.1 = c.1.saturating_add(sz);
    }
    let mut v: Vec<(Kind, u64, u64)> = count.into_iter().map(|(k, (n, s))| (k, n, s)).collect();
    // 개수 많은 순, 같으면 표 순서 ('그밖'은 뒤로)
    let order = |k: Kind| kinds::TABLE.iter().position(|(x, _)| *x == k).unwrap_or(99);
    v.sort_by(|a, b| b.1.cmp(&a.1).then(order(a.0).cmp(&order(b.0))));
    // 한 종류가 전체 크기의 90% 이상이면 맨 앞으로
    if total > 0 {
        if let Some(i) = v.iter().position(|(_, _, s)| (*s as u128) * 10 >= (total as u128) * 9) {
            let x = v.remove(i);
            v.insert(0, x);
        }
    }
    let top: Vec<(Kind, u64)> = v.iter().take(2).map(|(k, n, _)| (*k, *n)).collect();
    let other = v.iter().skip(2).map(|(_, n, _)| n).sum();
    let single = (files.len() == 1).then(|| clean_name(files[0].path.rsplit('/').next().unwrap_or(&files[0].path)));
    // 시기: 1970·1980년 1월 1일, 미래, 없음은 뺀다
    let mut lo: Option<Ym> = None;
    let mut hi: Option<Ym> = None;
    for e in &files {
        let Some(m) = e.modified else { continue };
        if (m.year == 1980 || m.year == 1970) && m.month == 1 && m.day == 1 {
            continue;
        }
        if m.year < 1970 || (m.year, m.month, m.day) > now {
            continue;
        }
        let y = Ym { year: m.year, month: m.month };
        lo = Some(lo.map_or(y, |l| if (y.year, y.month) < (l.year, l.month) { y } else { l }));
        hi = Some(hi.map_or(y, |h| if (y.year, y.month) > (h.year, h.month) { y } else { h }));
    }
    let paths: Vec<&str> = files.iter().map(|e| e.path.as_str()).collect();
    let mut g = kinds::guess(&paths);
    if g.is_none() && entries.iter().any(|e| e.path.split('/').any(|c| c == ".git")) {
        g = Some(Guess::DevProject);
    }
    Ok(Summary { top, other, single, period: lo.zip(hi), unpacked: total, guess: g, content_locked: files.iter().any(|e| e.encrypted), files: files.len() as u64 })
}

/// 압축 안 경로 → 풀린 모양의 상대 경로 (풀 때 고치는 이름 그대로, NFC). 안전하지 않으면 None
fn extracted_rel(path: &str) -> Option<PathBuf> {
    match crate::pathsafe::check_path(path, &crate::limits::Limits::default()) {
        crate::pathsafe::PathVerdict::Ok { comps, .. } if !comps.is_empty() => Some(comps.iter().collect()),
        _ => None,
    }
}

/// 판정 대상 파일 목록 (폴더·맥 보조 파일 뺌). 판정하면 안 되는 목록이면 None (규칙 5)
fn judge_files(entries: &[EntryInfo]) -> Option<Vec<(PathBuf, &EntryInfo)>> {
    if entries.len() > MAX_JUDGE_ENTRIES || entries.iter().any(|e| e.kind.is_unextracted()) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for e in entries.iter().filter(|e| e.kind == EntryKind::File && !crate::extract::is_mac_junk(&e.path)) {
        if e.size == SIZE_UNKNOWN {
            return None;
        }
        let rel = extracted_rel(&e.path)?;
        // 같은 이름이 여러 번(대소문자 무시) — 풀 때 '(2)'로 바뀌므로 판정 안 함
        if !seen.insert(protect::norm(&rel)) {
            return None;
        }
        out.push((rel, e));
    }
    (!out.is_empty()).then_some(out)
}

/// 후보 폴더들 (기획서 순서): 이름 폴더, 이름 (2)~(9), 최상위 폴더 하나면 그 폴더(바로 풀린 경우)
/// 돌려주는 값: (판정할 폴더, 압축 안 경로를 붙일 기준 폴더)
fn candidates(archive: &Path, files: &[(PathBuf, &EntryInfo)]) -> Vec<(PathBuf, PathBuf)> {
    let Some(dir) = archive.parent() else { return vec![] };
    let stem = crate::open::display_stem(&archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let mut v = Vec::new();
    if !stem.is_empty() {
        v.push((dir.join(&stem), dir.join(&stem)));
        for i in 2..=9 {
            let d = dir.join(format!("{stem} ({i})"));
            v.push((d.clone(), d));
        }
    }
    // 최상위가 폴더 하나뿐이면 (자동 폴더 풀기는 한 겹만 만듦): 그 폴더 = dir/top, 경로는 dir 기준
    let tops: std::collections::HashSet<_> = files.iter().filter_map(|(r, _)| r.components().next().map(|c| c.as_os_str().to_os_string())).collect();
    if tops.len() == 1 && files.iter().all(|(r, _)| r.components().count() > 1) {
        if let Some(t) = tops.into_iter().next() {
            v.push((dir.join(&t), dir.to_path_buf()));
        }
    }
    v
}

fn dir_ok(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link(&m))
}

/// 윈도우처럼 대소문자를 가리지 않는 파일 시스템에서도, 경로 각 칸의 글자 모양이 실제 이름과 같아야 함
fn exact_case_on_disk(path: &Path) -> bool {
    let mut cur = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::Normal(name) => {
                let parent: &Path = if cur.as_os_str().is_empty() { Path::new(".") } else { &cur };
                let Ok(entries) = std::fs::read_dir(parent) else { return false };
                if !entries.filter_map(|e| e.ok()).any(|e| e.file_name() == name) {
                    return false;
                }
                cur.push(name);
            }
            other => cur.push(other),
        }
    }
    true
}

fn file_present_at(base: &Path, rel: &Path, size: u64) -> bool {
    let p = base.join(rel);
    std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file() && !is_link(&m) && m.len() == size && !crate::cloud::attrs_online_only(attrs_of(&m)) && !crate::cloud::online_only(&p))
        && exact_case_on_disk(&p)
}

/// 폴더 쪽에서 이 파일들이 모두 같은 크기로 있는지 (파일을 열지 않음). 클라우드 전용이 하나라도 있으면 모름 → false
fn all_present(base: &Path, files: &[(PathBuf, &EntryInfo)]) -> bool {
    files.iter().all(|(rel, e)| file_present_at(base, rel, e.size))
}

fn listed_present(base: &Path, rels: &[(PathBuf, u64)]) -> bool {
    !rels.is_empty() && rels.iter().all(|(rel, size)| file_present_at(base, rel, *size))
}

fn judge_hit(archive: &Path, entries: &[EntryInfo]) -> (Judge, Option<PathBuf>, Vec<(PathBuf, u64)>) {
    let Some(files) = judge_files(entries) else { return (Judge::None, None, Vec::new()) };
    for (folder, base) in candidates(archive, &files) {
        if !dir_ok(&folder) {
            continue;
        }
        if all_present(&base, &files) {
            let rels = files.iter().map(|(rel, e)| (rel.clone(), e.size)).collect();
            let judge = if files.iter().all(|(_, e)| e.crc32.is_some()) {
                Judge::Extracted { folder, files: files.len() as u64 }
            } else {
                Judge::FolderOnly { folder, files: files.len() as u64 }
            };
            return (judge, Some(base), rels);
        }
    }
    (Judge::None, None, Vec::new())
}

/// 「이미 풀었어요」 판정 (규칙 3·5): 같은 폴더 안 후보 중 위 순서로 첫 번째로 모두 맞는 폴더
pub fn judge(archive: &Path, entries: &[EntryInfo]) -> Judge {
    judge_hit(archive, entries).0
}

/// 2·3단계: 줄마다 요약·판정 (큰 것부터 — 기본 정렬 순서). 줄의 목록은 바로 버린다 (메모리 상한)
pub fn summarize_rows(rows: &[Row], ctl: &Control, on: &mut dyn FnMut(Event)) -> Result<()> {
    let now = crate::compress::today();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|a, b| rows[*b].size.cmp(&rows[*a].size));
    for i in order {
        ctl.check()?;
        let r = &rows[i];
        if r.note.is_some() {
            continue; // 클라우드 전용(열지 않음)·조각 모자람
        }
        if r.size == 0 {
            on(Event::Update { idx: i, summary: None, note: Some(Note::Empty), judge: Judge::None, judge_base: None, judge_rels: Vec::new() });
            continue;
        }
        let (summary, note, judge, judge_base, judge_rels) = match read_listing(&r.path) {
            Ok(l) => match summarize(&l.entries, now) {
                Ok(s) => {
                    let (j, base, rels) = if r.parts.len() == 1 || matches!(l.parts.style, crate::source::SplitStyle::Numbered | crate::source::SplitStyle::ZipSpan | crate::source::SplitStyle::Volumes) {
                        judge_hit(&r.path, &l.entries)
                    } else {
                        (Judge::None, None, Vec::new())
                    };
                    (Some(s), None, j, base, rels)
                }
                Err(n) => (None, Some(n), Judge::None, None, Vec::new()),
            },
            Err(n) => (None, Some(n), Judge::None, None, Vec::new()),
        };
        on(Event::Update { idx: i, summary, note, judge, judge_base, judge_rels });
    }
    Ok(())
}

/// 같은 파일 찾기: 크기가 바이트까지 같은 것끼리만, 전체 SHA-256 이 같을 때만 묶음 (이름은 보지 않음)
/// 4GB 넘는 파일은 `big_ok` 일 때만. 클라우드 전용·분할은 보지 않음. 묶음마다 가장 오래된 것이 첫 번째(남길 것)
pub fn find_dups(rows: &[Row], big_ok: bool, ctl: &Control) -> Result<Vec<Vec<usize>>> {
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if r.parts.len() == 1 && !r.cloud && r.size > 0 && (big_ok || r.size <= DUP_AUTO_MAX) {
            by_size.entry(r.size).or_default().push(i);
        }
    }
    let mut groups = Vec::new();
    let mut sizes: Vec<_> = by_size.into_iter().filter(|(_, v)| v.len() > 1).collect();
    sizes.sort_by_key(|(s, _)| *s);
    for (_, idxs) in sizes {
        let mut by_hash: HashMap<String, Vec<usize>> = HashMap::new();
        for i in idxs {
            ctl.check()?;
            match crate::verify::sha256_file(&rows[i].path, ctl) {
                Ok(h) => by_hash.entry(h).or_default().push(i),
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(_) => {}
            }
        }
        for (_, mut g) in by_hash.into_iter().filter(|(_, v)| v.len() > 1) {
            g.sort_by(|a, b| rows[*a].modified.cmp(&rows[*b].modified).then(rows[*a].path.cmp(&rows[*b].path)));
            groups.push(g);
        }
    }
    groups.sort();
    Ok(groups)
}

/// 정밀 검사 결과 (규칙 4)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// 모두 맞음 — 이때의 (크기, 수정 시각)을 지우기 직전에 다시 대조
    Same { size: u64, modified: Option<SystemTime> },
    /// 훑은 뒤 압축 파일이 바뀜 → 다시 판정
    ArchiveChanged,
    /// 폴더 쪽 파일이 없거나 크기가 다름 / 내용이 다름 / 읽지 못함
    Differs,
    /// 판정 자체가 더는 안 됨 (검사값 없음 등)
    NotJudged,
}

fn stat_row(r: &Row) -> Option<(u64, Option<SystemTime>)> {
    let mut size = 0u64;
    let mut m: Option<SystemTime> = None;
    for p in &r.parts {
        let md = std::fs::symlink_metadata(p).ok()?;
        if !md.is_file() || is_link(&md) {
            return None;
        }
        size += md.len();
        m = m.max(md.modified().ok());
    }
    Some((size, m))
}

fn crc_file(p: &Path, ctl: &Control) -> Result<u32> {
    use std::io::Read;
    let mut f = crate::compress::open_shared(p)?;
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        ctl.check()?;
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        ctl.add_done(n as u64);
    }
    Ok(h.finalize())
}

/// B 길의 정밀 검사: 목록을 새로 읽어 다시 판정하고, 폴더 쪽 파일마다 CRC32 를 계산해 목록 값과 대조
pub fn verify_extracted(r: &Row, ctl: &Control) -> Result<Check> {
    let Judge::Extracted { folder, .. } = &r.judge else { return Ok(Check::NotJudged) };
    let Some((size, modified)) = stat_row(r) else { return Ok(Check::ArchiveChanged) };
    if size != r.size || modified != r.modified {
        return Ok(Check::ArchiveChanged);
    }
    let l = match crate::open::open_archive_ex(&r.path, None, &tidy_limits()) {
        Ok(l) => l,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(_) => return Ok(Check::NotJudged),
    };
    match judge(&r.path, &l.entries) {
        Judge::Extracted { folder: f2, .. } if f2 == *folder => {}
        Judge::None => return Ok(Check::Differs),
        _ => return Ok(Check::NotJudged),
    }
    let Some(files) = judge_files(&l.entries) else { return Ok(Check::NotJudged) };
    // 같은 폴더가 후보에 두 번 나올 수 있음 (자료.zip 안이 「자료/…」: dir/자료 를 기준으로 한 것과 dir 을 기준으로 한 것).
    // judge 와 똑같이 파일이 모두 있는 쪽을 기준으로 삼는다 (실기에서 이 경우 늘 「달라요」로 남던 것 고침)
    let base = candidates(&r.path, &files).into_iter().find(|(f, b)| f == folder && all_present(b, &files)).map(|(_, b)| b).unwrap_or_else(|| folder.clone());
    for (rel, e) in &files {
        let Some(want) = e.crc32 else { return Ok(Check::NotJudged) };
        match crc_file(&base.join(rel), ctl) {
            Ok(c) if c == want => {}
            Ok(_) => return Ok(Check::Differs),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(_) => return Ok(Check::Differs),
        }
    }
    Ok(Check::Same { size, modified })
}

/// 휴지통으로 보내지 못한 까닭
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotSent {
    /// 막는 곳(이중 잠금)
    Protected,
    /// 검사한 뒤 바뀜·사라짐
    Changed,
    /// 휴지통으로 못 보냄 (쓰는 중·취소)
    Failed,
    /// 휴지통이 없는 곳(USB·네트워크 드라이브 등) — 바로 지워지므로 보내지 않음
    NoBin,
    /// 클라우드에만 있는 파일 — 지우면 다른 기기·클라우드에서도 지워지므로 보내지 않음
    CloudOnly,
}

/// 「이미 푼 것 정리」이거나, 목록에서 「이미 풀었어요」로 보이는 줄은
/// 고른 뒤 휴지통으로 보낼 때도 내용 대조를 먼저 한다.
/// 목록 단계는 이름·크기만 보므로, 내용만 다른 파일(예: 21과 12)을 실수로 보내지 않기 위함.
pub fn should_verify_before_recycle(r: &Row, bulk_b: bool) -> bool {
    bulk_b || matches!(r.judge, Judge::Extracted { .. })
}

/// 줄 하나(모든 조각)를 휴지통으로. 보내기 직전 막는 곳·크기·수정 시각을 다시 본다 (조각마다 하나씩)
pub fn recycle_row(r: &Row, protect: &ProtectSet, expect: (u64, Option<SystemTime>)) -> std::result::Result<(), NotSent> {
    for p in &r.parts {
        let md = std::fs::symlink_metadata(p).map_err(|_| NotSent::Changed)?;
        // 링크·정션 자신이거나, 실제 위치가 막는 곳이면 보내지 않음
        if is_link(&md) || protect.blocked_file(p, attrs_of(&md)).is_some() || protect.blocked_real(p).is_some() {
            return Err(NotSent::Protected);
        }
        if crate::cloud::attrs_online_only(attrs_of(&md)) || crate::cloud::online_only(p) {
            return Err(NotSent::CloudOnly);
        }
        if !crate::platform::has_recycle_bin(p) {
            return Err(NotSent::NoBin);
        }
    }
    if stat_row(r) != Some(expect) {
        return Err(NotSent::Changed);
    }
    for p in &r.parts {
        crate::platform::recycle(p).map_err(|_| NotSent::Failed)?;
    }
    Ok(())
}

/// 네트워크 폴더(NAS·서버)에 있는 줄인가 (모든 조각이)
pub fn on_network(r: &Row) -> bool {
    !r.parts.is_empty() && r.parts.iter().all(|p| crate::platform::is_network_path(p))
}

/// 네트워크 폴더에는 휴지통이 없어서, 사용자가 「영구히 지워져요」를 직접 켰을 때만 영구 삭제.
/// 부르는 쪽이 바로 앞에서 풀린 폴더와 CRC 대조(`verify_extracted` = Same)를 마친 줄만 넘긴다.
/// 링크·막는 곳·클라우드·바뀐 파일은 지우지 않음 (휴지통 보내기와 같은 검사)
pub fn delete_network_row(r: &Row, protect: &ProtectSet, expect: (u64, Option<SystemTime>)) -> std::result::Result<(), NotSent> {
    if !on_network(r) {
        return Err(NotSent::NoBin);
    }
    for p in &r.parts {
        let md = std::fs::symlink_metadata(p).map_err(|_| NotSent::Changed)?;
        if is_link(&md) || !md.is_file() || protect.blocked_file(p, attrs_of(&md)).is_some() || protect.blocked_real(p).is_some() {
            return Err(NotSent::Protected);
        }
        if crate::cloud::attrs_online_only(attrs_of(&md)) {
            return Err(NotSent::CloudOnly);
        }
    }
    if stat_row(r) != Some(expect) {
        return Err(NotSent::Changed);
    }
    for p in &r.parts {
        std::fs::remove_file(p).map_err(|_| NotSent::Failed)?;
    }
    Ok(())
}

/// 휴지통이 없는 로컬·이동식 드라이브(USB 등)의 줄인가 (모든 조각이). 네트워크 조각이 하나라도 있거나 클라우드에만 있으면 아님
pub fn on_local_no_bin(r: &Row) -> bool {
    !r.cloud && !r.parts.is_empty() && r.parts.iter().all(|p| !crate::platform::is_network_path(p) && !crate::platform::has_recycle_bin(p))
}

/// 「USB 지우기 막기」를 끄고 사용자가 영구 삭제를 직접 켰을 때만, 휴지통이 없는 로컬·이동식 드라이브의 줄을 영구 삭제.
/// 부르는 쪽이 바로 앞에서 풀린 폴더와 CRC 대조(`verify_extracted` = Same)를 마친 줄만 넘긴다.
/// 네트워크·링크·막는 곳·클라우드·바뀐 파일은 지우지 않음 (네트워크 영구 삭제와 같은 검사)
pub fn delete_local_no_bin_row(r: &Row, protect: &ProtectSet, expect: (u64, Option<SystemTime>)) -> std::result::Result<(), NotSent> {
    if !on_local_no_bin(r) {
        return Err(NotSent::NoBin);
    }
    for p in &r.parts {
        let md = std::fs::symlink_metadata(p).map_err(|_| NotSent::Changed)?;
        if is_link(&md) || !md.is_file() || protect.blocked_file(p, attrs_of(&md)).is_some() || protect.blocked_real(p).is_some() {
            return Err(NotSent::Protected);
        }
        if crate::cloud::attrs_online_only(attrs_of(&md)) || crate::cloud::online_only(p) {
            return Err(NotSent::CloudOnly);
        }
    }
    if stat_row(r) != Some(expect) {
        return Err(NotSent::Changed);
    }
    for p in &r.parts {
        std::fs::remove_file(p).map_err(|_| NotSent::Failed)?;
    }
    Ok(())
}

/// 압축 형식 묶음 (걸러 보기·정렬·맨 위 요약 줄)
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Fmt {
    Zip,
    SevenZ,
    Rar,
    Tar,
    Other,
}

impl Fmt {
    pub const ALL: [Fmt; 5] = [Fmt::Zip, Fmt::SevenZ, Fmt::Rar, Fmt::Tar, Fmt::Other];
    /// 화면 이름 (형식 이름이라 번역하지 않음, 「기타」만 번역)
    pub fn label(self) -> String {
        match self {
            Fmt::Zip => "ZIP".into(),
            Fmt::SevenZ => "7Z".into(),
            Fmt::Rar => "RAR".into(),
            Fmt::Tar => "TAR·GZ".into(),
            Fmt::Other => crate::t!("기타").into(),
        }
    }
}

/// 파일 이름으로 형식 묶음 (분할 조각 「.7z.001」「.part1.rar」「.z01」도)
pub fn fmt_of(path: &Path) -> Fmt {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut parts: Vec<&str> = name.rsplit('.').collect();
    // 숫자만인 분할 끝(001)은 떼고 그 앞을 봄
    if parts.len() > 2 && parts[0].chars().all(|c| c.is_ascii_digit()) {
        parts.remove(0);
    }
    let ext = parts.first().copied().unwrap_or("");
    match ext {
        "zip" | "zipx" | "jar" | "apk" => Fmt::Zip,
        e if e.len() == 3 && e.starts_with('z') && e[1..].chars().all(|c| c.is_ascii_digit()) => Fmt::Zip,
        "7z" => Fmt::SevenZ,
        "rar" => Fmt::Rar,
        e if e.len() == 3 && e.starts_with('r') && e[1..].chars().all(|c| c.is_ascii_digit()) => Fmt::Rar,
        "tar" | "gz" | "tgz" | "bz2" | "tbz" | "tbz2" | "xz" | "txz" | "zst" | "tzst" | "lz" | "lzma" | "lz4" | "z" | "cpio" => Fmt::Tar,
        _ => Fmt::Other,
    }
}

/// 휴지통이 없는 드라이브(USB·네트워크)에 있는지 — 확인 창에 빨간 줄로
pub fn no_recycle_bin(r: &Row) -> bool {
    !crate::platform::has_recycle_bin(&r.path)
}

/// [+ 폴더 더하기] 로 고른 폴더를 받을지 (막는 곳이면 그 이유)
pub fn can_add_root(p: &Path, protect: &ProtectSet) -> std::result::Result<(), protect::Reason> {
    match protect.blocked_real(p) {
        Some(r) => Err(r),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SalvageHealth;

    fn e(path: &str, size: u64, y: u16, m: u8) -> EntryInfo {
        EntryInfo { path: path.into(), kind: EntryKind::File, size, compressed: size, modified: Some(crate::model::Stamp { year: y, month: m, day: 2, hour: 0, minute: 0, second: 0, nanos: 0 }), encrypted: false, weak_crypto: false, attrs: 0, crc32: Some(1), salvage: SalvageHealth::Unchecked }
    }

    /// 시험 #16: 사진·영상 섞인 표본, 1980년 날짜·맥 보조 파일 섞임 → 종류 2개까지, 의미 없는 날짜 빠짐, 맥 파일 안 셈
    #[test]
    fn fmt_groups() {
        for (n, f) in [("a.zip", Fmt::Zip), ("A.ZIP", Fmt::Zip), ("b.z01", Fmt::Zip), ("c.7z", Fmt::SevenZ), ("c.7z.001", Fmt::SevenZ), ("d.part1.rar", Fmt::Rar), ("d.r00", Fmt::Rar), ("e.tar.gz", Fmt::Tar), ("e.tgz", Fmt::Tar), ("g.iso", Fmt::Other), ("h", Fmt::Other)] {
            assert_eq!(fmt_of(Path::new(n)), f, "{n}");
        }
    }

    #[test]
    fn network_delete_needs_network_and_unchanged_file() {
        let d = std::env::temp_dir().join(format!("hz-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a.zip");
        std::fs::write(&f, b"x").unwrap();
        let md = std::fs::metadata(&f).unwrap();
        let r = Row { path: f.clone(), parts: vec![f.clone()], size: 1, modified: md.modified().ok(), root: d.clone(), cloud: false, program_dir: false, guarded: false, summary: None, note: None, judge: Judge::None, judge_base: None, judge_rels: Vec::new(), dup: None, keep: false, receipt: false, sched: None };
        let protect = ProtectSet::default();
        // 네트워크가 아니면 영구 삭제 안 함
        assert!(matches!(delete_network_row(&r, &protect, (1, r.modified)), Err(NotSent::NoBin)));
        std::env::set_var("HZ_FAKE_NETWORK", d.to_string_lossy().to_string());
        assert!(on_network(&r));
        // 크기·시각이 다르면 (검사 뒤 바뀜) 지우지 않음
        assert!(matches!(delete_network_row(&r, &protect, (2, r.modified)), Err(NotSent::Changed)));
        assert!(f.exists());
        delete_network_row(&r, &protect, (1, r.modified)).unwrap();
        assert!(!f.exists());
        std::env::remove_var("HZ_FAKE_NETWORK");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn summary_rules() {
        let mut v = vec![e("a/IMG_0001.jpg", 10, 2019, 3), e("a/IMG_0002.jpg", 10, 2019, 8), e("a/IMG_0003.jpg", 10, 1980, 1), e("a/v.mp4", 1000, 2019, 5), e("a/notes.txt", 1, 2019, 4), e("__MACOSX/a/._IMG_0001.jpg", 5, 2030, 1), e("a/.DS_Store", 5, 2019, 1)];
        v[2].modified.as_mut().unwrap().day = 1;
        let s = summarize(&v, (2026, 11, 16)).unwrap();
        assert_eq!(s.files, 5);
        // 영상이 크기의 90% 이상 → 맨 앞
        assert_eq!(s.top, vec![(Kind::Video, 1), (Kind::Photo, 3)]);
        assert_eq!(s.other, 1);
        assert_eq!(s.period, Some((Ym { year: 2019, month: 3 }, Ym { year: 2019, month: 8 })));
        assert_eq!(s.guess, Some(Guess::CameraPhotos));
        assert_eq!(s.single, None);
        let one = summarize(&[e("x/보고서\u{202E}.pdf", 5, 2030, 1)], (2026, 11, 16)).unwrap();
        assert_eq!(one.single.as_deref(), Some("보고서.pdf"));
        assert_eq!(one.period, None, "미래 시각은 뺌");
        assert_eq!(summarize(&[e("__MACOSX/._a", 1, 2020, 1)], (2026, 1, 1)), Err(Note::Empty));
    }

    #[test]
    fn split_grouping() {
        let mk = |n: &str| Cand { path: PathBuf::from(n), size: 1, modified: None, attrs: 0, readonly: false };
        let g = group_dir(vec![mk("a.zip"), mk("a.z01"), mk("a.z02"), mk("b.7z.001"), mk("b.7z.002"), mk("b.7z.004"), mk("c.part1.rar"), mk("c.part2.rar"), mk("d.zip"), mk("e.z01"), mk("f.rar"), mk("f.r00"), mk("h.txt")]);
        let find = |n: &str| g.iter().find(|(v, _)| v.iter().any(|c| c.path == Path::new(n))).unwrap();
        assert_eq!(find("a.zip").0.len(), 3);
        assert_eq!(find("a.zip").0[0].path, PathBuf::from("a.z01"));
        assert_eq!(find("a.zip").1, None);
        assert_eq!(find("b.7z.001").1, Some((3, 4)), "4개 중 3개");
        assert_eq!(find("c.part1.rar").0.len(), 2);
        assert_eq!(find("d.zip").0.len(), 1);
        assert_eq!(find("e.z01").1, Some((1, 2)), ".zip 이 없음");
        assert_eq!(find("f.rar").0[0].path, PathBuf::from("f.rar"));
        assert!(!g.iter().any(|(v, _)| v.iter().any(|c| c.path == Path::new("h.txt"))));
        assert_eq!(g.len(), 6);
    }

    #[test]
    fn parked_lists_only_values_different_from_defaults() {
        assert!(!Tune::default().is_parked());
        let t = Tune { depth: 7, max_found: 5_000, net_slow: false, timeout_s: 2 };
        assert_eq!(t.parked_items(), vec![
            Parked::Depth { now: 7, default: MAX_DEPTH as u8 },
            Parked::NetSlow { now: false, default: true },
        ]);
        assert!(t.is_parked());
    }
}
