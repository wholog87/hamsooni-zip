//! plan2 2: 두 압축 파일 비교 — 목록(경로·크기·CRC)만으로 왼쪽에만·오른쪽에만·내용이 달라요·같아요로 나눈다.
//! 경로는 NFC·대소문자 무시·`\`→`/` 로 맞춘다. 이름이 바뀐 것은 짐작하지 않는다.
//! [내용까지 확인]은 확인 못 한 항목만 메모리에서 풀어 SHA-256 을 비교한다(디스크에 쓰지 않음, 암호는 저장하지 않음).
use crate::error::{Error, Result};
use crate::extract::{extract_listing, ExtractOptions, TapSink};
use crate::model::{Control, EntryInfo, EntryKind, Stamp, SIZE_UNKNOWN};
use crate::open::ArchiveListing;
use crate::secret::Secret;
use crate::tempdir::TempRoot;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use unicode_normalization::UnicodeNormalization;

/// 한쪽 최대 항목 수
pub const MAX_ENTRIES: usize = 500_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    LeftOnly,
    RightOnly,
    /// 크기나 검사값이 다름
    Differs,
    /// 크기는 같지만 한쪽에 검사값이 없어 내용은 확인 못 함
    Unknown,
    /// 내용은 같고 날짜만 다름
    DateOnly,
    Same,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub path: String,
    pub size: u64,
    pub modified: Option<Stamp>,
    pub crc: Option<u32>,
    pub encrypted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub left: Option<Side>,
    pub right: Option<Side>,
    pub status: Status,
}

impl Item {
    /// 보여 줄 경로 (왼쪽 이름 먼저)
    pub fn path(&self) -> &str {
        self.left.as_ref().or(self.right.as_ref()).map_or("", |s| s.path.as_str())
    }
}

/// 비교 열쇠: NFC · 소문자 · `\` → `/` · 앞뒤 `/` 없음
pub fn key(path: &str) -> String {
    let p: String = path.replace('\\', "/").nfc().flat_map(char::to_lowercase).collect();
    p.trim_matches('/').to_string()
}

fn side(e: &EntryInfo) -> Side {
    Side { path: e.path.clone(), size: e.size, modified: e.modified, crc: e.crc32, encrypted: e.encrypted }
}

/// 초 단위로 같은지 (ZIP 옛 날짜는 2초 단위라 2초까지는 같게 봄)
fn same_time(a: Option<Stamp>, b: Option<Stamp>) -> bool {
    match (a.as_ref().and_then(crate::platform::stamp_to_system_time), b.as_ref().and_then(crate::platform::stamp_to_system_time)) {
        (Some(x), Some(y)) => {
            let d = if x > y { x.duration_since(y) } else { y.duration_since(x) };
            d.map(|d| d.as_secs() <= 2).unwrap_or(true)
        }
        _ => true, // 한쪽이라도 모르면 날짜는 따지지 않음
    }
}

fn judge(l: &Side, r: &Side) -> Status {
    if l.size == SIZE_UNKNOWN || r.size == SIZE_UNKNOWN {
        return Status::Unknown;
    }
    if l.size != r.size {
        return Status::Differs;
    }
    match (l.crc, r.crc) {
        (Some(a), Some(b)) if a == b => {
            if same_time(l.modified, r.modified) {
                Status::Same
            } else {
                Status::DateOnly
            }
        }
        (Some(_), Some(_)) => Status::Differs,
        _ => Status::Unknown,
    }
}

fn files(v: &[EntryInfo]) -> impl Iterator<Item = &EntryInfo> {
    v.iter().filter(|e| e.kind == EntryKind::File && !crate::extract::is_mac_junk(&e.path))
}

/// 목록 둘을 비교. 한쪽이라도 50만 개를 넘으면 Err
pub fn compare(a: &[EntryInfo], b: &[EntryInfo]) -> Result<Vec<Item>> {
    if files(a).count() > MAX_ENTRIES || files(b).count() > MAX_ENTRIES {
        return Err(Error::Format(crate::t!("항목이 50만 개가 넘어서 비교하지 않았어요").into()));
    }
    let mut right: HashMap<String, Side> = HashMap::new();
    let mut order_r: Vec<String> = Vec::new();
    for e in files(b) {
        let k = key(&e.path);
        if let std::collections::hash_map::Entry::Vacant(v) = right.entry(k.clone()) {
            order_r.push(k);
            v.insert(side(e));
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for e in files(a) {
        let k = key(&e.path);
        if !seen.insert(k.clone()) {
            continue; // 같은 열쇠가 또 있으면 처음 것만
        }
        let l = side(e);
        match right.remove(&k) {
            Some(r) => out.push(Item { status: judge(&l, &r), left: Some(l), right: Some(r) }),
            None => out.push(Item { left: Some(l), right: None, status: Status::LeftOnly }),
        }
    }
    for k in order_r {
        if let Some(r) = right.remove(&k) {
            out.push(Item { left: None, right: Some(r), status: Status::RightOnly });
        }
    }
    out.sort_by(|x, y| x.status.cmp(&y.status).then_with(|| key(x.path()).cmp(&key(y.path()))));
    Ok(out)
}

/// 항목별 SHA-256 을 모으는 받개
#[derive(Debug, Default)]
pub(crate) struct Hashes {
    /// 풀고 있는 항목의 해시기. 여러 일꾼이 동시에 불러도 한 자물쇠에 몰리지 않게 이름으로 나눠 둠
    run: [Mutex<HashMap<String, Sha256>>; RUN_SHARDS],
    pub(crate) done: Mutex<HashMap<String, [u8; 32]>>,
    /// 지금까지 푼 바이트 (진행·남은 시간 표시용)
    pub(crate) bytes: Option<std::sync::Arc<std::sync::atomic::AtomicU64>>,
}

const RUN_SHARDS: usize = 16;

impl Hashes {
    fn shard(&self, name: &str) -> &Mutex<HashMap<String, Sha256>> {
        // FNV-1a: 이름이 같으면 항상 같은 칸
        let mut h: u32 = 0x811c_9dc5;
        for b in name.bytes() {
            h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
        }
        &self.run[h as usize % RUN_SHARDS]
    }
}

impl TapSink for Hashes {
    fn begin(&self, name: &str, _size: u64) {
        self.shard(name).lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), Sha256::new());
    }
    fn data(&self, name: &str, data: &[u8]) -> Result<()> {
        if let Some(b) = &self.bytes {
            b.fetch_add(data.len() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(h) = self.shard(name).lock().unwrap_or_else(|e| e.into_inner()).get_mut(name) {
            h.update(data);
        }
        Ok(())
    }
    fn end(&self, name: &str) -> Result<()> {
        if let Some(h) = self.shard(name).lock().unwrap_or_else(|e| e.into_inner()).remove(name) {
            self.done.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), h.finalize().into());
        }
        Ok(())
    }
    fn parallel_ok(&self) -> bool {
        true
    }
}

fn hash_entries_with(l: &ArchiveListing, names: &[String], pw: Option<&Secret>, ctl: &Control, tmp: &TempRoot, bytes: Option<&DeepProgress>) -> Result<HashMap<String, [u8; 32]>> {
    if names.is_empty() {
        return Ok(HashMap::new());
    }
    let tap = std::sync::Arc::new(Hashes { bytes: bytes.map(|p| p.done.clone()), ..Default::default() });
    let mut opts = ExtractOptions { test_only: true, select: Some(names.to_vec()), password: pw.cloned(), tap: Some(tap.clone()), ..Default::default() };
    opts.limits.allow_big = true;
    opts.limits.allow_ratio = true;
    opts.limits.allow_many = true;
    extract_listing(l, &std::env::temp_dir(), &opts, ctl, tmp)?;
    let done = std::mem::take(&mut *tap.done.lock().unwrap_or_else(|e| e.into_inner()));
    Ok(done)
}

/// [내용까지 확인]: 확인 못 한 항목을 양쪽에서 풀어 비교하고 상태를 고친다. 고친 개수
pub fn deep_check(items: &mut [Item], left: &ArchiveListing, right: &ArchiveListing, pw: Option<&Secret>, ctl: &Control, tmp: &TempRoot) -> Result<usize> {
    deep_check_with(items, left, right, pw, ctl, tmp, None)
}

/// [내용까지 확인] 진행 (풀어 본 바이트 / 풀 바이트, 둘 다 합친 값)
#[derive(Clone, Debug, Default)]
pub struct DeepProgress {
    pub done: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub total: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

/// `deep_check` + 진행 숫자
pub fn deep_check_with(items: &mut [Item], left: &ArchiveListing, right: &ArchiveListing, pw: Option<&Secret>, ctl: &Control, tmp: &TempRoot, prog: Option<&DeepProgress>) -> Result<usize> {
    let todo: Vec<usize> = (0..items.len()).filter(|i| items[*i].status == Status::Unknown).collect();
    let ln: Vec<String> = todo.iter().filter_map(|i| items[*i].left.as_ref().map(|s| s.path.clone())).collect();
    let rn: Vec<String> = todo.iter().filter_map(|i| items[*i].right.as_ref().map(|s| s.path.clone())).collect();
    if let Some(p) = prog {
        let size = |s: &Option<Side>| s.as_ref().map(|s| s.size).filter(|n| *n != SIZE_UNKNOWN).unwrap_or(0);
        let total: u64 = todo.iter().map(|i| size(&items[*i].left) + size(&items[*i].right)).sum();
        p.total.store(total, std::sync::atomic::Ordering::Relaxed);
    }
    let lh = hash_entries_with(left, &ln, pw, ctl, tmp, prog)?;
    let rh = hash_entries_with(right, &rn, pw, ctl, tmp, prog)?;
    let mut n = 0;
    for i in todo {
        let it = &mut items[i];
        let (Some(l), Some(r)) = (&it.left, &it.right) else { continue };
        let (Some(a), Some(b)) = (lh.get(&l.path), rh.get(&r.path)) else { continue };
        it.status = if a != b {
            Status::Differs
        } else if same_time(l.modified, r.modified) {
            Status::Same
        } else {
            Status::DateOnly
        };
        n += 1;
    }
    items.sort_by(|x, y| x.status.cmp(&y.status).then_with(|| key(x.path()).cmp(&key(y.path()))));
    Ok(n)
}

/// [결과 저장] 글 (UTF-8 BOM, 탭으로 나눔). 압축 파일 이름만 쓰고 전체 경로는 쓰지 않음
pub fn report_text(items: &[Item], left_name: &str, right_name: &str) -> String {
    let mut s = String::from("\u{FEFF}");
    s.push_str(&format!("{}\t{left_name}\n{}\t{right_name}\n\n", crate::t!("왼쪽"), crate::t!("오른쪽")));
    s.push_str(&format!("{}\t{}\t{}\t{}\n", crate::t!("상태"), crate::t!("경로"), crate::t!("왼쪽 크기"), crate::t!("오른쪽 크기")));
    let sz = |s: &Option<Side>| s.as_ref().map(|s| if s.size == SIZE_UNKNOWN { "?".to_string() } else { s.size.to_string() }).unwrap_or_default();
    for it in items {
        s.push_str(&format!("{}\t{}\t{}\t{}\n", status_text(it.status), it.path().replace(['\t', '\n', '\r'], " "), sz(&it.left), sz(&it.right)));
    }
    s
}

pub fn status_text(s: Status) -> &'static str {
    match s {
        Status::LeftOnly => crate::t!("왼쪽에만"),
        Status::RightOnly => crate::t!("오른쪽에만"),
        Status::Differs => crate::t!("내용이 달라요"),
        Status::Unknown => crate::t!("크기는 같아요 (내용은 확인 못 함)"),
        Status::DateOnly => crate::t!("날짜만 달라요"),
        Status::Same => crate::t!("같아요"),
    }
}
