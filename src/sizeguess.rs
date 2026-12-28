//! plan2 3: 결과 크기 미리 보기 — 「약 1.1~1.3GB · 30초쯤 (원본 2.4GB)」.
//! 이미 압축된 종류(사진·영상·압축 파일…)는 원래 크기 그대로 센다. 나머지는 큰 파일 20개의 앞·가운데·끝 256KB 씩
//! (작은 파일은 통째로, 합쳐 16MB 까지)를 실제 압축 방식으로 시험 압축해 비율을 잰다. 한도(3초) 안에 끝나도록 PC 가 느리면 표본을 줄이고
//! (범위는 넓어짐), 표본을 하나도 못 모으면 포기.
//! 파일이 10만 개를 넘거나 클라우드에만 있는 파일이 있으면 읽지 않고 종류만으로 가늠(±30%).
use crate::compress::{Format, Level, Method};
use crate::model::Control;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MAX_FILES: usize = 100_000;
pub const SAMPLE_FILES: usize = 20;
pub const CHUNK: u64 = 256 * 1024;
pub const BUDGET: u64 = 16 << 20;
pub const TIME_LIMIT: Duration = Duration::from_secs(3);

static TRIAL_DELAY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 시험용: 시험 압축이 256KB 마다 이만큼(밀리초) 더 걸리게 해 느린 PC 를 흉내 낸다. 쉬기만 해서 CPU 를 쓰지 않는다. 0 = 끔
#[doc(hidden)]
pub fn set_trial_delay_ms_for_test(ms: u64) {
    TRIAL_DELAY_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
}

/// 「최대 N개」가 이 수 이상이면 시작 전에 묻는다
pub const SPLIT_ASK_FROM: u64 = 5;
/// 이 수 이상이면 대안을 한 줄 보여 준다
pub const SPLIT_MANY_FROM: u64 = 30;

/// 나눠 압축의 최대 조각 수 = 원본 전체 크기 ÷ 조각 크기 (올림). 0바이트도 조각 1개.
pub fn max_parts(total: u64, piece: u64) -> u64 {
    if piece == 0 {
        return 1;
    }
    total.div_ceil(piece).max(1)
}

/// 원본 전체 크기 (링크는 따라가지 않음, 뺄 폴더는 뺌). `limit` 안에 못 세면 None.
pub fn source_total(inputs: &[PathBuf], exclude: &[PathBuf], limit: Duration) -> Option<u64> {
    let start = Instant::now();
    let mut total = 0u64;
    let mut stack: Vec<PathBuf> = inputs.to_vec();
    while let Some(p) = stack.pop() {
        if start.elapsed() > limit {
            return None;
        }
        if exclude.iter().any(|e| e == &p) {
            continue;
        }
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&p) {
                stack.extend(rd.flatten().map(|e| e.path()));
            }
        } else if m.is_file() {
            total = total.saturating_add(m.len());
        }
    }
    Some(total)
}
/// 메일 첨부 한도
pub const MAIL_LIMIT: u64 = 20 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Estimate {
    pub low: u64,
    pub high: u64,
    pub original: u64,
    pub files: u64,
    /// 걸릴 시간 (초)
    pub secs: u64,
    /// 이미 압축된 종류가 원본의 60% 이상
    pub media_heavy: bool,
    /// 읽지 않고 종류만으로 가늠 (±30%)
    pub kind_only: bool,
}

/// 실제 압축과 같은 방식·강도
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Store,
    Deflate(u32),
    Zstd(i32),
    Xz(u32),
}

impl Codec {
    pub fn of(format: Format, method: Method, level: Level) -> Codec {
        let lv = |a, b, c| match level {
            Level::Fast => a,
            Level::Normal => b,
            Level::Max => c,
        };
        match format {
            Format::Zip => match method {
                Method::Store => Codec::Store,
                Method::Deflate => Codec::Deflate(lv(1, 6, 9)),
                Method::Zstd => Codec::Zstd(lv(1, 6, 19) as i32),
            },
            Format::SevenZ | Format::TarXz => Codec::Xz(lv(1, 5, 7)),
            Format::Tar => Codec::Store,
            Format::TarGz => Codec::Deflate(lv(1, 6, 9)),
            Format::TarZst => Codec::Zstd(lv(1, 6, 19) as i32),
        }
    }

    /// 시험 압축한 크기
    pub fn trial(self, data: &[u8]) -> u64 {
        let delay = TRIAL_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed);
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay * (data.len() as u64).div_ceil(CHUNK)));
        }
        match self {
            Codec::Store => data.len() as u64,
            Codec::Deflate(l) => {
                let mut enc = flate2::Compress::new(flate2::Compression::new(l), false);
                let mut out = Vec::with_capacity(data.len() / 2 + 1024);
                loop {
                    let before = enc.total_in() as usize;
                    if out.capacity() - out.len() < 64 * 1024 {
                        out.reserve(256 * 1024);
                    }
                    match enc.compress_vec(&data[before..], &mut out, flate2::FlushCompress::Finish) {
                        Ok(flate2::Status::StreamEnd) => break,
                        Ok(_) => {}
                        Err(_) => return data.len() as u64,
                    }
                }
                enc.total_out()
            }
            Codec::Zstd(l) => zstd::bulk::compress(data, l).map(|v| v.len() as u64).unwrap_or(data.len() as u64),
            Codec::Xz(p) => {
                let mut out = Vec::with_capacity(data.len() / 2 + 1024);
                let r = (|| -> std::io::Result<()> {
                    let mut w = lzma_rust2::XzWriter::new(&mut out, lzma_rust2::XzOptions::with_preset(p))?;
                    std::io::Write::write_all(&mut w, data)?;
                    w.finish()?;
                    Ok(())
                })();
                if r.is_err() {
                    return data.len() as u64;
                }
                out.len() as u64
            }
        }
    }

    /// 한 덩어리로 압축하는지 (TAR 계열·7Z 솔리드는 파일 사이 반복도 줄어듦)
    fn solid(format: Format, solid: bool) -> bool {
        format.is_tar() || (format == Format::SevenZ && solid)
    }
}

/// 항목 하나에 붙는 머리말 크기 (대략)
/// (잰 값: ZIP 168+이름×2, 7Z·TAR 계열은 머리말도 압축돼 몇 바이트)
fn overhead(format: Format, name_len: u64) -> u64 {
    match format {
        Format::Zip => 168 + 2 * name_len,
        Format::SevenZ => 5,
        Format::Tar => 768,
        Format::TarGz => 7,
        Format::TarXz => 2,
        Format::TarZst => 3,
    }
}

/// 종류만으로 가늠할 때의 비율 (%)
fn kind_ratio(name: &str, codec: Codec) -> u64 {
    if codec == Codec::Store || crate::storeguess::hinted(name) {
        return 100;
    }
    if crate::storeguess::always_compress(name) {
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        return if matches!(ext.as_str(), "exe" | "dll") { 55 } else if matches!(ext.as_str(), "bmp" | "wav" | "tif" | "tiff" | "psd") { 60 } else { 30 };
    }
    60
}

/// 표본을 읽고 시험 압축하는 데 실제로 걸린 시간으로 다음 표본이 한도 안에 끝날지 본다 (느린 PC 는 표본이 알아서 줄어듦)
struct Pace {
    deadline: Instant,
    read_secs: f64,
    read_bytes: u64,
    trial_secs: f64,
    trial_bytes: u64,
}

impl Pace {
    /// 시험 압축 시간은 파일마다 다르므로 잰 값에 이만큼 여유를 곱해 본다
    const MARGIN: f64 = 1.25;

    fn new(deadline: Instant) -> Pace {
        Pace { deadline, read_secs: 0.0, read_bytes: 0, trial_secs: 0.0, trial_bytes: 0 }
    }

    fn read(&mut self, secs: f64, bytes: u64) {
        self.read_secs += secs;
        self.read_bytes += bytes;
    }

    fn trial(&mut self, secs: f64, bytes: u64) {
        self.trial_secs += secs;
        self.trial_bytes += bytes;
    }

    /// 표본 `bytes` 를 더 읽고 시험해도 한도 안에 끝나는지. `pending` = 아직 시험하지 않고 모아 둔 한 덩어리 몫
    /// (한 덩어리 형식은 끝에서 한 번에 압축). 아직 읽어 본 표본이 없으면 시간이 남아 있는 한 첫 표본은 허락
    fn fits(&self, bytes: u64, pending: u64) -> bool {
        let now = Instant::now();
        if self.read_bytes == 0 {
            return now < self.deadline;
        }
        let per = |secs: f64, n: u64| if n > 0 { secs / n as f64 } else { 0.0 };
        let need = bytes as f64 * per(self.read_secs, self.read_bytes) + (pending + bytes) as f64 * per(self.trial_secs, self.trial_bytes) * Self::MARGIN;
        self.deadline.saturating_duration_since(now).as_secs_f64() >= need
    }
}

struct F {
    path: PathBuf,
    name: String,
    size: u64,
}

fn walk(p: &Path, base_len: usize, out: &mut Vec<F>, cloud: &mut bool, ctl: &Control, deadline: Instant, exclude: &[PathBuf]) -> bool {
    // 10만 개를 넘어도 끝까지 센다 (원본 크기는 정확히, 가늠만 종류로). 시간을 넘기면 포기
    if ctl.is_cancelled() || Instant::now() > deadline {
        return false;
    }
    let Ok(md) = std::fs::symlink_metadata(p) else { return true };
    if md.file_type().is_symlink() {
        return true;
    }
    if md.is_dir() {
        // 「개발 폴더 빼기」로 뺄 폴더는 세지 않음
        if exclude.iter().any(|x| x == p) {
            return true;
        }
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                if !walk(&e.path(), base_len, out, cloud, ctl, deadline, exclude) {
                    return false;
                }
            }
        }
        return true;
    }
    if crate::cloud::online_only(p) {
        *cloud = true;
    }
    let name = p.to_string_lossy().get(base_len..).unwrap_or("").trim_start_matches(['/', '\\']).to_string();
    out.push(F { path: p.to_path_buf(), name, size: md.len() });
    true
}

fn read_at(p: &Path, at: u64, len: u64, buf: &mut Vec<u8>) -> bool {
    let Ok(mut f) = crate::compress::open_shared(p) else { return false };
    if f.seek(SeekFrom::Start(at)).is_err() {
        return false;
    }
    f.take(len).read_to_end(buf).is_ok()
}

/// 가늠하기. `threads` = 압축에 쓸 일꾼 수 (시간 계산용). 시간을 넘기거나 취소되면 None
pub fn estimate(inputs: &[PathBuf], format: Format, method: Method, level: Level, solid: bool, threads: usize, ctl: &Control, limit: Duration) -> Option<Estimate> {
    estimate_ex(inputs, &[], format, method, level, solid, threads, ctl, limit)
}

/// [`estimate`] + 뺄 폴더 (개발 폴더 빼기)
#[allow(clippy::too_many_arguments)]
pub fn estimate_ex(inputs: &[PathBuf], exclude: &[PathBuf], format: Format, method: Method, level: Level, solid: bool, threads: usize, ctl: &Control, limit: Duration) -> Option<Estimate> {
    let start = Instant::now();
    let deadline = start + limit;
    let codec = Codec::of(format, method, level);
    let mut files = Vec::new();
    let mut cloud = false;
    for p in inputs {
        let base_len = p.parent().map_or(0, |d| d.to_string_lossy().len());
        walk(p, base_len, &mut files, &mut cloud, ctl, deadline, exclude);
    }
    if ctl.is_cancelled() || Instant::now() > deadline {
        return None;
    }
    let original: u64 = files.iter().map(|f| f.size).sum();
    let head: u64 = files.iter().map(|f| overhead(format, f.name.len() as u64)).sum::<u64>() + 1024;
    let pre: u64 = files.iter().filter(|f| crate::storeguess::hinted(&f.name)).map(|f| f.size).sum();
    let media_heavy = original > 0 && pre * 10 >= original * 6;
    let threads = threads.max(1) as u64;
    let secs_for = |compressible: u64, mbps: f64| -> u64 { ((compressible as f64 / (mbps * 1e6)) / threads as f64 + pre as f64 / 300e6).ceil() as u64 };
    // 종류만으로
    if files.len() > MAX_FILES || cloud {
        let mid: u64 = files.iter().map(|f| f.size / 100 * kind_ratio(&f.name, codec) + (f.size % 100) * kind_ratio(&f.name, codec) / 100).sum::<u64>() + head;
        let compressible = original - pre;
        return Some(Estimate { low: mid * 7 / 10, high: (mid * 13 / 10).min(original + head), original, files: files.len() as u64, secs: secs_for(compressible, default_mbps(codec)), media_heavy, kind_only: true });
    }
    if codec == Codec::Store {
        let s = original + head;
        return Some(Estimate { low: s, high: s, original, files: files.len() as u64, secs: (original as f64 / 300e6).ceil() as u64, media_heavy, kind_only: false });
    }
    // 시험 압축: 이미 압축된 것은 빼고, 큰 것 20개는 앞·가운데·끝, 작은 것(768KB 이하)은 통째로 — 합쳐 16MB 까지
    let mut cand: Vec<&F> = files.iter().filter(|f| !crate::storeguess::hinted(&f.name) && f.size > 0).collect();
    cand.sort_by_key(|a| std::cmp::Reverse(a.size));
    let compressible: u64 = cand.iter().map(|f| f.size).sum();
    let solid_mode = Codec::solid(format, solid);
    let mut used = 0u64;
    let mut est_known = 0u64; // 시험한 파일들의 가늠 크기
    let mut known_in = 0u64; // 그 파일들의 원래 크기
    let mut sample_in = 0u64;
    let mut sample_out = 0u64;
    let mut big_n = 0usize;
    let mut work_secs = 0f64;
    let mut solid_buf: Vec<u8> = Vec::new();
    let mut solid_big: Vec<(u64, u64)> = Vec::new();
    let mut pace = Pace::new(deadline);
    let mut cut = false;
    // 느린 방식(xz·zstd 19)은 표본을 줄여 3초 안에
    let budget = match codec {
        Codec::Xz(p) if p > 1 => BUDGET / 3,
        Codec::Zstd(l) if l >= 15 => BUDGET / 3,
        _ => BUDGET,
    };
    // 한 덩어리 형식은 중간에 멈출 수 없으니 앞 조각만 먼저 시험해 이 PC 의 압축 속도를 알아 둠
    if solid_mode {
        if let Some(f) = cand.first() {
            let mut probe = Vec::with_capacity(CHUNK as usize);
            if read_at(&f.path, 0, CHUNK.min(f.size), &mut probe) && !probe.is_empty() {
                let t = Instant::now();
                codec.trial(&probe);
                pace.trial(t.elapsed().as_secs_f64(), probe.len() as u64);
            }
        }
    }
    let big: Vec<&F> = cand.iter().copied().filter(|f| f.size > 3 * CHUNK).take(SAMPLE_FILES).collect();
    for f in &big {
        if ctl.is_cancelled() || used + 3 * CHUNK > budget {
            break;
        }
        if !pace.fits(3 * CHUNK, solid_buf.len() as u64) {
            cut = true;
            break;
        }
        let mut buf = Vec::with_capacity(3 * CHUNK as usize);
        let tr = Instant::now();
        let ok = [0, f.size / 2 - CHUNK / 2, f.size - CHUNK].iter().all(|at| read_at(&f.path, *at, CHUNK, &mut buf));
        if !ok || buf.is_empty() {
            continue;
        }
        pace.read(tr.elapsed().as_secs_f64(), buf.len() as u64);
        let t = Instant::now();
        // 조각마다 따로 (파일 안 다른 곳은 서로 반복이 없다고 봄). 한 덩어리 형식은 앞 표본과 이어 압축해 늘어난 만큼만 셈
        used += buf.len() as u64;
        big_n += 1;
        known_in += f.size;
        if solid_mode {
            // 한 덩어리 형식: 표본을 이어 붙여 한 번에 (파일 사이 반복도 반영)
            solid_buf.extend_from_slice(&buf);
            solid_big.push((f.size, buf.len() as u64));
            continue;
        }
        let out: u64 = buf.chunks(CHUNK as usize).map(|c| codec.trial(c)).sum();
        work_secs += t.elapsed().as_secs_f64();
        pace.trial(t.elapsed().as_secs_f64(), buf.len() as u64);
        sample_in += buf.len() as u64;
        sample_out += out;
        est_known += (f.size as u128 * out as u128 / buf.len() as u128) as u64;
    }
    if !solid_buf.is_empty() {
        let t = Instant::now();
        let out = codec.trial(&solid_buf).max(1);
        work_secs += t.elapsed().as_secs_f64();
        let n = solid_buf.len() as u64;
        pace.trial(t.elapsed().as_secs_f64(), n);
        sample_in += n;
        sample_out += out;
        let sizes: u64 = solid_big.iter().map(|(s, _)| *s).sum();
        est_known += (sizes as u128 * out as u128 / n as u128) as u64;
        solid_buf.clear();
    }
    let small: Vec<&F> = cand.iter().copied().filter(|f| f.size <= 3 * CHUNK).collect();
    for f in &small {
        if ctl.is_cancelled() || used + f.size > budget {
            break;
        }
        if !pace.fits(f.size, solid_buf.len() as u64) {
            cut = true;
            break;
        }
        let mut buf = Vec::with_capacity(f.size as usize);
        let tr = Instant::now();
        if !read_at(&f.path, 0, f.size, &mut buf) {
            continue;
        }
        pace.read(tr.elapsed().as_secs_f64(), buf.len() as u64);
        used += buf.len() as u64;
        if solid_mode {
            solid_buf.extend_from_slice(&buf);
        } else {
            let t = Instant::now();
            let out = codec.trial(&buf);
            work_secs += t.elapsed().as_secs_f64();
            pace.trial(t.elapsed().as_secs_f64(), buf.len() as u64);
            sample_in += buf.len() as u64;
            sample_out += out;
            est_known += out;
            known_in += f.size;
        }
    }
    if solid_mode && !solid_buf.is_empty() {
        let t = Instant::now();
        let out = codec.trial(&solid_buf).max(1);
        work_secs += t.elapsed().as_secs_f64();
        let n = solid_buf.len() as u64;
        pace.trial(t.elapsed().as_secs_f64(), n);
        sample_in += n;
        sample_out += out;
        est_known += out;
        known_in += n;
    }
    // 시간이 모자라도 표본이 하나라도 있으면 그걸로 가늠 (범위만 넓힘). 하나도 못 모았으면 포기
    if ctl.is_cancelled() || (sample_in == 0 && Instant::now() > deadline) {
        return None;
    }
    // 시험하지 못한 나머지: 시험한 것들의 평균 비율 (없으면 종류로)
    let rest_in = compressible.saturating_sub(known_in);
    let rest_out = if sample_in > 0 {
        (rest_in as u128 * sample_out as u128 / sample_in as u128) as u64
    } else {
        cand.iter().map(|f| f.size / 100 * kind_ratio(&f.name, codec)).sum::<u64>().min(rest_in)
    };
    let mid = pre + est_known + rest_out + head;
    // 넓이: 거의 다 시험했으면 ±10%, 표본이 적으면 ±20%
    let coverage = if compressible == 0 { 1.0 } else { known_in as f64 / compressible as f64 };
    let pct = if coverage >= 0.5 || (big_n >= 5 && coverage >= 0.2) { 10 } else if cut { 30 } else { 20 };
    let mbps = if work_secs > 0.0 && sample_in > 0 { (sample_in as f64 / work_secs / 1e6).clamp(1.0, 2000.0) } else { default_mbps(codec) };
    Some(Estimate {
        low: mid * (100 - pct) / 100,
        high: (mid * (100 + pct) / 100).min(original + head + original / 50),
        original,
        files: files.len() as u64,
        secs: secs_for(compressible, mbps),
        media_heavy,
        kind_only: false,
    })
}

/// 압축 파일 목록(이름·크기)만으로 목차 ZIP(Deflate 최대) 크기·시간을 가늠 (읽지 않음, ±30%). 목록이 비면 None
pub fn estimate_names(files: &[(&str, u64)], threads: usize) -> Option<Estimate> {
    if files.is_empty() {
        return None;
    }
    let codec = Codec::of(Format::Zip, Method::Deflate, Level::Max);
    let original: u64 = files.iter().map(|f| f.1).sum();
    let head: u64 = files.iter().map(|f| overhead(Format::Zip, f.0.len() as u64)).sum::<u64>() + 1024;
    let pre: u64 = files.iter().filter(|f| crate::storeguess::hinted(f.0)).map(|f| f.1).sum();
    let mid: u64 = files.iter().map(|f| f.1 / 100 * kind_ratio(f.0, codec) + (f.1 % 100) * kind_ratio(f.0, codec) / 100).sum::<u64>() + head;
    let threads = threads.max(1) as f64;
    let secs = (((original - pre) as f64 / (default_mbps(codec) * 1e6)) / threads + pre as f64 / 300e6).ceil() as u64;
    Some(Estimate { low: mid * 7 / 10, high: (mid * 13 / 10).min(original + head), original, files: files.len() as u64, secs, media_heavy: original > 0 && pre * 10 >= original * 6, kind_only: true })
}

fn default_mbps(c: Codec) -> f64 {
    match c {
        Codec::Store => 300.0,
        Codec::Deflate(l) if l <= 1 => 120.0,
        Codec::Deflate(_) => 40.0,
        Codec::Zstd(l) if l >= 15 => 5.0,
        Codec::Zstd(_) => 150.0,
        Codec::Xz(p) if p <= 1 => 20.0,
        Codec::Xz(_) => 3.0,
    }
}

/// 「30초쯤」·「몇 초」·「약 3분」
pub fn secs_text(s: u64) -> String {
    match s {
        0..=4 => crate::t!("몇 초").into(),
        5..=59 => crate::t!("{a0}초쯤", a0 = s.div_ceil(5) * 5),
        60..=3599 => crate::t!("약 {a0}분", a0 = s.div_ceil(60)),
        _ => crate::t!("약 {a0}시간", a0 = s.div_ceil(3600)),
    }
}

/// 가늠은 어림값이라 10 이상이면 소수점을 뺌 (「38.0 MB」 → 「38 MB」, 「1.2 GB」는 그대로).
/// 숫자·단위는 화면 언어대로 (`model::local_number`, `size_unit`). (숫자, 단위) 로 돌려줌
fn rough_parts(n: u64) -> (String, &'static str) {
    let (v, i) = crate::model::size_parts(n);
    let num = if i == 0 {
        crate::model::local_number(n as f64, 0)
    } else if v >= 10.0 {
        crate::model::local_number(v.round(), 0)
    } else {
        crate::model::local_number(v, 1)
    };
    (num, crate::model::size_unit(i))
}

#[cfg(test)]
fn rough(n: u64) -> String {
    let (a, u) = rough_parts(n);
    format!("{a} {u}")
}

/// 「약 38 ~ 46 MB」처럼 가늠 범위만 (같으면 「약 38 MB」)
pub fn range_text(low: u64, high: u64) -> String {
    let ((a, ua), (b, ub)) = (rough_parts(low), rough_parts(high));
    let range = if a == b && ua == ub {
        format!("{a} {ua}")
    } else if ua == ub {
        format!("{a} ~ {b} {ub}")
    } else {
        format!("{a} {ua} ~ {b} {ub}")
    };
    crate::t!("약 {a0}", a0 = range)
}

/// 「약 1.1 ~ 1.3 GB · 30초쯤 (원본 2.4 GB)」, 「약 38 ~ 46 MB …」. 원본이 0이면 괄호를 생략
pub fn line(e: &Estimate) -> String {
    let ((a, ua), (b, ub)) = (rough_parts(e.low), rough_parts(e.high));
    // 단위가 같으면 앞쪽 단위는 생략: 「1.1 ~ 1.3 GB」
    let range = if a == b && ua == ub {
        format!("{a} {ua}")
    } else if ua == ub {
        format!("{a} ~ {b} {ub}")
    } else {
        format!("{a} {ua} ~ {b} {ub}")
    };
    if e.original == 0 {
        crate::t!("약 {a0} · {a1}", a0 = range, a1 = secs_text(e.secs))
    } else {
        let (o, uo) = rough_parts(e.original);
        crate::t!("약 {a0} · {a1} (원본 {a2})", a0 = range, a1 = secs_text(e.secs), a2 = format!("{o} {uo}"))
    }
}

#[cfg(test)]
mod split_count_tests {
    use super::*;

    #[test]
    fn rough_drops_decimals() {
        let e = Estimate { low: 38 << 20, high: 46 << 20, original: 120 << 20, files: 1, secs: 4, media_heavy: false, kind_only: false };
        let l = line(&e);
        assert!(l.contains("38 ~ 46 MB"), "{l}");
        assert!(l.contains("120 MB"), "{l}");
        assert_eq!(rough(1288490189), "1.2 GB");
        assert_eq!(rough(999), "999 B");
    }

    #[test]
    fn estimate_hides_zero_original_and_spaces_the_range() {
        let z = Estimate { low: 921, high: 1024, original: 0, files: 1, secs: 2, media_heavy: false, kind_only: false };
        let l = line(&z);
        assert!(l.contains(" ~ "), "{l}");
        assert!(!l.contains("원본"), "{l}");
        assert!(!l.contains("0 B)"), "{l}");
        assert!(!l.to_lowercase().contains("original 0"), "{l}");
    }

    #[test]
    fn pace_allows_first_sample_until_the_deadline() {
        let now = Instant::now();
        assert!(Pace::new(now + Duration::from_secs(3600)).fits(768 << 10, 0));
        assert!(!Pace::new(now - Duration::from_millis(1)).fits(768 << 10, 0));
    }

    #[test]
    fn pace_stops_when_the_next_sample_would_not_finish() {
        // 남은 시간 60초: 1MB 시험이 60초 넘게 걸리면 멈추고, 0.01초면 계속 (시험 도중 잠깐 멈춰도 뒤집히지 않을 만큼 여유)
        let left = Instant::now() + Duration::from_secs(60);
        let mut slow = Pace::new(left);
        slow.read(0.01, 1 << 20);
        slow.trial(60.0, 1 << 20);
        assert!(!slow.fits(1 << 20, 0), "다음 1MB 시험이 남은 시간보다 오래 걸리면 멈춤");
        let mut fast = Pace::new(left);
        fast.read(0.001, 1 << 20);
        fast.trial(0.01, 1 << 20);
        assert!(fast.fits(1 << 20, 0), "빠른 PC 는 같은 시간에 계속");
    }

    #[test]
    fn pace_counts_the_chunk_gathered_for_one_block() {
        let mut p = Pace::new(Instant::now() + Duration::from_secs(60));
        p.read(0.0, 1 << 20);
        p.trial(30.0, 1 << 20);
        assert!(p.fits(1 << 20, 0), "한 덩어리가 아니면 다음 표본 1MB 몫만 셈");
        assert!(!p.fits(1 << 20, 1 << 20), "한 덩어리 형식은 모아 둔 몫까지 한 번에 압축하니 그 몫도 셈");
    }

    #[test]
    fn max_parts_edges() {
        let mb = 1u64 << 20;
        // 경계: 4개 → 묻지 않음, 5개 → 물음
        assert_eq!(max_parts(4 * 13 * mb, 13 * mb), 4);
        assert!(max_parts(4 * 13 * mb, 13 * mb) < SPLIT_ASK_FROM);
        assert_eq!(max_parts(4 * 13 * mb + 1, 13 * mb), 5);
        assert!(max_parts(4 * 13 * mb + 1, 13 * mb) >= SPLIT_ASK_FROM);
        // 0바이트도 조각 1개
        assert_eq!(max_parts(0, 13 * mb), 1);
        // 정확히 나눠떨어짐
        assert_eq!(max_parts(100 * mb, 10 * mb), 10);
        assert_eq!(max_parts(100 * mb + 1, 10 * mb), 11);
        assert_eq!(max_parts(1, 10 * mb), 1);
        assert_eq!(max_parts(5, 0), 1);
    }

    #[test]
    fn source_total_counts_files() {
        let d = std::env::temp_dir().join(format!("hz-3ze-total-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a/skip")).unwrap();
        std::fs::write(d.join("a/x.bin"), vec![0u8; 1000]).unwrap();
        std::fs::write(d.join("a/skip/y.bin"), vec![0u8; 500]).unwrap();
        std::fs::write(d.join("z.bin"), vec![0u8; 24]).unwrap();
        assert_eq!(source_total(std::slice::from_ref(&d), &[], Duration::from_secs(5)), Some(1524));
        assert_eq!(source_total(std::slice::from_ref(&d), &[d.join("a/skip")], Duration::from_secs(5)), Some(1024));
        let _ = std::fs::remove_dir_all(&d);
    }
}
