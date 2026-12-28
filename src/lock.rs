//! 「설정 잠금」: 암호로 고른 설정(또는 전체)을 잠금.
//! - 암호는 저장하지 않음: Argon2id(m=64MiB, t=3, p=1) 해시 + 무작위 소금(16바이트)만 settings-lock.txt 에.
//! - 비교는 상수 시간, 입력·해시 버퍼는 zeroize.
//! - 틀리면 기다리는 시간이 늘어남(settings-lock.fail 에 남아 다시 켜도 이어짐).
//! - 잠긴 설정·예약·즐겨찾기에 MAC 도장(seal). 손으로 고치거나 잠금 파일을 지우면 도장이 안 맞아 무효 처리.
//!   한계(도움말에도 씀): 같은 PC 계정의 권한으로 프로그램 코드를 읽고 도장까지 다시 만드는 사람은 막지 못함 —
//!   「실수·가벼운 변경 막기」용이지 관리자 정책이나 암호화가 아님.
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use zeroize::Zeroize;

pub const FILE: &str = "settings-lock.txt";
pub const FAIL_FILE: &str = "settings-lock.fail";

/// 잠글 수 있는 범위 (파일에 쓰는 이름)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Schedules,
    Bookmarks,
    Receipt,
    SetMove,
    Mode,
    Assoc,
    /// NAS·서버 폴더·USB 지우기 막기 (두 설정 줄이 같은 잠금 범위)
    NetDelete,
    /// 정리 찾기 세부 조정 (상세 모드)
    TidyTune,
    /// 상세 모드 「추가 세부 조정」
    ExpertTune,
}
pub const SCOPES: [Scope; 9] = [Scope::Schedules, Scope::Bookmarks, Scope::Receipt, Scope::SetMove, Scope::Mode, Scope::Assoc, Scope::NetDelete, Scope::TidyTune, Scope::ExpertTune];
impl Scope {
    pub fn key(self) -> &'static str {
        match self {
            Scope::Schedules => "schedules",
            Scope::Bookmarks => "bookmarks",
            Scope::Receipt => "receipt",
            Scope::SetMove => "setmove",
            Scope::Mode => "mode",
            Scope::Assoc => "assoc",
            Scope::NetDelete => "netdelete",
            Scope::TidyTune => "tidytune",
            Scope::ExpertTune => "expertune",
        }
    }
    pub fn from_key(k: &str) -> Option<Scope> {
        SCOPES.into_iter().find(|s| s.key() == k)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}
/// 실제로 쓰는 강도 (요청: m≈64MiB, t≥3)
pub const STRONG: Params = Params { m_kib: 64 * 1024, t: 3, p: 1 };

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    pub all: bool,
    pub scopes: Vec<Scope>,
    pub params: Params,
    pub salt: [u8; 16],
    pub hash: [u8; 32],
    /// 잠긴 데이터에 붙인 도장 (HMAC-SHA256, 키는 해시에서 유도)
    pub seal: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub enum SetError {
    Empty,
    TooShort,
    Mismatch,
    Hash,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 {
        return None;
    }
    let mut o = [0u8; N];
    for (i, c) in o.iter_mut().enumerate() {
        *c = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(o)
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    #[cfg(windows)]
    {
        let ok = crate::platform::hz_RtlGenRandom(b.as_mut_ptr(), N as u32);
        assert!(ok == 1, "system RNG failed");
    }
    #[cfg(not(windows))]
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).expect("system RNG failed");
    }
    b
}

pub fn hash_pw(pw: &[u8], salt: &[u8; 16], p: Params) -> Option<[u8; 32]> {
    use argon2::{Algorithm, Argon2, Params as AP, Version};
    let ap = AP::new(p.m_kib, p.t, p.p, Some(32)).ok()?;
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, ap).hash_password_into(pw, salt, &mut out).ok()?;
    Some(out)
}

/// 상수 시간 비교
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut d = 0u8;
    for (x, y) in a.iter().zip(b) {
        d |= x ^ y;
    }
    std::hint::black_box(d) == 0
}

impl Lock {
    /// 새 잠금: 암호 두 번. 입력 문자열은 호출한 쪽이 zeroize (여기서 만든 복사본은 지움)
    pub fn create(pw: &str, pw2: &str, all: bool, scopes: Vec<Scope>, params: Params) -> Result<Lock, SetError> {
        if pw.is_empty() {
            return Err(SetError::Empty);
        }
        if pw.chars().count() < 4 {
            return Err(SetError::TooShort);
        }
        if !ct_eq(pw.as_bytes(), pw2.as_bytes()) {
            return Err(SetError::Mismatch);
        }
        let salt = random::<16>();
        let hash = hash_pw(pw.as_bytes(), &salt, params).ok_or(SetError::Hash)?;
        Ok(Lock { all, scopes, params, salt, hash, seal: [0; 32] })
    }
    pub fn verify(&self, pw: &str) -> bool {
        let Some(mut h) = hash_pw(pw.as_bytes(), &self.salt, self.params) else { return false };
        let ok = ct_eq(&h, &self.hash);
        h.zeroize();
        ok
    }
    pub fn covers(&self, s: Scope) -> bool {
        self.all || self.scopes.contains(&s)
    }
    fn mac_key(&self) -> [u8; 32] {
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.hash).expect("hmac key");
        m.update(b"hamsooni-zip settings-lock seal v1");
        m.finalize().into_bytes().into()
    }
    pub fn mac(&self, data: &str) -> [u8; 32] {
        let mut k = self.mac_key();
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(&k).expect("hmac key");
        k.zeroize();
        m.update(self.scope_text().as_bytes());
        m.update(b"\n");
        m.update(data.as_bytes());
        m.finalize().into_bytes().into()
    }
    pub fn reseal(&mut self, data: &str) {
        self.seal = self.mac(data);
    }
    pub fn seal_ok(&self, data: &str) -> bool {
        ct_eq(&self.mac(data), &self.seal)
    }
    fn scope_text(&self) -> String {
        if self.all {
            "all".into()
        } else {
            self.scopes.iter().map(|s| s.key()).collect::<Vec<_>>().join(",")
        }
    }
    pub fn to_text(&self) -> String {
        format!(
            "v=1\nscopes={}\nkdf=argon2id\nm={}\nt={}\np={}\nsalt={}\nhash={}\nseal={}\n",
            self.scope_text(),
            self.params.m_kib,
            self.params.t,
            self.params.p,
            hex(&self.salt),
            hex(&self.hash),
            hex(&self.seal)
        )
    }
    pub fn parse(text: &str) -> Option<Lock> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let (mut all, mut scopes, mut p, mut salt, mut hash, mut seal) = (false, vec![], Params { m_kib: 0, t: 0, p: 0 }, None, None, None);
        let mut kdf = false;
        for l in text.lines() {
            let Some((k, v)) = l.trim().split_once('=') else { continue };
            match k {
                "scopes" if v == "all" => all = true,
                "scopes" => scopes = v.split(',').filter_map(Scope::from_key).collect(),
                "kdf" => kdf = v == "argon2id",
                "m" => p.m_kib = v.parse().ok()?,
                "t" => p.t = v.parse().ok()?,
                "p" => p.p = v.parse().ok()?,
                "salt" => salt = unhex::<16>(v),
                "hash" => hash = unhex::<32>(v),
                "seal" => seal = unhex::<32>(v),
                _ => {}
            }
        }
        // 약하게 바꿔 쓴 파일은 받지 않음 (강도를 낮춰 빨리 맞혀 보는 것 막기)
        if !kdf || p.m_kib < 8 * 1024 || p.t < 1 || p.p < 1 || p.p > 16 || (!all && scopes.is_empty()) {
            return None;
        }
        Some(Lock { all, scopes, params: p, salt: salt?, hash: hash?, seal: seal? })
    }
}

// ---- 파일 ----
fn write_atomic(p: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, p).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}
fn dir() -> PathBuf {
    crate::schedule::dir()
}
pub fn path() -> PathBuf {
    dir().join(FILE)
}
/// 잠금 기록 상태: 없음 / 있음 / 있는데 읽을 수 없음(망가짐 → 잠긴 것으로 취급, 암호로 풀 수 없으니 초기화만)
#[derive(Debug, PartialEq, Eq)]
pub enum Loaded {
    None,
    Locked(Lock),
    Broken,
}
pub fn load() -> Loaded {
    match std::fs::read_to_string(path()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Loaded::None,
        Err(_) => Loaded::Broken,
        Ok(t) => Lock::parse(&t).map(Loaded::Locked).unwrap_or(Loaded::Broken),
    }
}
pub fn save(l: &Lock) -> std::io::Result<()> {
    write_atomic(&path(), l.to_text().as_bytes())
}
pub fn remove() -> std::io::Result<()> {
    let p = dir().join(FAIL_FILE);
    let _ = std::fs::remove_file(&p);
    fail_mem_clear(&p);
    match std::fs::remove_file(path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// ---- 틀린 횟수에 따른 기다림 (다시 켜도 이어짐) ----
/// 3번째까지는 바로, 그 뒤 5초·10초·20초… 최대 15분
pub fn wait_for(fails: u32) -> i64 {
    if fails < 3 {
        0
    } else {
        (5i64 << (fails - 3).min(10)).min(15 * 60)
    }
}
fn fail_mem() -> std::sync::MutexGuard<'static, HashMap<PathBuf, (u32, i64)>> {
    static M: OnceLock<Mutex<HashMap<PathBuf, (u32, i64)>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner())
}
fn fail_mem_clear(p: &Path) {
    fail_mem().remove(p);
}
fn fail_from_disk(p: &Path) -> (u32, i64) {
    let t = std::fs::read_to_string(p).unwrap_or_default();
    let mut it = t.split_whitespace();
    (it.next().and_then(|v| v.parse().ok()).unwrap_or(0), it.next().and_then(|v| v.parse().ok()).unwrap_or(0))
}
pub fn fails() -> (u32, i64) {
    let p = dir().join(FAIL_FILE);
    let disk = fail_from_disk(&p);
    match fail_mem().get(&p).copied() {
        Some(mem) if mem.0 > disk.0 => mem,
        _ => disk,
    }
}
/// 지금 더 기다려야 하는 초 (0이면 시도 가능)
pub fn must_wait(now: i64) -> i64 {
    let (n, at) = fails();
    // 시계를 뒤로 돌려 기다림을 피하는 것 막기: 기록보다 이른 시각이면 기록 시각으로 봄
    let now = now.max(at);
    (at + wait_for(n) - now).max(0)
}
/// 암호 확인 (기다림·기록 포함). Err(초) = 아직 기다려야 함
pub fn try_unlock(l: &Lock, pw: &str, now: i64) -> Result<bool, i64> {
    let w = must_wait(now);
    if w > 0 {
        return Err(w);
    }
    let ok = l.verify(pw);
    let p = dir().join(FAIL_FILE);
    if ok {
        let _ = std::fs::remove_file(&p);
        fail_mem_clear(&p);
    } else {
        let (n, _) = fails();
        let next = (n + 1, now);
        if write_atomic(&p, format!("{} {}\n", next.0, next.1).as_bytes()).is_ok() {
            fail_mem_clear(&p);
        } else {
            fail_mem().insert(p, next);
        }
    }
    Ok(ok)
}

// ---- 도장 대상: 잠긴 설정 줄 + 예약 목록 ----
fn settings_file() -> PathBuf {
    #[cfg(test)]
    return dir().join("settings.txt");
    #[allow(unreachable_code)]
    crate::settings::Settings::path()
}
const SEALED_KEYS: &[&str] = &[
    "mode", "receipt", "save_folder", "save_default", "locked",
    "tidy_net_delete_block", "tidy_usb_delete_block", "tidy_depth", "tidy_max", "tidy_net_pace", "tidy_timeout",
    "open_with", "open_with_last", "compress_threads", "trash_after_extract",
    "verify_after_compress", "pw_confirm", "send_split_mb", "open_after_extract",
    "expert_sevenz_mem_mb", "expert_confirm_big_gb", "expert_confirm_many",
    "expert_notify_min_s", "expert_preview_windows", "expert_sched_ok_notify",
    "expert_video_thumb_mb", "expert_video_thumb_s", "expert_doc_preview",
];
pub fn is_sealed_key(k: &str) -> bool {
    SEALED_KEYS.contains(&k)
}
/// 설정 글과 예약 글에서 도장 찍을 부분만 (줄 순서 그대로)
pub fn protected_text(settings_text: &str, schedules_text: &str) -> String {
    let s = settings_text.strip_prefix('\u{feff}').unwrap_or(settings_text);
    let mut t: String = s.lines().map(str::trim).filter(|l| l.split_once('=').is_some_and(|(k, _)| SEALED_KEYS.contains(&k.trim()))).map(|l| format!("{l}\n")).collect();
    t.push_str("--\n");
    // 예약은 다시 읽어 정규화 (표시 줄·BOM·빈 줄 차이는 무시)
    t.push_str(&crate::schedule::to_text(&crate::schedule::parse(schedules_text)));
    t
}
fn read_settings_text() -> String {
    // 다른 창이 설정을 저장하는 순간 읽기에 실패하면 빈 글로 도장을 비교해 거짓 「변조」가 되므로 짧게 다시 해 본다
    crate::settings::read_with_retry(|| std::fs::read_to_string(settings_file())).unwrap_or_default()
}
fn disk_text() -> String {
    let s = read_settings_text();
    let sc = std::fs::read_to_string(dir().join("schedules.txt")).unwrap_or_default();
    protected_text(&s, &sc)
}
fn disk_marked() -> bool {
    let s = read_settings_text();
    let sc = std::fs::read_to_string(dir().join("schedules.txt")).unwrap_or_default();
    s.lines().chain(sc.lines()).any(|l| l.trim() == "locked=1")
}
/// 잠금이 있으면 지금 디스크 내용으로 도장을 다시 찍음 (잠금을 푼 상태에서 바꾼 뒤에만 불림 — 잠긴 동안은 화면이 바꾸지 못함)
pub fn reseal_disk() {
    if let Loaded::Locked(mut l) = load() {
        let d = disk_text();
        if !l.seal_ok(&d) {
            l.reseal(&d);
            let _ = save(&l);
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    /// 잠금 없음
    NoLock,
    /// 잠금 있고 도장 맞음
    Ok,
    /// 잠금 기록이 지워짐(표시만 남음)
    Missing,
    /// 잠금 기록을 읽을 수 없음
    Broken,
    /// 잠긴 내용이 바깥에서 바뀜
    Changed,
}
pub fn check_disk() -> Check {
    match load() {
        Loaded::None if disk_marked() => Check::Missing,
        Loaded::None => Check::NoLock,
        Loaded::Broken => Check::Broken,
        Loaded::Locked(l) if l.seal_ok(&disk_text()) => Check::Ok,
        Loaded::Locked(_) => Check::Changed,
    }
}
/// 도장이 안 맞을 때(또는 암호를 잊어 초기화할 때): 예약 압축(작업 포함)과 저장 위치 즐겨찾기를 지우고 잠금을 없앰.
/// 돌려줌: 지운 예약 작업 수, 지우지 못한 작업 이름
pub fn invalidate() -> (usize, Vec<String>) {
    let (n, bad) = crate::schedule::remove_all();
    let p = settings_file();
    if let Ok(t) = std::fs::read_to_string(&p) {
        let old = crate::settings::Settings::parse(&t);
        let s = crate::settings::Settings {
            first_run_done: old.first_run_done,
            idea_pane: old.idea_pane,
            mail: old.mail,
            theme: old.theme,
            brightness: old.brightness,
            clock_pref: old.clock_pref,
            lang: old.lang,
            font_size: old.font_size,
            keep_mac_files: old.keep_mac_files,
            zip_method: old.zip_method,
            level: old.level,
            clean_info: old.clean_info,
            clean_items: old.clean_items,
            result_details: old.result_details,
            fast: old.fast,
            keep_compressed: old.keep_compressed,
            quickzip_close: old.quickzip_close,
            preview_pane: old.preview_pane,
            cute_tone: old.cute_tone,
            name_suggest: old.name_suggest,
            name_date: old.name_date,
            icon_toolbar: old.icon_toolbar,
            newhome: old.newhome,
            sched_ok_notify: old.sched_ok_notify,
            sched_ok_notify_asked: old.sched_ok_notify_asked,
            ..crate::settings::Settings::default()
        };
        if write_atomic(&p, s.to_text().as_bytes()).is_err() {
            // 다음 실행에서 다시 시도
        }
    }
    let _ = remove();
    (n, bad)
}
/// 잠금을 새로 걸기: 표시 줄을 쓰고 도장 찍기 (설정 파일의 locked=1 은 부른 쪽이 settings 에 넣어 저장한 뒤 부름)
pub fn install(mut l: Lock) -> std::io::Result<()> {
    save(&l)?;
    // 예약 목록에 표시 줄 넣기 (다시 저장)
    let list = crate::schedule::load();
    if !list.is_empty() {
        let _ = crate::schedule::save(&list);
    }
    l.reseal(&disk_text());
    save(&l)
}

/// 잠금이 이 범위를 막는가 (기록이 망가졌으면 모두 막음)
pub fn scope_locked(sc: Scope) -> bool {
    match load() {
        Loaded::None => false,
        Loaded::Broken => true,
        Loaded::Locked(l) => l.covers(sc),
    }
}
/// 명령줄에서 막혔을 때 쓰는 한 줄 (영어 고정 — 스크립트용)
pub fn cli_refusal(sc: Scope) -> String {
    format!("LOCKED settings lock covers '{}'. Unlock it in the app (Settings > Settings lock), or reset the app if the password is lost.", sc.key())
}
static INVALIDATED: std::sync::Mutex<Option<(Check, usize)>> = std::sync::Mutex::new(None);
/// 프로그램을 켤 때 (창·명령줄·예약 실행 모두): 도장이 안 맞으면 무효 처리. 무효 처리했으면 Some(이유, 지운 작업 수)
pub fn enforce_startup() -> Option<(Check, usize)> {
    crate::settings::note_broken_if_needed();
    let c = check_disk();
    if matches!(c, Check::Missing | Check::Broken | Check::Changed) {
        let (n, _) = invalidate();
        let r = (c, n);
        *INVALIDATED.lock().unwrap_or_else(|e| e.into_inner()) = Some((match r.0 { Check::Missing => Check::Missing, Check::Broken => Check::Broken, _ => Check::Changed }, n));
        return Some(r);
    }
    None
}
/// 창이 켜질 때 한 번 꺼내 알림으로 보여 줌
pub fn take_invalidated() -> Option<(Check, usize)> {
    INVALIDATED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[cfg(test)]
mod tests {
    use super::*;
    const FAST: Params = Params { m_kib: 8 * 1024, t: 1, p: 1 };

    #[test]
    fn create_verify_round_trip_and_weak_files_refused() {
        assert_eq!(Lock::create("", "", true, vec![], FAST), Err(SetError::Empty));
        assert_eq!(Lock::create("abc", "abc", true, vec![], FAST), Err(SetError::TooShort));
        assert_eq!(Lock::create("햄순이1234", "햄순이1235", true, vec![], FAST), Err(SetError::Mismatch));
        let mut l = Lock::create("햄순이1234", "햄순이1234", false, vec![Scope::Schedules, Scope::SetMove], FAST).unwrap();
        assert!(l.verify("햄순이1234") && !l.verify("햄순이123") && !l.verify(""));
        assert!(l.covers(Scope::SetMove) && !l.covers(Scope::Mode));
        l.reseal("data");
        let txt = l.to_text();
        assert!(!txt.contains("햄순이") && txt.contains("kdf=argon2id"), "암호는 파일에 없음");
        let back = Lock::parse(&txt).unwrap();
        assert_eq!(back, l);
        assert!(back.verify("햄순이1234"));
        // 소금이 매번 달라 같은 암호도 해시가 다름
        let l2 = Lock::create("햄순이1234", "햄순이1234", true, vec![], FAST).unwrap();
        assert_ne!(l2.salt, l.salt);
        assert_ne!(l2.hash, l.hash);
        // 강도를 낮춰 쓴 파일, 범위가 빈 파일은 망가진 것으로
        assert!(Lock::parse(&txt.replace("m=8192", "m=8")).is_none());
        assert!(Lock::parse(&txt.replace("scopes=schedules,setmove", "scopes=")).is_none());
        assert!(Lock::parse(&txt.replace("kdf=argon2id", "kdf=none")).is_none());
        assert_eq!(STRONG, Params { m_kib: 65536, t: 3, p: 1 });
    }

    #[test]
    fn seal_detects_changes() {
        let mut l = Lock::create("pass1234", "pass1234", true, vec![], FAST).unwrap();
        l.reseal("mode=normal\nfolder=a");
        assert!(l.seal_ok("mode=normal\nfolder=a"));
        assert!(!l.seal_ok("mode=expert\nfolder=a"));
        // 범위를 넓혀/좁혀 쓴 파일도 도장이 안 맞음
        let mut l2 = Lock::parse(&l.to_text().replace("scopes=all", "scopes=receipt")).unwrap();
        assert!(!l2.seal_ok("mode=normal\nfolder=a"));
        l2.all = true;
        assert!(l2.seal_ok("mode=normal\nfolder=a"));
        assert!(ct_eq(b"abc", b"abc") && !ct_eq(b"abc", b"abd") && !ct_eq(b"ab", b"abc"));
    }

    #[test]
    fn backoff_persists_and_grows() {
        let b = std::env::temp_dir().join(format!("hz-lock-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        crate::schedule::set_test_dir(Some(b.clone()));
        assert_eq!((wait_for(0), wait_for(2), wait_for(3), wait_for(4), wait_for(30)), (0, 0, 5, 10, 900));
        let mut l = Lock::create("pass1234", "pass1234", true, vec![], FAST).unwrap();
        l.reseal("x");
        save(&l).unwrap();
        let Loaded::Locked(l) = load() else { panic!() };
        let now = 1_000_000;
        for _ in 0..3 {
            assert_eq!(try_unlock(&l, "wrong", now), Ok(false));
        }
        assert_eq!(fails().0, 3);
        // 바로 다시: 기다려야 함 (맞는 암호라도)
        assert_eq!(try_unlock(&l, "pass1234", now + 1), Err(4));
        // 시계를 뒤로 돌려도 안 줄어듦
        assert_eq!(must_wait(now - 10_000), 5);
        assert_eq!(try_unlock(&l, "pass1234", now + 5), Ok(true));
        assert_eq!(fails().0, 0, "맞히면 초기화");
        // 망가진 파일 → Broken (풀 수 없음)
        std::fs::write(path(), "v=1\nkdf=argon2id\n").unwrap();
        assert_eq!(load(), Loaded::Broken);
        remove().unwrap();
        assert_eq!(load(), Loaded::None);
        crate::schedule::set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn seal_on_disk_missing_changed_invalidate() {
        let b = std::env::temp_dir().join(format!("hz-lock-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        crate::schedule::set_test_dir(Some(b.clone()));
        let sf = b.join("settings.txt");
        let mut st = crate::settings::Settings::default();
        st.save_folders = vec![crate::savedest::Folder { name: "USB".into(), path: b.join("usb") }];
        st.locked = true;
        std::fs::write(&sf, st.to_text()).unwrap();
        let sc = crate::schedule::Schedule::new(1, b.join("src"), b.join("usb"), 0);
        crate::schedule::save(std::slice::from_ref(&sc)).unwrap();
        assert_eq!(check_disk(), Check::Missing, "표시만 있고 잠금 기록 없음");
        let l = Lock::create("pass1234", "pass1234", false, vec![Scope::Bookmarks], FAST).unwrap();
        install(l).unwrap();
        assert!(std::fs::read_to_string(b.join("schedules.txt")).unwrap().starts_with("locked=1"));
        assert_eq!(check_disk(), Check::Ok);
        // 잠긴 줄이 아닌 것(글꼴 크기)은 바꿔도 괜찮음
        std::fs::write(&sf, format!("{}font_size=2\n", st.to_text())).unwrap();
        assert_eq!(check_disk(), Check::Ok);
        // 즐겨찾기를 손으로 고치면 Changed
        std::fs::write(&sf, st.to_text().replace("USB", "NAS")).unwrap();
        assert_eq!(check_disk(), Check::Changed);
        std::fs::write(&sf, st.to_text()).unwrap();
        assert_eq!(check_disk(), Check::Ok);
        // 예약을 손으로 고쳐도 Changed, 앱의 저장(sch::save)은 도장을 다시 찍음
        let t = std::fs::read_to_string(b.join("schedules.txt")).unwrap();
        std::fs::write(b.join("schedules.txt"), t.replace("keep=7", "keep=1")).unwrap();
        assert_eq!(check_disk(), Check::Changed);
        crate::schedule::save(std::slice::from_ref(&sc)).unwrap();
        assert_eq!(check_disk(), Check::Ok);
        // 잠금 기록을 지우면 Missing → 무효 처리: 즐겨찾기·예약 지움, 표시 없앰
        std::fs::remove_file(path()).unwrap();
        assert_eq!(check_disk(), Check::Missing);
        invalidate();
        let after = crate::settings::Settings::parse(&std::fs::read_to_string(&sf).unwrap());
        assert!(after.save_folders.is_empty() && !after.locked);
        assert!(crate::schedule::load().is_empty());
        assert_eq!(check_disk(), Check::NoLock);
        crate::schedule::set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    #[cfg(not(feature = "store"))]
    fn cli_refuses_assoc_when_locked_and_broken_locks_all() {
        let b = std::env::temp_dir().join(format!("hz-lock-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        crate::schedule::set_test_dir(Some(b.clone()));
        let mut l = Lock::create("pass1234", "pass1234", false, vec![Scope::Assoc], FAST).unwrap();
        l.reseal("");
        save(&l).unwrap();
        assert!(scope_locked(Scope::Assoc) && !scope_locked(Scope::Schedules));
        let argv: Vec<std::ffi::OsString> = ["desktop", "assoc", "on"].iter().map(Into::into).collect();
        assert_eq!(crate::cli::run(argv), 3, "잠긴 연결 바꾸기는 명령줄에서도 거절");
        assert!(cli_refusal(Scope::Assoc).contains("assoc"));
        std::fs::write(path(), "garbage").unwrap();
        assert!(scope_locked(Scope::Schedules), "망가진 기록은 모두 잠김");
        assert_eq!(check_disk(), Check::Broken);
        crate::schedule::set_test_dir(None);
        let _ = std::fs::remove_dir_all(&b);
    }

    /// 윈도우 시험용 잠금 파일 만들기: HZ_LOCK_FIXTURE=<폴더> cargo test --release make_lock_fixture -- --ignored
    #[test]
    #[ignore]
    fn make_lock_fixture() {
        let Some(d) = std::env::var_os("HZ_LOCK_FIXTURE") else { return };
        let l = Lock::create("test-1234", "test-1234", false, vec![Scope::Assoc, Scope::Schedules], STRONG).unwrap();
        let mut l = l;
        l.reseal(&protected_text("", ""));
        std::fs::write(std::path::Path::new(&d).join(FILE), l.to_text()).unwrap();
    }
}
