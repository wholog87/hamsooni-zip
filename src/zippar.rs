//! 빠른 압축: ZIP 항목 여러 개를 동시에 압축한 뒤 **원래 순서대로** 결과 ZIP 에 붙인다.
//!

//! - 일꾼 수: 코어 수 − 1 (최소 1, 최대 8 · 자료 256MiB 이상이면 16). 일꾼은 낮은 CPU 우선순위로 돈다.
//! - 일꾼은 항목 하나를 작은 ZIP(항목 1개짜리)으로 만들고, 쓰는 쪽은 그것을 다시 압축하지 않고 그대로(raw) 옮긴다.
//!   이름·시각·확장 칸·암호(AES/ZipCrypto)·CRC 가 모두 그대로 따라온다.
//! - 메모리: 동시에 들고 있는 결과의 합을 RAM/16(최대 512MB, 최소 32MB) 안으로. 큰 파일은 메모리 대신 임시 파일(.part 와 같은 임시 폴더)에.
//! - 항목을 맡는 순서가 언제나 0,1,2… 이고 쓰는 순서도 같아서, 일꾼 수가 1이든 8이든 **결과 바이트가 같다**.
//! - 취소: 일꾼과 쓰는 쪽 모두 `Control::check` 를 본다. 오류가 나면 나머지 일꾼은 곧 멈춘다.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

use zip::write::FullFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::error::{Error, Result};
use crate::model::Control;

/// 이보다 작은 압축(전체 바이트)은 한 스레드로 (스레드를 띄우는 값이 더 큼)
pub const PAR_MIN_BYTES: u64 = 8 << 20;
/// 동시에 들고 있는 항목 수 상한 (아주 작은 파일 수만 개일 때 관리 비용 제한)
const MAX_INFLIGHT: usize = 1024;

/// yy: 설정 「압축에 쓸 코어 수」(0 = 자동). 창이 시작할 때·설정을 바꿀 때 정한다
static USER_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 이 PC 의 논리 코어 수
pub fn logical_cores() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// 자동일 때 일꾼 수: 코어 − 1 (최소 1, 최대 8) — 다른 프로그램이 쓸 코어 하나를 남긴다
pub fn auto_threads() -> usize {
    auto_cap(logical_cores(), 0)
}

/// 「큰 작업」 기준 — 압축할 자료 합이 이만큼 이상이면 자동 일꾼 상한이 16 (32논리 코어에서 1GiB 7Z 빠르게가 8명에 묶였음)
pub const BIG_JOB_BYTES: u64 = 256 << 20;
/// 자동 일꾼 상한: 작은·보통 작업 8, 큰 작업(`BIG_JOB_BYTES` 이상) 16
pub const AUTO_MAX: usize = 8;
pub const AUTO_MAX_BIG: usize = 16;

/// 자동 일꾼 수 (순수 계산): 코어 − 1, 최소 1, 최대 8 (큰 작업이면 16). 메모리 한도는 쓰는 쪽에서 따로
pub fn auto_cap(cores: usize, total_bytes: u64) -> usize {
    let max = if total_bytes >= BIG_JOB_BYTES { AUTO_MAX_BIG } else { AUTO_MAX };
    cores.saturating_sub(1).clamp(1, max)
}

/// 이 작업(자료 합 `total_bytes`)의 기본 일꾼 수 — 직접 정했으면 그 수, 아니면 `auto_cap`
pub fn default_threads_for(total_bytes: u64) -> usize {
    user_threads().unwrap_or_else(|| auto_cap(logical_cores(), total_bytes))
}

/// yy: 직접 정한 코어 수 (0 = 자동). 이 PC 의 논리 코어 수를 넘으면 그 수로
pub fn set_user_threads(n: usize) {
    USER_THREADS.store(n, std::sync::atomic::Ordering::Relaxed);
}

/// 직접 정한 코어 수 (자동이면 None)
pub fn user_threads() -> Option<usize> {
    let n = USER_THREADS.load(std::sync::atomic::Ordering::Relaxed);
    (n > 0).then(|| n.min(logical_cores()))
}

/// 기본 일꾼 수: 설정에서 정했으면 그 수(코어 수까지), 아니면 자동. 메모리 한도는 쓰는 쪽에서 따로 적용
pub fn default_threads() -> usize {
    user_threads().unwrap_or_else(auto_threads)
}

/// 동시에 메모리에 들고 있을 결과의 합 상한: RAM/16, 최대 512MB, 최소 32MB
pub fn mem_budget() -> u64 {
    let o = MEM_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);
    if o > 0 {
        return o;
    }
    let ram = crate::diag::sys::ram_now().0.unwrap_or(4 << 30);
    (ram / 16).clamp(32 << 20, 512 << 20)
}

static MEM_OVERRIDE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 시험용: 메모리 예산을 작게 (큰 항목이 임시 파일로 가는 길을 시험). 0 = 원래대로
#[doc(hidden)]
pub fn set_mem_budget_for_test(bytes: u64) {
    MEM_OVERRIDE.store(bytes, std::sync::atomic::Ordering::Relaxed);
}

/// 일꾼에게 줄 일 하나
pub(crate) struct Job<'a> {
    pub src: PathBuf,
    pub size: u64,
    pub label: String,
    pub write_name: String,
    pub opts: FullFileOptions<'a, 'a>,
    /// 「이미 압축된 파일은 그대로 담기」: 앞부분을 시험해 보고 안 줄면 저장으로
    pub trial: bool,
    /// `Some` 이면 zip 크레이트의 Deflate 대신 libdeflate 이 강도
    pub deflate_enc: Option<i32>,
    /// 2MiB 초과 파일의 조각 일꾼 수 (바이트는 이 값과 무관)
    pub deflate_threads: usize,
    /// false 이면 2MiB 가 넘어도 한 번에 압축 (파일 단위 일꾼이 이미 코어를 채울 때)
    pub deflate_chunk: bool,
}

enum Out {
    Mem(Vec<u8>),
    Spill(PathBuf),
}

/// 작은 파일 여러 개를 한 묶음으로 (일꾼 하나가 차례로 압축해 작은 ZIP 하나에 담음).
/// 파일마다 들던 작은 ZIP 만들기·다시 읽기·잠금·깨우기 값을 묶음마다 한 번으로 줄인다. 결과 바이트는 묶지 않을 때와 같다.
/// 이보다 큰 파일은 묶지 않음
pub(crate) const BATCH_ITEM_MAX: u64 = 64 << 10;
/// 한 묶음의 원본 크기 합 상한
pub(crate) const BATCH_BYTES_MAX: u64 = 1 << 20;
/// 한 묶음의 파일 수 상한
pub(crate) const BATCH_ENTRIES_MAX: usize = 256;

/// 일들을 묶음 `(시작, 끝)` 으로 나눈다 (차례 그대로, 크기로만 정함 → 일꾼 수와 상관없음).
/// 메모리 대신 임시 파일로 갈 큰 항목(`spill`)은 늘 혼자.
pub(crate) fn make_batches(sizes: &[u64], spill: impl Fn(u64) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < sizes.len() {
        let mut j = i + 1;
        if sizes[i] <= BATCH_ITEM_MAX && !spill(sizes[i]) {
            let mut bytes = sizes[i];
            while j < sizes.len() && j - i < BATCH_ENTRIES_MAX && sizes[j] <= BATCH_ITEM_MAX && !spill(sizes[j]) && bytes + sizes[j] <= BATCH_BYTES_MAX {
                bytes += sizes[j];
                j += 1;
            }
        }
        out.push((i, j));
        i = j;
    }
    out
}

struct State {
    next: usize,
    mem_used: u64,
    spills: usize,
    inflight: usize,
    done: BTreeMap<usize, Result<Packed>>,
    abort: bool,
}

/// 한 묶음 ZIP 결과: 항목 자리 → 묶음 ZIP 안 번호(건너뛴 항목은 None)
struct Packed {
    out: Out,
    cost: u64,
    zip_index: Vec<Option<u32>>,
    skips: Vec<(usize, crate::model::SkipNote)>,
}

/// 항목 하나를 작은 ZIP 쓰기 도구에 넣는다 (일꾼 안에서). 잠김·권한·사라짐은 건너뛰고 이유를 돌려준다.
fn add_one<W: Write + Seek>(zw: &mut ZipWriter<W>, job: &Job<'_>, ctl: &Control, buf: &mut [u8], kept: &std::sync::atomic::AtomicU64) -> Result<Option<crate::model::SkipNote>> {
    let (mut f, md, size) = match crate::compress::open_for_compress(&job.src, &job.label)? {
        crate::compress::Opened::Skip(n) => {
            ctl.add_done(job.size);
            return Ok(Some(n));
        }
        crate::compress::Opened::File(f, md) => {
            let size = if md.is_file() { md.len() } else { job.size };
            (f, md, size)
        }
    };
    let mut o = job.opts.clone().large_file(size >= 0xFFFF_0000);
    if job.trial && crate::storeguess::should_store_reader(&mut f, &job.write_name, size) {
        o = o.compression_method(zip::CompressionMethod::Stored).compression_level(None);
        kept.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        zw.start_file(&job.write_name, o)?;
        let mut r = BufReader::new(f);
        let n = crate::compress::copy_limited(&mut r, zw, buf, size, &job.label, ctl)?;
        if crate::compress::changed_while_reading(r.get_ref(), &md, Some(n)) {
            zw.abort_file()?;
            return Ok(Some(crate::compress::changed_note(&job.label)));
        }
        return Ok(None);
    }
    if let Some(level) = job.deflate_enc {
        let mut r = BufReader::with_capacity(1 << 20, f);
        let packed = crate::libdeflatezip::compress_reader(&mut r, size, level, job.deflate_threads, job.deflate_chunk, &job.label, ctl)?;
        if crate::compress::changed_while_reading(r.get_ref(), &md, Some(packed.read)) {
            return Ok(Some(crate::compress::changed_note(&job.label)));
        }
        crate::libdeflatezip::write_entry(zw, &job.write_name, o, &packed, None, 0)?;
        return Ok(None);
    }
    zw.start_file(&job.write_name, o)?;
    let mut r = BufReader::new(f);
    let n = crate::compress::copy_limited(&mut r, zw, buf, size, &job.label, ctl)?;
    if crate::compress::changed_while_reading(r.get_ref(), &md, Some(n)) {
        zw.abort_file()?;
        return Ok(Some(crate::compress::changed_note(&job.label)));
    }
    Ok(None)
}

/// 항목 여러 개(차례대로)를 작은 ZIP 하나로 압축 (일꾼 안에서)
fn compress_batch<W: Write + Seek>(w: W, jobs: &[Job<'_>], ctl: &Control, buf: &mut [u8], kept: &std::sync::atomic::AtomicU64) -> Result<(W, Vec<Option<u32>>, Vec<(usize, crate::model::SkipNote)>)> {
    let mut zw = ZipWriter::new(w);
    let mut zip_index = Vec::with_capacity(jobs.len());
    let mut skips = Vec::new();
    let mut written = 0u32;
    for (i, job) in jobs.iter().enumerate() {
        match add_one(&mut zw, job, ctl, buf, kept)? {
            Some(n) => {
                zip_index.push(None);
                skips.push((i, n));
            }
            None => {
                zip_index.push(Some(written));
                written += 1;
            }
        }
    }
    Ok((zw.finish()?, zip_index, skips))
}

/// 항목 1개짜리 ZIP 의 그 항목을 큰 ZIP 에 그대로 옮김
pub(crate) fn copy_raw<R: Read + Seek, W: Write + Seek>(r: R, zw: &mut ZipWriter<W>) -> Result<()> {
    // merge_archive 는 로컬 헤더를 바이트 그대로 옮긴다. zip 의 raw_copy_file 은
    // 중앙 확장 칸을 로컬에도 넣어서, NTFS(0x000A) 36바이트가 파일마다 다시 붙는다.
    zw.merge_archive(ZipArchive::new(r)?)?;
    Ok(())
}

/// `src` ZIP 의 `index` 번째 항목만, 로컬·중앙 확장 칸 배치를 그대로 두고 옮긴다.
fn copy_entry_preserving_extras<R: Read + Seek, W: Write + Seek>(mut src: R, index: usize, zw: &mut ZipWriter<W>) -> Result<()> {
    let mini = one_entry_zip(&mut src, index)?;
    zw.merge_archive(ZipArchive::new(std::io::Cursor::new(mini))?)?;
    Ok(())
}

fn one_entry_zip<R: Read + Seek>(src: &mut R, index: usize) -> Result<Vec<u8>> {
    let mut ar = ZipArchive::new(&mut *src)?;
    let (hs, csz, flags, chs) = {
        let f = ar.by_index_raw(index)?;
        (f.header_start(), f.compressed_size(), f.flags().as_u16(), f.central_header_start())
    };
    drop(ar);
    let bad = || Error::Format("batch zip layout".into());
    let mut local_hdr = [0u8; 30];
    src.seek(std::io::SeekFrom::Start(hs))?;
    src.read_exact(&mut local_hdr)?;
    if local_hdr[0..4] != [0x50, 0x4b, 0x03, 0x04] {
        return Err(bad());
    }
    let nlen = u16::from_le_bytes(local_hdr[26..28].try_into().unwrap()) as u64;
    let elen = u16::from_le_bytes(local_hdr[28..30].try_into().unwrap()) as u64;
    let mut data_len = csz;
    if flags & 0x08 != 0 {
        // data descriptor: 생략 가능한 서명 4 + crc/size 12 (ZIP64 면 20)
        data_len = data_len.saturating_add(24);
    }
    let body_len = 30u64 + nlen + elen + data_len;
    let mut body = vec![0u8; body_len as usize];
    body[..30].copy_from_slice(&local_hdr);
    src.read_exact(&mut body[30..])?;
    if flags & 0x08 != 0 {
        // 서명이 없으면 4바이트를 과다 읽었을 수 있어, 중앙 헤더 시작 전까지만 쓴다.
        if chs > hs {
            body.truncate((chs - hs) as usize);
        }
    }
    src.seek(std::io::SeekFrom::Start(chs))?;
    let mut ch = [0u8; 46];
    src.read_exact(&mut ch)?;
    if ch[0..4] != [0x50, 0x4b, 0x01, 0x02] {
        return Err(bad());
    }
    let cn = u16::from_le_bytes(ch[28..30].try_into().unwrap()) as usize;
    let ce = u16::from_le_bytes(ch[30..32].try_into().unwrap()) as usize;
    let cc = u16::from_le_bytes(ch[32..34].try_into().unwrap()) as usize;
    let mut central = vec![0u8; 46 + cn + ce + cc];
    central[..46].copy_from_slice(&ch);
    src.read_exact(&mut central[46..])?;
    central[42..46].copy_from_slice(&0u32.to_le_bytes());
    let mut out = body;
    let cd_off = out.len() as u32;
    out.extend_from_slice(&central);
    let mut eocd = [0u8; 22];
    eocd[0..4].copy_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    eocd[8..10].copy_from_slice(&1u16.to_le_bytes());
    eocd[10..12].copy_from_slice(&1u16.to_le_bytes());
    eocd[12..16].copy_from_slice(&(central.len() as u32).to_le_bytes());
    eocd[16..20].copy_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&eocd);
    Ok(out)
}

/// 할 일 하나의 순서 표시: 일꾼이 맡을 항목이면 `Some(일 번호)`, 쓰는 쪽이 직접 할 항목(폴더·아주 큰 파일)이면 `None`
pub(crate) enum Step {
    Job(usize),
    Inline(usize),
}

/// 일꾼 `threads` 개로 `jobs` 를 압축하고, `steps` 순서대로 `zw` 에 쓴다.
/// `inline(i, zw)` 는 쓰는 쪽이 직접 처리하는 항목(폴더 등)을 쓰는 콜백.
/// 작은 파일은 묶음(`make_batches`)으로 일꾼에게 준다. 쓰는 쪽은 묶음 ZIP 을 한 번 열어 항목을 차례로 옮긴다.
pub(crate) fn run<W: Write + Seek>(
    zw: &mut ZipWriter<W>,
    jobs: &[Job<'_>],
    steps: &[Step],
    threads: usize,
    spill_dir: &Path,
    ctl: &Control,
    kept: &std::sync::atomic::AtomicU64,
    mut inline: impl FnMut(usize, &mut ZipWriter<W>) -> Result<()>,
) -> Result<Vec<crate::model::SkipNote>> {
    let mut locked = Vec::new();
    // 6: 일꾼 수도 메모리(남은 RAM·전체/8)에 맞게. 결과 바이트는 일꾼 수와 상관없음
    let threads = crate::workers::zip_threads(threads.max(1));
    let budget = mem_budget();
    // 한 항목이 메모리에 들어갈 수 있는 최대 크기 (넘으면 임시 파일): 일꾼 모두가 동시에 들고 있어도 예산 안
    let mem_item_max = (budget / (2 * threads as u64)).max(1 << 20);
    let item_cost = |size: u64| if size <= mem_item_max { size + (64 << 10) } else { 0 };
    let sizes: Vec<u64> = jobs.iter().map(|j| j.size).collect();
    let batches = make_batches(&sizes, |sz| item_cost(sz) == 0);
    // 묶음 비용: 항목 비용의 합 (임시 파일로 가는 큰 항목은 0 = 따로 셈)
    let cost = |b: (usize, usize)| -> u64 { jobs[b.0..b.1].iter().map(|j| item_cost(j.size)).sum() };
    let mut batch_of = vec![0usize; jobs.len()];
    for (bi, &(a, z)) in batches.iter().enumerate() {
        for slot in &mut batch_of[a..z] {
            *slot = bi;
        }
    }
    let state = Mutex::new(State { next: 0, mem_used: 0, spills: 0, inflight: 0, done: BTreeMap::new(), abort: false });
    let cv = Condvar::new();
    let prio = crate::platform::current_thread_priority();

    let work = || {
                // 낮은 우선순위: 지금 작업 스레드보다 높지 않게, 그리고 '보통 아래'
                crate::platform::set_current_thread_priority(prio.min(crate::platform::WORKER_THREAD_PRIORITY));
                crate::platform::prep_worker_cpu();
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    let (bi, c, spill) = {
                        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                        let (c, spill) = loop {
                            if st.abort || st.next >= batches.len() {
                                return;
                            }
                            let c = cost(batches[st.next]);
                            let spill = c == 0;
                            let fits = st.inflight < MAX_INFLIGHT
                                && if spill { st.spills < threads * 2 } else { st.mem_used + c <= budget || st.inflight == 0 };
                            if fits {
                                break (c, spill);
                            }
                            st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                        };
                        let bi = st.next;
                        st.next += 1;
                        st.inflight += 1;
                        st.mem_used += c;
                        if spill {
                            st.spills += 1;
                        }
                        (bi, c, spill)
                    };
                    let (a, z) = batches[bi];
                    let group = &jobs[a..z];
                    let res = if spill {
                        let p = spill_dir.join(format!("par-{a}.zip"));
                        File::create(&p)
                            .map_err(Error::from)
                            .and_then(|f| compress_batch(BufWriter::new(f), group, ctl, &mut buf, kept))
                            .and_then(|(w, zip_index, skips)| w.into_inner().map(|f| (f, zip_index, skips)).map_err(|e| Error::Io(e.into_error())))
                            .and_then(|(f, zip_index, skips)| f.sync_data().map_err(Error::from).map(|()| Packed { out: Out::Spill(p), cost: c, zip_index, skips }))
                    } else {
                        let raw: u64 = group.iter().map(|j| j.size).sum();
                        let cap = (raw as usize).saturating_add(1024 * group.len()).min(64 << 20);
                        compress_batch(Cursor::new(Vec::with_capacity(cap)), group, ctl, &mut buf, kept).map(|(w, zip_index, skips)| Packed { out: Out::Mem(w.into_inner()), cost: c, zip_index, skips })
                    };
                    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                    if res.is_err() {
                        st.abort = true;
                    }
                    st.done.insert(bi, res);
                    cv.notify_all();
                }
    };
    let r = std::thread::scope(|s| -> Result<()> {
        // 6: 일꾼을 다 못 만들면 만든 만큼으로 (하나도 못 만들면 멈추고 알림)
        if crate::workers::spawn_scoped(s, threads, &work) == 0 {
            return Err(Error::Io(std::io::Error::other("압축 작업을 시작하지 못했어요")));
        }

        // 쓰는 쪽: 지금 옮기고 있는 묶음 (번호, 묶음 ZIP, 비용, 항목 번호)
        let mut cur: Option<(usize, Out, u64, Vec<Option<u32>>)> = None;
        let release = |cur: &mut Option<(usize, Out, u64, Vec<Option<u32>>)>| {
            if let Some((_, out, c, _)) = cur.take() {
                let spilled = matches!(out, Out::Spill(_));
                if let Out::Spill(p) = out {
                    let _ = std::fs::remove_file(&p);
                }
                let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                st.inflight -= 1;
                st.mem_used -= c;
                if spilled {
                    st.spills -= 1;
                }
                cv.notify_all();
            }
        };
        let result = (|| -> Result<()> {
            let mut si = 0;
            while si < steps.len() {
                ctl.check()?;
                match steps[si] {
                    Step::Inline(i) => {
                        inline(i, zw)?;
                        si += 1;
                    }
                    Step::Job(k) => {
                        let bi = batch_of[k];
                        if cur.as_ref().map(|c| c.0) != Some(bi) {
                            release(&mut cur);
                            let got = {
                                let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                                loop {
                                    if let Some(r) = st.done.remove(&bi) {
                                        break r;
                                    }
                                    if st.abort {
                                        // 다른 묶음이 실패: 그 오류를 돌려준다
                                        if let Some(r) = st.done.iter().find(|(_, r)| r.is_err()).map(|(k, _)| *k).and_then(|e| st.done.remove(&e)) {
                                            break r;
                                        }
                                    }
                                    st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                                }
                            };
                            let packed = got?;
                            for (_, n) in packed.skips {
                                locked.push(n);
                            }
                            let zip_index = packed.zip_index;
                            let c = packed.cost;
                            // 원본 바이트를 남겨 로컬 확장 칸을 그대로 옮긴다.
                            cur = Some((bi, packed.out, c, zip_index));
                        }
                        let (a, z) = batches[bi];
                        let Some((_, out, _, zip_index)) = cur.as_mut() else { return Err(Error::Format("batch zip layout".into())) };
                        let written = zip_index.iter().filter(|s| s.is_some()).count();
                        let n_entries = match out {
                            Out::Mem(v) => ZipArchive::new(Cursor::new(v.as_slice()))?.len(),
                            Out::Spill(p) => ZipArchive::new(File::open(p)?)?.len(),
                        };
                        if n_entries != written {
                            return Err(Error::Format("batch zip layout".into()));
                        }
                        // 이 묶음의 남은 일이 다음에 끊기지 않고 이어지면, 묶음 ZIP 을 한 번에 합친다
                        // (항목마다 merge 하면 파일이 많을 때 느려짐). 순서는 그대로.
                        let mut expect = k;
                        let mut end = si;
                        while end < steps.len() {
                            match steps[end] {
                                Step::Job(kk) if kk == expect && batch_of[kk] == bi && expect < z => {
                                    end += 1;
                                    expect += 1;
                                }
                                _ => break,
                            }
                        }
                        if k == a && expect == z {
                            match out {
                                Out::Mem(v) => zw.merge_archive(ZipArchive::new(Cursor::new(v.as_slice()))?)?,
                                Out::Spill(p) => zw.merge_archive(ZipArchive::new(File::open(p)?)?)?,
                            }
                            si = end;
                            release(&mut cur);
                            continue;
                        }
                        if let Some(j) = zip_index[k - a] {
                            match out {
                                Out::Mem(v) => copy_entry_preserving_extras(Cursor::new(v.as_slice()), j as usize, zw)?,
                                Out::Spill(p) => copy_entry_preserving_extras(File::open(p)?, j as usize, zw)?,
                            }
                        }
                        si += 1;
                        if k + 1 == z {
                            release(&mut cur);
                        }
                    }
                }
            }
            release(&mut cur);
            Ok(())
        })();
        if result.is_err() {
            release(&mut cur);
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            st.abort = true;
            cv.notify_all();
        }
        result
    });
    // 남은 임시 파일 정리 (오류·취소 때)
    let st = state.into_inner().unwrap_or_else(|e| e.into_inner());
    for (_, r) in st.done {
        if let Ok(Packed { out: Out::Spill(p), .. }) = r {
            let _ = std::fs::remove_file(p);
        }
    }
    r.map(|()| locked)
}

#[cfg(test)]
mod batch_tests {
    use super::*;

    #[test]
    fn batches_keep_order_and_limits() {
        let no_spill = |_: u64| false;
        assert!(make_batches(&[], no_spill).is_empty());
        // 작은 파일 1,000개 → 256개씩
        let small = vec![2_200u64; 1000];
        let b = make_batches(&small, no_spill);
        assert_eq!(b, vec![(0, 256), (256, 512), (512, 768), (768, 1000)]);
        // 큰 파일은 혼자, 묶음 크기 합은 1MiB 넘지 않음
        let sizes = vec![100, 70 << 10, 100, 600 << 10, 64 << 10, 0, 0];
        let b = make_batches(&sizes, no_spill);
        assert_eq!(b, vec![(0, 1), (1, 2), (2, 3), (3, 4), (4, 7)]);
        for &(a, z) in &b {
            assert!(z > a);
            if z - a > 1 {
                assert!(sizes[a..z].iter().sum::<u64>() <= BATCH_BYTES_MAX);
                assert!(sizes[a..z].iter().all(|&s| s <= BATCH_ITEM_MAX));
            }
        }
        // 모든 항목이 빠짐없이 한 번씩
        let mut seen = 0;
        for &(a, z) in &b {
            assert_eq!(a, seen);
            seen = z;
        }
        assert_eq!(seen, 7);
        // 60KB 파일 20개: 1MiB 안에 17개까지
        let b = make_batches(&[60 << 10; 20], no_spill);
        assert_eq!(b, vec![(0, 17), (17, 20)]);
        // 임시 파일로 갈 항목은 혼자
        let b = make_batches(&[10, 20, 30, 40], |s| s == 20);
        assert_eq!(b, vec![(0, 1), (1, 2), (2, 4)]);
    }
}

#[cfg(test)]
mod auto_cap_tests {
    use super::*;

    /// 자동 일꾼 상한 — 작은·보통 작업 8, 256MiB 이상 큰 작업 16 (코어 − 1, 최소 1)
    #[test]
    fn auto_cap_small_8_big_16() {
        let big = BIG_JOB_BYTES;
        // 32 논리 코어
        assert_eq!(auto_cap(32, 0), 8);
        assert_eq!(auto_cap(32, 109 << 20), 8, "작은 파일 많은 작업(109MB)은 그대로 8");
        assert_eq!(auto_cap(32, big - 1), 8);
        assert_eq!(auto_cap(32, big), 16);
        assert_eq!(auto_cap(32, 1 << 30), 16);
        // 코어가 적으면 코어 − 1
        assert_eq!(auto_cap(12, 1 << 30), 11);
        assert_eq!(auto_cap(8, 1 << 30), 7);
        assert_eq!(auto_cap(8, 0), 7);
        assert_eq!(auto_cap(1, 1 << 30), 1);
        assert_eq!(auto_cap(0, 0), 1);
        assert_eq!(auto_cap(17, 1 << 30), 16);
        assert_eq!(auto_cap(64, u64::MAX), 16);
    }
}
