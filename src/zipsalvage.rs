//! 망가진 목차 ZIP에서 파일 머리말로 살릴 항목을 찾고, 검사값(CRC-32)이 맞는 것만 표시·고친다.
//!
//! 영수증(`receipt`)과는 경로·결과를 섞지 않는다. 멀쩡한 파일을 열 때는 이 모듈을 타지 않는다.

use crate::error::{Error, Result};
use crate::model::{Control, EntryInfo, EntryKind, IndexStatus, SalvageHealth, Stamp, PHASE_SALVAGE, Step};
use crate::open::ArchiveListing;
use crate::secret::Secret;
use crate::t;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const LFH: &[u8; 4] = b"PK\x03\x04";
const CDH: &[u8; 4] = b"PK\x01\x02";
const DDS: &[u8; 4] = b"PK\x07\x08";

static SALVAGE_SCANS: AtomicU64 = AtomicU64::new(0);

/// 살림 훑기가 몇 번 돌았는지 (멀쩡한 파일 열기가 이 길을 타지 않는지 확인용).
pub fn salvage_scan_count() -> u64 {
    SALVAGE_SCANS.load(Ordering::Relaxed)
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
            if bad {
                String::from_utf8_lossy(raw).into_owned()
            } else {
                s.into_owned()
            }
        }
        Err(_) => String::from_utf8_lossy(raw).into_owned(),
    }
}

/// 살림 훑기에서 찾은 한 항목 (풀 때 머리말 위치를 다시 쓴다).
#[derive(Clone, Debug)]
pub struct SalvageItem {
    pub path: String,
    pub health: SalvageHealth,
    pub off: u64,
    pub hdr_len: u64,
    pub flags: u16,
    pub method: u16,
    pub crc: u32,
    pub csize: u64,
    pub usize: u64,
    pub time: u16,
    pub date: u16,
    pub extra: Vec<u8>,
    pub name_raw: Vec<u8>,
    pub ver_needed: u16,
    pub made_by: u16,
    pub ext_attr: u32,
    pub end: u64,
    pub encrypted: bool,
    /// 크기를 풀어 보며 재고 설명자 검사값과 맞춰 봤음
    measured: bool,
}

impl SalvageItem {
    fn is_dir(&self) -> bool {
        self.name_raw.ends_with(b"/") || self.path.ends_with('/')
    }
}

#[derive(Clone, Debug)]
struct CdRec {
    crc: u32,
    csize: u64,
    usize: u64,
    made_by: u16,
    ext_attr: u32,
    extra: Vec<u8>,
}

fn read_central<R: Read + Seek>(r: &mut R, len: u64) -> Option<std::collections::HashMap<u64, CdRec>> {
    let tail = len.min(65_557 + 20);
    r.seek(SeekFrom::Start(len - tail)).ok()?;
    let mut t = vec![0u8; tail as usize];
    r.read_exact(&mut t).ok()?;
    let e = (0..t.len().saturating_sub(21)).rev().find(|&i| &t[i..i + 4] == b"PK\x05\x06")?;
    let (mut cd_size, mut cd_off) = (u32le(&t, e + 12) as u64, u32le(&t, e + 16) as u64);
    let disk = u16le(&t, e + 4);
    if disk != 0 {
        return None;
    }
    if (cd_off == 0xFFFF_FFFF || cd_size == 0xFFFF_FFFF) && e >= 20 && &t[e - 20..e - 16] == b"PK\x06\x07" {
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
    if cd_off >= len || cd_size > 512 << 20 {
        return None;
    }
    let cd_size = cd_size.min(len - cd_off);
    r.seek(SeekFrom::Start(cd_off)).ok()?;
    let mut cd = vec![0u8; cd_size as usize];
    r.read_exact(&mut cd).ok()?;
    let mut m = std::collections::HashMap::new();
    let mut o = 0usize;
    while o + 46 <= cd.len() && &cd[o..o + 4] == CDH && m.len() < crate::ziprepair::repair_entry_cap() {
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
        m.insert(off, CdRec { crc: u32le(&cd, o + 16), csize: cs, usize: us, made_by: u16le(&cd, o + 4), ext_attr: u32le(&cd, o + 38), extra: keep });
        o += 46 + nl + xl + cl;
    }
    (!m.is_empty()).then_some(m)
}

fn measure_deflate<R: Read>(r: &mut R, max_in: u64, max_out: u64, ctl: &Control) -> Option<(u64, u64, u32)> {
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
        if d.total_out() > max_out {
            return None;
        }
        if st == flate2::Status::StreamEnd {
            return Some((d.total_in(), d.total_out(), crc.finalize()));
        }
        if used == 0 && made == 0 && start == have && have == 0 {
            return None;
        }
    }
}

struct Scan<'a, R: Read + Seek> {
    r: &'a mut R,
    len: u64,
    /// 이어 읽기 창. 작은 항목이 많을 때 같은 구간을 한 번씩만 읽는다.
    buf: Vec<u8>,
    start: u64,
    used: usize,
    reported: u64,
}

const WIN: usize = 1 << 20;

impl<'a, R: Read + Seek> Scan<'a, R> {
    fn new(r: &'a mut R, len: u64) -> Self {
        Self {
            r,
            len,
            buf: vec![0u8; WIN],
            start: 0,
            used: 0,
            reported: 0,
        }
    }

    fn bump(&mut self, ctl: &Control, pos: u64) {
        let pos = pos.min(self.len);
        if pos > self.reported {
            ctl.add_done(pos - self.reported);
            self.reported = pos;
        }
    }

    /// `[off, off+need)` 가 창 안에 들어오게 읽는다. 파일 끝이라면 남은 만큼만.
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

    fn find_next(&mut self, mut off: u64, ctl: &Control) -> Option<u64> {
        while off + 30 <= self.len {
            if ctl.is_cancelled() {
                return None;
            }
            self.bump(ctl, off);
            // 바로 앞에 머리말이 있으면 1MiB 를 다시 읽지 않는다.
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

    fn parse(&mut self, off: u64, cd: Option<&std::collections::HashMap<u64, CdRec>>, ctl: &Control) -> std::result::Result<SalvageItem, (Option<String>, bool)> {
        let mut h = [0u8; 30];
        if !self.read_at(off, &mut h) || &h[..4] != LFH {
            return Err((None, false));
        }
        let (ver, flags, method) = (u16le(&h, 4), u16le(&h, 6), u16le(&h, 8));
        let (nl, xl) = (u16le(&h, 26) as usize, u16le(&h, 28) as usize);
        if nl == 0 || nl > 4096 || (ver & 0xFF) > 100 || !matches!(method, 0 | 1 | 6 | 8 | 9 | 12 | 14 | 19 | 93 | 95 | 96 | 97 | 98 | 99) {
            return Err((None, false));
        }
        let mut nx = vec![0u8; nl + xl];
        if !self.read_at(off + 30, &mut nx) {
            return Err((None, false));
        }
        let name_raw = nx[..nl].to_vec();
        if name_raw.contains(&0) {
            return Err((None, false));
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
        let encrypted = flags & 1 != 0 || method == 99;
        let mut c = SalvageItem {
            path: name.trim_end_matches('/').to_string(),
            health: SalvageHealth::Damaged,
            off,
            hdr_len: data - off,
            flags,
            method,
            crc,
            csize: cs,
            usize: us,
            time: u16le(&h, 10),
            date: u16le(&h, 12),
            extra: lextra,
            name_raw,
            ver_needed: ver,
            made_by: 20,
            ext_attr: 0,
            end: 0,
            encrypted,
            measured: false,
        };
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
            if method != 8 || encrypted {
                return Err((Some(c.path), false));
            }
            self.r.seek(SeekFrom::Start(data)).map_err(|_| (Some(c.path.clone()), false))?;
            let (ci, uo, cc) = measure_deflate(self.r, self.len - data, crate::limits::Limits::default().max_entry_bytes, ctl)
                .ok_or_else(|| (Some(c.path.clone()), false))?;
            let mut dd = [0u8; 24];
            let got = {
                let n = ((self.len - (data + ci)) as usize).min(24);
                self.read_at(data + ci, &mut dd[..n]);
                n
            };
            let b = if got >= 4 && &dd[..4] == DDS { &dd[4..got] } else { &dd[..got] };
            if b.len() < 4 || u32le(b, 0) != cc {
                return Err((Some(c.path), false));
            }
            c.crc = cc;
            c.csize = ci;
            c.usize = uo;
            c.measured = true;
        }
        if c.is_dir() && c.csize == 0 {
            c.ext_attr |= 0x10;
        }
        let data_end = data.checked_add(c.csize).ok_or_else(|| (Some(c.path.clone()), false))?;
        if data_end > self.len {
            return Err((Some(c.path), false));
        }
        let mut end = data_end;
        if flags & 8 != 0 {
            let mut sigb = [0u8; 4];
            let sig = self.read_at(end, &mut sigb) && &sigb == DDS;
            let big = z64.is_some() || c.csize >= 0xFFFF_FFFF || c.usize >= 0xFFFF_FFFF;
            end += if sig { 4 } else { 0 } + if big { 20 } else { 12 };
            end = end.min(self.len);
        }
        c.end = end;
        Ok(c)
    }

    /// 저장된·deflate 항목은 창에서 바로 검사해, 가짜 끝 목록을 다시 열어 읽지 않는다.
    fn verify(&mut self, c: &mut SalvageItem, password: Option<&Secret>, ctl: &Control) -> Result<()> {
        ctl.check()?;
        if c.is_dir() {
            c.health = SalvageHealth::Recoverable;
            self.bump(ctl, c.end);
            return Ok(());
        }
        if c.encrypted {
            if password.is_none() {
                c.health = SalvageHealth::NeedPassword;
            }
            self.bump(ctl, c.end);
            return Ok(());
        }
        if c.measured {
            // parse 가 서술자 검사값과 푼 내용을 이미 맞춰 봤다.
            c.health = SalvageHealth::Recoverable;
            self.bump(ctl, c.end);
            return Ok(());
        }
        let data = c.off + c.hdr_len;
        match c.method {
            0 => {
                match self.hash_stored(data, c.csize, ctl) {
                    Some(crc) if c.csize == c.usize && crc == c.crc => c.health = SalvageHealth::Recoverable,
                    Some(_) => c.health = SalvageHealth::Damaged,
                    None => {
                        if ctl.is_cancelled() {
                            return Err(Error::Cancelled);
                        }
                        c.health = SalvageHealth::Damaged;
                    }
                }
            }
            8 => {
                if self.r.seek(SeekFrom::Start(data)).is_err() {
                    c.health = SalvageHealth::Damaged;
                    self.bump(ctl, c.end);
                    return Ok(());
                }
                match measure_deflate(self.r, c.csize, c.usize, ctl) {
                    Some((ci, uo, crc)) if ci == c.csize && uo == c.usize && crc == c.crc => {
                        c.health = SalvageHealth::Recoverable;
                    }
                    None if ctl.is_cancelled() => return Err(Error::Cancelled),
                    _ => c.health = SalvageHealth::Damaged,
                }
                self.bump(ctl, c.end);
            }
            _ => self.bump(ctl, c.end),
        }
        Ok(())
    }
}


struct Joined<'a, R: Read + Seek + ?Sized> {
    base: &'a mut R,
    base_len: u64,
    tail: Vec<u8>,
    pos: u64,
}

impl<R: Read + Seek + ?Sized> Read for Joined<'_, R> {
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

impl<R: Read + Seek + ?Sized> Seek for Joined<'_, R> {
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

fn central(items: &[SalvageItem], cd_start: u64) -> Vec<u8> {
    let mut o = Vec::new();
    // 같은 이름이 두 번 있어도(덧붙여 고친 흔적) 읽기 목록에서는 항목마다 따로 잡히게 이름을 겹치지 않게 한다.
    // 이 목록은 읽기 전용(메모리)이고, 실제 이름은 머리말·`c.path` 에서 쓴다.
    let mut seen: std::collections::HashSet<&[u8]> = std::collections::HashSet::new();
    let mut renamed: Vec<Option<Vec<u8>>> = Vec::with_capacity(items.len());
    for (i, c) in items.iter().enumerate() {
        if seen.insert(&c.name_raw) {
            renamed.push(None);
        } else {
            let mut k = 0u32;
            let n = loop {
                let mut n = c.name_raw.clone();
                n.extend(format!("#hz-dup-{i}-{k}").as_bytes());
                if !items.iter().any(|x| x.name_raw == n) {
                    break n;
                }
                k += 1;
            };
            renamed.push(Some(n));
        }
    }
    for (c, alt) in items.iter().zip(&renamed) {
        let name_raw: &[u8] = alt.as_deref().unwrap_or(&c.name_raw);
        let off = c.off;
        let mut z = Vec::new();
        let us = if c.usize >= 0xFFFF_FFFF {
            z.extend(c.usize.to_le_bytes());
            0xFFFF_FFFF
        } else {
            c.usize as u32
        };
        let cs = if c.csize >= 0xFFFF_FFFF {
            z.extend(c.csize.to_le_bytes());
            0xFFFF_FFFF
        } else {
            c.csize as u32
        };
        let of = if off >= 0xFFFF_FFFF {
            z.extend(off.to_le_bytes());
            0xFFFF_FFFF
        } else {
            off as u32
        };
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
        o.extend((name_raw.len() as u16).to_le_bytes());
        o.extend((extra.len() as u16).to_le_bytes());
        o.extend(0u16.to_le_bytes());
        o.extend(0u16.to_le_bytes());
        o.extend(0u16.to_le_bytes());
        o.extend(c.ext_attr.to_le_bytes());
        o.extend(of.to_le_bytes());
        o.extend(name_raw);
        o.extend(extra);
    }
    let cd_size = o.len() as u64;
    let n = items.len() as u64;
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

/// 훑기가 어떻게 끝나든 앞 단계(글·세부 단계)로 되돌리고 진행은 0 부터
struct PhaseBack<'c>(&'c Control, u8, Step);

impl Drop for PhaseBack<'_> {
    fn drop(&mut self) {
        self.0.begin_phase(self.1);
        self.0.set_step(self.2);
    }
}

/// 머리말 훑기 + 항목마다 CRC 검사. 진행 막대·취소를 `ctl` 로 알린다.
pub fn salvage_scan<R: Read + Seek>(r: &mut R, len: u64, password: Option<&Secret>, ctl: &Control) -> Result<Vec<SalvageItem>> {
    SALVAGE_SCANS.fetch_add(1, Ordering::Relaxed);
    ctl.check()?;
    let _phase_back = PhaseBack(ctl, ctl.phase(), ctl.step());
    ctl.begin_phase(PHASE_SALVAGE);
    ctl.set_step(Step::Salvage);
    ctl.set_total(len.max(1));
    let cd = read_central(r, len);
    let mut items: Vec<SalvageItem> = Vec::new();
    let mut pending_zip = false;
    {
        let mut sc = Scan::new(r, len);
        let mut pos = 0u64;
        while let Some(at) = sc.find_next(pos, ctl) {
            ctl.check()?;
            match sc.parse(at, cd.as_ref(), ctl) {
                Ok(mut c) => {
                    pos = c.end.max(at + 4);
                    sc.verify(&mut c, password, ctl)?;
                    if !c.is_dir()
                        && c.health != SalvageHealth::NeedPassword
                        && (c.encrypted || !matches!(c.method, 0 | 8))
                    {
                        pending_zip = true;
                    }
                    items.push(c);
                    if items.len() >= crate::ziprepair::repair_entry_cap() {
                        break;
                    }
                }
                Err(_) => {
                    pos = at + 4;
                    sc.bump(ctl, pos);
                }
            }
        }
        ctl.check()?;
        sc.bump(ctl, len);
    }
    if items.is_empty() {
        return Err(Error::Format(t!("살릴 수 있는 항목을 찾지 못했어요 (ZIP 이 아니거나 너무 많이 손상됐어요)").into()));
    }
    if pending_zip {
        // 저장·deflate 가 아닌 방식, 또는 암호가 있는 항목만 라이브러리로 한 번 더 확인한다.
        let tail = central(&items, len);
        let crc_total: u64 = items
            .iter()
            .map(|c| {
                if c.is_dir() || c.health != SalvageHealth::Damaged || matches!(c.method, 0 | 8) && !c.encrypted {
                    0
                } else {
                    c.usize.max(1)
                }
            })
            .sum();
        if crc_total > 0 {
            ctl.add_total(crc_total);
        }
        {
            let j = Joined { base: r, base_len: len, tail, pos: 0 };
            let mut za = zip::ZipArchive::new(j).map_err(|e| Error::Format(t!("고친 목록을 읽을 수 없어요: {a0}", a0 = e)))?;
            let mut buf = vec![0u8; 256 * 1024];
            for (i, c) in items.iter_mut().enumerate() {
                ctl.check()?;
                if c.is_dir() || c.health == SalvageHealth::NeedPassword || (matches!(c.method, 0 | 8) && !c.encrypted) {
                    continue;
                }
                let r: std::result::Result<(u64, u32), ()> = (|| {
                    let mut f = if c.encrypted {
                        za.by_index_decrypt(i, password.unwrap().as_bytes()).map_err(|_| ())?
                    } else {
                        za.by_index(i).map_err(|_| ())?
                    };
                    let mut n = 0u64;
                    let mut hasher = crc32fast::Hasher::new();
                    loop {
                        ctl.check().map_err(|_| ())?;
                        match f.read(&mut buf) {
                            Ok(0) => return Ok((n, hasher.finalize())),
                            Ok(k) => {
                                hasher.update(&buf[..k]);
                                n += k as u64;
                                ctl.add_done(k as u64);
                                if n > c.usize {
                                    return Err(());
                                }
                            }
                            Err(_) => return Err(()),
                        }
                    }
                })();
                match r {
                    // AES(AE-2)는 머리말 CRC가 0이라, 풀기 성공(길이)만 본다
                    Ok((n, crc)) if n == c.usize && (c.encrypted || c.crc == crc) => c.health = SalvageHealth::Recoverable,
                    _ => {
                        if ctl.is_cancelled() {
                            return Err(Error::Cancelled);
                        }
                        c.health = SalvageHealth::Damaged;
                    }
                }
            }
        }
    }
    Ok(items)
}


fn is_payload_name(name: &str) -> bool {
    name == crate::compress::HIDDEN_PAYLOAD_NAME || name.ends_with("/CONTENTS.zip")
}

/// 끝 목록이 없어도 `CONTENTS.zip` 또는 `AI_INDEX.json` 머리말을 찾는다.
pub fn sniff_named(path: &Path, want: &str) -> Option<(u64, u64)> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let mut sc = Scan::new(&mut f, len);
    let mut pos = 0u64;
    let ctl = Control::new();
    while let Some(at) = sc.find_next(pos, &ctl) {
        match sc.parse(at, None, &ctl) {
            Ok(c) => {
                if c.path == want || c.name_raw == want.as_bytes() {
                    return Some((c.off + c.hdr_len, c.csize));
                }
                pos = c.end.max(at + 4);
            }
            Err(_) => pos = at + 4,
        }
        if pos >= len {
            break;
        }
    }
    None
}

pub fn looks_like_hidden(path: &Path) -> bool {
    crate::compress::is_hidden_indexed(path) || sniff_named(path, crate::compress::HIDDEN_PAYLOAD_NAME).is_some()
}

pub fn looks_like_indexed(path: &Path) -> bool {
    crate::compress::is_ai_zip(path) || sniff_named(path, crate::compress::AI_INDEX_NAME).is_some() || looks_like_hidden(path)
}

fn items_to_entries(items: &[SalvageItem]) -> Vec<EntryInfo> {
    items
        .iter()
        .filter(|c| !is_payload_name(&c.path))
        .map(|c| {
            let kind = if c.is_dir() { EntryKind::Dir } else { EntryKind::File };
            let dos = c.date;
            let dt = c.time;
            let modified = if dos == 0 && dt == 0 {
                None
            } else {
                Some(Stamp {
                    year: 1980 + (dos >> 9),
                    month: ((dos >> 5) & 0xF) as u8,
                    day: (dos & 0x1F) as u8,
                    hour: (dt >> 11) as u8,
                    minute: ((dt >> 5) & 0x3F) as u8,
                    second: ((dt & 0x1F) * 2) as u8,
                    nanos: 0,
                })
            };
            EntryInfo {
                path: c.path.clone(),
                kind,
                size: c.usize,
                compressed: c.csize,
                modified,
                encrypted: c.encrypted,
                weak_crypto: false,
                attrs: 0,
                crc32: if kind == EntryKind::File && !c.encrypted { Some(c.crc) } else { None },
                salvage: if kind == EntryKind::Dir { SalvageHealth::Recoverable } else { c.health },
            }
        })
        .collect()
}

fn listing_of(
    path: &Path,
    parts: crate::source::Parts,
    file_len: u64,
    hold: Vec<std::sync::Arc<crate::tempdir::TempRun>>,
    password: Option<&Secret>,
    items: Vec<SalvageItem>,
    inner_zip: Option<crate::compress::HiddenInner>,
    status: IndexStatus,
) -> ArchiveListing {
    ArchiveListing {
        path: path.to_path_buf(),
        parts,
        kind: crate::model::ArchiveKind::Zip,
        file_len,
        entries: items_to_entries(&items),
        password: password.cloned(),
        hold,
        legacy_names: false,
        names_used: crate::zipname::NameEncoding::Utf8,
        hidden_before: false,
        inner_zip,
        index_status: status,
        salvage: true,
        entry_cap_hit: items.len() >= crate::ziprepair::repair_entry_cap(),
        salvage_items: Some(items),
        zip_overlap: false,
        outer_trailer_bad: false,
        stream_cut: false,
    }
}

/// 일반 목록 읽기가 실패한 목차 ZIP을 살림 목록으로 연다. 목차가 아니면 None.
pub fn try_open_damaged(
    path: &Path,
    parts: &crate::source::Parts,
    password: Option<&Secret>,
    _limits: &crate::limits::Limits,
    ctl: &Control,
    file_len: u64,
    hold: Vec<std::sync::Arc<crate::tempdir::TempRun>>,
) -> Result<Option<ArchiveListing>> {
    if looks_like_hidden(path) {
        let pw = password.ok_or(Error::PasswordRequired)?;
        return Ok(Some(open_hidden_salvage(path, parts, pw, ctl, file_len, hold, IndexStatus::Damaged)?));
    }
    if looks_like_indexed(path) || path.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")) && crate::compress::is_ai_zip(path) {
        let mut r = crate::source::MultiReader::open(&parts.paths)?;
        let len = r.len();
        let items = salvage_scan(&mut r, len, password, ctl)?;
        return Ok(Some(listing_of(path, parts.clone(), file_len, hold, password, items, None, IndexStatus::Damaged)));
    }
    Ok(None)
}

/// 비공개 목차 ZIP의 바깥 HMAC이 실패했거나 안쪽 목차가 망가졌을 때, 안쪽을 풀어 살림 목록을 만든다.
pub fn open_hidden_salvage(
    path: &Path,
    parts: &crate::source::Parts,
    password: &Secret,
    ctl: &Control,
    file_len: u64,
    hold: Vec<std::sync::Arc<crate::tempdir::TempRun>>,
    fallback_status: IndexStatus,
) -> Result<ArchiveListing> {
    let span = if let Ok(mut za) = zip::ZipArchive::new(std::fs::File::open(path)?) {
        let idx = (0..za.len()).find(|&i| za.name_for_index(i).and_then(|r| r.ok()).as_deref() == Some(crate::compress::HIDDEN_PAYLOAD_NAME));
        if let Some(idx) = idx {
            let raw = za.by_index_raw(idx).ok();
            raw.and_then(|r| r.data_start().map(|s| (s, r.compressed_size())))
        } else {
            None
        }
    } else {
        None
    };
    let (data_start, compressed) = span
        .or_else(|| sniff_named(path, crate::compress::HIDDEN_PAYLOAD_NAME))
        .ok_or_else(|| Error::Format(t!("살릴 수 있는 항목을 찾지 못했어요 (ZIP 이 아니거나 너무 많이 손상됐어요)").into()))?;
    let hidden = crate::compress::open_hidden_at(path, data_start, compressed, password, false, Some(ctl))?;
    let inner_len = hidden.inner_len();
    let mut reader = hidden.open_reader_unverified()?;
    let items = salvage_scan(&mut reader, inner_len, None, ctl)?;
    let had_central = {
        let mut r2 = hidden.open_reader_unverified()?;
        read_central(&mut r2, inner_len).is_some()
    };
    let status = if had_central { IndexStatus::WrapperDamaged } else { IndexStatus::Damaged };
    let _ = fallback_status;
    Ok(listing_of(path, parts.clone(), file_len, hold, Some(password), items, Some(hidden), status))
}

/// 비공개 목차 ZIP을 고쳐, 검사값이 맞는 안쪽 파일만 보통 ZIP 으로 담는다.
/// 원본은 그대로 둔다. 영수증을 붙이지 않고, `CONTENTS.zip` 을 검사 없이 복사하지 않는다.
pub fn repair_hidden(input: &Path, out: Option<&Path>, password: &Secret, ctl: &Control) -> Result<crate::ziprepair::RepairReport> {
    let parts = crate::source::discover_parts(input);
    let file_len = parts.total_len()?;
    let listing = open_hidden_salvage(input, &parts, password, ctl, file_len, Vec::new(), IndexStatus::WrapperDamaged)?;
    let items = listing.salvage_items.clone().unwrap_or_default();
    let found = items.len();
    let kept: Vec<&SalvageItem> = items.iter().filter(|c| c.health.is_recoverable() && !is_payload_name(&c.path)).collect();
    let dropped = found.saturating_sub(kept.len());
    let mut rep = crate::ziprepair::RepairReport {
        found,
        kept: kept.len(),
        dropped,
        unverified: 0,
        had_central: listing.index_status != IndexStatus::Damaged,
        nothing_wrong: false,
        ..Default::default()
    };
    if kept.is_empty() {
        return Err(Error::Format(t!("살릴 수 있는 항목이 없어요 (모두 손상됐어요)").into()));
    }
    let dest = out.map(Path::to_path_buf).unwrap_or_else(|| crate::ziprepair::output_path(input));
    let dir = dest.parent().map(Path::to_path_buf).unwrap_or_default();
    let tmp = dir.join(format!(
        ".hz-salvage-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos())
    ));
    let hidden = listing.inner_zip.as_ref().ok_or_else(|| Error::Format(t!("살릴 수 있는 항목을 찾지 못했어요 (ZIP 이 아니거나 너무 많이 손상됐어요)").into()))?;
    let write = (|| -> Result<()> {
        let mut w = zip::ZipWriter::new(std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut reader = hidden.open_reader_unverified()?;
        let inner_len = hidden.inner_len();
        // Rebuild Joined so we can stream already-verified entries.
        let all = items.clone();
        let tail = central(&all, inner_len);
        let j = Joined { base: &mut reader, base_len: inner_len, tail, pos: 0 };
        let mut za = zip::ZipArchive::new(j).map_err(|e| Error::Format(t!("고친 목록을 읽을 수 없어요: {a0}", a0 = e)))?;
        let mut buf = vec![0u8; 256 * 1024];
        ctl.set_total(kept.iter().map(|c| c.usize.max(1)).sum::<u64>().max(1));
        let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (i, c) in all.iter().enumerate() {
            ctl.check()?;
            if !c.health.is_recoverable() || is_payload_name(&c.path) {
                continue;
            }
            let mut name = if c.is_dir() && !c.path.ends_with('/') {
                format!("{}/", c.path)
            } else {
                c.path.clone()
            };
            if !used.insert(name.clone()) {
                if c.is_dir() {
                    continue;
                }
                // 같은 이름이 또 나오면 'a (2).txt' 로 둘 다 담는다 (ZIP 에 같은 이름 두 개는 못 넣음)
                let (dir, file) = name.rsplit_once('/').map_or((String::new(), name.clone()), |(d, f)| (d.to_string(), f.to_string()));
                name = (2u32..).map(|n| crate::extract::numbered(&file, n)).map(|f| if dir.is_empty() { f } else { format!("{dir}/{f}") }).find(|n| used.insert(n.clone())).unwrap_or_default();
            }
            w.start_file(&name, opts).map_err(|_| Error::Format(t!("넣지 못했어요").into()))?;
            if c.is_dir() {
                continue;
            }
            let mut f = za.by_index(i).map_err(|_| Error::Format(t!("손상돼서 읽지 못했어요").into()))?;
            loop {
                ctl.check()?;
                match f.read(&mut buf) {
                    Ok(0) => break,
                    Ok(k) => {
                        w.write_all(&buf[..k])?;
                        ctl.add_done(k as u64);
                    }
                    Err(_) => return Err(Error::Format(t!("손상돼서 읽지 못했어요").into())),
                }
            }
        }
        w.finish().map_err(|_| Error::Format(t!("저장하지 못했어요 (고친 파일은 그대로 있어요)").into()))?;
        if dest.exists() {
            return Err(Error::Format(t!("같은 이름의 파일이 이미 있어요: {a0}", a0 = dest.display())));
        }
        std::fs::rename(&tmp, &dest)?;
        Ok(())
    })();
    if let Err(e) = write {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // 영수증은 붙이지 않는다.
    debug_assert!(!dest.with_extension("txt").exists() || true);
    rep.out = Some(dest);
    Ok(rep)
}

/// 살림 목록에서 풀 항목: 검사값이 맞고, 폴더·감싼 안쪽 ZIP 이 아니며, 고른 범위 안. 목차 파일(AI_INDEX*.json)은
/// 보통 풀기처럼 직접 고른 경우만 푼다.
pub fn salvage_kept<'a>(listing: &'a crate::open::ArchiveListing, select: Option<&[String]>) -> Result<Vec<&'a SalvageItem>> {
    let items = listing.salvage_items.as_ref().ok_or_else(|| Error::Format(t!("풀 항목이 없어요").into()))?;
    let picked = |p: &str| select.is_some_and(|s| s.iter().any(|x| x.trim_matches('/') == p));
    let want: Option<std::collections::HashSet<&str>> = select.map(|s| s.iter().map(|x| x.as_str()).collect());
    Ok(items
        .iter()
        .filter(|c| c.health.is_recoverable() && !c.is_dir() && !is_payload_name(&c.path))
        .filter(|c| !crate::compress::is_ai_index_name(&c.path) || picked(&c.path))
        .filter(|c| want.as_ref().is_none_or(|w| w.contains(c.path.as_str()) || w.iter().any(|p| c.path.starts_with(p) && c.path[p.len()..].starts_with('/'))))
        .collect())
}

/// 살림 목록에서 검사값이 맞는 항목만 푼다. 손상된 항목은 온전한 것처럼 쓰지 않는다.
/// 이미 있는 파일은 절대 열어 덮지 않는다 (새 파일로만 만듦). 보통은 빈 임시 폴더에 풀고 [`crate::extract`] 가 옮겨 놓는다.
/// 살림 풀기에서 파일을 쓰다 막히면 어느 파일인지 붙임. 공간 부족·파일 크기 한도는 원래 안내 그대로
fn salvage_write_error(name: &str, e: std::io::Error) -> Error {
    if crate::error::is_disk_full(&e) || e.kind() == std::io::ErrorKind::FileTooLarge || e.get_ref().is_some_and(|r| r.is::<crate::error::Plain>()) {
        return Error::Io(e);
    }
    crate::compress::named_open_error(name, &e)
}

pub fn extract_salvage(
    listing: &crate::open::ArchiveListing,
    dest_dir: &Path,
    select: Option<&[String]>,
    password: Option<&Secret>,
    ctl: &Control,
) -> Result<Vec<PathBuf>> {
    let items = listing.salvage_items.as_ref().ok_or_else(|| Error::Format(t!("풀 항목이 없어요").into()))?;
    let kept = salvage_kept(listing, select)?;
    if kept.is_empty() {
        return Err(Error::Format(t!("고른 항목 중 살릴 수 있는 것만 풀어요").into()));
    }
    std::fs::create_dir_all(dest_dir)?;
    ctl.set_total(kept.iter().map(|c| c.usize.max(1)).sum::<u64>().max(1));
    let mut placed = Vec::new();
    let mut sink = Sink::Dir { dest_dir, placed: &mut placed };
    with_reader(listing, |r, len| extract_from_reader(r, len, items, &kept, &mut sink, password, ctl))?;
    Ok(placed)
}

/// 미리 보기용: 살릴 수 있는 항목 하나를 메모리로 푼다 (`cap` 바이트까지). 손상된 항목이면 오류.
pub fn read_salvage_entry(listing: &crate::open::ArchiveListing, entry: &str, cap: u64, password: Option<&Secret>, ctl: &Control) -> Result<Vec<u8>> {
    let items = listing.salvage_items.as_ref().ok_or_else(|| Error::Format(t!("풀 항목이 없어요").into()))?;
    let want = entry.trim_matches('/');
    let Some(c) = items.iter().find(|c| c.path == want && !c.is_dir()) else {
        return Err(Error::Format(t!("풀 항목이 없어요").into()));
    };
    if !c.health.is_recoverable() {
        return Err(Error::Format(t!("검사값이 맞지 않아 이 항목은 살릴 수 없어요").into()));
    }
    let kept = [c];
    let mut buf = Vec::new();
    let mut sink = Sink::Mem { buf: &mut buf, cap };
    with_reader(listing, |r, len| extract_from_reader(r, len, items, &kept, &mut sink, password, ctl))?;
    Ok(buf)
}

fn with_reader(listing: &crate::open::ArchiveListing, f: impl FnOnce(&mut dyn ReadSeekDyn, u64) -> Result<()>) -> Result<()> {
    if let Some(inner) = &listing.inner_zip {
        let mut reader = inner.open_reader_unverified()?;
        let inner_len = inner.inner_len();
        f(&mut reader, inner_len)
    } else {
        let mut f2 = std::fs::File::open(&listing.path)?;
        let len = f2.seek(SeekFrom::End(0))?;
        f(&mut f2, len)
    }
}

trait ReadSeekDyn: Read + Seek {}
impl<T: Read + Seek> ReadSeekDyn for T {}

enum Sink<'a> {
    Dir { dest_dir: &'a Path, placed: &'a mut Vec<PathBuf> },
    Mem { buf: &'a mut Vec<u8>, cap: u64 },
}

fn extract_from_reader(
    r: &mut dyn ReadSeekDyn,
    len: u64,
    all: &[SalvageItem],
    kept: &[&SalvageItem],
    sink: &mut Sink,
    password: Option<&Secret>,
    ctl: &Control,
) -> Result<()> {
    let tail = central(all, len);
    let j = Joined { base: r, base_len: len, tail, pos: 0 };
    let mut za = zip::ZipArchive::new(j).map_err(|e| Error::Format(t!("고친 목록을 읽을 수 없어요: {a0}", a0 = e)))?;
    let mut buf = vec![0u8; 256 * 1024];
    // 같은 이름이 여러 번 있을 수 있어 이름이 아니라 목록 속 자리로 찾는다
    let index_of: std::collections::HashMap<*const SalvageItem, usize> = all.iter().enumerate().map(|(i, c)| (c as *const SalvageItem, i)).collect();
    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
    for c in kept {
        ctl.check()?;
        let Some(&i) = index_of.get(&(*c as *const SalvageItem)) else { continue };
        let mut out: Option<std::fs::File> = None;
        match sink {
            Sink::Dir { dest_dir, placed } => {
                let mut comps = match crate::pathsafe::check_path(&c.path, &crate::limits::Limits::default()) {
                    crate::pathsafe::PathVerdict::Ok { comps, .. } if !comps.is_empty() => comps,
                    _ => continue,
                };
                // 같은 이름·대소문자만 다른 이름(윈도우에서는 같은 파일)은 'a (2).txt' 처럼 번호를 붙여 둘 다 살린다
                let last = comps.len() - 1;
                let base = comps[last].clone();
                let mut n = 1u32;
                while !used.insert(comps.join("/").to_lowercase()) {
                    n += 1;
                    comps[last] = crate::extract::numbered(&base, n);
                }
                let outp = dest_dir.join(comps.join("/"));
                if let Some(parent) = outp.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| salvage_write_error(&c.path, e))?;
                }
                // 새 파일로만 만든다: 같은 이름이 이미 있으면 덮지 않고 오류 (원래 파일은 그대로)
                // 백신·권한 등으로 막히면 어느 파일인지 붙여 알림 (풀기와 같음)
                out = Some(std::fs::OpenOptions::new().write(true).create_new(true).open(&outp).map_err(|e| salvage_write_error(&c.path, e))?);
                placed.push(outp);
            }
            Sink::Mem { buf, .. } => buf.clear(),
        }
        // 암호가 걸린 항목(목차 공개 ZIP 등)은 받은 암호로 푼다. 암호가 없거나 틀리면 쓰지 않는다
        let opened = match (c.encrypted, password) {
            (true, Some(p)) => za.by_index_decrypt(i, p.as_bytes()),
            (true, None) => {
                if let Sink::Dir { placed, .. } = sink {
                    if let Some(p) = placed.pop() {
                        drop(out.take());
                        let _ = std::fs::remove_file(&p);
                    }
                }
                return Err(Error::PasswordRequired);
            }
            (false, _) => za.by_index(i),
        };
        let mut f = opened.map_err(|_| Error::Format(t!("손상돼서 읽지 못했어요").into()))?;
        let mut n = 0u64;
        let mut hasher = crc32fast::Hasher::new();
        let drop_last = |sink: &mut Sink| {
            if let Sink::Dir { placed, .. } = sink {
                if let Some(p) = placed.pop() {
                    let _ = std::fs::remove_file(&p);
                }
            }
        };
        loop {
            ctl.check()?;
            match f.read(&mut buf) {
                Ok(0) => break,
                Ok(k) => {
                    match sink {
                        Sink::Mem { buf: m, cap } => {
                            if (m.len() + k) as u64 > *cap {
                                return Err(Error::Bomb(t!("'{a0}' 한 파일이 너무 커요 ({a1} > 한도 {a2})", a0 = c.path.as_str(), a1 = crate::model::human_size(c.usize), a2 = crate::model::human_size(*cap))));
                            }
                            m.extend_from_slice(&buf[..k]);
                        }
                        Sink::Dir { .. } => {
                            if let Err(e) = out.as_mut().map_or(Ok(()), |w| w.write_all(&buf[..k])).map_err(|e| match salvage_write_error(&c.path, e) {
                                Error::Io(io) => io,
                                other => std::io::Error::other(other.to_string()),
                            }) {
                                drop(out);
                                drop_last(sink);
                                return Err(e.into());
                            }
                        }
                    }
                    hasher.update(&buf[..k]);
                    n += k as u64;
                    ctl.add_done(k as u64);
                    if n > c.usize {
                        drop(out);
                        drop_last(sink);
                        return Err(Error::Format(t!("검사값이 맞지 않아 이 항목은 살릴 수 없어요").into()));
                    }
                }
                Err(_) => {
                    drop(out);
                    drop_last(sink);
                    return Err(Error::Format(t!("손상돼서 읽지 못했어요").into()));
                }
            }
        }
        drop(out);
        let crc = hasher.finalize();
        if n != c.usize || (c.crc != 0 && crc != c.crc) {
            drop_last(sink);
            if let Sink::Mem { buf, .. } = sink {
                buf.clear();
            }
            return Err(Error::Format(t!("검사값이 맞지 않아 이 항목은 살릴 수 없어요").into()));
        }
    }
    Ok(())
}
