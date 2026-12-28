//! TAR 계열(.tar .tar.gz/.tgz .tar.bz2 .tar.xz .tar.zst) + 단일 파일 압축(.gz .bz2 .xz .zst) 목록·풀기.
//! 스트림이라 "목록 읽기" 때 한 번 끝까지 풀어 머리말만 훑는다(이때도 풀린 양을 세어 폭탄을 막는다).

use crate::t;
use std::cell::Cell;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::rc::Rc;

use crate::error::{Error, Result};
use crate::extract::{Plan, Sink};
use crate::limits::Limits;
use crate::model::{Comp, Control, EntryInfo, EntryKind, SalvageHealth, Stamp, SIZE_UNKNOWN};
use crate::source::{MultiReader, Parts};

/// 바깥 압축을 풀어 주는 읽기기 (분할 조각도 이어서)
pub fn decoder(parts: &Parts, comp: Comp) -> Result<Box<dyn Read>> {
    decode(BufReader::with_capacity(256 * 1024, MultiReader::open(&parts.paths)?), comp)
}

/// 압축 파일에서 읽은 양으로 진행을 세는 읽기기 (풀 크기를 모를 때·목록을 읽을 때). 읽기마다 멈춤·취소를 본다
fn counted_decoder(parts: &Parts, comp: Comp, ctl: &Control) -> Result<Box<dyn Read>> {
    let src = CountIn { inner: MultiReader::open(&parts.paths)?, ctl: ctl.clone() };
    decode(BufReader::with_capacity(256 * 1024, src), comp)
}

struct CountIn<R> {
    inner: R,
    ctl: Control,
}

impl<R: Read> Read for CountIn<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.ctl.check().is_err() {
            return Err(crate::error::io_cancelled());
        }
        let n = self.inner.read(buf)?;
        self.ctl.add_done(n as u64);
        Ok(n)
    }
}

/// 읽다 난 오류가 취소 때문이면 취소로
/// 읽기 오류가 취소나 폭탄 한도 때문인가. 그렇다면 끊김(경고)으로 삼키지 않고 그 오류로 멈춘다
fn stop_err(e: &io::Error) -> Option<Error> {
    if crate::error::is_io_cancelled(e) {
        return Some(Error::Cancelled);
    }
    if is_bomb(e) {
        if let Some(b) = e.get_ref().and_then(|i| i.downcast_ref::<BombMarker>()) {
            return Some(Error::Bomb(b.0.to_string()));
        }
    }
    None
}

fn cancel_or(ctl: &Control, e: Error) -> Error {
    if ctl.is_cancelled() {
        Error::Cancelled
    } else {
        e
    }
}

fn decode<R: io::BufRead + 'static>(raw: R, comp: Comp) -> Result<Box<dyn Read>> {
    Ok(match comp {
        Comp::None => Box::new(raw),
        Comp::Gz => Box::new(flate2::read::MultiGzDecoder::new(raw)),
        Comp::Bz2 => Box::new(bzip2::read::MultiBzDecoder::new(raw)),
        Comp::Xz => Box::new(lzma_rust2::XzReader::new_mem_limit(raw, true, 512 * 1024)),
        Comp::Zst => Box::new(zstd_reader(raw)?),
        Comp::Z => Box::new(crate::streamcodec::ZReader::new(raw)?),
        Comp::Lzip => crate::streamcodec::lzip(raw)?,
        Comp::Lzma => crate::streamcodec::lzma_alone(raw)?,
        Comp::Lz4 => crate::streamcodec::lz4(raw),
    })
}

/// zstd 긴 거리 모드(--long=31)로 만든 파일: 7-Zip 처럼 창 2GB 까지 읽는다 (기본 128MB 면 '망가짐'으로 보였음)
fn zstd_reader<R: io::BufRead>(raw: R) -> io::Result<zstd::stream::read::Decoder<'static, R>> {
    let mut d = zstd::stream::read::Decoder::with_buffer(raw)?;
    d.window_log_max(31)?;
    Ok(d)
}

/// 풀려 나오는 바이트를 세어 한도를 넘으면 끊는 읽기기 (목록 단계의 폭탄 방어)
struct Guard<R> {
    inner: R,
    limits: Limits,
    archive_len: u64,
    total: u64,
    flag: Rc<Cell<OuterFlag>>,
}

impl<R: Read> Read for Guard<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.total += n as u64;
        let l = &self.limits;
        // 목록을 읽을 때는 디스크에 쓰지 않으므로 크기만으로는 막지 않는다 (큰 백업 tar.gz 도 열려야 함).
        // 아주 많이(32GB+) 풀렸는데 압축률까지 비정상이면 물어볼 수 없는 단계라 멈춘다.
        let bomb = if self.total > l.listing_cap_bytes && self.total > l.max_total_ratio.saturating_mul(self.archive_len.max(1)) {
            Some(t!("전체 압축률이 비정상적이에요"))
        } else {
            None
        };
        match bomb {
            Some(m) => Err(io::Error::other(BombMarker(m))),
            None => Ok(n),
        }
    }
}

#[derive(Debug)]
struct BombMarker(&'static str);
impl std::fmt::Display for BombMarker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for BombMarker {}

/// io 오류 안에 숨은 폭탄 표식을 Bomb 오류로, 나머지 깨진 데이터는 Format 으로
pub(crate) fn map_stream_err(e: io::Error) -> Error {
    if let Some(inner) = e.get_ref() {
        if let Some(b) = inner.downcast_ref::<BombMarker>() {
            return Error::Bomb(b.0.to_string());
        }
    }
    match e.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidInput => {
            Error::Format(t!("압축 데이터가 손상됐거나 잘렸어요", e = e))
        }
        // tar 크레이트의 형식 오류(숫자 칸이 이상함, 같은 긴 이름 두 번 등)는 운영체제 오류 번호가 없는 Other.
        // 예전엔 막연한 '파일을 읽거나 쓰지 못했어요 … 진단' 이 나왔다
        io::ErrorKind::Other if e.raw_os_error().is_none() => {
            Error::Format(t!("압축 파일 안의 파일 정보가 손상돼서 더 읽을 수 없어요", e = e))
        }
        _ => Error::Io(e),
    }
}

/// gzip 바깥이 끝 검사값까지 마쳤는지, 중간에 끊겼는지 구분하기 위한 표시
#[derive(Clone, Copy, Default)]
struct OuterFlag {
    /// 바깥 압축이 끝나기 전에 흐름이 끊김
    incomplete: bool,
    /// 끝 검사값만 다름 (잘림과는 다름)
    trailer_bad: bool,
}

/// 한 덩어리씩 읽어, 끝난 뒤에 찌꺼기가 있어도 앞 덩어리가 끝났으면 잘림으로 치지 않는다
struct TrackedGz<R: BufRead> {
    dec: Option<flate2::bufread::GzDecoder<R>>,
    members_ok: u32,
    flag: Rc<Cell<OuterFlag>>,
}

impl<R: BufRead> TrackedGz<R> {
    fn new(raw: R, flag: Rc<Cell<OuterFlag>>) -> Self {
        Self { dec: Some(flate2::bufread::GzDecoder::new(raw)), members_ok: 0, flag }
    }

    fn mark_incomplete(&self) {
        let mut f = self.flag.get();
        f.incomplete = true;
        self.flag.set(f);
    }
}

impl<R: BufRead> Read for TrackedGz<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let Some(dec) = self.dec.as_mut() else {
                return Ok(0);
            };
            match dec.read(buf) {
                Ok(0) => {
                    // 이 덩어리는 끝 검사값까지 맞음
                    self.members_ok += 1;
                    let mut raw = self.dec.take().unwrap().into_inner();
                    match raw.fill_buf() {
                        Ok(b) if b.is_empty() => return Ok(0),
                        Ok(_) => {
                            self.dec = Some(flate2::bufread::GzDecoder::new(raw));
                        }
                        Err(e) => {
                            self.mark_incomplete();
                            return Err(e);
                        }
                    }
                }
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == io::ErrorKind::InvalidInput && e.to_string().contains("checksum") => {
                    let mut f = self.flag.get();
                    f.trailer_bad = true;
                    self.flag.set(f);
                    self.dec = None;
                    return Ok(0);
                }
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                    self.mark_incomplete();
                    return Err(e);
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData) && self.members_ok > 0 => {
                    // 앞 덩어리는 끝났고, 뒤에 찌꺼기만 있음 — 잘림으로 치지 않음
                    self.dec = None;
                    return Ok(0);
                }
                Err(e) => {
                    self.mark_incomplete();
                    return Err(e);
                }
            }
        }
    }
}

fn decoder_for_tar(parts: &Parts, comp: Comp, flag: Rc<Cell<OuterFlag>>) -> Result<Box<dyn Read>> {
    if comp == Comp::Gz {
        let raw = BufReader::with_capacity(256 * 1024, MultiReader::open(&parts.paths)?);
        return Ok(Box::new(TrackedGz::new(raw, flag)));
    }
    decoder(parts, comp)
}

fn guarded(parts: &Parts, comp: Comp, limits: &Limits, archive_len: u64) -> Result<Guard<Box<dyn Read>>> {
    let flag = Rc::new(Cell::new(OuterFlag::default()));
    Ok(Guard { inner: decoder_for_tar(parts, comp, flag.clone())?, limits: limits.clone(), archive_len, total: 0, flag })
}

/// 잘린 파일을 알리는 문구 (목록·풀기 공통, 12개 언어)
pub fn stream_cut_msg() -> String {
    t!("⚠ 이 파일이 중간에 끊겼어요. 여기까지 읽은 항목만 보여요.").to_string()
}

/// 고치기·살림 훑기 한도에 걸렸을 때 쓰는 문구 (12개 언어)
pub fn entry_cap_msg(n: usize) -> String {
    t!("항목이 너무 많아서 여기까지만 살펴봤어요 (한도 {a0}개). 나머지 항목은 아직 확인하지 못했어요", a0 = n)
}

fn guarded_counted(parts: &Parts, comp: Comp, limits: &Limits, archive_len: u64, ctl: &Control) -> Result<Guard<Box<dyn Read>>> {
    let flag = Rc::new(Cell::new(OuterFlag::default()));
    let inner: Box<dyn Read> = if comp == Comp::Gz {
        let raw = BufReader::with_capacity(256 * 1024, CountIn { inner: MultiReader::open(&parts.paths)?, ctl: ctl.clone() });
        Box::new(TrackedGz::new(raw, flag.clone()))
    } else {
        counted_decoder(parts, comp, ctl)?
    };
    Ok(Guard { inner, limits: limits.clone(), archive_len, total: 0, flag })
}

/// tar 읽기기: 폭탄 감시 + 옛 tar 머리말 다듬기 (tarfix)
fn tar_reader(parts: &Parts, comp: Comp, limits: &Limits, archive_len: u64) -> Result<crate::tarfix::TarFix<Guard<Box<dyn Read>>>> {
    Ok(crate::tarfix::TarFix::new(guarded(parts, comp, limits, archive_len)?))
}

/// tar 항목의 수정 시각(유닉스 초, 음수 가능). pax `mtime` 이 있으면 그것을, 없으면 머리말 칸을 읽는다.
/// 머리말 칸이 base-256(첫 바이트 0x80/0xFF)이면 부호 있는 2의 보수로 읽는다 (star·GNU 의 1970년 이전 시각).
/// 이상한 값이어도 꺼지지 않고 None.
pub(crate) fn tar_mtime<R: Read>(e: &mut tar::Entry<'_, R>) -> Option<i64> {
    if let Ok(Some(px)) = e.pax_extensions() {
        for x in px.flatten() {
            if x.key() == Ok("mtime") {
                if let Ok(v) = x.value() {
                    let int = v.split('.').next().unwrap_or("").trim();
                    if let Ok(n) = int.parse::<i64>() {
                        // "-1.5" 는 -2 초 쪽 (내림)
                        let frac = v.contains('.') && v.starts_with('-') && v.split('.').nth(1).is_some_and(|f| f.bytes().any(|b| b != b'0'));
                        return Some(if frac { n.saturating_sub(1) } else { n });
                    }
                }
            }
        }
    }
    let raw = &e.header().as_old().mtime;
    if raw[0] & 0x80 != 0 {
        let neg = raw[0] & 0x40 != 0;
        let mut v: i128 = if neg { -1 } else { 0 };
        for (i, &b) in raw.iter().enumerate() {
            let b = if i == 0 { b & 0x7f | if neg { 0x80 } else { 0 } } else { b };
            v = (v << 8) | b as i128;
            if !(-(1i128 << 70)..=(1i128 << 70)).contains(&v) {
                return None;
            }
        }
        return i64::try_from(v).ok();
    }
    e.header().mtime().ok().and_then(|s| i64::try_from(s).ok())
}

pub(crate) fn tar_stamp<R: Read>(e: &mut tar::Entry<'_, R>) -> Option<Stamp> {
    match tar_mtime(e)? {
        0 => None,
        s => crate::platform::unix_secs_to_stamp(s),
    }
}

/// 항목 종류. None = 목록에 넣지 않는 속 정보 항목(pax 전체 머리말 'g', Solaris ACL 'A', GNU 볼륨 이름 'V'
/// star 'I', 여러 권 이어짐 'M', 옛 GNU 'N') — 7-Zip 처럼 파일로 보이지 않게
fn tar_kind<R: Read>(e: &tar::Entry<'_, R>) -> Option<EntryKind> {
    use tar::EntryType as T;
    let t = e.header().entry_type();
    Some(match t {
        T::XGlobalHeader | T::XHeader | T::GNULongName | T::GNULongLink => return None,
        // 이름이 '/' 로 끝나는 옛(v7) 항목은 폴더 (크기가 0 이 아니어도: libarchive tar_directory_1)
        T::Regular | T::Continuous if e.path_bytes().ends_with(b"/") => EntryKind::Dir,
        T::Regular | T::Continuous | T::GNUSparse => EntryKind::File,
        T::Directory => EntryKind::Dir,
        _ => match t.as_byte() {
            b'A' | b'V' | b'I' | b'M' | b'N' | b'X' | b'E' => return None,
            b'D' => EntryKind::Dir, // GNU 폴더 목록(dumpdir): 폴더로, 목록 데이터는 건너뜀
            // 링크·장치·FIFO 는 풀지 않고 건너뜀 + 보고 (종류는 제 이름대로 보여 줌)
            b'2' => EntryKind::Symlink,
            b'1' => EntryKind::HardLink, // 가리키는 파일이 앞에 있으면 아래에서 File 로 바뀜
            b'3' | b'4' => EntryKind::Device,
            b'6' => EntryKind::Fifo,
            _ => EntryKind::Other,
        },
    })
}

/// 하드 링크·이름 비교용 열쇠: 앞의 './'·'/' 와 끝의 '/' 를 뗀 원래 바이트
fn link_key(raw: &[u8]) -> Vec<u8> {
    let mut b = raw;
    loop {
        if let Some(r) = b.strip_prefix(b"./") {
            b = r;
        } else if let Some(r) = b.strip_prefix(b"/") {
            b = r;
        } else {
            break;
        }
    }
    while let Some(r) = b.strip_suffix(b"/") {
        b = r;
    }
    b.to_vec()
}

fn is_hard_link<R: Read>(e: &tar::Entry<'_, R>) -> bool {
    e.header().entry_type() == tar::EntryType::Link
}

/// pax 성긴 파일 (GNU tar --format=pax -S, 0.0·0.1·1.0): 진짜 이름·크기와 조각 표 (예전엔 표가 섞인 내용으로 풀렸음)
struct PaxSparse {
    name: Option<Vec<u8>>,
    real: u64,
    /// 0.0·0.1 은 머리말에 표가 있고, 1.0 은 데이터 앞부분에 있다 (None)
    map: Option<Vec<(u64, u64)>>,
}

/// 조각 표 한도 (거짓 머리말로 메모리를 크게 잡지 못하게)
const SPARSE_MAX_SEGS: usize = 1 << 20;

fn pax_sparse<R: Read>(e: &mut tar::Entry<'_, R>) -> Option<PaxSparse> {
    let px = e.pax_extensions().ok()??;
    let (mut major, mut name, mut real, mut map_s, mut pairs) = (None, None, None, None, Vec::new());
    let mut pend: Option<u64> = None;
    for x in px.flatten() {
        let Ok(k) = x.key() else { continue };
        let v = x.value_bytes();
        let num = || std::str::from_utf8(v).ok().and_then(|t| t.trim().parse::<u64>().ok());
        match k {
            "GNU.sparse.major" => major = num(),
            "GNU.sparse.name" => name = Some(v.to_vec()),
            "GNU.sparse.realsize" | "GNU.sparse.size" => real = num(),
            "GNU.sparse.map" => map_s = std::str::from_utf8(v).ok().map(str::to_string),
            "GNU.sparse.offset" => pend = num(),
            "GNU.sparse.numbytes" => {
                if let (Some(o), Some(n)) = (pend.take(), num()) {
                    if pairs.len() < SPARSE_MAX_SEGS {
                        pairs.push((o, n));
                    }
                }
            }
            _ => {}
        }
    }
    let real = real?;
    if major == Some(1) {
        return Some(PaxSparse { name, real, map: None });
    }
    let map = match map_s {
        Some(m) => {
            let n: Vec<u64> = m.split(',').filter_map(|t| t.trim().parse().ok()).take(SPARSE_MAX_SEGS * 2).collect();
            n.as_chunks::<2>().0.iter().map(|&[a, b]| (a, b)).collect()
        }
        None if !pairs.is_empty() => pairs,
        None => return None,
    };
    Some(PaxSparse { name, real, map: Some(map) })
}

/// 성긴 파일을 원래 모양(빈 곳은 0)으로 펼쳐 읽는다
struct SparseReader<R> {
    inner: R,
    map: Vec<(u64, u64)>,
    real: u64,
    pos: u64,
    seg: usize,
}

fn bad_sparse() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "sparse map")
}

impl<R: Read> SparseReader<R> {
    fn new(mut inner: R, sp: &PaxSparse) -> io::Result<Self> {
        let map = match &sp.map {
            Some(m) => m.clone(),
            None => {
                // 1.0: 데이터 앞의 10진수 줄들 (개수, 그다음 위치·길이 쌍), 512바이트 경계까지 채움
                let mut used = 0u64;
                let mut line = || -> io::Result<u64> {
                    let mut v: u64 = 0;
                    let mut digits = 0;
                    loop {
                        let mut b = [0u8; 1];
                        inner.read_exact(&mut b)?;
                        used += 1;
                        match b[0] {
                            b'\n' if digits > 0 => return Ok(v),
                            c @ b'0'..=b'9' if digits < 20 => {
                                v = v.checked_mul(10).and_then(|v| v.checked_add((c - b'0') as u64)).ok_or_else(bad_sparse)?;
                                digits += 1;
                            }
                            _ => return Err(bad_sparse()),
                        }
                    }
                };
                let n = line()? as usize;
                if n > SPARSE_MAX_SEGS {
                    return Err(bad_sparse());
                }
                let mut m = Vec::with_capacity(n);
                for _ in 0..n {
                    let o = line()?;
                    let l = line()?;
                    m.push((o, l));
                }
                let pad = (512 - used % 512) % 512;
                io::copy(&mut (&mut inner).take(pad), &mut io::sink())?;
                m
            }
        };
        let mut end = 0u64;
        for &(o, l) in &map {
            let e = o.checked_add(l).ok_or_else(bad_sparse)?;
            if o < end || e > sp.real {
                return Err(bad_sparse());
            }
            end = e;
        }
        Ok(SparseReader { inner, map, real: sp.real, pos: 0, seg: 0 })
    }
}

impl<R: Read> Read for SparseReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.seg < self.map.len() && self.pos >= self.map[self.seg].0 + self.map[self.seg].1 {
            self.seg += 1;
        }
        if self.pos >= self.real || buf.is_empty() {
            return Ok(0);
        }
        let (next, in_seg) = match self.map.get(self.seg) {
            Some(&(o, l)) if self.pos >= o => (o + l, true),
            Some(&(o, _)) => (o, false),
            None => (self.real, false),
        };
        let want = (next - self.pos).min(buf.len() as u64) as usize;
        let n = if in_seg {
            let n = self.inner.read(&mut buf[..want])?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "sparse data"));
            }
            n
        } else {
            buf[..want].fill(0);
            want
        };
        self.pos += n as u64;
        Ok(n)
    }
}

/// 목록용 이름: UTF-8 은 문자열 하나만 두고, 옛 글자만 원본 바이트를 남긴다.
enum TarName {
    Utf8(String),
    Raw(Vec<u8>),
}

impl TarName {
    fn from_bytes(raw: &[u8]) -> Self {
        match std::str::from_utf8(raw) {
            Ok(s) => Self::Utf8(s.to_string()),
            Err(_) => Self::Raw(raw.to_vec()),
        }
    }
    fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Utf8(s) => s.as_bytes(),
            Self::Raw(v) => v,
        }
    }
    fn is_legacy(&self) -> bool {
        matches!(self, Self::Raw(_))
    }
    fn into_decoded(self, enc: crate::zipname::NameEncoding) -> String {
        match self {
            Self::Utf8(s) => s,
            Self::Raw(v) => crate::zipname::decode_name(&v, false, enc),
        }
    }
}

struct TarItem {
    name: TarName,
    kind: EntryKind,
    size: u64,
    modified: Option<Stamp>,
    attrs: u8,
    link: Option<Vec<u8>>,
}

/// 목록 + 이름 글자 결과: (항목, UTF-8 아닌 옛 이름이 있었나, 실제로 쓴 글자)
pub fn list_tar(parts: &Parts, comp: Comp, limits: &Limits, archive_len: u64, ctl: &Control) -> Result<(Vec<EntryInfo>, bool, crate::zipname::NameEncoding, bool, bool)> {
    ctl.set_total(archive_len.max(1));
    let mut rd = crate::tarfix::TarFix::new(guarded_counted(parts, comp, limits, archive_len, ctl)?);
    let r = list_tar_read(&mut rd, limits).map_err(|e| cancel_or(ctl, e))?;
    ctl.check()?;
    Ok(r)
}

fn list_tar_read<R: Read>(rd: &mut crate::tarfix::TarFix<Guard<R>>, limits: &Limits) -> Result<(Vec<EntryInfo>, bool, crate::zipname::NameEncoding, bool, bool)> {
    let mut items: Vec<TarItem> = Vec::new();
    let mut mid_cut = false;
    let mut mid_err: Option<Error> = None;
    {
        let mut ar = tar::Archive::new(&mut *rd);
        let ents = match ar.entries() {
            Ok(e) => e,
            Err(e) => return Err(stop_err(&e).unwrap_or_else(|| map_stream_err(e))),
        };
        for e in ents {
            let mut e = match e {
                Ok(e) => e,
                Err(e) => {
                    if let Some(stop) = stop_err(&e) {
                        return Err(stop);
                    }
                    mid_cut = true;
                    mid_err = Some(map_stream_err(e));
                    break;
                }
            };
            let Some(kind) = tar_kind(&e) else { continue };
            if items.len() >= limits.max_entries {
                return Err(Error::Bomb(t!("파일이 너무 많아서 안전하게 열 수 없어요 (한도 {a0}개)", a0 = limits.max_entries)));
            }
            let sparse = if kind == EntryKind::File { pax_sparse(&mut e) } else { None };
            let name = if let Some(n) = sparse.as_ref().and_then(|s| s.name.as_deref()) {
                TarName::from_bytes(n)
            } else {
                TarName::from_bytes(&e.path_bytes())
            };
            let size = match (&sparse, kind) {
                (_, EntryKind::Dir) => 0,
                (Some(s), _) => s.real,
                _ => e.size(),
            };
            let link = if is_hard_link(&e) { e.link_name_bytes().map(|l| link_key(&l)) } else { None };
            let attrs = if e.header().mode().is_ok_and(|m| m & 0o222 == 0) { 1 } else { 0 };
            items.push(TarItem { name, kind, size, modified: tar_stamp(&mut e), attrs, link });
        }
    }
    if items.is_empty() {
        if let Some(e) = mid_err {
            return Err(e);
        }
    }
    // 끝 표시 뒤 데이터(오류)·끊김(경고)·끝 검사값(경고)을 가린다
    let end = conclude_tar(rd, mid_cut)?;
    // 하드 링크: 앞에 나온 보통 파일을 가리키면 그 내용으로 푸는 파일 (GNU tar 가 같은 파일 두 번째부터 링크로 저장)
    // 하드 링크가 없으면 이름 지도를 만들지 않는다 (k100 목록에서 지도+원본 이름 복사가 메모리를 늘렸음)
    if items.iter().any(|it| it.link.is_some()) {
        let mut files: std::collections::HashMap<Vec<u8>, u64> = std::collections::HashMap::new();
        for it in &mut items {
            if let Some(&sz) = it.link.as_ref().and_then(|t| files.get(t)) {
                it.kind = EntryKind::File;
                it.size = sz;
            }
            if it.kind == EntryKind::File {
                files.insert(link_key(it.name.as_bytes()), it.size);
            }
        }
    }
    // UTF-8 이 아닌 옛 이름 (윈도우 tar.exe·옛 리눅스): ZIP 과 같은 규칙으로 글자를 고른다
    let legacy: Vec<&[u8]> = items.iter().filter(|i| i.name.is_legacy()).map(|i| i.name.as_bytes()).take(5000).collect();
    let had_legacy = !legacy.is_empty();
    let enc = if !had_legacy {
        limits.zip_names
    } else if limits.zip_names == crate::zipname::NameEncoding::Auto {
        crate::zipname::resolve_auto(&legacy, crate::zipname::system_default())
    } else {
        limits.zip_names
    };
    let out = items
        .into_iter()
        .map(|it| EntryInfo {
            path: crate::open::normalize_name(&it.name.into_decoded(enc)),
            kind: it.kind,
            size: it.size,
            compressed: 0,
            modified: it.modified,
            encrypted: false,
            weak_crypto: false,
            attrs: it.attrs,
            crc32: None, salvage: SalvageHealth::Unchecked,
        })
        .collect();
    Ok((out, had_legacy, enc, end.trailer_bad, end.cut))
}

/// tar 가 끝난 뒤 바깥 흐름을 마저 읽어 본 결과
struct OuterEnd {
    /// 바깥 압축이 끝나기 전에 끊김 (읽은 항목은 살리고 경고)
    cut: bool,
    /// 끝 검사값만 틀림 (읽은 항목은 살리고 경고)
    trailer_bad: bool,
}

fn is_bomb(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|i| i.downcast_ref::<BombMarker>().is_some())
}

/// 바깥 흐름의 끝 오류를 가른다: 폭탄 한도는 오류, 검사값은 경고, 끊김은 경고, 그 밖(찌꺼기 등)은 지금처럼 열리게 둔다
fn note_outer_err(e: io::Error, end: &mut OuterEnd) -> Result<()> {
    if crate::error::is_io_cancelled(&e) {
        return Err(Error::Cancelled);
    }
    if is_bomb(&e) {
        return Err(map_stream_err(e));
    }
    let m = e.to_string().to_ascii_lowercase();
    // bzip2 는 검사값·자료 손상을 "bzip2: invalid data" 로만 알린다 (tar 는 끝까지 읽힌 뒤라 끝부분 손상으로 봄)
    if m.contains("checksum") || m.contains("crc") || m.contains("corrupt gzip") || m.contains("bzip2: invalid data") {
        end.trailer_bad = true;
    } else if e.kind() == io::ErrorKind::UnexpectedEof {
        end.cut = true;
    }
    Ok(())
}

/// tar 가 끝난 뒤(또는 중간에 끊긴 뒤) 바깥 gzip/xz/zst 끝을 읽어 확인한다 (목록·풀기 공통).
/// - 끝 표시(0 블록 하나) 뒤에 0 이 아닌 데이터가 오면 가운데 머리말이 지워진 것이라 오류로 멈춘다.
/// - 중간에 끊겼거나 끝 검사값만 틀리면 읽은 항목은 그대로 두고 경고만 한다.
fn conclude_tar<R: Read>(rd: &mut crate::tarfix::TarFix<Guard<R>>, tar_cut: bool) -> Result<OuterEnd> {
    let mut end = OuterEnd { cut: tar_cut, trailer_bad: false };
    if tar_cut {
        return Ok(end);
    }
    if end_is_clean(&mut *rd, &mut end)? {
        let mut buf = [0u8; 64 * 1024];
        loop {
            match rd.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) => {
                    note_outer_err(e, &mut end)?;
                    break;
                }
            }
        }
    }
    let f = rd.inner_mut().flag.get();
    end.cut |= f.incomplete;
    end.trailer_bad |= f.trailer_bad;
    Ok(end)
}

/// 0 블록 하나 뒤에 0 이 아닌 데이터가 오면 가운데 머리말이 지워진 것: 뒤 항목을 말없이 빠뜨리지 않고 손상으로 알린다.
/// 0 블록이 둘 이상이면 정상 끝이라 그 뒤는 읽지 않는다 (GNU tar·7-Zip 처럼 이어 붙인 tar 는 앞 묶음만).
/// 뒤가 이어지면 참 (이어서 바깥 끝을 확인), 읽다가 끊기면 거짓
fn end_is_clean<R: Read>(r: &mut R, end: &mut OuterEnd) -> Result<bool> {
    let mut b = [0u8; 512];
    let mut got = 0;
    let mut broke = false;
    while got < b.len() {
        match r.read(&mut b[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) => {
                note_outer_err(e, end)?;
                broke = true;
                break;
            }
        }
    }
    if b[..got].iter().any(|&x| x != 0) {
        return Err(map_stream_err(io::Error::from(io::ErrorKind::InvalidData)));
    }
    Ok(!broke)
}

/// 링크 내용을 한 번에 메모리로 읽어 여러 링크에 쓰는 크기 한도 (넘으면 링크마다 다시 훑음)
const LINK_BUF_MAX: u64 = 64 << 20;

pub(crate) fn extract_tar(parts: &Parts, comp: Comp, plan: &Plan, sink: &mut Sink<'_>) -> Result<()> {
    let mut rd = tar_reader(parts, comp, sink.limits, sink.archive_len)?;
    extract_tar_read(&mut rd, plan, sink, parts, comp)
}

fn extract_tar_read<R: Read>(rd: &mut crate::tarfix::TarFix<Guard<R>>, plan: &Plan, sink: &mut Sink<'_>, parts: &Parts, comp: Comp) -> Result<()> {
    let mut mid_err: Option<Error> = None;
    let mut tar_cut = false;
    let mut next = 0usize;
    let mut i = 0usize;
    let mut links: Vec<(Vec<u8>, usize)> = Vec::new();
    let mut alias: std::collections::HashMap<Vec<u8>, Vec<u8>> = std::collections::HashMap::new();
    {
        let mut ar = tar::Archive::new(&mut *rd);
        let ents = ar.entries().map_err(|e| stop_err(&e).unwrap_or_else(|| map_stream_err(e)))?;
        // 계획의 항목은 목록 순서(index)대로라 한 번 훑으며 맞춰 간다
        for e in ents {
        let mut e = match e {
            Ok(e) => e,
            Err(e) => {
                if let Some(stop) = stop_err(&e) {
                    return Err(stop);
                }
                tar_cut = true;
                sink.stream_cut = true;
                let err = map_stream_err(e);
                if sink.skip_damaged {
                    for it in plan.items.iter().skip(next) {
                        sink.note_damaged(it, &err);
                    }
                    break;
                } else {
                    mid_err = Some(err);
                    break;
                }
            }
        };
        if tar_kind(&e).is_none() {
            continue;
        }
        let target = if is_hard_link(&e) { e.link_name_bytes().map(|l| link_key(&l)) } else { None };
        let target = target.map(|t| alias.get(&t).cloned().unwrap_or(t));
        if let Some(t) = &target {
            alias.insert(link_key(&e.path_bytes()), t.clone());
        }
        i += 1;
        let i = i - 1;
        while next < plan.items.len() && plan.items[next].index < i {
            next += 1;
        }
        let Some(it) = plan.items.get(next).filter(|p| p.index == i) else { continue };
        sink.ctl.check()?;
        match it.kind {
            EntryKind::Dir => sink.make_dir(it)?,
            EntryKind::File if is_hard_link(&e) => {
                if let Some(t) = target {
                    links.push((t, next));
                }
            }
            EntryKind::File => match pax_sparse(&mut e) {
                Some(sp) => {
                    let mut r = SparseReader::new(&mut e, &sp).map_err(map_stream_err)?;
                    sink.write_file(it, &mut r).map_err(remap_io)?
                }
                None => sink.write_file(it, &mut e).map_err(remap_io)?,
            },
            _ => {}
        }
    }
    } // Archive 를 먼저 버려야 바깥 흐름을 더 읽을 수 있음
    let end = conclude_tar(rd, tar_cut)?;
    if end.cut {
        sink.stream_cut = true;
    }
    if end.trailer_bad {
        sink.outer_trailer_bad = true;
    }
    if let Some(err) = mid_err {
        // 미리 보기(메모리 받개)는 고른 항목을 이미 온전히 읽었으면 끊긴 뒤쪽 오류로 막지 않고 그 내용을 보여 준다 (tar_end_rules 끊김 규칙).
        // 그냥 풀기·검사는 받개가 없어 지금처럼 오류로 알린다.
        let preview_done = sink.capture.is_some() && sink.files > 0 && sink.damaged.is_empty() && !matches!(err, Error::Bomb(_) | Error::Cancelled);
        if !preview_done {
            return Err(err);
        }
    }
    extract_links(parts, comp, plan, sink, links)
}

/// 하드 링크 항목: 다시 훑어 가리키는 파일의 내용으로 쓴다 (링크가 링크를 가리키면 처음 파일로 미리 바꿔 둠)
fn extract_links(parts: &Parts, comp: Comp, plan: &Plan, sink: &mut Sink<'_>, mut links: Vec<(Vec<u8>, usize)>) -> Result<()> {
    while !links.is_empty() {
        let rd = tar_reader(parts, comp, sink.limits, sink.archive_len)?;
        let wrote = extract_links_scan(&mut tar::Archive::new(rd), plan, sink, &mut links)?;
        if !wrote {
            break;
        }
    }
    Ok(())
}

fn extract_links_scan<R: Read>(ar: &mut tar::Archive<R>, plan: &Plan, sink: &mut Sink<'_>, links: &mut Vec<(Vec<u8>, usize)>) -> Result<bool> {
    let mut wrote = false;
    for e in ar.entries().map_err(map_stream_err)? {
        let mut e = e.map_err(map_stream_err)?;
        if is_hard_link(&e) || tar_kind(&e) != Some(EntryKind::File) {
            continue;
        }
        let key = link_key(&e.path_bytes());
        let want: Vec<usize> = links.iter().filter(|(t, _)| t == &key).map(|(_, p)| *p).collect();
        if want.is_empty() {
            continue;
        }
        sink.ctl.check()?;
        let sparse = pax_sparse(&mut e);
        let mut src: Box<dyn Read + '_> = match &sparse {
            Some(sp) => Box::new(SparseReader::new(&mut e, sp).map_err(map_stream_err)?),
            None => Box::new(&mut e),
        };
        let size = plan.items[want[0]].size;
        if want.len() > 1 && size <= LINK_BUF_MAX {
            let mut data = Vec::with_capacity(size as usize);
            src.read_to_end(&mut data).map_err(map_stream_err)?;
            for &p in &want {
                sink.write_file(&plan.items[p], &mut data.as_slice()).map_err(remap_io)?;
            }
            links.retain(|(_, p)| !want.contains(p));
        } else {
            sink.write_file(&plan.items[want[0]], &mut src).map_err(remap_io)?;
            links.retain(|(_, p)| *p != want[0]);
        }
        wrote = true;
    }
    Ok(wrote)
}

fn remap_io(e: Error) -> Error {
    match e {
        Error::Io(io) => map_stream_err(io),
        o => o,
    }
}

// ---------------------------------------------------------------- 단일 파일 압축

/// `foo.txt.gz` → `foo.txt`, 확장자를 못 알아보면 `foo` 그대로 + ".out"을 붙이지 않고 stem
pub fn single_name(archive: &Path, comp: Comp) -> String {
    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = name.to_lowercase();
    let exts: &[&str] = match comp {
        Comp::Gz => &[".gz", ".z"],
        Comp::Z => &[".z"],
        Comp::Lzip => &[".lz"],
        Comp::Lzma => &[".lzma"],
        Comp::Lz4 => &[".lz4"],
        Comp::Bz2 => &[".bz2", ".bz"],
        Comp::Xz => &[".xz"],
        Comp::Zst => &[".zst", ".zstd"],
        Comp::None => &[],
    };
    for e in exts {
        if lower.ends_with(e) && name.len() > e.len() {
            return name[..name.len() - e.len()].to_string();
        }
    }
    // .tgz 같은 약어가 tar 로 인식되지 않았을 때 등
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => format!("{name}.out"),
    }
}

pub fn list_single(archive: &Path, comp: Comp, archive_len: u64) -> Vec<EntryInfo> {
    vec![EntryInfo {
        path: single_name(archive, comp),
        kind: EntryKind::File,
        size: SIZE_UNKNOWN,
        compressed: archive_len,
        modified: None,
        encrypted: false,
        weak_crypto: false,
        attrs: 0,
        crc32: None, salvage: SalvageHealth::Unchecked,
    }]
}

pub(crate) fn extract_single(parts: &Parts, comp: Comp, plan: &Plan, sink: &mut Sink<'_>) -> Result<()> {
    let Some(it) = plan.items.first() else { return Ok(()) };
    if it.size != SIZE_UNKNOWN {
        let mut rd = decoder(parts, comp)?;
        return sink.write_file(it, &mut rd).map_err(remap_io);
    }
    let ctl = sink.ctl;
    let wrap = if sink.discard { 0 } else { crate::safemove::flush_reserve(sink.archive_len.max(1)) };
    ctl.set_total(sink.archive_len.saturating_add(wrap).max(1));
    sink.progress_by_input = true;
    let mut rd = counted_decoder(parts, comp, ctl)?;
    let r = sink.write_file(it, &mut rd).map_err(remap_io).map_err(|e| cancel_or(ctl, e));
    sink.progress_by_input = false;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gzip_of(data: &[u8], level: u32) -> Vec<u8> {
        use std::io::Write;
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(level));
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn gunzip_reads_one_and_two_members() {
        let a = gzip_of(b"hello", 6);
        let b = gzip_of(b" world", 9);
        let mut one = Vec::new();
        flate2::read::MultiGzDecoder::new(&a[..]).read_to_end(&mut one).unwrap();
        assert_eq!(&one[..], b"hello");
        let mut both = a.clone();
        both.extend_from_slice(&b);
        let mut two = Vec::new();
        flate2::read::MultiGzDecoder::new(&both[..]).read_to_end(&mut two).unwrap();
        assert_eq!(&two[..], b"hello world");
    }
}
