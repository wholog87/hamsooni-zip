//! 7-Zip 읽기 엔진 연결 (CAB · LZH · ARJ · WIM · UDF · CPIO · RPM · DEB · XAR · DMG · MSI · CHM · VHD · 디스크 이미지 …).
//! 엔진(C++)은 정적으로 묶여 있고, 입력은 `read(pos)` 콜백, 출력은 `write` 콜백뿐이다 — 파일/네트워크에 직접 접근하지 않는다.
//! 풀기는 다른 형식과 똑같이 `Sink`(경로 검사·스트리밍 폭탄 방어·임시 폴더)로만 쓴다.
//! 수명 주의: 엔진 핸들은 이 모듈 안에서만 만들고 닫는다.

use crate::t;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io::{BufReader, Read, Seek, SeekFrom};

use crate::error::{Error, Result};
use crate::extract::{Plan, Planned, Sink};
use crate::model::{EntryInfo, EntryKind, SalvageHealth, SIZE_UNKNOWN};
use crate::secret::Secret;
use crate::source::{MultiReader, Parts};

mod ffi {
    use super::*;
    #[repr(C)]
    pub struct Stream {
        pub user: *mut c_void,
        pub size: u64,
        pub read: extern "C" fn(*mut c_void, u64, *mut c_void, u32, *mut u32) -> c_int,
    }
    #[repr(C)]
    pub struct Item {
        pub path: *const c_char,
        pub size: u64,
        pub packsize: u64,
        pub isdir: i32,
        pub islink: i32,
        pub encrypted: i32,
        pub skip: i32,
        pub mtime_unix: i64,
        pub attrib: u32,
    }
    #[repr(C)]
    pub struct Sink {
        pub user: *mut c_void,
        pub begin: extern "C" fn(*mut c_void, u32) -> c_int,
        pub write: extern "C" fn(*mut c_void, u32, *const c_void, u32) -> c_int,
        pub end: extern "C" fn(*mut c_void, u32, c_int) -> c_int,
    }
    extern "C" {
        pub fn hz7_open(s: *const Stream, name_hint: *const c_char, force_fmt: *const c_char, password: *const c_char, try_all: c_int, fmt_out: *mut c_char, fmt_cap: c_int, err: *mut c_int) -> *mut c_void;
        pub fn hz7_count(h: *mut c_void) -> u32;
        pub fn hz7_get_item(h: *mut c_void, idx: u32, out: *mut Item) -> c_int;
        pub fn hz7_extract(h: *mut c_void, idx: *const u32, n: u32, sink: *const Sink, password: *const c_char) -> c_int;
        pub fn hz7_close(h: *mut c_void);
        pub fn hz7_formats() -> *const c_char;
        pub fn hz7_set_name_fn(f: Option<extern "C" fn(*mut c_void, *const c_char, u32, *mut c_char, u32) -> c_int>, user: *mut c_void);
    }
}

/// 이름을 시스템 코드 페이지로 적는 형식 (LZH·ARJ·CPIO·AR·CAB …): ZIP 처럼 이름 글자를 자동으로 고른다
const LEGACY_NAME_FORMATS: &[&str] = &["Lzh", "Arj", "Cpio", "Ar", "CramFS", "Cab", "Rpm"];

/// 옛 이름 글자 고르기: 1번 훑기에서 UTF-8 아닌 이름 바이트를 모으고, 2번 훑기에서 고른 글자로 바꾼다
enum NameMode {
    Collect(Vec<Vec<u8>>),
    Decode(crate::zipname::NameEncoding),
    Off,
}

extern "C" fn name_fn(user: *mut c_void, raw: *const c_char, len: u32, out: *mut c_char, cap: u32) -> c_int {
    crate::diag::ffi_guard(-1, || {
        // SAFETY: user 는 Engine::list 가 살아 있는 동안의 NameMode, raw 는 엔진이 준 len 바이트
        let mode = unsafe { &mut *(user as *mut NameMode) };
        let raw = unsafe { std::slice::from_raw_parts(raw as *const u8, len as usize) };
        match mode {
            NameMode::Collect(v) => {
                if std::str::from_utf8(raw).is_err() && v.len() < 5000 {
                    v.push(raw.to_vec());
                }
                -1
            }
            NameMode::Decode(enc) => {
                let s = crate::zipname::decode_name(raw, false, *enc);
                if s.len() > cap as usize {
                    return -1;
                }
                // SAFETY: out 은 cap 바이트를 쓸 수 있다
                unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), out as *mut u8, s.len()) };
                s.len() as c_int
            }
            NameMode::Off => -1,
        }
    })
    .0
}

/// 걸어 둔 이름 함수: 목록이 끝나면 (오류로 빠져나가도) 뗀다. 상태는 엔진 콜백과 같은 포인터로만 만진다
struct NameHook(*mut NameMode);
impl NameHook {
    fn new() -> NameHook {
        let m = Box::into_raw(Box::new(NameMode::Collect(Vec::new())));
        // SAFETY: m 은 NameHook 이 버려질 때까지 살아 있다
        unsafe { ffi::hz7_set_name_fn(Some(name_fn), m as *mut c_void) };
        NameHook(m)
    }
    /// 모은 옛 이름으로 글자를 고른다 (없으면 원래 방식)
    fn choose(&self) {
        // SAFETY: 엔진 호출이 없는 사이에만 만진다 (같은 스레드)
        let m = unsafe { &mut *self.0 };
        if let NameMode::Collect(raws) = m {
            let refs: Vec<&[u8]> = raws.iter().map(|v| v.as_slice()).collect();
            let next = if refs.is_empty() { NameMode::Off } else { NameMode::Decode(crate::zipname::resolve_auto(&refs, crate::zipname::system_default())) };
            *m = next;
        }
    }
}
impl Drop for NameHook {
    fn drop(&mut self) {
        // SAFETY: 이 스레드의 이름 함수를 끈 뒤 상태를 버린다
        unsafe {
            ffi::hz7_set_name_fn(None, std::ptr::null_mut());
            drop(Box::from_raw(self.0));
        }
    }
}

/// 콜백 안에서 난 패닉 → 손상된 파일로 알린다 (패닉이 C++ 엔진을 지나가면 되감을 수 없어 프로세스가 끝나므로 콜백에서 잡는다)
fn panic_error() -> Error {
    Error::Damaged(t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into())
}

/// 엔진이 읽는 입력: 분할 조각을 이어 붙인 읽기+되감기
struct Src {
    rd: BufReader<MultiReader>,
    pos: u64,
    /// 앞에 붙은 실행 파일(SFX) 길이: 엔진에는 이 뒤부터 보인다
    base: u64,
}

extern "C" fn src_read(user: *mut c_void, pos: u64, buf: *mut c_void, len: u32, got: *mut u32) -> c_int {
    let (r, panic) = crate::diag::ffi_guard(1, || src_read_body(user, pos, buf, len, got));
    let _ = panic;
    r
}
fn src_read_body(user: *mut c_void, pos: u64, buf: *mut c_void, len: u32, got: *mut u32) -> c_int {
    // SAFETY: user 는 Engine 이 소유한 Box<Src> 이고, 엔진은 hz7_open~hz7_close 사이에서만 호출한다.
    let s = unsafe { &mut *(user as *mut Src) };
    // SAFETY: 엔진이 넘긴 buf 는 len 바이트 쓸 수 있다.
    let out = unsafe { std::slice::from_raw_parts_mut(buf as *mut u8, len as usize) };
    let pos = pos + s.base;
    if s.pos != pos {
        if s.rd.seek(SeekFrom::Start(pos)).is_err() {
            return 1;
        }
        s.pos = pos;
    }
    let mut total = 0usize;
    while total < out.len() {
        match s.rd.read(&mut out[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return 1,
        }
    }
    s.pos += total as u64;
    // SAFETY: got 는 유효한 출력 포인터
    unsafe { *got = total as u32 };
    0
}

pub struct Engine {
    h: *mut c_void,
    _src: Box<Src>,
    pub fmt: String,
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: open 이 돌려준 핸들을 한 번만 닫는다.
        unsafe { ffi::hz7_close(self.h) };
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// 형식 이름 → 사람이 보는 이름
pub fn label_of(fmt: &str) -> &'static str {
    match fmt {
        "Udf" => "ISO(UDF)",
        "Iso" => "ISO",
        "Cab" => "CAB",
        "Lzh" => "LZH",
        "Arj" => "ARJ",
        "wim" => "WIM",
        "Cpio" => "CPIO",
        "Rpm" => "RPM",
        "Ar" => "DEB/AR",
        "Xar" => "XAR/PKG",
        "Dmg" => "DMG",
        "Compound" => t!("MSI/복합 문서"),
        "Chm" => "CHM",
        "VHD" => "VHD",
        "VHDX" => "VHDX",
        "VMDK" => "VMDK",
        "VDI" => "VDI",
        "QCOW" => "QCOW",
        "FAT" => t!("FAT 이미지"),
        "NTFS" => t!("NTFS 이미지"),
        "Ext" => t!("EXT 이미지"),
        "HFS" => t!("HFS 이미지"),
        "APFS" => t!("APFS 이미지"),
        "SquashFS" => "SquashFS",
        "CramFS" => "CramFS",
        "Nsis" => t!("NSIS 설치 파일"),
        "MsLZ" => "MSLZ",
        "Z" => "Z",
        "Ppmd" => "PPMd",
        "GPT" | "MBR" | "APM" => t!("디스크 이미지"),
        "zip" => "ZIP",
        "7z" => "7Z",
        "7z-sfx" => t!("7Z (자동 풀기)"),
        "rar" | "Rar5" => "RAR",
        "tar" => "TAR",
        "gzip" => "GZ",
        "bzip2" => "BZ2",
        "xz" => "XZ",
        "zstd" => "ZST",
        "lzma" => "LZMA",
        _ => t!("기타"),
    }
}

/// 앞부분(최대 4MB)에서 7z 서명을 찾아, 시작 헤더 CRC 가 맞는 위치를 돌려준다 (자기압축 exe 용)
pub fn find_7z_sig(parts: &Parts) -> Option<u64> {
    let mut rd = MultiReader::open(&parts.paths).ok()?;
    let mut buf = vec![0u8; 4 << 20];
    let mut got = 0;
    while got < buf.len() {
        match rd.read(&mut buf[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    let b = &buf[..got];
    let sig = [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C];
    let mut i = 0;
    while i + 32 <= b.len() {
        if b[i..i + 6] == sig && b[i + 6] == 0 {
            let crc = crate::le::u32(b, i + 8);
            if crc32fast_like(&b[i + 12..i + 32]) == crc {
                return Some(i as u64);
            }
        }
        i += 1;
    }
    None
}

fn crc32fast_like(d: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in d {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// 엔진이 인식하는 형식 이름 목록(디버그용)
pub fn formats() -> String {
    // SAFETY: 정적 문자열을 돌려준다
    unsafe { CStr::from_ptr(ffi::hz7_formats()) }.to_string_lossy().into_owned()
}

impl Engine {
    /// `force` 가 있으면 그 형식으로만, 없으면 서명→확장자 순으로 시도한다.
    pub fn open(parts: &Parts, force: Option<&str>, pw: Option<&Secret>, try_all: bool) -> Result<Engine> {
        let mr = MultiReader::open(&parts.paths)?;
        let mut size = mr.len();
        // 7z 자기압축(SFX): 앞의 실행 파일 부분을 건너뛰고 7z 머리부터 보여 준다
        let mut base = 0;
        let mut force = force;
        if force == Some("7z-sfx") {
            base = find_7z_sig(parts).ok_or_else(|| Error::Unsupported(t!("압축 파일이 아니에요").into()))?;
            size -= base;
            force = Some("7z");
        }
        let mut src = Box::new(Src { rd: BufReader::with_capacity(128 * 1024, mr), pos: 0, base });
        let stream = ffi::Stream { user: src.as_mut() as *mut Src as *mut c_void, size, read: src_read };
        let name = parts.first().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let hint = cstr(&name);
        let force_c = force.map(cstr);
        let pw_c = pw.filter(|p| !p.is_empty()).map(|p| cstr(&p.as_string()));
        let mut fmt = [0 as c_char; 32];
        let mut err: c_int = 0;
        // SAFETY: 모든 포인터는 이 호출 동안 유효. 스트림 콜백은 src 를 가리키며 Engine 이 src 를 소유한다.
        let h = unsafe {
            ffi::hz7_open(
                &stream,
                hint.as_ptr(),
                force_c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                pw_c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                try_all as c_int,
                fmt.as_mut_ptr(),
                fmt.len() as c_int,
                &mut err,
            )
        };
        if h.is_null() {
            return Err(match err {
                2 => Error::PasswordRequired,
                3 => Error::WrongPassword,
                4 => Error::Format(t!("압축 파일이 손상되었거나 읽을 수 없어요").into()),
                _ => Error::Format(t!("압축 파일이 손상되었거나 읽을 수 없어요").into()),
            });
        }
        // SAFETY: 엔진이 NUL 로 끝낸 문자열을 썼다
        let fmt = unsafe { CStr::from_ptr(fmt.as_ptr()) }.to_string_lossy().into_owned();
        Ok(Engine { h, _src: src, fmt })
    }

    /// 목록: (엔진 항목 번호, 항목). 풀지 않는 항목(대체 스트림 등)은 빼므로 번호가 연속이 아닐 수 있다.
    pub fn list(&self) -> Vec<(u32, EntryInfo)> {
        // SAFETY: 열린 핸들
        let n = unsafe { ffi::hz7_count(self.h) };
        let hook = LEGACY_NAME_FORMATS.contains(&self.fmt.as_str()).then(NameHook::new);
        if let Some(h) = &hook {
            for i in 0..n {
                let mut it = std::mem::MaybeUninit::<ffi::Item>::zeroed();
                // SAFETY: 이름만 훑는다 (아래 목록과 같은 호출)
                unsafe { ffi::hz7_get_item(self.h, i, it.as_mut_ptr()) };
            }
            h.choose();
        }
        let mut out = Vec::with_capacity((n as usize).min(1 << 20));
        for i in 0..n {
            let mut it = std::mem::MaybeUninit::<ffi::Item>::zeroed();
            // SAFETY: it 는 쓸 수 있는 구조체. path 포인터는 다음 호출 전까지 유효.
            if unsafe { ffi::hz7_get_item(self.h, i, it.as_mut_ptr()) } != 0 {
                continue;
            }
            // SAFETY: 위에서 채워짐
            let it = unsafe { it.assume_init() };
            if it.skip != 0 {
                continue;
            }
            // SAFETY: 엔진이 UTF-8 NUL 종료 문자열을 줬다
            let raw = if it.path.is_null() { String::new() } else { unsafe { CStr::from_ptr(it.path) }.to_string_lossy().into_owned() };
            let path = crate::open::normalize_name(&raw);
            let kind = if it.isdir != 0 {
                EntryKind::Dir
            } else if it.islink != 0 {
                EntryKind::Symlink
            } else {
                EntryKind::File
            };
            let modified = if it.mtime_unix == i64::MIN { None } else { crate::platform::unix_secs_to_stamp(it.mtime_unix) };
            out.push((
                i,
                EntryInfo {
                    path,
                    kind,
                    size: if it.size == u64::MAX { SIZE_UNKNOWN } else { it.size },
                    compressed: if it.packsize == u64::MAX { 0 } else { it.packsize },
                    modified,
                    encrypted: it.encrypted != 0,
                    weak_crypto: false,
                    attrs: 0,
                    crc32: None,
                    salvage: SalvageHealth::Unchecked,
                },
            ));
        }
        out
    }
}

struct Ctx<'a, 'b> {
    sink: &'a mut Sink<'b>,
    by_eng: HashMap<u32, &'a Planned>,
    cur: Option<crate::extract::OutFile>,
    err: Option<Error>,
    /// 암호화된 항목의 엔진 번호 (암호가 틀리면 보통 '압축 방식 오류/CRC 오류'로 나타나므로 암호 오류로 바꿔 알려 줌)
    enc: std::collections::HashSet<u32>,
    /// 끝까지 쓰였거나 손상으로 적힌 엔진 번호. 엔진이 아무 말 없이 건너뛴 항목을 찾으려고 (앞이 잘린 ZIP 에서 첫 파일이 조용히 빠졌음)
    done: std::collections::HashSet<u32>,
}

extern "C" fn cb_begin(user: *mut c_void, idx: u32) -> c_int {
    let (r, panic) = crate::diag::ffi_guard(1, || cb_begin_body(user, idx));
    if panic.is_some() {
        // SAFETY: 본문과 같은 포인터 (본문은 이미 끝났다)
        let c = unsafe { &mut *(user as *mut Ctx<'static, 'static>) };
        c.err = Some(panic_error());
    }
    r
}
fn cb_begin_body(user: *mut c_void, idx: u32) -> c_int {
    // SAFETY: user 는 extract 의 스택에 있는 Ctx. 엔진은 extract 호출이 끝나기 전에만 부른다.
    let c = unsafe { &mut *(user as *mut Ctx<'static, 'static>) };
    let Some(p) = c.by_eng.get(&idx).copied() else { return 1 };
    match c.sink.begin_file(p) {
        Ok(o) => {
            c.cur = Some(o);
            0
        }
        Err(e) => {
            c.err = Some(e);
            1
        }
    }
}

extern "C" fn cb_write(user: *mut c_void, _idx: u32, data: *const c_void, len: u32) -> c_int {
    let (r, panic) = crate::diag::ffi_guard(1, || cb_write_body(user, _idx, data, len));
    if panic.is_some() {
        // SAFETY: 본문과 같은 포인터 (본문은 이미 끝났다)
        let c = unsafe { &mut *(user as *mut Ctx<'static, 'static>) };
        c.err = Some(panic_error());
    }
    r
}
fn cb_write_body(user: *mut c_void, _idx: u32, data: *const c_void, len: u32) -> c_int {
    // SAFETY: 위와 같음
    let c = unsafe { &mut *(user as *mut Ctx<'static, 'static>) };
    // SAFETY: 엔진이 len 바이트 유효한 data 를 넘김
    let d = unsafe { std::slice::from_raw_parts(data as *const u8, len as usize) };
    let Some(of) = c.cur.as_mut() else { return 1 };
    match c.sink.push(of, d) {
        Ok(()) => 0,
        Err(e) => {
            c.err = Some(e);
            1
        }
    }
}

extern "C" fn cb_end(user: *mut c_void, _idx: u32, res: c_int) -> c_int {
    let (r, panic) = crate::diag::ffi_guard(1, || cb_end_body(user, _idx, res));
    if panic.is_some() {
        // SAFETY: 본문과 같은 포인터 (본문은 이미 끝났다)
        let c = unsafe { &mut *(user as *mut Ctx<'static, 'static>) };
        c.err = Some(panic_error());
    }
    r
}
fn cb_end_body(user: *mut c_void, _idx: u32, res: c_int) -> c_int {
    // SAFETY: 위와 같음
    let c = unsafe { &mut *(user as *mut Ctx<'static, 'static>) };
    let Some(of) = c.cur.take() else { return 0 };
    if res != 0 {
        c.err = Some(match res {
            9 => Error::WrongPassword,
            1..=3 if c.enc.contains(&_idx) => Error::WrongPassword,
            1 => Error::Unsupported(t!("이 압축 방식은 지원하지 않아요").into()),
            3 => Error::Damaged(t!("'{a0}' 검사값이 맞지 않아요 (손상된 파일)", a0 = of_name(&c.by_eng, _idx))),
            _ => Error::Damaged(t!("'{a0}' 데이터가 손상되었어요", a0 = of_name(&c.by_eng, _idx))),
        });
        // '손상된 파일만 빼고 풀기': 손상 항목만 지우고 계속
        if let Some((p, e)) = c.by_eng.get(&_idx).copied().and_then(|p| c.err.take_if(|e| matches!(e, Error::Damaged(_))).map(|e| (p, e))) {
            return match c.sink.abandon(p, of, e) {
                Ok(()) => {
                    c.done.insert(_idx);
                    0
                }
                Err(e) => {
                    c.err = Some(e);
                    1
                }
            };
        }
        return 1;
    }
    match c.sink.end_file(of) {
        Ok(()) => {
            c.done.insert(_idx);
            0
        }
        Err(e) => {
            c.err = Some(e);
            1
        }
    }
}

fn of_name(m: &HashMap<u32, &Planned>, idx: u32) -> String {
    m.get(&idx).map(|p| p.raw_name.clone()).unwrap_or_default()
}

/// 목록(open 시점의 listing.entries)과 같은 순서의 (엔진 번호) 표를 다시 만들어 풀기
pub(crate) fn extract(listing_parts: &Parts, force: &str, plan: &Plan, sink: &mut Sink<'_>, pw: Option<&Secret>) -> Result<()> {
    let r = extract_with(listing_parts, force, plan, sink, pw);
    // 한글 등 ASCII 가 아닌 ZIP 암호: UTF-8 로 틀리면, 아직 아무것도 쓰지 않았을 때만 옛 윈도우 프로그램의 CP949 바이트로 한 번 더 (ZIP 읽기 길과 같은 규칙)
    if matches!(r, Err(Error::WrongPassword)) && force == "zip" && sink.files == 0 && sink.total_written == 0 {
        if let Some(alt) = pw.and_then(crate::extract::zip_password_alt) {
            // 엔진은 받은 글자를 UTF-8 로 되돌리므로 CP949 바이트를 그대로 넘길 수 없다 → 바이트마다 같은 번호의 글자(U+00xx)로 바꿔 넘기고,
            // 엔진(ZipHandler)은 이 표시가 켜진 동안 글자마다 아래 1바이트를 암호 바이트로 쓴다. 표시는 끝나면 반드시 끈다.
            let latin1 = Secret::new(&alt.as_bytes().iter().map(|&b| b as char).collect::<String>());
            let _flag = Cp949Flag::on();
            return extract_with(listing_parts, force, plan, sink, Some(&latin1));
        }
    }
    r
}

extern "C" {
    fn hz7_set_zip_password_cp949(on: c_int);
}

/// 엔진의 ZIP 암호를 CP949 바이트로 쓰게 하는 표시. 이 표시가 살아 있는 동안만 켜져 있다.
struct Cp949Flag;
impl Cp949Flag {
    fn on() -> Self {
        // SAFETY: 표시는 스레드별 값이고 이 호출은 값을 바꾸기만 한다
        unsafe { hz7_set_zip_password_cp949(1) };
        Cp949Flag
    }
}
impl Drop for Cp949Flag {
    fn drop(&mut self) {
        // SAFETY: 위와 같음
        unsafe { hz7_set_zip_password_cp949(0) };
    }
}

fn extract_with(listing_parts: &Parts, force: &str, plan: &Plan, sink: &mut Sink<'_>, pw: Option<&Secret>) -> Result<()> {
    let eng = Engine::open(listing_parts, Some(force), pw, false)?;
    let map = eng.list();
    let mut by_eng: HashMap<u32, &Planned> = HashMap::new();
    let mut want: Vec<u32> = Vec::new();
    for it in &plan.items {
        let Some((ei, _)) = map.get(it.index) else { return Err(Error::Format(t!("목록이 달라졌어요").into())) };
        match it.kind {
            EntryKind::Dir => sink.make_dir(it)?,
            EntryKind::File => {
                by_eng.insert(*ei, it);
                want.push(*ei);
            }
            _ => {}
        }
    }
    want.sort_unstable();
    want.dedup();
    if want.is_empty() {
        return Ok(());
    }
    let enc = map.iter().filter(|(_, e)| e.encrypted).map(|(i, _)| *i).collect();
    let mut ctx = Ctx { sink, by_eng, cur: None, err: None, enc, done: std::collections::HashSet::new() };
    let s = ffi::Sink { user: &mut ctx as *mut Ctx<'_, '_> as *mut c_void, begin: cb_begin, write: cb_write, end: cb_end };
    let pw_c = pw.filter(|p| !p.is_empty()).map(|p| cstr(&p.as_string()));
    // SAFETY: ctx 와 s 는 이 호출이 끝날 때까지 살아 있다. 콜백은 이 스레드에서 동기적으로 불린다.
    let r = unsafe { ffi::hz7_extract(eng.h, want.as_ptr(), want.len() as u32, &s, pw_c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr())) };
    if let Some(e) = ctx.err.take() {
        return Err(e);
    }
    if r == 0 {
        // 목록에는 있는데 엔진이 꺼내 주지 않은 파일: 성공으로 넘기지 않는다 (손상된 파일만 빼고 풀기면 그 파일만 손상으로 적음)
        for i in want.iter().filter(|i| !ctx.done.contains(i)) {
            let Some(p) = ctx.by_eng.get(i).copied() else { continue };
            let e = Error::Damaged(t!("'{a0}' 파일의 데이터를 찾지 못해서 풀지 못했어요. 압축 파일 앞부분이 잘렸거나 손상됐을 수 있어요", a0 = p.raw_name));
            if !ctx.sink.can_skip(p, &e) {
                return Err(e);
            }
            ctx.sink.note_damaged(p, &e);
        }
    }
    match r {
        0 => Ok(()),
        1 => Err(Error::Cancelled),
        2 => Err(Error::WrongPassword),
        _ => Err(Error::Format(t!("압축을 푸는 중 오류가 났어요 (손상된 파일일 수 있어요)").into())),
    }
}

/// 서명/확장자로 엔진이 열 수 있는 형식인지 보고, 열리면(또는 암호만 필요하면) 형식 이름을 돌려준다.
pub fn sniff(parts: &Parts) -> Option<String> {
    match Engine::open(parts, None, None, false) {
        Ok(e) => Some(e.fmt.clone()),
        Err(Error::PasswordRequired) | Err(Error::WrongPassword) => None,
        Err(_) => None,
    }
}

pub fn list_for(parts: &Parts, force: &str, pw: Option<&Secret>) -> Result<Vec<EntryInfo>> {
    let eng = Engine::open(parts, Some(force), pw, false)?;
    Ok(eng.list().into_iter().map(|(_, e)| e).collect())
}

/// 엔진 형식 이름을 `'static` 으로 (ArchiveKind 가 Copy 라서)
pub fn static_name(fmt: &str) -> Option<&'static str> {
    const NAMES: &[&str] = &[
        "7z", "7z-sfx", "zip", "rar", "Rar5", "tar", "gzip", "bzip2", "xz", "zstd", "lzma", "Z", "Cab", "Lzh", "Arj", "wim", "Cpio", "Rpm", "Ar", "Xar", "Dmg", "Compound", "Chm", "VHD", "VHDX", "VMDK", "VDI", "QCOW", "Udf", "Iso", "FAT",
        "NTFS", "Ext", "HFS", "APFS", "SquashFS", "CramFS", "Nsis", "MsLZ", "Ppmd", "Sparse", "GPT", "MBR", "APM", "Mub",
    ];
    NAMES.iter().copied().find(|n| *n == fmt)
}

// ------------------------------------------------------------------ 겹쳐 담긴 형식 풀어 열기 (RPM→cpio, DEB→tar, DMG/VHD/VMDK…→파일시스템)

struct Dump {
    f: std::fs::File,
    written: u64,
    cap: u64,
    err: Option<Error>,
}

extern "C" fn dump_begin(_u: *mut c_void, _i: u32) -> c_int {
    crate::diag::ffi_guard(1, || 0).0
}
extern "C" fn dump_write(user: *mut c_void, _i: u32, data: *const c_void, len: u32) -> c_int {
    let (r, panic) = crate::diag::ffi_guard(1, || dump_write_body(user, _i, data, len));
    if panic.is_some() {
        // SAFETY: 본문과 같은 포인터 (본문은 이미 끝났다)
        let d = unsafe { &mut *(user as *mut Dump) };
        d.err = Some(panic_error());
    }
    r
}
fn dump_write_body(user: *mut c_void, _i: u32, data: *const c_void, len: u32) -> c_int {
    // SAFETY: user 는 dump_item 의 스택에 있는 Dump
    let d = unsafe { &mut *(user as *mut Dump) };
    // SAFETY: 엔진이 len 바이트 유효한 data 를 넘김
    let b = unsafe { std::slice::from_raw_parts(data as *const u8, len as usize) };
    d.written += b.len() as u64;
    if d.written > d.cap {
        d.err = Some(Error::Format(t!("안에 든 파일이 너무 커서 풀기를 멈췄어요 (압축 폭탄 방어)").into()));
        return 1;
    }
    use std::io::Write;
    match d.f.write_all(b) {
        Ok(()) => 0,
        Err(e) => {
            d.err = Some(Error::Io(e));
            1
        }
    }
}
extern "C" fn dump_end(_u: *mut c_void, _i: u32, res: c_int) -> c_int {
    crate::diag::ffi_guard(1, || if res != 0 { 1 } else { 0 }).0
}

/// 항목 하나를 파일로 그대로 내보낸다 (겹침 풀기 전용 · 임시 폴더 안)
fn dump_item(eng: &Engine, idx: u32, out: &std::path::Path, cap: u64) -> Result<u64> {
    let f = std::fs::OpenOptions::new().write(true).create_new(true).open(out)?;
    let mut d = Dump { f, written: 0, cap, err: None };
    let s = ffi::Sink { user: &mut d as *mut Dump as *mut c_void, begin: dump_begin, write: dump_write, end: dump_end };
    // SAFETY: d 와 s 는 호출 동안 살아 있고 콜백은 동기적으로 불린다
    let r = unsafe { ffi::hz7_extract(eng.h, &idx, 1, &s, std::ptr::null()) };
    if let Some(e) = d.err.take() {
        return Err(e);
    }
    if r != 0 {
        return Err(Error::Format(t!("안에 든 파일을 꺼내지 못했어요 (손상됐거나 암호가 필요할 수 있어요)").into()));
    }
    Ok(d.written)
}

/// 겹침 형식이면 안쪽 파일을 임시 폴더로 꺼내 (경로, 임시 폴더 보관자) 를 돌려준다. 겹침이 아니면 None.
pub fn unwrap_nested(parts: &Parts, fmt: &str, limits: &crate::limits::Limits, is_inner_ok: &dyn Fn(&Parts) -> bool, origin: &std::path::Path) -> Result<Option<(std::path::PathBuf, crate::tempdir::TempRun)>> {
    let container = matches!(fmt, "Rpm" | "Ar" | "Dmg" | "VHD" | "VHDX" | "VMDK" | "VDI" | "QCOW" | "Sparse" | "MBR" | "GPT" | "APM");
    if !container {
        return Ok(None);
    }
    // 압축 파일 정리는 임시 파일을 만들지 않는다
    if limits.listing_no_temp {
        return Err(crate::error::Error::Format(crate::t!("임시로 꺼내 봐야 읽을 수 있는 압축 파일이에요").into()));
    }
    let eng = Engine::open(parts, Some(fmt), None, false)?;
    let items = eng.list();
    let mut files: Vec<(u32, &EntryInfo)> = items.iter().filter(|(_, e)| e.kind == EntryKind::File).map(|(i, e)| (*i, e)).collect();
    if fmt == "Ar" {
        // DEB: control.tar.* + data.tar.* 가 있을 때만 (일반 .a 정적 라이브러리는 그대로 목록)
        let has_ctrl = files.iter().any(|(_, e)| e.path.starts_with("control.tar"));
        files.retain(|(_, e)| e.path.starts_with("data.tar"));
        if !has_ctrl || files.len() != 1 {
            return Ok(None);
        }
    } else if files.is_empty() {
        return Ok(None);
    }
    // 큰 것부터 (디스크 이미지의 큰 파티션이 본문)
    files.sort_by_key(|(_, e)| std::cmp::Reverse(if e.size == SIZE_UNKNOWN { 0 } else { e.size }));
    let root = crate::tempdir::TempRoot::locate();
    let run = root.new_run()?;
    for (i, e) in files.into_iter().take(8) {
        let ext: String = e.path.rsplit('.').next().filter(|x| x.len() <= 8 && x.bytes().all(|b| b.is_ascii_alphanumeric())).map(|x| format!(".{x}")).unwrap_or_default();
        let name = format!("inner{ext}");
        let Ok(out) = run.join_contained(&name) else { continue };
        match dump_item(&eng, i, &out, limits.listing_cap_bytes) {
            Ok(_) => {}
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(_) => {
                if out.exists() {
                    std::fs::remove_file(&out).ok();
                }
                continue;
            }
        }
        if !run.contains_file(&out) {
            std::fs::remove_file(&out).ok();
            continue;
        }
        crate::platform::copy_zone_identifier(origin, &out);
        if is_inner_ok(&Parts::single(&out)) {
            return Ok(Some((out, run)));
        }
        std::fs::remove_file(&out).ok();
    }
    Ok(None)
}
