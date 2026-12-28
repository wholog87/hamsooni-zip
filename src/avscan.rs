//! xx: 「악성코드 검사」 — 이 PC 에 설치된 백신에게 윈도우 AMSI 로 압축 파일 속 파일을 하나씩 보여 준다.
//! - 디스크에 풀지 않는다: extract 의 tap 으로 메모리에서 흘려 받아 AmsiScanBuffer 에 넘긴다.
//! - 네트워크를 쓰지 않는다 (판정은 설치된 백신이 한다. 백신이 클라우드를 쓰는지는 그 백신의 설정).
//! - 큰 파일은 WINDOW 크기로 나눠 같은 세션으로 보내고, 경계에 걸친 내용도 보이게 OVERLAP 만큼 겹친다.
//! - 결과는 파일마다: 깨끗함 / 탐지됨 / 관리자가 막음 / 건너뜀(암호·너무 큼·링크·읽지 못함).
//! - AMSI 는 위협 이름을 돌려주지 않는다. 그래서 「어느 백신이 검사했는지」(AMSI 공급자 이름)만 보여 준다.
use crate::error::{Error, Result};
use crate::extract::{extract_listing, ExtractOptions, TapSink};
use crate::model::{Control, EntryKind, SIZE_UNKNOWN};
use crate::open::ArchiveListing;
use crate::secret::Secret;
use crate::tempdir::TempRoot;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// 한 번에 백신에 보내는 크기
pub const WINDOW: usize = 8 << 20;
/// 앞 조각 끝을 이만큼 다시 붙여 보냄 (경계에 걸친 내용)
pub const OVERLAP: usize = 64 << 10;
/// 이보다 큰 파일은 건너뜀 (목록에 적힌 크기 기준) — 8: 아래 [`max_entry`] 로 RAM 에 맞춰 더 줄 수 있음
pub const MAX_ENTRY: u64 = 4 << 30;

/// 8: 백신 검사 한 파일 상한 = min(전체 RAM/4, 4GB). RAM 을 모르면 4GB
pub fn max_entry() -> u64 {
    max_entry_for(crate::diag::sys::ram_now().0)
}

fn max_entry_for(ram: Option<u64>) -> u64 {
    ram.map_or(MAX_ENTRY, |r| (r / 4).clamp(64 << 20, MAX_ENTRY))
}

/// 화면용 상한 (「1.9GB」·「4GB」처럼)
fn max_entry_text() -> String {
    let m = max_entry();
    if m >= 1 << 30 {
        let g = m as f64 / (1u64 << 30) as f64;
        // 숫자·단위는 화면 언어대로
        if (g - g.round()).abs() < 0.05 { crate::model::unit_label(g.round() as u64, 3) } else { format!("{} {}", crate::model::local_number(g, 1), crate::model::size_unit(3)) }
    } else {
        crate::model::unit_label(m >> 20, 2)
    }
}

/// 백신 한 번의 판정
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Clean,
    Detected,
    /// 관리자 정책이 막음 (AMSI_RESULT_BLOCKED_BY_ADMIN)
    Blocked,
}

/// 백신 (윈도우에선 AMSI, 시험에선 가짜)
pub trait Engine: Send + Sync {
    /// 검사한 백신 이름 (모르면 빈 글자)
    fn name(&self) -> String;
    fn open_session(&self) -> u64;
    fn close_session(&self, s: u64);
    fn scan(&self, data: &[u8], name: &str, session: u64) -> std::result::Result<Verdict, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    /// 암호가 걸려 있고 암호가 없음
    Encrypted,
    /// MAX_ENTRY 보다 큼
    TooBig,
    /// 링크
    Link,
    /// 장치·파이프 같은 특수 파일
    Special,
    /// 망가졌거나 읽지 못함 (까닭)
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Clean,
    Detected,
    Blocked,
    Skipped(Skip),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub path: String,
    pub size: u64,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub items: Vec<Item>,
    /// 검사한 백신 이름
    pub engine: String,
    pub bytes: u64,
    /// 사용자가 멈춤 (그때까지의 결과만)
    pub cancelled: bool,
}

impl Report {
    pub fn count(&self, f: impl Fn(&Outcome) -> bool) -> usize {
        self.items.iter().filter(|i| f(&i.outcome)).count()
    }
    pub fn detected(&self) -> usize {
        self.count(|o| matches!(o, Outcome::Detected | Outcome::Blocked))
    }
    pub fn clean(&self) -> usize {
        self.count(|o| *o == Outcome::Clean)
    }
    pub fn skipped(&self) -> usize {
        self.count(|o| matches!(o, Outcome::Skipped(_)))
    }
}

/// 항목 하나 검사 중 상태
struct Run {
    session: u64,
    buf: Vec<u8>,
    /// 지금까지 보낸 조각 수 (겹침 계산용)
    sent: usize,
    verdict: Option<Verdict>,
    error: Option<String>,
}

struct Tap {
    engine: Arc<dyn Engine>,
    run: Mutex<HashMap<String, Run>>,
    done: Mutex<HashMap<String, std::result::Result<Verdict, String>>>,
    bytes: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for Tap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("avscan::Tap")
    }
}

impl Tap {
    /// buf 를 보낸다. 탐지되면 그 뒤는 보내지 않음. 끝이 아니면 OVERLAP 만큼 남김
    fn flush(&self, name: &str, r: &mut Run, last: bool) {
        if r.verdict.is_some_and(|v| v != Verdict::Clean) || r.error.is_some() {
            r.buf.clear();
            return;
        }
        if r.buf.is_empty() || (!last && r.buf.len() <= OVERLAP && r.sent > 0) {
            return;
        }
        match self.engine.scan(&r.buf, name, r.session) {
            Ok(v) => {
                if v != Verdict::Clean || r.verdict.is_none() {
                    r.verdict = Some(v);
                }
            }
            Err(e) => r.error = Some(e),
        }
        r.sent += 1;
        if last {
            r.buf.clear();
        } else {
            let keep = r.buf.len().min(OVERLAP);
            let cut = r.buf.len() - keep;
            r.buf.drain(..cut);
        }
    }
}

impl TapSink for Tap {
    fn begin(&self, name: &str, _size: u64) {
        let run = Run { session: self.engine.open_session(), buf: Vec::new(), sent: 0, verdict: None, error: None };
        self.run.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), run);
    }
    fn data(&self, name: &str, data: &[u8]) -> Result<()> {
        self.bytes.fetch_add(data.len() as u64, std::sync::atomic::Ordering::Relaxed);
        // 이 항목 상태를 꺼내서(잠금 밖에서 검사) 다시 넣음 — 한 항목은 한 일꾼만 부른다
        let Some(mut r) = self.run.lock().unwrap_or_else(|e| e.into_inner()).remove(name) else { return Ok(()) };
        let mut rest = data;
        while !rest.is_empty() {
            let room = WINDOW.saturating_sub(r.buf.len()).max(1);
            let take = room.min(rest.len());
            if r.verdict.is_none_or(|v| v == Verdict::Clean) && r.error.is_none() {
                r.buf.extend_from_slice(&rest[..take]);
            }
            rest = &rest[take..];
            if r.buf.len() >= WINDOW {
                self.flush(name, &mut r, false);
            }
        }
        self.run.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), r);
        Ok(())
    }
    fn end(&self, name: &str) -> Result<()> {
        let Some(mut r) = self.run.lock().unwrap_or_else(|e| e.into_inner()).remove(name) else { return Ok(()) };
        if r.sent == 0 && r.buf.is_empty() {
            r.verdict = Some(Verdict::Clean); // 빈 파일
        } else {
            self.flush(name, &mut r, true);
        }
        self.engine.close_session(r.session);
        let v = match (r.verdict, r.error) {
            (Some(v), _) if v != Verdict::Clean => Ok(v),
            (_, Some(e)) => Err(e),
            (Some(v), None) => Ok(v),
            (None, None) => Ok(Verdict::Clean),
        };
        self.done.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), v);
        Ok(())
    }
}

/// 열어 둔 압축 파일(고른 항목만, None 이면 모두)을 검사. 암호가 없으면 암호 걸린 항목은 건너뜀
pub fn scan_listing(l: &ArchiveListing, select: Option<&[String]>, pw: Option<&Secret>, engine: Arc<dyn Engine>, ctl: &Control, tmp: &TempRoot) -> Result<Report> {
    let mut items: Vec<Item> = Vec::new();
    let mut want: Vec<String> = Vec::new();
    let in_sel = |p: &str| select.is_none_or(|s| s.iter().any(|x| x == p || p.starts_with(&format!("{x}/"))));
    let pw = pw.or(l.password.as_ref());
    for e in &l.entries {
        if e.kind == EntryKind::Dir || !in_sel(&e.path) {
            continue;
        }
        let skip = if matches!(e.kind, EntryKind::Symlink | EntryKind::HardLink) {
            Some(Skip::Link)
        } else if e.kind.is_unextracted() {
            Some(Skip::Special)
        } else if e.encrypted && pw.is_none() {
            Some(Skip::Encrypted)
        } else if e.size != SIZE_UNKNOWN && e.size > max_entry() {
            Some(Skip::TooBig)
        } else {
            None
        };
        match skip {
            Some(s) => items.push(Item { path: e.path.clone(), size: e.size, outcome: Outcome::Skipped(s) }),
            None => want.push(e.path.clone()),
        }
    }
    let tap = Arc::new(Tap { engine: engine.clone(), run: Mutex::new(HashMap::new()), done: Mutex::new(HashMap::new()), bytes: Default::default() });
    let mut cancelled = false;
    if !want.is_empty() {
        let mut xo = ExtractOptions { test_only: true, skip_damaged: true, select: Some(want.clone()), password: pw.cloned(), tap: Some(tap.clone()), ..Default::default() };
        xo.limits.allow_big = true;
        xo.limits.allow_ratio = true;
        xo.limits.allow_many = true;
        match extract_listing(l, &std::env::temp_dir(), &xo, ctl, tmp) {
            Ok(_) => {}
            Err(Error::Cancelled) => cancelled = true,
            Err(e @ (Error::PasswordRequired | Error::WrongPassword)) => return Err(e),
            Err(e) if tap.done.lock().unwrap_or_else(|x| x.into_inner()).is_empty() => return Err(e),
            Err(_) => {} // 일부는 검사함: 나머지는 '읽지 못함'
        }
    }
    // 끝나지 않은 세션 닫기 (망가져서 중간에 멈춘 항목)
    for (_, r) in tap.run.lock().unwrap_or_else(|e| e.into_inner()).drain() {
        engine.close_session(r.session);
    }
    let done = std::mem::take(&mut *tap.done.lock().unwrap_or_else(|e| e.into_inner()));
    let sizes: HashMap<&str, u64> = l.entries.iter().map(|e| (e.path.as_str(), e.size)).collect();
    for p in want {
        let outcome = match done.get(&p) {
            Some(Ok(Verdict::Clean)) => Outcome::Clean,
            Some(Ok(Verdict::Detected)) => Outcome::Detected,
            Some(Ok(Verdict::Blocked)) => Outcome::Blocked,
            Some(Err(e)) => Outcome::Skipped(Skip::Failed(e.clone())),
            None if cancelled => continue,
            None => Outcome::Skipped(Skip::Failed(crate::t!("손상돼서 읽지 못했어요").into())),
        };
        let size = sizes.get(p.as_str()).copied().unwrap_or(0);
        items.push(Item { path: p, size, outcome });
    }
    items.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Report { items, engine: engine.name(), bytes: tap.bytes.load(std::sync::atomic::Ordering::Relaxed), cancelled })
}

/// 결과 목록 글 (복사용): 「결과\t이름」 한 줄씩
/// AMSI 공급자 등록 이름을 사람이 아는 이름으로 (예: 「Windows Defender IOfficeAntiVirus implementation」 → 「Microsoft Defender」).
/// 모르는 백신은 등록 이름에서 기술 꼬리말(IOfficeAntiVirus implementation, AMSI Provider 등)만 떼고, 비어 있으면 CLSID.
pub fn friendly_provider(clsid: &str, reg_name: &str) -> String {
    const DEFENDER: &str = "{2781761E-28E0-4109-99FE-B9D127C57AFE}";
    let n = reg_name.trim();
    let lower = n.to_ascii_lowercase();
    if clsid.eq_ignore_ascii_case(DEFENDER) || lower.contains("windows defender") || lower.contains("microsoft defender") {
        return "Microsoft Defender".into();
    }
    let mut out = n.to_string();
    for tail in ["IOfficeAntiVirus implementation", "IAntimalwareProvider implementation", "AMSI Provider", "AMSI provider", "Antimalware Scan Interface Provider", "AmsiProvider"] {
        if let Some(i) = out.to_ascii_lowercase().find(&tail.to_ascii_lowercase()) {
            out.truncate(i);
        }
    }
    let out = out.trim().trim_end_matches(['-', ',', '(', ':']).trim().to_string();
    if out.is_empty() { clsid.to_string() } else { out }
}

pub fn report_text(r: &Report) -> String {
    let mut t = String::new();
    for i in &r.items {
        t.push_str(&outcome_text(&i.outcome));
        t.push('\t');
        t.push_str(&i.path);
        t.push('\n');
    }
    t
}

pub fn outcome_text(o: &Outcome) -> String {
    match o {
        Outcome::Clean => crate::t!("깨끗해요").into(),
        Outcome::Detected => crate::t!("⚠ 백신이 위험하다고 판단했어요").into(),
        Outcome::Blocked => crate::t!("⚠ 관리자 설정으로 막힌 내용이에요").into(),
        Outcome::Skipped(Skip::Encrypted) => crate::t!("건너뜀: 암호가 걸려 있어요").into(),
        Outcome::Skipped(Skip::TooBig) => crate::t!("건너뜀: 너무 커요 ({a0} 넘음)", a0 = max_entry_text()),
        Outcome::Skipped(Skip::Link) => crate::t!("건너뜀: 링크예요").into(),
        Outcome::Skipped(Skip::Special) => crate::t!("건너뜀: 장치·파이프 같은 특수 파일이에요").into(),
        Outcome::Skipped(Skip::Failed(e)) => crate::t!("건너뜀: {a0}", a0 = e),
    }
}

/// 이 PC 의 AMSI. 쓸 수 없으면 까닭 (쉬운 말)
pub fn amsi() -> std::result::Result<Arc<dyn Engine>, String> {
    #[cfg(windows)]
    {
        win::Amsi::new().map(|a| Arc::new(a) as Arc<dyn Engine>)
    }
    #[cfg(not(windows))]
    {
        Err(crate::t!("이 PC 에서는 백신 검사(AMSI)를 쓸 수 없어요. 윈도우 10 이상에서만 돼요").into())
    }
}

#[cfg(windows)]
mod win {
    use super::{Engine, Verdict};
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

    type Init = unsafe extern "system" fn(*const u16, *mut *mut c_void) -> i32;
    type Uninit = unsafe extern "system" fn(*mut c_void);
    type Open = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
    type Close = unsafe extern "system" fn(*mut c_void, *mut c_void);
    type Scan = unsafe extern "system" fn(*mut c_void, *const c_void, u32, *const u16, *mut c_void, *mut i32) -> i32;

    pub struct Amsi {
        ctx: *mut c_void,
        uninit: Uninit,
        open: Open,
        close: Close,
        scan: Scan,
        lock: std::sync::Mutex<()>,
        name: String,
    }
    // SAFETY: AMSI 문맥은 여러 스레드에서 써도 된다고 문서에 있지만, 그래도 검사 호출은 잠금으로 하나씩
    unsafe impl Send for Amsi {}
    unsafe impl Sync for Amsi {}

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// AMSI 공급자(백신) 이름들: HKLM\SOFTWARE\Microsoft\AMSI\Providers\{CLSID} → CLSID 기본값
    fn providers() -> Vec<String> {
        let hklm = crate::desktop::HKLM;
        let mut out = vec![];
        for id in crate::desktop::reg::subkeys(&format!("{hklm}SOFTWARE\\Microsoft\\AMSI\\Providers")) {
            let n = crate::desktop::reg::get(&format!("{hklm}SOFTWARE\\Classes\\CLSID\\{id}"), "").unwrap_or_default();
            let f = super::friendly_provider(&id, &n);
            if !out.contains(&f) {
                out.push(f);
            }
        }
        out
    }

    impl Amsi {
        pub fn new() -> Result<Amsi, String> {
            let unavailable = || crate::t!("이 PC 에서는 백신 검사(AMSI)를 쓸 수 없어요. 백신이 꺼져 있거나 AMSI 를 지원하지 않아요").to_string();
            let provs = providers();
            if provs.is_empty() {
                return Err(unavailable());
            }
            let dll = w("amsi.dll");
            // SAFETY: 시스템 폴더에서만 찾음 (다른 폴더의 같은 이름 DLL 을 읽지 않게)
            let h = unsafe { LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
            if h.is_null() {
                return Err(unavailable());
            }
            // SAFETY: 이름이 맞으면 문서에 적힌 서명의 함수
            let get = |n: &[u8]| unsafe { GetProcAddress(h, n.as_ptr()) };
            let (Some(i), Some(u), Some(o), Some(c), Some(s)) = (get(b"AmsiInitialize\0"), get(b"AmsiUninitialize\0"), get(b"AmsiOpenSession\0"), get(b"AmsiCloseSession\0"), get(b"AmsiScanBuffer\0")) else {
                return Err(unavailable());
            };
            // SAFETY: 위 함수 포인터를 문서의 서명으로 바꿈
            #[allow(clippy::missing_transmute_annotations)]
            let (init, uninit, open, close, scan): (Init, Uninit, Open, Close, Scan) = unsafe { (std::mem::transmute(i), std::mem::transmute(u), std::mem::transmute(o), std::mem::transmute(c), std::mem::transmute(s)) };
            let app = w("HamsooniZip");
            let mut ctx: *mut c_void = std::ptr::null_mut();
            // SAFETY: 앱 이름 글자와 받을 포인터
            let hr = unsafe { init(app.as_ptr(), &mut ctx) };
            if hr < 0 || ctx.is_null() {
                return Err(unavailable());
            }
            Ok(Amsi { ctx, uninit, open, close, scan, lock: std::sync::Mutex::new(()), name: provs.join(", ") })
        }
    }

    impl Drop for Amsi {
        fn drop(&mut self) {
            // SAFETY: AmsiInitialize 가 준 문맥
            unsafe { (self.uninit)(self.ctx) };
        }
    }

    impl Engine for Amsi {
        fn name(&self) -> String {
            self.name.clone()
        }
        fn open_session(&self) -> u64 {
            let mut s: *mut c_void = std::ptr::null_mut();
            // SAFETY: 문맥과 받을 포인터
            let hr = unsafe { (self.open)(self.ctx, &mut s) };
            if hr < 0 { 0 } else { s as u64 }
        }
        fn close_session(&self, s: u64) {
            if s != 0 {
                // SAFETY: AmsiOpenSession 이 준 세션
                unsafe { (self.close)(self.ctx, s as *mut c_void) };
            }
        }
        fn scan(&self, data: &[u8], name: &str, session: u64) -> Result<Verdict, String> {
            let n = w(name);
            let mut result: i32 = 0;
            let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            // SAFETY: 버퍼·길이(WINDOW 이하라 u32 에 들어감)·이름·세션·결과 포인터
            let hr = unsafe { (self.scan)(self.ctx, data.as_ptr() as *const c_void, data.len().min(u32::MAX as usize) as u32, n.as_ptr(), session as *mut c_void, &mut result) };
            if hr < 0 {
                return Err(crate::t!("백신이 검사하지 못했어요 (오류 {a0})", a0 = format!("0x{:08X}", hr as u32)));
            }
            // AMSI_RESULT_DETECTED = 32768 이상, 관리자 차단 = 0x4000..=0x4FFF
            Ok(if result >= 32768 {
                Verdict::Detected
            } else if (0x4000..=0x4FFF).contains(&result) {
                Verdict::Blocked
            } else {
                Verdict::Clean
            })
        }
    }
}

#[cfg(test)]
mod max_entry_tests {
    /// 8: 백신 검사 상한 = min(RAM/4, 4GB)
    #[test]
    fn follows_ram() {
        assert_eq!(super::max_entry_for(None), 4 << 30);
        assert_eq!(super::max_entry_for(Some(32 << 30)), 4 << 30);
        assert_eq!(super::max_entry_for(Some(8 << 30)), 2 << 30);
        assert_eq!(super::max_entry_for(Some(4 << 30)), 1 << 30);
    }
}
