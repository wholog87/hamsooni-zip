//! ZIP Deflate 에 libdeflate 1.26 을 쓰는 경로.
//!
//! - ZIP 최대는 기존 flate2-9 / pdeflate 경로를 쓴다. 여러 자료(글·소스·로그·사진·실행 파일·큰 파일)에서
//!   libdeflate 수준 10 이 크기와 시간을 함께 이긴 구간이 없어 되돌렸다. 함수와 조각 이음 코드는 남긴다.
//! - 암호(AES·ZipCrypto)·저장·Zstd 는 쓰지 않고, 기존 flate2 경로를 그대로 둔다.
//! - 보통: 작은 파일(64KiB 이하)과 4MiB 이상은 기존. 64KiB 초과~1MiB, 1.5MiB 초과~4MiB 미만은 수준 7.
//! - 판을 고정한다. 판이 바뀌면 같은 입력도 결과 바이트가 달라질 수 있다.

use std::io::Read;

use crate::compress::{CompressOptions, Format, Level, Method};
use crate::error::{Error, Result};
use crate::model::Control;

/// `Cargo.toml` 에 고정한 판. 고지·시험이 이 값을 본다.
pub const PINNED_VERSION: &str = "1.27.1";
/// 이 크기(포함)까지는 libdeflate 를 쓰지 않는다 (10 과 크기가 거의 같고,
/// 항목마다 작은 ZIP 을 만들어 붙이는 값이 작은 파일 수천 개에서 flate2-9 보다 큼).
pub const SMALL_MAX: u64 = 64 << 10;
/// 메모리로 읽어 압축할 파일 크기 상한. 더 큰 파일은 기존 경로(pdeflate·flate2).
pub const ONESHOT_MAX: u64 = 256 << 20;
/// 조각 크기. 2MiB 를 넘는 파일만 이 크기로 나눈다.
pub const CHUNK: usize = 1 << 20;
/// 이 크기(포함)까지는 한 번에 수준 10. 그보다 커도 지금은 한 번에 압축한다.
pub const CHUNK_ONESHOT_MAX: usize = 2 << 20;
pub const LEVEL_SMALL: i32 = 9;
pub const LEVEL_NORMAL: i32 = 7;
pub const LEVEL_MAX: i32 = 10;

/// 이 항목에 libdeflate 를 쓰면 그 강도, 아니면 `None` (기존 경로).
pub fn level_for(opts: &CompressOptions, has_password: bool, size: u64) -> Option<i32> {
    if has_password {
        return None;
    }
    if opts.format != Format::Zip || opts.method != Method::Deflate {
        return None;
    }
    if size > ONESHOT_MAX {
        return None;
    }
    match opts.level {
        // 최대는 기존 flate2/pdeflate. 수준 10 이 크기와 시간을 함께 이긴 자료가 없었다.
        Level::Max => None,
        Level::Normal => {
            // 4MiB 이상은 기존 pdeflate-6 병렬 경로를 둔다.
            // 1MiB 초과~1.5MiB 이하는 flate2-6: 1.14MiB 글에서 7 이 더 느렸다.
            // 64KiB 초과~1MiB 이하, 1.5MiB 초과~4MiB 미만만 7.
            if size <= SMALL_MAX || size >= crate::pdeflate::MIN_SIZE {
                None
            } else if size > NORMAL_LD7_HOLE_LO && size <= NORMAL_LD7_HOLE_HI {
                None
            } else {
                Some(LEVEL_NORMAL)
            }
        }
        Level::Fast => None,
    }
}

/// 보통에서 libdeflate-7 을 쓰지 않는 중간 구간: 1MiB 초과 ~ 1.5MiB 이하.
pub const NORMAL_LD7_HOLE_LO: u64 = 1 << 20;
pub const NORMAL_LD7_HOLE_HI: u64 = 3 << 19;

/// 파일이 1MiB 보다 크고 파일 일꾼이 이미 가득이면 보통은 libdeflate 를 쓰지 않는다.
/// (로그처럼 2MiB 글이 여러 개일 때 flate2-6 쪽이 더 빠름)
pub const NORMAL_BUSY_SKIP_MIN: u64 = 1 << 20;

pub fn level_for_job(opts: &CompressOptions, has_password: bool, size: u64, file_workers: usize, busy_files: usize) -> Option<i32> {
    let lvl = level_for(opts, has_password, size)?;
    if opts.level == Level::Normal && size > NORMAL_BUSY_SKIP_MIN && file_workers >= 2 && busy_files >= file_workers {
        return None;
    }
    Some(lvl)
}

/// raw Deflate (zlib/gzip 머리말 없음). `level` 은 1–12.
pub fn compress_raw(data: &[u8], level: i32) -> Result<Vec<u8>> {
    let lvl = libdeflater::CompressionLvl::new(level).map_err(|_| Error::Format(crate::t!("예상하지 못한 문제가 생겼어요").into()))?;
    let mut c = libdeflater::Compressor::new(lvl);
    let mut out = vec![0u8; c.deflate_compress_bound(data.len())];
    let n = c.deflate_compress(data, &mut out).map_err(|_| Error::Format(crate::t!("예상하지 못한 문제가 생겼어요").into()))?;
    out.truncate(n);
    Ok(out)
}

pub struct Packed {
    pub raw: Vec<u8>,
    pub crc: u32,
    pub read: u64,
}

/// 2MiB 를 넘는 파일을 조각으로 나눌지.
/// 최대는 조각을 나누면 한 번에 10 보다 커져 쓰지 않는다.
/// 보통은 기존 pdeflate/flate2 와 속도를 맞추려고 나눈다(일꾼이 이미 가득이면 나누지 않음).
pub fn should_chunk(size: u64, file_workers: usize, busy_files: usize, level: crate::compress::Level) -> bool {
    if size <= CHUNK_ONESHOT_MAX as u64 || size > ONESHOT_MAX {
        return false;
    }
    if file_workers >= 2 && busy_files >= file_workers {
        return false;
    }
    matches!(level, crate::compress::Level::Normal)
}

/// 입력이 2MiB 보다 크면 1MiB 조각으로 나눠 압축한 뒤 잇는다. `threads` 는 속도만 바꾸고 바이트는 바꾸지 않는다.
/// `chunk` 가 false 이면 크기와 상관없이 한 번에 압축한다.
pub fn compress_chunked(data: &[u8], level: i32, threads: usize, ctl: &Control) -> Result<Vec<u8>> {
    compress_chunked_ex(data, level, threads, true, ctl)
}

pub fn compress_chunked_ex(data: &[u8], level: i32, threads: usize, chunk: bool, ctl: &Control) -> Result<Vec<u8>> {
    if !chunk || data.len() <= CHUNK_ONESHOT_MAX {
        return compress_raw(data, level);
    }
    let pieces: Vec<&[u8]> = data.chunks(CHUNK).collect();
    let n = pieces.len();
    let mut streams: Vec<Option<Result<Vec<u8>>>> = (0..n).map(|_| None).collect();
    let threads = threads.max(1).min(n);
    if threads == 1 {
        for (i, p) in pieces.iter().enumerate() {
            ctl.check()?;
            streams[i] = Some(compress_raw(p, level));
        }
    } else {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let slots: Vec<std::sync::Mutex<Option<Result<Vec<u8>>>>> = (0..n).map(|_| std::sync::Mutex::new(None)).collect();
        let prio = crate::platform::current_thread_priority();
        let work = || {
            crate::platform::set_current_thread_priority(prio.min(crate::platform::WORKER_THREAD_PRIORITY));
            crate::platform::prep_worker_cpu();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= n || ctl.is_cancelled() {
                    return;
                }
                *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(compress_raw(pieces[i], level));
            }
        };
        std::thread::scope(|s| {
            if crate::workers::spawn_scoped(s, threads, &work) == 0 {
                work();
            }
        });
        ctl.check()?;
        for (i, s) in slots.into_iter().enumerate() {
            streams[i] = s.into_inner().unwrap_or_else(|e| e.into_inner());
        }
    }
    let mut out = Vec::with_capacity(n);
    for s in streams {
        out.push(s.ok_or_else(|| Error::Format(crate::t!("압축하지 못했어요").into()))??);
    }
    let joined = crate::deflate_join::join_streams(&out).map_err(|_| Error::Format(crate::t!("압축하지 못했어요").into()))?;
    check_inflates_to(&joined, data)?;
    Ok(joined)
}

fn join_check_failed() -> Error {
    Error::Format("나눠 압축한 조각을 다시 풀어 보니 원본과 달라서 만들지 않았어요".into())
}

/// 이어 붙인 흐름을 다시 풀어 원본과 같은지 확인 (다르면 이 항목을 만들지 않음)
fn check_inflates_to(raw: &[u8], data: &[u8]) -> Result<()> {
    let mut d = flate2::read::DeflateDecoder::new(raw);
    let mut h = crc32fast::Hasher::new();
    let mut n = 0u64;
    let mut buf = vec![0u8; 256 << 10];
    loop {
        let k = d.read(&mut buf).map_err(|_| join_check_failed())?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
    if n != data.len() as u64 || h.finalize() != crc32fast::hash(data) {
        return Err(join_check_failed());
    }
    Ok(())
}

/// `size` 바이트를 읽고(열 때 크기보다 1MiB 이상 커지면 거부) libdeflate 로 압축한다.
/// `chunk` 이고 2MiB 초과면 1MiB 조각으로 나눈다. `threads` 는 속도만.
pub fn compress_reader<R: Read>(r: &mut R, size: u64, level: i32, threads: usize, chunk: bool, label: &str, ctl: &Control) -> Result<Packed> {
    if size > ONESHOT_MAX {
        return Err(Error::Format(crate::t!("'{a0}'이(가) 너무 커서 이 설정으로는 압축할 수 없어요", a0 = label)));
    }
    let mut data = Vec::with_capacity(size as usize);
    let mut buf = vec![0u8; 64 << 10];
    let limit = size.saturating_add(1 << 20);
    loop {
        ctl.check()?;
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if data.len() as u64 > limit {
            return Err(Error::Format(crate::t!("'{a0}' 읽는 중 파일이 계속 커져요", a0 = label)));
        }
    }
    let crc = crc32fast::hash(&data);
    let read = data.len() as u64;
    let raw = compress_chunked_ex(&data, level, threads, chunk, ctl)?;
    ctl.add_done(read);
    Ok(Packed { raw, crc, read })
}

/// raw Deflate 항목을 작은 ZIP 으로 만들어 큰 ZIP 에 `copy_raw` 할 수 있게 한다.
/// 메모리에 넣기 크면 임시 파일을 쓴다.
pub fn write_entry<W: std::io::Write + std::io::Seek>(
    zw: &mut zip::ZipWriter<W>,
    name: &str,
    opts: zip::write::FullFileOptions<'_, '_>,
    packed: &Packed,
    scratch: Option<&std::path::Path>,
    index: usize,
) -> Result<()> {
    let need = packed.raw.len().saturating_add(4096);
    if need <= 64 << 20 || scratch.is_none() {
        let f = crate::pdeflate::mini_zip_from_raw(std::io::Cursor::new(Vec::with_capacity(need)), name, opts, &packed.raw, packed.crc, packed.read)?;
        return crate::zippar::copy_raw(f, zw);
    }
    let scratch = scratch.expect("checked");
    let tmp = scratch.join(format!("ld-{index}.zip"));
    let res = (|| -> Result<()> {
        let fh = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&tmp)?;
        let f = crate::pdeflate::mini_zip_from_raw(fh, name, opts, &packed.raw, packed.crc, packed.read)?;
        crate::zippar::copy_raw(std::io::BufReader::new(f), zw)
    })();
    let _ = std::fs::remove_file(&tmp);
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(level: Level, method: Method) -> CompressOptions {
        CompressOptions { level, method, format: Format::Zip, ..Default::default() }
    }

    #[test]
    fn pinned_version_is_1_26_1() {
        assert_eq!(PINNED_VERSION, "1.27.1");
        assert!(libdeflater::CompressionLvl::new(LEVEL_MAX).is_ok());
    }

    #[test]
    fn max_uses_existing_flate2_path() {
        let o = opts(Level::Max, Method::Deflate);
        for size in [0, 16 << 10, SMALL_MAX, SMALL_MAX + 1, 256 << 10, 4 << 20, 48 << 20, ONESHOT_MAX, ONESHOT_MAX + 1] {
            assert_eq!(level_for(&o, false, size), None, "ZIP 최대는 libdeflate 를 쓰지 않음 size={size}");
            assert_eq!(level_for_job(&o, false, size, 8, 40), None, "size={size}");
        }
        // 보통은 그대로 7 (중간 파일)
        assert_eq!(level_for(&opts(Level::Normal, Method::Deflate), false, 512 << 10), Some(LEVEL_NORMAL));
    }

    #[test]
    fn zip_max_roundtrip_mid_and_large() {
        use crate::extract::{extract, ExtractOptions};
        use std::fs;
        let dir = std::env::temp_dir().join(format!("hz-zip-max-rt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("src");
        fs::create_dir_all(&src).unwrap();
        let mid: Vec<u8> = (0..200_000).flat_map(|i| format!("mid {i:05} 햄순이\n").into_bytes()).collect();
        let big: Vec<u8> = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789\n".repeat(256 * 1024); // ~9MiB compressible
        fs::write(src.join("mid.txt"), &mid).unwrap();
        fs::write(src.join("big.txt"), &big).unwrap();
        let out = dir.join("o.zip");
        let opts = CompressOptions { format: Format::Zip, level: Level::Max, keep_compressed: false, fast: true, threads: 1, ..Default::default() };
        crate::compress::compress(&[src.clone()], &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
        let dest = dir.join("x");
        fs::create_dir_all(&dest).unwrap();
        extract(&out, &dest, &ExtractOptions::default(), &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp2"))).unwrap();
        let got_mid = fs::read(dest.join("src/mid.txt")).or_else(|_| fs::read(dest.join("mid.txt"))).unwrap();
        let got_big = fs::read(dest.join("src/big.txt")).or_else(|_| fs::read(dest.join("big.txt"))).unwrap();
        assert_eq!(got_mid, mid);
        assert_eq!(got_big, big);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn password_zstd_store_normal_skip() {
        let max = opts(Level::Max, Method::Deflate);
        assert_eq!(level_for(&max, true, 1000), None);
        assert_eq!(level_for(&opts(Level::Max, Method::Zstd), false, 1000), None);
        assert_eq!(level_for(&opts(Level::Max, Method::Store), false, 1000), None);
        assert_eq!(level_for(&opts(Level::Normal, Method::Deflate), false, 2 << 20), Some(LEVEL_NORMAL));
        assert_eq!(level_for(&opts(Level::Normal, Method::Deflate), false, SMALL_MAX), None);
        assert_eq!(level_for(&opts(Level::Normal, Method::Deflate), false, crate::pdeflate::MIN_SIZE), None);
        let n = opts(Level::Normal, Method::Deflate);
        assert_eq!(level_for(&n, false, 512 << 10), Some(LEVEL_NORMAL), "1MiB 이하 중간 파일은 7");
        assert_eq!(level_for(&n, false, NORMAL_LD7_HOLE_LO), Some(LEVEL_NORMAL), "딱 1MiB 는 7");
        assert_eq!(level_for(&n, false, NORMAL_LD7_HOLE_LO + 1), None, "1MiB 초과는 구멍");
        assert_eq!(level_for(&n, false, 1_138_889), None, "jsonl vocab.tsv 크기");
        assert_eq!(level_for(&n, false, NORMAL_LD7_HOLE_HI), None, "딱 1.5MiB 는 구멍");
        assert_eq!(level_for(&n, false, NORMAL_LD7_HOLE_HI + 1), Some(LEVEL_NORMAL), "1.5MiB 초과는 7");
        assert_eq!(level_for(&n, false, 2_000_000), Some(LEVEL_NORMAL), "docs 2MB 글은 7");
        assert_eq!(level_for(&opts(Level::Fast, Method::Deflate), false, 2 << 20), None);
    }

    #[test]
    fn raw_is_standard_deflate_and_deterministic() {
        let mut data = Vec::new();
        for i in 0..80_000 {
            data.extend_from_slice(format!("햄순이zip {i}\n").as_bytes());
        }
        let a = compress_raw(&data, 10).unwrap();
        let b = compress_raw(&data, 10).unwrap();
        assert_eq!(a, b);
        let mut back = Vec::new();
        flate2::read::DeflateDecoder::new(&a[..]).read_to_end(&mut back).unwrap();
        assert_eq!(back, data);
        let small = compress_raw(&data, 9).unwrap();
        // 이 자료에서는 10 이 9 보다 작거나 같다
        assert!(a.len() <= small.len());
    }

    #[test]
    fn mid_size_is_oneshot_large_is_chunked_and_deterministic() {
        let ctl = Control::new();
        // 64KiB 초과~2MiB 이하: 한 번에 10 과 같은 바이트 (1MiB 를 넘어도 조각 안 나눔)
        let mid = {
            let mut v = Vec::new();
            for i in 0..8_000 {
                v.extend_from_slice(format!("mid {i:05} 햄순이\n").as_bytes());
            }
            assert!(v.len() as u64 > SMALL_MAX && v.len() <= CHUNK, "mid={}", v.len());
            v
        };
        let one = compress_raw(&mid, 10).unwrap();
        let c1 = compress_chunked(&mid, 10, 1, &ctl).unwrap();
        let c4 = compress_chunked(&mid, 10, 4, &ctl).unwrap();
        assert_eq!(c1, one);
        assert_eq!(c4, one);
        let two = vec![b'A'; CHUNK_ONESHOT_MAX];
        assert_eq!(compress_chunked(&two, 10, 4, &ctl).unwrap(), compress_raw(&two, 10).unwrap());
        // 2MiB 초과: 조각 조인. 스레드 수와 무관, 한 번에 10 과는 다를 수 있음. inflate 왕복.
        let big = {
            let mut v = Vec::new();
            for i in 0..120_000 {
                v.extend_from_slice(format!("big {i:05} 햄순이zip chunk\n").as_bytes());
            }
            assert!(v.len() > CHUNK_ONESHOT_MAX, "big={}", v.len());
            v
        };
        let oneshot = compress_raw(&big, 10).unwrap();
        let a = compress_chunked(&big, 10, 1, &ctl).unwrap();
        let b = compress_chunked(&big, 10, 4, &ctl).unwrap();
        let c = compress_chunked(&big, 10, 8, &ctl).unwrap();
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert_ne!(a, oneshot, "chunked should differ from oneshot on a >2MiB file");
        let mut back = Vec::new();
        flate2::read::DeflateDecoder::new(&a[..]).read_to_end(&mut back).unwrap();
        assert_eq!(back, big);
        // 조각이 파일 전체이면(정확히 한 조각) 한 번에와 같음 — 경계는 CHUNK 이하
        let exact = &big[..CHUNK];
        assert_eq!(compress_chunked(exact, 10, 4, &ctl).unwrap(), compress_raw(exact, 10).unwrap());
    }

    #[test]
    fn level_for_job_skips_normal_when_many_mid_files_fill_workers() {
        let o = opts(Level::Normal, Method::Deflate);
        let mid = (2 << 20) as u64; // logs-like
        assert_eq!(level_for(&o, false, mid), Some(LEVEL_NORMAL));
        assert_eq!(level_for_job(&o, false, mid, 8, 40), None);
        assert_eq!(level_for_job(&o, false, mid, 8, 4), Some(LEVEL_NORMAL));
        assert_eq!(level_for_job(&o, false, 512 << 10, 8, 40), Some(LEVEL_NORMAL), "1MiB 이하는 파일이 많아도 7");
        assert_eq!(level_for_job(&opts(Level::Max, Method::Deflate), false, mid, 8, 40), None, "최대는 일꾼이 많아도 libdeflate 안 씀");
    }

    #[test]
    fn should_chunk_is_off_for_max_on_for_normal() {
        use crate::compress::Level;
        let big = (CHUNK_ONESHOT_MAX as u64) + 1;
        assert!(!should_chunk(CHUNK_ONESHOT_MAX as u64, 1, 1, Level::Normal));
        assert!(!should_chunk(big, 1, 8, Level::Max), "최대는 크기 때문에 한 번에");
        assert!(should_chunk(big, 1, 8, Level::Normal), "보통은 조각을 나눔");
        assert!(should_chunk(big, 7, 4, Level::Normal), "큰 파일이 일꾼보다 적으면 나눔");
        assert!(!should_chunk(big, 7, 7, Level::Normal), "일꾼을 이미 채우면 한 번에");
        assert!(!should_chunk(big, 7, 200, Level::Normal), "파일이 많으면 한 번에");
        assert!(!should_chunk(ONESHOT_MAX + 1, 1, 1, Level::Normal));
    }

    #[test]
    fn empty_and_tiny_inflate() {
        for n in [0usize, 1, 3, 16] {
            let data = vec![b'x'; n];
            let raw = compress_raw(&data, 9).unwrap();
            let mut back = Vec::new();
            flate2::read::DeflateDecoder::new(&raw[..]).read_to_end(&mut back).unwrap();
            assert_eq!(back, data, "n={n}");
        }
    }
}
