//! 예약 백업 암호 보관 (설계: hamsooni-zip-notes/research/20261206-sched-password/design.md 2장)
//!
//! - 암호는 예약 파일·기록·명령줄·환경 변수에 넣지 않는다. 예약 폴더의 `sched-pw-<번호>.bin` 하나에만,
//!   윈도우 DPAPI(현재 사용자, 기기 전체 아님, 질문 창 없음)로 잠가 둔다. 파일 권한은 현재 사용자 + SYSTEM.
//! - 안쪽에는 예약 번호·키 번호·세대 번호·사용자 SID·「PC 묶음 값」을 함께 넣고 풀 때 다시 비교한다.
//!   하나라도 다르면 멈춘다. 암호 없이 백업을 만들지 않는다.
//! - 한계(도움말에도 씀): 같은 윈도우 사용자 권한으로 도는 악성 프로그램은 DPAPI 를 똑같이 부를 수 있다.
use crate::secret::Secret;
use crate::tp;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use zeroize::Zeroize;

/// 예약 백업 암호의 최소 글자 수 (더 짧으면 저장하지 않음)
pub const MIN_LEN: usize = 8;
/// 이만큼이면 「좋아요」로 봄
pub const GOOD_LEN: usize = 12;
const MAGIC: &[u8; 4] = b"HZSP";
const VER: u8 = 1;
const PW_MAX: usize = 1024;

pub fn key_file(id: u32) -> PathBuf {
    crate::schedule::dir().join(format!("sched-pw-{id}.bin"))
}

pub fn has_key_file(id: u32) -> bool {
    std::fs::symlink_metadata(key_file(id)).is_ok()
}

/// 새 키 번호 (16바이트 무작위, 비밀 아님: 예약 파일과 키 파일을 짝지어 바꿔치기를 막는 값)
pub fn new_key_id() -> String {
    crate::lock::random::<16>().iter().map(|b| format!("{b:02x}")).collect()
}

/// 왜 저장된 암호를 쓸 수 없는지
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PwError {
    /// 예약은 암호를 쓰는데 키 파일이 없음
    Missing,
    /// 다른 PC·다른 윈도우 사용자에서 만든 키 (또는 윈도우 계정 정보가 바뀜)
    OtherPcOrUser,
    /// 키 파일이 망가졌거나 다른 예약 것
    Mismatch,
    /// 예약은 암호를 안 쓰는데 그 번호의 키 파일이 있음 (예약 파일이 바뀐 것 같음)
    Tampered,
    /// 디버거가 붙어 있어 암호를 풀지 않음
    Debugger,
    /// 파일을 읽거나 쓰지 못함
    Io(String),
}

impl PwError {
    /// 기록·알림에 쓰는 이유 (번역 꾸러미). 암호·키 번호·SID 는 넣지 않는다.
    pub fn reason(&self) -> String {
        match self {
            PwError::Missing => tp!("저장된 암호 파일이 없어요. 암호 없이 백업하지 않고 멈췄어요. 예약을 열고 암호를 다시 넣어 주세요"),
            PwError::OtherPcOrUser => tp!("이 예약의 암호는 다른 PC나 다른 윈도우 사용자에서 저장됐거나 윈도우 계정 정보가 바뀌어서 여기서는 쓸 수 없어요. 예약을 열고 암호를 다시 넣어 주세요"),
            PwError::Mismatch => tp!("저장된 암호 파일이 이 예약 것과 맞지 않아요. 암호 없이 백업하지 않고 멈췄어요. 예약을 열고 암호를 다시 넣어 주세요"),
            PwError::Tampered => tp!("예약 파일이 바뀐 것 같아요. 암호 없이 백업하지 않고 멈췄어요. 예약을 열어 확인해 주세요"),
            PwError::Debugger => tp!("이 프로그램에 디버거(프로그램 속을 들여다보는 도구)가 붙어 있어서, 예약 암호를 풀지 않고 멈췄어요. 디버거를 끄고 다시 실행해 주세요"),
            PwError::Io(e) => tp!("저장된 암호 파일을 읽지 못했어요: {a0}", a0 = e),
        }
    }
}

/// 암호 강도 (예약 백업 암호 화면)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    /// 8자 미만: 저장하지 않음
    TooShort,
    /// 흔한 암호·같은 글자 반복·짧은 편
    Weak,
    Fair,
    Good,
}

const COMMON: &[&str] = &[
    "password", "passw0rd", "qwerty", "qwertyuiop", "asdfghjk", "asdfasdf", "zxcvbnm", "iloveyou", "admin", "welcome", "letmein", "abc123", "abcd1234", "1q2w3e4r", "1qaz2wsx", "q1w2e3r4", "sunshine",
    "princess", "football", "baseball", "dragon", "monkey", "master", "superman", "trustno1", "hamsooni", "hamster", "backup", "computer", "internet", "samsung", "korea",
];

pub fn strength(pw: &str) -> Strength {
    let n = pw.chars().count();
    if n < MIN_LEN {
        return Strength::TooShort;
    }
    let lower = pw.to_lowercase();
    let first = pw.chars().next();
    let same = pw.chars().all(|c| Some(c) == first);
    let digits_only = pw.chars().all(|c| c.is_ascii_digit());
    let seq = {
        let b: Vec<u32> = pw.chars().map(|c| c as u32).collect();
        b.windows(2).all(|w| w[1] == w[0] + 1) || b.windows(2).all(|w| w[0] == w[1] + 1)
    };
    let common = COMMON.iter().any(|c| lower.contains(c));
    if same || seq || common || (digits_only && n < GOOD_LEN) {
        return Strength::Weak;
    }
    let classes = [pw.chars().any(|c| c.is_lowercase()), pw.chars().any(|c| c.is_uppercase()), pw.chars().any(|c| c.is_ascii_digit()), pw.chars().any(|c| !c.is_alphanumeric()), pw.chars().any(|c| !c.is_ascii())].iter().filter(|x| **x).count();
    if n >= GOOD_LEN && (classes >= 2 || n >= 16) {
        Strength::Good
    } else {
        Strength::Fair
    }
}

/// 이 PC·이 사용자 묶음 값 (비밀 아님: 다른 PC·사용자로 옮겼는지 알아보는 값)
fn binding(sid: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"hz-sched-bind-v1\0");
    h.update(machine_id().as_bytes());
    h.update([0u8]);
    h.update(sid.as_bytes());
    h.finalize().into()
}

fn entropy(id: u32, key_id: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"HamsooniZip sched pw v1\0");
    h.update(key_id.as_bytes());
    h.update([0u8]);
    h.update(id.to_le_bytes());
    h.finalize().into()
}

/// 안쪽 내용 (DPAPI 에 넣기 전)
fn encode(id: u32, key_id: &str, gen: u32, sid: &str, pw: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(4 + 1 + 4 + 2 + key_id.len() + 4 + 2 + sid.len() + 32 + 2 + pw.len());
    o.extend_from_slice(MAGIC);
    o.push(VER);
    o.extend_from_slice(&id.to_le_bytes());
    o.extend_from_slice(&(key_id.len() as u16).to_le_bytes());
    o.extend_from_slice(key_id.as_bytes());
    o.extend_from_slice(&gen.to_le_bytes());
    o.extend_from_slice(&(sid.len() as u16).to_le_bytes());
    o.extend_from_slice(sid.as_bytes());
    o.extend_from_slice(&binding(sid));
    o.extend_from_slice(&(pw.len() as u16).to_le_bytes());
    o.extend_from_slice(pw);
    o
}

struct Decoded {
    id: u32,
    key_id: String,
    gen: u32,
    sid: String,
    bind: [u8; 32],
    pw: Secret,
}

fn decode(b: &[u8]) -> Option<Decoded> {
    let mut i = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = b.get(i..i.checked_add(n)?)?;
        i += n;
        Some(s)
    };
    if take(4)? != MAGIC || take(1)?[0] != VER {
        return None;
    }
    let id = u32::from_le_bytes(take(4)?.try_into().ok()?);
    let kl = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
    let key_id = std::str::from_utf8(take(kl)?).ok()?.to_string();
    let gen = u32::from_le_bytes(take(4)?.try_into().ok()?);
    let sl = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
    let sid = std::str::from_utf8(take(sl)?).ok()?.to_string();
    let bind: [u8; 32] = take(32)?.try_into().ok()?;
    let pl = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
    if pl == 0 || pl > PW_MAX {
        return None;
    }
    let pw = Secret::from_bytes(take(pl)?);
    if i != b.len() {
        return None;
    }
    Some(Decoded { id, key_id, gen, sid, bind, pw })
}

/// 암호를 잠가 저장 (임시 파일 → 내려 두기 → 이름 바꾸기, 현재 사용자 전용 권한)
pub fn store(id: u32, key_id: &str, gen: u32, pw: &Secret) -> Result<(), PwError> {
    if pw.as_bytes().is_empty() || pw.as_bytes().len() > PW_MAX {
        return Err(PwError::Io("length".into()));
    }
    let sid = current_sid().ok_or_else(|| PwError::Io("sid".into()))?;
    let mut plain = encode(id, key_id, gen, &sid, pw.as_bytes());
    let blob = protect(&plain, &entropy(id, key_id));
    plain.zeroize();
    let blob = blob.map_err(PwError::Io)?;
    let d = crate::schedule::dir();
    std::fs::create_dir_all(&d).map_err(|e| PwError::Io(e.to_string()))?;
    let p = key_file(id);
    let tmp = d.join(format!("sched-pw-{id}.bin.tmp"));
    let w = (|| -> std::io::Result<()> {
        std::fs::write(&tmp, &blob)?;
        crate::platform::restrict_to_current_user(&tmp);
        crate::safemove::sync_file(&tmp)?;
        std::fs::rename(&tmp, &p)?;
        Ok(())
    })();
    if let Err(e) = w {
        let _ = std::fs::remove_file(&tmp);
        return Err(PwError::Io(e.to_string()));
    }
    crate::platform::restrict_to_current_user(&p);
    Ok(())
}

/// 저장된 암호를 꺼냄. 예약 번호·키 번호·세대 번호·SID·PC 묶음 값이 모두 맞아야 함.
pub fn load(id: u32, key_id: &str, gen: u32) -> Result<Secret, PwError> {
    let p = key_file(id);
    let blob = match std::fs::read(&p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(PwError::Missing),
        Err(e) => return Err(PwError::Io(e.to_string())),
    };
    if key_id.is_empty() {
        return Err(PwError::Mismatch);
    }
    // 디버거가 붙어 있으면 풀지 않음 (메모리에서 암호를 꺼내 가는 수고를 늘림)
    if debugger_attached() {
        return Err(PwError::Debugger);
    }
    let mut plain = unprotect(&blob, &entropy(id, key_id))?;
    let d = decode(&plain);
    plain.zeroize();
    let Some(d) = d else { return Err(PwError::Mismatch) };
    let sid = current_sid().ok_or_else(|| PwError::Io("sid".into()))?;
    if d.sid != sid || d.bind != binding(&sid) {
        return Err(PwError::OtherPcOrUser);
    }
    if d.id != id || d.key_id != key_id || d.gen != gen {
        return Err(PwError::Mismatch);
    }
    crate::secret::guard_memory(&d.pw);
    Ok(d.pw)
}

/// 예약에 맞는 암호를 고름: 암호를 안 쓰면 None. 이상하면 멈출 이유.
pub fn for_schedule(s: &crate::schedule::Schedule) -> Result<Option<Secret>, PwError> {
    if !s.pw {
        if has_key_file(s.id) {
            return Err(PwError::Tampered);
        }
        return Ok(None);
    }
    load(s.id, &s.pwkey, s.pwgen).map(Some)
}

/// 지금 암호가 맞는지 (바꾸기·끄기 전에)
pub fn matches(s: &crate::schedule::Schedule, typed: &Secret) -> Result<bool, PwError> {
    let cur = load(s.id, &s.pwkey, s.pwgen)?;
    Ok(ct_eq(cur.as_bytes(), typed.as_bytes()))
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// 키 파일 지우기 (암호 끄기·예약 지우기·모두 지우기). 사용자가 고른 동작에서만 부름.
pub fn forget(id: u32) {
    let _ = std::fs::remove_file(key_file(id));
    let _ = std::fs::remove_file(crate::schedule::dir().join(format!("sched-pw-{id}.bin.tmp")));
}

// ---------- 플랫폼 ----------

/// 시험용: 다른 사용자·다른 PC·다른 SID 흉내 (시험 스레드마다 따로, 환경 변수 대신)
#[cfg(test)]
pub mod fake_env {
    use std::cell::RefCell;
    thread_local! {
        pub static USER: RefCell<Option<String>> = const { RefCell::new(None) };
        pub static MACHINE: RefCell<Option<String>> = const { RefCell::new(None) };
        pub static SID: RefCell<Option<String>> = const { RefCell::new(None) };
        pub static DEBUGGER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    pub fn set(user: Option<&str>, machine: Option<&str>, sid: Option<&str>) {
        USER.with(|v| *v.borrow_mut() = user.map(str::to_string));
        MACHINE.with(|v| *v.borrow_mut() = machine.map(str::to_string));
        SID.with(|v| *v.borrow_mut() = sid.map(str::to_string));
    }
}

#[cfg(all(test, not(windows)))]
fn fake_of(k: &'static std::thread::LocalKey<std::cell::RefCell<Option<String>>>) -> Option<String> {
    k.with(|v| v.borrow().clone())
}

fn debugger_attached() -> bool {
    #[cfg(test)]
    if fake_env::DEBUGGER.with(|d| d.get()) {
        return true;
    }
    crate::platform::debugger_attached()
}

fn machine_id() -> String {
    #[cfg(windows)]
    {
        crate::desktop::reg::get(&format!("{}SOFTWARE\\Microsoft\\Cryptography", crate::desktop::HKLM), "MachineGuid").unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        #[cfg(test)]
        if let Some(v) = fake_of(&fake_env::MACHINE) {
            return v;
        }
        if let Some(v) = std::env::var_os("HZ_FAKE_MACHINE") {
            return v.to_string_lossy().into_owned();
        }
        std::fs::read_to_string("/etc/machine-id").map(|s| s.trim().to_string()).unwrap_or_default()
    }
}

fn current_sid() -> Option<String> {
    #[cfg(windows)]
    {
        crate::platform::current_user_sid()
    }
    #[cfg(not(windows))]
    {
        #[cfg(test)]
        if let Some(v) = fake_of(&fake_env::SID) {
            return Some(v);
        }
        Some(std::env::var("HZ_FAKE_SID").unwrap_or_else(|_| format!("S-dev-{}", std::env::var("USER").unwrap_or_default())))
    }
}

#[cfg(windows)]
mod dpapi {
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

    #[repr(C)]
    pub struct Blob {
        pub cb: u32,
        pub pb: *mut u8,
    }
    type Protect = unsafe extern "system" fn(*const Blob, *const u16, *const Blob, *mut c_void, *mut c_void, u32, *mut Blob) -> i32;
    type Unprotect = unsafe extern "system" fn(*const Blob, *mut *mut u16, *const Blob, *mut c_void, *mut c_void, u32, *mut Blob) -> i32;
    /// 질문 창을 띄우지 않음 (사람이 없을 때 도는 예약이 멈추지 않게. 질문 창 DPAPI 는 윈도우에서 없어지는 중)
    pub const UI_FORBIDDEN: u32 = 0x1;

    fn funcs() -> Option<(Protect, Unprotect)> {
        let dll: Vec<u16> = "crypt32.dll".encode_utf16().chain(Some(0)).collect();
        // SAFETY: System32 에서만 찾음 (exe 옆 같은 이름 DLL 을 읽지 않게)
        let h = unsafe { LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if h.is_null() {
            return None;
        }
        // SAFETY: 이름이 맞으면 문서에 적힌 서명의 함수
        let p = unsafe { GetProcAddress(h, b"CryptProtectData\0".as_ptr()) }?;
        let u = unsafe { GetProcAddress(h, b"CryptUnprotectData\0".as_ptr()) }?;
        // SAFETY: 위 함수 포인터를 문서의 서명으로 바꿈
        #[allow(clippy::missing_transmute_annotations)]
        Some(unsafe { (std::mem::transmute(p), std::mem::transmute(u)) })
    }

    /// 결과 버퍼를 0 으로 덮고 돌려줌
    unsafe fn take(out: &Blob) -> Vec<u8> {
        let s = unsafe { std::slice::from_raw_parts_mut(out.pb, out.cb as usize) };
        let v = s.to_vec();
        zeroize::Zeroize::zeroize(s);
        let _ = unsafe { windows_sys::Win32::Foundation::LocalFree(out.pb.cast()) };
        v
    }

    pub fn protect(data: &[u8], ent: &[u8]) -> Result<Vec<u8>, String> {
        let (p, _) = funcs().ok_or("crypt32")?;
        let inb = Blob { cb: data.len() as u32, pb: data.as_ptr() as *mut u8 };
        let eb = Blob { cb: ent.len() as u32, pb: ent.as_ptr() as *mut u8 };
        let mut out = Blob { cb: 0, pb: std::ptr::null_mut() };
        // SAFETY: 입력 버퍼는 살아 있고, 설명 문자열·예약·질문 구조체는 쓰지 않음
        let ok = unsafe { p(&inb, std::ptr::null(), &eb, std::ptr::null_mut(), std::ptr::null_mut(), UI_FORBIDDEN, &mut out) };
        if ok == 0 || out.pb.is_null() {
            return Err(format!("DPAPI {}", std::io::Error::last_os_error().raw_os_error().unwrap_or(0)));
        }
        // SAFETY: 성공하면 out 은 LocalAlloc 버퍼
        Ok(unsafe { take(&out) })
    }

    /// Err(true) = 다른 사용자·PC·계정 정보 바뀜으로 보이는 실패, Err(false) = 망가진 파일
    pub fn unprotect(blob: &[u8], ent: &[u8]) -> Result<Vec<u8>, bool> {
        let (_, u) = funcs().ok_or(false)?;
        let inb = Blob { cb: blob.len() as u32, pb: blob.as_ptr() as *mut u8 };
        let eb = Blob { cb: ent.len() as u32, pb: ent.as_ptr() as *mut u8 };
        let mut out = Blob { cb: 0, pb: std::ptr::null_mut() };
        // SAFETY: 위와 같음. 설명 문자열은 받지 않음
        let ok = unsafe { u(&inb, std::ptr::null_mut(), &eb, std::ptr::null_mut(), std::ptr::null_mut(), UI_FORBIDDEN, &mut out) };
        if ok == 0 || out.pb.is_null() {
            let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
            // NTE_BAD_KEY_STATE(0x8009000B)·NTE_BAD_KEYSET(0x80090016)·ERROR_FILE_NOT_FOUND 등: 이 사용자의 마스터 키로 풀 수 없음
            // ERROR_INVALID_DATA(13)·NTE_BAD_DATA(0x80090005): 바뀐 파일 또는 엔트로피가 다름
            return Err(!matches!(code, 13 | 0x8009_0005));
        }
        // SAFETY: 성공하면 out 은 LocalAlloc 버퍼
        Ok(unsafe { take(&out) })
    }
}

fn protect(data: &[u8], ent: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        dpapi::protect(data, ent)
    }
    #[cfg(not(windows))]
    {
        Ok(fake::protect(data, ent))
    }
}

fn unprotect(blob: &[u8], ent: &[u8]) -> Result<Vec<u8>, PwError> {
    #[cfg(windows)]
    {
        dpapi::unprotect(blob, ent).map_err(|other| if other { PwError::OtherPcOrUser } else { PwError::Mismatch })
    }
    #[cfg(not(windows))]
    {
        fake::unprotect(blob, ent)
    }
}

/// 개발용(리눅스) 대역: DPAPI 처럼 「사용자 묶음 + 엔트로피 + 무결성 검사」만 흉내. 보안 기능이 아님(윈도우 exe 에는 안 들어감).
#[cfg(not(windows))]
mod fake {
    use super::PwError;
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::{Digest, Sha256};

    fn user_key() -> Vec<u8> {
        #[cfg(test)]
        if let Some(v) = super::fake_of(&super::fake_env::USER) {
            return v.into_bytes();
        }
        std::env::var("HZ_FAKE_DPAPI_USER").unwrap_or_else(|_| "dev-user".into()).into_bytes()
    }
    fn stream(key: &[u8], n: usize) -> Vec<u8> {
        let mut o = Vec::with_capacity(n + 32);
        let mut c = 0u32;
        while o.len() < n {
            let mut h = Sha256::new();
            h.update(key);
            h.update(c.to_le_bytes());
            o.extend_from_slice(&h.finalize());
            c += 1;
        }
        o.truncate(n);
        o
    }
    fn mac(uk: &[u8], ent: &[u8], body: &[u8]) -> [u8; 32] {
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(&[uk, ent].concat()).expect("hmac");
        m.update(body);
        m.finalize().into_bytes().into()
    }
    pub fn protect(data: &[u8], ent: &[u8]) -> Vec<u8> {
        let uk = user_key();
        let ks = stream(&[uk.as_slice(), ent].concat(), data.len());
        let body: Vec<u8> = data.iter().zip(&ks).map(|(a, b)| a ^ b).collect();
        let tag = Sha256::digest(&uk);
        let mut o = b"FAKEDPAPI".to_vec();
        o.extend_from_slice(&tag[..8]);
        o.extend_from_slice(&mac(&uk, ent, &body));
        o.extend_from_slice(&body);
        o
    }
    pub fn unprotect(blob: &[u8], ent: &[u8]) -> Result<Vec<u8>, PwError> {
        let uk = user_key();
        let tag = Sha256::digest(&uk);
        if blob.len() < 9 + 8 + 32 || &blob[..9] != b"FAKEDPAPI" {
            return Err(PwError::Mismatch);
        }
        if blob[9..17] != tag[..8] {
            return Err(PwError::OtherPcOrUser);
        }
        let body = &blob[49..];
        if blob[17..49] != mac(&uk, ent, body) {
            return Err(PwError::Mismatch);
        }
        let ks = stream(&[uk.as_slice(), ent].concat(), body.len());
        Ok(body.iter().zip(&ks).map(|(a, b)| a ^ b).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strength_levels() {
        assert_eq!(strength("abc"), Strength::TooShort);
        assert_eq!(strength("1234567"), Strength::TooShort);
        assert_eq!(strength("password1"), Strength::Weak);
        assert_eq!(strength("aaaaaaaaaa"), Strength::Weak);
        assert_eq!(strength("12345678"), Strength::Weak);
        assert_eq!(strength("abcdefgh"), Strength::Weak);
        assert_eq!(strength("blue-moon"), Strength::Fair);
        assert_eq!(strength("Blue-moon-river"), Strength::Good);
        assert_eq!(strength("고양이는연어구이좋아요"), Strength::Fair);
    }

    #[test]
    fn encode_decode_roundtrip_and_rejects_trailing() {
        let b = encode(3, "ab", 2, "S-1-5-21-1", b"pw-123456");
        let d = decode(&b).unwrap();
        assert_eq!((d.id, d.key_id.as_str(), d.gen, d.sid.as_str()), (3, "ab", 2, "S-1-5-21-1"));
        assert_eq!(d.pw.as_bytes(), b"pw-123456");
        let mut longer = b.clone();
        longer.push(0);
        assert!(decode(&longer).is_none());
        assert!(decode(&b[..b.len() - 1]).is_none());
        assert!(decode(b"HZSX").is_none());
    }

    #[test]
    fn ct_eq_works() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
    }
}
