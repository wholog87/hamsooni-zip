//! ISO 9660 이미지 읽기 (+ Joliet 긴 이름/한글 이름, Rock Ridge 이름·링크 표시). 분할(.iso.001)도 이어서 읽음.
//! UDF 전용 이미지는 아직 지원하지 않음. 목록은 디렉터리만 읽고, 파일 내용은 풀 때 해당 구간만 읽는다.

use crate::t;
use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom};

use crate::error::{Error, Result};
use crate::extract::{Plan, Sink};
use crate::limits::Limits;
use crate::model::{EntryInfo, EntryKind, SalvageHealth, Stamp};
use crate::open::{normalize_name, ArchiveListing};
use crate::secret::Secret;
use crate::source::{MultiReader, Parts};

const SECTOR: u64 = 2048;
const MAX_DIR_BYTES: u64 = 64 << 20;

struct Item {
    info: EntryInfo,
    extents: Vec<(u64, u64)>, // (파일 안 오프셋, 길이)
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn stamp7(b: &[u8]) -> Option<Stamp> {
    let (y, mo, d, h, mi, s) = (1900 + b[0] as u16, b[1], b[2], b[3], b[4], b[5]);
    if b[1] == 0 || b[1] > 12 || d == 0 || d > 31 || h > 23 || mi > 59 {
        return None;
    }
    Some(Stamp { year: y, month: mo, day: d, hour: h, minute: mi, second: s.min(59), nanos: 0 })
}

struct Rr {
    name: Option<String>,
    symlink: bool,
}

/// Rock Ridge (시스템 사용 영역) 에서 이름(NM)과 심볼릭 링크(SL / PX 모드)만 읽는다
fn parse_rr(su: &[u8]) -> Rr {
    let mut rr = Rr { name: None, symlink: false };
    let mut name = Vec::new();
    let mut o = 0usize;
    while o + 4 <= su.len() {
        let (sig, len) = (&su[o..o + 2], su[o + 2] as usize);
        if len < 4 || o + len > su.len() {
            break;
        }
        match sig {
            b"NM" if len > 5 => {
                let flags = su[o + 4];
                if flags & 0b110 == 0 {
                    name.extend_from_slice(&su[o + 5..o + len]);
                }
            }
            b"SL" => rr.symlink = true,
            b"PX" if len >= 12 => {
                let mode = u32le(su, o + 4);
                if mode & 0o170000 == 0o120000 {
                    rr.symlink = true;
                }
            }
            _ => {}
        }
        o += len;
    }
    if !name.is_empty() {
        rr.name = Some(String::from_utf8_lossy(&name).into_owned());
    }
    rr
}

fn decode_name(raw: &[u8], joliet: bool) -> String {
    if joliet {
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    }
}

fn strip_version(mut n: String) -> String {
    if let Some(i) = n.rfind(';') {
        if n[i + 1..].bytes().all(|b| b.is_ascii_digit()) {
            n.truncate(i);
        }
    }
    if n.ends_with('.') && n.len() > 1 {
        n.pop();
    }
    n
}

struct Scanner<'a> {
    rd: &'a mut MultiReader,
    joliet: bool,
    total: u64,
    out: Vec<Item>,
    seen_dirs: HashSet<u64>,
    max_entries: usize,
}

impl Scanner<'_> {
    fn read_at(&mut self, off: u64, len: u64) -> Result<Vec<u8>> {
        if off.checked_add(len).is_none_or(|e| e > self.total) {
            return Err(Error::Format(t!("ISO 안의 위치가 파일 크기를 벗어났어요 (손상)").into()));
        }
        self.rd.seek(SeekFrom::Start(off))?;
        let mut v = vec![0u8; len as usize];
        self.rd.read_exact(&mut v)?;
        Ok(v)
    }

    fn scan_dir(&mut self, lba: u64, len: u64, prefix: &str, depth: usize) -> Result<()> {
        if depth > 64 {
            return Err(Error::Unsafe(t!("ISO 폴더가 너무 깊어요").into()));
        }
        if !self.seen_dirs.insert(lba) {
            return Err(Error::Unsafe(t!("ISO 폴더가 자기 자신을 다시 가리켜요 (순환)").into()));
        }
        if len > MAX_DIR_BYTES {
            return Err(Error::Bomb(t!("ISO 폴더 정보가 비정상적으로 커요").into()));
        }
        let data = self.read_at(lba * SECTOR, len)?;
        let mut o = 0usize;
        let mut multi: Option<(String, Vec<(u64, u64)>, Option<Stamp>, bool)> = None;
        while o < data.len() {
            let rl = data[o] as usize;
            if rl == 0 {
                // 섹터 끝 채움 → 다음 섹터
                o = (o / SECTOR as usize + 1) * SECTOR as usize;
                continue;
            }
            if rl < 34 || o + rl > data.len() {
                return Err(Error::Format(t!("ISO 폴더 기록이 손상됐어요").into()));
            }
            let rec = &data[o..o + rl];
            o += rl;
            let ext_lba = u32le(rec, 2) as u64;
            let size = u32le(rec, 10) as u64;
            let flags = rec[25];
            let idlen = rec[32] as usize;
            if 33 + idlen > rec.len() {
                return Err(Error::Format(t!("ISO 이름 길이가 이상해요").into()));
            }
            let id = &rec[33..33 + idlen];
            if idlen == 1 && (id[0] == 0 || id[0] == 1) {
                continue; // . ..
            }
            let su_start = 33 + idlen + if idlen.is_multiple_of(2) { 1 } else { 0 };
            let su = if su_start < rec.len() { &rec[su_start..] } else { &[][..] };
            let rr = if self.joliet { Rr { name: None, symlink: false } } else { parse_rr(su) };
            let name = match rr.name.clone() {
                Some(n) => n,
                None => strip_version(decode_name(id, self.joliet)),
            };
            let is_dir = flags & 0b10 != 0;
            let modified = stamp7(&rec[18..25]);
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            if self.out.len() >= self.max_entries {
                return Err(Error::Bomb(t!("파일이 너무 많아서 안전하게 열 수 없어요 (한도 {a0}개)", a0 = self.max_entries)));
            }
            if is_dir {
                self.out.push(Item {
                    info: EntryInfo { path: normalize_name(&path), kind: EntryKind::Dir, size: 0, compressed: 0, modified, encrypted: false, weak_crypto: false, attrs: 0, crc32: None, salvage: SalvageHealth::Unchecked },
                    extents: vec![],
                });
                self.scan_dir(ext_lba, size, &path, depth + 1)?;
                continue;
            }
            // 파일 (여러 조각으로 나뉜 파일: 마지막이 아닌 기록은 flags 비트 7)
            let more = flags & 0x80 != 0;
            let ext = (ext_lba * SECTOR, size);
            match (&mut multi, more) {
                (Some((n, v, _, _)), _) if *n == path => {
                    v.push(ext);
                    if !more {
                        if let Some((n, v, m, sl)) = multi.take() {
                            self.push_file(n, v, m, sl);
                        }
                    }
                }
                (_, true) => multi = Some((path, vec![ext], modified, rr.symlink)),
                _ => self.push_file(path, vec![ext], modified, rr.symlink),
            }
        }
        if let Some((n, v, m, sl)) = multi.take() {
            self.push_file(n, v, m, sl);
        }
        Ok(())
    }

    fn push_file(&mut self, path: String, extents: Vec<(u64, u64)>, modified: Option<Stamp>, symlink: bool) {
        let size: u64 = extents.iter().map(|e| e.1).sum();
        self.out.push(Item {
            info: EntryInfo {
                path: normalize_name(&path),
                kind: if symlink { EntryKind::Symlink } else { EntryKind::File },
                size,
                compressed: size,
                modified,
                encrypted: false,
                weak_crypto: false,
                attrs: 0,
                crc32: None,
                salvage: SalvageHealth::Unchecked,
            },
            extents,
        });
    }
}

fn scan(parts: &Parts) -> Result<Vec<Item>> {
    let mut rd = MultiReader::open(&parts.paths)?;
    let total = rd.len();
    let limits = Limits::default();
    // 볼륨 기술자 찾기: 섹터 16 부터
    let mut pvd: Option<Vec<u8>> = None;
    let mut joliet: Option<Vec<u8>> = None;
    for i in 16u64..64 {
        if (i + 1) * SECTOR > total {
            break;
        }
        rd.seek(SeekFrom::Start(i * SECTOR))?;
        let mut d = vec![0u8; SECTOR as usize];
        rd.read_exact(&mut d)?;
        if &d[1..6] != b"CD001" {
            break;
        }
        match d[0] {
            1 if pvd.is_none() => pvd = Some(d),
            2 => {
                let esc = &d[88..91];
                if esc == b"%/@" || esc == b"%/C" || esc == b"%/E" {
                    joliet = Some(d);
                }
            }
            255 => break,
            _ => {}
        }
    }
    let (desc, is_joliet) = match (joliet, pvd) {
        (Some(j), _) => (j, true),
        (None, Some(p)) => (p, false),
        _ => return Err(Error::Format(t!("ISO 디스크 정보를 찾지 못했어요. 다른 형식이면 다시 열어 보세요").into())),
    };
    let root = &desc[156..190];
    let (root_lba, root_len) = (u32le(root, 2) as u64, u32le(root, 10) as u64);
    let mut sc = Scanner { rd: &mut rd, joliet: is_joliet, total, out: Vec::new(), seen_dirs: HashSet::new(), max_entries: limits.max_entries };
    sc.scan_dir(root_lba, root_len, "", 0)?;
    Ok(sc.out)
}

pub fn list(parts: &Parts) -> Result<Vec<EntryInfo>> {
    Ok(scan(parts)?.into_iter().map(|i| i.info).collect())
}

/// 여러 조각(extent)을 이어서 읽는 Read
struct ExtentReader<'a> {
    rd: &'a mut MultiReader,
    extents: &'a [(u64, u64)],
    idx: usize,
    left: u64,
    started: bool,
}

impl Read for ExtentReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if !self.started || self.left == 0 {
                if self.started {
                    self.idx += 1;
                }
                let Some(&(off, len)) = self.extents.get(self.idx) else { return Ok(0) };
                self.started = true;
                self.left = len;
                self.rd.seek(SeekFrom::Start(off))?;
                if len == 0 {
                    continue;
                }
            }
            let max = (self.left as usize).min(buf.len());
            let n = self.rd.read(&mut buf[..max])?;
            if n == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            self.left -= n as u64;
            return Ok(n);
        }
    }
}

pub(crate) fn extract(listing: &ArchiveListing, plan: &Plan, sink: &mut Sink<'_>, _pw: Option<&Secret>) -> Result<()> {
    let items = scan(&listing.parts)?;
    let mut rd = MultiReader::open(&listing.parts.paths)?;
    for it in &plan.items {
        sink.ctl.check()?;
        let Some(src) = items.get(it.index) else { return Err(Error::Format(t!("ISO 목록이 바뀌었어요").into())) };
        match it.kind {
            EntryKind::Dir => sink.make_dir(it)?,
            EntryKind::File => {
                let mut er = ExtentReader { rd: &mut rd, extents: &src.extents, idx: 0, left: 0, started: false };
                sink.write_file(it, &mut er)?;
            }
            _ => {}
        }
    }
    Ok(())
}
