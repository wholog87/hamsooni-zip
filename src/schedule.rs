//! 「예약 압축」 — 보조 수단. 늘 떠 있는 프로그램 없이, 윈도우 작업 스케줄러의 **사용자 작업**이 정한 때에
//! `hamsooni-zip --run-schedule <id>` 를 실행 → 압축 → 끝까지 풀어 검사 → (통과했을 때만) 이 예약이 만든 오래된 압축 파일 정리 →
//! 이 PC 에만 기록 → 실패면 알림 → 끝. 통신 없음. 암호는 예약에 넣을 수 없음(평문 저장을 피함).
//! 예약을 지우거나 「모두 지우기」·`--remove-all-schedules`·완전 제거를 하면 작업 스케줄러의 작업도 지워 아무것도 남지 않는다.
use crate::{t, tp};
use std::io::Write;
use std::path::{Path, PathBuf};

/// 예약은 10개까지
pub const MAX: usize = 10;
/// 남길 개수 한도 (상세 모드)
pub const KEEP_MAX: u32 = 999;
/// 남길 개수 한도 (쉬운 모드·일반 모드)
pub const KEEP_MAX_BASIC: u32 = 99;
/// 하루 시각 한도 (상세 모드)
pub const TIMES_MAX: usize = 24;
/// 하루 시각 한도 (쉬운 모드·일반 모드)
pub const TIMES_MAX_BASIC: usize = 3;
/// 새 예약의 기본 시각 (낮 12시)
pub const DEFAULT_HOUR: u8 = 12;
pub const DEFAULT_MINUTE: u8 = 0;
/// 원본·저장 폴더 한도 (상세 모드, 각각)
pub const FOLDER_MAX: usize = 5;
/// 원본·저장 폴더 한도 (쉬운 모드·일반 모드, 각각)
pub const FOLDER_MAX_BASIC: usize = 2;
/// 작업 스케줄러 작업 이름 앞부분 (루트 폴더에 둠 → 지우면 빈 폴더도 남지 않음)
pub const TASK_PREFIX: &str = "HamsooniZip-Schedule-";
/// 정한 시각보다 이만큼(초) 넘게 늦게 시작하면 「늦게 실행」
pub const LATE_SECS: i64 = 10 * 60;
/// 이만큼(초) 지난 뒤에도 실행 기록이 없으면 「놓침」으로 보고 앱을 켤 때 물음
pub const MISSED_SECS: i64 = 30 * 60;
/// 실행 중 표시(잠금)가 이보다 오래되면 죽은 실행으로 봄
pub const LOCK_STALE_SECS: u64 = 6 * 3600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repeat {
    /// 매일 정한 시각
    Daily,
    /// 고른 요일(비트 0 = 월요일 … 6 = 일요일)의 정한 시각
    Weekly(u8),
    /// 정한 시각부터 n 시간마다 (1~12)
    Hourly(u8),
    /// 매일, 정한 시각 목록 (1~24개, 정렬·중복 없음)
    Times(Vec<(u8, u8)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub id: u32,
    pub name: String,
    pub src: PathBuf,
    pub dest: PathBuf,
    /// 원본 폴더들 (첫 항목은 src 와 같음)
    pub srcs: Vec<PathBuf>,
    /// 저장 폴더들 (첫 항목은 dest 와 같음)
    pub dests: Vec<PathBuf>,
    pub sevenz: bool,
    /// ZIP 일 때만: 목차(AI_INDEX.json)를 넣음. 기본 꺼짐. 7Z 와는 함께 쓰지 않음.
    pub index: bool,
    /// 압축 파일 안에 백업 기록 파일(`_햄순이zip 백업 기록.txt`)을 넣음. 기본 켜짐. ZIP·7Z·목차 ZIP 모두.
    pub note: bool,
    pub repeat: Repeat,
    pub hour: u8,
    pub minute: u8,
    /// 최근 몇 개를 남길지 (1~999). 쉬운 모드 화면은 99개까지만 고침
    pub keep: u32,
    /// 배터리일 때도 실행 (기본 켜짐: 노트북에서 꺼져 있으면 영영 안 돌 수 있음)
    pub on_battery: bool,
    /// 잠자기에서 깨워 실행 (기본 꺼짐. 최신 대기 모드 PC 는 무시할 수 있음)
    pub wake: bool,
    pub enabled: bool,
    /// 만든 때 (벽시계 초). 이보다 앞선 시각은 놓침으로 보지 않음
    pub created: i64,
    /// 파일 이름 앞부분. 비우면 원본 폴더 이름. 이 PC 에만 저장, 통신 없음.
    pub prefix: String,
    /// 백업에 암호를 검. 암호 자체는 여기 없고 `schedpw` 의 키 파일(DPAPI)에만 있음. 칸이 없는 옛 예약 = 꺼짐
    pub pw: bool,
    /// 키 파일과 짝을 맞추는 무작위 번호 (비밀 아님)
    pub pwkey: String,
    /// 암호를 바꿀 때마다 1씩 늘어나는 세대 번호
    pub pwgen: u32,
    /// 암호 + 목차일 때 목차 공개 (기본 꺼짐 = 목차 비공개)
    pub index_public: bool,
}

impl Schedule {
    pub fn new(id: u32, src: PathBuf, dest: PathBuf, now: i64) -> Self {
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| t!("예약 압축").into());
        let srcs = if src.as_os_str().is_empty() { Vec::new() } else { vec![src.clone()] };
        let dests = if dest.as_os_str().is_empty() { Vec::new() } else { vec![dest.clone()] };
        Schedule { id, name, src, dest, srcs, dests, sevenz: false, index: false, note: true, repeat: Repeat::Daily, hour: DEFAULT_HOUR, minute: DEFAULT_MINUTE, keep: 7, on_battery: true, wake: false, enabled: true, created: now, prefix: String::new(), pw: false, pwkey: String::new(), pwgen: 0, index_public: false }
    }
    pub fn task_name(&self) -> String {
        format!("{TASK_PREFIX}{}", self.id)
    }
    pub fn ext(&self) -> &'static str {
        if self.sevenz { "7z" } else { "zip" }
    }
    /// ZIP 이고 「목차 넣기」가 켜져 있을 때만 목차를 넣음. 7Z 에서는 항상 꺼짐.
    pub fn use_index(&self) -> bool {
        !self.sevenz && self.index
    }
    /// 백업 기록 파일을 넣는지: 켜져 있으면 ZIP·7Z·목차 ZIP 모두
    pub fn use_note(&self) -> bool {
        self.note
    }
    /// 목차의 암호 방식: 암호가 없으면 목차 그대로, 있으면 고른 대로 (기본 비공개)
    pub fn index_access(&self) -> crate::compress::AiIndexAccess {
        use crate::compress::AiIndexAccess;
        match (self.pw, self.index_public) {
            (false, _) => AiIndexAccess::Open,
            (true, true) => AiIndexAccess::Public,
            (true, false) => AiIndexAccess::Hidden,
        }
    }
    /// 만든 압축 파일 이름 앞부분. 지정한 앞부분이 있으면 그것, 없으면 원본 폴더 이름.
    pub fn stem(&self) -> String {
        let n = if self.prefix.trim().is_empty() {
            self.src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "backup".into())
        } else {
            self.prefix.trim().to_string()
        };
        safe_stem(&n)
    }
    /// 사람이 읽는 반복 설명
    pub fn when_text(&self) -> String {
        let style = crate::clockfmt::style();
        let hm = crate::clockfmt::format_hm(self.hour, self.minute, style);
        match self.repeat {
            Repeat::Daily => t!("매일 {a0}", a0 = hm),
            Repeat::Weekly(m) => {
                let days = [t!("월"), t!("화"), t!("수"), t!("목"), t!("금"), t!("토"), t!("일")];
                let d: Vec<&str> = (0..7).filter(|i| m & (1 << i) != 0).map(|i| days[i as usize]).collect();
                t!("매주 {a0} {a1}", a0 = d.join("·"), a1 = hm)
            }
            Repeat::Hourly(n) => t!("{a0}부터 {a1}시간마다", a0 = hm, a1 = n),
            Repeat::Times(_) => {
                let list = clock_times(self).into_iter().map(|(h, m)| crate::clockfmt::format_hm(h, m, style)).collect::<Vec<_>>().join(", ");
                t!("매일 {a0}", a0 = list)
            }
        }
    }
}

/// 쉬운·일반 모드의 시각 한도, 상세 모드는 더 넓음
pub fn times_limit(expert: bool) -> usize {
    if expert { TIMES_MAX } else { TIMES_MAX_BASIC }
}
/// 쉬운·일반 모드의 남길 개수 한도, 상세 모드는 더 넓음
pub fn keep_limit(expert: bool) -> u32 {
    if expert { KEEP_MAX } else { KEEP_MAX_BASIC }
}
pub fn folder_limit(expert: bool) -> usize {
    if expert { FOLDER_MAX } else { FOLDER_MAX_BASIC }
}

/// 쉬운·일반 모드 한도를 넘는, 상세에서 정한 값 (화면에는 한 줄로만 안내)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OverBasic {
    pub times: Option<(usize, usize)>,
    pub keep: Option<(u32, u32)>,
    pub srcs: Option<(usize, usize)>,
    pub dests: Option<(usize, usize)>,
}

impl OverBasic {
    pub fn is_empty(&self) -> bool {
        self.times.is_none() && self.keep.is_none() && self.srcs.is_none() && self.dests.is_none()
    }
}

pub fn over_basic(s: &Schedule) -> OverBasic {
    let srcs = if s.srcs.is_empty() && !s.src.as_os_str().is_empty() { 1 } else { s.srcs.len() };
    let dests = if s.dests.is_empty() && !s.dest.as_os_str().is_empty() { 1 } else { s.dests.len() };
    OverBasic {
        times: match &s.repeat {
            Repeat::Times(t) if t.len() > TIMES_MAX_BASIC => Some((t.len(), TIMES_MAX_BASIC)),
            _ => None,
        },
        keep: if s.keep > KEEP_MAX_BASIC { Some((s.keep, KEEP_MAX_BASIC)) } else { None },
        srcs: if srcs > FOLDER_MAX_BASIC { Some((srcs, FOLDER_MAX_BASIC)) } else { None },
        dests: if dests > FOLDER_MAX_BASIC { Some((dests, FOLDER_MAX_BASIC)) } else { None },
    }
}

fn normalize_folders(v: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in v {
        if p.as_os_str().is_empty() {
            continue;
        }
        if out.iter().any(|o| o == p) {
            continue;
        }
        out.push(p.clone());
        if out.len() >= FOLDER_MAX {
            break;
        }
    }
    out
}

pub fn sources(s: &Schedule) -> Vec<PathBuf> {
    if s.srcs.is_empty() {
        if s.src.as_os_str().is_empty() { Vec::new() } else { vec![s.src.clone()] }
    } else {
        s.srcs.clone()
    }
}

pub fn destinations(s: &Schedule) -> Vec<PathBuf> {
    if s.dests.is_empty() {
        if s.dest.as_os_str().is_empty() { Vec::new() } else { vec![s.dest.clone()] }
    } else {
        s.dests.clone()
    }
}

pub fn prepare_folders(s: &mut Schedule) {
    let srcs = normalize_folders(&sources(s));
    if let Some(first) = srcs.first() {
        s.src = first.clone();
    }
    s.srcs = srcs;
    let dests = normalize_folders(&destinations(s));
    if let Some(first) = dests.first() {
        s.dest = first.clone();
    }
    s.dests = dests;
}

pub fn parse_hm(v: &str) -> Option<(u8, u8)> {
    let (h, m) = v.trim().split_once(':')?;
    let (h, m) = (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

/// 잘못된 값 무시, 정렬·중복 제거, 24개로 자름
pub fn normalize_times(times: &[(u8, u8)]) -> Vec<(u8, u8)> {
    let mut v: Vec<(u8, u8)> = times.iter().copied().filter(|(h, m)| *h < 24 && *m < 60).collect();
    v.sort_unstable();
    v.dedup();
    v.truncate(TIMES_MAX);
    v
}

/// 이 예약이 하루 안에서 쓰는 시각들
pub fn clock_times(s: &Schedule) -> Vec<(u8, u8)> {
    match &s.repeat {
        Repeat::Times(t) => {
            let t = normalize_times(t);
            if t.is_empty() { vec![(s.hour.min(23), s.minute.min(59))] } else { t }
        }
        _ => vec![(s.hour, s.minute)],
    }
}

/// 하루 여러 번이면 시각을 정리하고 첫 시각을 time 값과 맞춤
pub fn prepare_clock(s: &mut Schedule) {
    if let Repeat::Times(t) = &s.repeat {
        let t = normalize_times(t);
        if !t.is_empty() {
            s.hour = t[0].0;
            s.minute = t[0].1;
            s.repeat = Repeat::Times(t);
        }
    }
}

// ---------------------------------------------------------------- 시각 계산 (벽시계 초)

fn day_start(t: i64) -> i64 {
    t.div_euclid(86400) * 86400
}
/// 월요일 = 0
fn weekday(t: i64) -> u8 {
    (t.div_euclid(86400) + 3).rem_euclid(7) as u8
}

/// `now` 이하에서 가장 최근의 예정 시각
pub fn last_due(s: &Schedule, now: i64) -> Option<i64> {
    let hm = s.hour as i64 * 3600 + s.minute as i64 * 60;
    match s.repeat {
        Repeat::Daily => {
            let t = day_start(now) + hm;
            Some(if t <= now { t } else { t - 86400 })
        }
        Repeat::Weekly(m) => (0..8).map(|d| day_start(now) - d * 86400 + hm).find(|&t| t <= now && m & (1 << weekday(t)) != 0),
        Repeat::Hourly(n) => {
            let step = n.clamp(1, 12) as i64 * 3600;
            // 작업 스케줄러: 매일 정한 시각에 시작해 하루 동안 n 시간마다 반복
            (0..2).filter_map(|d| {
                let base = day_start(now) - d * 86400 + hm;
                if base > now {
                    return None;
                }
                let k = ((now - base) / step).min((86400 - 1) / step);
                Some(base + k * step)
            }).max()
        }
        Repeat::Times(_) => clock_times(s)
            .into_iter()
            .flat_map(|(h, m)| {
                let off = h as i64 * 3600 + m as i64 * 60;
                [day_start(now) + off, day_start(now) - 86400 + off]
            })
            .filter(|&t| t <= now)
            .max(),
    }
}

/// `now` 뒤 가장 가까운 예정 시각 (목록 「다음」 표시용)
pub fn next_due(s: &Schedule, now: i64) -> Option<i64> {
    // 1분씩 앞으로 가며 찾지 않고, 8일 뒤에서 last_due 를 거꾸로 따라간다
    let mut t = last_due(s, now + 8 * 86400)?;
    let mut best = None;
    while t > now {
        best = Some(t);
        t = last_due(s, t - 1)?;
    }
    best
}

// ---------------------------------------------------------------- 저장 (설정 폴더의 schedules.txt)

#[cfg(test)]
thread_local! {
    static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub fn set_test_dir(d: Option<PathBuf>) {
    TEST_DIR.with(|t| *t.borrow_mut() = d);
}

pub fn dir() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = TEST_DIR.with(|d| d.borrow().clone()) {
        return d;
    }
    crate::settings::Settings::path().parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

fn repeat_key(r: &Repeat) -> String {
    match r {
        Repeat::Daily => "daily".into(),
        Repeat::Weekly(m) => format!("weekly:{m}"),
        Repeat::Hourly(n) => format!("hourly:{n}"),
        Repeat::Times(_) => "times".into(),
    }
}
fn repeat_from(v: &str) -> Option<Repeat> {
    match v.split_once(':') {
        None if v == "daily" => Some(Repeat::Daily),
        None if v == "times" => Some(Repeat::Times(Vec::new())),
        Some(("weekly", m)) => m.parse::<u8>().ok().filter(|m| *m & 0x7f != 0 && *m < 0x80).map(Repeat::Weekly),
        Some(("hourly", n)) => n.parse::<u8>().ok().filter(|n| (1..=12).contains(n)).map(Repeat::Hourly),
        _ => None,
    }
}

fn folder_extra_lines(key: &str, folders: &[PathBuf]) -> String {
    folders.iter().skip(1).map(|p| format!("{key}={}\n", p.display())).collect()
}

fn times_line(s: &Schedule) -> String {
    match &s.repeat {
        Repeat::Times(_) => {
            let t = clock_times(s);
            format!("times={}
", t.iter().map(|(h, m)| format!("{h:02}:{m:02}")).collect::<Vec<_>>().join(","))
        }
        _ => String::new(),
    }
}

fn add_folder(list: &mut Vec<PathBuf>, first: &mut PathBuf, v: &str) {
    let p = PathBuf::from(v);
    if p.as_os_str().is_empty() {
        return;
    }
    if first.as_os_str().is_empty() {
        *first = p.clone();
    }
    if list.iter().any(|o| o == &p) {
        return;
    }
    if list.len() < FOLDER_MAX {
        list.push(p);
    }
}

fn finish_times(s: &mut Schedule, times: Option<Vec<(u8, u8)>>) {
    if !matches!(s.repeat, Repeat::Times(_)) {
        return;
    }
    let mut t = times.unwrap_or_default();
    if t.is_empty() && s.hour < 24 && s.minute < 60 {
        t.push((s.hour, s.minute));
    }
    t = normalize_times(&t);
    if t.is_empty() {
        t = vec![(DEFAULT_HOUR, DEFAULT_MINUTE)];
    }
    s.hour = t[0].0;
    s.minute = t[0].1;
    s.repeat = Repeat::Times(t);
}

pub fn to_text(list: &[Schedule]) -> String {
    let mut o = String::from("# 햄순이zip 예약 압축 (암호는 넣지 않음)\n");
    for s in list {
        o.push_str(&format!(
            "[schedule]\nid={}\nname={}\nprefix={}\nsrc={}\n{}dest={}\n{}format={}\nindex={}\nnote={}\nrepeat={}\ntime={:02}:{:02}\n{}keep={}\non_battery={}\nwake={}\nenabled={}\ncreated={}\n",
            s.id, crate::hzset::clean_text(&s.name), crate::hzset::clean_text(&s.prefix), s.src.display(), folder_extra_lines("srcs", &sources(s)), s.dest.display(), folder_extra_lines("dests", &destinations(s)), s.ext(), u8::from(s.index), u8::from(s.note), repeat_key(&s.repeat), s.hour, s.minute, times_line(s), s.keep, s.on_battery as u8, s.wake as u8, s.enabled as u8, s.created
        ));
        // 암호 칸은 켰을 때만 (옛 판·암호 없는 예약의 파일 모양은 그대로)
        if s.pw {
            o.push_str(&format!("pw=1\npwkey={}\npwgen={}\n", s.pwkey.chars().filter(char::is_ascii_hexdigit).collect::<String>(), s.pwgen));
        }
        if s.index_public {
            o.push_str("index_access=public\n");
        }
    }
    o
}

pub fn parse(text: &str) -> Vec<Schedule> {
    let mut out: Vec<Schedule> = vec![];
    let mut cur: Option<Schedule> = None;
    let mut times: Option<Vec<(u8, u8)>> = None;
    let push = |c: Option<Schedule>, times: Option<Vec<(u8, u8)>>, out: &mut Vec<Schedule>| {
        if let Some(mut s) = c {
            finish_times(&mut s, times);
            prepare_folders(&mut s);
            if s.id > 0 && !s.src.as_os_str().is_empty() && !s.dest.as_os_str().is_empty() && out.len() < MAX && !out.iter().any(|o| o.id == s.id) {
                out.push(s);
            }
        }
    };
    // 메모장 등이 붙인 BOM 은 무시
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for l in text.lines().map(str::trim) {
        if l == "[schedule]" {
            push(cur.take(), times.take(), &mut out);
            cur = Some(Schedule::new(0, PathBuf::new(), PathBuf::new(), 0));
            continue;
        }
        let (Some(s), Some((k, v))) = (cur.as_mut(), l.split_once('=')) else { continue };
        match k {
            "id" => s.id = v.parse().unwrap_or(0),
            "name" => s.name = crate::hzset::clean_text(v).chars().take(40).collect(),
            "prefix" => s.prefix = crate::hzset::clean_text(v),
            "src" | "srcs" => add_folder(&mut s.srcs, &mut s.src, v),
            "dest" | "dests" => add_folder(&mut s.dests, &mut s.dest, v),
            "format" => s.sevenz = v == "7z",
            "index" => s.index = v == "1",
            "note" => s.note = v != "0",
            "repeat" => {
                if let Some(r) = repeat_from(v) {
                    s.repeat = r;
                }
            }
            "time" => {
                if let Some((h, m)) = parse_hm(v) {
                    (s.hour, s.minute) = (h, m);
                }
            }
            "times" => {
                let n = normalize_times(&v.split(',').filter_map(parse_hm).collect::<Vec<_>>());
                if !n.is_empty() {
                    times = Some(n);
                }
            }
            "keep" => s.keep = v.parse::<u32>().unwrap_or(7).clamp(1, KEEP_MAX),
            "on_battery" => s.on_battery = v == "1",
            "wake" => s.wake = v == "1",
            "enabled" => s.enabled = v == "1",
            "created" => s.created = v.parse().unwrap_or(0),
            "pw" => s.pw = v == "1",
            "pwkey" => s.pwkey = v.chars().filter(char::is_ascii_hexdigit).take(64).collect(),
            "pwgen" => s.pwgen = v.parse().unwrap_or(0),
            "index_access" => s.index_public = v == "public",
            _ => {}
        }
    }
    push(cur, times, &mut out);
    out
}

pub fn load() -> Vec<Schedule> {
    std::fs::read_to_string(dir().join("schedules.txt")).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(list: &[Schedule]) -> std::io::Result<()> {
    let d = dir();
    std::fs::create_dir_all(&d)?;
    let p = d.join("schedules.txt");
    if list.is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    let tmp = d.join("schedules.txt.tmp");
    // 설정 잠금이 있으면 표시 줄(잠금 기록이 지워지면 알아봄)
    let mark = if d.join(crate::lock::FILE).exists() { "locked=1\n" } else { "" };
    std::fs::write(&tmp, format!("{mark}{}", to_text(list)))?;
    crate::safemove::sync_file(&tmp)?;
    std::fs::rename(tmp, p)?;
    crate::lock::reseal_disk();
    Ok(())
}

pub fn next_id(list: &[Schedule]) -> u32 {
    list.iter().map(|s| s.id).max().unwrap_or(0) + 1
}

/// 이 즐겨찾기 폴더를 쓰는 예약 이름들 (즐겨찾기를 빼기 전에 경고)
pub fn users_of(list: &[Schedule], folder: &Path) -> Vec<String> {
    list.iter().filter(|s| sources(s).iter().any(|p| p == folder) || destinations(s).iter().any(|p| p == folder)).map(|s| s.name.clone()).collect()
}

/// 처음 예약을 만들 때 한 번 보여 주는 「보조 수단」 안내를 확인했는지
pub fn acked() -> bool {
    dir().join("schedule-ack").is_file()
}
pub fn set_acked() {
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(dir().join("schedule-ack"), "1");
}

/// 저장 위치가 원본 폴더와 같거나 그 안인가 (윈도우는 대소문자를 가리지 않음)
fn dest_inside(d: &Path, src: &Path) -> bool {
    if d == src || d.starts_with(src) {
        return true;
    }
    cfg!(windows) && {
        let f = |p: &Path| crate::casefold::fold(&p.to_string_lossy().replace('/', "\\")).trim_end_matches('\\').to_string();
        let (d, s) = (f(d), f(src));
        d == s || d.starts_with(&format!("{s}\\"))
    }
}

/// 새 예약·고친 예약이 쓸 만한지 (안 되면 이유)
pub fn validate(s: &Schedule) -> Result<(), &'static str> {
    let srcs = sources(s);
    let dests = destinations(s);
    if srcs.is_empty() || dests.is_empty() || srcs.iter().any(|p| p.as_os_str().is_empty()) || dests.iter().any(|p| p.as_os_str().is_empty()) {
        return Err(t!("원본 폴더와 저장 위치를 골라 주세요"));
    }
    if srcs.len() != normalize_folders(&srcs).len() {
        return Err(t!("같은 원본 폴더가 두 번 들어 있어요"));
    }
    if dests.len() != normalize_folders(&dests).len() {
        return Err(t!("같은 저장 위치가 두 번 들어 있어요"));
    }
    for d in &dests {
        if crate::savedest::is_protected(d) {
            return Err(t!("윈도우 폴더나 C 드라이브 맨 위예요. 다른 폴더를 골라 주세요."));
        }
        for src in &srcs {
            if dest_inside(d, src) {
                return Err(t!("저장 위치는 원본 폴더 밖에 있어야 해요 (안에 두면 압축 파일이 계속 다시 담겨요)"));
            }
        }
    }
    if matches!(s.repeat, Repeat::Weekly(0)) {
        return Err(t!("요일을 하나 이상 골라 주세요"));
    }
    if let Repeat::Times(t) = &s.repeat {
        if normalize_times(t).is_empty() {
            return Err(t!("시각을 하나 이상 골라 주세요"));
        }
    }
    prepared_prefix(&s.prefix)?;
    Ok(())
}

/// 앞부분 글자 수 한도 (뒤에 날짜·시각·(n)·확장자가 붙음)
pub const PREFIX_MAX_CHARS: usize = 200;

fn bad_prefix_char(c: char) -> bool {
    matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() || crate::risky::is_invisible(c)
}

fn safe_stem(n: &str) -> String {
    let mut s: String = n.chars().map(|c| if bad_prefix_char(c) { '_' } else { c }).collect();
    s = s.trim().trim_end_matches('.').trim().to_string();
    if s.is_empty() {
        return "backup".into();
    }
    if crate::pathsafe::is_reserved(&s) {
        s.insert(0, '_');
    }
    if s.chars().count() > PREFIX_MAX_CHARS {
        s = s.chars().take(PREFIX_MAX_CHARS).collect();
        s = s.trim_end().trim_end_matches('.').to_string();
        if s.is_empty() {
            return "backup".into();
        }
    }
    s
}

/// 앞부분 검사. 비어 있으면 원본 폴더 이름을 쓰므로 통과.
pub fn prefix_error(raw: &str) -> Option<&'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if t.chars().any(bad_prefix_char) {
        return Some(t!("파일 이름 앞부분에 쓸 수 없는 글자가 있어요"));
    }
    if t.ends_with('.') {
        return Some(t!("파일 이름 앞부분은 점(.)으로 끝날 수 없어요"));
    }
    if crate::pathsafe::is_reserved(t) {
        return Some(t!("파일 이름 앞부분이 윈도우에서 쓸 수 없는 이름이에요 (CON, NUL, COM1 등)"));
    }
    None
}

/// 앞부분을 정리한다. 길면 자르고 trimmed=true.
pub fn prepared_prefix(raw: &str) -> Result<(String, bool), &'static str> {
    if let Some(e) = prefix_error(raw) {
        return Err(e);
    }
    let t = raw.trim().to_string();
    if t.is_empty() {
        return Ok((String::new(), false));
    }
    if t.chars().count() <= PREFIX_MAX_CHARS {
        return Ok((t, false));
    }
    let mut s: String = t.chars().take(PREFIX_MAX_CHARS).collect();
    s = s.trim_end().to_string();
    Ok((s, true))
}

// ---------------------------------------------------------------- 상태·기록

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Normal,
    Late,
    Missed,
    Failed,
    /// 백업은 만들었지만 빠진 파일이 있어 사용자가 확인해야 함
    Check,
}
impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Normal => "ok",
            Status::Late => "late",
            Status::Missed => "missed",
            Status::Failed => "failed",
            Status::Check => "check",
        }
    }
    pub fn from_key(k: &str) -> Option<Status> {
        Some(match k {
            "ok" => Status::Normal,
            "late" => Status::Late,
            "missed" => Status::Missed,
            "failed" => Status::Failed,
            "check" => Status::Check,
            _ => return None,
        })
    }
    pub fn text(self) -> &'static str {
        match self {
            Status::Normal => t!("정상"),
            Status::Late => t!("늦게 실행"),
            Status::Missed => t!("놓침"),
            Status::Failed => t!("실패"),
            Status::Check => t!("확인 필요"),
        }
    }
}

/// 예약마다 마지막 결과 (schedule-<id>.state)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// 처리한(실행했거나 놓침으로 넘긴) 마지막 예정 시각
    pub handled_due: i64,
    pub last_start: i64,
    pub last: Option<Status>,
    pub reason: String,
    pub output: String,
    /// 마지막 실패의 예정 시각·시작 시각·이유, 사용자가 아직 못 봤는지 (다음에 앱을 열면 첫 화면에 보여 줌)
    pub fail_due: i64,
    pub fail_start: i64,
    pub fail_reason: String,
    pub fail_unseen: bool,
    /// 이 예약이 오래된 백업을 처음 지운 뒤 한 줄 알림을 이미 했는지
    pub prune_told: bool,
    /// 마지막으로 백업을 만든 암호 세대 (0 = 암호 없음·기록 없음)
    pub pwgen: u32,
}

fn state_path(id: u32) -> PathBuf {
    dir().join(format!("schedule-{id}.state"))
}
pub fn load_state(id: u32) -> State {
    let mut st = State::default();
    for l in std::fs::read_to_string(state_path(id)).unwrap_or_default().lines() {
        if let Some((k, v)) = l.split_once('=') {
            match k {
                "handled_due" => st.handled_due = v.parse().unwrap_or(0),
                "last_start" => st.last_start = v.parse().unwrap_or(0),
                "last" => st.last = Status::from_key(v),
                "reason" => st.reason = v.into(),
                "output" => st.output = v.into(),
                "fail_due" => st.fail_due = v.parse().unwrap_or(0),
                "fail_start" => st.fail_start = v.parse().unwrap_or(0),
                "fail_reason" => st.fail_reason = v.into(),
                "fail_unseen" => st.fail_unseen = v == "1",
                "prune_told" => st.prune_told = v == "1",
                "pwgen" => st.pwgen = v.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    st
}
pub fn save_state(id: u32, st: &State) {
    let t = format!(
        "handled_due={}\nlast_start={}\nlast={}\nreason={}\noutput={}\nfail_due={}\nfail_start={}\nfail_reason={}\nfail_unseen={}\nprune_told={}\npwgen={}\n",
        st.handled_due,
        st.last_start,
        st.last.map(Status::key).unwrap_or(""),
        st.reason.replace(['\n', '\r'], " "),
        st.output.replace(['\n', '\r'], " "),
        st.fail_due,
        st.fail_start,
        st.fail_reason.replace(['\n', '\r'], " "),
        u8::from(st.fail_unseen),
        u8::from(st.prune_told),
        st.pwgen
    );
    let _ = std::fs::create_dir_all(dir());
    write_whole(&state_path(id), t.as_bytes());
}

/// 작은 기록 파일을 통째로 바꾼다: 옆 임시 파일에 다 쓰고 내려 둔 뒤 이름 바꾸기.
/// 예전엔 바로 덮어써서 쓰는 중 전원이 꺼지면 빈 파일이 남아 「만든 목록」(오래된 것 정리)·실행 기록을 잃을 수 있었음.
fn write_whole(p: &Path, data: &[u8]) {
    let mut tmp = p.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let ok = std::fs::write(&tmp, data).is_ok() && crate::safemove::sync_file(&tmp).is_ok() && std::fs::rename(&tmp, p).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::write(p, data);
    }
}

pub fn stamp_text(t: i64) -> String {
    let s = crate::platform::local_secs_stamp(t);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", s.year, s.month, s.day, s.hour, s.minute)
}

/// 화면용 시각 (기록 파일은 `stamp_text` 의 24시간을 유지)
pub fn stamp_display(t: i64) -> String {
    let s = crate::platform::local_secs_stamp(t);
    let hm = crate::clockfmt::format_hm_current(s.hour, s.minute);
    format!("{:04}-{:02}-{:02} {hm}", s.year, s.month, s.day)
}

/// 이 PC 에만 남기는 기록 (schedule-log.txt, 256KB 넘으면 뒤쪽 절반만 남김)
pub fn log(s: &Schedule, due: Option<i64>, start: i64, status: Status, detail: &str) {
    let p = dir().join("schedule-log.txt");
    if std::fs::metadata(&p).map(|m| m.len() > 256 << 10).unwrap_or(false) {
        if let Ok(t) = std::fs::read_to_string(&p) {
            let cut = t.len() / 2;
            let cut = t[cut..].find('\n').map(|i| cut + i + 1).unwrap_or(cut);
            let _ = std::fs::write(&p, &t[cut..]);
        }
    }
    let line = format!(
        "{}\t#{} {}\t{}: {}\t{}: {}\t{}\tkey={}\n",
        status.text(),
        s.id,
        s.name,
        t!("예정"),
        due.map(stamp_text).unwrap_or_else(|| "-".into()),
        t!("시작"),
        stamp_text(start),
        detail.replace(['\n', '\r', '\t'], " "),
        status.key()
    );
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// 기록 한 줄 (달력용). 날짜는 예정 시각이 있으면 그 날, 없으면 시작한 날
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRec {
    pub id: u32,
    pub status: Status,
    pub due: Option<String>,
    pub start: String,
    pub detail: String,
}

impl LogRec {
    /// "YYYY-MM-DD"
    pub fn day(&self) -> &str {
        &self.due.as_deref().unwrap_or(&self.start)[..10]
    }
}

/// " 21:00" 꼴을 글 안에서 찾음
fn find_stamp(s: &str) -> Option<String> {
    let b = s.as_bytes();
    (0..b.len().saturating_sub(15)).find_map(|i| {
        let w = b.get(i..i + 16)?;
        let ok = w.iter().enumerate().all(|(k, c)| match k {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            13 => *c == b':',
            _ => c.is_ascii_digit(),
        });
        ok.then(|| String::from_utf8_lossy(w).into_owned())
    })
}

/// 한 줄을 읽음. 알림 결과 같은 다른 줄과 읽을 수 없는 줄은 None
pub fn parse_log_line(line: &str) -> Option<LogRec> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() < 5 {
        return None;
    }
    let id: u32 = f[1].strip_prefix('#')?.split(' ').next()?.parse().ok()?;
    let key = f.iter().skip(5).find_map(|x| x.strip_prefix("key="));
    let status = match key {
        Some(k) => Status::from_key(k)?,
        None => [Status::Normal, Status::Late, Status::Missed, Status::Failed, Status::Check].into_iter().find(|k| k.text() == f[0])?,
    };
    let start = find_stamp(f[3])?;
    Some(LogRec { id, status, due: find_stamp(f[2]), start, detail: f[4].to_string() })
}

/// 이 예약의 기록 전체 (오래된 것부터). 이 PC 의 schedule-log.txt 만 읽음
pub fn read_log(id: u32) -> Vec<LogRec> {
    let t = std::fs::read_to_string(dir().join("schedule-log.txt")).unwrap_or_default();
    t.lines().filter_map(parse_log_line).filter(|r| r.id == id).collect()
}

/// 달력 한 달: (1일의 요일 월=0, 그 달의 날 수)
pub fn month_layout(year: i32, month: u32) -> (u8, u8) {
    let days = crate::platform::days_from_civil(year as i64, month as i64, 1);
    let (ny, nm) = if month >= 12 { (year as i64 + 1, 1) } else { (year as i64, month as i64 + 1) };
    let next = crate::platform::days_from_civil(ny, nm, 1);
    ((days + 3).rem_euclid(7) as u8, (next - days) as u8)
}

/// 그 날 예정이 있는가 (켜져 있고 만든 날 이후일 때만)
pub fn fires_on(s: &Schedule, year: i32, month: u32, day: u32) -> bool {
    let d = crate::platform::days_from_civil(year as i64, month as i64, day as i64);
    if !s.enabled || d * 86400 + 86399 < s.created {
        return false;
    }
    match s.repeat {
        Repeat::Weekly(m) => m & (1 << (d + 3).rem_euclid(7)) != 0,
        Repeat::Daily | Repeat::Hourly(_) | Repeat::Times(_) => true,
    }
}

/// 그 날의 예정 시각들 (오래된 것부터)
pub fn due_on_day(s: &Schedule, year: i32, month: u32, day: u32) -> Vec<i64> {
    if !fires_on(s, year, month, day) {
        return Vec::new();
    }
    let start = crate::platform::days_from_civil(year as i64, month as i64, day as i64) * 86400;
    due_times(s, start - 1, 1).into_iter().filter(|&t| t >= start && t < start + 86400).collect()
}

/// 앞으로 `days` 일 동안의 예정 시각들
pub fn due_times(s: &Schedule, from: i64, days: i64) -> Vec<i64> {
    let mut v = Vec::new();
    let mut t = from;
    while let Some(n) = next_due(s, t) {
        if n > from + days * 86400 || v.len() >= 400 {
            break;
        }
        v.push(n);
        t = n;
    }
    v
}

/// 이 예약과 시각이 `gap_min` 분 안쪽으로 겹치는 다른 (켜진) 예약: (이름, 가까운 시각)
pub fn close_to_others(list: &[Schedule], s: &Schedule, now: i64, gap_min: i64) -> Vec<(String, i64)> {
    if !s.enabled {
        return Vec::new();
    }
    let mine = due_times(s, now, 8);
    list.iter()
        .filter(|o| o.id != s.id && o.enabled)
        .filter_map(|o| {
            let theirs = due_times(o, now, 8);
            mine.iter().find(|a| theirs.iter().any(|b| (*a - *b).abs() < gap_min * 60)).map(|a| (o.name.clone(), *a))
        })
        .collect()
}

/// 놓친 예정 시각들 (오래된 것부터, 하루 최대 횟수만큼). 앱을 켤 때 하나씩 물음
pub fn missed_list(s: &Schedule, st: &State, now: i64) -> Vec<i64> {
    if !s.enabled {
        return Vec::new();
    }
    let Some(mut t) = last_due(s, now - MISSED_SECS) else { return Vec::new() };
    let mut v = Vec::new();
    while t > st.handled_due && t >= s.created {
        v.push(t);
        if v.len() >= TIMES_MAX {
            break;
        }
        match last_due(s, t - 1) {
            Some(prev) if prev < t => t = prev,
            _ => break,
        }
    }
    v.reverse();
    // 가장 최근 놓친 날의 시각만 물음 (매일은 하나, 하루 여러 번은 그날의 여러 시각)
    if let Some(&latest) = v.last() {
        let start = day_start(latest);
        v.retain(|&t| t >= start);
    }
    v
}

/// 앱을 켤 때: 예정 시각이 지났는데 실행 기록이 없는 예약 (가장 최근 것)
pub fn missed(s: &Schedule, st: &State, now: i64) -> Option<i64> {
    missed_list(s, st, now).last().copied()
}

/// 놓친 것을 이번엔 넘김 (기록에 「놓침」)
pub fn skip_missed(s: &Schedule, due: i64, now: i64) {
    let mut st = load_state(s.id);
    st.handled_due = due;
    st.last = Some(Status::Missed);
    st.reason = tp!("놓친 예약을 이번에는 건너뛰었어요");
    save_state(s.id, &st);
    log(s, Some(due), now, Status::Missed, &st.reason);
}

// ---------------------------------------------------------------- 만든 파일 목록·정리

/// 이 예약이 만든 압축 파일 목록 (schedule-<id>.made: 파일 이름 \t 크기). 정리는 여기 적힌 것만
fn made_path(id: u32) -> PathBuf {
    dir().join(format!("schedule-{id}.made"))
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct MadeItem {
    name: String,
    size: u64,
    dest: PathBuf,
}

pub fn made_list(id: u32) -> Vec<(String, u64)> {
    made_items(id, &PathBuf::new()).into_iter().map(|m| (m.name, m.size)).collect()
}

fn made_items(id: u32, fallback_dest: &Path) -> Vec<MadeItem> {
    std::fs::read_to_string(made_path(id))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut p = l.split('\t');
            let name = p.next()?.to_string();
            let size = p.next()?.parse().ok()?;
            let dest = match p.next() {
                Some(d) if !d.is_empty() => PathBuf::from(d),
                _ => fallback_dest.to_path_buf(),
            };
            Some(MadeItem { name, size, dest })
        })
        .collect()
}

fn save_made_items(id: u32, list: &[MadeItem]) {
    let t: String = list.iter().map(|m| {
        if m.dest.as_os_str().is_empty() {
            format!("{}\t{}\n", m.name, m.size)
        } else {
            format!("{}\t{}\t{}\n", m.name, m.size, m.dest.display())
        }
    }).collect();
    write_whole(&made_path(id), t.as_bytes());
}

/// 이름이 이 예약이 만드는 모양인지: `<stem> YYYY-MM-DD HHMM[ (n)].<ext>`
pub fn name_matches(s: &Schedule, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(&format!("{} ", s.stem())) else { return false };
    let Some(rest) = rest.strip_suffix(&format!(".{}", s.ext())) else { return false };
    let b = rest.as_bytes();
    if b.len() < 15 {
        return false;
    }
    let pat = b"dddd-dd-dd dddd";
    let ok = pat.iter().zip(b).all(|(p, c)| if *p == b'd' { c.is_ascii_digit() } else { p == c });
    ok && tail_groups(&rest[15..]).is_some()
}

/// 이름 끝부분(시각 뒤 ~ 확장자 앞) 해석: ` (2)` 같은 겹침 번호와 ` (3개 빠짐)` 같은 빠짐 표시가 몇 개든 이어질 수 있음.
/// 돌려주는 것: 빠짐 표시가 있었는지. 모양이 아니면 None. 빠짐 표시는 언어마다 글이 달라서 「숫자로 시작하고 괄호·경로 문자가 없는 짧은 글」로만 알아봄.
pub fn tail_groups(mut tail: &str) -> Option<bool> {
    let mut marked = false;
    while !tail.is_empty() {
        let inner_end = tail.strip_prefix(" (")?.find(')')?;
        let inner = &tail[2..2 + inner_end];
        if inner.is_empty() || inner.chars().count() > 40 || inner.contains(['(', '/', '\\']) || !inner.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        if !inner.chars().all(|c| c.is_ascii_digit()) {
            marked = true;
        }
        tail = &tail[2 + inner_end + 1..];
    }
    Some(marked)
}

/// 이 이름이 「파일이 빠진 백업」 표시(` (N개 빠짐)` 꼴)를 달고 있는지
pub fn name_is_marked(s: &Schedule, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(&format!("{} ", s.stem())) else { return false };
    let Some(rest) = rest.strip_suffix(&format!(".{}", s.ext())) else { return false };
    rest.len() >= 15 && rest.is_char_boundary(15) && tail_groups(&rest[15..]) == Some(true)
}

/// 빠진 파일 표시를 파일 이름에 붙인 새 이름: `<이름> (3개 빠짐).zip`. 파일 이름·전체 경로가 너무 길어지면 None
pub fn marked_name(dir: &Path, name: &str, ext: &str, n: usize) -> Option<String> {
    let base = name.strip_suffix(&format!(".{ext}"))?;
    let mark: String = format!("{}", t!("{a0}개 빠짐", a0 = n)).chars().map(|c| if bad_prefix_char(c) || c == '(' || c == ')' { ' ' } else { c }).collect();
    let mark = mark.split_whitespace().collect::<Vec<_>>().join(" ");
    let new = format!("{base} ({mark}).{ext}");
    let full = dir.join(&new);
    // 윈도우 옛 경로 한도(260)보다 여유 있게: 전체 경로 240자(UTF-16), 파일 이름 200자 안에서만
    let wide = |x: &str| x.encode_utf16().count();
    (wide(&new) <= 200 && wide(&full.to_string_lossy()) <= 240).then_some(new)
}

/// 최근 `keep` 개만 남기고 오래된 것부터 지움 (휴지통 없이 바로 삭제: 보관 개수는 디스크 공간을 아끼려는 것). 지우는 것: 목록에 있고, 이름 모양이 맞고, 크기가 그대로인 파일만.
/// (손댄 흔적이 있거나 남의 파일이면 건드리지 않고 목록에서만 뺌.) 지운 이름들을 돌려줌
pub fn prune(s: &Schedule) -> Vec<String> {
    prune_dests(s, &destinations(s))
}

/// `only` 에 든 저장 위치만 정리한다 (이번 실행에서 저장·검사에 성공한 곳).
pub fn prune_dests(s: &Schedule, only: &[PathBuf]) -> Vec<String> {
    let dests = destinations(s);
    let fallback = dests.first().cloned().unwrap_or_else(|| s.dest.clone());
    let list = made_items(s.id, &fallback);
    let mut kept = Vec::new();
    let mut gone = vec![];
    for dest in &dests {
        let mut group: Vec<MadeItem> = list.iter().filter(|m| &m.dest == dest || (m.dest.as_os_str().is_empty() && dest == &fallback)).cloned().collect();
        group.retain(|m| dest.join(&m.name).is_file());
        if only.iter().any(|d| d == dest) {
            while group.len() > s.keep as usize {
                let m = group.remove(0);
                let p = dest.join(&m.name);
                let same = std::fs::symlink_metadata(&p).map(|meta| meta.is_file() && meta.len() == m.size).unwrap_or(false);
                if same && name_matches(s, &m.name) && std::fs::remove_file(&p).is_ok() {
                    gone.push(m.name);
                }
            }
        }
        kept.extend(group);
    }
    // 더 이상 쓰지 않는 저장 폴더의 목록은 지우지 않음 (그 폴더 파일도 건드리지 않음)
    for m in list {
        let known = dests.iter().any(|d| d == &m.dest || (m.dest.as_os_str().is_empty() && d == &fallback));
        if !known {
            kept.push(m);
        }
    }
    save_made_items(s.id, &kept);
    gone
}

// ---------------------------------------------------------------- 실행

#[derive(Debug)]
pub struct RunResult {
    pub status: Status,
    /// 화면·기록용 한 줄 (실패면 진짜 이유)
    pub message: String,
    pub output: Option<PathBuf>,
    pub skipped_locked: usize,
    pub pruned: Vec<String>,
}

fn fail(msg: String) -> RunResult {
    RunResult { status: Status::Failed, message: msg, output: None, skipped_locked: 0, pruned: vec![] }
}

/// 실패 이유를 평범한 말로 (열린 파일·폴더 없음·권한 없음·공간 부족)
pub fn reason_of(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    let raw = e.raw_os_error();
    // 윈도우 ERROR_DISK_FULL(112)·ERROR_HANDLE_DISK_FULL(39), 리눅스 ENOSPC(28)
    if matches!(e.kind(), K::StorageFull) || (cfg!(windows) && matches!(raw, Some(112) | Some(39))) || (!cfg!(windows) && raw == Some(28)) {
        return tp!("저장 위치에 공간이 부족해요");
    }
    if (cfg!(windows) && matches!(raw, Some(21) | Some(55) | Some(483) | Some(1117) | Some(1167)))
        || (!cfg!(windows) && matches!(raw, Some(5) | Some(6) | Some(19) | Some(116) | Some(121) | Some(123)))
    {
        return tp!("드라이브를 읽을 수 없어요 (USB 가 빠졌거나 드라이브·네트워크에 문제가 있어요)");
    }
    match e.kind() {
        K::NotFound => tp!("폴더나 파일이 없어요"),
        K::PermissionDenied => tp!("권한이 없어요 (읽기 전용이거나 접근이 막혀 있어요)"),
        K::ReadOnlyFilesystem => tp!("쓰기가 막힌 드라이브예요 (읽기 전용)"),
        K::InvalidFilename => tp!("이름이나 경로가 너무 길거나 윈도우에서 쓸 수 없는 이름이에요"),
        _ if cfg!(windows) && matches!(raw, Some(32) | Some(33)) => tp!("다른 프로그램이 파일을 열고 있어요"),
        _ if cfg!(windows) && matches!(raw, Some(123) | Some(206)) || (!cfg!(windows) && raw == Some(36)) => tp!("이름이나 경로가 너무 길거나 윈도우에서 쓸 수 없는 이름이에요"),
        _ => tp!("파일을 읽거나 쓰지 못했어요. 다시 해 보고, 계속되면 ℹ 정보 → 진단 폴더의 기록을 보내 주세요"),
    }
}

fn parse_run_lock(s: &str) -> Option<(u32, Option<u64>)> {
    let mut it = s.split_whitespace();
    let pid = it.next()?.parse().ok()?;
    let start = it.next().and_then(|x| x.parse().ok());
    Some((pid, start))
}

/// 동시에 두 번 돌지 않게 (같은 예약이 이미 돌고 있으면 바로 끝냄)
pub struct RunLock(PathBuf);
impl RunLock {
    pub fn take(id: u32) -> Option<RunLock> {
        let p = dir().join(format!("schedule-{id}.lock"));
        let _ = std::fs::create_dir_all(dir());
        for _ in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(mut f) => {
                    let pid = std::process::id();
                    if let Some(start) = crate::platform::process_start_key(pid) {
                        let _ = write!(f, "{pid} {start}");
                    } else {
                        let _ = write!(f, "{pid}");
                    }
                    return Some(RunLock(p));
                }
                Err(_) => {
                    // 죽은 pid, 또는 pid 는 살아 있으나 시작 시각이 달라 재사용된 잠금은 바로 해제
                    let parsed = std::fs::read_to_string(&p).ok().and_then(|s| parse_run_lock(&s));
                    let dead = parsed.is_some_and(|(pid, _)| pid != 0 && pid != std::process::id() && !crate::platform::process_alive(pid));
                    let reused = parsed.is_some_and(|(pid, start)| {
                        if start.is_none() || pid == 0 {
                            return false;
                        }
                        match (start, crate::platform::process_start_key(pid)) {
                            (Some(stored), Some(live)) => stored != live,
                            _ => false,
                        }
                    });
                    let old = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs() > LOCK_STALE_SECS).unwrap_or(false);
                    if !dead && !reused && !old {
                        return None;
                    }
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        None
    }

    /// 이 예약이 지금 실행 중인가 (잠금만 보고 가져가지 않음)
    pub fn held(id: u32) -> bool {
        let p = dir().join(format!("schedule-{id}.lock"));
        let Some((pid, start)) = std::fs::read_to_string(&p).ok().and_then(|s| parse_run_lock(&s)) else {
            return p.exists();
        };
        if pid == 0 {
            return false;
        }
        if !crate::platform::process_alive(pid) {
            return false;
        }
        !matches!((start, crate::platform::process_start_key(pid)), (Some(stored), Some(live)) if stored != live)
    }
}
impl Drop for RunLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// [`run`] 을 패닉에서 지켜 돌린다. 예약 실행은 창이 없어서, 패닉이면 예전엔 실패 알림도 없이 말없이 끝났다 → 실패로 알린다
pub fn run_safely(s: &Schedule, now: i64, tmp: &crate::tempdir::TempRoot) -> RunResult {
    match crate::diag::catch_worker(|| run(s, now, tmp)) {
        Ok(r) => r,
        Err(_) => fail(tp!("작업이 예기치 않게 끝났어요")),
    }
}

/// 예약 하나 실행 (`--run-schedule <id>`, 「지금 실행」). `now` = 벽시계 초
pub fn run(s: &Schedule, now: i64, _tmp: &crate::tempdir::TempRoot) -> RunResult {
    #[cfg(test)]
    if s.name.contains("hz-test-panic") {
        panic!("시험: 예약 실행 중 패닉");
    }
    let due = last_due(s, now);
    let Some(_lock) = RunLock::take(s.id) else {
        return RunResult { status: Status::Failed, message: tp!("같은 예약이 이미 실행 중이라 이번은 건너뛰었어요"), output: None, skipped_locked: 0, pruned: vec![] };
    };
    let r = run_inner(s, now);
    let r = match r {
        Ok(mut r) => {
            // 늦게 시작했으면 (작업 스케줄러가 꺼져 있던 동안의 예약을 나중에 실행)
            if r.status == Status::Normal && due.is_some_and(|d| now - d > LATE_SECS) {
                r.status = Status::Late;
            }
            r
        }
        Err(m) => fail(m),
    };
    let mut st = load_state(s.id);
    st.handled_due = st.handled_due.max(due.unwrap_or(0));
    st.last_start = now;
    st.last = Some(r.status);
    st.reason = r.message.clone();
    st.output = r.output.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if r.status == Status::Failed {
        st.fail_due = due.unwrap_or(now);
        st.fail_start = now;
        st.fail_reason = r.message.clone();
        st.fail_unseen = true;
    }
    if !r.pruned.is_empty() {
        st.prune_told = true;
    }
    if r.output.is_some() {
        st.pwgen = if s.pw { s.pwgen } else { 0 };
    }
    save_state(s.id, &st);
    log(s, due, now, r.status, &r.message);
    r
}

/// 저장 위치의 남은 공간. 시험은 `HZ_FAKE_FREE`(전체 숫자, 또는 `경로조각=바이트;…`)로 바꿀 수 있다.
pub(crate) fn space_near(p: &Path) -> Option<u64> {
    if let Ok(map) = std::env::var("HZ_FAKE_FREE") {
        let ps = p.to_string_lossy();
        if !map.contains('=') {
            return map.parse().ok();
        }
        let mut fallback = None;
        for part in map.split(';') {
            if let Some((k, v)) = part.split_once('=') {
                if !k.is_empty() && ps.contains(k) {
                    return v.parse().ok();
                }
            } else if fallback.is_none() {
                fallback = part.parse().ok();
            }
        }
        return fallback;
    }
    crate::platform::free_space_near(p)
}

fn estimate_output_size(s: &Schedule, srcs: &[PathBuf]) -> u64 {
    let dests = destinations(s);
    let fallback = dests.first().cloned().unwrap_or_else(|| s.dest.clone());
    if let Some(m) = made_items(s.id, &fallback).into_iter().rev().find(|m| m.size > 0) {
        return m.size;
    }
    srcs.iter().map(|p| dir_size(p)).fold(0u64, u64::saturating_add)
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    let mut n = 0u64;
    for e in rd.flatten() {
        let path = e.path();
        let Ok(meta) = e.metadata() else { continue };
        if meta.is_dir() {
            n = n.saturating_add(dir_size(&path));
        } else {
            n = n.saturating_add(meta.len());
        }
    }
    n
}

fn dest_space_problem(d: &Path, need: u64) -> Option<String> {
    let want = crate::limits::reserve_near(d).saturating_add(need);
    let free = space_near(d)?;
    (free < want).then(|| tp!("저장 위치 {a0}에는 넣지 못했어요: {a1}", a0 = d.display(), a1 = "저장 위치에 공간이 부족해요"))
}

/// 입출력 오류가 드라이브가 빠진 것(또는 뿌리가 사라진 경로 없음)으로 보이는가
pub fn is_drive_gone_io(e: &std::io::Error, paths: &[PathBuf]) -> bool {
    let raw = e.raw_os_error();
    if cfg!(windows) && matches!(raw, Some(21) | Some(55) | Some(483) | Some(1117) | Some(1167)) {
        return true;
    }
    // 윈도우 2·3(파일·경로 없음)은 드라이브 뿌리까지 안 보일 때만
    if cfg!(windows) && matches!(raw, Some(2) | Some(3)) {
        return paths.iter().any(|p| crate::platform::volume_missing(p));
    }
    if !cfg!(windows) && matches!(raw, Some(5) | Some(6) | Some(19) | Some(116) | Some(121) | Some(123)) {
        return true;
    }
    paths.iter().any(|p| path_drive_missing(p))
}

fn path_drive_missing(p: &Path) -> bool {
    if crate::platform::volume_missing(p) {
        return true;
    }
    matches!(std::fs::metadata(p), Err(e) if is_drive_errno(e.raw_os_error()))
}

fn is_drive_errno(raw: Option<i32>) -> bool {
    (cfg!(windows) && matches!(raw, Some(21) | Some(55) | Some(483) | Some(1117) | Some(1167)))
        || (!cfg!(windows) && matches!(raw, Some(5) | Some(6) | Some(19) | Some(116) | Some(121) | Some(123)))
}

/// 원본·저장 위치 중 빠진 쪽을 한두 줄로. 어느 쪽인지 알 수 없으면 None
pub fn drive_gone_message(src: Option<&Path>, dest: Option<&Path>, src_gone: bool, dst_gone: bool) -> Option<String> {
    match (src_gone, dst_gone) {
        (true, true) => Some(tp!("원본과 저장 위치가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요")),
        (true, false) => {
            let tag = src.map(crate::platform::volume_label).unwrap_or_else(|| "USB".into());
            Some(tp!("원본({a0})이 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = tag))
        }
        (false, true) => {
            let tag = dest.map(crate::platform::volume_label).unwrap_or_else(|| "USB".into());
            Some(tp!("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = tag))
        }
        (false, false) => None,
    }
}

/// 실행 중(또는 실행 직전) 오류를 쉬운 말로. 드라이브가 빠졌으면 어느 쪽인지 말한다
pub fn fail_reason_with_paths(e: &crate::error::Error, srcs: &[PathBuf], dests: &[PathBuf]) -> String {
    let io = match e {
        crate::error::Error::Io(io) => Some(io),
        _ => None,
    };
    let src_gone = srcs.iter().any(|p| path_drive_missing(p));
    let dst_gone = dests.iter().any(|p| path_drive_missing(p));
    if let Some(m) = drive_gone_message(srcs.first().map(|p| p.as_path()), dests.first().map(|p| p.as_path()), src_gone, dst_gone) {
        return m;
    }
    if io.is_some_and(|e| is_drive_gone_io(e, dests) || is_drive_gone_io(e, srcs)) {
        if let Some(m) = drive_gone_message(srcs.first().map(|p| p.as_path()), dests.first().map(|p| p.as_path()), false, true) {
            return m;
        }
    }
    error_reason(e)
}

/// 「지금 다시 하기」를 눌러도 되는가 (같은 예약을 아주 짧게 두 번 누르면 안 됨)
pub fn retry_click_ok(last: Option<(u32, i64)>, id: u32, now_ms: i64) -> bool {
    const DEBOUNCE_MS: i64 = 1000;
    !matches!(last, Some((i, t)) if i == id && now_ms.saturating_sub(t) < DEBOUNCE_MS)
}

/// 한 번 다시 실행하기 전 확인: 잠금이 있으면 건너뛰고, 저장 위치가 아직 없으면 실행하지 않음
#[derive(Debug, PartialEq, Eq)]
pub enum RetryPlan {
    Run,
    Locked,
    DestGone(String),
}

pub fn plan_retry(id: u32, dests: &[PathBuf]) -> RetryPlan {
    if RunLock::held(id) {
        return RetryPlan::Locked;
    }
    if dests.is_empty() {
        return RetryPlan::DestGone(tp!("원본 폴더와 저장 위치를 골라 주세요"));
    }
    let mut gone = false;
    for d in dests {
        if path_drive_missing(d) || crate::savedest::check(d) == Err(crate::savedest::Problem::Missing) && crate::platform::volume_missing(d) {
            gone = true;
            continue;
        }
        if crate::savedest::check(d) == Ok(()) {
            return RetryPlan::Run;
        }
    }
    if gone || dests.iter().any(|d| path_drive_missing(d)) || dests.iter().any(|d| crate::platform::volume_missing(d)) {
        let m = drive_gone_message(None, dests.first().map(|p| p.as_path()), false, true).unwrap_or_else(|| tp!("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = crate::platform::volume_label(&dests[0])));
        return RetryPlan::DestGone(m);
    }
    if dests.iter().all(|d| crate::savedest::check(d).is_err()) {
        return RetryPlan::DestGone(dest_problem(&dests[0], crate::savedest::check(&dests[0]).err().unwrap_or(crate::savedest::Problem::Missing)));
    }
    RetryPlan::Run
}

fn dest_problem(d: &Path, e: crate::savedest::Problem) -> String {
    match e {
        crate::savedest::Problem::Missing if crate::platform::volume_missing(d) => {
            drive_gone_message(None, Some(d), false, true).expect("dst")
        }
        crate::savedest::Problem::Missing => tp!("저장 위치가 없어요 (만들지 않았어요): {a0}", a0 = d.display()),
        crate::savedest::Problem::NotWritable => tp!("저장 위치에 쓸 수 없어요 (권한이 없거나 읽기 전용): {a0}", a0 = d.display()),
        crate::savedest::Problem::Protected => tp!("윈도우 폴더나 C 드라이브 맨 위예요. 다른 폴더를 골라 주세요.").to_string(),
    }
}

#[cfg(test)]
thread_local! {
    static FAIL_MID_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 대상 옆 임시 파일에 다 쓴 뒤 이름을 바꿈 (최종 이름에 반쪽 파일이 남지 않음)
fn copy_unique(from: &Path, dir: &Path, name: &str, run: Option<&crate::tempdir::TempRun>) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| reason_of(&e))?;
    let (tmp, mut f) = crate::safemove::create_sibling_file(dir, run).map_err(|e| reason_of(&e))?;
    let r = (|| -> std::io::Result<()> {
        let mut src = std::fs::File::open(from)?;
        std::io::copy(&mut src, &mut f)?;
        #[cfg(test)]
        if FAIL_MID_COPY.with(|c| c.replace(false)) {
            let n = f.metadata()?.len();
            f.set_len(n / 2)?;
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
        }
        f.sync_all()
    })();
    drop(f);
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(reason_of(&e));
    }
    crate::safemove::place_unique(&tmp, dir, name, false, run).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        reason_of(&e)
    })
}

fn run_inner(s: &Schedule, now: i64) -> Result<RunResult, String> {
    use crate::savedest::check;
    let srcs = sources(s);
    if srcs.is_empty() {
        return Err(tp!("원본 폴더와 저장 위치를 골라 주세요"));
    }
    for src in &srcs {
        if !src.is_dir() {
            if crate::platform::volume_missing(src) {
                return Err(drive_gone_message(Some(src), None, true, false).expect("src"));
            }
            return Err(tp!("원본 폴더가 없어요: {a0}", a0 = src.display()));
        }
        let mut rd = src.read_dir().map_err(|e| reason_of(&e))?;
        if rd.next().is_none() {
            return Err(tp!("압축할 파일이 없어요: {a0}", a0 = src.display()));
        }
    }
    let dests = destinations(s);
    // 예약 파일을 손으로 고쳐도 원본 안에는 만들지 않는다 (다음 백업이 앞 백업을 계속 다시 담음)
    if dests.iter().any(|d| srcs.iter().any(|src| dest_inside(d, src))) {
        return Err(tp!("저장 위치는 원본 폴더 밖에 있어야 해요 (안에 두면 압축 파일이 계속 다시 담겨요)"));
    }
    let mut failed = Vec::new();
    let mut usable = Vec::new();
    let need = estimate_output_size(s, &srcs);
    for d in &dests {
        match check(d) {
            Ok(()) => {
                if let Some(why) = dest_space_problem(d, need) {
                    failed.push(why);
                } else {
                    usable.push(d.clone());
                }
            }
            Err(e) => failed.push(dest_problem(d, e)),
        }
    }
    if usable.is_empty() {
        return Err(failed.into_iter().next().unwrap_or_else(|| tp!("원본 폴더와 저장 위치를 골라 주세요")));
    }
    // 암호를 쓰는 예약인데 저장된 암호를 쓸 수 없으면 멈춤 (암호 없이 만들지 않음)
    let password = crate::schedpw::for_schedule(s).map_err(|e| e.reason())?;
    let st = crate::platform::local_secs_stamp(now);
    let name = format!("{} {:04}-{:02}-{:02} {:02}{:02}.{}", s.stem(), st.year, st.month, st.day, st.hour, st.minute, s.ext());
    let out = usable[0].join(&name);
    let mut opts = crate::compress::CompressOptions {
        format: if s.sevenz { crate::compress::Format::SevenZ } else { crate::compress::Format::Zip },
        verify: true,
        replace_existing: false,
        ai_index: s.use_index(),
        ai_index_access: if s.use_index() { s.index_access() } else { crate::compress::AiIndexAccess::Open },
        password,
        ..Default::default()
    };
    if s.use_note() {
        let fallback = dests.first().cloned().unwrap_or_else(|| s.dest.clone());
        let cands = note_candidates(s, &usable[0], &fallback);
        let (sched_name, folders, when_now, hide) = (s.name.clone(), crate::backupnote::folder_names(&srcs), format!("{:04}-{:02}-{:02} {:02}:{:02}", st.year, st.month, st.day, st.hour, st.minute), crate::backupnote::hide_list(&srcs));
        opts.trailer = Some(crate::compress::Trailer(std::sync::Arc::new(move |files, skipped| Some(crate::backupnote::build(&sched_name, &folders, &when_now, &cands, files, skipped, &hide)))));
    }
    let tmp = crate::tempdir::TempRoot::locate();
    let ctl = crate::model::Control::new();
    let mut rep = match crate::compress::compress(&srcs, &out, &opts, &ctl, &tmp) {
        Ok(r) => r,
        Err(e) => return Err(fail_reason_with_paths(&e, &srcs, &dests)),
    };
    let locked = rep.locked.len();
    match &rep.verify {
        Some(v) if v.passed() => {}
        other => {
            for p in std::iter::once(&rep.output).chain(rep.parts.iter()) {
                let _ = std::fs::remove_file(p);
            }
            let why = match other {
                Some(crate::verify::Verify::Failed(w)) => w.clone(),
                _ => "검사를 끝내지 못했어요".to_string(),
            };
            return Err(tp!("만든 압축 파일 검사에서 문제가 나와 지웠어요 (예전 파일은 그대로): {a0}", a0 = why));
        }
    }
    // 파일이 빠진 백업은 이름 끝에 ` (N개 빠짐)` 을 붙임 (개수만, 파일 이름은 넣지 않음). 못 붙여도 백업은 그대로 두고 알림
    let copy_run = tmp.new_run().map_err(|e| reason_of(&e))?;
    let mut mark_failed = false;
    if locked > 0 && rep.parts.len() <= 1 {
        let dir = rep.output.parent().map(Path::to_path_buf).unwrap_or_default();
        let cur = rep.output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match marked_name(&dir, &cur, s.ext(), locked) {
            Some(newn) => {
                let to = dir.join(&newn);
                if crate::safemove::move_noreplace(&rep.output, &to, Some(&copy_run)).is_ok() {
                    rep.output = to.clone();
                    if let Some(p0) = rep.parts.first_mut() {
                        *p0 = to;
                    }
                } else {
                    mark_failed = true;
                }
            }
            None => mark_failed = true,
        }
    }
    let real = rep.output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name.clone());
    let size = std::fs::metadata(&rep.output).map(|m| m.len()).unwrap_or(0);
    let fallback = dests.first().cloned().unwrap_or_else(|| s.dest.clone());
    let mut made = made_items(s.id, &fallback);
    made.push(MadeItem { name: real.clone(), size, dest: usable[0].clone() });
    let first_ok = std::iter::once(&rep.output).chain(rep.parts.iter()).all(|p| crate::safemove::sync_file(p).is_ok());
    let mut ok_dests = if first_ok { 1usize } else { 0 };
    let mut ok_paths: Vec<PathBuf> = if first_ok { vec![usable[0].clone()] } else { vec![] };
    // 같은 결과물을 나머지 저장 폴더에 복사한 뒤 검사
    for d in usable.iter().skip(1) {
        match copy_unique(&rep.output, d, &real, Some(&copy_run)) {
            Ok(placed) => {
                let _ = crate::safemove::sync_file(&placed);
                match crate::verify::verify_archive(&placed, opts.password.as_ref(), &ctl, &tmp) {
                    v if v.passed() => {
                        let sz = std::fs::metadata(&placed).map(|m| m.len()).unwrap_or(size);
                        let n = placed.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| real.clone());
                        made.push(MadeItem { name: n, size: sz, dest: d.clone() });
                        ok_dests += 1;
                        ok_paths.push(d.clone());
                    }
                    v => {
                        let _ = std::fs::remove_file(&placed);
                        let why = match v {
                            crate::verify::Verify::Failed(w) => w,
                            _ => "검사를 끝내지 못했어요".to_string(),
                        };
                        failed.push(tp!("저장 위치 {a0}에는 넣지 못했어요: {a1}", a0 = d.display(), a1 = why));
                    }
                }
            }
            Err(e) => failed.push(tp!("저장 위치 {a0}에는 넣지 못했어요: {a1}", a0 = d.display(), a1 = e)),
        }
    }
    save_made_items(s.id, &made);
    // 읽지 못해 건너뛴 파일이 있으면 그 파일이 든 예전 백업을 지우지 않는다
    let pruned = if ok_paths.is_empty() || locked > 0 { vec![] } else { prune_dests(s, &ok_paths) };
    let mut parts = vec![tp!("{a0} 만들고 검사까지 마쳤어요 (파일 {a1}개)", a0 = real, a1 = rep.files)];
    if locked > 0 {
        parts.push(tp!("열려 있거나 읽을 수 없는 파일 {a0}개는 건너뛰었어요", a0 = locked));
        // 이 PC의 예약 기록(schedule-log)과 상태 파일에는 개수와 결과만 남긴다. 파일 이름은 압축 파일 안 기록 파일과 「백업 기록 보기」 창에만 있다
        if s.use_note() {
            parts.push(tp!("파일 이름은 백업 안의 기록 파일에서 볼 수 있어요"));
        }
        if mark_failed {
            parts.push(tp!("파일 이름에 빠짐 표시를 붙이지 못했어요"));
        }
    }
    if !pruned.is_empty() {
        parts.push(tp!("오래된 것 {a0}개 정리", a0 = pruned.len()));
    }
    if s.pw {
        let before = load_state(s.id).pwgen;
        parts.push(if before != 0 && before != s.pwgen { tp!("이번 백업부터 새 암호로 잠갔어요. 예전 백업은 예전 암호로 열려요") } else { tp!("암호로 잠갔어요") });
    }
    parts.extend(failed.iter().cloned());
    let msg = crate::i18n::join_packed(&parts);
    let status = if ok_dests == 0 || !failed.is_empty() {
        Status::Failed
    } else if locked > 0 {
        Status::Check
    } else {
        Status::Normal
    };
    if ok_dests == 0 {
        return Err(msg);
    }
    Ok(RunResult { status, message: msg, output: Some(rep.output), skipped_locked: locked, pruned })
}

/// 이전 백업 후보: 이 예약이 이 저장 위치에 만든 ZIP·7Z 중 지금 있는 것 (새것부터)
fn note_candidates(s: &Schedule, dest: &Path, fallback: &Path) -> Vec<crate::backupnote::Candidate> {
    made_items(s.id, fallback)
        .into_iter()
        .rev()
        .filter(|m| m.dest == dest || (m.dest.as_os_str().is_empty() && dest == fallback))
        .filter(|m| (m.name.to_ascii_lowercase().ends_with(".zip") || m.name.to_ascii_lowercase().ends_with(".7z")) && dest.join(&m.name).is_file())
        .map(|m| crate::backupnote::Candidate { complete: !name_is_marked(s, &m.name), path: dest.join(&m.name), file_name: m.name })
        .collect()
}

fn error_reason(e: &crate::error::Error) -> String {
    match e {
        crate::error::Error::Io(io) => reason_of(io),
        other => other.to_string(),
    }
}

/// 아직 못 본 실패 기록 하나
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unseen {
    pub id: u32,
    pub name: String,
    pub due: i64,
    pub start: i64,
    pub reason: String,
}

/// 아직 못 본 실패 기록들 (예약 목록 순서). 지워진 예약의 기록은 빼고 봄
pub fn unseen_failures() -> Vec<Unseen> {
    load()
        .into_iter()
        .filter_map(|s| {
            let st = load_state(s.id);
            st.fail_unseen.then(|| Unseen { id: s.id, name: s.name.clone(), due: st.fail_due, start: st.fail_start, reason: st.fail_reason.clone() })
        })
        .collect()
}

/// 실패 기록을 「봤음」으로 (기록 자체와 예약 목록의 빨간 상태는 그대로)
pub fn mark_seen(id: u32) {
    let mut st = load_state(id);
    if st.fail_unseen {
        st.fail_unseen = false;
        save_state(id, &st);
    }
}

/// `--run-schedule <id>` (작업 스케줄러가 부름). 화면 없이 실행하고 끝. 실패면 윈도우 알림만 (앱 창은 열지 않음).
/// 목록에 없는 예약의 작업이면(예전에 남은 것) 그 작업을 지우고 끝 — 남는 것이 없게
pub fn run_cli(id: Option<&str>) -> i32 {
    let Some(id) = id.and_then(|v| v.parse::<u32>().ok()) else {
        println!("usage: --run-schedule <id>");
        return 2;
    };
    let list = load();
    let Some(s) = list.iter().find(|s| s.id == id) else {
        let _ = unregister(id);
        println!("schedule {id} not found: task removed");
        return 2;
    };
    if !s.enabled {
        println!("schedule {id} is off");
        return 0;
    }
    // 예약 실행: 배터리면 일꾼 절전(EcoQoS)을 유지한다
    crate::platform::mark_scheduled_job();
    // 알림·기록 글을 사용자 언어와 말투로
    let set = crate::settings::Settings::load();
    crate::tone::set_cute(set.cute_tone);
    crate::i18n::set_lang(&crate::settings::effective_lang(&set.lang));
    crate::clockfmt::apply(set.clock_pref);
    let tmp = crate::tempdir::TempRoot::locate();
    let first_prune = !load_state(s.id).prune_told;
    let r = run_safely(s, crate::platform::local_now_secs(), &tmp);
    println!("{}\t{}", r.status.key(), crate::i18n::unpack(&r.message));
    match run_notify(&r, set.sched_ok_notify, first_prune) {
        RunNotify::Failure => {
            notify_failure(s, &r.message);
            return 1;
        }
        RunNotify::Check => notify_titled(s, t!("예약 압축을 확인해 주세요"), &r.message),
        RunNotify::Success => notify_success(s, &r.message),
        RunNotify::FirstPrune => notify_first_prune(s, r.pruned.len()),
        RunNotify::None => {}
    }
    0
}

/// 실행 결과에 어떤 알림을 띄울지. 일부 저장 실패는 성공 알림이 꺼져 있어도 실패 알림.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunNotify {
    Failure,
    /// 백업은 만들었지만 빠진 파일이 있음: 성공 알림이 꺼져 있어도 알림
    Check,
    Success,
    FirstPrune,
    None,
}

pub fn run_notify(r: &RunResult, sched_ok_notify: bool, first_prune: bool) -> RunNotify {
    if r.status == Status::Failed {
        RunNotify::Failure
    } else if r.status == Status::Check {
        RunNotify::Check
    } else if sched_ok_notify {
        RunNotify::Success
    } else if first_prune && !r.pruned.is_empty() {
        RunNotify::FirstPrune
    } else {
        RunNotify::None
    }
}

/// 창 알림 (작업이 끝났을 때). 누르더라도 새 창을 열지 않음. UI 스레드를 막지 않음.
pub fn show_toast_later(title: String, body: String) {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("hz-toast".into())
            .spawn(move || {
                let _ = toast::show(&title, &body, false);
            });
    }
    #[cfg(not(windows))]
    drop((title, body));
}

pub fn notify_first_prune(s: &Schedule, _n: usize) {
    let msg = t!("남길 개수에 따라 오래된 백업을 지웠어요");
    notify_success(s, msg);
}

pub fn notify_success(s: &Schedule, message: &str) {
    notify_titled(s, t!("예약 압축이 끝났어요"), message);
}

fn notify_titled(s: &Schedule, title: &str, message: &str) {
    if std::env::var_os("HZ_NO_NOTIFY").is_some() {
        return;
    }
    let title = title.to_string();
    let mut body = format!("{} · {}", s.name, crate::i18n::unpack(message));
    if body.chars().count() > 200 {
        body = body.chars().take(200).collect();
        body.push('…');
    }
    #[cfg(windows)]
    {
        let what = match toast::show(&title, &body, true) {
            Ok(w) => w,
            Err(step) => format!("failed: {step}"),
        };
        let p = dir().join("schedule-log.txt");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = std::io::Write::write_all(&mut f, format!("notify-ok	#{}	{what}\n", s.id).as_bytes());
        }
    }
    #[cfg(not(windows))]
    drop((title, body));
}

/// 알림 글 (제목, 본문). 본문은 윈도우 알림 한도(255자) 안으로 자름
pub fn failure_toast_text(s: &Schedule, reason: &str) -> (String, String) {
    let title = crate::tone::say(&crate::tone::Moment::ScheduleFailed(s.name.clone()));
    let reason = crate::i18n::unpack(reason);
    let mut body: String = reason.chars().take(200).collect();
    if body.chars().count() < reason.chars().count() {
        body.push('…');
    }
    (title, body)
}

/// 실패 알림: 윈도우 알림(풍선)만 띄우고, 창을 열거나 포커스를 빼앗지 않음.
/// 이 실행이 약 10초 뒤 알림 아이콘을 지우고 끝나므로 남는 프로세스·등록은 없음.
/// 알림을 누르면 햄순이zip 을 평소처럼 열어 첫 화면에서 실패 기록을 보여 줌. 시험에서는 HZ_NO_NOTIFY 로 끔
pub fn notify_failure(s: &Schedule, reason: &str) {
    if std::env::var_os("HZ_NO_NOTIFY").is_some() {
        return;
    }
    let (title, body) = failure_toast_text(s, reason);
    #[cfg(windows)]
    {
        // 알림 결과는 이 PC 의 기록에만 (창은 열지 않음 — 못 봤어도 다음에 켤 때 첫 화면에서 보임)
        let what = match toast::show(&title, &body, true) {
            Ok(w) => w,
            Err(step) => format!("failed: {step}"),
        };
        let p = dir().join("schedule-log.txt");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = std::io::Write::write_all(&mut f, format!("notify\t#{}\t{what}\n", s.id).as_bytes());
        }
    }
    #[cfg(not(windows))]
    drop((title, body));
}

#[cfg(windows)]
mod toast {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_LARGE_ICON, NIIF_USER, NIM_ADD, NIM_DELETE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, LoadIconW, PeekMessageW, RegisterClassW, TranslateMessage, IDI_INFORMATION, MSG, PM_REMOVE, WM_APP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP};

    const CB: u32 = WM_APP + 7;
    static DONE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0); // 1 = 사라짐, 2 = 누름

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn fill(dst: &mut [u16], s: &str) {
        let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
        dst[..w.len()].copy_from_slice(&w);
        dst[w.len()] = 0;
    }

    unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if m == CB {
            let ev = (l as u32) & 0xFFFF;
            if ev == NIN_BALLOONUSERCLICK {
                DONE.store(2, std::sync::atomic::Ordering::SeqCst);
            } else if ev == NIN_BALLOONTIMEOUT {
                DONE.store(1, std::sync::atomic::Ordering::SeqCst);
            }
            return 0;
        }
        unsafe { DefWindowProcW(h, m, w, l) }
    }

    pub fn show(title: &str, body: &str, open_on_click: bool) -> Result<String, &'static str> {
        unsafe {
            let inst = GetModuleHandleW(std::ptr::null());
            let cls = wide("HamsooniZipScheduleNotice");
            let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: inst, lpszClassName: cls.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&wc);
            // 보이지 않는 창 (ShowWindow 를 부르지 않으므로 화면에 안 나오고 포커스도 가져가지 않음)
            let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, cls.as_ptr(), cls.as_ptr(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
            if hwnd.is_null() {
                return Err("window");
            }
            let mut icon = LoadIconW(inst, 1 as _);
            if icon.is_null() {
                icon = LoadIconW(std::ptr::null_mut(), IDI_INFORMATION);
            }
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_ICON | NIF_TIP | NIF_INFO | NIF_MESSAGE;
            nid.uCallbackMessage = CB;
            nid.hIcon = icon;
            nid.hBalloonIcon = icon;
            nid.dwInfoFlags = if icon.is_null() { NIIF_INFO } else { NIIF_USER | NIIF_LARGE_ICON };
            fill(&mut nid.szTip, "햄순이zip");
            fill(&mut nid.szInfoTitle, title);
            fill(&mut nid.szInfo, body);
            if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
                DestroyWindow(hwnd);
                return Err("Shell_NotifyIconW");
            }
            // 알림이 보이는 동안만 기다림 (최대 12초). 누르면 앱을 평소처럼 엶
            let t0 = std::time::Instant::now();
            let mut msg: MSG = std::mem::zeroed();
            while t0.elapsed() < std::time::Duration::from_secs(12) && DONE.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Shell_NotifyIconW(NIM_DELETE, &nid);
            DestroyWindow(hwnd);
            let done = DONE.load(std::sync::atomic::Ordering::SeqCst);
            let how = format!("shown {}ms, {}", t0.elapsed().as_millis(), match done { 2 => "clicked", 1 => "closed", _ => "time limit" });
            if done == 2 && open_on_click {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).spawn();
                }
            }
            Ok(how)
        }
    }
}

/// `--remove-all-schedules`
pub fn remove_all_cli() -> i32 {
    let (n, bad) = remove_all();
    println!("removed tasks: {n}");
    for b in &bad {
        println!("NOT removed: {b}");
    }
    let left = registered_tasks();
    println!("left: {}", left.len());
    if bad.is_empty() && left.is_empty() { 0 } else { 1 }
}

// ---------------------------------------------------------------- 작업 스케줄러

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// 작업 스케줄러에 넣을 작업 XML (사용자 작업, 로그온한 동안만, 암호 저장 없음)
pub fn task_xml(s: &Schedule, exe: &Path, start_date: (u16, u8, u8)) -> String {
    let (y, mo, d) = start_date;
    let daily_at = |h: u8, m: u8| {
        let start = format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:00");
        format!("<CalendarTrigger><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger>")
    };
    let trigger = match &s.repeat {
        Repeat::Daily => daily_at(s.hour, s.minute),
        Repeat::Hourly(n) => {
            let start = format!("{y:04}-{mo:02}-{d:02}T{:02}:{:02}:00", s.hour, s.minute);
            format!(
                "<CalendarTrigger><Repetition><Interval>PT{}H</Interval><Duration>P1D</Duration><StopAtDurationEnd>false</StopAtDurationEnd></Repetition><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger>",
                (*n).clamp(1, 12)
            )
        }
        Repeat::Weekly(m) => {
            let start = format!("{y:04}-{mo:02}-{d:02}T{:02}:{:02}:00", s.hour, s.minute);
            let names = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
            let days: String = (0..7).filter(|i| m & (1 << i) != 0).map(|i| format!("<{0} />", names[i as usize])).collect();
            format!("<CalendarTrigger><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled><ScheduleByWeek><WeeksInterval>1</WeeksInterval><DaysOfWeek>{days}</DaysOfWeek></ScheduleByWeek></CalendarTrigger>")
        }
        Repeat::Times(_) => clock_times(s).into_iter().map(|(h, m)| daily_at(h, m)).collect(),
    };
    let b = |v: bool| if v { "true" } else { "false" };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Author>HamsooniZip</Author><Description>{desc}</Description></RegistrationInfo>
  <Triggers>{trigger}</Triggers>
  <Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>{nobat}</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>{nobat}</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>{en}</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>{wake}</WakeToRun>
    <ExecutionTimeLimit>PT6H</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>--run-schedule {id}</Arguments></Exec></Actions>
</Task>
"#,
        desc = xml_escape(&t!("햄순이zip 예약 압축: {a0}", a0 = s.name)),
        nobat = b(!s.on_battery),
        en = b(s.enabled),
        wake = b(s.wake),
        exe = xml_escape(&exe.display().to_string()),
        id = s.id
    )
}

#[cfg(windows)]
fn schtasks(args: &[&std::ffi::OsStr]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let o = std::process::Command::new("schtasks.exe").args(args).creation_flags(0x0800_0000).output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(crate::platform::decode_cmd_output(&o.stdout))
    } else {
        Err(crate::platform::decode_cmd_output(&o.stderr).trim().to_string())
    }
}

/// 예약을 만들 수 있는가. 포터블판은 「전체 설치하기」로 설치한 복사본이 있을 때만 (작업이 가리킬 exe 가 늘 같은 자리에 있어야 해서)
/// 스토어판은 앱 실행 별칭이 있으니 언제나
pub fn available() -> bool {
    crate::desktop::schedule_ready()
}

/// 작업 스케줄러에 등록(있으면 바꿈)
pub fn register(_s: &Schedule) -> Result<(), String> {
    #[cfg(windows)]
    {
        let exe = crate::desktop::schedule_exe()?;
        let (y, m, d) = crate::compress::today();
        let xml = task_xml(_s, &exe, (y, m, d));
        // schtasks /XML 은 UTF-16 파일을 기대함
        let p = dir().join(format!("schedule-{}.xml", _s.id));
        let mut bytes = vec![0xFF, 0xFE];
        for u in xml.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
        let real_p = crate::platform::external_path(&p);
        let r = schtasks(&["/Create".as_ref(), "/TN".as_ref(), _s.task_name().as_ref(), "/XML".as_ref(), real_p.as_os_str(), "/F".as_ref()]);
        let _ = std::fs::remove_file(&p);
        r.map(|_| ())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// 작업 스케줄러에서 지움 (없으면 그대로 성공)
/// 작업 설명(XML)의 실행 파일이 이 앱의 실행 파일인가. 읽을 수 없으면 false.
pub fn command_is_installed(xml: &str) -> bool {
    match xml_inner(xml, "command") {
        Some(c) => crate::desktop::is_scheduled_exe(c.trim()),
        None => false,
    }
}

/// 작업 스케줄러와 우리 예약 목록이 어긋난 이유
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskIssueKind {
    /// 켜 둔 예약인데 작업이 없음 (업데이트·수동 삭제로 지워진 경우)
    Missing,
    /// 작업은 있는데 꺼져 있음
    Disabled,
    /// 설치된 복사본이 아닌 곳을 가리킴
    WrongExe,
    /// 실행 인자가 우리 예약이 아님
    BadCommand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskIssue {
    pub id: u32,
    pub kind: TaskIssueKind,
}

/// 작업 스케줄러 조회 결과. `query_failed` 이면 서비스가 꺼졌거나 막혀 목록을 못 읽음
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskHealth {
    pub issues: Vec<TaskIssue>,
    pub query_failed: bool,
}

impl TaskHealth {
    pub fn ids(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.issues.iter().map(|i| i.id).collect();
        v.sort();
        v.dedup();
        v
    }
}

fn xml_plain(xml: &str) -> String {
    xml.replace('\0', "")
}

fn xml_inner(xml: &str, tag: &str) -> Option<String> {
    let x = xml_plain(xml);
    let lower = x.to_lowercase();
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = lower.find(&open)? + open.len();
    let end = lower[start..].find(&close)? + start;
    if end < start || end > x.len() {
        return None;
    }
    Some(x[start..end].to_string())
}

/// 작업 XML 의 Settings/Enabled. 못 읽으면 None (알리지 않음)
pub fn task_settings_enabled(xml: &str) -> Option<bool> {
    let settings = xml_inner(xml, "settings")?;
    match xml_inner(&settings, "enabled")?.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// 작업 XML 한 건. 읽을 수 없으면 None (괜한 알림 방지)
pub fn inspect_task_xml(xml: &str, id: u32) -> Option<TaskIssueKind> {
    if let Some(false) = task_settings_enabled(xml) {
        return Some(TaskIssueKind::Disabled);
    }
    match xml_inner(xml, "command") {
        Some(c) => {
            if !crate::desktop::is_scheduled_exe(c.trim()) {
                return Some(TaskIssueKind::WrongExe);
            }
        }
        None => {
            if xml_inner(xml, "exec").is_some() || xml_inner(xml, "actions").is_some() {
                return Some(TaskIssueKind::WrongExe);
            }
            return None;
        }
    }
    match xml_inner(xml, "arguments") {
        Some(args) => {
            let want = format!("--run-schedule {id}");
            let compact: String = args.split_whitespace().collect::<Vec<_>>().join(" ");
            if compact != want {
                return Some(TaskIssueKind::BadCommand);
            }
        }
        None => return Some(TaskIssueKind::BadCommand),
    }
    None
}

/// 조회 결과만으로 문제 목록을 만듦 (`registered = None` 이면 조회 실패). 시험용.
pub fn task_issues_from(list: &[Schedule], registered: Option<&[String]>, xmls: &std::collections::HashMap<u32, String>) -> TaskHealth {
    let Some(names) = registered else {
        return TaskHealth { issues: Vec::new(), query_failed: true };
    };
    let mut issues = Vec::new();
    for s in list.iter().filter(|s| s.enabled) {
        let name = s.task_name();
        let found = names.iter().any(|n| n.eq_ignore_ascii_case(&name));
        if !found {
            issues.push(TaskIssue { id: s.id, kind: TaskIssueKind::Missing });
            continue;
        }
        if let Some(xml) = xmls.get(&s.id) {
            if let Some(kind) = inspect_task_xml(xml, s.id) {
                issues.push(TaskIssue { id: s.id, kind });
            }
        }
    }
    TaskHealth { issues, query_failed: false }
}

/// 켜 둔 예약과 작업 스케줄러가 맞는지 (윈도우에서만 `schtasks` 로 읽음)
pub fn task_health(_list: &[Schedule]) -> TaskHealth {
    #[cfg(windows)]
    {
        let Ok(names) = query_task_names() else {
            return TaskHealth { issues: Vec::new(), query_failed: true };
        };
        let mut xmls = std::collections::HashMap::new();
        for s in _list.iter().filter(|s| s.enabled) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&s.task_name())) {
                continue;
            }
            if let Ok(x) = schtasks(&["/Query".as_ref(), "/TN".as_ref(), s.task_name().as_ref(), "/XML".as_ref()]) {
                xmls.insert(s.id, x);
            }
        }
        task_issues_from(_list, Some(&names), &xmls)
    }
    #[cfg(not(windows))]
    {
        TaskHealth::default()
    }
}

/// 켜 둔 예약 중 작업 스케줄러와 맞지 않는 것 (없는 작업·꺼진 작업·다른 실행 파일·인자)
pub fn stale_tasks(_list: &[Schedule]) -> Vec<u32> {
    task_health(_list).ids()
}

pub fn unregister(_id: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        let name = format!("{TASK_PREFIX}{_id}");
        if !task_exists(&name) {
            return Ok(());
        }
        schtasks(&["/Delete".as_ref(), "/TN".as_ref(), name.as_ref(), "/F".as_ref()]).map(|_| ())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

#[cfg(windows)]
fn task_exists(name: &str) -> bool {
    schtasks(&["/Query".as_ref(), "/TN".as_ref(), name.as_ref()]).is_ok()
}

#[cfg(windows)]
fn query_task_names() -> Result<Vec<String>, String> {
    let out = schtasks(&["/Query".as_ref(), "/FO".as_ref(), "CSV".as_ref(), "/NH".as_ref()])?;
    let mut v: Vec<String> = out
        .lines()
        .filter_map(|l| l.split(',').next())
        .map(|n| n.trim_matches('"').trim_start_matches('\\').to_string())
        .filter(|n| n.starts_with(TASK_PREFIX))
        .collect();
    v.sort();
    v.dedup();
    Ok(v)
}

/// 작업 스케줄러에 남아 있는 햄순이 예약 작업 이름들
pub fn registered_tasks() -> Vec<String> {
    #[cfg(windows)]
    {
        query_task_names().unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        vec![]
    }
}

/// 모든 예약 지우기: 작업 스케줄러 작업(목록에 없는 것까지) + 예약 목록·상태·만든 파일 목록. 만든 압축 파일과 기록(log)은 남김.
/// 돌려줌: 지운 작업 수, 지우지 못한 작업 이름
pub fn remove_all() -> (usize, Vec<String>) {
    let mut n = 0;
    let mut bad = vec![];
    let list = load();
    let mut names: Vec<String> = list.iter().map(Schedule::task_name).collect();
    names.extend(registered_tasks());
    names.sort();
    names.dedup();
    for name in names {
        let id: u32 = name.trim_start_matches(TASK_PREFIX).parse().unwrap_or(0);
        match unregister(id) {
            Ok(()) => n += 1,
            Err(_) => bad.push(name),
        }
    }
    for s in &list {
        forget_files(s.id);
    }
    let _ = save(&[]);
    (n, bad)
}

/// 예약 하나의 상태·목록 파일 지움 (압축 파일은 그대로)
pub fn forget_files(id: u32) {
    for p in [state_path(id), made_path(id), dir().join(format!("schedule-{id}.lock"))] {
        let _ = std::fs::remove_file(p);
    }
    crate::schedpw::forget(id);
}

#[cfg(test)]
#[path = "schedpw_tests.rs"]
mod pw_tests;

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn at(y: u16, mo: u8, d: u8, h: u8, mi: u8) -> i64 {
        // 은 목요일
        let days = {
            let (y, m) = if mo <= 2 { (y as i64 - 1, mo as i64 + 9) } else { (y as i64, mo as i64 - 3) };
            let era = y.div_euclid(400);
            let yoe = y - era * 400;
            let doy = (153 * m + 2) / 5 + d as i64 - 1;
            let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
            era * 146097 + doe - 719468
        };
        days * 86400 + h as i64 * 3600 + mi as i64 * 60
    }

    fn sch(r: Repeat, h: u8, m: u8) -> Schedule {
        let mut s = Schedule::new(1, PathBuf::from("/x/사진"), PathBuf::from("/y"), 0);
        s.repeat = r;
        (s.hour, s.minute) = (h, m);
        s
    }

    #[test]
    fn due_times_daily_weekly_hourly() {
        assert_eq!(weekday(at(2026, 11, 19, 12, 0)), 3, "목요일");
        let d = sch(Repeat::Daily, 21, 0);
        assert_eq!(last_due(&d, at(2026, 11, 19, 22, 0)), Some(at(2026, 11, 19, 21, 0)));
        assert_eq!(last_due(&d, at(2026, 11, 19, 20, 59)), Some(at(2026, 11, 18, 21, 0)));
        assert_eq!(next_due(&d, at(2026, 11, 19, 21, 0)), Some(at(2026, 11, 20, 21, 0)));
        // 월·금 09:30
        let w = sch(Repeat::Weekly(0b1 | 0b1_0000), 9, 30);
        assert_eq!(last_due(&w, at(2026, 11, 19, 12, 0)), Some(at(2026, 11, 16, 9, 30)), "목요일 낮 → 월요일");
        assert_eq!(next_due(&w, at(2026, 11, 19, 12, 0)), Some(at(2026, 11, 20, 9, 30)), "다음은 금요일");
        // 08:00 부터 3시간마다 (작업 스케줄러: 시작부터 하루 동안 반복 → 8,11,14,17,20,23,2,5)
        let h = sch(Repeat::Hourly(3), 8, 0);
        assert_eq!(last_due(&h, at(2026, 11, 19, 15, 10)), Some(at(2026, 11, 19, 14, 0)));
        assert_eq!(last_due(&h, at(2026, 11, 19, 7, 0)), Some(at(2026, 11, 19, 5, 0)), "아침 7시 → 새벽 5시 것");
        assert_eq!(next_due(&h, at(2026, 11, 19, 23, 30)), Some(at(2026, 11, 20, 2, 0)));
        let h5 = sch(Repeat::Hourly(5), 8, 0); // 8,13,18,23,4 → 다음 날 8시
        assert_eq!(next_due(&h5, at(2026, 11, 20, 4, 30)), Some(at(2026, 11, 20, 8, 0)));
    }

    #[test]
    fn text_round_trip_and_bad_lines() {
        let mut a = sch(Repeat::Weekly(0b100_0001), 6, 5);
        a.name = "사진 | 백업".into();
        a.keep = 3;
        a.on_battery = false;
        a.wake = true;
        a.sevenz = true;
        let mut b = sch(Repeat::Hourly(12), 0, 0);
        b.id = 2;
        let t = to_text(&[a.clone(), b.clone()]);
        assert!(!t.to_lowercase().contains("password"));
        assert_eq!(parse(&t), vec![a, b]);
        // 깨진 줄·같은 id·빈 경로는 버림, 11개째부터 버림
        let mut many = String::new();
        for i in 1..=12 {
            many.push_str(&format!("[schedule]\nid={i}\nsrc=/a\ndest=/b\nrepeat=hourly:99\ntime=25:00\nkeep=500\n"));
        }
        many.push_str("[schedule]\nid=1\nsrc=/a\ndest=/b\n[schedule]\nid=20\nsrc=\ndest=/b\n");
        let p = parse(&many);
        assert_eq!(parse(&format!("\u{feff}{}", to_text(&[sch(Repeat::Daily, 1, 2)]))).len(), 1, "BOM");
        assert_eq!(p.len(), MAX);
        assert_eq!((p[0].repeat.clone(), p[0].hour, p[0].keep), (Repeat::Daily, 12, 500));
        assert!(!p[0].index, "칸 없는 옛 줄은 목차 넣기 꺼짐");
    }

    #[test]
    fn old_schedule_text_without_index_stays_off() {
        // 옛 예약 파일에는 index 칸이 없음 → 꺼진 채로 읽음. 저장 형식은 serde 가 아니라 schedules.txt.
        let t = "[schedule]\nid=1\nname=시험\nprefix=\nsrc=/a\ndest=/b\nformat=zip\nrepeat=daily\ntime=12:00\nkeep=7\non_battery=1\nwake=0\nenabled=1\ncreated=0\n";
        let p = parse(t);
        assert_eq!(p.len(), 1);
        assert!(!p[0].index, "옛 파일은 목차 넣기 꺼짐");
        assert!(!p[0].sevenz);
        assert!(!p[0].use_index());

        let mut on = sch(Repeat::Daily, 12, 0);
        on.index = true;
        let out = to_text(&[on.clone()]);
        assert!(out.contains("index=1"), "{out}");
        assert_eq!(parse(&out), vec![on.clone()]);
        assert!(on.use_index());

        // 7Z 와 함께 저장된 켜짐 값은 실행 때 쓰지 않음
        let mut z = on.clone();
        z.sevenz = true;
        assert!(!z.use_index());
        let out7 = to_text(&[z.clone()]);
        assert!(out7.contains("format=7z") && out7.contains("index=1"), "{out7}");
        let back = parse(&out7);
        assert_eq!(back.len(), 1);
        assert!(back[0].sevenz && back[0].index);
        assert!(!back[0].use_index());
    }

    #[test]
    fn task_xml_settings() {
        let mut s = sch(Repeat::Hourly(3), 8, 0);
        s.on_battery = true;
        let x = task_xml(&s, Path::new(r"C:\Users\a & b\hamsooni-zip.exe"), (2026, 11, 19));
        assert!(x.contains("<DisallowStartIfOnBatteries>false<") && x.contains("<StopIfGoingOnBatteries>false<"));
        assert!(x.contains("<StartWhenAvailable>true<") && x.contains("<WakeToRun>false<"));
        assert!(x.contains("<Interval>PT3H<") && x.contains("2026-11-19T08:00:00"));
        assert!(x.contains("a &amp; b") && x.contains("--run-schedule 1"));
        assert!(x.contains("InteractiveToken") && !x.contains("<Password"));
        s.on_battery = false;
        s.wake = true;
        s.repeat = Repeat::Weekly(0b100_0000);
        let x = task_xml(&s, Path::new("h.exe"), (2026, 11, 19));
        assert!(x.contains("<DisallowStartIfOnBatteries>true<") && x.contains("<WakeToRun>true<") && x.contains("<Sunday />"));
    }

    #[test]
    fn name_pattern_only_own_files() {
        let s = sch(Repeat::Daily, 21, 0);
        assert!(name_matches(&s, "사진 2026-11-19 2100.zip"));
        assert!(name_matches(&s, "사진 2026-11-19 2100 (2).zip"));
        assert!(!name_matches(&s, "사진 2026-11-19 2100.7z"));
        assert!(!name_matches(&s, "사진 중요.zip"));
        assert!(!name_matches(&s, "사진 2026-11-19 2100 (x).zip"));
        assert!(!name_matches(&s, "다른 2026-11-19 2100.zip"));
    }

    #[test]
    fn prefix_shapes_name_and_is_checked() {
        let mut s = sch(Repeat::Daily, 21, 0);
        assert_eq!(s.stem(), "사진");
        s.prefix = "회사문서".into();
        assert_eq!(s.stem(), "회사문서");
        assert!(name_matches(&s, "회사문서 2026-11-19 2100.zip"));
        assert!(name_matches(&s, "회사문서 2026-11-19 2100 (2).zip"));
        assert!(!name_matches(&s, "사진 2026-11-19 2100.zip"));
        assert!(prefix_error("a/b").is_some());
        assert!(prefix_error("foo:bar").is_some());
        assert!(prefix_error("CON").is_some());
        assert!(prefix_error("nul.txt").is_some());
        assert!(prefix_error("ok name").is_none());
        assert!(prefix_error("").is_none());
        assert!(prefix_error("끝.").is_some());
        let long = "가".repeat(250);
        let (p, trimmed) = prepared_prefix(&long).unwrap();
        assert!(trimmed && p.chars().count() == PREFIX_MAX_CHARS);
        let t = to_text(&[s.clone()]);
        assert!(t.contains("prefix=회사문서"));
        assert_eq!(parse(&t)[0].prefix, "회사문서");
        assert!(validate(&s).is_ok());
        s.prefix = "CON".into();
        assert!(validate(&s).is_err());
        // 실행 시에는 못 쓰는 글자를 _ 로 바꿈
        s.prefix = "a/b".into();
        assert_eq!(s.stem(), "a_b");
    }

    #[test]
    fn when_text_and_stamp_display_follow_clock_style() {
        crate::clockfmt::set_style(crate::clockfmt::ClockStyle::Hours24);
        let mut s = sch(Repeat::Daily, 0, 0);
        assert!(s.when_text().contains("00:00"), "{}", s.when_text());
        s.hour = 12;
        assert!(s.when_text().contains("12:00"), "{}", s.when_text());
        crate::clockfmt::set_style(crate::clockfmt::ClockStyle::Hours12);
        let mid = sch(Repeat::Daily, 0, 0);
        let noon = sch(Repeat::Daily, 12, 0);
        assert!(mid.when_text().contains("12:00"), "{}", mid.when_text());
        assert!(noon.when_text().contains("12:00"), "{}", noon.when_text());
        assert_ne!(mid.when_text(), noon.when_text());
        // 여러 시각
        let many = sch(Repeat::Times(vec![(0, 0), (12, 0)]), 0, 0);
        let t = many.when_text();
        assert!(t.contains("12:00"), "{t}");
        crate::clockfmt::set_style(crate::clockfmt::ClockStyle::Hours24);
        assert!(many.when_text().contains("00:00") && many.when_text().contains("12:00"), "{}", many.when_text());
        // 화면용 스탬프만 바꾸고, 기록용 24시간은 그대로
        let now = crate::platform::local_now_secs();
        crate::clockfmt::set_style(crate::clockfmt::ClockStyle::Hours24);
        let rec = stamp_text(now);
        crate::clockfmt::set_style(crate::clockfmt::ClockStyle::Hours12);
        let shown = stamp_display(now);
        assert_ne!(rec, shown);
        assert_eq!(stamp_text(now), rec, "기록 형식은 24시간으로 유지");
        crate::clockfmt::set_style(crate::clockfmt::ClockStyle::Hours24);
    }

    #[test]
    fn stem_uses_last_folder_name_with_native_separators() {
        let mut s = sch(Repeat::Daily, 12, 0);
        s.prefix.clear();
        s.src = PathBuf::from("root").join("Users").join("Pictures").join("가족 사진 2026");
        assert_eq!(s.stem(), "가족 사진 2026");
        s.src = PathBuf::from("root").join("아주 긴 이름의 가족 사진 폴더 2026");
        assert_eq!(s.stem(), "아주 긴 이름의 가족 사진 폴더 2026");
    }

    /// 윈도우에서 `C:\\Users\\...\\가족 사진 2026` 의 stem 은 마지막 폴더 이름이다.
    /// (리눅스에서는 `\\` 가 구분자가 아니어서 이 검사는 윈도우 대상에서만 한다.)
    #[cfg(windows)]
    #[test]
    fn stem_uses_last_folder_name_on_windows_paths() {
        let mut s = sch(Repeat::Daily, 12, 0);
        s.prefix.clear();
        s.src = PathBuf::from(r"C:\Users\USER\Pictures\가족 사진 2026");
        assert_eq!(s.stem(), "가족 사진 2026");
        s.src = PathBuf::from(r"C:\Users\USER\Pictures\아주 긴 이름의 가족 사진 폴더 2026");
        assert_eq!(s.stem(), "아주 긴 이름의 가족 사진 폴더 2026");
        s.src = PathBuf::from(r"D:\회사 공유 폴더 (보안 지정 보관함)");
        assert_eq!(s.stem(), "회사 공유 폴더 (보안 지정 보관함)");
    }

    #[test]
    fn prune_skips_files_from_previous_prefix() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("prefix");
        let dest = b.join("보관");
        std::fs::create_dir_all(&dest).unwrap();
        let src = b.join("사진");
        std::fs::create_dir_all(&src).unwrap();
        let old = dest.join("사진 2026-11-01 2100.zip");
        let new1 = dest.join("회사문서 2026-11-10 2100.zip");
        let new2 = dest.join("회사문서 2026-11-11 2100.zip");
        for p in [&old, &new1, &new2] {
            std::fs::write(p, "x").unwrap();
        }
        std::fs::write(b.join("cfg").join("schedule-1.made"), "사진 2026-11-01 2100.zip\t1\n회사문서 2026-11-10 2100.zip\t1\n회사문서 2026-11-11 2100.zip\t1\n").unwrap();
        let mut s = Schedule::new(1, src, dest, 0);
        s.prefix = "회사문서".into();
        s.keep = 1;
        let gone = prune(&s);
        assert!(gone.iter().any(|n| n.contains("회사문서 2026-11-10")), "{gone:?}");
        assert!(old.is_file(), "예전 앞부분 파일은 남김");
        assert!(!new1.is_file());
        assert!(new2.is_file());
    }

    pub(super) fn setup(tag: &str) -> PathBuf {
        let b = std::env::temp_dir().join(format!("hz-sched-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("cfg")).unwrap();
        TEST_DIR.with(|d| *d.borrow_mut() = Some(b.join("cfg")));
        crate::i18n::set_lang("ko");
        b
    }

    #[test]
    fn stored_fail_reason_is_translated_when_the_language_changes() {
        let _lang = crate::i18n::lang_lock();
        let b = setup("reason-i18n");
        crate::i18n::set_lang("ko");
        let dest = b.join("gone-dest");
        std::fs::create_dir(&dest).unwrap();
        let src = b.join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("a.txt"), b"a").unwrap();
        let mut s = Schedule::new(1, src, dest.clone(), at(2026, 11, 19, 21, 0));
        s.name = "사진 백업".into();
        std::fs::remove_dir_all(&dest).unwrap();
        let tmp = crate::tempdir::TempRoot::locate();
        let r = run(&s, at(2026, 11, 19, 21, 0), &tmp);
        assert_eq!(r.status, Status::Failed, "{}", crate::i18n::unpack(&r.message));
        let stored = load_state(1).fail_reason;
        assert_eq!(stored, r.message);
        crate::i18n::set_lang("ko");
        let ko = crate::i18n::unpack(&stored);
        crate::i18n::set_lang("de");
        let de = crate::i18n::unpack(&stored);
        assert_ne!(de, ko, "언어가 바뀌면 이유 글도 바뀌어야 함 ko={ko} de={de} stored={stored:?}");
        assert!(!de.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)), "독일어 화면에 한글 이유가 남음: stored={stored:?} shown={de}");
        crate::i18n::set_lang("ko");
    }

    /// 실행: 만들기·검사·이름 (2)·최근 N 개만(이 예약이 만든 것만)·폴더 없으면 만들지 않고 실패·동시 실행 막기·늦게 실행·놓침
    #[test]
    fn failure_is_recorded_unseen_until_marked_seen_and_success_is_silent() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게

        let b = setup("unseen");
        let src = b.join("문서");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.txt"), "a").unwrap();
        std::fs::create_dir_all(b.join("보관")).unwrap();
        let mut ok = Schedule::new(1, src.clone(), b.join("보관"), 0);
        ok.hour = 21;
        let mut bad = Schedule::new(2, src.clone(), b.join("USB").join("백업"), 0);
        bad.name = "사진 백업".into();
        bad.hour = 21;
        save(&[ok.clone(), bad.clone()]).unwrap();
        let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
        let t0 = at(2026, 11, 19, 21, 5);
        assert_eq!(run(&ok, t0, &tmp).status, Status::Normal);
        assert!(unseen_failures().is_empty(), "성공은 아무 기록도 띄우지 않음");
        let r = run(&bad, t0, &tmp);
        assert_eq!(r.status, Status::Failed);
        let u = unseen_failures();
        assert_eq!(u.len(), 1);
        assert_eq!((u[0].id, u[0].name.as_str(), u[0].due, u[0].start), (2, "사진 백업", at(2026, 11, 19, 21, 0), t0));
        assert_eq!(u[0].reason, r.message);
        // 나중에 성공해도 못 본 실패는 남음 (사용자가 볼 때까지)
        let d = b.join("보관");
        let fixed = Schedule { dest: d.clone(), dests: vec![d], ..bad.clone() };
        assert_eq!(run(&fixed, t0 + 60, &tmp).status, Status::Normal);
        assert_eq!(unseen_failures().len(), 1);
        mark_seen(2);
        assert!(unseen_failures().is_empty());
        // 알림 글: 제목에 예약 이름, 본문은 실제 이유 (길면 자름)
        let (title, body) = failure_toast_text(&bad, &"가".repeat(400));
        assert!(title.contains("사진 백업"));
        assert_eq!(body.chars().count(), 201);
    }

    #[test]
    fn run_prune_missing_lock_late_missed() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("run");
        let src = b.join("사진");
        std::fs::create_dir_all(src.join("속")).unwrap();
        std::fs::write(src.join("a.txt"), "가".repeat(3000)).unwrap();
        std::fs::write(src.join("속/b.txt"), "b").unwrap();
        let dest = b.join("보관");
        std::fs::create_dir_all(&dest).unwrap();
        let mut s = Schedule::new(1, src.clone(), dest.clone(), 0);
        s.hour = 21;
        s.keep = 2;
        let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
        // 남의 파일 (이름 모양이 같아도 목록에 없으면 절대 안 지움)
        std::fs::write(dest.join("사진 2020-01-01 0000.zip"), "남의 것").unwrap();
        std::fs::write(dest.join("메모.txt"), "x").unwrap();
        let t0 = at(2026, 11, 19, 21, 0);
        let r = run(&s, t0, &tmp);
        assert_eq!(r.status, Status::Normal, "{}", r.message);
        assert!(dest.join("사진 2026-11-19 2100.zip").is_file());
        // 같은 분에 또 → (2), 덮어쓰지 않음
        let r2 = run(&s, t0 + 30, &tmp);
        assert!(r2.output.unwrap().ends_with("사진 2026-11-19 2100 (2).zip"));
        // 세 번째 → 가장 오래된 것 하나 정리 (keep=2)
        let r3 = run(&s, at(2026, 11, 20, 21, 0), &tmp);
        assert_eq!(r3.pruned, vec!["사진 2026-11-19 2100.zip".to_string()]);
        assert!(!dest.join("사진 2026-11-19 2100.zip").exists());
        assert!(dest.join("사진 2020-01-01 0000.zip").is_file() && dest.join("메모.txt").is_file(), "남의 파일은 그대로");
        // 사용자가 손댄(크기가 바뀐) 파일은 지우지 않음
        std::fs::write(dest.join("사진 2026-11-19 2100 (2).zip"), "바뀜").unwrap();
        let r4 = run(&s, at(2026, 11, 21, 21, 0), &tmp);
        assert!(r4.pruned.is_empty() && dest.join("사진 2026-11-19 2100 (2).zip").is_file());
        // 늦게 실행 (21:00 예정, 22:00 시작)
        assert_eq!(run(&s, at(2026, 11, 22, 22, 0), &tmp).status, Status::Late);
        let st = load_state(1);
        assert_eq!((st.last, st.handled_due), (Some(Status::Late), at(2026, 11, 22, 21, 0)));
        // 놓침: 다음 날 21:00 이 지나 23:00 에 앱을 켬 → 물음, 넘기면 다시 안 물음
        assert_eq!(missed(&s, &st, at(2026, 11, 23, 23, 0)), Some(at(2026, 11, 23, 21, 0)));
        assert_eq!(missed(&s, &st, at(2026, 11, 23, 21, 20)), None, "30분 안은 작업 스케줄러가 곧 돌림");
        skip_missed(&s, at(2026, 11, 23, 21, 0), at(2026, 11, 23, 23, 0));
        assert_eq!(missed(&s, &load_state(1), at(2026, 11, 23, 23, 5)), None);
        // 저장 위치가 없어짐 → 만들지 않고 실패, 예전 파일 그대로
        let before = std::fs::read_dir(&b).unwrap().count();
        let d = b.join("USB").join("백업");
        let gone = Schedule { dest: d.clone(), dests: vec![d], ..s.clone() };
        let rf = run(&gone, at(2026, 11, 24, 21, 0), &tmp);
        assert_eq!(rf.status, Status::Failed);
        assert!(rf.message.contains("USB") && !b.join("USB").exists());
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), before);
        let missing = b.join("없는 원본");
        let nosrc = Schedule { src: missing.clone(), srcs: vec![missing], ..s.clone() };
        assert_eq!(run(&nosrc, at(2026, 11, 24, 21, 0), &tmp).status, Status::Failed);
        // 동시 실행 막기
        let l = RunLock::take(1).unwrap();
        let rl = run(&s, at(2026, 11, 25, 21, 0), &tmp);
        assert_eq!(rl.status, Status::Failed);
        drop(l);
        assert!(RunLock::take(1).is_some());
        // 기록 (상태 글은 이 시험 시작 때 한국어로 고정해 두어, 다른 시험이 언어를 바꿔도 로그와 맞춰 본다)
        let log = std::fs::read_to_string(dir().join("schedule-log.txt")).unwrap();
        crate::i18n::set_lang("ko");
        for w in [Status::Normal.text(), Status::Late.text(), Status::Missed.text(), Status::Failed.text()] {
            assert!(log.contains(w), "{w}");
        }
        assert!(log.contains("2026-11-22 21:00") && log.contains("2026-11-22 22:00"), "예정·시작 시각 둘 다");
        // 모두 지우기: 목록·상태 파일 없음 (압축 파일은 남김)
        save(&[s.clone()]).unwrap();
        let (_, bad) = remove_all();
        assert!(bad.is_empty() && load().is_empty());
        assert!(!dir().join("schedule-1.state").exists() && !dir().join("schedule-1.made").exists());
        assert!(dest.join("사진 2026-11-22 2200.zip").is_file(), "늦게 실행은 실제 시작 시각 이름");
        let _ = std::fs::remove_dir_all(&b);
    }

    /// 열린(읽을 수 없는) 파일은 건너뛰고 개수를 알림, 진짜 이유 문구
    #[cfg(unix)]
    #[test]
    fn locked_files_skipped_and_reasons() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        use std::os::unix::fs::PermissionsExt;
        let b = setup("lock");
        let src = b.join("문서");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("ok.txt"), "ok").unwrap();
        let f = src.join("열린 파일.docx");
        std::fs::write(&f, "x").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
        let root = std::fs::read(&f).is_ok();
        let dest = b.join("d");
        std::fs::create_dir_all(&dest).unwrap();
        let mut s = Schedule::new(3, src, dest.clone(), 0);
        s.hour = 21;
        let r = run(&s, at(2026, 11, 19, 21, 0), &crate::tempdir::TempRoot::at(b.join("tmp")));
        if root {
            assert_eq!(r.status, Status::Normal, "{}", r.message);
        } else {
            // 빠진 파일이 있으면 「확인 필요」, 파일 이름에는 개수만 (파일 이름은 넣지 않음)
            assert_eq!(r.status, Status::Check, "{}", r.message);
            assert_eq!(r.skipped_locked, 1);
            assert!(r.message.contains("1") && !r.message.contains("열린 파일"), "{}", r.message);
            assert!(dest.join(format!("문서 2026-11-19 2100 ({}).zip", t!("{a0}개 빠짐", a0 = 1))).is_file(), "{:?}", std::fs::read_dir(&dest).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>()));
        }
        assert!(reason_of(&std::io::Error::from_raw_os_error(28)).contains("공간") || cfg!(windows));
        assert_eq!(reason_of(&std::io::Error::from(std::io::ErrorKind::PermissionDenied)), t!("권한이 없어요 (읽기 전용이거나 접근이 막혀 있어요)"));
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn log_lines_are_read_back_for_the_calendar_in_any_language() {
        let l = "정상\t#2 사진\t예정: 2026-11-22 21:00\t시작: 2026-11-22 21:00\t압축 파일을 만들었어요\tkey=ok";
        let r = parse_log_line(l).unwrap();
        assert_eq!((r.id, r.status, r.day()), (2, Status::Normal, "2026-11-22"));
        // 다른 언어로 쓴 줄도 key 로 읽음, 예전(key 없는) 줄은 현재 언어의 글자로 읽음
        let r = parse_log_line("Failed\t#2 사진\tDue: 2026-11-23 21:00\tStart: 2026-11-24 09:05\tno space\tkey=failed").unwrap();
        assert_eq!((r.status, r.day(), r.start.as_str()), (Status::Failed, "2026-11-23", "2026-11-24 09:05"));
        let old = format!("{}\t#2 사진\t예정: -\t시작: 2026-11-25 08:00\tx", Status::Missed.text());
        let r = parse_log_line(&old).unwrap();
        assert_eq!((r.status, r.day()), (Status::Missed, "2026-11-25"));
        // 알림 결과·깨진 줄은 건너뜀
        assert!(parse_log_line("notify\t#2\tok").is_none() && parse_log_line("아무 글").is_none() && parse_log_line("정상\t#x 이름\ta\tb\tc").is_none());
    }

    #[test]
    fn schedules_close_in_time_are_reported_but_far_ones_are_not() {
        let now = at(2026, 11, 22, 10, 0);
        let a = Schedule::new(1, PathBuf::from("a"), PathBuf::from("b"), 0);
        let mut b = Schedule::new(2, PathBuf::from("c"), PathBuf::from("d"), 0);
        b.name = "서류".into();
        b.minute = 10;
        let list = vec![a.clone(), b.clone()];
        let near = close_to_others(&list, &a, now, 30);
        assert_eq!(near.len(), 1);
        assert_eq!(near[0].0, "서류");
        b.hour = 3;
        assert!(close_to_others(&[a.clone(), b.clone()], &a, now, 30).is_empty());
        // 한 시간마다 도는 예약은 어느 날 어느 때든 부딪힘
        b.repeat = Repeat::Hourly(1);
        b.hour = 6;
        assert_eq!(close_to_others(&[a.clone(), b.clone()], &a, now, 30).len(), 1);
        // 꺼진 예약은 보지 않음
        b.enabled = false;
        assert!(close_to_others(&[a.clone(), b], &a, now, 30).is_empty());
    }

    #[test]
    fn calendar_month_layout_and_future_days() {
        assert_eq!(month_layout(2026, 11), (6, 30), "2026-11-01 은 일요일");
        assert_eq!(month_layout(2028, 2), (1, 29));
        assert_eq!(month_layout(2026, 12), (1, 31));
        let mut s = Schedule::new(1, PathBuf::from("a"), PathBuf::from("b"), at(2026, 11, 1, 0, 0));
        s.repeat = Repeat::Weekly(1);
        assert!(fires_on(&s, 2026, 11, 23) && !fires_on(&s, 2026, 11, 24), "월요일만");
        assert!(!fires_on(&s, 2026, 10, 26), "만들기 전 날은 예정으로 보지 않음");
        s.enabled = false;
        assert!(!fires_on(&s, 2026, 11, 23));
    }

    fn task_exe_path() -> std::path::PathBuf {
        if cfg!(feature = "store") {
            std::path::PathBuf::from(r"C:\Users\홍길동\AppData\Local\Microsoft\WindowsApps\hamsooni-zip.exe")
        } else {
            std::path::PathBuf::from(r"C:\Users\홍길동\AppData\Local\Programs\HamsooniZip\hamsooni-zip.exe")
        }
    }

    fn guard_task_exe() -> crate::desktop::TestOurExes {
        crate::desktop::TestOurExes::set(vec![task_exe_path()])
    }

    #[cfg(not(feature = "store"))]
    #[test]
    fn task_command_check_requires_exact_installed_path() {
        let _g = guard_task_exe();
        let ok = "<Exec><Command>C:\\Users\\홍길동\\AppData\\Local\\Programs\\HamsooniZip\\hamsooni-zip.exe</Command><Arguments>--run-schedule 1</Arguments></Exec>";
        assert!(command_is_installed(ok));
        assert!(!command_is_installed(&ok.replace("Programs\\HamsooniZip", "Downloads")));
        let lookalike = ok.replace(r"AppData\Local\Programs", r"evil\Programs");
        assert!(!command_is_installed(&lookalike), "suffix lookalike is not our exe");
        let wide: String = ok.chars().flat_map(|c| [c, '\0']).collect();
        assert!(command_is_installed(&wide), "UTF-16 으로 읽혀도 같은 판단");
        assert!(!command_is_installed("읽을 수 없는 내용"), "명령이 없으면 설치된 것으로 보지 않음");
        assert_eq!(inspect_task_xml(ok, 1), None);
        assert_eq!(inspect_task_xml(&lookalike, 1), Some(TaskIssueKind::WrongExe));
        let prefix = ok.replace("--run-schedule 1", "--run-schedule 11");
        assert_eq!(inspect_task_xml(&prefix, 1), Some(TaskIssueKind::BadCommand));
        let missing_args = "<Exec><Command>C:\\Users\\홍길동\\AppData\\Local\\Programs\\HamsooniZip\\hamsooni-zip.exe</Command></Exec>";
        assert_eq!(inspect_task_xml(missing_args, 1), Some(TaskIssueKind::BadCommand));
    }

    /// 스토어판: 예약 작업은 앱 실행 별칭(WindowsApps\hamsooni-zip.exe)과 같아야 한다
    #[cfg(feature = "store")]
    #[test]
    fn store_task_command_must_be_the_execution_alias() {
        let _g = guard_task_exe();
        let ok = "<Exec><Command>C:\\Users\\홍길동\\AppData\\Local\\Microsoft\\WindowsApps\\hamsooni-zip.exe</Command><Arguments>--run-schedule 1</Arguments></Exec>";
        assert!(command_is_installed(ok));
        assert!(!command_is_installed(&ok.replace("Microsoft\\WindowsApps", "Downloads")));
        let lookalike = ok.replace(r"Local\Microsoft\WindowsApps", r"evil\Microsoft\WindowsApps");
        assert!(!command_is_installed(&lookalike));
        let wide: String = ok.chars().flat_map(|c| [c, '\0']).collect();
        assert!(command_is_installed(&wide));
        assert!(!command_is_installed("읽을 수 없는 내용"));
        std::env::set_var("LOCALAPPDATA", "/tmp/hz-la");
        let exe = crate::desktop::schedule_exe().unwrap();
        assert!(exe.ends_with("Microsoft/WindowsApps/hamsooni-zip.exe") || exe.ends_with(r"Microsoft\WindowsApps\hamsooni-zip.exe"));
        assert_eq!(inspect_task_xml(&ok.replace("--run-schedule 1", "--run-schedule 11"), 1), Some(TaskIssueKind::BadCommand));
    }

    /// 예약 실행 중 패닉 → 말없이 끝나지 않고 '실패'(실패 알림 대상)로 돌아온다
    #[test]
    fn scheduled_run_panic_becomes_a_failure_notice() {
        let _g = crate::i18n::lang_lock();
        let mut s = sample_sched(990_561);
        s.name = "hz-test-panic".into();
        let tmp = crate::tempdir::TempRoot::locate();
        let r = run_safely(&s, 0, &tmp);
        assert_eq!(r.status, Status::Failed);
        assert_eq!(crate::i18n::unpack(&r.message), crate::t!("작업이 예기치 않게 끝났어요"));
        assert_eq!(run_notify(&r, false, false), RunNotify::Failure);
    }

    fn sample_sched(id: u32) -> Schedule {
        let mut s = Schedule::new(id, PathBuf::from("/a"), PathBuf::from("/b"), 0);
        s.enabled = true;
        s.name = format!("예약{id}");
        s
    }

    fn installed_cmd_xml(id: u32, enabled: bool) -> String {
        let cmd = if cfg!(feature = "store") {
            r"C:\Users\홍길동\AppData\Local\Microsoft\WindowsApps\hamsooni-zip.exe"
        } else {
            r"C:\Users\홍길동\AppData\Local\Programs\HamsooniZip\hamsooni-zip.exe"
        };
        let en = if enabled { "true" } else { "false" };
        format!(
            r#"<Task><Settings><Enabled>{en}</Enabled></Settings><Actions><Exec><Command>{cmd}</Command><Arguments>--run-schedule {id}</Arguments></Exec></Actions></Task>"#
        )
    }

    #[test]
    fn task_issues_detect_missing_disabled_wrong_exe_and_bad_args() {
        let _g = guard_task_exe();
        let a = sample_sched(1);
        let mut off = sample_sched(2);
        off.enabled = false;
        let list = vec![a.clone(), off.clone()];

        let failed = task_issues_from(&list, None, &Default::default());
        assert!(failed.query_failed && failed.issues.is_empty());

        // 2번은 꺼 둔 예약이라 작업이 없어도 알리지 않음
        let missing = task_issues_from(&list, Some(&[]), &Default::default());
        assert!(!missing.query_failed);
        assert_eq!(missing.issues, vec![TaskIssue { id: 1, kind: TaskIssueKind::Missing }]);

        let names = vec![a.task_name(), off.task_name()];
        let mut xmls = std::collections::HashMap::new();
        xmls.insert(1, installed_cmd_xml(1, false));
        let disabled = task_issues_from(&list, Some(&names), &xmls);
        assert_eq!(disabled.issues, vec![TaskIssue { id: 1, kind: TaskIssueKind::Disabled }]);

        xmls.insert(1, installed_cmd_xml(1, true).replace("WindowsApps", "Downloads").replace(r"Programs\HamsooniZip", "Downloads"));
        let wrong = task_issues_from(&list, Some(&names), &xmls);
        assert_eq!(wrong.issues, vec![TaskIssue { id: 1, kind: TaskIssueKind::WrongExe }]);

        xmls.insert(1, installed_cmd_xml(1, true).replace("--run-schedule 1", "--run-schedule 99"));
        let bad = task_issues_from(&list, Some(&names), &xmls);
        assert_eq!(bad.issues, vec![TaskIssue { id: 1, kind: TaskIssueKind::BadCommand }]);

        xmls.insert(1, installed_cmd_xml(1, true));
        let ok = task_issues_from(&list, Some(&names), &xmls);
        assert!(ok.issues.is_empty() && !ok.query_failed);

        let wide: String = installed_cmd_xml(1, true).chars().flat_map(|c| [c, '\0']).collect();
        assert_eq!(inspect_task_xml(&wide, 1), None);
        assert_eq!(inspect_task_xml("읽을 수 없는 내용", 1), None);
        xmls.insert(1, installed_cmd_xml(1, true).replace("--run-schedule 1", "--run-schedule 11"));
        let prefix = task_issues_from(&list, Some(&names), &xmls);
        assert_eq!(prefix.issues, vec![TaskIssue { id: 1, kind: TaskIssueKind::BadCommand }]);
        assert_eq!(stale_tasks(&list), Vec::<u32>::new(), "박스에서는 작업 스케줄러가 없어 빈 목록");
    }

    #[test]
    fn missed_list_follows_a_clock_jump_without_replaying_old_dues() {
        let mut s = sample_sched(1);
        s.hour = 12;
        s.minute = 0;
        s.created = at(2026, 11, 1, 0, 0);
        let noon_24 = at(2026, 11, 24, 12, 0);
        let mut st = State { handled_due: noon_24, last: Some(Status::Normal), ..State::default() };

        // 이틀 앞으로: 26일 낮 12시만 놓친 것으로 봄 (그날의 최근 예정만)
        let later = at(2026, 11, 26, 12, 0) + MISSED_SECS + 1;
        let missed = missed_list(&s, &st, later);
        assert_eq!(missed, vec![at(2026, 11, 26, 12, 0)]);

        // 시계가 예전으로 돌아가도, 이미 처리한 예정은 다시 묻지 않음
        st.handled_due = at(2026, 11, 26, 12, 0);
        let back = at(2026, 11, 25, 13, 0);
        assert!(missed_list(&s, &st, back).is_empty());
    }

    /// 예약 압축이 도중에 강제 종료·전원 꺼짐으로 끊기면 기록이 저장되지 않으므로 다음에 켤 때 「놓친 예약」으로 알린다.
    /// 기록 파일은 통째로 바꿔서(임시 파일 → 이름 바꾸기) 쓰는 중 끊겨도 빈 파일이 남지 않는다.
    #[test]
    fn killed_backup_is_reported_missed_and_state_files_are_replaced_whole() {
        let b = std::env::temp_dir().join(format!("hz-z50-sched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        set_test_dir(Some(b.clone()));
        let mut s = sample_sched(1);
        s.hour = 3;
        s.minute = 0;
        s.created = at(2026, 11, 1, 0, 0);
        let prev = at(2026, 11, 27, 3, 0);
        let st = State { handled_due: prev, last: Some(Status::Normal), ..State::default() };
        save_state(1, &st);
        // 다음 예정(28일 03:00)에 시작했지만 끝나기 전에 죽음 → 아무것도 저장되지 않음
        let now = at(2026, 11, 28, 3, 0) + MISSED_SECS + 60;
        assert_eq!(missed(&s, &load_state(1), now), Some(at(2026, 11, 28, 3, 0)), "끊긴 예약은 다음에 켤 때 알림");
        // 통째로 바꾸기: 임시 파일이 남지 않고, 남아 있던 옛 임시 파일이 있어도 덮어씀
        std::fs::write(b.join("schedule-1.state.tmp"), "garbage").unwrap();
        let st2 = State { handled_due: at(2026, 11, 28, 3, 0), ..st.clone() };
        save_state(1, &st2);
        assert_eq!(load_state(1).handled_due, st2.handled_due);
        assert!(!b.join("schedule-1.state.tmp").exists());
        save_made_items(1, &[MadeItem { name: "a 2026-11-28 0300.zip".into(), size: 5, dest: b.clone() }]);
        assert!(!b.join("schedule-1.made.tmp").exists() && made_items(1, &b).len() == 1);
        assert_eq!(missed(&s, &load_state(1), now), None);
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn default_time_is_noon_and_keep_parses_up_to_999() {
        let s = Schedule::new(1, PathBuf::from("/a"), PathBuf::from("/b"), 0);
        assert_eq!((s.hour, s.minute, s.keep, s.repeat), (12, 0, 7, Repeat::Daily));
        let p = parse("[schedule]\nid=1\nsrc=/a\ndest=/b\nkeep=999\n");
        assert_eq!(p[0].keep, 999);
        let p = parse("[schedule]\nid=1\nsrc=/a\ndest=/b\nkeep=1000\n");
        assert_eq!(p[0].keep, 999);
        let p = parse("[schedule]\nid=1\nsrc=/a\ndest=/b\nkeep=0\n");
        assert_eq!(p[0].keep, 1);
    }

    #[test]
    fn times_parse_is_backward_compatible_and_clamped() {
        // 옛 파일: time 하나만 있고 times 키 없음 → 매일 그 시각
        let old = parse("[schedule]\nid=1\nsrc=/a\ndest=/b\nrepeat=daily\ntime=21:00\nkeep=7\n");
        assert_eq!(old[0].repeat, Repeat::Daily);
        assert_eq!((old[0].hour, old[0].minute, old[0].keep), (21, 0, 7));
        assert_eq!(clock_times(&old[0]), vec![(21, 0)]);

        let raw = "[schedule]\nid=2\nsrc=/a\ndest=/b\nrepeat=times\ntime=18:00\ntimes=18:00,08:00,18:00,25:00,08:00,bad,12:30\n";
        let p = parse(raw);
        assert_eq!(p[0].repeat, Repeat::Times(vec![(8, 0), (12, 30), (18, 0)]));
        assert_eq!((p[0].hour, p[0].minute), (8, 0));
        let t = to_text(&p);
        assert!(t.contains("repeat=times"));
        assert!(t.contains("time=08:00"));
        assert!(t.contains("times=08:00,12:30,18:00"));
        assert_eq!(parse(&t), p, "왕복");

        // times 키가 없으면 time 하나만으로 하루 여러 번
        let one = parse("[schedule]\nid=3\nsrc=/a\ndest=/b\nrepeat=times\ntime=07:15\n");
        assert_eq!(one[0].repeat, Repeat::Times(vec![(7, 15)]));

        // 잘못된 시각만 있으면 낮 12시
        let bad = parse("[schedule]\nid=4\nsrc=/a\ndest=/b\nrepeat=times\ntime=25:00\ntimes=99:99,xx\n");
        assert_eq!(bad[0].repeat, Repeat::Times(vec![(12, 0)]));

        // 25개를 적으면 24개로 자름. 쉬운 모드 한도(3)를 넘어도 지우지 않음
        let many = (0..25).map(|i| format!("{i:02}:00")).collect::<Vec<_>>().join(",");
        let p = parse(&format!("[schedule]\nid=5\nsrc=/a\ndest=/b\nrepeat=times\ntimes={many}\n"));
        assert_eq!(clock_times(&p[0]).len(), 24);
        assert_eq!(clock_times(&p[0])[0], (0, 0));
        assert_eq!(clock_times(&p[0])[23], (23, 0));
    }

    #[test]
    fn times_next_and_last_due_and_day_list() {
        let s = sch(Repeat::Times(vec![(8, 0), (12, 0), (18, 0)]), 8, 0);
        assert_eq!(last_due(&s, at(2026, 11, 19, 7, 59)), Some(at(2026, 11, 18, 18, 0)));
        assert_eq!(last_due(&s, at(2026, 11, 19, 8, 0)), Some(at(2026, 11, 19, 8, 0)));
        assert_eq!(last_due(&s, at(2026, 11, 19, 15, 0)), Some(at(2026, 11, 19, 12, 0)));
        assert_eq!(next_due(&s, at(2026, 11, 19, 12, 0)), Some(at(2026, 11, 19, 18, 0)));
        assert_eq!(next_due(&s, at(2026, 11, 19, 18, 0)), Some(at(2026, 11, 20, 8, 0)));
        assert_eq!(due_on_day(&s, 2026, 11, 19), vec![at(2026, 11, 19, 8, 0), at(2026, 11, 19, 12, 0), at(2026, 11, 19, 18, 0)]);
        assert!(fires_on(&s, 2026, 11, 19));
        let off = { let mut x = s.clone(); x.enabled = false; x };
        assert!(due_on_day(&off, 2026, 11, 19).is_empty());
    }

    #[test]
    fn times_missed_lists_each_due_and_task_xml_has_one_trigger_per_time() {
        let s = sch(Repeat::Times(vec![(8, 0), (12, 0), (18, 0)]), 8, 0);
        let st = State { handled_due: at(2026, 11, 18, 18, 0), ..State::default() };
        // 19일 18:31 → 8시·12시는 30분 지남, 18시는 아직 놓침 아님
        assert_eq!(
            missed_list(&s, &st, at(2026, 11, 19, 18, 20)),
            vec![at(2026, 11, 19, 8, 0), at(2026, 11, 19, 12, 0)]
        );
        assert_eq!(missed(&s, &st, at(2026, 11, 19, 18, 20)), Some(at(2026, 11, 19, 12, 0)));
        let x = task_xml(&s, Path::new("h.exe"), (2026, 11, 19));
        assert!(x.contains("2026-11-19T08:00:00") && x.contains("2026-11-19T12:00:00") && x.contains("2026-11-19T18:00:00"));
        assert_eq!(x.matches("<CalendarTrigger>").count(), 3);
        assert!(x.contains("--run-schedule 1"));
    }

    #[test]
    fn prune_keeps_up_to_999() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("prune999");
        let dest = b.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        let mut s = sch(Repeat::Daily, 12, 0);
        s.dest = dest.clone();
        s.dests = vec![dest.clone()];
        s.keep = 999;
        let mut made = String::new();
        for i in 0..1005 {
            let name = format!("사진 2026-01-01 {i:04}.zip");
            std::fs::write(dest.join(&name), b"x").unwrap();
            made.push_str(&format!("{name}\t1\n"));
        }
        std::fs::write(made_path(1), made).unwrap();
        let gone = prune(&s);
        assert_eq!(gone.len(), 6);
        assert_eq!(made_list(1).len(), 999);
        assert!(dest.join("사진 2026-01-01 0006.zip").is_file());
        assert!(!dest.join("사진 2026-01-01 0000.zip").is_file());
        assert!(!dest.join("사진 2026-01-01 0005.zip").is_file());
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }


    #[test]
    fn folders_parse_is_backward_compatible_and_clamped() {
        let old = parse("[schedule]\nid=1\nsrc=/a\ndest=/b\n");
        assert_eq!(sources(&old[0]), vec![PathBuf::from("/a")]);
        assert_eq!(destinations(&old[0]), vec![PathBuf::from("/b")]);
        assert!(!to_text(&old).contains("srcs="));
        assert_eq!(parse(&to_text(&old)), old, "한 폴더 왕복");

        let raw = "[schedule]\nid=2\nsrc=/a\nsrcs=/c\nsrcs=/a\nsrcs=\nsrcs=/d\nsrcs=/e\nsrcs=/f\nsrcs=/g\ndest=/b\ndests=/h\n";
        let p = parse(raw);
        assert_eq!(sources(&p[0]), vec![PathBuf::from("/a"), PathBuf::from("/c"), PathBuf::from("/d"), PathBuf::from("/e"), PathBuf::from("/f")]);
        assert_eq!(destinations(&p[0]), vec![PathBuf::from("/b"), PathBuf::from("/h")]);
        let t = to_text(&p);
        assert!(t.contains("src=/a") && t.contains("srcs=/c") && t.contains("srcs=/f"));
        assert!(!t.contains("srcs=/g"));
        assert_eq!(parse(&t), p);

        let mut s = Schedule::new(1, PathBuf::from("/src"), PathBuf::from("/src/안"), 0);
        assert!(validate(&s).is_err());
        s.dests = vec![PathBuf::from("/out")];
        s.dest = PathBuf::from("/out");
        assert!(validate(&s).is_ok());
        s.srcs = vec![PathBuf::from("/src"), PathBuf::from("/src")];
        assert!(validate(&s).is_err());
        s.srcs = vec![PathBuf::from("/src"), PathBuf::from("/src2")];
        s.dests = vec![PathBuf::from("/out"), PathBuf::from("/src2")];
        s.dest = PathBuf::from("/out");
        assert!(validate(&s).is_err(), "원본 안에 해당되는 저장 폴더");
    }

    #[test]
    fn run_copies_to_each_dest_and_keeps_going_if_one_fails() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("multifolder");
        let s1 = b.join("사진");
        let s2 = b.join("다른곳").join("사진");
        std::fs::create_dir_all(s1.join("속")).unwrap();
        std::fs::create_dir_all(&s2).unwrap();
        std::fs::write(s1.join("a.txt"), "가".repeat(2000)).unwrap();
        std::fs::write(s2.join("b.txt"), "나".repeat(2000)).unwrap();
        let d1 = b.join("보관1");
        let d2 = b.join("보관2");
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        let mut s = Schedule::new(1, s1, d1.clone(), 0);
        s.srcs = vec![s.srcs[0].clone(), s2];
        s.dests = vec![d1.clone(), d2.clone(), b.join("없는USB")];
        s.dest = d1.clone();
        s.keep = 7;
        let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
        let r = run(&s, at(2026, 11, 19, 12, 0), &tmp);
        assert_eq!(r.status, Status::Failed, "{}", r.message);
        assert!(r.message.contains("없는USB") || r.message.contains("없어요"), "{}", r.message);
        let n1: Vec<_> = std::fs::read_dir(&d1).unwrap().filter_map(|e| e.ok()).collect();
        let n2: Vec<_> = std::fs::read_dir(&d2).unwrap().filter_map(|e| e.ok()).collect();
        assert_eq!(n1.len(), 1, "첫 저장 폴더");
        assert_eq!(n2.len(), 1, "둘째 저장 폴더");
        let z1 = d1.join(n1[0].file_name());
        let list = crate::open::open_archive(&z1).unwrap();
        let names: Vec<String> = list.entries.iter().map(|e| e.path.replace('\\', "/")).collect();
        assert!(names.iter().any(|n| n == "사진/" || n.starts_with("사진/")), "{names:?}");
        assert!(names.iter().any(|n| n == "사진 (2)/" || n.starts_with("사진 (2)/")), "{names:?}");
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn prune_is_separate_for_each_dest() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("prunemulti");
        let d1 = b.join("A");
        let d2 = b.join("B");
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        let mut s = sch(Repeat::Daily, 12, 0);
        s.dest = d1.clone();
        s.dests = vec![d1.clone(), d2.clone()];
        s.keep = 1;
        let mut text = String::new();
        for (dest, _tag) in [(&d1, "A"), (&d2, "B")] {
            for i in 0..3 {
                let name = format!("사진 2026-01-0{} 1200.zip", i + 1);
                std::fs::write(dest.join(&name), b"x").unwrap();
                text.push_str(&format!("{name}\t1\t{}\n", dest.display()));
            }
        }
        std::fs::write(made_path(1), text).unwrap();
        let gone = prune(&s);
        assert_eq!(gone.len(), 4);
        assert!(d1.join("사진 2026-01-03 1200.zip").is_file());
        assert!(d2.join("사진 2026-01-03 1200.zip").is_file());
        assert!(!d1.join("사진 2026-01-01 1200.zip").is_file());
        assert!(!d2.join("사진 2026-01-01 1200.zip").is_file());
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn over_basic_lists_only_values_past_easy_limits() {
        let mut s = Schedule::new(1, PathBuf::from("/a"), PathBuf::from("/b"), 0);
        assert!(over_basic(&s).is_empty());
        s.repeat = Repeat::Times(vec![(8, 0), (12, 0), (18, 0)]);
        s.keep = 99;
        s.srcs = vec![PathBuf::from("/a"), PathBuf::from("/c")];
        s.dests = vec![PathBuf::from("/b"), PathBuf::from("/d")];
        assert!(over_basic(&s).is_empty());
        s.repeat = Repeat::Times(vec![(8, 0), (10, 0), (12, 0), (18, 0)]);
        s.keep = 200;
        s.srcs = vec![PathBuf::from("/a"), PathBuf::from("/c"), PathBuf::from("/e")];
        s.dests = vec![PathBuf::from("/b"), PathBuf::from("/d"), PathBuf::from("/f")];
        let o = over_basic(&s);
        assert_eq!(o.times, Some((4, TIMES_MAX_BASIC)));
        assert_eq!(o.keep, Some((200, KEEP_MAX_BASIC)));
        assert_eq!(o.srcs, Some((3, FOLDER_MAX_BASIC)));
        assert_eq!(o.dests, Some((3, FOLDER_MAX_BASIC)));
    }

    /// 「 (N개 빠짐)」 표시가 붙은 이름도 같은 예약의 백업으로 알아보고, 어느 언어의 표시든 오래된 것부터 정리한다
    #[test]
    fn marked_backup_names_are_recognized_and_pruned() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("prunemark");
        let d1 = b.join("ok");
        std::fs::create_dir_all(&d1).unwrap();
        let mut s = sch(Repeat::Daily, 12, 0);
        s.src = b.join("사진");
        s.prefix = "사진".into();
        s.dest = d1.clone();
        s.dests = vec![d1.clone()];
        s.keep = 1;
        // 표시는 언어마다 달라도(숫자로 시작) 알아봐야 하고, 겹침 번호와 같이 붙어도 됨
        let names = [
            "사진 2026-01-01 1200 (3개 빠짐).zip",
            "사진 2026-01-02 1200 (2 left out).zip",
            "사진 2026-01-03 1200 (2) (4个未包含).zip",
            "사진 2026-01-04 1200 (1 не вошло).zip",
            "사진 2026-01-05 1200.zip",
        ];
        let mut text = String::new();
        for name in names {
            assert!(name_matches(&s, name), "{name}");
            std::fs::write(d1.join(name), b"x").unwrap();
            text.push_str(&format!("{name}\t1\t{}\n", d1.display()));
        }
        assert_eq!(names.iter().filter(|n| name_is_marked(&s, n)).count(), 4);
        assert!(!name_is_marked(&s, names[4]));
        // 모양이 다른 이름은 알아보지 않음
        for bad in ["사진 2026-01-01 1200 (copy).zip", "사진 2026-01-01 1200 (3개 빠짐.zip", "사진 2026-01-01 1200 ((3개) 빠짐).zip", "사진 2026-01-01 1200 (3/4).zip", "사진 2026-01-01 1200 (3개 빠짐)x.zip", "사진 2026-01-01 1200 (2)(3).zip"] {
            assert!(!name_matches(&s, bad), "{bad}");
        }
        std::fs::write(made_path(1), text).unwrap();
        let gone = prune_dests(&s, std::slice::from_ref(&d1));
        assert_eq!(gone.len(), 4, "표시 붙은 백업도 정리: {gone:?}");
        assert!(d1.join(names[4]).is_file());
        assert!(!d1.join(names[0]).exists() && !d1.join(names[3]).exists());
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    /// 이름에는 개수만 붙고, 경로가 너무 길어지면 붙이지 않음 (이름은 항상 같은 모양)
    #[test]
    fn marked_name_has_count_only_and_respects_length() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let dir = Path::new("/tmp/dest");
        let n = marked_name(dir, "사진 2026-12-06 0930.zip", "zip", 12).unwrap();
        assert_eq!(n, "사진 2026-12-06 0930 (12개 빠짐).zip");
        assert!(!n.contains("secret"));
        // 이름 전체가 너무 길면 None
        let long = format!("{} 2026-12-06 0930.zip", "가".repeat(210));
        assert!(marked_name(dir, &long, "zip", 3).is_none());
        // 저장 폴더 경로가 길어 전체 경로 240자를 넘으면 None
        let deep = PathBuf::from(format!("/tmp/{}", "d".repeat(235)));
        assert!(marked_name(&deep, "a 2026-12-06 0930.zip", "zip", 3).is_none());
        assert!(marked_name(dir, "a.7z", "zip", 3).is_none());
    }

    /// 칸이 없는 옛 예약 파일은 기록 파일 켜짐, 끄면 저장되고 다시 읽어도 꺼져 있음. ZIP·7Z·목차 ZIP 모두 해당
    #[test]
    fn note_setting_default_on_roundtrips_and_applies_to_every_format() {
        let old = "[schedule]\nid=1\nname=a\nsrc=/a\ndest=/b\nformat=zip\nrepeat=daily\ntime=12:00\nkeep=3\n";
        let p = parse(old);
        assert!(p[0].note && p[0].use_note(), "옛 파일은 기본 켜짐");
        let mut off = p[0].clone();
        off.note = false;
        let text = to_text(std::slice::from_ref(&off));
        assert!(text.contains("note=0"), "{text}");
        assert!(!parse(&text)[0].note);
        let on = to_text(&p);
        assert!(on.contains("note=1") && parse(&on)[0].note);
        // 7Z·목차 ZIP 에도 넣음
        let mut z7 = p[0].clone();
        z7.sevenz = true;
        assert!(z7.use_note());
        let mut idx = p[0].clone();
        idx.index = true;
        assert!(idx.use_note());
    }

    #[test]
    fn prune_skips_dests_that_failed_this_run() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("prunefail");
        let d1 = b.join("ok");
        let d2 = b.join("fail");
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        let mut s = sch(Repeat::Daily, 12, 0);
        s.dest = d1.clone();
        s.dests = vec![d1.clone(), d2.clone()];
        s.keep = 1;
        let mut text = String::new();
        for (dest, _) in [(&d1, "A"), (&d2, "B")] {
            for i in 0..3 {
                let name = format!("사진 2026-01-0{} 1200.zip", i + 1);
                std::fs::write(dest.join(&name), b"x").unwrap();
                text.push_str(&format!("{name}\t1\t{}\n", dest.display()));
            }
        }
        std::fs::write(made_path(1), text).unwrap();
        let gone = prune_dests(&s, std::slice::from_ref(&d1));
        assert_eq!(gone.len(), 2);
        assert!(d1.join("사진 2026-01-03 1200.zip").is_file());
        assert!(!d1.join("사진 2026-01-01 1200.zip").is_file());
        assert!(d2.join("사진 2026-01-01 1200.zip").is_file(), "실패한 위치는 정리하지 않음");
        assert!(d2.join("사진 2026-01-02 1200.zip").is_file());
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn run_does_not_prune_failed_dest_and_partial_fail_is_failed_status() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("runprunefail");
        let src = b.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.txt"), "hello").unwrap();
        let d1 = b.join("ok");
        let d2 = b.join("missing");
        std::fs::create_dir_all(&d1).unwrap();
        let mut s = Schedule::new(1, src, d1.clone(), 0);
        s.dests = vec![d1.clone(), d2.clone()];
        s.dest = d1.clone();
        s.keep = 1;
        // 예전 백업 두 곳
        for dest in [&d1, &d2] {
            let _ = std::fs::create_dir_all(dest);
            let name = "사진 2026-01-01 1200.zip";
            std::fs::write(dest.join(name), b"x").unwrap();
        }
        // d2 를 실행 전에 지워 실패하게
        let _ = std::fs::remove_dir_all(&d2);
        std::fs::write(made_path(1), format!("사진 2026-01-01 1200.zip\t1\t{}\n사진 2026-01-01 1200.zip\t1\t{}\n", d1.display(), d2.display())).unwrap();
        let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
        let r = run(&s, at(2026, 11, 19, 12, 0), &tmp);
        assert_eq!(r.status, Status::Failed, "{}", r.message);
        assert_eq!(run_notify(&r, false, false), RunNotify::Failure);
        assert_eq!(run_notify(&r, true, false), RunNotify::Failure);
        assert!(d2.join("사진 2026-01-01 1200.zip").is_file() || !d2.exists(), "없는 위치의 목록만 있고 파일은 원래 없음");
        // 성공한 d1 만 keep=1 이므로 예전 파일은 지워질 수 있음
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn run_notify_picks_first_prune_only_when_success_notify_is_off() {
        let r = RunResult { status: Status::Normal, message: "ok".into(), output: None, skipped_locked: 0, pruned: vec!["a.zip".into()] };
        assert_eq!(run_notify(&r, true, true), RunNotify::Success);
        assert_eq!(run_notify(&r, false, true), RunNotify::FirstPrune);
        assert_eq!(run_notify(&r, false, false), RunNotify::None);
        let f = RunResult { status: Status::Failed, message: "x".into(), output: None, skipped_locked: 0, pruned: vec!["a.zip".into()] };
        assert_eq!(run_notify(&f, false, true), RunNotify::Failure);
    }

    #[test]
    fn run_skips_dest_when_free_space_is_short() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("diskpre");
        let src = b.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.txt"), "hello-world").unwrap();
        let d1 = b.join("tight");
        let d2 = b.join("roomy");
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        let mut s = Schedule::new(1, src, d1.clone(), 0);
        s.dests = vec![d1.clone(), d2.clone()];
        s.dest = d1.clone();
        // tight 폴더만 여유를 아주 작게 (예약분은 256MB)
        let prev = std::env::var("HZ_FAKE_FREE").ok();
        std::env::set_var("HZ_FAKE_FREE", format!("tight=100;roomy={}", 2u64 << 30));
        let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
        let r = run(&s, at(2026, 11, 19, 12, 0), &tmp);
        match prev {
            Some(v) => std::env::set_var("HZ_FAKE_FREE", v),
            None => std::env::remove_var("HZ_FAKE_FREE"),
        }
        assert_eq!(r.status, Status::Failed, "{}", r.message);
        assert!(r.message.contains("공간") || r.message.contains("tight"), "{}", r.message);
        let n1 = std::fs::read_dir(&d1).unwrap().filter_map(|e| e.ok()).count();
        let n2 = std::fs::read_dir(&d2).unwrap().filter_map(|e| e.ok()).count();
        assert_eq!(n1, 0, "여유 없는 위치는 건너뜀");
        assert_eq!(n2, 1, "다른 위치는 진행: {n2} {}", r.message);
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn first_prune_sets_told_flag_once() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("prunetold");
        let src = b.join("src");
        let dest = b.join("out");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(src.join("a.txt"), "a").unwrap();
        let mut s = Schedule::new(1, src, dest.clone(), 0);
        s.keep = 1;
        let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
        let r1 = run(&s, at(2026, 11, 19, 12, 0), &tmp);
        assert!(r1.pruned.is_empty());
        assert!(!load_state(1).prune_told);
        let r2 = run(&s, at(2026, 11, 20, 12, 0), &tmp);
        assert!(!r2.pruned.is_empty(), "{}", r2.message);
        assert!(load_state(1).prune_told);
        let r3 = run(&s, at(2026, 11, 21, 12, 0), &tmp);
        assert!(!r3.pruned.is_empty());
        assert!(load_state(1).prune_told);
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    /// 강제 종료로 남은 잠금(죽은 pid)은 다음 실행이 바로 가져간다
    #[test]
    fn stale_lock_with_dead_pid_is_taken() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("deadlock");
        let lock = dir().join("schedule-7.lock");
        std::fs::write(&lock, "2147483600").unwrap();
        let taken = RunLock::take(7);
        assert!(taken.is_some(), "죽은 pid 잠금은 가져가야 함");
        assert!(!lock.exists() || taken.is_some());
        drop(taken);
        assert!(!dir().join("schedule-7.lock").exists());
        // 지금 살아있는 pid 잠금은 그대로
        let live = RunLock::take(8).unwrap();
        assert!(RunLock::take(8).is_none());
        std::fs::write(dir().join("schedule-9.lock"), format!("{}", std::process::id())).unwrap();
        assert!(RunLock::take(9).is_none(), "살아 있는 pid 잠금은 건너뜀");
        let _ = std::fs::remove_file(dir().join("schedule-9.lock"));
        drop(live);
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    /// 둘째 저장 위치에 복사하다 실패해도 최종 이름에 반쪽 파일이 남지 않고, 첫 위치와 원본은 그대로
    #[test]
    fn copy_to_second_dest_failure_leaves_no_partial_final_name() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("copymid");
        let src = b.join("src");
        let d1 = b.join("d1");
        let d2 = b.join("d2");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        std::fs::write(src.join("a.bin"), vec![7u8; 64 * 1024]).unwrap();
        let keep = d2.join("keep.txt");
        std::fs::write(&keep, b"KEEP").unwrap();
        let mut s = Schedule::new(1, src.clone(), d1.clone(), 0);
        s.dests = vec![d1.clone(), d2.clone()];
        s.hour = 12;
        let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
        super::FAIL_MID_COPY.with(|c| c.set(true));
        let r = run(&s, at(2026, 11, 25, 12, 0), &tmp);
        assert_ne!(r.status, Status::Normal, "둘째 위치 실패면 전체가 성공이면 안 됨: {}", r.message);
        let d1_zips: Vec<_> = std::fs::read_dir(&d1).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "zip")).collect();
        assert_eq!(d1_zips.len(), 1, "첫 위치에는 검사까지 끝난 파일이 있어야 함: {d1_zips:?}");
        assert!(crate::open::open_archive_with(&d1_zips[0], None).is_ok(), "첫 위치 파일이 열려야 함");
        let d2_left: Vec<_> = std::fs::read_dir(&d2).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(d2_left.iter().all(|n| n == "keep.txt" || crate::safemove::is_sibling_temp_name(n)), "최종 이름 반쪽 파일: {d2_left:?}");
        assert_eq!(std::fs::read(&keep).unwrap(), b"KEEP");
        // 다음 정리로 남은 임시 파일도 지움
        let _ = tmp.cleanup_stale();
        crate::tempdir::sweep_stale_siblings(&d2);
        let mut d2_after: Vec<_> = std::fs::read_dir(&d2).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        d2_after.sort();
        assert_eq!(d2_after, vec!["keep.txt".to_string()], "{d2_after:?}");
        assert_eq!(std::fs::read(src.join("a.bin")).unwrap(), vec![7u8; 64 * 1024]);
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }


    /// 잠금에 적힌 시작 시각이 지금 그 pid 의 시작 시각과 다르면(재사용) 바로 가져간다
    #[test]
    fn reused_pid_lock_with_different_start_is_taken() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("reusedpid");
        let pid = std::process::id();
        let start = crate::platform::process_start_key(pid).expect("start key");
        let lock = dir().join("schedule-11.lock");
        std::fs::write(&lock, format!("{pid} {}", start.wrapping_sub(1).max(1) ^ 0xFFFF)).unwrap();
        let taken = RunLock::take(11);
        assert!(taken.is_some(), "시작 시각이 다른 잠금은 가져가야 함");
        drop(taken);
        // 옛 형식(pid 만) + 지금 살아있는 pid 는 그대로
        std::fs::write(dir().join("schedule-12.lock"), format!("{pid}")).unwrap();
        assert!(RunLock::take(12).is_none(), "옛 형식의 살아 있는 pid 는 건너뜀");
        let _ = std::fs::remove_file(dir().join("schedule-12.lock"));
        // 올바른 시작 시각이 적힌 잠금은 건너뜀
        let live = RunLock::take(13).unwrap();
        assert!(RunLock::take(13).is_none());
        drop(live);
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    /// 예약 가장자리: 저장 위치·원본이 없거나 빠짐, 읽기 전용, 빈 폴더, 같은 위치 두 예약, 긴 경로, 시각이 밀림
    #[test]
    fn schedule_edge_cases_keep_sources_and_old_backups() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("edges");
        let src = b.join("원본");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.txt"), b"SRC").unwrap();
        let dest = b.join("보관");
        std::fs::create_dir_all(&dest).unwrap();
        let keep = dest.join("예전 백업.zip");
        std::fs::write(&keep, b"OLDZIP").unwrap();
        let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
        let t0 = at(2026, 11, 25, 12, 0);
        let src_before = std::fs::read(src.join("a.txt")).unwrap();

        // 빈 원본
        let empty = b.join("빈원본");
        std::fs::create_dir_all(&empty).unwrap();
        let mut s_empty = Schedule::new(21, empty.clone(), dest.clone(), 0);
        s_empty.hour = 12;
        let r = run(&s_empty, t0, &tmp);
        assert_eq!(r.status, Status::Failed, "{}", r.message);
        assert!(r.message.contains("압축할 파일이 없어요"), "{}", r.message);
        assert_eq!(std::fs::read(&keep).unwrap(), b"OLDZIP");
        assert_eq!(std::fs::read(src.join("a.txt")).unwrap(), src_before);

        // 원본 이름이 바뀜
        let gone_src = b.join("없는원본");
        let mut s_gs = Schedule::new(22, gone_src.clone(), dest.clone(), 0);
        s_gs.hour = 12;
        let r = run(&s_gs, t0, &tmp);
        assert_eq!(r.status, Status::Failed);
        assert!(r.message.contains("원본 폴더가 없어요"), "{}", r.message);
        assert_eq!(std::fs::read(&keep).unwrap(), b"OLDZIP");

        // 원본이 빠진 드라이브
        let vol_src = b.join("빠진드라이브").join("사진");
        let mut s_vs = Schedule::new(23, vol_src.clone(), dest.clone(), 0);
        s_vs.hour = 12;
        std::env::set_var("HZ_FAKE_GONE_VOLUME", b.join("빠진드라이브").to_string_lossy().as_ref());
        let r = run(&s_vs, t0, &tmp);
        std::env::remove_var("HZ_FAKE_GONE_VOLUME");
        assert_eq!(r.status, Status::Failed);
        assert!(r.message.contains("빠졌어요") && r.message.contains("지금 다시 하기"), "{}", r.message);
        assert_eq!(std::fs::read(&keep).unwrap(), b"OLDZIP");

        // 저장 위치 없음 (폴더만 없음)
        let mut s_md = Schedule::new(24, src.clone(), b.join("없는보관"), 0);
        s_md.hour = 12;
        let r = run(&s_md, t0, &tmp);
        assert_eq!(r.status, Status::Failed);
        assert!(r.message.contains("저장 위치가 없어요"), "{}", r.message);
        assert_eq!(std::fs::read(&keep).unwrap(), b"OLDZIP");
        assert_eq!(std::fs::read(src.join("a.txt")).unwrap(), src_before);

        // 저장 위치 드라이브가 빠짐 (경로가 다른 글자로 바뀐 것과 같음)
        let gone_vol = b.join("옛글자").join("백업");
        let mut s_dv = Schedule::new(25, src.clone(), gone_vol.clone(), 0);
        s_dv.hour = 12;
        std::env::set_var("HZ_FAKE_GONE_VOLUME", b.join("옛글자").to_string_lossy().as_ref());
        let r = run(&s_dv, t0, &tmp);
        std::env::remove_var("HZ_FAKE_GONE_VOLUME");
        assert_eq!(r.status, Status::Failed);
        assert!(r.message.contains("빠졌어요") && r.message.contains("지금 다시 하기"), "{}", r.message);
        assert_eq!(std::fs::read(&keep).unwrap(), b"OLDZIP");
        assert_eq!(std::fs::read(src.join("a.txt")).unwrap(), src_before);
        // 다른 새 경로에 파일을 만들지 않음
        assert!(!b.join("새글자").exists());

        // 저장 위치 읽기 전용
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ro = b.join("읽기전용");
            std::fs::create_dir_all(&ro).unwrap();
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
            let probe = ro.join("p");
            if std::fs::write(&probe, "x").is_err() {
                let mut s_ro = Schedule::new(26, src.clone(), ro.clone(), 0);
                s_ro.hour = 12;
                let r = run(&s_ro, t0, &tmp);
                assert_eq!(r.status, Status::Failed);
                assert!(r.message.contains("쓸 수 없어요") || r.message.contains("권한") || r.message.contains("읽기 전용"), "{}", r.message);
                assert_eq!(std::fs::read(&keep).unwrap(), b"OLDZIP");
                assert_eq!(std::fs::read(src.join("a.txt")).unwrap(), src_before);
            } else {
                let _ = std::fs::remove_file(&probe);
            }
            let _ = std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755));
        }

        // 같은 저장 위치에 예약 두 개: 둘 다 만들고, 예전 파일은 그대로
        let mut a = Schedule::new(27, src.clone(), dest.clone(), 0);
        a.hour = 12;
        a.name = "하나".into();
        let mut c = Schedule::new(28, src.clone(), dest.clone(), 0);
        c.hour = 12;
        c.name = "둘".into();
        let r1 = run(&a, t0, &tmp);
        let r2 = run(&c, t0, &tmp);
        assert_eq!(r1.status, Status::Normal, "{}", r1.message);
        assert_eq!(r2.status, Status::Normal, "{}", r2.message);
        assert_ne!(r1.output, r2.output);
        assert_eq!(std::fs::read(&keep).unwrap(), b"OLDZIP");
        assert_eq!(std::fs::read(src.join("a.txt")).unwrap(), src_before);

        // 아주 긴 경로 (이름 한 조각이 255바이트를 넘지 않게, 폴더를 깊게)
        let long = b.join("긴원본").join("가".repeat(40)).join("나".repeat(40));
        std::fs::create_dir_all(&long).unwrap();
        std::fs::write(long.join("a.txt"), b"L").unwrap();
        let long_dest = b.join("긴보관").join("다".repeat(40));
        std::fs::create_dir_all(&long_dest).unwrap();
        let mut s_long = Schedule::new(29, long.clone(), long_dest.clone(), 0);
        s_long.hour = 12;
        let r = run(&s_long, t0, &tmp);
        assert_eq!(r.status, Status::Normal, "{}", r.message);
        assert!(r.output.as_ref().is_some_and(|p| p.is_file()));
        assert_eq!(std::fs::read(long.join("a.txt")).unwrap(), b"L");

        // 리눅스: 파일 이름이 너무 길면 실패하고, 원본·예전 백업은 그대로, 이유는 한글
        #[cfg(not(windows))]
        {
            let too = b.join("가".repeat(80));
            std::fs::create_dir_all(&too).unwrap();
            std::fs::write(too.join("a.txt"), b"T").unwrap();
            let too_dest = b.join("긴이름보관");
            std::fs::create_dir_all(&too_dest).unwrap();
            let too_keep = too_dest.join("예전 백업.zip");
            std::fs::write(&too_keep, b"OLDZIP").unwrap();
            let mut s_too = Schedule::new(31, too.clone(), too_dest.clone(), 0);
            s_too.hour = 12;
            let r = run(&s_too, t0, &tmp);
            assert_eq!(r.status, Status::Failed, "{}", r.message);
            assert!(r.message.contains("너무 길") || r.message.contains("이름"), "{}", r.message);
            assert!(!r.message.contains("os error"), "생 운영체제 글이 나오면 안 됨: {}", r.message);
            assert_eq!(std::fs::read(too.join("a.txt")).unwrap(), b"T");
            assert_eq!(std::fs::read(&too_keep).unwrap(), b"OLDZIP");
            let left: Vec<_> = std::fs::read_dir(&too_dest).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            assert!(left.iter().all(|n| n == "예전 백업.zip" || crate::safemove::is_sibling_temp_name(n)), "최종 이름 반쪽 파일: {left:?}");
        }

        // 시각이 앞으로 많이 밀림(놓침) — 지금 실행은 되고 Late, 예전 백업 그대로
        let mut s_ok = Schedule::new(30, src.clone(), dest.clone(), 0);
        s_ok.hour = 12;
        let r = run(&s_ok, at(2026, 11, 25, 15, 0), &tmp);
        assert!(r.status == Status::Normal || r.status == Status::Late, "{}", r.message);
        assert_eq!(std::fs::read(&keep).unwrap(), b"OLDZIP");
        assert_eq!(std::fs::read(src.join("a.txt")).unwrap(), src_before);

        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[cfg(not(windows))]
    #[test]
    fn reason_of_drive_io_errors_are_plain_korean() {
        let e = std::io::Error::from_raw_os_error(5);
        let s = reason_of(&e);
        assert!(s.contains("드라이브를 읽을 수 없어요"), "{s}");
        assert!(!s.contains("os error"), "{s}");
        assert!(s.chars().count() < 80, "한두 줄: {s}");
    }


    #[test]
    fn volume_label_uses_drive_letter() {
        assert_eq!(crate::platform::volume_label(Path::new(r"E:\백업\사진")), "E:");
        assert_eq!(crate::platform::volume_label(Path::new(r"e:/x")), "E:");
        assert_eq!(crate::platform::volume_label(Path::new(r"\\nas\share\폴더")), r"\\nas\share");
    }

    #[test]
    fn drive_gone_reason_names_the_side_and_is_short() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        crate::i18n::set_lang("ko");
        let dest = PathBuf::from(r"E:\백업");
        let src = PathBuf::from(r"D:\사진");
        let m = drive_gone_message(None, Some(&dest), false, true).unwrap();
        assert!(m.contains("저장 위치") && m.contains("E:") && m.contains("지금 다시 하기"), "{m}");
        assert!(m.chars().count() < 80, "한두 줄: {m}");
        let m = drive_gone_message(Some(&src), None, true, false).unwrap();
        assert!(m.contains("원본") && m.contains("D:") && m.contains("지금 다시 하기"), "{m}");
        let m = drive_gone_message(Some(&src), Some(&dest), true, true).unwrap();
        assert!(m.contains("원본과 저장 위치") && m.contains("지금 다시 하기"), "{m}");
        let eio = std::io::Error::from_raw_os_error(if cfg!(windows) { 21 } else { 5 });
        assert!(is_drive_gone_io(&eio, std::slice::from_ref(&dest)));
        let msg = fail_reason_with_paths(&crate::error::Error::Io(eio), &[], &[dest]);
        assert!(msg.contains("저장 위치") && msg.contains("지금 다시 하기"), "{msg}");
    }

    #[test]
    fn retry_click_ok_debounces_same_id() {
        assert!(retry_click_ok(None, 1, 1000));
        assert!(!retry_click_ok(Some((1, 1000)), 1, 1500));
        assert!(retry_click_ok(Some((1, 1000)), 1, 2000));
        assert!(retry_click_ok(Some((1, 1000)), 2, 1100), "다른 예약은 바로 됨");
    }

    #[test]
    fn plan_retry_skips_when_locked_or_dest_gone() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험끼리 겹치지 않게
        let b = setup("retryplan");
        let dest = b.join("보관");
        std::fs::create_dir_all(&dest).unwrap();
        let lock = RunLock::take(41).unwrap();
        assert_eq!(plan_retry(41, std::slice::from_ref(&dest)), RetryPlan::Locked);
        drop(lock);
        assert_eq!(plan_retry(41, std::slice::from_ref(&dest)), RetryPlan::Run);
        let gone = b.join("옛글자").join("백업");
        std::env::set_var("HZ_FAKE_GONE_VOLUME", b.join("옛글자").to_string_lossy().as_ref());
        match plan_retry(42, std::slice::from_ref(&gone)) {
            RetryPlan::DestGone(m) => assert!(m.contains("빠졌어요") && m.contains("지금 다시 하기"), "{m}"),
            other => panic!("{other:?}"),
        }
        std::env::remove_var("HZ_FAKE_GONE_VOLUME");
        set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

}
