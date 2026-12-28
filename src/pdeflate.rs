//! 큰 파일 하나를 여러 스레드로 Deflate 압축 (pigz 방식).
//!

//! - 파일을 1MB 조각으로 나눈다. 조각마다 따로 압축하되, 바로 앞 조각의 끝 32KB 를 '사전'으로 주어
//!   조각 경계에서도 앞 내용을 가리킬 수 있게 한다 (압축률 손해가 아주 작음).
//! - 조각 끝은 sync flush(바이트 경계에 맞춘 빈 저장 블록)로 닫아서 그대로 이어 붙이면 하나의 올바른 Deflate 흐름이 된다.
//!   맨 끝에 '마지막' 표시가 된 빈 블록(0x03 0x00)을 붙인다.
//! - CRC32 는 조각마다 구해 순서대로 합친다 (crc32 combine).
//! - 조각 하나의 결과는 그 조각과 앞 조각 끝 32KB 에만 달려 있으므로, **스레드 수와 상관없이 결과 바이트가 같다.**
//! - 메모리: 한 번에 (스레드 × 2) 조각만 들고 있다 → 스레드 8 개면 대략 32MB 이하.
//! - 풀 때는 보통 Deflate 와 똑같이 풀린다 (윈도우 탐색기·7-Zip·unzip 모두).

use std::io::{Read, Write};

use flate2::{Compress, Compression, FlushCompress, Status};

use crate::error::{Error, Result};
use crate::model::Control;

/// 조각 크기
pub const BLOCK: usize = 1 << 20;
/// 앞 조각에서 빌려 오는 사전 크기 (Deflate 창 크기)
pub const DICT: usize = 32 << 10;
/// 이보다 작은 파일은 한 스레드로 (조각이 몇 개 안 되면 이득이 없음)
pub const MIN_SIZE: u64 = 4 << 20;

/// 결과: (CRC32, 읽은 바이트, 쓴 바이트)
pub struct Out {
    pub crc: u32,
    pub read: u64,
    pub written: u64,
}

fn compress_block(data: &[u8], dict: &[u8], level: u32) -> std::result::Result<(Vec<u8>, crc32fast::Hasher), String> {
    let mut c = Compress::new(Compression::new(level), false);
    if !dict.is_empty() {
        c.set_dictionary(dict).map_err(|e| e.to_string())?;
    }
    let mut out = Vec::with_capacity(data.len() / 2 + 1024);
    let mut pos = 0usize;
    loop {
        if out.capacity() - out.len() < 64 << 10 {
            out.reserve(256 << 10);
        }
        let before_in = c.total_in() as usize;
        let st = c.compress_vec(&data[pos..], &mut out, FlushCompress::Sync).map_err(|e| e.to_string())?;
        pos += c.total_in() as usize - before_in;
        // 다 넣었고 출력 칸이 남은 채로 끝났으면 flush 완료
        if pos >= data.len() && out.len() < out.capacity() {
            break;
        }
        if st == Status::StreamEnd {
            break;
        }
    }
    let mut h = crc32fast::Hasher::new();
    h.update(data);
    Ok((out, h))
}

/// `r` 에서 끝까지 읽어 Deflate(헤더 없는 raw) 흐름을 `w` 에 쓴다.
/// `limit`: 이 바이트를 넘게 읽히면 「계속 커져요」 오류 (읽는 중 파일이 커질 때).
pub fn deflate<R: Read, W: Write>(r: &mut R, w: &mut W, level: u32, threads: usize, limit: u64, label: &str, ctl: &Control) -> Result<Out> {
    let threads = threads.max(1);
    let group = threads * 2;
    let prio = crate::platform::current_thread_priority();
    let mut crc = crc32fast::Hasher::new();
    let mut read = 0u64;
    let mut written = 0u64;
    let mut tail: Vec<u8> = Vec::new(); // 앞 무리 마지막 조각의 끝 32KB
    let mut eof = false;
    while !eof {
        ctl.check()?;
        // 1) 조각 무리 읽기
        let mut blocks: Vec<Vec<u8>> = Vec::with_capacity(group);
        while blocks.len() < group {
            let mut b = vec![0u8; BLOCK];
            let mut n = 0;
            while n < BLOCK {
                let k = r.read(&mut b[n..])?;
                if k == 0 {
                    break;
                }
                n += k;
            }
            b.truncate(n);
            read += n as u64;
            if read > limit {
                return Err(Error::Format(crate::t!("'{a0}' 읽는 중 파일이 계속 커져요", a0 = label)));
            }
            if n < BLOCK {
                eof = true;
            }
            if n > 0 {
                blocks.push(b);
            }
            if eof {
                break;
            }
        }
        if blocks.is_empty() {
            break;
        }
        // 2) 조각마다 사전 = 바로 앞 조각의 끝 32KB
        let dicts: Vec<&[u8]> = (0..blocks.len())
            .map(|i| {
                if i == 0 {
                    &tail[..]
                } else {
                    let p = &blocks[i - 1];
                    &p[p.len().saturating_sub(DICT)..]
                }
            })
            .collect();
        // 3) 나눠 압축 (일꾼은 낮은 우선순위)
        let mut results: Vec<Option<std::result::Result<(Vec<u8>, crc32fast::Hasher), String>>> = (0..blocks.len()).map(|_| None).collect();
        if threads == 1 || blocks.len() == 1 {
            for (i, b) in blocks.iter().enumerate() {
                results[i] = Some(compress_block(b, dicts[i], level));
            }
        } else {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let slots: Vec<std::sync::Mutex<Option<_>>> = (0..blocks.len()).map(|_| std::sync::Mutex::new(None)).collect();
            let work = || {
                crate::platform::set_current_thread_priority(prio.min(crate::platform::WORKER_THREAD_PRIORITY));
                crate::platform::prep_worker_cpu();
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= blocks.len() || ctl.is_cancelled() {
                        return;
                    }
                    let r = compress_block(&blocks[i], dicts[i], level);
                    *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                }
            };
            // 6: 일꾼을 다 못 만들면 만든 만큼으로, 하나도 못 만들면 이 스레드에서
            std::thread::scope(|s| {
                if crate::workers::spawn_scoped(s, threads.min(blocks.len()), &work) == 0 {
                    work();
                }
            });
            for (i, s) in slots.into_iter().enumerate() {
                results[i] = s.into_inner().unwrap_or_else(|e| e.into_inner());
            }
        }
        ctl.check()?;
        // 4) 순서대로 쓰기 + CRC 합치기
        for (i, r) in results.into_iter().enumerate() {
            let (data, h) = r.ok_or_else(|| Error::Format("compress block missing".into()))?.map_err(Error::Format)?;
            w.write_all(&data)?;
            written += data.len() as u64;
            crc.combine(&h);
            ctl.add_done(blocks[i].len() as u64);
        }
        if let Some(last) = blocks.last() {
            tail = last[last.len().saturating_sub(DICT)..].to_vec();
        }
    }
    // 마지막 표시가 된 빈 고정 허프만 블록
    w.write_all(&[0x03, 0x00])?;
    written += 2;
    Ok(Out { crc: crc.finalize(), read, written })
}

/// 이 크기 이상은 한 스레드로 (항목 1개짜리 ZIP 을 '저장'으로 만든 뒤 고치는 방식이라 4GB 아래만; 압축이 안 될 때 조금 커지는 몫까지 여유)
pub const MAX_SIZE: u64 = 0xF000_0000;

fn rd(b: &[u8], o: usize, n: usize) -> u64 {
    (0..n).fold(0u64, |a, i| a | (b[o + i] as u64) << (8 * i))
}

/// 이미 만든 raw Deflate 를 항목 1개짜리 ZIP 에 넣는다 (저장으로 쓴 뒤 방식을 Deflate 로 고침).
/// `mini_zip` 과 같은 헤더 고침. `libdeflatezip` 과 `pdeflate` 가 함께 쓴다.
pub fn mini_zip_from_raw<F: Read + Write + std::io::Seek>(
    f: F,
    name: &str,
    opts: zip::write::FullFileOptions<'_, '_>,
    raw: &[u8],
    crc: u32,
    uncomp: u64,
) -> Result<F> {
    use std::io::SeekFrom;
    if uncomp > u32::MAX as u64 || raw.len() as u64 > u32::MAX as u64 {
        return Err(Error::Format("too big for parallel deflate".into()));
    }
    let mut zw = zip::ZipWriter::new(f);
    let o = opts.compression_method(zip::CompressionMethod::Stored).compression_level(None).large_file(false);
    zw.start_file(name, o)?;
    zw.write_all(raw)?;
    let mut f = zw.finish()?;
    let len = f.seek(SeekFrom::End(0))?;
    let bad = || Error::Format("mini zip layout".into());
    let mut h = [0u8; 30];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut h)?;
    if rd(&h, 0, 4) != 0x0403_4b50 || rd(&h, 6, 2) & 8 != 0 || rd(&h, 8, 2) != 0 || rd(&h, 18, 4) != raw.len() as u64 {
        return Err(bad());
    }
    let ver = (rd(&h, 4, 2) as u16).max(20);
    let patch = |f: &mut F, at: u64, ver_at: u64, meth_at: u64, crc_at: u64, us_at: u64| -> Result<()> {
        f.seek(SeekFrom::Start(at + ver_at))?;
        f.write_all(&ver.to_le_bytes())?;
        f.seek(SeekFrom::Start(at + meth_at))?;
        f.write_all(&8u16.to_le_bytes())?;
        f.seek(SeekFrom::Start(at + crc_at))?;
        f.write_all(&crc.to_le_bytes())?;
        f.seek(SeekFrom::Start(at + us_at))?;
        f.write_all(&(uncomp as u32).to_le_bytes())?;
        Ok(())
    };
    patch(&mut f, 0, 4, 8, 14, 22)?;
    if len < 22 {
        return Err(bad());
    }
    let mut e = [0u8; 22];
    f.seek(SeekFrom::Start(len - 22))?;
    f.read_exact(&mut e)?;
    if rd(&e, 0, 4) != 0x0605_4b50 || rd(&e, 10, 2) != 1 {
        return Err(bad());
    }
    let cd = rd(&e, 16, 4);
    let mut c = [0u8; 46];
    f.seek(SeekFrom::Start(cd))?;
    f.read_exact(&mut c)?;
    if rd(&c, 0, 4) != 0x0201_4b50 || rd(&c, 10, 2) != 0 || rd(&c, 20, 4) != raw.len() as u64 {
        return Err(bad());
    }
    patch(&mut f, cd, 6, 10, 16, 24)?;
    f.seek(SeekFrom::Start(0))?;
    Ok(f)
}

/// 항목 1개짜리 ZIP 하나를 만든다: 이름·시각·확장 칸은 `opts` 그대로, 내용은 여러 스레드 Deflate.
/// zip 라이브러리에 '이미 압축한 내용'을 넣는 공개 방법이 없어서, 압축된 바이트를 '저장' 항목으로 쓴 뒤
/// 두 헤더(로컬·중앙)의 방식(8=Deflate)·필요 버전·CRC·원래 크기만 고친다. 결과는 `zippar` 처럼 큰 ZIP 으로 그대로 옮긴다.
#[allow(clippy::too_many_arguments)]
pub fn mini_zip<F: Read + Write + std::io::Seek, R: Read>(
    f: F,
    name: &str,
    opts: zip::write::FullFileOptions<'_, '_>,
    src: &mut R,
    level: u32,
    threads: usize,
    limit: u64,
    label: &str,
    ctl: &Control,
) -> Result<F> {
    use std::io::SeekFrom;
    let mut zw = zip::ZipWriter::new(f);
    let o = opts.compression_method(zip::CompressionMethod::Stored).compression_level(None).large_file(false);
    zw.start_file(name, o)?;
    let out = deflate(src, &mut zw, level, threads, limit, label, ctl)?;
    let mut f = zw.finish()?;
    if out.read > u32::MAX as u64 || out.written > u32::MAX as u64 {
        return Err(Error::Format("too big for parallel deflate".into()));
    }
    let len = f.seek(SeekFrom::End(0))?;
    let bad = || Error::Format("mini zip layout".into());
    // 로컬 헤더
    let mut h = [0u8; 30];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut h)?;
    if rd(&h, 0, 4) != 0x0403_4b50 || rd(&h, 6, 2) & 8 != 0 || rd(&h, 8, 2) != 0 || rd(&h, 18, 4) != out.written {
        return Err(bad());
    }
    let ver = (rd(&h, 4, 2) as u16).max(20);
    let patch = |f: &mut F, at: u64, ver_at: u64, meth_at: u64, crc_at: u64, us_at: u64| -> Result<()> {
        f.seek(SeekFrom::Start(at + ver_at))?;
        f.write_all(&ver.to_le_bytes())?;
        f.seek(SeekFrom::Start(at + meth_at))?;
        f.write_all(&8u16.to_le_bytes())?;
        f.seek(SeekFrom::Start(at + crc_at))?;
        f.write_all(&out.crc.to_le_bytes())?;
        f.seek(SeekFrom::Start(at + us_at))?;
        f.write_all(&(out.read as u32).to_le_bytes())?;
        Ok(())
    };
    patch(&mut f, 0, 4, 8, 14, 22)?;
    // 끝 레코드 → 중앙 헤더
    if len < 22 {
        return Err(bad());
    }
    let mut e = [0u8; 22];
    f.seek(SeekFrom::Start(len - 22))?;
    f.read_exact(&mut e)?;
    if rd(&e, 0, 4) != 0x0605_4b50 || rd(&e, 10, 2) != 1 {
        return Err(bad());
    }
    let cd = rd(&e, 16, 4);
    let mut c = [0u8; 46];
    f.seek(SeekFrom::Start(cd))?;
    f.read_exact(&mut c)?;
    if rd(&c, 0, 4) != 0x0201_4b50 || rd(&c, 10, 2) != 0 || rd(&c, 20, 4) != out.written {
        return Err(bad());
    }
    patch(&mut f, cd, 6, 10, 16, 24)?;
    f.seek(SeekFrom::Start(0))?;
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn data(n: usize) -> Vec<u8> {
        // 반쯤 압축되는 자료: 단어 반복 + 잡음
        let mut v = Vec::with_capacity(n);
        let mut x: u32 = 12345;
        let words: [&[u8]; 5] = [b"hamsooni ", b"zip ", b"sunflower ", b"seed ", b"\n"];
        while v.len() < n {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            if x.is_multiple_of(7) {
                v.push((x >> 8) as u8);
            } else {
                v.extend_from_slice(words[(x % 5) as usize]);
            }
        }
        v.truncate(n);
        v
    }

    #[test]
    fn same_bytes_for_any_thread_count_and_inflates_back() {
        let src = data(5 * BLOCK + 12345);
        let ctl = Control::default();
        let mut outs = Vec::new();
        for t in [1, 2, 3, 8] {
            let mut w = Vec::new();
            let o = deflate(&mut Cursor::new(&src), &mut w, 6, t, u64::MAX, "x", &ctl).unwrap();
            assert_eq!(o.read, src.len() as u64);
            assert_eq!(o.crc, crc32fast::hash(&src));
            outs.push(w);
        }
        assert!(outs.iter().all(|w| *w == outs[0]));
        let mut back = Vec::new();
        flate2::read::DeflateDecoder::new(&outs[0][..]).read_to_end(&mut back).unwrap();
        assert_eq!(back, src);
        // 사전 덕분에 한 번에 압축한 것과 크기 차이가 작다
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), Compression::new(6));
        e.write_all(&src).unwrap();
        let one = e.finish().unwrap().len() as f64;
        assert!((outs[0].len() as f64) < one * 1.01, "{} vs {}", outs[0].len(), one);
    }

    #[test]
    fn exact_block_multiple_and_tiny() {
        let ctl = Control::default();
        for n in [0usize, 1, BLOCK, 2 * BLOCK] {
            let src = data(n);
            let mut w = Vec::new();
            deflate(&mut Cursor::new(&src), &mut w, 1, 4, u64::MAX, "x", &ctl).unwrap();
            let mut back = Vec::new();
            flate2::read::DeflateDecoder::new(&w[..]).read_to_end(&mut back).unwrap();
            assert_eq!(back, src, "n={n}");
        }
    }

    #[test]
    fn mini_zip_reads_back_as_deflate() {
        let src = data(3 * BLOCK + 7);
        let ctl = Control::default();
        let o = zip::write::FullFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let f = mini_zip(Cursor::new(Vec::new()), "폴더/큰 파일.txt", o, &mut Cursor::new(&src), 6, 4, u64::MAX, "x", &ctl).unwrap();
        let mut ar = zip::ZipArchive::new(f).unwrap();
        let mut e = ar.by_index(0).unwrap();
        assert_eq!(e.compression(), zip::CompressionMethod::Deflated);
        assert_eq!(e.size(), src.len() as u64);
        assert_eq!(e.crc32(), crc32fast::hash(&src));
        let mut back = Vec::new();
        e.read_to_end(&mut back).unwrap();
        assert_eq!(back, src);
    }

    #[test]
    fn growing_file_is_refused() {
        let src = data(2 * BLOCK);
        let ctl = Control::default();
        let r = deflate(&mut Cursor::new(&src), &mut Vec::new(), 6, 2, BLOCK as u64, "x", &ctl);
        assert!(r.is_err());
    }
}
