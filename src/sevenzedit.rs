//! 7Z 넣기·빼기·이름 바꾸기: 바뀌지 않은 블록은 그대로 옮긴다.
use std::cell::Cell;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};

use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options, LzmaOptions};
use sevenz_rust2::{Archive, ArchiveEntry, ArchiveWriter, BlockDecoder, EncoderConfiguration, EncoderMethod, Password, ResumePoint, SourceReader};

use crate::compress::CompressOptions;
use crate::error::{Error, Result};
use crate::model::Control;
use crate::modify::{add_clashes, add_names, plan_add_names, ModifyReport, Op};
use crate::open::{normalize_name, pw7_for_extract, ArchiveListing};
use crate::secret::Secret;
use crate::tempdir::{TempRoot, TempRun};
use crate::t;
use crate::undo::Hold;

thread_local! {
    static USED_RAW: Cell<bool> = const { Cell::new(false) };
    static USED_RESUME: Cell<bool> = const { Cell::new(false) };
    static FAIL: Cell<Fail> = const { Cell::new(Fail::None) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fail {
    None,
    MidWrite,
    BeforeReplace,
    Cancel,
    ResumeVerify,
    NoResume,
}

/// 이번 고치기가 블록을 그대로 옮기는 길을 탔는지.
pub fn used_raw() -> bool {
    USED_RAW.with(|c| c.get())
}

/// 이번 고치기가 블록 앞쪽을 그대로 두고 뒤만 다시 압축하는 길을 탔는지.
pub fn used_resume() -> bool {
    USED_RESUME.with(|c| c.get())
}

/// 시험용: 중간에 멈추게 한다.
pub fn fail_at(kind: &str) {
    let f = match kind {
        "mid_write" => Fail::MidWrite,
        "before_replace" => Fail::BeforeReplace,
        "cancel" => Fail::Cancel,
        "resume_verify" => Fail::ResumeVerify,
        "no_resume" => Fail::NoResume,
        _ => Fail::None,
    };
    FAIL.with(|c| c.set(f));
}

fn take_fail(expect: Fail) -> bool {
    FAIL.with(|c| {
        if c.get() == expect {
            c.set(Fail::None);
            true
        } else {
            false
        }
    })
}

fn map7(e: sevenz_rust2::Error, ctl: &Control) -> Error {
    if ctl.is_cancelled() {
        Error::Cancelled
    } else {
        e.into()
    }
}


/// 시험용: 각 블록의 LZMA2 사전 크기.
pub fn lzma2_dicts(path: &Path, password: Option<&Secret>) -> Result<Vec<u32>> {
    let mut f = File::open(path)?;
    let pw = pw7_for_extract(password);
    let ar = Archive::read(&mut f, &pw)?;
    let mut d = Vec::new();
    for block in &ar.blocks {
        for (_, coder) in block.ordered_coder_iter() {
            if coder.encoder_method_id() == EncoderMethod::ID_LZMA2 {
                if let Some(sz) = lzma2_dict(coder.properties()) {
                    d.push(sz);
                }
            }
        }
    }
    Ok(d)
}

/// 가능한 경우 블록을 그대로 옮겨 고친다. 안 되면 `None` 이라 풀어서 다시 묶는다.
pub fn try_modify(
    l: &ArchiveListing,
    op: &Op,
    password: Option<&Secret>,
    copts: &CompressOptions,
    ctl: &Control,
    tmp: &TempRoot,
) -> Result<Option<ModifyReport>> {
    USED_RAW.with(|c| c.set(false));
    USED_RESUME.with(|c| c.set(false));
    ctl.check()?;
    let archive = &l.path;
    let pw = pw7_for_extract(password);
    let mut src = File::open(archive)?;
    let ar = match Archive::read(&mut src, &pw) {
        Ok(a) => a,
        Err(_) => return Ok(None),
    };
    if ar.files.is_empty() {
        return Ok(None);
    }
    // 진행 분모를 목록·계획 세우기 전에 먼저 둔다 (옮길 압축 바이트 합). write_raw 가 실제 값으로 다시 정함
    ctl.set_total(ar.pack_sizes().iter().sum::<u64>().max(1));
    let run = tmp.new_run()?;

    let names: Vec<String> = ar.files.iter().map(|e| normalize_name(e.name())).collect();
    let existing: Vec<(String, bool)> = ar
        .files
        .iter()
        .filter(|e| !e.is_anti_item())
        .map(|e| (normalize_name(e.name()), e.is_directory()))
        .collect();

    let mut rep = ModifyReport::default();
    let mut drops: Vec<String> = Vec::new();
    let mut renames: Vec<(String, String)> = Vec::new();
    let mut add_items: Vec<crate::compress::Item> = Vec::new();
    let mut name_map: HashMap<String, String> = HashMap::new();
    let mut prefix = String::new();

    match op {
        Op::Delete { paths } => {
            drops = crate::modify::clean_sel(paths)?;
            for e in &ar.files {
                if e.is_anti_item() {
                    continue;
                }
                if is_dropped(e.name(), &drops) && !e.is_directory() {
                    rep.removed += 1;
                }
            }
            if rep.removed == 0 {
                return Err(Error::Format(t!("지울 항목을 압축 파일에서 찾지 못했어요").into()));
            }
        }
        Op::Rename { items } => {
            renames = crate::modify::plan_renames(items, &names)?;
            for n in &names {
                if crate::modify::renamed_name(n, &renames).is_some() {
                    rep.renamed += 1;
                }
            }
            if rep.renamed == 0 {
                return Err(Error::Format(t!("바꿀 항목을 압축 파일에서 찾지 못했어요").into()));
            }
        }
        Op::Add { inputs, prefix: pre, existing: policy } => {
            prefix = pre.clone();
            let adds = add_names(inputs, pre, copts, ctl)?;
            drops.extend(add_clashes(&existing, &adds)?);
            name_map = plan_add_names(&existing, &adds, policy);
            let (mut items, sk, side) = crate::compress::walk_inputs(inputs, &copts.limits, ctl, None, copts.clean_info.side)?;
            rep.skipped = sk;
            rep.clean.side_skipped = side;
            crate::compress::prepare_clean(&mut items, copts.clean_info, run.path(), ctl, &mut rep.clean)?;
            // 같은 이름으로 바꿔 넣는 항목은 예전 파일을 뺀다
            for (planned, is_dir) in &adds {
                if *is_dir {
                    continue;
                }
                let lc = planned.trim_end_matches('/').to_lowercase();
                match name_map.get(&lc) {
                    Some(m) if m.is_empty() => {}
                    Some(_) => {}
                    None => {
                        if existing.iter().any(|(n, isd)| !*isd && n.trim_end_matches('/').to_lowercase() == lc) {
                            drops.push(normalize_name(planned));
                            rep.replaced += 1;
                        }
                    }
                }
            }
            add_items = items;
        }
    }

    let kept = ar
        .files
        .iter()
        .filter(|e| !e.is_anti_item() && !is_dropped(e.name(), &drops))
        .count();
    let new_files = add_items.iter().filter(|i| !i.is_dir && will_add(&i.name, &prefix, &name_map)).count();
    let new_dirs = add_items.iter().filter(|i| i.is_dir && will_add(&i.name, &prefix, &name_map)).count();
    if kept == 0 && new_files == 0 && new_dirs == 0 {
        return Err(Error::Unsupported(t!("모든 항목을 지우면 빈 압축 파일이 돼요. 파일 자체를 지워 주세요").into()));
    }

    // 그대로 옮길 블록과 다시 묶을 블록을 미리 확인한다
    for (bi, _) in ar.blocks.iter().enumerate() {
        if block_needs_repack(&ar, bi, &drops) {
            if methods_from_block(&ar.blocks[bi], password).is_none() {
                return Ok(None);
            }
        } else if !can_copy_block(&ar, bi) {
            return Ok(None);
        }
    }

    let dir = archive
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut resume = !std::env::var_os("HZ_7Z_NO_RESUME").is_some_and(|v| v == "1") && !take_fail(Fail::NoResume);
    let part_path = loop {
        let (part_path, part_file) = crate::safemove::create_sibling_file(&dir, Some(&run))?;
        let bad = Cell::new(false);
        rep.added_files = 0;
        rep.added_dirs = 0;
        let r = write_raw(
            &ar,
            &mut src,
            part_file,
            &part_path,
            archive,
            &drops,
            &renames,
            &add_items,
            &prefix,
            &name_map,
            password,
            copts,
            ctl,
            &run,
            &mut rep,
            resume,
            &bad,
        );
        match r {
            Ok(()) => break part_path,
            // 앞쪽을 그대로 둔 결과가 검사에서 어긋나면 그 결과는 버리고, 처음부터 통째로 다시 묶는다 (원본은 그대로)
            Err(_) if resume && bad.get() => {
                resume = false;
                USED_RESUME.with(|c| c.set(false));
                let _ = fs::remove_file(&part_path);
            }
            // 원본은 그대로. 옆 임시 파일은 TempRun 이 지운다.
            Err(e) => return Err(e),
        }
    };
    // 원본 닫고 바꾸기
    drop(src);
    crate::extract::move_path_replace(&part_path, archive, Some(&run))?;
    USED_RAW.with(|c| c.set(true));
    Ok(Some(rep))
}

fn will_add(name: &str, prefix: &str, name_map: &HashMap<String, String>) -> bool {
    let pre = if prefix.is_empty() { String::new() } else { format!("{}/", prefix.trim_matches('/')) };
    let planned = format!("{pre}{name}");
    let lc = planned.trim_end_matches('/').to_lowercase();
    !matches!(name_map.get(&lc), Some(m) if m.is_empty())
}

fn name_key(name: &str) -> String {
    normalize_name(name).trim_end_matches('/').to_lowercase()
}

fn is_dropped(name: &str, drops: &[String]) -> bool {
    let n = name_key(name);
    drops.iter().any(|d| {
        let d = name_key(d);
        n == d || (n.len() > d.len() && n.starts_with(d.as_str()) && n.as_bytes()[d.len()] == b'/')
    })
}

fn display_name(name: &str, renames: &[(String, String)]) -> String {
    let n = normalize_name(name);
    crate::modify::renamed_name(&n, renames).unwrap_or(n)
}

fn block_files(ar: &Archive, bi: usize) -> Vec<usize> {
    ar.files
        .iter()
        .enumerate()
        .filter(|(i, e)| e.has_stream() && ar.stream_map.file_block_index.get(*i) == Some(&Some(bi)))
        .map(|(i, _)| i)
        .collect()
}

/// 그대로 옮기는 블록의 압축된 바이트 (진행 분모용)
fn raw_block_bytes(ar: &Archive, bi: usize) -> u64 {
    let first = ar.stream_map.block_first_pack_stream_index();
    let sizes = ar.pack_sizes();
    let a = first.get(bi).copied().unwrap_or(sizes.len());
    let b = first.get(bi + 1).copied().unwrap_or(sizes.len());
    sizes.get(a..b.max(a)).map_or(0, |s| s.iter().sum::<u64>()).max(1)
}

fn block_needs_repack(ar: &Archive, bi: usize, drops: &[String]) -> bool {
    block_files(ar, bi).into_iter().any(|i| is_dropped(ar.files[i].name(), drops))
}

fn can_copy_block(ar: &Archive, bi: usize) -> bool {
    let streams = block_files(ar, bi);
    if streams.is_empty() {
        return true;
    }
    if streams.len() == 1 {
        return ar.files[streams[0]].has_crc || ar.blocks[bi].has_crc;
    }
    streams.iter().all(|&i| ar.files[i].has_crc)
}

fn lzma2_dict(props: &[u8]) -> Option<u32> {
    let bits = 0xFFu32 & u32::from(*props.first()?);
    if (bits & !0x3F) != 0 || bits > 40 {
        return None;
    }
    if bits == 40 {
        return Some(0xFFFF_FFFF);
    }
    Some((2 | (bits & 0x1)) << (bits / 2 + 11))
}

fn lzma2_encoder(dict: u32, copts: Option<&CompressOptions>, data_size: u64) -> Lzma2Options {
    let one_chunk = std::env::var_os("HZ_7Z_ONE_CHUNK").is_some_and(|v| v == "1");
    if copts.is_none_or(|o| !o.fast) || one_chunk || data_size == 0 {
        let mut o = Lzma2Options::from_level(5);
        o.set_dictionary_size(dict);
        return o;
    }
    let copts = copts.unwrap();
    let chunk = crate::compress::lzma2_chunk_for_level(copts.level, dict, data_size);
    let threads = if copts.threads > 0 {
        (copts.threads as u32).min(crate::compress::lzma2_mem_threads(dict, chunk))
    } else {
        crate::compress::lzma2_threads(dict, chunk, data_size)
    };
    if threads <= 1 {
        let mut o = Lzma2Options::from_level(5);
        o.set_dictionary_size(dict);
        return o;
    }
    let mut o = Lzma2Options::from_level_mt(5, threads, chunk);
    o.set_dictionary_size(dict);
    o
}

fn methods_from_block(block: &sevenz_rust2::Block, password: Option<&Secret>) -> Option<Vec<EncoderConfiguration>> {
    methods_from_block_ex(block, password, None, 0)
}

fn methods_for_repack(
    block: &sevenz_rust2::Block,
    password: Option<&Secret>,
    copts: &CompressOptions,
    data_size: u64,
) -> Option<Vec<EncoderConfiguration>> {
    methods_from_block_ex(block, password, Some(copts), data_size)
}

fn methods_from_block_ex(
    block: &sevenz_rust2::Block,
    password: Option<&Secret>,
    copts: Option<&CompressOptions>,
    data_size: u64,
) -> Option<Vec<EncoderConfiguration>> {
    let mut methods = Vec::new();
    for (_, coder) in block.ordered_coder_iter() {
        let id = coder.encoder_method_id();
        if id == EncoderMethod::ID_AES256_SHA256 {
            let p = password?;
            methods.push(AesEncoderOptions::new(Password::new(&p.as_string())).into());
        } else if id == EncoderMethod::ID_LZMA2 {
            let dict = lzma2_dict(coder.properties())?;
            methods.push(lzma2_encoder(dict, copts, data_size).into());
        } else if id == EncoderMethod::ID_LZMA {
            if coder.properties().len() < 5 {
                return None;
            }
            let dict = u32::from_le_bytes(coder.properties()[1..5].try_into().ok()?);
            let mut o = LzmaOptions::from_level(5);
            o.set_dictionary_size(dict);
            methods.push(o.into());
        } else if id == EncoderMethod::ID_COPY {
            methods.push(EncoderMethod::COPY.into());
        } else {
            return None;
        }
    }
    if methods.is_empty() {
        None
    } else {
        Some(methods)
    }
}

fn default_new_methods(ar: &Archive, password: Option<&Secret>, copts: &CompressOptions) -> Vec<EncoderConfiguration> {
    for (bi, block) in ar.blocks.iter().enumerate() {
        if block_files(ar, bi).is_empty() {
            continue;
        }
        if let Some(m) = methods_from_block(block, password) {
            return m;
        }
    }
    let lvl = match copts.level {
        crate::compress::Level::Fast => 1,
        crate::compress::Level::Normal => 5,
        crate::compress::Level::Max => 7,
    };
    let mut methods = Vec::new();
    if let Some(p) = password {
        methods.push(AesEncoderOptions::new(Password::new(&p.as_string())).into());
    }
    methods.push(Lzma2Options::from_level(lvl).into());
    methods
}

fn header_was_encrypted(path: &Path, password: Option<&Secret>) -> bool {
    let Some(p) = password else { return false };
    if p.is_empty() {
        return false;
    }
    let Ok(mut f) = File::open(path) else { return false };
    Archive::read(&mut f, &Password::empty()).is_err()
}

fn write_raw(
    ar: &Archive,
    src: &mut File,
    part_file: File,
    part_path: &Path,
    archive: &Path,
    drops: &[String],
    renames: &[(String, String)],
    add_items: &[crate::compress::Item],
    prefix: &str,
    name_map: &HashMap<String, String>,
    password: Option<&Secret>,
    copts: &CompressOptions,
    ctl: &Control,
    run: &TempRun,
    rep: &mut ModifyReport,
    resume_ok: bool,
    resume_bad: &Cell<bool>,
) -> Result<()> {
    let hold = Hold::make(archive);
    let encrypt_header = header_was_encrypted(archive, password);
    let new_methods = default_new_methods(ar, password, copts);
    let pw = pw7_for_extract(password);
    let mut w = ArchiveWriter::new(BufWriter::new(part_file)).map_err(|e| map7(e, ctl))?;
    w.set_content_methods(new_methods.clone());
    w.set_encrypt_header(encrypt_header);

    // 데이터가 없는 항목(폴더·빈 자리)
    for e in &ar.files {
        ctl.check()?;
        if e.is_anti_item() || e.has_stream() {
            continue;
        }
        if is_dropped(e.name(), drops) {
            continue;
        }
        let mut ent = e.clone();
        ent.name = display_name(e.name(), renames);
        w.push_archive_entry(ent, None::<&[u8]>).map_err(|e| map7(e, ctl))?;
    }

    // 다시 묶을 블록마다, 앞쪽을 그대로 둘 수 있으면 그 계획을 미리 세운다
    let plans: Vec<Option<Resume>> = (0..ar.blocks.len())
        .map(|bi| {
            if resume_ok && block_needs_repack(ar, bi, drops) {
                plan_resume(ar, src, bi, drops, copts)
            } else {
                None
            }
        })
        .collect();
    // 다시 묶는 블록은 풀기와 다시 담기 두 번 지나가므로 그 바이트 수를 진행의 분모로.
    // 앞쪽을 그대로 두는 블록은 사전을 채우는 바이트 + 뒤쪽만 담고, 끝에 한 번 더 풀어 검사한다
    let mut repack_bytes = 0u64;
    for bi in 0..ar.blocks.len() {
        if !block_needs_repack(ar, bi, drops) {
            repack_bytes += raw_block_bytes(ar, bi);
            continue;
        }
        let kept: u64 = block_files(ar, bi)
            .into_iter()
            .filter(|&i| !is_dropped(ar.files[i].name(), drops))
            .map(|i| ar.files[i].size())
            .sum();
        repack_bytes += match &plans[bi] {
            Some(rs) => kept + rs.prime_len + (kept - rs.unpacked) + kept,
            None => kept.saturating_mul(2),
        };
    }
    let add_bytes: u64 = add_items.iter().filter(|i| !i.is_dir && will_add(&i.name, prefix, name_map)).map(|i| i.size).sum();
    ctl.set_total(repack_bytes.saturating_add(add_bytes).max(1));
    let mut out_blocks = 0usize;
    let mut resumed_blocks: Vec<usize> = Vec::new();
    for bi in 0..ar.blocks.len() {
        ctl.check()?;
        if take_fail(Fail::Cancel) {
            ctl.cancel();
            ctl.check()?;
        }
        if !block_needs_repack(ar, bi, drops) {
            w.push_raw_block(ar, bi, src, |e| display_name(e.name(), renames)).map_err(|e| map7(e, ctl))?;
            ctl.add_done(raw_block_bytes(ar, bi));
            out_blocks += 1;
            if take_fail(Fail::MidWrite) {
                return Err(Error::Io(io::Error::other("fault mid_write")));
            }
            continue;
        }
        if let Some(rs) = &plans[bi] {
            push_resumed(&mut w, ar, src, bi, rs, drops, renames, &pw, ctl, run)?;
            resumed_blocks.push(out_blocks);
            out_blocks += 1;
            if take_fail(Fail::MidWrite) {
                return Err(Error::Io(io::Error::other("fault mid_write")));
            }
            continue;
        }
        let (spill, leftover) = decode_kept(ar, src, bi, drops, renames, &pw, ctl, run)?;
        if leftover.is_empty() {
            continue;
        }
        let data_size: u64 = leftover.iter().map(|(e, _)| e.size()).sum();
        let methods = methods_for_repack(&ar.blocks[bi], password, copts, data_size)
            .ok_or_else(|| Error::Unsupported(t!("이 7Z 압축 방식은 그대로 옮겨 고칠 수 없어요").into()))?;
        w.set_content_methods(methods);
        push_kept(&mut w, &spill, leftover, ctl)?;
        out_blocks += 1;
        w.set_content_methods(new_methods.clone());
        if take_fail(Fail::MidWrite) {
            return Err(Error::Io(io::Error::other("fault mid_write")));
        }
    }

    // 새로 넣는 파일은 새 블록 하나
    let pre = if prefix.is_empty() { String::new() } else { format!("{}/", prefix.trim_matches('/')) };
    let mut new_ents = Vec::new();
    let mut new_paths: Vec<(PathBuf, String)> = Vec::new();
    let mut seen_dirs: std::collections::HashSet<String> = ar
        .files
        .iter()
        .filter(|e| !e.is_anti_item() && !is_dropped(e.name(), drops))
        .map(|e| display_name(e.name(), renames).trim_end_matches('/').to_lowercase())
        .collect();

    for it in add_items {
        ctl.check()?;
        let planned = format!("{pre}{}", it.name);
        let lc = planned.trim_end_matches('/').to_lowercase();
        if let Some(m) = name_map.get(&lc) {
            if m.is_empty() {
                continue;
            }
        }
        let rel = match name_map.get(&lc) {
            Some(m) if !m.is_empty() => m.clone(),
            _ => planned,
        };
        let rel = normalize_name(&rel);
        if it.is_dir {
            if seen_dirs.insert(rel.trim_end_matches('/').to_lowercase()) {
                w.push_archive_entry(ArchiveEntry::from_path(&it.abs, rel), None::<&[u8]>).map_err(|e| map7(e, ctl))?;
                rep.added_dirs += 1;
            }
            continue;
        }
        if let Some(parent) = Path::new(&rel).parent() {
            let mut cur = String::new();
            for part in parent.components() {
                let p = part.as_os_str().to_string_lossy();
                if p.is_empty() || p == "." {
                    continue;
                }
                if !cur.is_empty() {
                    cur.push('/');
                }
                cur.push_str(&p);
                if seen_dirs.insert(cur.to_lowercase()) {
                    w.push_archive_entry(ArchiveEntry::new_directory(&cur), None::<&[u8]>).map_err(|e| map7(e, ctl))?;
                }
            }
        }
        new_ents.push(ArchiveEntry::from_path(&it.abs, rel));
        new_paths.push((it.abs.clone(), String::new()));
        rep.added_files += 1;
    }

    if !new_ents.is_empty() {
        w.set_content_methods(new_methods);
        let mut readers = Vec::new();
        // 새로 넣는 파일도 읽는 동안 진행이 오르고 도중에 취소할 수 있게
        let new_bytes: u64 = new_paths.iter().filter_map(|(p, _)| fs::metadata(p).ok()).map(|m| m.len()).sum();
        ctl.set_total(ctl.done.load(std::sync::atomic::Ordering::Relaxed).saturating_add(new_bytes).max(1));
        for (p, _) in &new_paths {
            readers.push(SourceReader::new(CtlFile { f: File::open(p)?, ctl }));
        }
        w.push_archive_entries(new_ents, readers).map_err(|e| map7(e, ctl))?;
    }

    ctl.check()?;
    if take_fail(Fail::BeforeReplace) {
        let mut buf = w.finish().map_err(Error::Io)?;
        buf.flush()?;
        return Err(Error::Io(io::Error::other("fault before_replace")));
    }
    let mut buf = w.finish().map_err(Error::Io)?;
    buf.flush()?;
    let f = buf.into_inner().map_err(|e| Error::Io(e.into_error()))?;
    drop(f);
    if !resumed_blocks.is_empty() {
        // 앞쪽을 그대로 둔 블록은 새 파일에서 처음부터 끝까지 풀어 크기·CRC 를 확인한다. 어긋나면 이 결과를 버린다
        let ok = verify_blocks(part_path, &resumed_blocks, &pw, ctl)?;
        if !ok || take_fail(Fail::ResumeVerify) {
            resume_bad.set(true);
            return Err(Error::Format(t!("압축 파일이 손상되었거나 읽을 수 없어요").into()));
        }
        USED_RESUME.with(|c| c.set(true));
    }
    crate::safemove::sync_file(part_path)?;
    let meta = fs::metadata(part_path)?;
    rep.bytes_out = meta.len();
    rep.undo = hold;
    Ok(())
}

/// 앞쪽을 그대로 둘 때의 계획: 어느 조각 경계까지 옮기고, 사전으로 얼마를 미리 넣는지.
struct Resume {
    /// 앞쪽에서 그대로 가져오는 항목 수
    carried: usize,
    /// 그대로 복사하는 압축 바이트
    packed: u64,
    /// 그 압축 바이트가 풀리면 나오는 바이트 (= 다시 담기 시작하는 자리)
    unpacked: u64,
    /// 다시 담기 전에 사전으로 미리 넣는 바이트의 시작 자리 (풀린 흐름 기준)
    prime_from: u64,
    prime_len: u64,
    /// 한 줄로 담아 앞 사전을 미리 넣는지 (아니면 여러 조각, 조각마다 사전을 비움)
    primed: bool,
    /// 뒤쪽을 담을 LZMA2 설정 (사전은 아직 없음)
    opts: Lzma2Options,
}

/// 이보다 앞쪽이 짧으면 따로 길을 내지 않는다
const RESUME_MIN_PREFIX: u64 = 4 << 20;
/// 사전으로 미리 넣는 바이트의 상한 (메모리)
const RESUME_MAX_PRIME: u64 = 256 << 20;

struct Lz2Chunk {
    packed_at: u64,
    un_at: u64,
    dict_reset: bool,
}

/// LZMA2 흐름의 조각 머리만 읽어 조각 경계를 얻는다. 끝 표시(0x00)와 풀린 크기까지 딱 맞아야 `Some`.
fn scan_lzma2(src: &mut File, at: u64, size: u64, unpack: u64) -> Option<Vec<Lz2Chunk>> {
    let mut chunks = Vec::new();
    let mut pos = 0u64;
    let mut un = 0u64;
    let mut hdr = [0u8; 6];
    loop {
        if pos >= size {
            return None;
        }
        src.seek(io::SeekFrom::Start(at + pos)).ok()?;
        let want = (size - pos).min(6) as usize;
        src.read_exact(&mut hdr[..want]).ok()?;
        let ctrl = hdr[0];
        if ctrl == 0 {
            return (pos + 1 == size && un == unpack && !chunks.is_empty()).then_some(chunks);
        }
        let (head, packed, un_len, dict_reset) = match ctrl {
            1 | 2 => {
                if want < 3 {
                    return None;
                }
                let n = u64::from(u16::from_be_bytes([hdr[1], hdr[2]])) + 1;
                (3, n, n, ctrl == 1)
            }
            0x80..=0xFF => {
                let head = if ctrl >= 0xC0 { 6 } else { 5 };
                if want < head {
                    return None;
                }
                let un_len = ((u64::from(ctrl & 0x1F) << 16) | u64::from(u16::from_be_bytes([hdr[1], hdr[2]]))) + 1;
                let packed = u64::from(u16::from_be_bytes([hdr[3], hdr[4]])) + 1;
                (head as u64, packed, un_len, ctrl >= 0xE0)
            }
            _ => return None,
        };
        if chunks.is_empty() && !dict_reset {
            return None;
        }
        chunks.push(Lz2Chunk { packed_at: pos, un_at: un, dict_reset });
        pos += head + packed;
        un += un_len;
    }
}

/// 이 블록을 앞쪽은 그대로 두고 다시 묶을 수 있으면 계획을 돌려준다. 못 하면 `None` (통째로 다시 묶는다).
fn plan_resume(ar: &Archive, src: &mut File, bi: usize, drops: &[String], copts: &CompressOptions) -> Option<Resume> {
    let block = &ar.blocks[bi];
    if block.coders.len() != 1 || block.ordered_coder_iter().count() != 1 {
        return None;
    }
    let (_, coder) = block.ordered_coder_iter().next()?;
    if coder.encoder_method_id() != EncoderMethod::ID_LZMA2 {
        return None;
    }
    let dict = lzma2_dict(coder.properties())?;
    let files = block_files(ar, bi);
    if files.is_empty() || !files.iter().all(|&i| ar.files[i].has_crc) {
        return None;
    }
    let total: u64 = files.iter().map(|&i| ar.files[i].size()).sum();
    if total != block.get_unpack_size() {
        return None;
    }
    // 처음 지워지는 항목이 시작하는 자리
    let mut x = 0u64;
    let mut found = false;
    for &i in &files {
        if is_dropped(ar.files[i].name(), drops) {
            found = true;
            break;
        }
        x += ar.files[i].size();
    }
    if !found || x < RESUME_MIN_PREFIX {
        return None;
    }
    let first_pack = *ar.stream_map.block_first_pack_stream_index().get(bi)?;
    let size = *ar.pack_sizes().get(first_pack)?;
    let at = 32u64.checked_add(ar.pack_pos())?.checked_add(ar.pack_sizes().get(..first_pack)?.iter().sum::<u64>())?;
    let chunks = scan_lzma2(src, at, size, total)?;
    // 지워지는 자리 앞(또는 그 자리)에서 시작하는 마지막 조각부터 다시 담는다
    let c = chunks.iter().rposition(|ch| ch.un_at <= x)?;
    if c == 0 || chunks[c].un_at < RESUME_MIN_PREFIX {
        return None;
    }
    let s_c = chunks[c].un_at;
    // 뒤쪽에 담을 바이트 수. 설정(스레드 수 등)은 이 크기로 정해지므로 실제로 담을 때와 같아야 한다
    let kept: u64 = files.iter().filter(|&&i| !is_dropped(ar.files[i].name(), drops)).map(|&i| ar.files[i].size()).sum();
    let opts = lzma2_encoder(dict, Some(copts), kept - s_c);
    // 한 줄로 담으면 앞 데이터를 사전으로 미리 넣고 이어 쓴다(0xC0). 여러 조각으로 담는 설정이면 조각마다 사전을
    // 비우고 시작하므로(통째로 다시 담을 때와 같음) 미리 넣을 것이 없다
    let primed = opts.is_single_stream();
    let prime_from = if primed {
        let last_reset = chunks[..c].iter().rposition(|ch| ch.dict_reset)?;
        chunks[last_reset].un_at.max(s_c.saturating_sub(u64::from(dict)))
    } else {
        s_c
    };
    let prime_len = s_c - prime_from;
    if prime_len > RESUME_MAX_PRIME {
        return None;
    }
    // 앞 조각 경계 앞에서 시작하는 항목은 그대로 가져온다 (경계에 걸친 항목도 지워지는 항목 앞이라 남는다)
    let mut off = 0u64;
    let mut carried = 0usize;
    for &i in &files {
        if off >= s_c {
            break;
        }
        carried += 1;
        off += ar.files[i].size();
    }
    Some(Resume { carried, packed: chunks[c].packed_at, unpacked: s_c, prime_from, prime_len, primed, opts })
}

/// 풀어 둔 뒤쪽 데이터: 사전으로 미리 넣을 바이트, 조각 경계에 걸친 항목의 남은 바이트, 그 뒤 항목들
struct ResumeData {
    dict: Vec<u8>,
    /// 경계에 걸친 항목의 남은 바이트, 이어서 뒤 항목들의 데이터를 차례로 쓴 임시 파일 하나
    spill: PathBuf,
    head_len: u64,
    tail: Vec<(ArchiveEntry, u64)>,
}

#[allow(clippy::too_many_arguments)]
fn decode_resume(
    ar: &Archive,
    src: &mut File,
    bi: usize,
    drops: &[String],
    renames: &[(String, String)],
    pw: &Password,
    ctl: &Control,
    run: &TempRun,
    rs: &Resume,
) -> Result<ResumeData> {
    let out_dir = run.join(format!("repack-{bi}"));
    fs::create_dir_all(&out_dir)?;
    let spill = out_dir.join("tail");
    let mut out = BufWriter::with_capacity(SPILL_BUF, File::create(&spill)?);
    let mut dict = Vec::with_capacity(rs.prime_len as usize);
    let mut head_len = 0u64;
    let mut tail = Vec::new();
    let mut pos = 0u64;
    let mut chunk = vec![0u8; 256 * 1024];
    let dec = BlockDecoder::new(1, bi, ar, pw, src);
    dec.for_each_entries(&mut |entry, reader| {
        if ctl.check().is_err() {
            return Err(io::Error::other("cancelled").into());
        }
        if !entry.has_stream() {
            return Ok(true);
        }
        let (start, size) = (pos, entry.size());
        let end = start + size;
        pos = end;
        if is_dropped(entry.name(), drops) {
            return Ok(true);
        }
        // 사전 창 앞에서 끝나는 항목은 읽지 않고 넘긴다 (풀어는 지고 진행만 올린다)
        if end <= rs.prime_from {
            ctl.add_done(size);
            return Ok(true);
        }
        let in_tail = start >= rs.unpacked;
        let straddles = start < rs.unpacked && end > rs.unpacked;
        let mut written = 0u64;
        let mut at = start;
        loop {
            if ctl.check().is_err() {
                return Err(io::Error::other("cancelled").into());
            }
            let got = reader.read(&mut chunk)?;
            if got == 0 {
                break;
            }
            let (a, b) = (at, at + got as u64);
            at = b;
            ctl.add_done(got as u64);
            // 사전 창: [prime_from, unpacked)
            let lo = a.max(rs.prime_from);
            let hi = b.min(rs.unpacked);
            if lo < hi {
                dict.extend_from_slice(&chunk[(lo - a) as usize..(hi - a) as usize]);
            }
            // 다시 담을 몫: [unpacked, ..)
            let lo = a.max(rs.unpacked);
            if lo < b {
                out.write_all(&chunk[(lo - a) as usize..got])?;
                written += b - lo;
            }
        }
        if straddles {
            head_len = written;
        } else if in_tail {
            let mut ent = entry.clone();
            ent.name = display_name(entry.name(), renames);
            tail.push((ent, written));
        }
        Ok(true)
    })
    .map_err(|e| map7(e, ctl))?;
    out.flush()?;
    drop(out);
    if dict.len() as u64 != rs.prime_len {
        return Err(Error::Format(t!("압축 파일이 손상되었거나 읽을 수 없어요").into()));
    }
    Ok(ResumeData { dict, spill, head_len, tail })
}

#[allow(clippy::too_many_arguments)]
fn push_resumed<W: Write + Seek>(
    w: &mut ArchiveWriter<W>,
    ar: &Archive,
    src: &mut File,
    bi: usize,
    rs: &Resume,
    drops: &[String],
    renames: &[(String, String)],
    pw: &Password,
    ctl: &Control,
    run: &TempRun,
) -> Result<()> {
    let data = decode_resume(ar, src, bi, drops, renames, pw, ctl, run, rs)?;
    let record: Vec<EncoderConfiguration> = vec![rs.opts.clone().into()];
    let mut o = rs.opts.clone();
    if rs.primed {
        o.set_preset_dict(data.dict);
    }
    let encode: Vec<EncoderConfiguration> = vec![o.into()];
    // 사전으로 미리 넣는 일도 진행에 센다
    ctl.add_done(rs.prime_len);
    let shared = open_spill(&data.spill, ctl)?;
    let mut head = SpillSlice { src: shared.clone(), left: data.head_len };
    let mut ents = Vec::new();
    let mut readers = Vec::new();
    for (e, len) in data.tail {
        ents.push(e);
        readers.push(SourceReader::new(SpillSlice { src: shared.clone(), left: len }));
    }
    let point = ResumePoint { carried: rs.carried, packed: rs.packed, unpacked: rs.unpacked };
    w.push_resumed_block(ar, bi, src, point, |e| display_name(e.name(), renames), &encode, record, &mut head, ents, readers)
        .map_err(|e| map7(e, ctl))?;
    Ok(())
}

/// 새로 쓴 7Z 의 블록들을 처음부터 끝까지 풀어 항목마다 크기와 CRC 를 확인한다. 어긋나면 `false`.
fn verify_blocks(path: &Path, blocks: &[usize], pw: &Password, ctl: &Control) -> Result<bool> {
    let mut f = File::open(path)?;
    let ar = match Archive::read(&mut f, pw) {
        Ok(a) => a,
        Err(_) => return Ok(false),
    };
    let mut buf = vec![0u8; 256 * 1024];
    for &bi in blocks {
        if bi >= ar.blocks.len() {
            return Ok(false);
        }
        let mut ok = true;
        let dec = BlockDecoder::new(1, bi, &ar, pw, &mut f);
        let r = dec.for_each_entries(&mut |entry, reader| {
            if ctl.check().is_err() {
                return Err(io::Error::other("cancelled").into());
            }
            if !entry.has_stream() {
                return Ok(true);
            }
            let mut h = crc32fast::Hasher::new();
            let mut len = 0u64;
            loop {
                if ctl.check().is_err() {
                    return Err(io::Error::other("cancelled").into());
                }
                let got = reader.read(&mut buf)?;
                if got == 0 {
                    break;
                }
                h.update(&buf[..got]);
                len += got as u64;
                ctl.add_done(got as u64);
            }
            if len != entry.size() || (entry.has_crc && u64::from(h.finalize()) != entry.crc) {
                ok = false;
                return Ok(false);
            }
            Ok(true)
        });
        match r {
            Ok(_) => {}
            Err(e) => {
                let e = map7(e, ctl);
                if matches!(e, Error::Cancelled) {
                    return Err(e);
                }
                return Ok(false);
            }
        }
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// 남길 항목들을 풀어 임시 파일 하나에 차례로 이어 쓴다 (항목마다 파일을 만들지 않음 — 윈도우에서 파일 10만 개를
/// 만들고 다시 여는 비용이 컸다). 돌려주는 목록의 길이 순서대로 그 파일을 읽으면 된다.
#[allow(clippy::too_many_arguments)]
fn decode_kept(
    ar: &Archive,
    src: &mut File,
    bi: usize,
    drops: &[String],
    renames: &[(String, String)],
    pw: &Password,
    ctl: &Control,
    run: &TempRun,
) -> Result<(PathBuf, Vec<(ArchiveEntry, u64)>)> {
    let out_dir = run.join(format!("repack-{bi}"));
    fs::create_dir_all(&out_dir)?;
    let spill = out_dir.join("kept");
    let mut out = BufWriter::with_capacity(SPILL_BUF, File::create(&spill)?);
    let mut kept = Vec::new();
    let mut chunk = vec![0u8; 256 * 1024];
    let dec = BlockDecoder::new(1, bi, ar, pw, src);
    dec.for_each_entries(&mut |entry, reader| {
        if ctl.check().is_err() {
            return Err(io::Error::other("cancelled").into());
        }
        if is_dropped(entry.name(), drops) {
            return Ok(true);
        }
        if !entry.has_stream() {
            return Ok(true);
        }
        let mut len = 0u64;
        // 한 항목이 커도 도중에 멈출 수 있게 덩어리마다 확인하고 진행을 올린다
        loop {
            if ctl.check().is_err() {
                return Err(io::Error::other("cancelled").into());
            }
            let got = reader.read(&mut chunk)?;
            if got == 0 {
                break;
            }
            out.write_all(&chunk[..got])?;
            len += got as u64;
            ctl.add_done(got as u64);
        }
        let mut ent = entry.clone();
        ent.name = display_name(entry.name(), renames);
        kept.push((ent, len));
        Ok(true)
    })
    .map_err(|e| map7(e, ctl))?;
    out.flush()?;
    Ok((spill, kept))
}

const SPILL_BUF: usize = 1 << 20;

/// 이어 쓴 임시 파일에서 한 항목 몫(`left` 바이트)만 읽는 읽개. 모든 항목이 한 파일 핸들을 차례로 나눠 쓴다
/// (블록에 담을 때 항목을 순서대로 끝까지 읽으므로 앞 항목이 끝나야 다음 항목을 읽는다).
struct SpillSlice<'a> {
    src: std::rc::Rc<std::cell::RefCell<io::BufReader<CtlFile<'a>>>>,
    left: u64,
}

impl Read for SpillSlice<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 || buf.is_empty() {
            return Ok(0);
        }
        let want = buf.len().min(self.left.min(usize::MAX as u64) as usize);
        let got = self.src.borrow_mut().read(&mut buf[..want])?;
        if got == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "repack spill file is shorter than expected"));
        }
        self.left -= got as u64;
        Ok(got)
    }
}

fn open_spill<'a>(path: &Path, ctl: &'a Control) -> Result<std::rc::Rc<std::cell::RefCell<io::BufReader<CtlFile<'a>>>>> {
    let f = CtlFile { f: File::open(path)?, ctl };
    Ok(std::rc::Rc::new(std::cell::RefCell::new(io::BufReader::with_capacity(SPILL_BUF, f))))
}

/// 다시 담을 파일을 읽는 동안 멈춤·취소를 확인하고 진행을 올리는 읽개 (읽을 때마다 확인하므로 몇 분 걸려도 바로 멈춤)
struct CtlFile<'a> {
    f: File,
    ctl: &'a Control,
}

impl Read for CtlFile<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.ctl.check().is_err() {
            return Err(io::Error::other("cancelled"));
        }
        let n = self.f.read(buf)?;
        self.ctl.add_done(n as u64);
        Ok(n)
    }
}

fn push_kept<W: Write + Seek>(w: &mut ArchiveWriter<W>, spill: &Path, leftover: Vec<(ArchiveEntry, u64)>, ctl: &Control) -> Result<()> {
    let shared = open_spill(spill, ctl)?;
    let mut ents = Vec::new();
    let mut readers = Vec::new();
    for (e, len) in leftover {
        ents.push(e);
        readers.push(SourceReader::new(SpillSlice { src: shared.clone(), left: len }));
    }
    w.push_archive_entries(ents, readers).map_err(|e| map7(e, ctl))?;
    Ok(())
}
