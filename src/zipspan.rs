//! 분할 ZIP(.z01 .z02 … .zip) 읽기: 조각을 이어 붙이고, 중앙 디렉터리의 "(디스크 번호, 오프셋)"을
//! 이어 붙인 파일 안의 절대 오프셋으로 메모리에서 바꿔 준다(원본 파일은 건드리지 않음). ZIP64(4GB 초과·6만5천 항목 초과) 분할도 같은 방식으로 지원.

use crate::t;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;

use crate::error::{Error, Result};
use crate::source::MultiReader;

pub struct SpanZip {
    base: MultiReader,
    base_len: u64,   // 데이터 영역(중앙 디렉터리 시작 전까지) 길이
    tail: Vec<u8>,   // 고쳐 쓴 중앙 디렉터리 + EOCD
    pos: u64,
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

/// 단일 .zip 의 끝 정보가 말하는 '이 조각 번호' (0 = 나눠지지 않음). 끝 정보를 못 찾으면 None.
pub fn eocd_disk(path: &std::path::Path) -> Option<u64> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let tail = len.min(70_000);
    f.seek(SeekFrom::Start(len - tail)).ok()?;
    let mut buf = vec![0u8; tail as usize];
    f.read_exact(&mut buf).ok()?;
    let i = (0..buf.len().saturating_sub(21)).rev().find(|&i| &buf[i..i + 4] == b"PK\x05\x06")?;
    let d = u16le(&buf, i + 4) as u64;
    if d == 0xFFFF && i >= 20 && &buf[i - 20..i - 16] == b"PK\x06\x07" {
        // ZIP64 로케이터: 전체 디스크 수 - 1
        return Some((u32le(&buf, i - 4) as u64).saturating_sub(1));
    }
    Some(d)
}

/// 나눈 ZIP 의 마지막 조각(.zip)과 그 번호로, 빠진 첫 조각(name.z01 …)을 찾아 쉬운 말 오류로.
pub fn missing_piece_error(zip: &std::path::Path, this_disk: u64) -> Option<Error> {
    if this_disk == 0 || this_disk > 10_000 {
        return None;
    }
    let dir = zip.parent()?;
    let stem = zip.file_stem()?.to_string_lossy().into_owned();
    let width = if this_disk >= 100 { 3 } else { 2 };
    (1..=this_disk).map(|n| format!("{stem}.z{n:0width$}")).find(|n| !dir.join(n).is_file() && !dir.join(n.to_uppercase()).is_file()).map(|name| {
        Error::Format(t!("나눠 압축한 파일의 조각 '{a0}'이(가) 없어요. 모든 조각(.z01, .z02 … .zip)을 같은 폴더에 두고 마지막 .zip 파일을 열어 주세요", a0 = name))
    })
}

impl SpanZip {
    pub fn open(paths: &[PathBuf]) -> Result<SpanZip> {
        let mut all = MultiReader::open(paths)?;
        let starts: Vec<u64> = all.starts().to_vec();
        let total = all.len();
        // 마지막 조각 끝에서 EOCD 찾기
        let Some(&last_start) = starts.last() else { return Err(Error::Format(t!("압축 파일이 아니거나 지원하지 않는 형식이에요").into())) };
        let tail_len = (total - last_start).min(70_000);
        all.seek(SeekFrom::Start(total - tail_len))?;
        let mut buf = vec![0u8; tail_len as usize];
        all.read_exact(&mut buf)?;
        let eocd = (0..buf.len().saturating_sub(21))
            .rev()
            .find(|&i| &buf[i..i + 4] == b"PK\x05\x06")
            .ok_or_else(|| Error::Format(t!("나눠 압축한 ZIP 의 마지막 조각이 잘렸거나 손상됐어요").into()))?;
        let e = &buf[eocd..];
        let mut this_disk = u16le(e, 4) as u64;
        let mut cd_disk = u16le(e, 6) as u64;
        let mut entries = u16le(e, 10) as u64;
        let mut cd_size = u32le(e, 12) as u64;
        let mut cd_off = u32le(e, 16) as u64;
        if entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF || this_disk == 0xFFFF || cd_disk == 0xFFFF {
            // ZIP64: EOCD 바로 앞의 로케이터(PK\x06\x07) → ZIP64 EOCD 레코드(PK\x06\x06)
            if eocd < 20 || &buf[eocd - 20..eocd - 16] != b"PK\x06\x07" {
                return Err(Error::Format(t!("나눠 압축한 큰 ZIP 의 마지막 조각이 잘렸거나 손상됐어요").into()));
            }
            let loc = &buf[eocd - 20..eocd];
            let z64_disk = u32le(loc, 4) as usize;
            let z64_off = u64le(loc, 8);
            if z64_disk >= starts.len() {
                return Err(Error::Format(t!("나눠 압축한 큰 ZIP 의 목록 위치가 잘못됐어요 (손상된 파일)").into()));
            }
            all.seek(SeekFrom::Start(starts[z64_disk] + z64_off))?;
            let mut rec = [0u8; 56];
            all.read_exact(&mut rec)?;
            if &rec[..4] != b"PK\x06\x06" {
                return Err(Error::Format(t!("나눠 압축한 큰 ZIP 의 목록이 손상됐어요").into()));
            }
            this_disk = u32le(&rec, 16) as u64;
            cd_disk = u32le(&rec, 20) as u64;
            entries = u64le(&rec, 32);
            cd_size = u64le(&rec, 40);
            cd_off = u64le(&rec, 48);
        }
        if this_disk as usize + 1 != paths.len() || cd_disk as usize >= paths.len() {
            if let Some(last) = paths.last() {
                if let Some(e) = missing_piece_error(last, this_disk) {
                    return Err(e);
                }
            }
            return Err(Error::Format(t!("분할 압축 파일의 조각 수가 맞지 않아요. 모든 조각을 같은 폴더에 두고 다시 열어 주세요").into()));
        }
        let cd_abs = starts[cd_disk as usize].saturating_add(cd_off);
        if cd_abs.checked_add(cd_size).is_none_or(|x| x > total) || cd_size > (1 << 31) {
            return Err(Error::Format(t!("나눠 압축한 ZIP 의 목록 위치가 잘못됐어요 (손상됐거나 다른 조각이 섞였어요)").into()));
        }
        all.seek(SeekFrom::Start(cd_abs))?;
        let mut cd = vec![0u8; cd_size as usize];
        all.read_exact(&mut cd)?;
        // 중앙 디렉터리 항목을 다시 쓰기: (디스크, 오프셋) → 이어 붙인 파일의 절대 오프셋 (필요하면 ZIP64 확장 필드로)
        let mut out: Vec<u8> = Vec::with_capacity(cd.len() + 64);
        let mut o = 0usize;
        for _ in 0..entries {
            if o + 46 > cd.len() || &cd[o..o + 4] != b"PK\x01\x02" {
                return Err(Error::Format(t!("나눠 압축한 ZIP 의 목록이 손상됐어요").into()));
            }
            let n = u16le(&cd, o + 28) as usize;
            let m = u16le(&cd, o + 30) as usize;
            let k = u16le(&cd, o + 32) as usize;
            if o + 46 + n + m + k > cd.len() {
                return Err(Error::Format(t!("나눠 압축한 ZIP 의 목록이 손상됐어요").into()));
            }
            let mut usz = u32le(&cd, o + 24) as u64;
            let mut csz = u32le(&cd, o + 20) as u64;
            let mut off = u32le(&cd, o + 42) as u64;
            let mut disk = u16le(&cd, o + 34) as u64;
            let (need_usz, need_csz, need_off, need_disk) = (usz == 0xFFFF_FFFF, csz == 0xFFFF_FFFF, off == 0xFFFF_FFFF, disk == 0xFFFF);
            // 추가 필드에서 ZIP64(0x0001) 찾기 → 값 읽기, 나머지 필드는 그대로 보존
            let extra = &cd[o + 46 + n..o + 46 + n + m];
            let mut keep: Vec<u8> = Vec::new();
            let mut p = 0usize;
            while p + 4 <= extra.len() {
                let id = u16le(extra, p);
                let len = u16le(extra, p + 2) as usize;
                if p + 4 + len > extra.len() {
                    break;
                }
                let body = &extra[p + 4..p + 4 + len];
                if id == 0x0001 {
                    let mut q = 0usize;
                    let take8 = |q: &mut usize| -> Option<u64> {
                        (*q + 8 <= body.len()).then(|| {
                            let v = u64le(body, *q);
                            *q += 8;
                            v
                        })
                    };
                    if need_usz {
                        usz = take8(&mut q).ok_or_else(|| Error::Format(t!("나눠 압축한 ZIP 의 파일 정보가 잘렸어요 (손상된 파일)").into()))?;
                    }
                    if need_csz {
                        csz = take8(&mut q).ok_or_else(|| Error::Format(t!("나눠 압축한 ZIP 의 파일 정보가 잘렸어요 (손상된 파일)").into()))?;
                    }
                    if need_off {
                        off = take8(&mut q).ok_or_else(|| Error::Format(t!("나눠 압축한 ZIP 의 파일 정보가 잘렸어요 (손상된 파일)").into()))?;
                    }
                    if need_disk {
                        if q + 4 > body.len() {
                            return Err(Error::Format(t!("나눠 압축한 ZIP 의 파일 정보가 잘렸어요 (손상된 파일)").into()));
                        }
                        disk = u32le(body, q) as u64;
                    }
                } else {
                    keep.extend_from_slice(&extra[p..p + 4 + len]);
                }
                p += 4 + len;
            }
            if disk as usize >= starts.len() {
                return Err(Error::Format(t!("나눠 압축한 ZIP 의 조각 번호가 잘못됐어요 (손상된 파일)").into()));
            }
            let abs = starts[disk as usize]
                .checked_add(off)
                .ok_or_else(|| Error::Format(t!("나눠 압축한 ZIP 안의 파일 위치가 잘못됐어요 (손상된 파일)").into()))?;
            // 새 ZIP64 확장: 필요한 것만 (크기 둘은 원래 포화였을 때만, 오프셋은 4GB 이상이거나 원래 포화였을 때)
            let put_off64 = need_off || abs >= 0xFFFF_FFFF;
            let mut z64: Vec<u8> = Vec::new();
            if need_usz {
                z64.extend_from_slice(&usz.to_le_bytes());
            }
            if need_csz {
                z64.extend_from_slice(&csz.to_le_bytes());
            }
            if put_off64 {
                z64.extend_from_slice(&abs.to_le_bytes());
            }
            let mut new_extra = keep;
            if !z64.is_empty() {
                new_extra.extend_from_slice(&1u16.to_le_bytes());
                new_extra.extend_from_slice(&(z64.len() as u16).to_le_bytes());
                new_extra.extend_from_slice(&z64);
            }
            if new_extra.len() > 0xFFFF {
                return Err(Error::Format(t!("나눠 압축한 ZIP 의 파일 정보가 너무 길어요 (손상된 파일)").into()));
            }
            let mut rec = cd[o..o + 46].to_vec();
            rec[34..36].copy_from_slice(&0u16.to_le_bytes());
            rec[42..46].copy_from_slice(&(if put_off64 { 0xFFFF_FFFFu32 } else { abs as u32 }).to_le_bytes());
            rec[30..32].copy_from_slice(&(new_extra.len() as u16).to_le_bytes());
            out.extend_from_slice(&rec);
            out.extend_from_slice(&cd[o + 46..o + 46 + n]);
            out.extend_from_slice(&new_extra);
            out.extend_from_slice(&cd[o + 46 + n + m..o + 46 + n + m + k]);
            o += 46 + n + m + k;
        }
        // 새 끝 정보 (디스크 0 하나짜리 ZIP 인 것처럼). 필요하면 ZIP64 EOCD + 로케이터도 붙인다.
        let comment_len = u16le(e, 20) as usize;
        let comment = &e[22..(22 + comment_len).min(e.len())];
        let new_cd_size = out.len() as u64;
        let need64 = entries >= 0xFFFF || cd_abs >= 0xFFFF_FFFF || new_cd_size >= 0xFFFF_FFFF;
        let mut tail = out;
        if need64 {
            let z64_off = cd_abs + new_cd_size;
            tail.extend_from_slice(b"PK\x06\x06");
            tail.extend_from_slice(&44u64.to_le_bytes());
            tail.extend_from_slice(&45u16.to_le_bytes());
            tail.extend_from_slice(&45u16.to_le_bytes());
            tail.extend_from_slice(&0u32.to_le_bytes());
            tail.extend_from_slice(&0u32.to_le_bytes());
            tail.extend_from_slice(&entries.to_le_bytes());
            tail.extend_from_slice(&entries.to_le_bytes());
            tail.extend_from_slice(&new_cd_size.to_le_bytes());
            tail.extend_from_slice(&cd_abs.to_le_bytes());
            tail.extend_from_slice(b"PK\x06\x07");
            tail.extend_from_slice(&0u32.to_le_bytes());
            tail.extend_from_slice(&z64_off.to_le_bytes());
            tail.extend_from_slice(&1u32.to_le_bytes());
        }
        let sat16 = |v: u64| if need64 && v >= 0xFFFF { 0xFFFFu16 } else { v as u16 };
        let sat32 = |v: u64| if need64 && v >= 0xFFFF_FFFF { 0xFFFF_FFFFu32 } else { v as u32 };
        tail.extend_from_slice(b"PK\x05\x06");
        tail.extend_from_slice(&0u16.to_le_bytes());
        tail.extend_from_slice(&0u16.to_le_bytes());
        tail.extend_from_slice(&sat16(entries).to_le_bytes());
        tail.extend_from_slice(&sat16(entries).to_le_bytes());
        tail.extend_from_slice(&sat32(new_cd_size).to_le_bytes());
        tail.extend_from_slice(&sat32(cd_abs).to_le_bytes());
        tail.extend_from_slice(&(comment.len() as u16).to_le_bytes());
        tail.extend_from_slice(comment);
        Ok(SpanZip { base: all, base_len: cd_abs, tail, pos: 0 })
    }
}

impl Read for SpanZip {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos < self.base_len {
            self.base.seek(SeekFrom::Start(self.pos))?;
            let max = ((self.base_len - self.pos) as usize).min(buf.len());
            let n = self.base.read(&mut buf[..max])?;
            self.pos += n as u64;
            Ok(n)
        } else {
            let t = (self.pos - self.base_len) as usize;
            if t >= self.tail.len() {
                return Ok(0);
            }
            let n = (self.tail.len() - t).min(buf.len());
            buf[..n].copy_from_slice(&self.tail[t..t + n]);
            self.pos += n as u64;
            Ok(n)
        }
    }
}

impl Seek for SpanZip {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let total = self.base_len + self.tail.len() as u64;
        let np = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(d) => total as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if np < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        self.pos = np as u64;
        Ok(self.pos)
    }
}

// ------------------------------------------------------------------ 만들기: 완성된 ZIP 을 .z01 .z02 … .zip 조각으로 나누기

/// 완성된 ZIP 하나를 `size` 바이트 이하 조각으로 나눈다(마지막 조각이 `.zip`). 로컬 헤더가 조각 경계에 걸치지 않게 경계를 조금 앞당긴다.
/// 중앙 디렉터리의 (디스크 번호, 오프셋)을 조각 기준으로 다시 써 넣는다. 4GB 이상/ZIP64 라서 이 방식을 못 쓰면 `Ok(None)`.
pub fn split_zip(src: &std::path::Path, dir: &std::path::Path, size: u64, ctl: &crate::model::Control) -> Result<Option<Vec<PathBuf>>> {
    use std::io::Write;
    let mut f = std::fs::File::open(src)?;
    let total = f.metadata()?.len();
    if total >= 0xFFFF_0000 || size < 4096 {
        return Ok(None);
    }
    let tail_len = total.min(70_000);
    f.seek(SeekFrom::Start(total - tail_len))?;
    let mut buf = vec![0u8; tail_len as usize];
    f.read_exact(&mut buf)?;
    let Some(eocd) = (0..buf.len().saturating_sub(21)).rev().find(|&i| &buf[i..i + 4] == b"PK\x05\x06") else { return Ok(None) };
    let e = &buf[eocd..];
    let entries = u16le(e, 10) as usize;
    let cd_size = u32le(e, 12) as u64;
    let cd_off = u32le(e, 16) as u64;
    if entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF || u16le(e, 4) != 0 || cd_off + cd_size > total {
        return Ok(None);
    }
    let comment_len = u16le(e, 20) as usize;
    let comment = e[22..(22 + comment_len).min(e.len())].to_vec();
    f.seek(SeekFrom::Start(cd_off))?;
    let mut cd = vec![0u8; cd_size as usize];
    f.read_exact(&mut cd)?;
    // 항목: (로컬 헤더 시작, 헤더 길이)
    let mut heads: Vec<(u64, u64)> = Vec::with_capacity(entries);
    let mut recs: Vec<usize> = Vec::with_capacity(entries);
    let mut o = 0usize;
    for _ in 0..entries {
        if o + 46 > cd.len() || &cd[o..o + 4] != b"PK\x01\x02" {
            return Ok(None);
        }
        let off = u32le(&cd, o + 42) as u64;
        if off == 0xFFFF_FFFF || off + 30 > cd_off {
            return Ok(None);
        }
        // 이름 길이는 CD 의 28번 바이트가 아니라 로컬 헤더에서 읽는다 (아래)
        f.seek(SeekFrom::Start(off))?;
        let mut lh = [0u8; 30];
        f.read_exact(&mut lh)?;
        if &lh[..4] != b"PK\x03\x04" {
            return Ok(None);
        }
        heads.push((off, 30 + u16le(&lh, 26) as u64 + u16le(&lh, 28) as u64));
        recs.push(o);
        o += 46 + u16le(&cd, o + 28) as usize + u16le(&cd, o + 30) as usize + u16le(&cd, o + 32) as usize;
    }
    let mut starts_sorted: Vec<(u64, u64)> = heads.clone();
    starts_sorted.sort_unstable();
    // 경계 정하기
    let tail_total = cd_size + 22 + comment.len() as u64;
    let mut cuts: Vec<u64> = vec![0];
    let mut cur = 0u64;
    loop {
        if cd_off - cur + tail_total <= size {
            break; // 남은 데이터 + 중앙 디렉터리가 한 조각에 들어감
        }
        let mut next = cur + size;
        if next >= cd_off {
            next = cd_off; // 데이터만 한 조각, 중앙 디렉터리는 마지막 조각에
            cuts.push(next);
            break;
        }
        // next 에 걸치는 로컬 헤더가 있으면 그 헤더 시작으로 앞당김
        let idx = starts_sorted.partition_point(|h| h.0 < next);
        if idx > 0 {
            let (hs, hl) = starts_sorted[idx - 1];
            if hs > cur && hs < next && hs + hl > next {
                next = hs;
            }
        }
        cuts.push(next);
        cur = next;
    }
    let last = cuts.len() - 1;
    if last > 9999 {
        return Ok(None);
    }
    std::fs::create_dir_all(dir)?;
    crate::compress::start_split_progress(ctl, total);
    let mut out_paths: Vec<PathBuf> = Vec::new();
    let mut copybuf = vec![0u8; 256 * 1024];
    for (i, &st) in cuts.iter().enumerate() {
        let end = if i == last { cd_off } else { cuts[i + 1] };
        let p = dir.join(format!("piece.{i:05}"));
        let mut w = std::io::BufWriter::new(std::fs::File::create(&p)?);
        f.seek(SeekFrom::Start(st))?;
        let mut left = end - st;
        while left > 0 {
            let want = (copybuf.len() as u64).min(left) as usize;
            f.read_exact(&mut copybuf[..want])?;
            w.write_all(&copybuf[..want])?;
            left -= want as u64;
            ctl.add_done(want as u64);
            ctl.check()?;
        }
        if i == last {
            // 고쳐 쓴 중앙 디렉터리 + EOCD
            let mut newcd = cd.clone();
            for (k, &ro) in recs.iter().enumerate() {
                let (hs, _) = heads[k];
                let disk = cuts.partition_point(|&c| c <= hs) - 1;
                newcd[ro + 34..ro + 36].copy_from_slice(&(disk as u16).to_le_bytes());
                newcd[ro + 42..ro + 46].copy_from_slice(&((hs - cuts[disk]) as u32).to_le_bytes());
            }
            w.write_all(&newcd)?;
            let mut eo = Vec::new();
            eo.extend_from_slice(b"PK\x05\x06");
            eo.extend_from_slice(&(last as u16).to_le_bytes());
            eo.extend_from_slice(&(last as u16).to_le_bytes());
            eo.extend_from_slice(&(entries as u16).to_le_bytes());
            eo.extend_from_slice(&(entries as u16).to_le_bytes());
            eo.extend_from_slice(&(cd_size as u32).to_le_bytes());
            eo.extend_from_slice(&((cd_off - st) as u32).to_le_bytes());
            eo.extend_from_slice(&(comment.len() as u16).to_le_bytes());
            eo.extend_from_slice(&comment);
            w.write_all(&eo)?;
            ctl.add_done(total - cd_off);
        }
        w.flush()?;
        out_paths.push(p);
    }
    Ok(Some(out_paths))
}
