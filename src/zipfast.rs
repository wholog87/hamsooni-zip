//! ZIP 넣기·빼기를 끝부분만 고쳐 빠르게 한다. 중단되면 다음 열 때 저널로 되돌린다.

use std::cell::Cell;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use std::collections::HashSet;

use zip::ZipWriter;

use crate::t;
use crate::compress::{zip_append_paths, CompressOptions};
use crate::error::{Error, Result};
use crate::model::Control;
use crate::modify::{AddChoice, AddExisting, ModifyReport, Op};
use crate::open::ArchiveListing;
use crate::secret::Secret;
use crate::tempdir::TempRoot;
use crate::undo::Hold;

/// 가운데를 당길 때 이보다 많이 옮기면 전체를 다시 쓴다.
const COMPACT_MAX: u64 = 8 * 1024 * 1024;

const MAGIC: &[u8; 4] = b"HZJ1";

thread_local! {
    static USED_FAST: Cell<bool> = const { Cell::new(false) };
    static FAIL: Cell<Fail> = const { Cell::new(Fail::None) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fail {
    None,
    BeforeAppend,
    AfterAppend,
    MidCd,
    DiskFull,
}

pub fn fail_at(kind: &str) {
    let f = match kind {
        "before_append" => Fail::BeforeAppend,
        "after_append" => Fail::AfterAppend,
        "mid_cd" => Fail::MidCd,
        "disk_full" => Fail::DiskFull,
        _ => Fail::None,
    };
    FAIL.with(|c| c.set(f));
}

pub fn used_fast() -> bool {
    USED_FAST.with(|c| c.get())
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

pub fn journal_path(archive: &Path) -> PathBuf {
    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into());
    let dir = archive.parent().filter(|p| !p.as_os_str().is_empty());
    let file = format!(".{name}.hz-zip-jnl");
    match dir {
        Some(d) => d.join(file),
        None => PathBuf::from(file),
    }
}

/// 중단된 고치기가 있으면 원본 끝부분을 되돌린다. 다른 작업이 지금 고치는 중이면 건드리지 않는다.
pub fn recover(archive: &Path) -> Result<()> {
    if !journal_path(archive).exists() {
        return Ok(());
    }
    let _lock = match crate::editlock::EditLock::acquire(archive) {
        Ok(l) => Some(l),
        Err(Error::Unsupported(_)) => return Ok(()),
        Err(_) => None,
    };
    recover_locked(archive)
}

/// 고치기 잠금을 이미 잡은 쪽에서 부른다
pub fn recover_locked(archive: &Path) -> Result<()> {
    let jp = journal_path(archive);
    if !jp.exists() {
        return Ok(());
    }
    if journal_committed(&jp)? {
        return Ok(());
    }
    if !guard_matches(archive, &jp)? {
        let _ = std::fs::remove_file(&jp);
        return Ok(());
    }
    recover_journal(archive, &jp)
}

const GUARD_MAGIC: &[u8; 4] = b"HZG1";
const GUARD_MAX: u64 = 64 * 1024;

/// 저널 앞부분(고치기가 건드리지 않는 곳)의 요약값
fn guard_sum(archive: &Path, tail_off: u64, len: u64) -> Result<Option<u64>> {
    let mut f = File::open(archive).map_err(Error::Io)?;
    if f.metadata().map_err(Error::Io)?.len() < tail_off {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(tail_off - len)).map_err(Error::Io)?;
    let mut b = vec![0u8; len as usize];
    f.read_exact(&mut b).map_err(Error::Io)?;
    Ok(Some(checksum(&b)))
}

/// 저널이 지금 이 압축 파일의 것인지 (다른 파일로 바뀌었으면 되돌리지 않음). 예전 저널은 표시가 없어 그대로 믿음
fn guard_matches(archive: &Path, jp: &Path) -> Result<bool> {
    let mut j = File::open(jp).map_err(Error::Io)?;
    let mut head = [0u8; 40];
    j.read_exact(&mut head).map_err(Error::Io)?;
    let tail_off = u64::from_le_bytes(head[16..24].try_into().unwrap());
    let tail_len = u64::from_le_bytes(head[24..32].try_into().unwrap());
    let Some(at) = tail_len.checked_add(40) else { return Ok(false) };
    j.seek(SeekFrom::Start(at)).map_err(Error::Io)?;
    let mut g = [0u8; 16];
    if j.read_exact(&mut g).is_err() || &g[0..4] != GUARD_MAGIC {
        return Ok(true);
    }
    let len = u32::from_le_bytes(g[4..8].try_into().unwrap()) as u64;
    if len > GUARD_MAX || len > tail_off {
        return Ok(false);
    }
    Ok(guard_sum(archive, tail_off, len)? == Some(u64::from_le_bytes(g[8..16].try_into().unwrap())))
}

fn journal_committed(jp: &Path) -> Result<bool> {
    let mut f = File::open(jp).map_err(Error::Io)?;
    let mut head = [0u8; 8];
    f.read_exact(&mut head).map_err(Error::Io)?;
    if &head[0..4] != MAGIC {
        return Ok(false);
    }
    Ok(u32::from_le_bytes(head[4..8].try_into().unwrap()) == 1)
}

fn commit_journal(jp: &Path) -> Result<()> {
    let mut f = OpenOptions::new().read(true).write(true).open(jp).map_err(Error::Io)?;
    f.seek(SeekFrom::Start(4)).map_err(Error::Io)?;
    f.write_all(&1u32.to_le_bytes()).map_err(Error::Io)?;
    f.sync_all().map_err(Error::Io)?;
    Ok(())
}

pub fn recover_journal(archive: &Path, jp: &Path) -> Result<()> {
    apply_journal(archive, jp)?;
    let _ = std::fs::remove_file(jp);
    Ok(())
}

fn apply_journal(archive: &Path, jp: &Path) -> Result<()> {
    let mut j = File::open(jp).map_err(Error::Io)?;
    let mut head = [0u8; 40];
    j.read_exact(&mut head).map_err(Error::Io)?;
    if &head[0..4] != MAGIC {
        return Err(Error::Format(t!("고치다 만 기록을 읽지 못했어요").into()));
    }
    let status = u32::from_le_bytes(head[4..8].try_into().unwrap());
    let orig_len = u64::from_le_bytes(head[8..16].try_into().unwrap());
    let tail_off = u64::from_le_bytes(head[16..24].try_into().unwrap());
    let tail_len = u64::from_le_bytes(head[24..32].try_into().unwrap());
    let mut want_sum = [0u8; 8];
    want_sum.copy_from_slice(&head[32..40]);
    let _ = status;
    if tail_off.checked_add(tail_len) != Some(orig_len) {
        return Err(Error::Format(t!("고치다 만 기록이 맞지 않아요").into()));
    }
    let mut tail = vec![0u8; tail_len as usize];
    j.read_exact(&mut tail).map_err(Error::Io)?;
    if checksum(&tail).to_le_bytes() != want_sum {
        return Err(Error::Format(t!("고치다 만 기록이 맞지 않아요").into()));
    }
    if !guard_matches(archive, jp)? {
        return Err(Error::Format(t!("고치다 만 기록이 맞지 않아요").into()));
    }
    let mut f = crate::safemove::retry_busy(|| OpenOptions::new().read(true).write(true).open(archive)).map_err(Error::Io)?;
    f.set_len(tail_off).map_err(Error::Io)?;
    f.seek(SeekFrom::Start(tail_off)).map_err(Error::Io)?;
    f.write_all(&tail).map_err(Error::Io)?;
    f.set_len(orig_len).map_err(Error::Io)?;
    f.sync_all().map_err(Error::Io)?;
    Ok(())
}

fn checksum(b: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn write_journal(archive: &Path, tail_off: u64, tail: &[u8]) -> Result<PathBuf> {
    let jp = journal_path(archive);
    if jp.exists() {
        if journal_committed(&jp).unwrap_or(false) {
            let keep = jp.with_file_name(format!("{}.keep-{}", jp.file_name().unwrap().to_string_lossy(), std::process::id()));
            let _ = std::fs::rename(&jp, &keep);
        } else {
            let _ = recover_journal(archive, &jp);
        }
    }
    let orig_len = tail_off + tail.len() as u64;
    let mut tmp = jp.clone();
    tmp.set_extension("hz-zip-jnl-tmp");
    let mut f = File::create(&tmp).map_err(Error::Io)?;
    let mut head = [0u8; 40];
    head[0..4].copy_from_slice(MAGIC);
    head[4..8].copy_from_slice(&0u32.to_le_bytes());
    head[8..16].copy_from_slice(&orig_len.to_le_bytes());
    head[16..24].copy_from_slice(&tail_off.to_le_bytes());
    head[24..32].copy_from_slice(&(tail.len() as u64).to_le_bytes());
    head[32..40].copy_from_slice(&checksum(tail).to_le_bytes());
    f.write_all(&head).map_err(Error::Io)?;
    f.write_all(tail).map_err(Error::Io)?;
    let glen = tail_off.min(GUARD_MAX);
    let gsum = guard_sum(archive, tail_off, glen)?.ok_or_else(|| Error::Format(t!("고치다 만 기록이 맞지 않아요").into()))?;
    f.write_all(GUARD_MAGIC).map_err(Error::Io)?;
    f.write_all(&(glen as u32).to_le_bytes()).map_err(Error::Io)?;
    f.write_all(&gsum.to_le_bytes()).map_err(Error::Io)?;
    f.sync_all().map_err(Error::Io)?;
    drop(f);
    std::fs::rename(&tmp, &jp).map_err(Error::Io)?;
    if let Some(dir) = jp.parent() {
        if let Ok(df) = File::open(dir) {
            let _ = df.sync_all();
        }
    }
    Ok(jp)
}

#[derive(Clone)]
struct CdEnt {
    raw: Vec<u8>,
    flags: u16,
    comp: u64,
    name: String,
    local_off: u64,
    local_span: u64,
}

struct Layout {
    file_len: u64,
    cd_off: u64,
    cd_size: u64,
    ents: Vec<CdEnt>,
}

fn read_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn read_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn find_eocd(buf: &[u8]) -> Option<usize> {
    if buf.len() < 22 {
        return None;
    }
    let max_back = buf.len().min(22 + 65535);
    let start = buf.len() - max_back;
    let mut i = buf.len() - 22;
    loop {
        if i < start {
            return None;
        }
        if &buf[i..i + 4] == b"PK\x05\x06" {
            let comment = read_u16(buf, i + 20) as usize;
            if i + 22 + comment == buf.len() {
                return Some(i);
            }
        }
        if i == 0 {
            return None;
        }
        i -= 1;
    }
}

fn inspect(archive: &Path) -> Result<Option<Layout>> {
    let mut f = File::open(archive).map_err(Error::Io)?;
    let file_len = f.metadata().map_err(Error::Io)?.len();
    if !(22..=0xffff_ffff).contains(&file_len) {
        return Ok(None);
    }
    let back = file_len.min(22 + 65535 + 24) as usize;
    f.seek(SeekFrom::End(-(back as i64))).map_err(Error::Io)?;
    let mut tail = vec![0u8; back];
    f.read_exact(&mut tail).map_err(Error::Io)?;
    let Some(rel) = find_eocd(&tail) else { return Ok(None) };
    let eocd = &tail[rel..];
    if read_u16(eocd, 4) != 0 || read_u16(eocd, 6) != 0 {
        return Ok(None); // 분할
    }
    let n = read_u16(eocd, 8);
    let ntot = read_u16(eocd, 10);
    let cd_size = read_u32(eocd, 12) as u64;
    let cd_off = read_u32(eocd, 16) as u64;
    let comment = read_u16(eocd, 20);
    if comment != 0 || n == 0xffff || ntot == 0xffff || cd_size == 0xffff_ffff || cd_off == 0xffff_ffff {
        return Ok(None);
    }
    if n != ntot || cd_off.checked_add(cd_size).and_then(|x| x.checked_add(22 + comment as u64)) != Some(file_len) {
        return Ok(None);
    }
    if rel >= 20 && &tail[rel - 20..rel - 16] == b"PK\x06\x07" {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(cd_off)).map_err(Error::Io)?;
    let mut cd = vec![0u8; cd_size as usize];
    f.read_exact(&mut cd).map_err(Error::Io)?;
    let mut ents = Vec::new();
    let mut p = 0usize;
    while p + 46 <= cd.len() {
        if &cd[p..p + 4] != b"PK\x01\x02" {
            return Ok(None);
        }
        let flags = read_u16(&cd, p + 8);
        let method = read_u16(&cd, p + 10);
        let comp32 = read_u32(&cd, p + 20);
        let uncomp32 = read_u32(&cd, p + 24);
        let namelen = read_u16(&cd, p + 28) as usize;
        let extralen = read_u16(&cd, p + 30) as usize;
        let commlen = read_u16(&cd, p + 32) as usize;
        let local_off = read_u32(&cd, p + 42) as u64;
        let rec = 46 + namelen + extralen + commlen;
        if p + rec > cd.len() {
            return Ok(None);
        }
        if flags & 0x0001 != 0 || flags & 0x0008 != 0 || flags & 0x0040 != 0 || flags & 0x0009 != 0 {
            return Ok(None);
        }
        if comp32 == 0xffff_ffff || uncomp32 == 0xffff_ffff || local_off == 0xffff_ffff {
            return Ok(None);
        }
        let extra = &cd[p + 46 + namelen..p + 46 + namelen + extralen];
        if has_zip64_extra(extra) {
            return Ok(None);
        }
        let _ = method;
        let name = String::from_utf8_lossy(&cd[p + 46..p + 46 + namelen]).trim_end_matches('/').to_string();
        let raw = cd[p..p + rec].to_vec();
        ents.push(CdEnt { raw, flags, comp: comp32 as u64, name, local_off, local_span: 0 });
        p += rec;
    }
    if p != cd.len() || ents.len() != n as usize {
        return Ok(None);
    }
    for e in &mut ents {
        f.seek(SeekFrom::Start(e.local_off)).map_err(Error::Io)?;
        let mut lh = [0u8; 30];
        if f.read_exact(&mut lh).is_err() || &lh[0..4] != b"PK\x03\x04" {
            return Ok(None);
        }
        let lflags = read_u16(&lh, 6);
        if lflags & 0x0008 != 0 || lflags & 0x0001 != 0 {
            return Ok(None);
        }
        let namelen = read_u16(&lh, 26) as u64;
        let extralen = read_u16(&lh, 28) as u64;
        let mut lextra = vec![0u8; extralen as usize];
        let mut lname = vec![0u8; namelen as usize];
        if f.read_exact(&mut lname).is_err() || f.read_exact(&mut lextra).is_err() {
            return Ok(None);
        }
        if has_zip64_extra(&lextra) {
            return Ok(None);
        }
        e.local_span = 30 + namelen + extralen + e.comp;
        if e.local_off.checked_add(e.local_span).is_none_or(|end| end > cd_off) {
            return Ok(None);
        }
    }
    let mut spans: Vec<(u64, u64)> = ents.iter().map(|e| (e.local_off, e.local_span)).collect();
    spans.sort_by_key(|s| s.0);
    for i in 1..spans.len() {
        if spans[i].0 < spans[i - 1].0 + spans[i - 1].1 {
            return Ok(None);
        }
    }
    Ok(Some(Layout { file_len, cd_off, cd_size, ents }))
}

fn has_zip64_extra(extra: &[u8]) -> bool {
    let mut i = 0;
    while i + 4 <= extra.len() {
        let tag = read_u16(extra, i);
        let sz = read_u16(extra, i + 2) as usize;
        if i + 4 + sz > extra.len() {
            return true;
        }
        if tag == 0x0001 {
            return true;
        }
        i += 4 + sz;
    }
    false
}

fn set_local_off(raw: &mut [u8], off: u32) {
    raw[42..46].copy_from_slice(&off.to_le_bytes());
}

/// 빠른 길이 가능하면 `Some`, 아니면 전체를 다시 쓰도록 `None`.
pub fn try_modify(
    l: &ArchiveListing,
    op: &Op,
    password: Option<&Secret>,
    copts: &CompressOptions,
    ctl: &Control,
    tmp: &TempRoot,
) -> Result<Option<ModifyReport>> {
    USED_FAST.with(|c| c.set(false));
    if !matches!(op, Op::Add { .. } | Op::Delete { .. }) {
        return Ok(None);
    }
    let Some(layout) = inspect(&l.path)? else { return Ok(None) };
    match op {
        Op::Add { inputs, prefix, existing } => try_add(l, &layout, inputs, prefix, existing, password, copts, ctl, tmp),
        Op::Delete { paths } => try_delete(l, &layout, paths, ctl),
        _ => Ok(None),
    }
}

fn try_add(
    l: &ArchiveListing,
    layout: &Layout,
    inputs: &[PathBuf],
    prefix: &str,
    existing: &AddExisting,
    password: Option<&Secret>,
    copts: &CompressOptions,
    ctl: &Control,
    tmp: &TempRoot,
) -> Result<Option<ModifyReport>> {
    if inputs.is_empty() {
        return Ok(None);
    }
    if password.is_some() {
        return Ok(None);
    }
    if copts.clean_info.any() {
        return Ok(None);
    }
    let archive = &l.path;
    let adds = crate::modify::add_names(inputs, prefix, copts, ctl)?;
    let ex: Vec<(String, bool)> = l.entries.iter().map(|e| (e.path.clone(), e.kind == crate::model::EntryKind::Dir)).collect();
    crate::modify::add_clashes(&ex, &adds)?;
    let name_map = crate::modify::plan_add_names(&ex, &adds, existing);

    let mut drop_names: HashSet<String> = HashSet::new();
    let mut rep = ModifyReport::default();
    let mut kept: Vec<CdEnt> = Vec::new();
    for e in &layout.ents {
        let lc = e.name.to_lowercase();
        let is_file_clash = adds.iter().any(|(n, is_dir)| !*is_dir && n.trim_end_matches('/').eq_ignore_ascii_case(&e.name));
        if is_file_clash && existing.choice(&lc) == AddChoice::Replace && !name_map.contains_key(&lc) {
            drop_names.insert(lc);
            rep.replaced += 1;
            continue;
        }
        kept.push(CdEnt { raw: e.raw.clone(), flags: e.flags, comp: e.comp, name: e.name.clone(), local_off: e.local_off, local_span: e.local_span });
    }
    let adding_any = adds.iter().any(|(n, is_dir)| {
        *is_dir || !name_map.get(&n.trim_end_matches('/').to_lowercase()).is_some_and(|s| s.is_empty())
    });
    if !adding_any && drop_names.is_empty() {
        return Ok(Some(rep));
    }

    let run = tmp.new_run()?;
    let mut buf = std::io::Cursor::new(Vec::new());
    let existing_names: Vec<String> = kept.iter().map(|e| e.name.clone()).collect();
    let (f_add, d_add, sk, _patches, tally, lk) = {
        let mut zw = ZipWriter::new(&mut buf);
        let r = zip_append_paths(
            &mut zw,
            inputs,
            prefix,
            copts,
            None,
            ctl,
            &existing_names,
            run.path(),
            false,
            Some(&name_map),
        )?;
        zw.finish()?;
        r
    };
    let bytes = buf.into_inner();
    let Some(part) = inspect_bytes(&bytes) else { return Ok(None) };
    if part.cd_off + part.cd_size + 22 != bytes.len() as u64 {
        return Ok(None);
    }
    let new_locals = &bytes[..part.cd_off as usize];
    let dest = layout.cd_off;
    let new_end = dest + new_locals.len() as u64;
    let mut new_ents = part.ents;
    for e in &mut new_ents {
        let off = dest + e.local_off;
        if off > 0xffff_ffff {
            return Ok(None);
        }
        set_local_off(&mut e.raw, off as u32);
        e.local_off = off;
    }
    let mut all = kept;
    all.extend(new_ents);
    if all.len() > 0xffff {
        return Ok(None);
    }
    let new_cd = all.iter().flat_map(|e| e.raw.iter().copied()).collect::<Vec<_>>();
    let new_cd_off = new_end;
    let new_len = new_cd_off + new_cd.len() as u64 + 22;
    if new_len > 0xffff_ffff {
        return Ok(None);
    }

    if take_fail(Fail::BeforeAppend) {
        return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
    }
    if take_fail(Fail::DiskFull) {
        return Err(Error::NoSpace { need: new_len, free: 0 });
    }

    let mut src = File::open(archive).map_err(Error::Io)?;
    src.seek(SeekFrom::Start(layout.cd_off)).map_err(Error::Io)?;
    let mut old_tail = vec![0u8; (layout.file_len - layout.cd_off) as usize];
    src.read_exact(&mut old_tail).map_err(Error::Io)?;
    drop(src);
    let jp = write_journal(archive, layout.cd_off, &old_tail)?;

    let result = (|| -> Result<()> {
        let mut f = crate::safemove::retry_busy(|| OpenOptions::new().read(true).write(true).open(archive)).map_err(Error::Io)?;
        f.seek(SeekFrom::Start(dest)).map_err(Error::Io)?;
        f.write_all(new_locals).map_err(Error::Io)?;
        if take_fail(Fail::AfterAppend) {
            return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
        }
        if take_fail(Fail::MidCd) {
            let half = (new_cd.len() / 2).max(1);
            f.write_all(&new_cd[..half]).map_err(Error::Io)?;
            return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
        }
        f.write_all(&new_cd).map_err(Error::Io)?;
        write_eocd(&mut f, all.len() as u16, new_cd.len() as u32, new_cd_off as u32)?;
        f.set_len(new_len).map_err(Error::Io)?;
        f.sync_all().map_err(Error::Io)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = apply_journal(archive, &jp);
        let _ = std::fs::remove_file(&jp);
        return Err(e);
    }
    if let Err(e) = commit_journal(&jp) {
        let _ = apply_journal(archive, &jp);
        let _ = std::fs::remove_file(&jp);
        return Err(e);
    }

    USED_FAST.with(|c| c.set(true));
    rep.added_files = f_add;
    rep.added_dirs = d_add;
    rep.skipped = sk;
    rep.locked = lk;
    rep.clean = tally;
    rep.bytes_out = new_len;
    rep.undo = Some(Hold::from_journal(archive, jp));
    Ok(Some(rep))
}

fn write_eocd(f: &mut File, n: u16, cd_size: u32, cd_off: u32) -> Result<()> {
    let mut e = [0u8; 22];
    e[0..4].copy_from_slice(b"PK\x05\x06");
    e[8..10].copy_from_slice(&n.to_le_bytes());
    e[10..12].copy_from_slice(&n.to_le_bytes());
    e[12..16].copy_from_slice(&cd_size.to_le_bytes());
    e[16..20].copy_from_slice(&cd_off.to_le_bytes());
    f.write_all(&e).map_err(Error::Io)
}

fn inspect_bytes(bytes: &[u8]) -> Option<Layout> {
    let file_len = bytes.len() as u64;
    let rel = find_eocd(bytes)?;
    let eocd = &bytes[rel..];
    let n = read_u16(eocd, 8);
    let cd_size = read_u32(eocd, 12) as u64;
    let cd_off = read_u32(eocd, 16) as u64;
    if read_u16(eocd, 20) != 0 {
        return None;
    }
    let cd = bytes.get(cd_off as usize..(cd_off + cd_size) as usize)?;
    let mut ents = Vec::new();
    let mut p = 0usize;
    while p + 46 <= cd.len() {
        if &cd[p..p + 4] != b"PK\x01\x02" {
            return None;
        }
        let namelen = read_u16(cd, p + 28) as usize;
        let extralen = read_u16(cd, p + 30) as usize;
        let commlen = read_u16(cd, p + 32) as usize;
        let rec = 46 + namelen + extralen + commlen;
        if p + rec > cd.len() {
            return None;
        }
        let local_off = read_u32(cd, p + 42) as u64;
        let name = String::from_utf8_lossy(&cd[p + 46..p + 46 + namelen]).trim_end_matches('/').to_string();
        ents.push(CdEnt {
            raw: cd[p..p + rec].to_vec(),
            flags: read_u16(cd, p + 8),
            comp: read_u32(cd, p + 20) as u64,
            name,
            local_off,
            local_span: 0,
        });
        p += rec;
    }
    if ents.len() != n as usize {
        return None;
    }
    Some(Layout { file_len, cd_off, cd_size, ents })
}

fn try_delete(l: &ArchiveListing, layout: &Layout, paths: &[String], ctl: &Control) -> Result<Option<ModifyReport>> {
    ctl.check()?;
    let sel: Vec<String> = paths.iter().map(|s| s.trim_matches('/').to_string()).filter(|s| !s.is_empty()).collect();
    if sel.is_empty() {
        return Ok(None);
    }
    let matches = |name: &str| {
        sel.iter().any(|p| name == p || (name.len() > p.len() && name.starts_with(p) && name.as_bytes()[p.len()] == b'/'))
    };
    let mut kept = Vec::new();
    let mut removed = 0u64;
    let mut drop_ents = Vec::new();
    for e in &layout.ents {
        if matches(&e.name) {
            removed += 1;
            drop_ents.push(e);
        } else {
            kept.push(e);
        }
    }
    if removed == 0 {
        return Err(Error::Format(t!("지울 항목을 압축 파일에서 찾지 못했어요").into()));
    }
    if kept.is_empty() {
        return Err(Error::Unsupported(t!("모든 항목을 지우면 빈 압축 파일이 돼요. 파일 자체를 지워 주세요").into()));
    }
    let mut kept_s = kept.clone();
    kept_s.sort_by_key(|e| e.local_off);
    let mut drop_s = drop_ents.clone();
    drop_s.sort_by_key(|e| e.local_off);
    let last_kept_end = kept_s.iter().map(|e| e.local_off + e.local_span).max().unwrap_or(0);
    let trailing = drop_s.iter().all(|e| e.local_off >= last_kept_end);
    let archive = &l.path;

    if trailing {
        let new_cd_off = last_kept_end;
        let new_cd: Vec<u8> = kept.iter().flat_map(|e| e.raw.iter().copied()).collect();
        let new_len = new_cd_off + new_cd.len() as u64 + 22;
        // 분모는 꼬리를 읽기 전에 정한다 (읽는 동안에도 막대가 분모를 알도록)
        ctl.set_total((layout.file_len - new_cd_off) + new_cd.len() as u64 + 22);
        let mut src = File::open(archive).map_err(Error::Io)?;
        src.seek(SeekFrom::Start(new_cd_off)).map_err(Error::Io)?;
        let mut old_tail = vec![0u8; (layout.file_len - new_cd_off) as usize];
        src.read_exact(&mut old_tail).map_err(Error::Io)?;
        drop(src);
        if take_fail(Fail::BeforeAppend) {
            return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
        }
        let jp = write_journal(archive, new_cd_off, &old_tail)?;
        ctl.add_done(old_tail.len() as u64);
        let result = (|| -> Result<()> {
            let mut f = crate::safemove::retry_busy(|| OpenOptions::new().read(true).write(true).open(archive)).map_err(Error::Io)?;
            f.set_len(new_cd_off).map_err(Error::Io)?;
            if take_fail(Fail::AfterAppend) {
                return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
            }
            f.seek(SeekFrom::Start(new_cd_off)).map_err(Error::Io)?;
            if take_fail(Fail::MidCd) {
                let half = (new_cd.len() / 2).max(1);
                f.write_all(&new_cd[..half]).map_err(Error::Io)?;
                return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
            }
            f.write_all(&new_cd).map_err(Error::Io)?;
            write_eocd(&mut f, kept.len() as u16, new_cd.len() as u32, new_cd_off as u32)?;
            f.set_len(new_len).map_err(Error::Io)?;
            f.sync_all().map_err(Error::Io)?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = apply_journal(archive, &jp);
            let _ = std::fs::remove_file(&jp);
            return Err(e);
        }
        if let Err(e) = commit_journal(&jp) {
            let _ = apply_journal(archive, &jp);
            let _ = std::fs::remove_file(&jp);
            return Err(e);
        }
        USED_FAST.with(|c| c.set(true));
        ctl.add_done(new_cd.len() as u64 + 22);
        let mut rep = ModifyReport { removed, bytes_out: new_len, ..Default::default() };
        rep.undo = Some(Hold::from_journal(archive, jp));
        return Ok(Some(rep));
    }

    let hole_start = drop_s.iter().map(|e| e.local_off).min().unwrap();
    let after: Vec<&CdEnt> = kept_s.iter().copied().filter(|e| e.local_off > hole_start).collect();
    let bytes_to_shift: u64 = after.iter().map(|e| e.local_span).sum();
    if bytes_to_shift > COMPACT_MAX {
        return Ok(None);
    }
    let first_after = after.iter().map(|e| e.local_off).min().unwrap_or(layout.cd_off);
    let journal_off = hole_start;
    // 분모는 꼬리를 읽기 전에 정한다 (새 목차 길이는 항목 기록 길이의 합과 같다)
    let kept_cd_len: u64 = kept.iter().map(|e| e.raw.len() as u64).sum();
    ctl.set_total((layout.file_len - journal_off) + bytes_to_shift + kept_cd_len + 22);
    let mut src = File::open(archive).map_err(Error::Io)?;
    src.seek(SeekFrom::Start(journal_off)).map_err(Error::Io)?;
    let mut old_tail = vec![0u8; (layout.file_len - journal_off) as usize];
    src.read_exact(&mut old_tail).map_err(Error::Io)?;
    drop(src);

    let mut cursor = hole_start;
    let mut moved: Vec<(u64, u64, u64)> = Vec::new(); // old_off, span, new_off
    for e in &after {
        moved.push((e.local_off, e.local_span, cursor));
        cursor += e.local_span;
    }
    let new_cd_off = cursor;
    let mut new_raws: Vec<Vec<u8>> = Vec::new();
    for e in &kept {
        let mut raw = e.raw.clone();
        if let Some((_, _, new_off)) = moved.iter().find(|(o, _, _)| *o == e.local_off) {
            if *new_off > 0xffff_ffff {
                return Ok(None);
            }
            set_local_off(&mut raw, *new_off as u32);
        }
        new_raws.push(raw);
    }
    let new_cd: Vec<u8> = new_raws.iter().flat_map(|r| r.iter().copied()).collect();
    let new_len = new_cd_off + new_cd.len() as u64 + 22;

    if take_fail(Fail::BeforeAppend) {
        return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
    }
    let jp = write_journal(archive, journal_off, &old_tail)?;
    ctl.add_done(old_tail.len() as u64);
    let result = (|| -> Result<()> {
        let mut f = crate::safemove::retry_busy(|| OpenOptions::new().read(true).write(true).open(archive)).map_err(Error::Io)?;
        let mut blob = vec![0u8; (layout.cd_off - first_after) as usize];
        f.seek(SeekFrom::Start(first_after)).map_err(Error::Io)?;
        f.read_exact(&mut blob).map_err(Error::Io)?;
        let mut out_cur = hole_start;
        let mut sorted_moved = moved.clone();
        sorted_moved.sort_by_key(|m| m.0);
        for (old_off, span, new_off) in &sorted_moved {
            let s = (*old_off - first_after) as usize;
            let e = s + *span as usize;
            if *new_off != out_cur {
                return Err(Error::Format(t!("ZIP 파일 안쪽 정보가 맞지 않아요").into()));
            }
            f.seek(SeekFrom::Start(*new_off)).map_err(Error::Io)?;
            f.write_all(&blob[s..e]).map_err(Error::Io)?;
            out_cur += *span;
            ctl.add_done(*span);
        }
        if take_fail(Fail::AfterAppend) {
            return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
        }
        f.seek(SeekFrom::Start(new_cd_off)).map_err(Error::Io)?;
        if take_fail(Fail::MidCd) {
            let half = (new_cd.len() / 2).max(1);
            f.write_all(&new_cd[..half]).map_err(Error::Io)?;
            return Err(Error::Format("시험: 고치기를 멈췄어요".into()));
        }
        f.write_all(&new_cd).map_err(Error::Io)?;
        write_eocd(&mut f, kept.len() as u16, new_cd.len() as u32, new_cd_off as u32)?;
        f.set_len(new_len).map_err(Error::Io)?;
        f.sync_all().map_err(Error::Io)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = apply_journal(archive, &jp);
        let _ = std::fs::remove_file(&jp);
        return Err(e);
    }
    if let Err(e) = commit_journal(&jp) {
        let _ = apply_journal(archive, &jp);
        let _ = std::fs::remove_file(&jp);
        return Err(e);
    }
    USED_FAST.with(|c| c.set(true));
    ctl.add_done(new_cd.len() as u64 + 22);
    let mut rep = ModifyReport { removed, bytes_out: new_len, ..Default::default() };
    rep.undo = Some(Hold::from_journal(archive, jp));
    Ok(Some(rep))
}
