//! RAR 풀기 (RAR 4 / RAR 5, 암호, 여러 볼륨). 공식 unrar 소스를 정적으로 포함(풀기 전용 라이선스).
//! 데이터는 unrar 의 콜백으로 조각조각 받아 우리 `Sink`(스트리밍 폭탄 방어)에 밀어 넣는다. 디스크에는 `Sink`만 쓴다.
//!
//! UnRAR source code may be used in any software to handle
//! RAR archives without limitations free of charge, but cannot be
//! used to develop RAR (WinRAR) compatible archiver and to
//! re-create RAR compression algorithm, which is proprietary.
//! Distribution of modified UnRAR source code in separate form
//! or as a part of other software is permitted, provided that
//! full text of this paragraph, starting from "UnRAR source code"
//! words, is included in license, or in documentation if license
//! is not available, and in source code comments of resulting package.

use crate::t;
use std::os::raw::{c_int, c_uint};
use std::path::{Path, PathBuf};

use unrar_sys as ffi;

use crate::error::{Error, Result};
use crate::extract::{OutFile, Plan, Planned, Sink};
use crate::model::{EntryInfo, EntryKind, SalvageHealth, Stamp};
use crate::open::{normalize_name, ArchiveListing};
use crate::secret::Secret;

type WChar = ffi::WCHAR;

/// UnRAR 7.x 는 오류 상태(ErrHandler) 등 전역 상태를 써서, 두 스레드가 동시에 RAR 을 열면 서로의 오류 코드가 섞인다
/// 병렬 목록·풀기에서 전역 오류 상태가 섞이지 않게, 목록·풀기를 한 번에 하나씩만.
static UNRAR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn unrar_lock() -> std::sync::MutexGuard<'static, ()> {
    UNRAR_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn engine_version() -> i32 {
    unsafe { ffi::RARGetDllVersion() }
}

// ---------------------------------------------------------------- 볼륨 이름 규칙

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// 어느 볼륨을 열어도 첫 볼륨 경로를 찾는다 (`x.part2.rar`→`x.part1.rar`, `x.r00`→`x.rar`)
pub fn first_volume(path: &Path) -> PathBuf {
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = name_of(path);
    let low = name.to_ascii_lowercase(); // ASCII 만: 찾은 자리(i)로 원래 이름을 자르므로 바이트 길이가 같아야 함 (Ω→ω 는 3→2바이트)
    if let Some(stem) = low.strip_suffix(".rar") {
        if let Some(i) = stem.rfind(".part") {
            let digits = &stem[i + 5..];
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                let w = digits.len();
                let cand = format!("{}.part{:0w$}.rar", &name[..i], 1);
                let p = dir.join(cand);
                if p.is_file() {
                    return p;
                }
            }
        }
        return path.to_path_buf();
    }
    // .r00 .r01 / .s00 → 같은 이름 .rar
    if let Some(i) = low.rfind('.') {
        let e = &low[i + 1..];
        if e.len() == 3 && (e.starts_with('r') || e.starts_with('s')) && e[1..].bytes().all(|b| b.is_ascii_digit()) {
            for ext in ["rar", "RAR", "Rar"] {
                let p = dir.join(format!("{}.{ext}", &name[..i]));
                if p.is_file() {
                    return p;
                }
            }
        }
    }
    path.to_path_buf()
}

/// 이어지는 볼륨 파일 크기 합 (압축률 검사 기준)
pub fn volumes_len(first: &Path) -> u64 {
    let dir = first.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = name_of(first);
    let low = name.to_ascii_lowercase(); // ASCII 만: 찾은 자리(i)로 원래 이름을 자르므로 바이트 길이가 같아야 함 (Ω→ω 는 3→2바이트)
    let mut total = std::fs::metadata(first).map(|m| m.len()).unwrap_or(0);
    if let Some(stem) = low.strip_suffix(".rar") {
        if let Some(i) = stem.rfind(".part") {
            let digits = &stem[i + 5..];
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                let w = digits.len();
                for n in 2u32..100_000 {
                    let p = dir.join(format!("{}.part{:0w$}.rar", &name[..i], n));
                    match std::fs::metadata(&p) {
                        Ok(m) => total += m.len(),
                        Err(_) => break,
                    }
                }
                return total;
            }
        }
        // 옛 방식: x.rar, x.r00, x.r01 …
        let base = &name[..name.len() - 4];
        for n in 0u32..100_000 {
            let p = dir.join(format!("{base}.r{n:02}"));
            match std::fs::metadata(&p) {
                Ok(m) => total += m.len(),
                Err(_) => break,
            }
        }
    }
    total
}

// ---------------------------------------------------------------- unrar 호출 감싸기

struct Ctx {
    sink: *mut Sink<'static>,
    cur: Option<OutFile>,
    err: Option<Error>,
    password: Option<Vec<WChar>>,
    need_password: bool,
    missing_volume: bool,
    /// 파일 이름(헤더)까지 암호화된 RAR
    enc_headers: bool,
}

extern "C" fn callback(msg: c_uint, user: ffi::LPARAM, p1: ffi::LPARAM, p2: ffi::LPARAM) -> c_int {
    // 패닉이 unrar(C++)를 지나가면 되감을 수 없어 프로세스가 말없이 끝난다 → 여기서 잡아 오류로 알리고 멈춘다(-1)
    let (r, panic) = crate::diag::ffi_guard(-1, || callback_body(msg, user, p1, p2));
    if panic.is_some() {
        // SAFETY: 본문과 같은 포인터 (본문은 이미 끝났다)
        let ctx = unsafe { &mut *(user as *mut Ctx) };
        ctx.err = Some(Error::Damaged(t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into()));
    }
    r
}

fn callback_body(msg: c_uint, user: ffi::LPARAM, p1: ffi::LPARAM, p2: ffi::LPARAM) -> c_int {
    // SAFETY: user 는 우리가 넘긴 Ctx 의 주소이고, 콜백은 같은 스레드에서 RAR* 호출 중에만 불린다.
    let ctx = unsafe { &mut *(user as *mut Ctx) };
    match msg {
        ffi::UCM_CHANGEVOLUME | ffi::UCM_CHANGEVOLUMEW => {
            if p2 == ffi::RAR_VOL_ASK {
                ctx.missing_volume = true;
                -1 // 다음 볼륨이 없음 → 중단
            } else {
                1
            }
        }
        ffi::UCM_NEEDPASSWORD | ffi::UCM_NEEDPASSWORDW => {
            let Some(pw) = &ctx.password else {
                ctx.need_password = true;
                return -1;
            };
            if msg == ffi::UCM_NEEDPASSWORDW {
                let buf = p1 as *mut WChar;
                let cap = p2 as usize;
                if pw.len() + 1 > cap {
                    return -1;
                }
                // SAFETY: unrar 가 cap 개 만큼의 버퍼를 줌
                unsafe {
                    for (i, c) in pw.iter().enumerate() {
                        *buf.add(i) = *c;
                    }
                    *buf.add(pw.len()) = 0;
                }
                1
            } else {
                -1 // 좁은 문자 암호는 쓰지 않음
            }
        }
        ffi::UCM_PROCESSDATA => {
            let Some(cur) = ctx.cur.as_mut() else { return 1 };
            // SAFETY: p1 은 p2 바이트짜리 버퍼
            let data = unsafe { std::slice::from_raw_parts(p1 as *const u8, p2 as usize) };
            // SAFETY: Sink 는 이 호출 동안 살아 있고, 다른 곳에서 동시에 쓰지 않는다.
            let sink = unsafe { &mut *ctx.sink };
            match sink.push(cur, data) {
                Ok(()) => 1,
                Err(e) => {
                    ctx.err = Some(e);
                    -1
                }
            }
        }
        _ => 0,
    }
}

#[cfg(windows)]
fn to_wide(p: &Path) -> Vec<WChar> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_to_string(w: &[WChar]) -> String {
    let end = w.iter().position(|c| *c == 0).unwrap_or(w.len());
    #[cfg(windows)]
    {
        String::from_utf16_lossy(&w[..end])
    }
    #[cfg(not(windows))]
    {
        w[..end].iter().map(|c| char::from_u32(*c as u32).unwrap_or('\u{FFFD}')).collect()
    }
}

fn password_wide(pw: Option<&Secret>) -> Option<Vec<WChar>> {
    let p = pw?;
    if p.is_empty() {
        return None;
    }
    let s = p.as_string();
    #[cfg(windows)]
    {
        Some(s.encode_utf16().collect())
    }
    #[cfg(not(windows))]
    {
        Some(s.chars().map(|c| c as u32 as WChar).collect())
    }
}

struct Handle(*const ffi::Handle);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: 열린 핸들
            unsafe { ffi::RARCloseArchive(self.0) };
        }
    }
}

fn open(path: &Path, ctx: &mut Ctx, mode: c_uint) -> Result<(Handle, c_uint)> {
    #[cfg(windows)]
    let wide = to_wide(path);
    #[cfg(not(windows))]
    let narrow = {
        use std::os::unix::ffi::OsStrExt;
        let mut v = path.as_os_str().as_bytes().to_vec();
        v.push(0);
        v
    };
    #[cfg(windows)]
    let mut data = ffi::OpenArchiveDataEx::new(wide.as_ptr(), mode);
    #[cfg(not(windows))]
    let mut data = ffi::OpenArchiveDataEx::new(narrow.as_ptr() as *const _, mode);
    data.callback = Some(callback);
    data.user_data = ctx as *mut Ctx as ffi::LPARAM;
    // SAFETY: data 와 경로 버퍼는 호출 동안 유효
    let h = unsafe { ffi::RAROpenArchiveEx(&data) };
    let flags = data.flags;
    let res = data.open_result as c_int;
    if h.is_null() || res != ffi::ERAR_SUCCESS {
        let hh = Handle(h);
        drop(hh);
        return Err(map_code(res, ctx, false));
    }
    ctx.enc_headers = flags & ffi::ROADF_ENCHEADERS != 0;
    Ok((Handle(h), flags))
}

fn map_code(code: c_int, ctx: &Ctx, encrypted_entry: bool) -> Error {
    if ctx.need_password {
        return Error::PasswordRequired;
    }
    if let Some(_e) = &ctx.err {
        // 호출자가 먼저 ctx.err 를 확인하므로 여기선 일반 처리
    }
    if ctx.enc_headers && matches!(code, ffi::ERAR_BAD_DATA | ffi::ERAR_BAD_PASSWORD | ffi::ERAR_BAD_ARCHIVE) {
        return Error::WrongPassword;
    }
    match code {
        ffi::ERAR_MISSING_PASSWORD => Error::PasswordRequired,
        ffi::ERAR_BAD_PASSWORD => Error::WrongPassword,
        ffi::ERAR_BAD_DATA if encrypted_entry => Error::WrongPassword,
        ffi::ERAR_EOPEN if ctx.missing_volume => Error::Format(t!("RAR 의 다음 조각을 찾을 수 없어요. 모든 조각(.part1, .part2 …)을 같은 폴더에 두세요").into()),
        ffi::ERAR_EOPEN => Error::Format(t!("RAR 파일을 열 수 없어요 (조각이 빠졌거나 잘못된 파일)").into()),
        ffi::ERAR_NO_MEMORY => Error::Io(std::io::Error::from(std::io::ErrorKind::OutOfMemory)),
        ffi::ERAR_BAD_DATA => Error::Damaged(t!("RAR 데이터가 손상됐어요 (검사값이 맞지 않아요)").into()),
        ffi::ERAR_BAD_ARCHIVE | ffi::ERAR_UNKNOWN_FORMAT => Error::Format(t!("RAR 파일이 손상됐어요").into()),
        ffi::ERAR_EREAD => Error::Format(t!("RAR 를 읽는 중 오류가 났어요").into()),
        _ => Error::Format(t!("RAR 파일을 읽지 못했어요 (손상됐거나 지원하지 않는 기능이에요)", code = code)),
    }
}

struct Hdr {
    name: String,
    /// 0 없음, 1~3 심볼릭 링크·정션, 4 하드 링크, 5 파일 복사 (FSREDIR_*)
    redir: c_uint,
    /// 링크·복사가 가리키는 압축 안 이름 (하드 링크·파일 복사일 때만 씀)
    redir_name: String,
    unp: u64,
    pack: u64,
    flags: c_uint,
    time: c_uint,
    symlink: bool,
    attrs: u8,
}

const FSREDIR_HARDLINK: c_uint = 4;
const FSREDIR_FILECOPY: c_uint = 5;

fn read_header(h: &Handle, hd: &mut ffi::HeaderDataEx) -> std::result::Result<Option<Hdr>, c_int> {
    let mut redir_buf: Vec<WChar> = vec![0; 2048];
    hd.redir_name = redir_buf.as_mut_ptr();
    hd.redir_name_size = redir_buf.len() as c_uint;
    // SAFETY: 열린 핸들과 충분한 크기의 구조체. redir_buf 는 이 호출 동안 살아 있다.
    let r = unsafe { ffi::RARReadHeaderEx(h.0, hd as *const _) };
    hd.redir_name = std::ptr::null_mut();
    hd.redir_name_size = 0;
    if r == ffi::ERAR_END_ARCHIVE {
        return Ok(None);
    }
    if r != ffi::ERAR_SUCCESS {
        return Err(r);
    }
    // HeaderDataEx 는 빈칸 없는(packed) 구조체라 배열을 복사해서 읽는다
    let fw = hd.filename_w;
    let name = wide_to_string(&fw);
    let redir = hd.redir_type;
    let host_os = hd.host_os;
    let file_attr = hd.file_attr;
    // 하드 링크·파일 복사는 같은 압축 안 다른 파일의 내용을 그대로 쓰는 '파일' (7-Zip 처럼 내용을 복사해 풂)
    let symlink = (redir != 0 && redir != FSREDIR_HARDLINK && redir != FSREDIR_FILECOPY)
        || (host_os == 3 && (file_attr & 0xF000) == 0xA000); // 유닉스 심볼릭 링크 (RAR4)
    let redir_name = if redir == FSREDIR_HARDLINK || redir == FSREDIR_FILECOPY { wide_to_string(&redir_buf) } else { String::new() };
    Ok(Some(Hdr {
        name,
        redir,
        redir_name,
        unp: (hd.unp_size as u64) | ((hd.unp_size_high as u64) << 32),
        pack: (hd.pack_size as u64) | ((hd.pack_size_high as u64) << 32),
        flags: hd.flags,
        time: hd.file_time,
        symlink,
        attrs: if host_os == 3 { if file_attr & 0o222 == 0 { 1 } else { 0 } } else { file_attr as u8 & 3 },
    }))
}

pub(crate) fn dos_stamp(t: u32) -> Option<Stamp> {
    if t == 0 {
        return None;
    }
    let (year, month, day) = (((t >> 25) + 1980) as u16, ((t >> 21) & 15) as u8, ((t >> 16) & 31) as u8);
    let (hour, minute, second) = (((t >> 11) & 31) as u8, ((t >> 5) & 63) as u8, (((t & 31) * 2) as u8).min(59));
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    Some(Stamp { year, month, day, hour, minute, second, nanos: 0 })
}

fn new_ctx(pw: Option<&Secret>) -> Box<Ctx> {
    Box::new(Ctx {
        sink: std::ptr::null_mut(),
        cur: None,
        err: None,
        password: password_wide(pw),
        need_password: false,
        missing_volume: false,
        enc_headers: false,
    })
}

pub fn list(first: &Path, pw: Option<&Secret>) -> Result<Vec<EntryInfo>> {
    let _g = unrar_lock();
    let mut ctx = new_ctx(pw);
    let (h, _flags) = open(first, &mut ctx, ffi::RAR_OM_LIST)?;
    let mut hd = Box::<ffi::HeaderDataEx>::default();
    let mut out = Vec::new();
    loop {
        match read_header(&h, &mut hd) {
            Ok(None) => break,
            Ok(Some(x)) => {
                if out.len() >= crate::limits::hard_entry_cap() {
                    return Err(Error::Bomb(t!("파일이 너무 많아서 안전하게 열 수 없어요").into()));
                }
                let dir = x.flags & ffi::RHDF_DIRECTORY != 0;
                out.push(EntryInfo {
                    path: normalize_name(&x.name),
                    kind: if x.symlink {
                        EntryKind::Symlink
                    } else if dir {
                        EntryKind::Dir
                    } else {
                        EntryKind::File
                    },
                    size: x.unp,
                    compressed: x.pack,
                    modified: dos_stamp(x.time),
                    encrypted: x.flags & ffi::RHDF_ENCRYPTED != 0,
                    weak_crypto: false,
                    attrs: x.attrs,
                    // RAR 의 검사값은 암호·BLAKE2 에 따라 CRC32 가 아닐 수 있음 → 확실하지 않으니 넣지 않음
                    crc32: None,
                    salvage: SalvageHealth::Unchecked,
                });
            }
            Err(code) => return Err(map_code(code, &ctx, false)),
        }
        // 목록만: 내용은 건너뜀 (솔리드여도 SKIP 은 안전)
        // SAFETY: 열린 핸들
        let r = unsafe { ffi::RARProcessFile(h.0, ffi::RAR_SKIP, std::ptr::null(), std::ptr::null()) };
        if r != ffi::ERAR_SUCCESS {
            return Err(map_code(r, &ctx, false));
        }
    }
    Ok(out)
}

pub(crate) fn extract(listing: &ArchiveListing, plan: &Plan, sink: &mut Sink<'_>, pw: Option<&Secret>) -> Result<()> {
    let _g = unrar_lock();
    let mut ctx = new_ctx(pw);
    // 수명 표기를 지워 raw 포인터로 넘김 (이 함수가 끝나기 전에만 콜백이 불림)
    #[allow(clippy::unnecessary_cast)]
    {
        ctx.sink = sink as *mut Sink<'_> as *mut Sink<'static>;
    }
    let (h, _flags) = open(listing.parts.first(), &mut ctx, ffi::RAR_OM_EXTRACT)?;
    let mut hd = Box::<ffi::HeaderDataEx>::default();
    let mut idx = 0usize;
    let mut next = 0usize;
    // 이미 푼 파일: 압축 안 이름 → 임시 폴더 안 경로 (하드 링크·파일 복사가 가리킬 때 내용을 복사)
    let mut done: std::collections::HashMap<String, Option<PathBuf>> = std::collections::HashMap::new();
    loop {
        let hdr = match read_header(&h, &mut hd) {
            Ok(None) => break,
            Ok(Some(x)) => x,
            Err(code) => return Err(map_code(code, &ctx, false)),
        };
        sink.ctl.check()?;
        while next < plan.items.len() && plan.items[next].index < idx {
            next += 1;
        }
        let want: Option<&Planned> = plan.items.get(next).filter(|p| p.index == idx);
        idx += 1;
        if hdr.redir == FSREDIR_HARDLINK || hdr.redir == FSREDIR_FILECOPY {
            // 데이터가 없는 항목: 건너뛰고, 고른 항목이면 가리키는 파일의 내용을 복사
            // SAFETY: 열린 핸들
            let r = unsafe { ffi::RARProcessFile(h.0, ffi::RAR_SKIP, std::ptr::null(), std::ptr::null()) };
            if r != ffi::ERAR_SUCCESS {
                return Err(map_code(r, &ctx, false));
            }
            if let Some(it) = want.filter(|it| it.kind == EntryKind::File) {
                let target = normalize_name(&hdr.redir_name.replace('\\', "/"));
                match done.get(&target) {
                    Some(Some(src)) => {
                        sink.settle_writes()?;
                        let mut f = std::fs::File::open(src)?;
                        sink.write_file(it, &mut f)?;
                    }
                    // 검사만 할 때: 가리키는 파일이 이미 검사를 통과했으면 이것도 통과
                    Some(None) => {
                        sink.files += 1;
                        sink.ctl.add_file();
                    }
                    None => {
                        return Err(Error::Unsupported(t!("「{a0}」은(는) 압축 안의 다른 파일 「{a1}」과(와) 같은 내용이에요. 그 파일도 함께 골라 풀어 주세요", a0 = it.raw_name, a1 = target)));
                    }
                }
                done.insert(normalize_name(&hdr.name), if sink.discard { None } else { Some(sink.target_path(&it.comps)) });
            }
            continue;
        }
        let (op, wanted_file) = match want {
            Some(it) if it.kind == EntryKind::File => (ffi::RAR_TEST, Some(it)),
            Some(it) if it.kind == EntryKind::Dir => {
                sink.make_dir(it)?;
                (ffi::RAR_SKIP, None)
            }
            _ => (ffi::RAR_SKIP, None),
        };
        if let Some(it) = wanted_file {
            ctx.cur = Some(sink.begin_file(it)?);
        }
        // SAFETY: 열린 핸들. RAR_TEST 는 디스크에 쓰지 않고 데이터를 콜백으로만 넘긴다.
        let r = unsafe { ffi::RARProcessFile(h.0, op, std::ptr::null(), std::ptr::null()) };
        let finished = ctx.cur.take();
        if let Some(e) = ctx.err.take() {
            return Err(e);
        }
        if r != ffi::ERAR_SUCCESS {
            let e = map_code(r, &ctx, hdr.flags & ffi::RHDF_ENCRYPTED != 0);
            // '손상된 파일만 빼고 풀기': 이 항목만 지우고 다음 항목으로 (암호 오류·형식 오류는 그대로 멈춤)
            if let (Some(of), Some(it), Error::Damaged(_)) = (finished, wanted_file, &e) {
                sink.abandon(it, of, e)?;
                continue;
            }
            return Err(e);
        }
        if let Some(of) = finished {
            sink.end_file(of)?;
            if let Some(it) = wanted_file {
                done.insert(normalize_name(&hdr.name), if sink.discard { None } else { Some(sink.target_path(&it.comps)) });
            }
        }
    }
    Ok(())
}
