//! ZIP 고치기: 망가진 ZIP 에서 살릴 수 있는 항목만 골라 '<이름> (고침).zip' 을 새로 만든다.
//!

//! - 원본은 절대 고치지 않는다 (읽기 전용으로 열고, 새 파일은 같은 폴더에 임시 이름으로 쓴 뒤 바꿈).
//! - 중앙 목록(끝의 목록)이 없거나 망가져도, 파일을 처음부터 훑어 각 항목의 '로컬 머리말'(PK\3\4)로 찾아낸다.
//!   끝 목록이 살아 있으면 그 값(검사값·크기·속성)을 함께 쓴다.
//! - 찾은 항목은 모두 끝까지 풀어 검사값(CRC32)을 확인하고, 맞지 않거나 잘린 항목은 뺀다 (이유를 결과에 남김).
//!   암호가 걸린 항목은 암호가 있으면 풀어 검사값까지 확인하고, 암호가 없으면 구조만 확인하고 넣는다 (결과에 적음).
//! - 분할 ZIP(.z01 … .zip)은 조각을 이어서 훑는다. 빠진 조각에 걸친 항목은 검사에서 빠진다.
//! - 7Z 고치기는 다음 단계.
//!

//! 내용을 디스크에 풀지 않는다 (검사는 메모리로 흘려보내기만). 압축 폭탄 방어: 기록된 크기보다 많이 나오면 그 항목은 뺀다.

use crate::error::{Error, Result};
use crate::model::Control;
use crate::results::{Row, Status, Why};
use crate::t;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LFH: &[u8; 4] = b"PK\x03\x04";
const CDH: &[u8; 4] = b"PK\x01\x02";
const DDS: &[u8; 4] = b"PK\x07\x08";
const MAX_ENTRIES: usize = 1_000_000;

/// 고치기·살림이 한 번에 살펴보는 항목 수 한도. 시험에서는 이 스레드에만 낮출 수 있다 (제품 한도는 그대로).
pub fn repair_entry_cap() -> usize {
    if let Some(n) = test_entry_cap() {
        return n.max(1);
    }
    MAX_ENTRIES
}

std::thread_local! {
    static TEST_ENTRY_CAP: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

fn test_entry_cap() -> Option<usize> {
    TEST_ENTRY_CAP.with(|c| c.get())
}

/// 시험 전용: 이 스레드의 고치기 항목 한도. `None` 이면 제품 한도로 되돌림.
#[doc(hidden)]
pub fn set_test_entry_cap(n: Option<usize>) {
    TEST_ENTRY_CAP.with(|c| c.set(n));
}

#[derive(Debug, Default)]
pub struct RepairReport {
    /// 새로 만든 파일 (고칠 곳이 없었거나 살린 것이 없으면 None)
    pub out: Option<PathBuf>,
    /// 찾은 항목 수 / 살린 항목 수 / 뺀 항목 수
    pub found: usize,
    pub kept: usize,
    pub dropped: usize,
    /// 암호가 걸려 내용 검사를 못 하고 넣은 항목 수
    pub unverified: usize,
    /// 끝 목록(중앙 디렉터리)을 읽을 수 있었나
    pub had_central: bool,
    /// 원본에 고칠 곳이 없었음 (새 파일을 만들지 않음)
    pub nothing_wrong: bool,
    /// 항목마다 결과 (결과 창용)
    pub rows: Vec<Row>,
    /// 분할 ZIP 의 빠진 조각 안내 (빠진 조각을 건너뛰고 나머지 조각만 훑었을 때)
    pub missing_piece: Option<String>,
    /// 한도에 걸려 나머지를 살펴보지 못했을 때 이유 (없으면 None)
    pub stop_reason: Option<String>,
}

#[derive(Clone, Debug)]
struct Cand {
    off: u64,
    hdr_len: u64,
    name_raw: Vec<u8>,
    name: String,
    ver_needed: u16,
    flags: u16,
    method: u16,
    time: u16,
    date: u16,
    crc: u32,
    csize: u64,
    usize: u64,
    made_by: u16,
    ext_attr: u32,
    /// zip64(0x0001) 를 뺀 덧붙임 (유니코드 이름 0x7075, AES 0x9901 등) — 끝 목록에 넣음
    extra: Vec<u8>,
    /// 데이터 + (있으면) 데이터 설명자까지 끝난 곳
    end: u64,
    /// 크기를 풀어 보며 재고 설명자 검사값과 맞춰 봤음
    measured: bool,
    /// 앞 머리말이 지워져 끝 목록 값으로 다시 만든 머리말 (원본에는 없으므로 이것을 쓴다)
    rebuilt: Option<Vec<u8>>,
}

impl Cand {
    fn encrypted(&self) -> bool {
        self.flags & 1 != 0 || self.method == 99
    }
    fn is_dir(&self) -> bool {
        self.name_raw.ends_with(b"/")
    }
}

#[derive(Clone, Debug)]
struct CdRec {
    /// 중앙 목록의 이름 (로컬 머리글을 못 찾은 항목을 「뺀 것」으로 세려고)
    name_raw: Vec<u8>,
    crc: u32,
    csize: u64,
    usize: u64,
    made_by: u16,
    ext_attr: u32,
    extra: Vec<u8>,
    name: String,
    ver_needed: u16,
    flags: u16,
    method: u16,
    time: u16,
    date: u16,
    /// 끝 목록에 적힌 덧붙임 전체 길이 (zip64 포함)
    xl: usize,
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn u64le(b: &[u8], o: usize) -> u64 {
    crate::le::u64(b, o)
}

/// 덧붙임 목록에서 zip64(0x0001) 를 빼고, zip64 값은 따로 돌려준다
fn split_extra(x: &[u8]) -> (Vec<u8>, Option<Vec<u8>>) {
    let (mut keep, mut z64) = (Vec::new(), None);
    let mut o = 0;
    while o + 4 <= x.len() {
        let id = u16le(x, o);
        let n = u16le(x, o + 2) as usize;
        if o + 4 + n > x.len() {
            break;
        }
        if id == 1 {
            z64 = Some(x[o + 4..o + 4 + n].to_vec());
        } else {
            keep.extend_from_slice(&x[o..o + 4 + n]);
        }
        o += 4 + n;
    }
    (keep, z64)
}

fn display_name(raw: &[u8], flags: u16) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) if flags & 0x800 == 0 => {
            let (s, _, bad) = encoding_rs::EUC_KR.decode(raw);
            if bad { String::from_utf8_lossy(raw).into_owned() } else { s.into_owned() }
        }
        Err(_) => String::from_utf8_lossy(raw).into_owned(),
    }
}

fn starts_with_span_mark<R: Read + Seek>(r: &mut R) -> bool {
    let mut m = [0u8; 4];
    let ok = r.seek(SeekFrom::Start(0)).is_ok() && r.read_exact(&mut m).is_ok() && &m == b"PK\x07\x08";
    let _ = r.seek(SeekFrom::Start(0));
    ok
}

/// 끝 목록 읽기 (망가졌으면 읽은 데까지). 로컬 머리말 위치 → 값
fn read_central<R: Read + Seek>(r: &mut R, len: u64) -> Option<std::collections::HashMap<u64, CdRec>> {
    let tail = len.min(65_557 + 20);
    r.seek(SeekFrom::Start(len - tail)).ok()?;
    let mut t = vec![0u8; tail as usize];
    r.read_exact(&mut t).ok()?;
    let e = (0..t.len().saturating_sub(21)).rev().find(|&i| &t[i..i + 4] == b"PK\x05\x06")?;
    let (mut cd_size, mut cd_off) = (u32le(&t, e + 12) as u64, u32le(&t, e + 16) as u64);
    let disk = u16le(&t, e + 4);
    if disk != 0 {
        return None; // 분할: 오프셋이 조각마다라 훑기로만
    }
    let zip64 = (cd_off == 0xFFFF_FFFF || cd_size == 0xFFFF_FFFF) && e >= 20 && &t[e - 20..e - 16] == b"PK\x06\x07";
    if zip64 {
        let z = u64le(&t, e - 20 + 8);
        r.seek(SeekFrom::Start(z)).ok()?;
        let mut h = [0u8; 56];
        r.read_exact(&mut h).ok()?;
        if &h[..4] != b"PK\x06\x06" {
            return None;
        }
        cd_size = u64le(&h, 40);
        cd_off = u64le(&h, 48);
    }
    if cd_size > 512 << 20 {
        return None;
    }
    let eocd_pos = len - tail + e as u64;
    let mut cd = Vec::new();
    if cd_off < len {
        let n = cd_size.min(len - cd_off);
        r.seek(SeekFrom::Start(cd_off)).ok()?;
        cd = vec![0u8; n as usize];
        r.read_exact(&mut cd).ok()?;
    }
    // 적힌 위치에 목록이 없으면 끝 표시 바로 앞(목록 크기만큼)을 본다: 앞이 잘렸거나(음수) 앞에 데이터가 붙은(양수) 파일.
    // 그만큼 항목 위치도 옮겨 본다 (앞 잘린 ZIP 에서 중앙 목록을 못 읽어 빠진 파일을 세지 못했음)
    let mut shift: i64 = 0;
    if !cd.starts_with(CDH) {
        if zip64 {
            return None;
        }
        let start = eocd_pos.checked_sub(cd_size)?;
        cd = vec![0u8; cd_size as usize];
        r.seek(SeekFrom::Start(start)).ok()?;
        r.read_exact(&mut cd).ok()?;
        if !cd.starts_with(CDH) {
            return None;
        }
        shift = start as i64 - cd_off as i64;
    }
    let mut m = std::collections::HashMap::new();
    let mut o = 0usize;
    while o + 46 <= cd.len() && &cd[o..o + 4] == CDH && m.len() < repair_entry_cap() {
        let (nl, xl, cl) = (u16le(&cd, o + 28) as usize, u16le(&cd, o + 30) as usize, u16le(&cd, o + 32) as usize);
        if o + 46 + nl + xl + cl > cd.len() {
            break;
        }
        let x = &cd[o + 46 + nl..o + 46 + nl + xl];
        let (keep, z64) = split_extra(x);
        let (mut us, mut cs, mut off) = (u32le(&cd, o + 24) as u64, u32le(&cd, o + 20) as u64, u32le(&cd, o + 42) as u64);
        if let Some(z) = z64 {
            let mut p = 0;
            for v in [&mut us, &mut cs, &mut off] {
                if *v == 0xFFFF_FFFF && p + 8 <= z.len() {
                    *v = u64le(&z, p);
                    p += 8;
                }
            }
        }
        // 옮긴 위치가 파일 앞(잘려 나간 곳)이면 찾을 수 없는 자리로 (이름으로 「뺀 것」에 셈)
        let key = u64::try_from(off as i64 + shift).unwrap_or(u64::MAX - m.len() as u64);
        let name_raw = cd[o + 46..o + 46 + nl].to_vec();
        let name = display_name(&cd[o + 46..o + 46 + nl], u16le(&cd, o + 8));
        let rec = CdRec {
            crc: u32le(&cd, o + 16),
            csize: cs,
            usize: us,
            made_by: u16le(&cd, o + 4),
            ext_attr: u32le(&cd, o + 38),
            extra: keep,
            name,
            name_raw,
            ver_needed: u16le(&cd, o + 6),
            flags: u16le(&cd, o + 8),
            method: u16le(&cd, o + 10),
            time: u16le(&cd, o + 12),
            date: u16le(&cd, o + 14),
            xl,
        };
        m.insert(key, rec);
        o += 46 + nl + xl + cl;
    }
    (!m.is_empty()).then_some(m)
}

/// Deflate 데이터 끝 찾기 (크기를 모르는 항목): 실제로 풀어 보며 들어간 양·나온 양·검사값을 잰다.
/// `prog` = (훑기에서 이미 알린 위치, 이 데이터의 시작 위치): 읽은 만큼 진행 막대를 올린다
fn measure_deflate<R: Read>(r: &mut R, max_in: u64, max_out: u64, ctl: &Control, prog: (&mut u64, u64)) -> Option<(u64, u64, u32)> {
    let (reported, base) = prog;
    let mut d = flate2::Decompress::new(false);
    let mut inb = vec![0u8; 64 * 1024];
    let mut outb = vec![0u8; 256 * 1024];
    let (mut have, mut start) = (0usize, 0usize);
    let mut crc = crc32fast::Hasher::new();
    loop {
        if ctl.is_cancelled() {
            return None;
        }
        if start == have {
            let want = (inb.len() as u64).min(max_in.saturating_sub(d.total_in())) as usize;
            have = if want == 0 { 0 } else { r.read(&mut inb[..want]).ok()? };
            start = 0;
        }
        let before_in = d.total_in();
        let before_out = d.total_out();
        let st = d.decompress(&inb[start..have], &mut outb, flate2::FlushDecompress::None).ok()?;
        let used = (d.total_in() - before_in) as usize;
        let made = (d.total_out() - before_out) as usize;
        start += used;
        crc.update(&outb[..made]);
        let at = base.saturating_add(d.total_in());
        if at > *reported {
            ctl.add_done(at - *reported);
            *reported = at;
        }
        if d.total_out() > max_out {
            return None;
        }
        if st == flate2::Status::StreamEnd {
            return Some((d.total_in(), d.total_out(), crc.finalize()));
        }
        if used == 0 && made == 0 && start == have && have == 0 {
            return None; // 끝까지 왔는데 끝나지 않음 (잘림)
        }
    }
}

enum Payload {
    Keep,
    Drop(Why),
    Defer,
}

struct Scan<'a> {
    r: &'a mut crate::source::MultiReader,
    len: u64,
    buf: Vec<u8>,
    start: u64,
    used: usize,
    /// 진행 막대에 이미 알린 위치 (파일 앞에서부터, 되돌아가지 않음)
    reported: u64,
}

const WIN: usize = 1 << 20;

impl<'a> Scan<'a> {
    fn new(r: &'a mut crate::source::MultiReader, len: u64) -> Self {
        Self { r, len, buf: vec![0u8; WIN], start: 0, used: 0, reported: 0 }
    }

    /// 훑기 진행: `pos` 까지 살펴봤음을 진행 막대에 알린다 (분모는 파일 길이)
    fn bump(&mut self, ctl: &Control, pos: u64) {
        let pos = pos.min(self.len);
        if pos > self.reported {
            ctl.add_done(pos - self.reported);
            self.reported = pos;
        }
    }

    fn bring(&mut self, off: u64, need: usize) -> bool {
        if off > self.len {
            return false;
        }
        let need = need.min((self.len - off) as usize);
        if need == 0 {
            return off <= self.len;
        }
        let end = self.start.saturating_add(self.used as u64);
        if off >= self.start && off + need as u64 <= end {
            return true;
        }
        if off >= self.start && off < end {
            let keep = (end - off) as usize;
            self.buf.copy_within((off - self.start) as usize..self.used, 0);
            self.start = off;
            self.used = keep;
            // 검사 중에 다른 곳을 읽었을 수 있어, 남긴 창 끝부터 이어 읽는다
            if self.r.seek(SeekFrom::Start(self.start + self.used as u64)).is_err() {
                return false;
            }
        } else {
            self.start = off;
            self.used = 0;
            if self.r.seek(SeekFrom::Start(off)).is_err() {
                return false;
            }
        }
        while self.used < self.buf.len() {
            let left = (self.len - self.start - self.used as u64) as usize;
            if left == 0 {
                break;
            }
            let room = (self.buf.len() - self.used).min(left);
            match self.r.read(&mut self.buf[self.used..self.used + room]) {
                Ok(0) => break,
                Ok(n) => self.used += n,
                Err(_) => break,
            }
        }
        off >= self.start && (off - self.start) as usize + need <= self.used
    }

    /// `off` 에 ZIP 머리 표시(PK 01 02 / 03 04 / 05 06 / 06 06 / 07 08)가 있나
    fn sig_at(&mut self, off: u64) -> bool {
        let mut s = [0u8; 4];
        self.read_at(off, &mut s) && s[..2] == *b"PK" && matches!((s[2], s[3]), (1, 2) | (3, 4) | (5, 6) | (6, 6) | (7, 8))
    }

    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> bool {
        if buf.is_empty() {
            return true;
        }
        if !self.bring(off, buf.len()) {
            return false;
        }
        let i = (off - self.start) as usize;
        if i + buf.len() > self.used {
            return false;
        }
        buf.copy_from_slice(&self.buf[i..i + buf.len()]);
        true
    }

    fn hash_stored(&mut self, off: u64, len: u64, ctl: &Control) -> Option<u32> {
        let mut crc = crc32fast::Hasher::new();
        let mut pos = off;
        let end = off.checked_add(len)?;
        while pos < end {
            if ctl.is_cancelled() {
                return None;
            }
            let want = ((end - pos) as usize).min(WIN);
            if !self.bring(pos, want) && !self.bring(pos, 1) {
                return None;
            }
            let i = (pos - self.start) as usize;
            let n = (self.used - i).min((end - pos) as usize);
            if n == 0 {
                return None;
            }
            crc.update(&self.buf[i..i + n]);
            pos += n as u64;
            self.bump(ctl, pos);
        }
        Some(crc.finalize())
    }

    /// off 부터 다음 'PK\3\4' 위치
    fn find_next(&mut self, mut off: u64, ctl: &Control) -> Option<u64> {
        while off + 30 <= self.len {
            if ctl.is_cancelled() {
                return None;
            }
            self.bump(ctl, off);
            if self.bring(off, 4) {
                if let Some(sig) = self.buf.get((off - self.start) as usize..(off - self.start) as usize + 4) {
                    if sig == LFH {
                        return Some(off);
                    }
                }
            }
            let want = ((self.len - off) as usize).min(WIN);
            if !self.bring(off, want) && !self.bring(off, 30) {
                return None;
            }
            let i0 = (off - self.start) as usize;
            let avail = self.used - i0;
            if let Some(i) = self.buf[i0..i0 + avail].windows(4).position(|w| w == LFH) {
                return Some(off + i as u64);
            }
            if avail < 4 {
                return None;
            }
            off += (avail - 3) as u64;
        }
        None
    }

    /// off 에 있는 로컬 머리말을 읽고 크기를 정한다. 이상하면 Err(이유)
    fn parse(&mut self, off: u64, cd: Option<&std::collections::HashMap<u64, CdRec>>, ctl: &Control) -> std::result::Result<Cand, (Option<String>, Why)> {
        let mut h = [0u8; 30];
        if !self.read_at(off, &mut h) || &h[..4] != LFH {
            return Err((None, Why::Damaged));
        }
        let (ver, flags, method) = (u16le(&h, 4), u16le(&h, 6), u16le(&h, 8));
        let (nl, xl) = (u16le(&h, 26) as usize, u16le(&h, 28) as usize);
        if nl == 0 || nl > 4096 || (ver & 0xFF) > 100 || !matches!(method, 0 | 1 | 6 | 8 | 9 | 12 | 14 | 19 | 93 | 95 | 96 | 97 | 98 | 99) {
            return Err((None, Why::Damaged));
        }
        let mut nx = vec![0u8; nl + xl];
        if !self.read_at(off + 30, &mut nx) {
            return Err((None, Why::Truncated));
        }
        let name_raw = nx[..nl].to_vec();
        if name_raw.contains(&0) {
            return Err((None, Why::Damaged));
        }
        let name = display_name(&name_raw, flags);
        let (lextra, z64) = split_extra(&nx[nl..]);
        let (crc, mut cs, mut us) = (u32le(&h, 14), u32le(&h, 18) as u64, u32le(&h, 22) as u64);
        if let Some(z) = &z64 {
            let mut p = 0;
            for v in [&mut us, &mut cs] {
                if *v == 0xFFFF_FFFF && p + 8 <= z.len() {
                    *v = u64le(z, p);
                    p += 8;
                }
            }
        }
        let data = off + 30 + (nl + xl) as u64;
        let mut c = Cand { off, hdr_len: data - off, name_raw, name: name.clone(), ver_needed: ver, flags, method, time: u16le(&h, 10), date: u16le(&h, 12), crc, csize: cs, usize: us, made_by: 20, ext_attr: 0, extra: lextra, end: 0, measured: false, rebuilt: None };
        let named = |w: Why| (Some(name.clone()), w);
        if let Some(rec) = cd.and_then(|m| m.get(&off)) {
            c.crc = rec.crc;
            c.csize = rec.csize;
            c.usize = rec.usize;
            c.made_by = rec.made_by;
            c.ext_attr = rec.ext_attr;
            if !rec.extra.is_empty() {
                c.extra = rec.extra.clone();
            }
        } else if flags & 8 != 0 {
            // 크기를 뒤의 설명자에 적은 항목: Deflate 면 풀어서 끝을 찾고, 설명자의 검사값과 대조
            if method != 8 || c.encrypted() {
                return Err(named(Why::Other(t!("크기가 뒤에 적힌 항목인데 끝 목록이 없어 크기를 알 수 없어요").into())));
            }
            self.r.seek(SeekFrom::Start(data)).map_err(|_| named(Why::Truncated))?;
            let (ci, uo, cc) = measure_deflate(self.r, self.len - data, crate::limits::Limits::default().max_entry_bytes, ctl, (&mut self.reported, data)).ok_or_else(|| named(Why::Truncated))?;
            let mut dd = [0u8; 24];
            let got = {
                let n = ((self.len - (data + ci)) as usize).min(24);
                self.read_at(data + ci, &mut dd[..n]);
                n
            };
            let b = if got >= 4 && &dd[..4] == DDS { &dd[4..got] } else { &dd[..got] };
            if b.len() < 4 || u32le(b, 0) != cc {
                return Err(named(Why::Crc));
            }
            c.crc = cc;
            c.csize = ci;
            c.usize = uo;
            c.measured = true;
        }
        if c.is_dir() && c.csize == 0 {
            c.ext_attr |= 0x10;
        }
        let data_end = data.checked_add(c.csize).ok_or_else(|| named(Why::Damaged))?;
        if data_end > self.len {
            return Err(named(Why::Truncated));
        }
        // 설명자 건너뛰기 (있으면)
        let mut end = data_end;
        if flags & 8 != 0 {
            let mut s = [0u8; 4];
            let sig = self.read_at(end, &mut s) && &s == DDS;
            let big = z64.is_some() || c.csize >= 0xFFFF_FFFF || c.usize >= 0xFFFF_FFFF;
            end += if sig { 4 } else { 0 } + if big { 20 } else { 12 };
            end = end.min(self.len);
        }
        c.end = end;
        Ok(c)
    }

    /// 앞 머리말이 지워진 항목(끝 목록에만 남음)을 끝 목록 값으로 다시 찾는다 ([`find_lost_data`]).
    fn rebuild_from_central(&mut self, off: u64, rec: &CdRec, ctl: &Control) -> Result<Option<Cand>> {
        if rec.flags & 1 != 0 || rec.name_raw.is_empty() || rec.name_raw.ends_with(b"/") {
            return Ok(None);
        }
        let nl = rec.name_raw.len() as u64;
        let hints = [rec.xl as u64, rec.extra.len() as u64];
        let Some(data) = find_lost_data(self.r, self.len, off, nl, &hints, rec.method, rec.csize, rec.usize, rec.crc, ctl)? else {
            return Ok(None);
        };
        {
            // 새 머리말: 크기·검사값을 머리말에 바로 적는다 (설명자 없음). 4GB 넘으면 zip64 칸
            let flags = rec.flags & !8;
            let big = rec.csize >= 0xFFFF_FFFF || rec.usize >= 0xFFFF_FFFF;
            let mut h = Vec::with_capacity(30 + nl as usize + 20);
            h.extend(LFH);
            h.extend((if big { rec.ver_needed.max(45) } else { rec.ver_needed }).to_le_bytes());
            h.extend(flags.to_le_bytes());
            h.extend(rec.method.to_le_bytes());
            h.extend(rec.time.to_le_bytes());
            h.extend(rec.date.to_le_bytes());
            h.extend(rec.crc.to_le_bytes());
            h.extend((if big { 0xFFFF_FFFF } else { rec.csize as u32 }).to_le_bytes());
            h.extend((if big { 0xFFFF_FFFF } else { rec.usize as u32 }).to_le_bytes());
            h.extend((nl as u16).to_le_bytes());
            h.extend((if big { 20u16 } else { 0 }).to_le_bytes());
            h.extend(&rec.name_raw);
            if big {
                h.extend(1u16.to_le_bytes());
                h.extend(16u16.to_le_bytes());
                h.extend(rec.usize.to_le_bytes());
                h.extend(rec.csize.to_le_bytes());
            }
            let hdr_len = h.len() as u64;
            return Ok(Some(Cand {
                off: data - hdr_len,
                hdr_len,
                name_raw: rec.name_raw.clone(),
                name: rec.name.clone(),
                ver_needed: rec.ver_needed,
                flags,
                method: rec.method,
                time: rec.time,
                date: rec.date,
                crc: rec.crc,
                csize: rec.csize,
                usize: rec.usize,
                made_by: rec.made_by,
                ext_attr: rec.ext_attr,
                extra: rec.extra.clone(),
                end: data + rec.csize,
                measured: true,
                rebuilt: Some(h),
            }));
        }
    }

    /// 저장된·deflate 항목은 창에서 바로 검사한다. 그 밖의 방식만 끝 목록을 다시 연다.
    fn check_payload(&mut self, c: &Cand, ctl: &Control, has_pw: bool) -> Result<Payload> {
        ctl.check()?;
        if c.is_dir() {
            return Ok(Payload::Keep);
        }
        if c.encrypted() {
            // 암호가 있으면 아래에서 실제로 풀어 검사한다. 없으면 예전처럼 구조만 확인하고 넣음
            return Ok(if has_pw { Payload::Defer } else { Payload::Keep });
        }
        if c.measured {
            return Ok(Payload::Keep);
        }
        let data = c.off + c.hdr_len;
        match c.method {
            0 => match self.hash_stored(data, c.csize, ctl) {
                Some(crc) if c.csize == c.usize && crc == c.crc => Ok(Payload::Keep),
                Some(_) if c.csize != c.usize => Ok(Payload::Drop(Why::Truncated)),
                Some(_) => Ok(Payload::Drop(Why::Crc)),
                None if ctl.is_cancelled() => Err(Error::Cancelled),
                None => Ok(Payload::Drop(Why::Damaged)),
            },
            8 => {
                if self.r.seek(SeekFrom::Start(data)).is_err() {
                    return Ok(Payload::Drop(Why::Truncated));
                }
                match measure_deflate(self.r, c.csize, c.usize, ctl, (&mut self.reported, data)) {
                    Some((ci, uo, crc)) if ci == c.csize && uo == c.usize && crc == c.crc => Ok(Payload::Keep),
                    Some((_, uo, _)) if uo != c.usize => Ok(Payload::Drop(Why::Truncated)),
                    Some(_) => Ok(Payload::Drop(Why::Crc)),
                    None if ctl.is_cancelled() => Err(Error::Cancelled),
                    None => Ok(Payload::Drop(Why::Damaged)),
                }
            }
            _ => Ok(Payload::Defer),
        }
    }
}


/// 앞 머리말이 지워진 항목의 데이터 시작 찾기. 머리말 길이(30 + 이름 + 덧붙임)를 몇 가지로 맞춰 보고,
/// 끝까지 풀어 검사값·크기가 끝 목록과 모두 맞는 자리만 돌려준다. 저장·Deflate 만 (그 밖에는 검사할 수 없어 None).
/// 고치기와 「손상된 파일만 빼고 풀기」가 같이 쓴다. 맞는 자리가 없으면 None (그 항목은 빠짐으로 남음).
#[allow(clippy::too_many_arguments)]
pub fn find_lost_data<R: Read + Seek>(r: &mut R, len: u64, off: u64, name_len: u64, extra_hints: &[u64], method: u16, csize: u64, usize: u64, crc: u32, ctl: &Control) -> Result<Option<u64>> {
    if !matches!(method, 0 | 8) || (method == 0 && csize != usize) {
        return Ok(None);
    }
    let mut tries: Vec<u64> = Vec::new();
    for x in extra_hints.iter().copied().chain([0u64, 20, 28]) {
        for x in [x, x + 20] {
            if x <= 0xFFFF && !tries.contains(&x) {
                tries.push(x);
            }
        }
    }
    let mut buf = vec![0u8; 256 * 1024];
    for x in tries {
        ctl.check()?;
        let data = off + 30 + name_len + x;
        if data.checked_add(csize).is_none_or(|e| e > len) || r.seek(SeekFrom::Start(data)).is_err() {
            continue;
        }
        let good = if method == 0 {
            let mut h = crc32fast::Hasher::new();
            let mut left = csize;
            let mut ok = true;
            while left > 0 {
                ctl.check()?;
                let n = (left as usize).min(buf.len());
                if r.read_exact(&mut buf[..n]).is_err() {
                    ok = false;
                    break;
                }
                h.update(&buf[..n]);
                left -= n as u64;
            }
            ok && h.finalize() == crc
        } else {
            // 진행 막대는 건드리지 않는다 (이미 지나간 자리)
            let mut seen = u64::MAX;
            matches!(measure_deflate(r, csize, usize, ctl, (&mut seen, data)), Some((ci, uo, c)) if ci == csize && uo == usize && c == crc)
        };
        if ctl.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if good {
            return Ok(Some(data));
        }
    }
    Ok(None)
}

/// 풀 때 다시 읽으며 검사값·크기를 한 번 더 확인하는 읽기 감싸개 (찾은 뒤 파일이 바뀌었을 때 대비)
pub struct CheckedRead<R: Read> {
    inner: R,
    h: crc32fast::Hasher,
    n: u64,
    want_crc: u32,
    want_len: u64,
}

impl<R: Read> CheckedRead<R> {
    pub fn new(inner: R, want_crc: u32, want_len: u64) -> Self {
        Self { inner, h: crc32fast::Hasher::new(), n: 0, want_crc, want_len }
    }
}

impl<R: Read> Read for CheckedRead<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let k = self.inner.read(buf)?;
        self.h.update(&buf[..k]);
        self.n += k as u64;
        if self.n > self.want_len || (k == 0 && (self.n != self.want_len || self.h.clone().finalize() != self.want_crc)) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "checksum mismatch"));
        }
        Ok(k)
    }
}

/// 검사용으로 원본 데이터 + 새 끝 목록을 하나로 보여 주는 읽기 도구
struct Joined<'a> {
    base: &'a mut crate::source::MultiReader,
    base_len: u64,
    tail: Vec<u8>,
    pos: u64,
}

impl Read for Joined<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos < self.base_len {
            let n = ((self.base_len - self.pos) as usize).min(buf.len());
            self.base.seek(SeekFrom::Start(self.pos))?;
            let got = self.base.read(&mut buf[..n])?;
            self.pos += got as u64;
            return Ok(got);
        }
        let o = (self.pos - self.base_len) as usize;
        if o >= self.tail.len() {
            return Ok(0);
        }
        let n = (self.tail.len() - o).min(buf.len());
        buf[..n].copy_from_slice(&self.tail[o..o + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Joined<'_> {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        let total = (self.base_len + self.tail.len() as u64) as i128;
        let np = match p {
            SeekFrom::Start(x) => x as i128,
            SeekFrom::End(x) => total + x as i128,
            SeekFrom::Current(x) => self.pos as i128 + x as i128,
        };
        if np < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek"));
        }
        self.pos = np as u64;
        Ok(self.pos)
    }
}

/// 끝 목록 쓰기: 각 항목의 (새 위치) 와 값. zip64 는 필요할 때만
fn central(cands: &[&Cand], offs: &[u64], cd_start: u64) -> Vec<u8> {
    let mut o = Vec::new();
    for (c, &off) in cands.iter().zip(offs) {
        let mut z = Vec::new();
        let us = if c.usize >= 0xFFFF_FFFF { z.extend(c.usize.to_le_bytes()); 0xFFFF_FFFF } else { c.usize as u32 };
        let cs = if c.csize >= 0xFFFF_FFFF { z.extend(c.csize.to_le_bytes()); 0xFFFF_FFFF } else { c.csize as u32 };
        let of = if off >= 0xFFFF_FFFF { z.extend(off.to_le_bytes()); 0xFFFF_FFFF } else { off as u32 };
        let mut extra = Vec::new();
        if !z.is_empty() {
            extra.extend(1u16.to_le_bytes());
            extra.extend((z.len() as u16).to_le_bytes());
            extra.extend(&z);
        }
        extra.extend(&c.extra);
        let extra = &extra[..extra.len().min(65_535)];
        let ver_needed = if z.is_empty() { c.ver_needed } else { c.ver_needed.max(45) };
        o.extend(CDH);
        o.extend(c.made_by.to_le_bytes());
        o.extend(ver_needed.to_le_bytes());
        o.extend(c.flags.to_le_bytes());
        o.extend(c.method.to_le_bytes());
        o.extend(c.time.to_le_bytes());
        o.extend(c.date.to_le_bytes());
        o.extend(c.crc.to_le_bytes());
        o.extend(cs.to_le_bytes());
        o.extend(us.to_le_bytes());
        o.extend((c.name_raw.len() as u16).to_le_bytes());
        o.extend((extra.len() as u16).to_le_bytes());
        o.extend(0u16.to_le_bytes()); // 설명
        o.extend(0u16.to_le_bytes()); // 디스크
        o.extend(0u16.to_le_bytes()); // 내부 속성
        o.extend(c.ext_attr.to_le_bytes());
        o.extend(of.to_le_bytes());
        o.extend(&c.name_raw);
        o.extend(extra);
    }
    let cd_size = o.len() as u64;
    let n = cands.len() as u64;
    let need64 = n >= 0xFFFF || cd_size >= 0xFFFF_FFFF || cd_start >= 0xFFFF_FFFF;
    if need64 {
        let z_at = cd_start + cd_size;
        o.extend(b"PK\x06\x06");
        o.extend(44u64.to_le_bytes());
        o.extend(45u16.to_le_bytes());
        o.extend(45u16.to_le_bytes());
        o.extend(0u32.to_le_bytes());
        o.extend(0u32.to_le_bytes());
        o.extend(n.to_le_bytes());
        o.extend(n.to_le_bytes());
        o.extend(cd_size.to_le_bytes());
        o.extend(cd_start.to_le_bytes());
        o.extend(b"PK\x06\x07");
        o.extend(0u32.to_le_bytes());
        o.extend(z_at.to_le_bytes());
        o.extend(1u32.to_le_bytes());
    }
    let n16 = if need64 { 0xFFFF } else { n as u16 };
    o.extend(b"PK\x05\x06");
    o.extend(0u16.to_le_bytes());
    o.extend(0u16.to_le_bytes());
    o.extend(n16.to_le_bytes());
    o.extend(n16.to_le_bytes());
    o.extend((if need64 { 0xFFFF_FFFF } else { cd_size as u32 }).to_le_bytes());
    o.extend((if need64 { 0xFFFF_FFFF } else { cd_start as u32 }).to_le_bytes());
    o.extend(0u16.to_le_bytes());
    o
}

/// 이름 정하기: '<이름> (고침).zip' (있으면 (고침 2) …)
pub fn output_path(input: &Path) -> PathBuf {
    let dir = input.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive.zip".into());
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name.clone(),
    };
    let tag = t!("고침");
    let first = dir.join(format!("{stem} ({tag}).zip"));
    if !first.exists() {
        return first;
    }
    (2u32..).map(|n| dir.join(format!("{stem} ({tag} {n}).zip"))).find(|p| !p.exists()).unwrap_or_else(|| dir.join(format!("{stem} ({tag} {}).zip", std::process::id())))
}

/// 새 파일을 쓰기 전에 남은 공간 확인 (모르면 그냥 진행: 쓰다 모자라면 임시 파일을 지우고 알린다)
fn short_of_room(need: u64, free: Option<u64>, reserve: u64) -> Option<Error> {
    let free = free?;
    (need.saturating_add(reserve) > free).then(|| Error::NoSpace { need: need.saturating_add(reserve), free })
}

/// 분할 ZIP(.z01 … .zip)에서 가운데 조각이 빠졌으면, 마지막 .zip 이 말하는 조각 번호까지 있는 조각을 모두 모은다.
/// 빠진 조각은 건너뛰고, 그 안내 문장을 함께 돌려준다.
fn span_with_gaps(parts: crate::source::Parts) -> (crate::source::Parts, Option<String>) {
    use crate::source::SplitStyle;
    let Some(last) = parts.paths.last().cloned() else { return (parts, None) };
    let is_zip = last.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !is_zip || !matches!(parts.style, SplitStyle::ZipSpan | SplitStyle::None) {
        return (parts, None);
    }
    let Some(disk) = crate::zipspan::eocd_disk(&last).filter(|&d| d > 0 && d <= 10_000) else { return (parts, None) };
    let Some(missing) = crate::zipspan::missing_piece_error(&last, disk) else { return (parts, None) };
    let (Some(dir), Some(stem)) = (last.parent(), last.file_stem().map(|s| s.to_string_lossy().into_owned())) else { return (parts, None) };
    let width = if disk >= 100 { 3 } else { 2 };
    let mut paths: Vec<PathBuf> = (1..=disk)
        .filter_map(|n| {
            let name = format!("{stem}.z{n:0width$}");
            [dir.join(&name), dir.join(name.to_uppercase())].into_iter().find(|p| p.is_file())
        })
        .collect();
    paths.push(last);
    (crate::source::Parts { style: SplitStyle::ZipSpan, paths }, Some(missing.to_string()))
}

/// 고치기. `out` 이 없으면 원본 옆에 '<이름> (고침).zip'.
pub fn repair(input: &Path, out: Option<&Path>, ctl: &Control) -> Result<RepairReport> {
    repair_with(input, out, None, ctl)
}

/// 고치기. 비공개 목차 ZIP은 암호로 안쪽을 풀어, 검사값이 맞는 항목만 보통 ZIP 에 담는다.
/// `CONTENTS.zip` 을 검사 없이 복사하지 않고, 영수증과도 섞지 않는다.
pub fn repair_with(input: &Path, out: Option<&Path>, password: Option<&crate::secret::Secret>, ctl: &Control) -> Result<RepairReport> {
    // 겹침 폭탄: 여러 항목이 같은 데이터를 가리키는 ZIP 은 고쳐서 살리지 않음
    if std::fs::File::open(input).map(|mut f| crate::open::zip_entries_overlap(&mut f)).unwrap_or(false) {
        return Err(crate::error::Error::Unsafe(crate::t!("여러 항목이 같은 데이터를 함께 가리켜요. 조작된 압축 파일 같아요").into()));
    }
    if crate::compress::is_hidden_indexed(input) {
        let Some(pw) = password else {
            return Err(Error::PasswordRequired);
        };
        return crate::zipsalvage::repair_hidden(input, out, pw, ctl);
    }
    let (parts, missing_piece) = span_with_gaps(crate::source::discover_parts(input));
    let mut mr = crate::source::MultiReader::open(&parts.paths)?;
    let len = mr.len();
    if len < 30 {
        return Err(Error::Format(t!("ZIP 파일이 아니거나 너무 짧아요").into()));
    }
    // 끝 목록: 표준 분할(.z01 … .zip)은 조각마다 적힌 위치를 이어 붙인 위치로 바꿔 주는 읽개로 읽는다

    let cd = match parts.style {
        _ if missing_piece.is_some() => None,
        crate::source::SplitStyle::ZipSpan => crate::zipspan::SpanZip::open(&parts.paths).ok().and_then(|mut s| {
            let l = s.seek(SeekFrom::End(0)).ok()?;
            read_central(&mut s, l)
        }),
        _ => read_central(&mut mr, len),
    };
    let mut rep = RepairReport { had_central: cd.is_some(), missing_piece, ..Default::default() };
    // 진행 막대: 훑기는 파일 길이만큼, 뒤의 검사·쓰기는 시작할 때 분모에 더한다 (add_total)
    ctl.set_total(len.max(1));
    // 1) 훑기 (+ 저장된·deflate 는 바로 검사)
    let mut cands: Vec<Cand> = Vec::new();
    let mut ok_first: Vec<bool> = Vec::new();
    let mut deferred_first: Vec<bool> = Vec::new();
    let mut pending = false;
    let mut gaps = false;
    let mut rebuilt_any = false;
    let mut hit_cap = false;
    let mut crc_rows: Vec<Row> = Vec::new();
    {
        let mut sc = Scan::new(&mut mr, len);
        // 표준 분할 ZIP 맨 앞의 '분할 표시'(PK 07 08) 4바이트는 틈이 아님
        let mut pos = if parts.style == crate::source::SplitStyle::ZipSpan && starts_with_span_mark(&mut sc.r) { 4 } else { 0 };
        while let Some(at) = sc.find_next(pos, ctl) {
            ctl.check()?;
            if at != pos {
                gaps = true;
            }
            match sc.parse(at, cd.as_ref(), ctl) {
                Ok(c) => {
                    pos = c.end.max(at + 4);
                    match sc.check_payload(&c, ctl, password.is_some())? {
                        Payload::Keep => {
                            ok_first.push(true);
                            deferred_first.push(false);
                            if c.encrypted() && !c.is_dir() {
                                rep.unverified += 1;
                            }
                        }
                        Payload::Drop(w) => {
                            crc_rows.push(Row::new(c.name.clone(), Status::Failed, w));
                            ok_first.push(false);
                            deferred_first.push(false);
                            // 버린 항목의 크기가 틀렸으면 그 끝 위치도 믿을 수 없다: 끝에 다음 머리가 없으면 바로 뒤부터 다시 찾아 뒤 항목을 말없이 넘기지 않는다
                            if c.end < len && !sc.sig_at(c.end) {
                                pos = at + 4;
                            }
                        }
                        Payload::Defer => {
                            ok_first.push(false);
                            deferred_first.push(true);
                            pending = true;
                        }
                    }
                    cands.push(c);
                    if cands.len() >= repair_entry_cap() {
                        hit_cap = true;
                        break;
                    }
                }
                Err((name, why)) => {
                    gaps = true;
                    if let Some(n) = name {
                        rep.rows.push(Row::new(n, Status::Failed, why));
                    }
                    pos = at + 4;
                }
            }
            sc.bump(ctl, pos);
        }
        ctl.check()?;
        sc.bump(ctl, len);
    }
    // 끝 목록에는 있는데 머리말을 찾지 못한 항목 (그 자리가 0 등으로 지워짐): 결과에 빠진 항목으로 적는다
    if let Some(m) = cd.as_ref().filter(|_| cands.len() < MAX_ENTRIES) {
        let mut left: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for n in cands.iter().map(|c| c.name.as_str()).chain(rep.rows.iter().map(|r| r.path.as_str())) {
            *left.entry(n).or_default() += 1;
        }
        let mut recs: Vec<(&u64, &CdRec)> = m.iter().collect();
        recs.sort_by_key(|(o, _)| **o);
        let mut lost = Vec::new();
        let mut back: Vec<Cand> = Vec::new();
        {
            let mut sc = Scan::new(&mut mr, len);
            for (&off, rec) in recs {
                // 자리가 파일 밖(앞이 잘려 나간 곳)이면 되살릴 수 없으니, 아래 「뺀 것」 셈(출시본 문구)에 맡긴다
                if rec.name.ends_with('/') || off >= len {
                    continue;
                }
                match left.get_mut(rec.name.as_str()) {
                    Some(k) if *k > 0 => *k -= 1,
                    // 앞 머리말이 지워진 항목: 끝 목록의 위치·크기로 데이터를 직접 찾아 검사값이 맞으면 살린다
                    _ => match sc.rebuild_from_central(off, rec, ctl)? {
                        Some(c) => back.push(c),
                        None => lost.push(Row::new(rec.name.clone(), Status::Failed, Why::Damaged)),
                    },
                }
            }
        }
        if !back.is_empty() {
            rebuilt_any = true;
            for c in back {
                cands.push(c);
                ok_first.push(true);
                deferred_first.push(false);
            }
            // 원래 순서(파일 안 위치)대로
            let mut idx: Vec<usize> = (0..cands.len()).collect();
            idx.sort_by_key(|&i| cands[i].off);
            let take = |v: &mut Vec<bool>| idx.iter().map(|&i| v[i]).collect::<Vec<bool>>();
            ok_first = take(&mut ok_first);
            deferred_first = take(&mut deferred_first);
            let mut old: Vec<Option<Cand>> = std::mem::take(&mut cands).into_iter().map(Some).collect();
            cands = idx.iter().map(|&i| old[i].take().expect("한 번씩")).collect();
        }
        rep.rows.extend(lost);
    }
    // (머리말 되살리기 다음에) 중앙 목록에는 있는데 머리글을 찾지 못한 파일 (앞이 잘려 사라진 것 등): 말없이 넘기지 않고 「뺀 것」으로 셈
    if let Some(m) = cd.as_ref() {
        let offs: std::collections::HashSet<u64> = cands.iter().map(|c| c.off).collect();
        let names: std::collections::HashSet<&[u8]> = cands.iter().map(|c| c.name_raw.as_slice()).collect();
        let mut missing: Vec<String> = m
            .iter()
            .filter(|(k, r)| !offs.contains(k) && !names.contains(r.name_raw.as_slice()) && !r.name_raw.ends_with(b"/"))
            // 위에서 이미 「손상됐어요」로 적은 항목(보이는 이름)은 다시 적지 않는다
            .filter(|(_, r)| !rep.rows.iter().any(|row| row.path == r.name))
            .map(|(_, r)| String::from_utf8_lossy(&r.name_raw).into_owned())
            .filter(|n| !rep.rows.iter().any(|row| &row.path == n))
            .collect();
        missing.sort();
        for n in missing {
            rep.rows.push(Row::new(n, Status::Failed, Why::Other(t!("압축 파일 안에서 이 파일의 정보를 찾지 못했어요 (앞부분이 잘렸을 수 있어요)").into())));
        }
    }
    rep.found = cands.len() + rep.rows.len();
    // 같은 이름이 두 번(덧붙여 고친 흔적): ZIP 한 개에 같은 이름은 둘 수 없어 뒤의 것을 'a (2).txt' 로 바꿔 둘 다 살린다
    {
        let mut used: std::collections::HashSet<Vec<u8>> = cands.iter().map(|c| c.name_raw.clone()).collect();
        let mut seen: std::collections::HashSet<Vec<u8>> = std::collections::HashSet::new();
        for c in cands.iter_mut() {
            if seen.insert(c.name_raw.clone()) || c.is_dir() {
                continue;
            }
            let (dir, file) = c.name.rsplit_once('/').map_or((String::new(), c.name.clone()), |(d, f)| (format!("{d}/"), f.to_string()));
            if let Some(n) = (2u32..10_000).map(|n| format!("{dir}{}", crate::extract::numbered(&file, n))).find(|n| used.insert(n.as_bytes().to_vec())) {
                c.name = n.clone();
                c.name_raw = n.into_bytes();
                c.flags |= 0x0800;
            }
        }
    }
    rep.rows.extend(crc_rows);
    if cands.is_empty() {
        return Err(Error::Format(t!("살릴 수 있는 항목을 찾지 못했어요 (ZIP 이 아니거나 너무 많이 손상됐어요)").into()));
    }
    // 비공개 목차의 안쪽 묶음은 암호 없이 그대로 넣지 않는다.
    if cands.iter().any(|c| c.name == crate::compress::HIDDEN_PAYLOAD_NAME && c.encrypted()) {
        let Some(pw) = password else {
            return Err(Error::PasswordRequired);
        };
        return crate::zipsalvage::repair_hidden(input, out, pw, ctl);
    }
    // 2) 저장·deflate 가 아닌 방식만 새 끝 목록으로 한 번 더 연다.
    let mut ok = ok_first;
    let deferred = deferred_first;
    if pending {
        let all: Vec<&Cand> = cands.iter().collect();
        let offs: Vec<u64> = cands.iter().map(|c| c.off).collect();
        let tail = central(&all, &offs, len);
        {
            let j = Joined { base: &mut mr, base_len: len, tail, pos: 0 };
            let mut za = zip::ZipArchive::new(j).map_err(|e| Error::Format(t!("고친 목록을 읽을 수 없어요: {a0}", a0 = e)))?;
            let mut buf = vec![0u8; 256 * 1024];
            ctl.add_total(cands.iter().zip(&deferred).filter(|(c, d)| **d && !c.is_dir()).map(|(c, _)| c.usize.max(1)).sum());
            for (i, c) in cands.iter().enumerate() {
                if !deferred[i] {
                    continue;
                }
                ctl.check()?;
                if c.is_dir() {
                    ok[i] = true;
                    continue;
                }
                // 이 항목 몫(풀린 크기)만큼만 진행에 더하고, 일찍 끝나면 남은 몫을 채운다
                let share = c.usize.max(1);
                let mut credited = 0u64;
                let r: std::result::Result<u64, Why> = (|| {
                    let mut f = if c.encrypted() {
                        let Some(pw) = password else { return Err(Why::NoPassword); };
                        match za.by_index_decrypt(i, pw.as_bytes()) {
                            Ok(f) => f,
                            Err(zip::result::ZipError::InvalidPassword) => return Err(Why::WrongPassword),
                            Err(e) => {
                                let s = e.to_string().to_lowercase();
                                if s.contains("password") {
                                    return Err(Why::WrongPassword);
                                }
                                return Err(Why::Other(e.to_string()));
                            }
                        }
                    } else {
                        za.by_index(i).map_err(|e| Why::Other(e.to_string()))?
                    };
                    let mut n = 0u64;
                    loop {
                        if ctl.is_cancelled() {
                            return Err(Why::Cancelled);
                        }
                        match f.read(&mut buf) {
                            Ok(0) => return Ok(n),
                            Ok(k) => {
                                let add = (k as u64).min(share - credited);
                                credited += add;
                                ctl.add_done(add);
                                n += k as u64;
                                if n > c.usize {
                                    return Err(Why::Damaged);
                                }
                            }
                            Err(e) if e.to_string().to_lowercase().contains("checksum") => return Err(Why::Crc),
                            Err(_) => return Err(Why::Damaged),
                        }
                    }
                })();
                ctl.add_done(share - credited);
                match r {
                    Ok(n) if n == c.usize => ok[i] = true,
                    Ok(_) => rep.rows.push(Row::new(c.name.clone(), Status::Failed, Why::Truncated)),
                    Err(Why::Cancelled) => return Err(Error::Cancelled),
                    Err(w) => rep.rows.push(Row::new(c.name.clone(), Status::Failed, w)),
                }
            }
        }
    }
    let kept: Vec<&Cand> = cands.iter().zip(&ok).filter(|(_, k)| **k).map(|(c, _)| c).collect();
    rep.kept = kept.len();
    rep.dropped = rep.found - rep.kept;
    // 고칠 곳이 없음: 끝 목록이 멀쩡하고, 찾은 것이 목록과 같고, 뺀 것도 틈도 없음
    let cd_count = cd.as_ref().map_or(0, |m| m.len());
    if hit_cap {
        rep.stop_reason = Some(crate::tarfmt::entry_cap_msg(repair_entry_cap()));
    }
    if !hit_cap && rep.dropped == 0 && !gaps && !rebuilt_any && cd_count == cands.len() && crate::open::zip_reader(&parts).ok().is_some_and(|r| zip::ZipArchive::new(r).is_ok_and(|z| z.len() == cd_count)) {
        rep.nothing_wrong = true;
        for c in &kept {
            rep.rows.push(Row::new(c.name.clone(), Status::Ok, Why::None));
        }
        return Ok(rep);
    }
    if kept.is_empty() {
        return Err(Error::Format(t!("살릴 수 있는 항목이 없어요 (모두 손상됐어요)").into()));
    }
    // 쓰기 몫: 항목마다 머리말 1 + 옮겨 쓸 압축 데이터 크기
    ctl.add_total(kept.iter().map(|c| c.csize.saturating_add(1)).sum());
    // 3) 새 파일 쓰기 (같은 폴더에 임시 이름 → 끝나면 이름 바꿈. 원본은 읽기만)
    let dest = out.map(Path::to_path_buf).unwrap_or_else(|| output_path(input));
    let dir = dest.parent().map(Path::to_path_buf).unwrap_or_default();
    let need = kept.iter().map(|c| c.hdr_len + c.name_raw.len() as u64 + c.csize + 24 + 46 + 28 + c.extra.len() as u64).sum::<u64>() + 98;
    if let Some(e) = short_of_room(need, crate::diag::sys::free_disk_near(&dir), crate::limits::reserve_near(&dir)) {
        return Err(e);
    }
    let tmp = dir.join(format!(".hz-repair-{}-{}.tmp", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos())));
    let r: Result<()> = (|| {
        let mut w = io::BufWriter::with_capacity(1 << 20, std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?);
        let mut offs = Vec::with_capacity(kept.len());
        let mut pos = 0u64;
        let mut cbuf = vec![0u8; 1 << 20];
        for c in &kept {
            ctl.check()?;
            offs.push(pos);
            let mut h = match &c.rebuilt {
                Some(h) => h.clone(),
                None => {
                    let mut h = vec![0u8; c.hdr_len as usize];
                    mr.seek(SeekFrom::Start(c.off))?;
                    mr.read_exact(&mut h)?;
                    h
                }
            };
            let onl = u16le(&h, 26) as usize;
            if h.len() >= 30 + onl && h[30..30 + onl] != c.name_raw[..] {
                // 이름을 바꾼 항목: 머리말의 이름·길이·UTF-8 표시만 새로
                let mut nh = h[..30].to_vec();
                nh[26..28].copy_from_slice(&(c.name_raw.len() as u16).to_le_bytes());
                nh[6..8].copy_from_slice(&c.flags.to_le_bytes());
                nh.extend(&c.name_raw);
                nh.extend(&h[30 + onl..]);
                h = nh;
            }
            if c.flags & 8 == 0 {
                // 머리말의 값을 맞는 값으로 (zip64 자리는 그대로)
                if u32le(&h, 14) != c.crc {
                    h[14..18].copy_from_slice(&c.crc.to_le_bytes());
                }
                if u32le(&h, 18) != 0xFFFF_FFFF && c.csize < 0xFFFF_FFFF {
                    h[18..22].copy_from_slice(&(c.csize as u32).to_le_bytes());
                }
                if u32le(&h, 22) != 0xFFFF_FFFF && c.usize < 0xFFFF_FFFF {
                    h[22..26].copy_from_slice(&(c.usize as u32).to_le_bytes());
                }
            }
            w.write_all(&h)?;
            ctl.add_done(1);
            let mut left = c.csize;
            mr.seek(SeekFrom::Start(c.off + c.hdr_len))?;
            while left > 0 {
                let n = (left as usize).min(cbuf.len());
                mr.read_exact(&mut cbuf[..n])?;
                w.write_all(&cbuf[..n])?;
                ctl.add_done(n as u64);
                left -= n as u64;
            }
            pos += h.len() as u64 + c.csize;
            if c.flags & 8 != 0 {
                // 데이터 설명자는 새로 쓴다 (원본 것이 잘렸을 수 있음)
                let mut d = Vec::from(&DDS[..]);
                d.extend(c.crc.to_le_bytes());
                let (hn, hx) = (u16le(&h, 26) as usize, u16le(&h, 28) as usize);
                let z64_head = h.len() >= 30 + hn + hx && split_extra(&h[30 + hn..30 + hn + hx]).1.is_some();
                if z64_head || c.csize >= 0xFFFF_FFFF || c.usize >= 0xFFFF_FFFF {
                    d.extend(c.csize.to_le_bytes());
                    d.extend(c.usize.to_le_bytes());
                } else {
                    d.extend((c.csize as u32).to_le_bytes());
                    d.extend((c.usize as u32).to_le_bytes());
                }
                w.write_all(&d)?;
                pos += d.len() as u64;
            }
        }
        w.write_all(&central(&kept, &offs, pos))?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        // 다시 열어 목록이 맞는지 확인
        let z = zip::ZipArchive::new(std::fs::File::open(&tmp)?).map_err(|e| Error::Format(t!("고친 파일을 다시 읽을 수 없어요: {a0}", a0 = e)))?;
        if z.len() != kept.len() {
            return Err(Error::Format(t!("고친 파일의 항목 수가 맞지 않아요").into()));
        }
        drop(z);
        if dest.exists() {
            return Err(Error::Format(t!("같은 이름의 파일이 이미 있어요: {a0}", a0 = dest.display())));
        }
        std::fs::rename(&tmp, &dest)?;
        Ok(())
    })();
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    for c in &kept {
        rep.rows.push(Row::new(c.name.clone(), Status::Ok, if c.encrypted() && !c.is_dir() { Why::Other(t!("암호가 걸려 있어 내용 검사는 풀 때 해요").into()) } else { Why::None }));
    }
    rep.out = Some(dest);
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_check_stops_only_when_short() {
        assert!(matches!(short_of_room(10 << 20, Some(5 << 20), 0), Some(Error::NoSpace { .. })));
        assert!(matches!(short_of_room(10 << 20, Some(200 << 20), 256 << 20), Some(Error::NoSpace { .. })));
        assert!(short_of_room(10 << 20, Some(1 << 30), 256 << 20).is_none());
        assert!(short_of_room(10 << 20, Some(300 << 20), 256 << 20).is_none());
        assert!(short_of_room(u64::MAX, None, 256 << 20).is_none());
    }
}
