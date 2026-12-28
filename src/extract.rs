//! 안전한 압축 풀기 + 자동 폴더 풀기.
//!

//! 흐름: (1) 목록만 읽어 사전 검사(경로·한도·충돌) → (2) 전용 임시 폴더에 풀기(실제 쓴 바이트를 스트리밍으로 계속 검사)
//!       → (3) 다 성공했을 때만 목적지로 이동(rename, 다른 드라이브면 복사) → (4) Mark-of-the-Web 전파 → (5) 임시 폴더 삭제(RAII).
//! 어느 단계에서든 실패/취소되면 임시 폴더와 이미 옮긴 항목까지 모두 지운다.

use crate::t;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc::{self, SyncSender}, Arc, Mutex};
use std::thread::JoinHandle;

use crate::error::{Ask, Error, Result};
use crate::limits::Limits;
use crate::model::{ArchiveKind, Control, EntryKind, SkipNote, Stamp, Step, SIZE_UNKNOWN};
use crate::prof::{self, Stage};
use crate::open::{normalize_name, ArchiveListing};
use crate::secret::Secret;
use crate::pathsafe::{check_path, PathVerdict};
use crate::platform;
use crate::tempdir::TempRoot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 최상위 항목이 2개 이상이면 압축 파일 이름의 새 폴더에, 1개면 그 자리에 그대로 풀기
    Smart,
    /// 항상 압축 파일 이름의 새 폴더에 풀기
    AlwaysFolder,
    /// 고른 항목을 대상 폴더에 그대로 놓기 (새 폴더로 감싸지 않음, 이름이 겹치면 `이름 (2)`) — 드래그 풀기·선택 풀기용
    Direct,
    /// 고른 기존 폴더에 합쳐 풀기. 같은 이름 파일은 `ExtractOptions::merge` 에 정한 대로 (정하지 않았으면 `Error::Conflicts`)
    Merge,
}

/// 같은 이름 파일이 이미 있을 때 할 일
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolve {
    /// 원래 파일은 휴지통으로 보내고 새 파일을 놓기
    Overwrite,
    /// 원래 파일을 그대로 두고 새 파일은 풀지 않기
    Skip,
    /// 둘 다 두기: 새 파일을 '이름 (2)' 로
    KeepBoth,
}

#[derive(Clone, Debug, Default)]
pub struct MergeChoices {
    /// 대상 폴더 기준 '/' 경로 → 할 일
    pub each: HashMap<String, Resolve>,
    /// 따로 정하지 않은 것 모두 ('모두 적용')
    pub all: Option<Resolve>,
}

impl MergeChoices {
    fn get(&self, rel: &str) -> Option<Resolve> {
        self.each.get(rel).copied().or(self.all)
    }
}

#[derive(Clone, Debug)]
pub struct ExtractOptions {
    pub limits: Limits,
    pub mode: Mode,
    /// 암호 (필요할 때만). 메모리에만 두고 버려질 때 지운다.
    pub password: Option<Secret>,
    /// 일부만 풀기: 압축 파일 안의 전체 경로('/' 구분, 폴더면 그 아래 전부). 없으면 전부.
    pub select: Option<Vec<String>>,
    /// 검사만(압축 파일 무결성 시험): 풀면서 CRC·복호화·한도 검사를 하되 디스크에는 아무것도 쓰지 않음
    pub test_only: bool,
    /// 손상된 항목(검사값 불일치·잘림)은 빼고 나머지만 풀기 — 사용자가 '손상된 파일만 빼고 풀기'를 골랐을 때
    pub skip_damaged: bool,
    /// Mode::Merge 에서 같은 이름 파일을 어떻게 할지
    pub merge: MergeChoices,
    /// 미리 보기: `test_only` 와 함께 쓰면 풀린 내용을 디스크 대신 이 메모리 버퍼에 담는다
    pub capture: Option<Capture>,
    /// plan2 2·xx: `test_only` 와 함께 쓰면 풀린 내용을 항목마다 이 받개로 흘려보낸다 (디스크에 쓰지 않음, 비교 해시·백신 검사용)
    pub tap: Option<Tap>,
}

/// 풀린 내용을 항목별로 받는 쪽. 여러 일꾼(7z 블록 병렬)이 동시에 부를 수 있어서 항목 이름이 함께 온다
pub trait TapSink: Send + Sync + std::fmt::Debug {
    /// 항목 시작 (크기는 모르면 SIZE_UNKNOWN)
    fn begin(&self, name: &str, size: u64);
    /// 풀린 조각. 오류를 돌려주면 풀기를 멈춘다
    fn data(&self, name: &str, data: &[u8]) -> Result<()>;
    /// 항목 끝 (검사값 확인을 마친 뒤)
    fn end(&self, name: &str) -> Result<()>;
    /// ZIP 을 여러 일꾼으로 풀 때도 받을 수 있는지 (항목 이름이 서로 다르면 항목별로 따로 쌓아 순서와 상관없음). 기본은 아니오
    fn parallel_ok(&self) -> bool {
        false
    }
}
pub type Tap = std::sync::Arc<dyn TapSink>;

/// 미리 보기용 메모리 버퍼 (여러 일꾼이 함께 쓸 수 있게)
pub type Capture = std::sync::Arc<std::sync::Mutex<Vec<u8>>>;

impl Default for ExtractOptions {
    fn default() -> Self {
        ExtractOptions { limits: Limits::default(), mode: Mode::Smart, password: None, select: None, test_only: false, skip_damaged: false, merge: MergeChoices::default(), capture: None, tap: None }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExtractReport {
    /// 실제로 만들어진 최상위 경로들
    pub placed: Vec<PathBuf>,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub skipped: Vec<SkipNote>,
    /// 윈도우에서 쓸 수 없는 이름을 안전하게 바꾼 항목 수
    pub renamed: u64,
    /// Mark-of-the-Web 을 실제로 붙인 파일이 하나라도 있는지 (시도만으로는 참이 되지 않음)
    pub motw_applied: bool,
    /// 원본에 표시가 있었는데 붙이지 못한 파일 수
    pub motw_failed: u64,
    /// 풀어 놓은 드라이브가 대체 스트림을 못 담음 (FAT32·exFAT 등) — 원본에 표시가 있었을 때만 참
    pub motw_no_streams: bool,
    /// 약한 암호(ZipCrypto 등)로 암호화된 항목을 풀었는지 (경고 표시용)
    pub weak_crypto: bool,
    /// 손상돼서 빼고 푼 항목들 (압축 파일 안의 경로)
    pub damaged: Vec<String>,
    /// 대소문자만 다른 같은 이름이라 '이름 (2)' 로 바꿔 푼 항목들 (원래 경로, 새 이름)
    pub case_renamed: Vec<(String, String)>,
    /// 합쳐 풀기: 원래 파일을 휴지통으로 보내고 바꾼 수 / 그대로 둬서 건너뛴 수 / 둘 다 두려고 이름을 바꾼 수
    pub overwritten: u64,
    pub kept_existing: u64,
    pub kept_both: u64,
    /// 맥 전용 보조 파일이라 뺀 수
    pub mac_skipped: u64,
    /// 항목별 결과 (메모리에만): 성공·실패·건너뜀·이름 바뀜과 이유
    pub rows: Vec<crate::results::Row>,
    /// 실기: 풀어 놓은 실행·스크립트 파일 중 백신(실시간 검사)이 열지 못하게 막은 것 (압축 파일 안 경로)
    pub av_blocked: Vec<String>,
    /// tgz/txz 바깥 끝 검사값이 틀림. 푼 파일은 그대로 두고 경고만 한다.
    pub outer_trailer_bad: bool,
    /// 압축 파일이 중간에 끊겨, 여기까지 읽은 파일만 있음
    pub stream_cut: bool,
}

impl ExtractReport {
    /// 탐색기에서 보여줄 대표 경로
    pub fn reveal_target(&self, dest_dir: &Path) -> PathBuf {
        if self.placed.len() == 1 {
            self.placed[0].clone()
        } else {
            dest_dir.to_path_buf()
        }
    }
}

// ---------------------------------------------------------------- 사전 검사

#[derive(Clone, Debug)]
pub(crate) struct Planned {
    pub raw_name: String,
    pub comps: Vec<String>,
    pub kind: EntryKind,
    pub size: u64,
    pub compressed: u64,
    pub modified: Option<Stamp>,
    /// 목록(listing.entries) 안의 순번
    pub index: usize,
    pub encrypted: bool,
    pub weak_crypto: bool,
    pub attrs: u8,
    /// 윈도우에서 못 쓰는 이름·너무 깊은 폴더라 바꿨는지 (결과 목록용)
    pub win_renamed: Option<crate::results::Why>,
}

pub(crate) struct Plan {
    pub items: Vec<Planned>,
    pub skipped: Vec<SkipNote>,
    pub renamed: u64,
    /// 최상위 이름(대소문자 무시로 중복 제거)
    pub tops: Vec<String>,
    pub declared_total: u64,
    pub any_weak: bool,
    /// 대소문자만 다른 이름이라 바꾼 항목 (원래 경로, 새 이름)
    pub case_renamed: Vec<(String, String)>,
    /// 맥 전용 보조 파일(__MACOSX, ._이름, .DS_Store)이라 뺀 수
    pub mac_skipped: u64,
    /// 그 경로들 (결과 목록용, 파일만)
    pub mac_paths: Vec<String>,
}

/// 'a.txt' → 'a (2).txt' 처럼 이름 끝(확장자 앞)에 번호를 붙인다
pub(crate) fn numbered(name: &str, n: u32) -> String {
    match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => format!("{} ({n}){}", &name[..i], &name[i..]),
        None => format!("{name} ({n})"),
    }
}

/// 선택 목록에서 이 항목이 속한 선택 경로를 찾아, 앞에서 떼어 낼 구성요소 개수(선택 경로의 부모 깊이)를 돌려준다
fn select_strip(select: &[String], path: &str, file_only: &HashSet<String>) -> Option<usize> {
    let p = path.trim_end_matches('/');
    for s in select {
        let s = s.trim_matches('/');
        if s.is_empty() {
            return Some(0);
        }
        if p == s {
            return Some(s.split('/').count() - 1);
        }
        // 고른 항목이 파일이면 같은 이름 폴더 속 파일은 따라 풀지 않음
        if file_only.contains(s) {
            continue;
        }
        if p.len() > s.len() && p.starts_with(s) && p.as_bytes()[s.len()] == b'/' {
            return Some(s.split('/').count() - 1);
        }
    }
    None
}

/// 맥이 다른 OS 로 복사할 때 만드는 보조 파일 (대소문자를 구별: 실제 사용자가 만든 다른 이름은 지키기).
pub fn is_mac_junk(path: &str) -> bool {
    path.replace('\\', "/").split('/').any(|c| c == "__MACOSX" || c == ".DS_Store" || c.starts_with("._"))
}

pub(crate) fn preflight_sel(listing: &ArchiveListing, limits: &Limits, have_password: bool, select: Option<&[String]>) -> Result<Plan> {
    if listing.entries.len() > limits.max_entries {
        return Err(Error::Bomb(t!("파일이 너무 많아서 이 컴퓨터 메모리로는 안전하게 풀 수 없어요 ({a0}개, 이 컴퓨터 한도 {a1}개)", a0 = listing.entries.len(), a1 = limits.max_entries)));
    }
    if listing.entries.len() > limits.many_entries && !limits.allow_many {
        return Err(Error::NeedsConfirm(crate::error::Ask::Many { count: listing.entries.len() as u64 }));
    }
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let mut renamed = 0u64;
    let mut declared_total = 0u64;
    let mut compressed_sum = 0u64;
    // 소문자 키 → 실제 경로 (대소문자만 다른 중복을 구별하려고)
    let mut files_seen: HashMap<String, String> = HashMap::new();
    let mut case_renamed: Vec<(String, String)> = Vec::new();
    // 우리가 '이름 (2)' 로 만든 키 (나중 항목이 우연히 같은 이름이어도 거부하지 않고 또 번호를 붙임)
    let mut generated: HashSet<String> = HashSet::new();
    let mut dirs_seen: HashSet<String> = HashSet::new();
    let mut tops: BTreeMap<String, String> = BTreeMap::new();
    let mut ratio_ask: Option<Ask> = None;
    let mut mac_skipped = 0u64;
    let mut mac_paths: Vec<String> = Vec::new();
    // 목차 ZIP의 맨 위 목차 파일(AI_INDEX.json·AI_INDEX_FULL.json)은 풀지 않음 — 직접 고른 경우만 풂
    let ai_zip = listing.kind == ArchiveKind::Zip && listing.entries.iter().any(|e| e.path == crate::compress::AI_INDEX_NAME) && crate::compress::is_ai_zip(&listing.path);

    // 고른 항목이 파일이면 같은 이름 폴더 아래는 따라 풀지 않음 (열어 보기·미리 보기)
    let file_only: HashSet<String> = match select {
        Some(sel) => {
            let files: HashSet<String> = listing
                .entries
                .iter()
                .filter(|e| !e.is_dir())
                .map(|e| normalize_name(&e.path).trim_end_matches('/').to_string())
                .collect();
            sel.iter().map(|s| s.trim_matches('/').to_string()).filter(|s| files.contains(s)).collect()
        }
        None => HashSet::new(),
    };
    // 1단계: 경로 검사·선택·링크 거르기 (2단계에서 '이름 (2)' 를 만들 때 뒤에 나올 이름까지 피하려고 먼저 모음)
    let mut prepared: Vec<(usize, &crate::model::EntryInfo, Vec<String>, Option<crate::results::Why>)> = Vec::new();
    for (i, e) in listing.entries.iter().enumerate() {
        let (comps, was_renamed) = match check_path(&e.path, limits) {
            PathVerdict::Reject(why) => return Err(Error::Unsafe(why)),
            PathVerdict::Ok { comps, renamed, deep } => (comps, renamed.then_some(if deep { crate::results::Why::Deep } else { crate::results::Why::Reserved })),
        };
        if comps.is_empty() {
            continue;
        }
        // 일부만 풀기: 고른 항목(과 그 아래)만 남기고, 선택 경로의 부모까지는 떼어 낸다 (위 검사는 전체 경로로 이미 마침)
        let comps = match select {
            None => comps,
            Some(sel) => {
                let Some(strip) = select_strip(sel, &normalize_name(&e.path), &file_only) else { continue };
                if comps.len() <= strip {
                    continue;
                }
                comps[strip..].to_vec()
            }
        };
        if ai_zip && crate::compress::is_ai_index_name(&e.path) && !select.is_some_and(|sel| sel.iter().any(|p| p.trim_matches('/') == e.path)) {
            continue;
        }
        if !limits.keep_mac_files && is_mac_junk(&e.path) {
            // '선택 항목 풀기'로 맥 파일을 직접 골랐으면 그 뜻을 따른다. 일반 폴더를 고른 것만으로는 켜지지 않음.
            let explicit = select.is_some_and(|sel| sel.iter().any(|p| is_mac_junk(p)));
            if !explicit {
                mac_skipped += 1;
                if e.kind == EntryKind::File {
                    mac_paths.push(e.path.clone());
                }
                continue;
            }
        }
        if e.encrypted && !e.kind.is_unextracted() && !have_password {
            return Err(Error::PasswordRequired);
        }
        if e.kind.is_unextracted() {
            skipped.push(SkipNote { path: e.path.clone(), reason: unextracted_reason(e.kind).into(), entry: Some(e.kind) });
            continue;
        }
        if was_renamed.is_some() {
            renamed += 1;
        }
        prepared.push((i, e, comps, was_renamed));
    }
    let all_file_keys: HashSet<String> = prepared.iter().filter(|(_, e, _, _)| e.kind == EntryKind::File).map(|(_, _, c, _)| c.join("/").to_lowercase()).collect();
    // 폴더 이름은 처음 나온 대소문자로 맞춤 ('D/x' 와 'd/y' → 윈도우에서는 한 폴더, 다른 OS 에서도 같게)
    let mut dir_case: HashMap<String, String> = HashMap::new();
    for (i, e, comps, was_renamed) in prepared {
        let mut comps = comps;
        {
            let mut pk = String::new();
            let n = comps.len();
            for (j, c) in comps.iter_mut().enumerate() {
                if j + 1 == n && e.kind == EntryKind::File {
                    break;
                }
                if !pk.is_empty() {
                    pk.push('/');
                }
                pk.push_str(&c.to_lowercase());
                let canon = dir_case.entry(pk.clone()).or_insert_with(|| c.clone());
                if canon != c {
                    *c = canon.clone();
                }
            }
        }
        let mut key = comps.join("/").to_lowercase();
        match e.kind {
            EntryKind::File => {
                let size = if e.size == SIZE_UNKNOWN { 0 } else { e.size };
                if size > limits.max_entry_bytes {
                    return Err(Error::Bomb(t!("'{a0}' 한 파일이 너무 커요 ({a1} > 한도 {a2})", a0 = e.path, a1 = crate::model::human_size(size), a2 = crate::model::human_size(limits.max_entry_bytes))));
                }
                declared_total = declared_total.saturating_add(size);
                if declared_total > limits.max_total_bytes {
                    return Err(Error::Bomb(t!("풀면 총 {a0} 이상이에요 (한도 {a1})", a0 = crate::model::human_size(declared_total), a1 = crate::model::human_size(limits.max_total_bytes))));
                }
                compressed_sum = compressed_sum.saturating_add(e.compressed);
                if e.compressed > 0
                    && size >= limits.ratio_floor()
                    && size > limits.max_ratio.saturating_mul(e.compressed)
                    && !limits.allow_ratio
                {
                    ratio_ask.get_or_insert(Ask::Ratio { packed: e.compressed, unpacked: size });
                }
                if files_seen.contains_key(&key) {
                    // 윈도우에서 같은 이름이 되는 두 파일 (대소문자만 다름, 맥의 분해된 한글(NFD)과 보통 한글(NFC) 등)
                    // 겹쳐 쓰지 않고 뒤의 것을 '이름 (2)' 로 바꿔 둘 다 풂 (아무것도 몰래 빠지거나 덮이지 않음).
                    // 내용이 다른 완전 중복 ZIP 항목은 목록 단계(open)에서 이미 거부됨.
                    let last = comps.last().cloned().unwrap_or_default();
                    let parent_key = key.rsplit_once('/').map(|(p, _)| format!("{p}/")).unwrap_or_default();
                    let mut n = 2u32;
                    let new = loop {
                        let cand = numbered(&last, n);
                        let k = format!("{parent_key}{}", cand.to_lowercase());
                        if !files_seen.contains_key(&k) && !dirs_seen.contains(&k) && !all_file_keys.contains(&k) {
                            break cand;
                        }
                        n += 1;
                    };
                    if let Some(l) = comps.last_mut() {
                        *l = new.clone();
                    }
                    key = comps.join("/").to_lowercase();
                    generated.insert(key.clone());
                    case_renamed.push((e.path.clone(), new));
                }
                files_seen.insert(key.clone(), comps.join("/"));
            }
            EntryKind::Dir => {
                dirs_seen.insert(key.clone());
            }
            _ => {}
        }
        // 상위 폴더들은 "폴더"로 간주 (파일과 이름이 겹치면 오류)
        let mut prefix = String::new();
        for (n, c) in comps.iter().enumerate() {
            if n + 1 == comps.len() && e.kind == EntryKind::File {
                break;
            }
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(&c.to_lowercase());
            dirs_seen.insert(prefix.clone());
        }
        tops.entry(comps[0].to_lowercase()).or_insert_with(|| comps[0].clone());
        items.push(Planned {
            raw_name: e.path.clone(),
            comps,
            kind: e.kind,
            size: e.size,
            compressed: e.compressed,
            modified: e.modified,
            index: i,
            encrypted: e.encrypted,
            weak_crypto: e.weak_crypto,
            attrs: e.attrs,
            win_renamed: was_renamed,
        });
    }
    // 파일 이름이 같은 압축 파일 안의 폴더 이름과 (윈도우 기준으로) 같음: 예) 'Build' 파일 + 'build/…' 폴더
    // 맥 NFD 'é' 파일 + NFC 'é/…' 폴더. 예전엔 압축 파일 전체를 '위험한 파일'로 거부했음 (성질 시험에서 발견).
    // 이제 파일 쪽을 '이름 (2)' 로 바꿔 둘 다 풂 — 아무것도 빠지거나 덮이지 않음.
    // 단, 이름이 글자 그대로 똑같은 파일+폴더('a' + 'a/b.txt')는 정상 프로그램이 만들 수 없는 조작된 파일이라 계속 거부(아래).
    let exact_dirs: HashSet<String> = items
        .iter()
        .flat_map(|it| {
            let raw = it.raw_name.trim_end_matches('/').to_string();
            let mut v: Vec<String> = raw.match_indices('/').map(|(i, _)| raw[..i].to_string()).collect();
            if it.kind == EntryKind::Dir {
                v.push(raw);
            }
            v
        })
        .collect();
    for it in items.iter_mut() {
        if it.kind != EntryKind::File {
            continue;
        }
        let key = it.comps.join("/").to_lowercase();
        if !dirs_seen.contains(&key) || exact_dirs.contains(it.raw_name.as_str()) {
            continue;
        }
        let last = it.comps.last().cloned().unwrap_or_default();
        let parent_key = key.rsplit_once('/').map(|(p, _)| format!("{p}/")).unwrap_or_default();
        let mut n = 2u32;
        let new = loop {
            let cand = numbered(&last, n);
            let k = format!("{parent_key}{}", cand.to_lowercase());
            if !files_seen.contains_key(&k) && !dirs_seen.contains(&k) && !all_file_keys.contains(&k) {
                break cand;
            }
            n += 1;
        };
        files_seen.remove(&key);
        if let Some(l) = it.comps.last_mut() {
            *l = new.clone();
        }
        let nk = it.comps.join("/").to_lowercase();
        generated.insert(nk.clone());
        files_seen.insert(nk, it.comps.join("/"));
        tops.entry(it.comps[0].to_lowercase()).or_insert_with(|| it.comps[0].clone());
        case_renamed.push((it.raw_name.clone(), new));
    }
    if let Some(clash) = files_seen.keys().find(|f| dirs_seen.contains(*f)) {
        return Err(Error::Unsafe(t!("파일과 폴더 이름이 겹쳐요: {clash}", clash = clash)));
    }
    // (엔진 형식은 항목별 '압축 크기'가 형식마다 의미가 달라 이 합계 검사를 건너뜀 — 실제 풀리는 양은 스트리밍으로 센다)
    if compressed_sum > listing.file_len && !matches!(listing.kind, ArchiveKind::Engine(_)) {
        return Err(Error::Format(t!("기록된 압축 크기의 합이 실제 파일보다 커요 (손상됐거나 조작된 파일)").into()));
    }
    // 물어볼 것 (거부할 것을 모두 거른 뒤에): 아주 큰 크기 → 아주 높은 압축률
    if declared_total > limits.big_bytes && !limits.allow_big {
        return Err(Error::NeedsConfirm(Ask::Big { total: declared_total }));
    }
    if declared_total >= limits.ratio_floor()
        && declared_total > limits.max_total_ratio.saturating_mul(listing.file_len.max(1))
        && !limits.allow_ratio
    {
        return Err(Error::NeedsConfirm(Ask::Ratio { packed: listing.file_len, unpacked: declared_total }));
    }
    if let Some(a) = ratio_ask {
        return Err(Error::NeedsConfirm(a));
    }
    let any_weak = items.iter().any(|i| i.encrypted && i.weak_crypto);
    Ok(Plan { items, skipped, renamed, tops: tops.into_values().collect(), declared_total, any_weak, case_renamed, mac_skipped, mac_paths })
}

/// 5: 대상 폴더 안의 숨긴 임시 폴더 (`.hamsooni-<pid>-<번호>.tmp`).
/// 대상이 임시 폴더와 같은 드라이브이거나, 클라우드 동기화 폴더이거나, 만들 수 없으면 None (→ %LOCALAPPDATA%).
/// 실행 기록(outside.txt)에 적어 두어 끝·취소 때 지우고, 강제 종료 뒤에는 다음 시작 정리가 지운다.
fn dest_staging(dest_dir: &Path, tmp_root: &Path, run: &crate::tempdir::TempRun) -> Option<PathBuf> {
    if !dest_dir.is_dir() || crate::platform::same_volume(dest_dir, tmp_root) || crate::cloud::sync_service(dest_dir).is_some() {
        return None;
    }
    for _ in 0..100 {
        let p = crate::safemove::sibling_temp_path(dest_dir);
        match fs::create_dir(&p) {
            Ok(()) => {
                run.note_outside(&p);
                crate::platform::set_hidden(&p, true);
                return Some(p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

// ---------------------------------------------------------------- 쓰기 (스트리밍 방어)

pub(crate) struct Sink<'a> {
    pub(crate) staging: PathBuf,
    pub(crate) limits: &'a Limits,
    pub(crate) ctl: &'a Control,
    pub(crate) archive_len: u64,
    pub(crate) total_written: u64,
    pub(crate) files: u64,
    pub(crate) dirs: u64,
    pub(crate) buf: Vec<u8>,
    /// 검사 전용: 풀린 데이터는 검사만 하고 버리며 아무것도 만들지 않는다 (파일마다 널 장치도 열지 않음)
    pub(crate) discard: bool,
    /// 임시 폴더 드라이브에 쓸 수 있는 양 (남은 공간 − 여유분). 넘으면 디스크를 다 채우기 전에 멈춤
    pub(crate) space_left: u64,
    /// 헤더에 적힌 풀 크기 합계 (안내용)
    pub(crate) declared: u64,
    /// 손상된 항목은 빼고 계속
    pub(crate) skip_damaged: bool,
    /// tgz/txz 바깥 끝 검사값이 틀림 (목록·푼 파일은 그대로, 경고만)
    pub(crate) outer_trailer_bad: bool,
    /// 손상돼서 뺀 항목
    pub(crate) damaged: Vec<String>,
    /// 그 이유 (결과 목록용)
    pub(crate) damage_why: HashMap<String, crate::results::Why>,
    /// 여러 일꾼이 함께 풀 때(7z 블록 병렬) 모두가 쓴 양의 합. 한도·공간 검사는 이 합으로 한다
    pub(crate) shared_total: Option<std::sync::Arc<std::sync::atomic::AtomicU64>>,
    /// 미리 보기: 디스크 대신 메모리에 담기 (discard 와 함께)
    pub(crate) capture: Option<Capture>,
    /// 항목별로 흘려보내기 (discard 와 함께)
    pub(crate) tap: Option<Tap>,
    /// 파일 닫기를 맡은 일꾼들 (디펜더가 닫기를 검사하는 윈도우에서 작은 파일 풀기를 빠르게)
    closer: Option<Arc<ClosePool>>,
    /// 이미 만든 부모 폴더. 파일마다 create_dir_all 을 다시 하지 않기 위함 (결과는 같고, 시스템 호출만 줄어듦)
    ensured_dirs: Arc<Mutex<HashSet<PathBuf>>>,
    /// 작은 파일 나눠 쓰기: 한 줄로 푸는 형식(7Z 고체 등)에서 작은 파일은 메모리에 모았다가 일꾼이 만들고 씀
    defer_small: bool,
    /// 풀 크기를 모르는 항목: 진행은 풀린 양 대신 압축 파일에서 읽은 양으로 센다
    pub(crate) progress_by_input: bool,
    /// 압축 파일이 중간에 끊김 (tar/tgz 등)
    pub(crate) stream_cut: bool,
}

/// 이 크기 이하의 파일만 나눠 쓰기 (대기열이 가득 차도 메모리는 64 × 256KiB 안)
const DEFER_MAX: u64 = 256 << 10;

/// 풀린 파일 닫기를 여러 일꾼에게 맡김 (윈도우 디펜더가 닫을 때 검사하는 시간을 겹침).
/// 대기열은 64개로 막아서 손잡이가 너무 많이 열리지 않게 한다.
const CLOSE_QUEUE: usize = 64;

enum CloseJob {
    Close { file: File, name: String },
    Write(WriteJob),
}

fn named_io(name: &str, e: std::io::Error) -> std::io::Error {
    let kind = e.kind();
    match name_write_err(name, e) {
        // 오류 종류(이미 있음 등)는 그대로 두고 문구만 바꿈 (부르는 쪽이 종류로 판단함)
        Error::Io(io) => std::io::Error::new(kind, crate::error::Plain(io.to_string())),
        _ => unreachable!(),
    }
}

struct WriteJob {
    path: PathBuf,
    /// 압축 파일 안의 이름 (막혔을 때 알림에 씀)
    name: String,
    data: Vec<u8>,
    modified: Option<std::time::SystemTime>,
    seq: u64,
}

struct ClosePool {
    tx: Mutex<Option<SyncSender<CloseJob>>>,
    workers: Mutex<Vec<JoinHandle<()>>>,
    errors: Arc<Mutex<Vec<(String, String)>>>,
    /// 나눠 쓰기에서 난 오류 (가장 앞 항목의 것을 알림)
    write_errors: Arc<Mutex<Vec<(u64, std::io::Error)>>>,
    write_failed: Arc<std::sync::atomic::AtomicBool>,
    seq: std::sync::atomic::AtomicU64,
    /// 맡겼지만 아직 다 쓰지 않은 작은 파일 수 (다 쓸 때까지 기다리기용)
    pending: Arc<(Mutex<u64>, std::sync::Condvar)>,
}

/// 작은 파일 하나를 다 썼다고 셈 (일꾼이 멈춰도 기다리는 쪽이 멈추지 않게)
struct PendingDone<'a>(&'a (Mutex<u64>, std::sync::Condvar));

impl Drop for PendingDone<'_> {
    fn drop(&mut self) {
        let (n, cv) = self.0;
        let mut g = n.lock().unwrap_or_else(|p| p.into_inner());
        *g = g.saturating_sub(1);
        cv.notify_all();
    }
}

/// 풀다가 파일을 만들거나 쓰다 막혔을 때(백신 225·226, 권한 없음, 다른 프로그램이 쓰는 중 등) 어느 파일인지 붙여 알림.
/// 이미 쉬운 말로 다시 적은 오류(Plain)와 읽기 쪽 오류는 건드리지 않는다.
fn name_write_err(name: &str, e: std::io::Error) -> Error {
    if e.get_ref().is_some_and(|r| r.is::<crate::error::Plain>()) {
        return Error::Io(e);
    }
    // 공간 부족·파일 크기 한도는 원래 안내(「남은 공간이 부족해요」·「너무 커서…」)를 그대로 씀
    if crate::error::is_disk_full(&e) || e.kind() == std::io::ErrorKind::FileTooLarge {
        return Error::Io(e);
    }
    crate::compress::named_open_error(name, &e)
}

fn name_write_result<T>(name: &str, r: Result<T>) -> Result<T> {
    r.map_err(|e| match e {
        Error::Io(io) => name_write_err(name, io),
        other => other,
    })
}

/// 나눠 쓰기 일꾼이 하는 일: 한 줄로 쓸 때와 같은 순서 (새로 만들기 → 쓰기 → 시각 → 닫기)
fn write_deferred(job: &WriteJob) -> std::io::Result<()> {
    #[cfg(test)]
    if job.path.file_name().is_some_and(|n| n.to_string_lossy().contains("hz-test-panic-write")) {
        panic!("시험: 쓰기 일꾼 패닉");
    }
    let t = prof::start();
    let mut f = OpenOptions::new().write(true).create_new(true).open(&job.path).map_err(|e| named_io(&job.name, e))?;
    prof::add(Stage::Create, t);
    let t = prof::start();
    f.write_all(&job.data).map_err(|e| named_io(&job.name, e))?;
    prof::add(Stage::Write, t);
    if let Some(m) = job.modified {
        let t = prof::start();
        let _ = f.set_modified(m);
        prof::add(Stage::SetTime, t);
    }
    let t = prof::start();
    let closed = platform::close_file(f).map_err(|e| named_io(&job.name, e));
    prof::add(Stage::CloseHandle, t);
    closed
}

impl ClosePool {
    fn new() -> Arc<Self> {
        let (tx, rx) = mpsc::sync_channel::<CloseJob>(CLOSE_QUEUE);
        let rx = Arc::new(Mutex::new(rx));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let write_errors = Arc::new(Mutex::new(Vec::new()));
        let write_failed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let pending = Arc::new((Mutex::new(0u64), std::sync::Condvar::new()));
        let n = std::thread::available_parallelism().map(|c| c.get()).unwrap_or(1).clamp(1, 4);
        let mut handles = Vec::with_capacity(n);
        for _ in 0..n {
            let rx = rx.clone();
            let errors = errors.clone();
            let write_errors = write_errors.clone();
            let write_failed = write_failed.clone();
            let pending = pending.clone();
            handles.push(std::thread::spawn(move || loop {
                let job = {
                    let g = match rx.lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    match g.recv() {
                        Ok(j) => j,
                        Err(_) => break,
                    }
                };
                match job {
                    CloseJob::Close { file, name } => {
                        let t = prof::start();
                        let closed = platform::close_file(file);
                        prof::add(Stage::CloseHandle, t);
                        if let Err(e) = closed {
                            errors.lock().unwrap_or_else(|p| p.into_inner()).push((name, crate::error::io_plain(&e)));
                        }
                    }
                    CloseJob::Write(w) => {
                        let _done = PendingDone(&pending);
                        if !write_failed.load(std::sync::atomic::Ordering::Relaxed) {
                            if let Err(e) = write_deferred(&w) {
                                write_failed.store(true, std::sync::atomic::Ordering::Relaxed);
                                write_errors.lock().unwrap_or_else(|p| p.into_inner()).push((w.seq, e));
                            }
                        }
                    }
                }
            }));
        }
        Arc::new(ClosePool { tx: Mutex::new(Some(tx)), workers: Mutex::new(handles), errors, write_errors, write_failed, seq: std::sync::atomic::AtomicU64::new(0), pending })
    }

    fn submit(&self, file: File, name: String) -> Result<()> {
        match self.sender() {
            Some(tx) => {
                if let Err(mpsc::SendError(CloseJob::Close { file, name })) = tx.send(CloseJob::Close { file, name }) {
                    name_write_result(&name, Self::close_now(file))?;
                }
                Ok(())
            }
            None => name_write_result(&name, Self::close_now(file)),
        }
    }

    fn sender(&self) -> Option<SyncSender<CloseJob>> {
        let g = self.tx.lock().unwrap_or_else(|p| p.into_inner());
        g.as_ref().cloned()
    }

    /// 작은 파일 하나를 일꾼에게 맡김. 앞서 맡긴 쓰기가 실패했으면 그 오류를 바로 알림
    fn submit_write(&self, path: PathBuf, name: String, data: Vec<u8>, modified: Option<std::time::SystemTime>) -> Result<()> {
        self.take_write_error()?;
        let job = WriteJob { path, name, data, modified, seq: self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed) };
        let Some(tx) = self.sender() else { return write_deferred(&job).map_err(Error::from) };
        *self.pending.0.lock().unwrap_or_else(|p| p.into_inner()) += 1;
        match tx.send(CloseJob::Write(job)) {
            Ok(()) => Ok(()),
            Err(mpsc::SendError(job)) => {
                *self.pending.0.lock().unwrap_or_else(|p| p.into_inner()) -= 1;
                match job {
                    CloseJob::Write(job) => write_deferred(&job).map_err(Error::from),
                    CloseJob::Close { file, .. } => Self::close_now(file),
                }
            }
        }
    }

    /// 맡긴 작은 파일을 모두 쓸 때까지 기다림 (방금 푼 파일을 다시 읽어야 할 때)
    fn settle(&self) -> Result<()> {
        let (n, cv) = &*self.pending;
        let mut g = n.lock().unwrap_or_else(|p| p.into_inner());
        while *g > 0 {
            g = cv.wait(g).unwrap_or_else(|p| p.into_inner());
        }
        drop(g);
        self.take_write_error()
    }

    fn take_write_error(&self) -> Result<()> {
        if !self.write_failed.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(());
        }
        let mut g = self.write_errors.lock().unwrap_or_else(|p| p.into_inner());
        match g.iter().enumerate().min_by_key(|(_, (seq, _))| *seq).map(|(i, _)| i) {
            Some(i) => Err(Error::Io(g.swap_remove(i).1)),
            None => Ok(()),
        }
    }

    fn close_now(file: File) -> Result<()> {
        platform::close_file(file).map_err(Error::from)
    }

    fn finish(&self) -> Result<()> {
        {
            let mut g = self.tx.lock().unwrap_or_else(|p| p.into_inner());
            g.take();
        }
        let handles = {
            let mut g = self.workers.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::take(&mut *g)
        };
        // 일꾼이 패닉으로 죽으면 그 파일은 쓰이지 않았다 → 예전엔 결과를 버려서 '다 풀었어요'로 끝났음 (빠진 파일을 모름)
        let mut died = false;
        for h in handles {
            died |= h.join().is_err();
        }
        self.take_write_error()?;
        if died {
            return Err(Error::Io(std::io::Error::other(t!("파일을 읽거나 쓰지 못했어요. 원인을 찾을 수 있게 진단 기록을 남겼어요 (ℹ 정보 → 진단 폴더 열기)"))));
        }
        let errs = self.errors.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((name, msg)) = errs.first() {
            return Err(Error::Io(std::io::Error::other(t!("「{name}」 파일을 닫지 못했어요: {msg}", name = name, msg = msg))));
        }
        Ok(())
    }
}

impl Drop for ClosePool {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

/// 쓰는 중인 파일 하나 (밀어 넣기 방식 풀기: RAR 처럼 콜백으로 데이터가 오는 형식용)
pub(crate) struct OutFile {
    /// 나눠 쓰기면 None (데이터는 `mem` 에 모음)
    out: Option<File>,
    mem: Option<Vec<u8>>,
    /// 임시 폴더 안의 실제 경로 (검사 전용이면 None)
    path: Option<PathBuf>,
    written: u64,
    size: u64,
    compressed: u64,
    name: String,
    modified: Option<Stamp>,
}

impl Sink<'_> {
    /// 임시 폴더 안에서 이 항목이 놓이는 경로
    pub(crate) fn target_path(&self, comps: &[String]) -> PathBuf {
        self.target(comps)
    }

    fn target(&self, comps: &[String]) -> PathBuf {
        let mut p = self.staging.clone();
        for c in comps {
            p.push(c);
        }
        p
    }

    fn dir_known(&self, dir: &Path) -> bool {
        self.ensured_dirs.lock().unwrap_or_else(|p| p.into_inner()).contains(dir)
    }

    fn mark_ensured(&self, dir: &Path) {
        let mut g = self.ensured_dirs.lock().unwrap_or_else(|p| p.into_inner());
        let mut p = dir.to_path_buf();
        while !p.as_os_str().is_empty() {
            if !g.insert(p.clone()) {
                break;
            }
            if !p.pop() {
                break;
            }
        }
    }

    /// 폴더가 이미 만들어졌으면 그대로 두고, 없을 때만 만든다. 만든 뒤 윗 폴더도 기억한다.
    fn ensure_dir(&self, dir: &Path) -> Result<()> {
        if dir.as_os_str().is_empty() {
            return Ok(());
        }
        if self.dir_known(dir) {
            return Ok(());
        }
        fs::create_dir_all(crate::safemove::prep_fs(dir)?)?;
        self.mark_ensured(dir);
        Ok(())
    }

    pub(crate) fn make_dir(&mut self, it: &Planned) -> Result<()> {
        if self.discard {
            self.dirs += 1;
            return Ok(());
        }
        name_write_result(&it.raw_name, self.ensure_dir(&self.target(&it.comps)))?;
        self.dirs += 1;
        Ok(())
    }

    pub(crate) fn begin_file(&mut self, it: &Planned) -> Result<OutFile> {
        let defer = !self.discard && self.defer_small && self.closer.is_some() && it.size != SIZE_UNKNOWN && it.size <= DEFER_MAX;
        let (out, path) = if self.discard {
            (None, None)
        } else {
            let logical = self.target(&it.comps);
            let t = prof::start();
            if let Some(parent) = logical.parent() {
                name_write_result(&it.raw_name, self.ensure_dir(parent))?;
            }
            prof::add(Stage::Mkdir, t);
            let path = crate::safemove::prep_fs(&logical)?;
            if defer {
                (None, Some(path))
            } else {
                let t = prof::start();
                let f = OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| name_write_err(&it.raw_name, e))?;
                prof::add(Stage::Create, t);
                (Some(f), Some(path))
            }
        };
        if let (true, Some(t)) = (self.discard, &self.tap) {
            t.begin(&it.raw_name, it.size);
        }
        Ok(OutFile {
            out,
            mem: defer.then(|| Vec::with_capacity(it.size as usize)),
            path,
            written: 0,
            size: it.size,
            compressed: it.compressed,
            name: it.raw_name.clone(),
            modified: it.modified,
        })
    }

    /// 헤더 값은 믿지 않는다: 실제로 쓴 바이트로 항목/전체/압축률 한도를 계속 확인.
    pub(crate) fn push(&mut self, of: &mut OutFile, data: &[u8]) -> Result<()> {
        let l = self.limits;
        let n64 = data.len() as u64;
        of.written += n64;
        self.total_written += n64;
        let total = match &self.shared_total {
            Some(t) => t.fetch_add(n64, std::sync::atomic::Ordering::Relaxed) + n64,
            None => self.total_written,
        };
        if of.size != SIZE_UNKNOWN && of.written > of.size {
            return Err(Error::Bomb(t!("'{a0}' 기록된 크기보다 많은 데이터가 나와요 (조작된 파일)", a0 = of.name)));
        }
        if of.written > l.max_entry_bytes || total > l.max_total_bytes {
            return Err(Error::Bomb(t!("풀린 데이터가 한도를 넘었어요").into()));
        }
        // 공간 부족: 드라이브를 끝까지 채우기 전에 멈춤 (사용자가 '그래도 풀기'를 골랐어도)
        if !self.discard && total > self.space_left {
            let reserve = crate::limits::reserve_near(&self.staging);
            return Err(Error::NoSpace { need: self.declared.max(total).saturating_add(reserve), free: self.space_left.saturating_add(reserve) });
        }
        // 다른 프로그램이 공간을 쓰는 경우도 반영 (16MB 마다 읽기 전용 재조회). 여유분까지 쓰기 전에 멈춤
        if !self.discard && total / (16 << 20) != (total - n64) / (16 << 20) {
            if let Some(free) = l.free_space_override.or_else(|| crate::diag::sys::free_disk_near(&self.staging)) {
                if free < crate::limits::reserve_near(&self.staging).saturating_add(n64) {
                    return Err(Error::NoSpace { need: crate::limits::reserve_near(&self.staging).saturating_add(n64), free });
                }
            }
        }
        // 크기를 모르는 항목이 아주 크게 풀리면 물어봄
        if !l.allow_big && total > l.big_bytes {
            return Err(Error::NeedsConfirm(Ask::Big { total: self.declared.max(total) }));
        }
        if !l.allow_ratio
            && of.compressed > 0
            && of.written >= l.ratio_floor()
            && of.written > l.max_ratio.saturating_mul(of.compressed)
        {
            return Err(Error::NeedsConfirm(Ask::Ratio { packed: of.compressed, unpacked: of.written }));
        }
        if !l.allow_ratio
            && total >= l.ratio_floor()
            && total > l.max_total_ratio.saturating_mul(self.archive_len.max(1))
        {
            return Err(Error::NeedsConfirm(Ask::Ratio { packed: self.archive_len, unpacked: total }));
        }
        if let (true, Some(t)) = (self.discard, &self.tap) {
            t.data(&of.name, data)?;
        } else if let (true, Some(c)) = (self.discard, &self.capture) {
            c.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(data);
        } else if let Some(m) = of.mem.as_mut() {
            m.extend_from_slice(data);
        } else if let Some(out) = of.out.as_mut() {
            let t = prof::start();
            out.write_all(data).map_err(|e| name_write_err(&of.name, e))?;
            prof::add(Stage::Write, t);
        }
        if !self.progress_by_input {
            self.ctl.add_done(n64);
        }
        self.ctl.check()?;
        Ok(())
    }

    pub(crate) fn end_file(&mut self, of: OutFile) -> Result<()> {
        if of.size != SIZE_UNKNOWN && of.written != of.size {
            return Err(Error::Damaged(t!("'{a0}' 파일 크기가 기록과 달라요 (손상됐거나 잘렸어요)", a0 = of.name)));
        }
        let stamp = of.modified.as_ref().and_then(platform::stamp_to_system_time);
        if let (Some(t), Some(out)) = (stamp, of.out.as_ref()) {
            let pt = prof::start();
            let _ = out.set_modified(t);
            prof::add(Stage::SetTime, pt);
        }
        if let (true, Some(t)) = (self.discard, &self.tap) {
            t.end(&of.name)?;
        }
        // 시각은 위에서 붙였고, 실제 닫기는 일꾼에게 맡겨 디펜더 검사를 겹친다
        let OutFile { out, mem, path, name, .. } = of;
        if !self.discard {
            if let Some(pool) = &self.closer {
                let t = prof::start();
                match (out, mem, path) {
                    (Some(out), _, _) => pool.submit(out, name)?,
                    (None, Some(data), Some(path)) => pool.submit_write(path, name, data, stamp)?,
                    _ => {}
                }
                prof::add(Stage::CloseWait, t);
            }
        }
        self.files += 1;
        self.ctl.add_file();
        Ok(())
    }

    /// 나눠 쓰기로 맡긴 파일이 디스크에 다 쓰였게 함 (RAR 하드 링크처럼 앞서 푼 파일을 다시 읽기 전에)
    pub(crate) fn settle_writes(&self) -> Result<()> {
        match &self.closer {
            Some(p) => p.settle(),
            None => Ok(()),
        }
    }

    fn finish_closes(&mut self) -> Result<()> {
        if let Some(p) = self.closer.take() {
            p.finish()
        } else {
            Ok(())
        }
    }

    /// 쓰다 만 파일을 버린다 (임시 폴더에서 지우고 센 양도 되돌림). 진짜 이름으로 반쯤 쓴 파일을 남기지 않으려고.
    pub(crate) fn discard_partial(&mut self, path: Option<PathBuf>, written: u64) {
        if let Some(p) = path {
            let _ = fs::remove_file(p);
        }
        self.total_written = self.total_written.saturating_sub(written);
        if let Some(t) = &self.shared_total {
            let _ = t.try_update(std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed, |v| Some(v.saturating_sub(written)));
        }
    }

    /// '손상된 파일만 빼고 풀기' 중이고, 이 오류가 이 항목의 데이터 손상이면 그 항목만 빼고 계속할 수 있나?
    pub(crate) fn can_skip(&self, it: &Planned, e: &Error) -> bool {
        self.skip_damaged && !it.encrypted && (e.is_damaged() || matches!(e, Error::Format(_)))
    }

    /// 밀어 넣기 방식(RAR·엔진): 끝난 항목이 손상됐다고 알려 왔을 때. 뺄 수 있으면 지우고 Ok, 아니면 오류 그대로.
    pub(crate) fn abandon(&mut self, it: &Planned, of: OutFile, e: Error) -> Result<()> {
        let OutFile { out, path, written, .. } = of;
        drop(out);
        if self.can_skip(it, &e) {
            self.discard_partial(path, written);
            self.note_damaged(it, &e);
            return Ok(());
        }
        Err(e)
    }

    pub(crate) fn note_damaged(&mut self, it: &Planned, e: &Error) {
        self.damaged.push(it.raw_name.clone());
        self.damage_why.insert(it.raw_name.clone(), crate::results::why_from_error(e));
    }

    pub(crate) fn write_file(&mut self, it: &Planned, reader: &mut dyn Read) -> Result<()> {
        let before = self.total_written;
        match crate::diag::catch_worker(|| self.write_file_inner(it, reader)) {
            Ok(r) => r,
            Err(_) => {
                let written = self.total_written.saturating_sub(before);
                let path = self.target(&it.comps);
                self.discard_partial(Some(path), written);
                if self.buf.is_empty() {
                    self.buf = vec![0u8; 64 * 1024];
                }
                let e = Error::Damaged(t!("「{a0}」을(를) 읽다 문제가 생겨 이 파일은 건너뛰었어요 (손상된 파일)", a0 = it.raw_name));
                self.note_damaged(it, &e);
                Ok(())
            }
        }
    }

    fn write_file_inner(&mut self, it: &Planned, reader: &mut dyn Read) -> Result<()> {
        if cfg!(debug_assertions) && std::env::var("HZ_TEST_PANIC_ENTRY").ok().as_deref() == Some(it.raw_name.as_str()) {
            panic!("test-injected parser panic");
        }
        let mut of = self.begin_file(it)?;
        let mut buf = std::mem::take(&mut self.buf);
        let r: Result<()> = (|| loop {
            let t = prof::start();
            let n = reader.read(&mut buf)?;
            prof::add(Stage::Read, t);
            if n == 0 {
                return Ok(());
            }
            self.push(&mut of, &buf[..n])?;
        })();
        self.buf = buf;
        match r {
            Ok(()) => {
                let (path, written) = (of.path.clone(), of.written);
                match self.end_file(of) {
                    Ok(()) => Ok(()),
                    Err(e) if self.can_skip(it, &e) => {
                        self.discard_partial(path, written);
                        self.note_damaged(it, &e);
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) => {
                let (path, written) = (of.path.clone(), of.written);
                drop(of);
                if self.can_skip(it, &e) {
                    self.discard_partial(path, written);
                    self.note_damaged(it, &e);
                    return Ok(());
                }
                Err(e)
            }
        }
    }
}

// ---------------------------------------------------------------- 메인


/// 살림 풀기의 압축 폭탄 막기: 보통 풀기(`preflight_sel`)와 같은 한도·묻기를 살릴 항목에만 적용한다
fn salvage_guard(kept: &[&crate::zipsalvage::SalvageItem], file_len: u64, limits: &Limits) -> Result<u64> {
    if kept.len() > limits.max_entries {
        return Err(Error::Bomb(t!("파일이 너무 많아서 이 컴퓨터 메모리로는 안전하게 풀 수 없어요 ({a0}개, 이 컴퓨터 한도 {a1}개)", a0 = kept.len(), a1 = limits.max_entries)));
    }
    if kept.len() > limits.many_entries && !limits.allow_many {
        return Err(Error::NeedsConfirm(Ask::Many { count: kept.len() as u64 }));
    }
    let mut total = 0u64;
    let mut ratio_ask = None;
    for c in kept {
        if c.usize > limits.max_entry_bytes {
            return Err(Error::Bomb(t!("'{a0}' 한 파일이 너무 커요 ({a1} > 한도 {a2})", a0 = c.path.as_str(), a1 = crate::model::human_size(c.usize), a2 = crate::model::human_size(limits.max_entry_bytes))));
        }
        total = total.saturating_add(c.usize);
        if total > limits.max_total_bytes {
            return Err(Error::Bomb(t!("풀면 총 {a0} 이상이에요 (한도 {a1})", a0 = crate::model::human_size(total), a1 = crate::model::human_size(limits.max_total_bytes))));
        }
        if c.csize > 0 && c.usize >= limits.ratio_floor() && c.usize > limits.max_ratio.saturating_mul(c.csize) && !limits.allow_ratio {
            ratio_ask.get_or_insert(Ask::Ratio { packed: c.csize, unpacked: c.usize });
        }
    }
    if total > limits.big_bytes && !limits.allow_big {
        return Err(Error::NeedsConfirm(Ask::Big { total }));
    }
    if total >= limits.ratio_floor() && total > limits.max_total_ratio.saturating_mul(file_len.max(1)) && !limits.allow_ratio {
        return Err(Error::NeedsConfirm(Ask::Ratio { packed: file_len, unpacked: total }));
    }
    if let Some(a) = ratio_ask {
        return Err(Error::NeedsConfirm(a));
    }
    Ok(total)
}

/// 목차가 망가진 ZIP 의 살림 풀기. 보통 풀기와 같은 규칙을 따른다:
/// 폭탄 막기·남은 공간 검사 → 빈 임시 폴더에 풀기 → 똑똑한 풀기 규칙으로 옮겨 놓기 (이미 있는 이름은 덮지 않고 「이름 (2)」).
/// 합치기 모드도 덮어쓰지 않는다 (살림 풀기에서는 같은 이름 묻기 없이 둘 다 둠). 미리 보기는 메모리로 한 항목만.
fn extract_salvage_report(
    listing: &ArchiveListing,
    dest_dir: &Path,
    opts: &ExtractOptions,
    ctl: &Control,
    tmp: &TempRoot,
) -> Result<ExtractReport> {
    let damaged: Vec<String> = listing
        .entries
        .iter()
        .filter(|e| e.salvage == crate::model::SalvageHealth::Damaged)
        .filter(|e| opts.select.as_ref().is_none_or(|s| s.iter().any(|p| p == &e.path || (e.path.starts_with(p) && e.path[p.len()..].starts_with('/')))))
        .map(|e| e.path.clone())
        .collect();
    if let (Some(cap), Some(sel)) = (&opts.capture, opts.select.as_ref().and_then(|s| (s.len() == 1).then(|| s[0].clone()))) {
        let b = crate::zipsalvage::read_salvage_entry(listing, &sel, opts.limits.max_entry_bytes, opts.password.as_ref(), ctl)?;
        let bytes = b.len() as u64;
        *cap.lock().unwrap_or_else(|e| e.into_inner()) = b;
        return Ok(ExtractReport { files: 1, bytes, damaged, ..Default::default() });
    }
    if opts.test_only {
        let files = listing.entries.iter().filter(|e| e.salvage.is_recoverable() && e.kind != EntryKind::Dir).count() as u64;
        return Ok(ExtractReport { files, damaged, ..Default::default() });
    }
    let kept = crate::zipsalvage::salvage_kept(listing, opts.select.as_deref())?;
    if kept.is_empty() {
        return Err(Error::Format(t!("고른 항목 중 살릴 수 있는 것만 풀어요").into()));
    }
    let total = salvage_guard(&kept, listing.file_len, &opts.limits)?;
    let free_of = |p: &Path| opts.limits.free_space_override.or_else(|| crate::diag::sys::free_disk_near(p));
    if let Some(free) = free_of(dest_dir) {
        let reserve = crate::limits::reserve_near(dest_dir);
        if total.saturating_add(reserve) > free {
            return Err(Error::NoSpace { need: total.saturating_add(reserve), free });
        }
    }
    // FAT32 한 파일 한도 (살림 풀기는 11-27 이후 생긴 길)
    if kept.iter().any(|c| c.usize > crate::platform::FAT32_MAX_FILE) && crate::platform::is_fat32(dest_dir) {
        return Err(Error::Io(std::io::Error::from(std::io::ErrorKind::FileTooLarge)));
    }
    let run = tmp.new_run()?;
    let staging = match dest_staging(dest_dir, tmp.path(), &run) {
        Some(s) => s,
        None => {
            let s = run.join("out");
            fs::create_dir_all(&s)?;
            s
        }
    };
    let written = crate::zipsalvage::extract_salvage(listing, &staging, opts.select.as_deref(), opts.password.as_ref(), ctl)?;
    // 풀린 파일마다 「성공」 줄 (없으면 결과 요약이 0개로 나옴). 놓기 전에 만들어 둬야 상대 경로가 남음
    let rows: Vec<crate::results::Row> = written
        .iter()
        .map(|p| crate::results::Row::new(p.strip_prefix(&staging).unwrap_or(p).to_string_lossy().replace('\\', "/"), crate::results::Status::Ok, crate::results::Why::None))
        .collect();
    fs::create_dir_all(dest_dir)?;
    let mut tops: Vec<(String, bool)> = Vec::new();
    for ent in fs::read_dir(&staging)? {
        let ent = ent?;
        tops.push((ent.file_name().to_string_lossy().into_owned(), ent.file_type()?.is_dir()));
    }
    tops.sort();
    let wrap = opts.mode == Mode::AlwaysFolder || (opts.mode == Mode::Smart && tops.len() > 1);
    let mut placed: Vec<PathBuf> = Vec::new();
    if wrap {
        let stem = archive_stem(&listing.path);
        let target = crate::safemove::place_unique(&staging, dest_dir, &stem, true, Some(&run)).map_err(|e| name_write_err(&stem, e))?;
        crate::platform::set_hidden(&target, false);
        placed.push(target);
    } else {
        for (name, is_dir) in &tops {
            match crate::safemove::place_unique(&staging.join(name), dest_dir, name, *is_dir, Some(&run)).map_err(|e| name_write_err(name, e)) {
                Ok(t) => placed.push(t),
                Err(e) => {
                    // 이번에 놓은 것만 되돌림 (원래 있던 것은 건드리지 않음)
                    for p in &placed {
                        let _ = crate::safemove::remove_any(p);
                    }
                    return Err(e.into());
                }
            }
        }
    }
    let (mut motw_ok, mut motw_failed, mut motw_no_streams) = (0u64, 0u64, false);
    if let Some(zone) = platform::read_zone_identifier(&listing.path) {
        let streams = platform::volume_has_streams(dest_dir);
        motw_no_streams = !streams;
        let mut files = Vec::new();
        for p in &placed {
            motw_files(p, &mut files);
        }
        (motw_ok, motw_failed) = apply_motw_all(&files, &zone, streams, Some(ctl));
    }
    let bytes = total;
    Ok(ExtractReport { files: written.len() as u64, bytes, placed, damaged, rows, motw_applied: motw_ok > 0, motw_failed, motw_no_streams, ..Default::default() })
}

pub fn extract(
    archive: &Path,
    dest_dir: &Path,
    opts: &ExtractOptions,
    ctl: &Control,
    tmp: &TempRoot,
) -> Result<ExtractReport> {
    let listing = crate::open::open_archive_ctl(archive, opts.password.as_ref(), &opts.limits, ctl)?;
    extract_listing(&listing, dest_dir, opts, ctl, tmp)
}

/// 풀지 않고 건너뛴 항목의 이유 (종류마다)
fn unextracted_reason(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::HardLink => t!("하드 링크가 가리키는 파일이 압축 파일 안에 없어서 풀지 않아요"),
        EntryKind::Device => t!("장치 파일은 보안상 풀지 않아요"),
        EntryKind::Fifo => t!("파이프(FIFO) 파일은 보안상 풀지 않아요"),
        EntryKind::Other => t!("알 수 없는 종류의 항목이라 풀지 않아요"),
        _ => t!("심볼릭 링크는 보안상 풀지 않아요"),
    }
}

/// 풀 항목이 하나도 없고 전부 링크·장치·파이프일 때의 안내: 한 종류뿐이면 그 종류를 말하고, 섞였으면 한꺼번에
fn only_unextracted_message(entries: &[crate::model::EntryInfo]) -> &'static str {
    let first = entries.first().map(|e| e.kind).unwrap_or(EntryKind::Symlink);
    if entries.iter().any(|e| e.kind != first) {
        return t!("링크·장치·파이프 같은 항목만 들어 있어요. 보안상 풀지 않아서 풀 파일이 없어요");
    }
    match first {
        EntryKind::HardLink => t!("하드 링크만 들어 있어요. 가리키는 파일이 압축 파일 안에 없어서 풀 파일이 없어요"),
        EntryKind::Device => t!("장치 파일만 들어 있어요. 보안상 풀지 않아서 풀 파일이 없어요"),
        EntryKind::Fifo => t!("파이프 파일만 들어 있어요. 보안상 풀지 않아서 풀 파일이 없어요"),
        EntryKind::Other => t!("링크·장치·파이프 같은 항목만 들어 있어요. 보안상 풀지 않아서 풀 파일이 없어요"),
        _ => t!("심볼릭 링크만 들어 있어요. 링크는 보안상 풀지 않아서 풀 파일이 없어요"),
    }
}

/// 풀기 본문이 끝나도 옮기기·정리·표시 붙이기가 남음. 그 몫을 처음부터 분모에 두어
/// 본문이 끝나는 순간 막대가 99% 이상에 붙지 않게 함 (내려 쓰기 몫과 같은 비율)
fn finish_reserve(bytes: u64) -> u64 {
    crate::safemove::flush_reserve(bytes.max(1))
}

pub fn extract_listing(
    listing: &ArchiveListing,
    dest_dir: &Path,
    opts: &ExtractOptions,
    ctl: &Control,
    tmp: &TempRoot,
) -> Result<ExtractReport> {
    crate::platform::prep_worker_cpu();
    ctl.check()?;
    if listing.salvage {
        return extract_salvage_report(listing, dest_dir, opts, ctl, tmp);
    }
    // 겹침 폭탄: 여러 항목이 같은 데이터를 가리키면 아무것도 쓰기 전에 멈춤 (미리보기·검사·변환도 이 길을 지남)
    if listing.zip_overlap {
        return Err(Error::Unsafe(crate::t!("여러 항목이 같은 데이터를 함께 가리켜요. 조작된 압축 파일 같아요").into()));
    }
    let wall = std::time::Instant::now();
    let pw: Option<&Secret> = opts.password.as_ref().or(listing.password.as_ref());
    let t = prof::start();
    let plan = preflight_sel(listing, &opts.limits, pw.is_some(), opts.select.as_deref())?;
    prof::add(Stage::Preflight, t);
    if listing.entries.is_empty() {
        // 빈 압축 파일: 망가진 것이 아니라 원래 비어 있다고 알림
        return Err(Error::Format(t!("빈 압축 파일이에요. 안에 든 파일이 없어요").into()));
    }
    if plan.items.is_empty() && listing.entries.iter().all(|e| e.kind.is_unextracted()) {
        // 링크·장치·파이프만 든 압축 파일: 보안상 풀지 않으므로 풀 것이 없다고 종류에 맞는 이유와 함께 알림
        return Err(Error::Format(only_unextracted_message(&listing.entries).into()));
    }
    if plan.items.is_empty() {
        return Err(Error::Format(t!("풀 항목이 없어요").into()));
    }
    if opts.mode == Mode::Merge && !opts.test_only {
        let conflicts = merge_conflicts(&plan, dest_dir, &opts.merge);
        if !conflicts.is_empty() {
            return Err(Error::Conflicts(conflicts));
        }
    }
    ctl.begin_phase(ctl.phase());
    let work = plan.declared_total.max(listing.file_len).max(1);
    let wrap = if opts.test_only { 0 } else { finish_reserve(work) };
    ctl.set_total(plan.declared_total.saturating_add(wrap).max(1));
    ctl.files_done.store(0, std::sync::atomic::Ordering::Relaxed);
    ctl.files_total.store(plan.items.iter().filter(|it| it.kind == EntryKind::File).count() as u64, std::sync::atomic::Ordering::Relaxed);
    // FAT32 한 파일 한도
    if !opts.test_only && plan.items.iter().any(|it| it.size > crate::platform::FAT32_MAX_FILE) && crate::platform::is_fat32(dest_dir) {
        return Err(Error::Io(std::io::Error::from(std::io::ErrorKind::FileTooLarge)));
    }
    let run = tmp.new_run()?; // 드롭되면 전부 삭제 (성공/실패/패닉 모두)
    // 5: 대상이 임시 폴더와 다른 드라이브면 대상 폴더 안 숨긴 임시 폴더에 풀기 (못 만들면 원래대로 %LOCALAPPDATA%)
    let staging = match (!opts.test_only).then(|| dest_staging(dest_dir, tmp.path(), &run)).flatten() {
        Some(s) => s,
        None => {
            let s = run.join("out");
            fs::create_dir_all(&s)?;
            s
        }
    };
    // 남은 공간 검사 (고정 크기 한도 대신): 임시 폴더 드라이브와 대상 드라이브 모두에 헤더 합계 + 여유분이 있어야 함
    // 여유분은 시스템 드라이브 1GB, 다른 드라이브 256MB
    let free_of = |p: &Path| opts.limits.free_space_override.or_else(|| crate::diag::sys::free_disk_near(p));
    let reserve = crate::limits::reserve_near(&staging);
    let staging_free = if opts.test_only { None } else { free_of(&staging) };
    if !opts.test_only {
        for (free, r) in [(staging_free, reserve), (free_of(dest_dir), crate::limits::reserve_near(dest_dir))] {
            if let Some(free) = free {
                if plan.declared_total.saturating_add(r) > free {
                    // 「필요」에 여유분도 넣어 「6.0 GB 필요한데 6.2 GB 남았어요」처럼 앞뒤가 안 맞는 말이 안 나오게
                    return Err(Error::NoSpace { need: plan.declared_total.saturating_add(r), free });
                }
            }
        }
    }

    let mut sink = Sink {
        staging: staging.clone(),
        limits: &opts.limits,
        ctl,
        archive_len: listing.file_len,
        total_written: 0,
        files: 0,
        dirs: 0,
        buf: vec![0u8; 64 * 1024],
        discard: opts.test_only,
        space_left: staging_free.map(|f| f.saturating_sub(reserve)).unwrap_or(u64::MAX),
        declared: plan.declared_total,
        skip_damaged: opts.skip_damaged,
        outer_trailer_bad: false,
        damaged: Vec::new(),
        damage_why: HashMap::new(),
        shared_total: None,
        capture: opts.capture.clone(),
        tap: opts.tap.clone().filter(|_| opts.test_only),
        closer: None,
        ensured_dirs: Arc::new(Mutex::new(HashSet::new())),
        defer_small: true,
        progress_by_input: false,
        stream_cut: listing.stream_cut,
    };
    if !opts.test_only {
        sink.closer = Some(ClosePool::new());
        sink.mark_ensured(&staging);
    }

    // 어느 길로 끝나든(성공·오류·검사만) 세부 단계를 지운다
    struct StepReset<'c>(&'c Control);
    impl Drop for StepReset<'_> {
        fn drop(&mut self) {
            self.0.set_step(Step::None);
        }
    }
    let _step_reset = StepReset(ctl);
    ctl.set_step(if opts.test_only { Step::Test } else { Step::Write });
    let extracted = match crate::diag::catch_worker(|| match listing.kind {
        ArchiveKind::Zip => extract_zip_into(listing, &plan, &mut sink, pw),
        ArchiveKind::SevenZ => extract_7z_into(listing, &plan, &mut sink, pw),
        ArchiveKind::Rar => crate::rar::extract(listing, &plan, &mut sink, pw),
        ArchiveKind::Tar(c) => crate::tarfmt::extract_tar(&listing.parts, c, &plan, &mut sink),
        ArchiveKind::Single(c) => crate::tarfmt::extract_single(&listing.parts, c, &plan, &mut sink),
        ArchiveKind::Iso => crate::iso::extract(listing, &plan, &mut sink, None),
        ArchiveKind::Engine(f) => crate::engine::extract(&listing.parts, f, &plan, &mut sink, pw),
    }) {
        Ok(r) => r,
        Err(_) if sink.files > 0 || !sink.damaged.is_empty() => Ok(()),
        Err(_) => Err(Error::Damaged(t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into())),
    };
    if sink.closer.is_some() {
        ctl.set_step(Step::CloseWait);
    }
    let t = prof::start();
    let closed = sink.finish_closes();
    prof::add(Stage::CloseFinish, t);
    match (extracted, closed) {
        // 검사만 할 때는 만든 파일이 없으므로 「(만들던 파일은 지웠어요)」를 붙이지 않는다. 손상 분류(InvalidData)는 그대로
        (Err(Error::Io(io)), _) if opts.test_only && crate::error::is_corrupt(&io) && !crate::error::is_disk_full(&io) => {
            return Err(Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, crate::error::Plain(t!("압축 파일의 데이터가 손상됐어요 (검사값이 맞지 않아요). 파일을 다시 받아 보세요").into()))));
        }
        (Err(e), _) => return Err(e),
        (Ok(()), Err(e)) => return Err(e),
        (Ok(()), Ok(())) => {}
    }
    ctl.check()?;
    // 목록의 파일 수와 실제로 쓴(또는 손상으로 적은) 수를 맞춰 본다. 어느 형식이든 말없이 빠진 파일이 있으면 성공으로 끝내지 않음
    let planned_files = plan.items.iter().filter(|it| it.kind == EntryKind::File).count() as u64;
    let accounted = sink.files.saturating_add(sink.damaged.len() as u64);
    if accounted < planned_files {
        return Err(Error::Damaged(t!("목록에 있는 파일 {a0}개 중 {a1}개를 풀지 못했어요. 압축 파일이 잘렸거나 손상됐을 수 있어요", a0 = planned_files, a1 = planned_files - accounted)));
    }
    if opts.test_only {
        let rows = plan_rows(&plan, &sink, None);
        return Ok(ExtractReport { files: sink.files, dirs: sink.dirs, bytes: sink.total_written, skipped: plan.skipped, renamed: plan.renamed, weak_crypto: plan.any_weak, damaged: sink.damaged, case_renamed: plan.case_renamed, mac_skipped: plan.mac_skipped, rows, outer_trailer_bad: sink.outer_trailer_bad, stream_cut: sink.stream_cut, ..Default::default() });
    }

    // 손상된 파일만 있었으면 놓을 것이 없음 (임시 폴더는 드롭으로 정리)
    if sink.files == 0 && sink.dirs == 0 && !sink.damaged.is_empty() {
        let rows = plan_rows(&plan, &sink, None);
        return Ok(ExtractReport { damaged: sink.damaged, skipped: plan.skipped, case_renamed: plan.case_renamed, mac_skipped: plan.mac_skipped, rows, outer_trailer_bad: sink.outer_trailer_bad, stream_cut: sink.stream_cut, ..Default::default() });
    }
    // 대상 폴더를 이번에 새로 만들었다면, 놓기가 실패(공간 부족 등)했을 때 빈 폴더도 남기지 않는다
    let created = create_dir_tracked(dest_dir)?;
    // 마무리 몫은 본문 시작 때 분모에 이미 넣음. 여기서 분모를 늘리면 막대가 99%에 붙고 옮기는 동안 그대로 있음
    let wrap_step = wrap / 4;
    ctl.set_step(Step::FolderTimes);
    let t = prof::start();
    restore_folder_times(&plan, &staging);
    prof::add(Stage::FolderTimes, t);
    ctl.add_done(wrap_step);
    ctl.set_step(Step::Place);
    let t = prof::start();
    let mut tally = MergeTally::default();
    let phase_before_place = ctl.phase();
    let placed_result = crate::safemove::with_save_progress(ctl, || {
        if opts.mode == Mode::Merge {
            merge_place(&staging, dest_dir, &opts.merge, &run, &mut tally, ctl)
        } else {
            place(&plan, &staging, dest_dir, &listing.path, opts.mode, &run)
        }
    });
    prof::add(Stage::Place, t);
    if ctl.phase() == phase_before_place {
        ctl.add_done(wrap_step);
    }
    let (placed, topmap) = match placed_result {
        Ok(p) => p,
        Err(e) => {
            // 합쳐 풀기에서 이미 바꿔 놓은 파일은 남으므로 인터넷 표시를 붙인다
            if !tally.replaced.is_empty() {
                if let Some(zone) = platform::read_zone_identifier(&listing.path) {
                    apply_motw_all(&tally.replaced, &zone, platform::volume_has_streams(dest_dir), None);
                }
            }
            remove_created_dirs(&created);
            return Err(e);
        }
    };

    // 여기부터는 되돌릴 수 없음 (이미 최종 위치). MOTW 는 best-effort.
    // 실패는 세어 끝난 화면에 알린다. 스트림을 못 담는 드라이브면 쓰지 않고 모두 실패로 셈
    let (mut motw_ok, mut motw_failed, mut motw_no_streams) = (0u64, 0u64, false);
    let t = prof::start();
    if let Some(zone) = platform::read_zone_identifier(&listing.path) {
        ctl.set_step(Step::Motw);
        let motw_n = sink.files.max(1);
        ctl.add_total(motw_n);
        ctl.files_done.store(0, std::sync::atomic::Ordering::Relaxed);
        ctl.files_total.store(motw_n, std::sync::atomic::Ordering::Relaxed);
        let streams = platform::volume_has_streams(dest_dir);
        motw_no_streams = !streams;
        let mut files = Vec::new();
        for p in &placed {
            motw_files(p, &mut files);
        }
        (motw_ok, motw_failed) = apply_motw_all(&files, &zone, streams, Some(ctl));
    }
    let motw_applied = motw_ok > 0;
    prof::add(Stage::Motw, t);
    if plan.items.iter().any(|it| it.attrs != 0) {
        ctl.set_step(Step::Attrs);
    }
    let t = prof::start();
    // MOTW를 붙인 다음 읽기 전용을 건다. 원래 있던 파일/폴더에는 손대지 않는다.
    for it in plan.items.iter().filter(|it| it.attrs != 0) {
        // 이번에 새로 놓은 가장 가까운 상위 항목을 찾음 (합쳐 풀기에서는 원래 있던 폴더 아래 파일 하나하나일 수 있음)
        let found = (1..=it.comps.len()).rev().find_map(|n| topmap.get(&it.comps[..n].join("/")).map(|p| (n, p)));
        if let Some((n, top)) = found {
            let final_path = it.comps[n..].iter().fold(top.clone(), |p, c| p.join(c));
            platform::restore_safe_attributes(&final_path, it.attrs, it.kind == EntryKind::Dir);
        }
    }
    // 실기: 실시간 백신은 쓰는 동안 위험 파일을 찾아도 옮긴 뒤에야 막을 수 있어 「모두 풀었어요」만 보였다.
    // 실행·스크립트 등 위험한 이름만 한 번 열어 보고, 백신이 막으면(ERROR_VIRUS_INFECTED 등) 알려 준다 (내용은 읽지 않음)
    prof::add(Stage::Attrs, t);
    let t = prof::start();
    let mut av_blocked = Vec::new();
    let risky_file = |it: &&Planned| it.kind == EntryKind::File && !crate::risky::check_name(it.comps.last().map(String::as_str).unwrap_or("")).is_empty();
    if plan.items.iter().any(|it| risky_file(&it)) {
        ctl.set_step(Step::AvCheck);
    }
    for it in plan.items.iter().filter(risky_file) {
        let found = (1..=it.comps.len()).rev().find_map(|n| topmap.get(&it.comps[..n].join("/")).map(|p| (n, p)));
        if let Some((n, top)) = found {
            let final_path = it.comps[n..].iter().fold(top.clone(), |p, c| p.join(c));
            if platform::av_blocked(&final_path) {
                av_blocked.push(it.comps.join("/"));
            }
        }
    }
    prof::add(Stage::AvCheck, t);
    let rows = plan_rows(&plan, &sink, Some(&tally));
    // 임시 폴더 정리 (예전엔 함수 끝에서 드롭으로 지웠음 — 같은 일을 단계 표시와 함께 여기서)
    ctl.set_step(Step::Cleanup);
    let t = prof::start();
    drop(run);
    prof::add(Stage::Cleanup, t);
    let total = ctl.total.load(std::sync::atomic::Ordering::Relaxed);
    let done = ctl.done.load(std::sync::atomic::Ordering::Relaxed);
    if done < total {
        ctl.add_done(total - done);
    } else if done > total {
        ctl.set_total(done.max(1));
    }
    if prof::on() {
        prof::dump(wall.elapsed().as_secs_f64(), &format!("files\t{}\t{}\nbytes\t{}\t0\n", sink.files, sink.dirs, sink.total_written));
    }
    Ok(ExtractReport {
        av_blocked,
        rows,
        placed,
        files: sink.files,
        dirs: sink.dirs,
        bytes: sink.total_written,
        skipped: plan.skipped,
        renamed: plan.renamed,
        motw_applied,
        motw_failed,
        motw_no_streams,
        weak_crypto: plan.any_weak,
        damaged: sink.damaged,
        case_renamed: plan.case_renamed,
        overwritten: tally.overwritten,
        kept_existing: tally.skipped,
        kept_both: tally.kept_both,
        mac_skipped: plan.mac_skipped,
        outer_trailer_bad: sink.outer_trailer_bad,
        stream_cut: sink.stream_cut,
    })
}

/// 항목별 결과 줄
fn plan_rows(plan: &Plan, sink: &Sink, tally: Option<&MergeTally>) -> Vec<crate::results::Row> {
    let facts = crate::results::Facts {
        damaged: &sink.damaged,
        damage_why: Some(&sink.damage_why),
        case_renamed: &plan.case_renamed,
        merge_skipped: tally.map(|t| &t.skipped_paths),
        merge_kept_both: tally.map(|t| &t.kept_both_paths),
        merge_overwritten: tally.map(|t| &t.overwritten_paths),
    };
    crate::results::build_rows(plan.items.iter().map(|it| (it.raw_name.as_str(), it.comps.join("/"), it.win_renamed.clone(), it.kind == EntryKind::File)), &plan.skipped, &plan.mac_paths, &facts)
}

#[derive(Default)]
struct MergeTally {
    overwritten: u64,
    skipped: u64,
    kept_both: u64,
    /// 결과 목록용 대상 기준 '/' 경로
    skipped_paths: HashSet<String>,
    kept_both_paths: HashMap<String, String>,
    overwritten_paths: HashSet<String>,
    /// 바꿔 놓은 파일의 최종 경로 (중간에 멈춰도 남긴다: 원래 파일은 이미 휴지통에 있음)
    replaced: Vec<PathBuf>,
}

/// 합쳐 풀 때 같은 이름 파일이 이미 있고 아직 정하지 않은 것 (대상 폴더 기준 '/' 경로)
fn merge_conflicts(plan: &Plan, dest: &Path, choices: &MergeChoices) -> Vec<String> {
    let mut out = Vec::new();
    for it in plan.items.iter().filter(|it| it.kind == EntryKind::File) {
        let rel = it.comps.join("/");
        let target = it.comps.iter().fold(dest.to_path_buf(), |p, c| p.join(c));
        if fs::symlink_metadata(&target).is_ok_and(|m| m.is_file()) && choices.get(&rel).is_none() {
            out.push(rel);
        }
    }
    out
}

/// 합쳐 풀기 덮어쓰기에서 잠깐 치워 둔 옛 파일 하나 (BUG-5): 원래 자리, 치워 둔 자리, 그 자리에 놓은 새 파일
struct HeldOld {
    original: PathBuf,
    held: PathBuf,
    placed: PathBuf,
}

fn recycle_refused_io() -> std::io::Error {
    crate::error::plain_io(t!("원래 파일을 휴지통으로 보내지 못해서 덮어쓰지 않았어요"))
}

/// 덮어쓸 옛 파일을 휴지통으로 보내지 않고 같은 폴더의 치워 둔 이름으로 옮긴 뒤 새 파일을 놓는다 (BUG-5).
/// 휴지통이 없는 곳이면 예전처럼 시작하기 전에 거절한다 (윈도우가 영구히 지울 수 있어서).
/// 다른 프로그램이 잠근 파일은 윈도우에서 옮기지 못하므로 여기서 멈추고, 파일은 그대로 있다.
/// 실패하면 예전과 같은 문구 「「이름」 파일에서 멈췄어요: …」를 낸다.
fn overwrite_holding_old(from: &Path, here: &Path, rel: &str, run: &crate::tempdir::TempRun, held: &mut Vec<HeldOld>) -> Result<PathBuf> {
    let stop = |e: std::io::Error| -> Error { crate::error::plain_io(t!("「{a0}」 파일에서 멈췄어요: {a1}", a0 = here.display(), a1 = crate::error::io_plain(&e))).into() };
    if !platform::has_recycle_bin(here) || !platform::fits_recycle_bin(here) {
        return Err(stop(recycle_refused_io()));
    }
    let h = crate::safemove::hold_aside(here).map_err(|_| stop(recycle_refused_io()))?;
    match crate::safemove::place_unique(from, here.parent().unwrap_or(Path::new(".")), &here.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), false, Some(run)) {
        Ok(t) => {
            held.push(HeldOld { original: here.to_path_buf(), held: h, placed: t.clone() });
            Ok(t)
        }
        Err(e) => {
            // 새 파일을 놓지 못했으면 옛 파일을 바로 되돌린다
            let _ = crate::safemove::restore_held(&h, here);
            Err(name_write_err(rel, e))
        }
    }
}

/// 합치기가 다 끝난 뒤: 치워 둔 옛 파일을 예전처럼 휴지통으로 보낸다.
/// 보내지 못하면 그 파일과 아직 못 보낸 뒤 파일은 새 파일을 치우고 옛 파일을 되돌린 뒤, 예전과 같은 문구로 멈춘다.
/// 이미 휴지통으로 간 앞 파일은 끝난 덮어쓰기라 그대로 둔다.
fn finish_held(held: &[HeldOld], replaced: &mut Vec<PathBuf>) -> Result<()> {
    for (i, h) in held.iter().enumerate() {
        if platform::move_to_recycle_bin(&h.held).is_err() {
            for h2 in held[i..].iter().rev() {
                let _ = crate::safemove::remove_any(&h2.placed);
                let _ = crate::safemove::restore_held(&h2.held, &h2.original);
            }
            return Err(crate::error::plain_io(t!("「{a0}」 파일에서 멈췄어요: {a1}", a0 = h.original.display(), a1 = crate::error::io_plain(&recycle_refused_io()))).into());
        }
        replaced.push(h.placed.clone());
    }
    Ok(())
}

/// 합치기가 실패·취소됐을 때: 이번에 놓은 새 파일을 치우고, 치워 둔 옛 파일을 원래 자리로 되돌린다 (BUG-5).
fn rollback_merge(new_roots: &[(String, PathBuf)], held: &[HeldOld]) {
    for (_, p) in new_roots {
        let _ = crate::safemove::remove_any(p);
    }
    for h in held.iter().rev() {
        let _ = crate::safemove::restore_held(&h.held, &h.original);
    }
}

/// 임시 폴더의 결과를 기존 폴더 안에 합쳐 놓는다. 원래 있던 파일은 정해 준 대로만 다룬다.
/// 돌려주는 목록/지도는 '이번에 새로 놓은 것'뿐이라 MOTW·속성이 원래 파일에 붙지 않는다.
fn merge_place(staging: &Path, dest: &Path, choices: &MergeChoices, run: &crate::tempdir::TempRun, tally: &mut MergeTally, ctl: &Control) -> Result<(Vec<PathBuf>, HashMap<String, PathBuf>)> {
    // conc4: 같은 폴더에 동시에 합쳐 풀면 서로의 파일을 치워 파일이 빠질 수 있어, 놓는 단계만 한 번에 하나씩
    let _guard = crate::destlock::lock_dest(dest, ctl)?;
    let mut new_roots: Vec<(String, PathBuf)> = Vec::new();
    // BUG-5: 덮어쓸 옛 파일은 바로 휴지통으로 보내지 않고 같은 폴더에 치워 둔다.
    // 도중에 실패·취소되면 새 파일을 치우고 옛 파일을 되돌리며, 다 놓였을 때만 휴지통으로 보낸다.
    let mut held: Vec<HeldOld> = Vec::new();
    if let Err(e) = merge_dir(staging, dest, "", choices, run, tally, &mut new_roots, &mut held) {
        rollback_merge(&new_roots, &held);
        return Err(e);
    }
    // 휴지통으로 보내다 멈춘 경우: finish_held 가 아직 못 보낸 것만 되돌리므로 여기서 다시 되돌리지 않는다
    finish_held(&held, &mut tally.replaced)?;
    let placed = new_roots.iter().map(|(_, p)| p.clone()).collect();
    Ok((placed, new_roots.into_iter().collect()))
}

fn merge_dir(src: &Path, dst: &Path, rel: &str, choices: &MergeChoices, run: &crate::tempdir::TempRun, tally: &mut MergeTally, new_roots: &mut Vec<(String, PathBuf)>, held: &mut Vec<HeldOld>) -> Result<()> {
    let mut ents: Vec<_> = fs::read_dir(src)?.collect::<std::io::Result<_>>()?;
    ents.sort_by_key(|e| e.file_name());
    for ent in ents {
        let name = ent.file_name().to_string_lossy().into_owned();
        let r = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        let is_dir = ent.file_type()?.is_dir();
        let here = dst.join(&name);
        match fs::symlink_metadata(&here) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let t = crate::safemove::place_unique(&ent.path(), dst, &name, is_dir, Some(run)).map_err(|e| name_write_err(&r, e))?;
                new_roots.push((r, t));
            }
            Err(e) => return Err(e.into()),
            Ok(m) if is_dir && m.is_dir() && !m.is_symlink() => merge_dir(&ent.path(), &here, &r, choices, run, tally, new_roots, held)?,
            Ok(m) => {
                let choice = if !is_dir && m.is_file() { choices.get(&r).unwrap_or(Resolve::KeepBoth) } else { Resolve::KeepBoth };
                match choice {
                    Resolve::Skip => {
                        tally.skipped += 1;
                        tally.skipped_paths.insert(r);
                    }
                    Resolve::KeepBoth => {
                        let t = crate::safemove::place_unique(&ent.path(), dst, &name, is_dir, Some(run)).map_err(|e| name_write_err(&r, e))?;
                        if !is_dir {
                            tally.kept_both_paths.insert(r.clone(), t.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                        }
                        new_roots.push((r, t));
                        tally.kept_both += 1;
                    }
                    Resolve::Overwrite => {
                        // 어느 파일에서 막혔는지 알려 줌 (다른 프로그램이 잠근 파일 등). 이유는 그대로 이어 붙임
                        // BUG-5: 옛 파일은 치워 두기만 하고, 휴지통으로는 합치기가 다 끝난 뒤 보냄
                        let t = overwrite_holding_old(&ent.path(), &here, &r, run, held)?;
                        tally.overwritten_paths.insert(r.clone());
                        new_roots.push((r, t));
                        tally.overwritten += 1;
                    }
                }
            }
        }
    }
    Ok(())
}

/// 한글 등 ASCII 가 아닌 ZIP 암호의 두 번째 후보: 옛 윈도우 압축 프로그램들이 쓰는 CP949 바이트
/// (UTF-8 로 먼저 해 보고 틀리면 한 번만 이것으로 다시 해 본다)
pub(crate) fn zip_password_alt(p: &Secret) -> Option<Secret> {
    let s = std::str::from_utf8(p.as_bytes()).ok()?;
    if s.is_ascii() {
        return None;
    }
    let (b, _, bad) = encoding_rs::EUC_KR.encode(s);
    if bad {
        return None;
    }
    let mut v = b.into_owned();
    let alt = Secret::from_bytes(&v);
    zeroize::Zeroize::zeroize(&mut v);
    Some(alt)
}

/// 풀기 전에 ZIP 항목이 우리가 풀 수 있는 방식인지 확인. 모르는 방식·우리가 못 푸는 PKWARE 강력 암호화(3DES·인증서 등)를
/// '망가졌다'·'암호가 틀렸다' 대신 '지원하지 않는 방식' 이라고 알리고, 아무것도 풀기 전에 멈춘다.
/// PKWARE 강력 암호화 중 암호 + AES 는 부터 푼다 (`zipstrong`).
#[allow(deprecated)] // zip 9.6: Unsupported(n) 대신 상수를 쓰라지만 모르는 번호를 꺼낼 방법이 이것뿐
fn zip_check_supported<R: Read + std::io::Seek>(za: &mut zip::ZipArchive<R>, it: &Planned) -> Result<()> {
    let mut e = za.by_index_raw(it.index).map_err(|e| zip_entry_err(it, e))?;
    if let zip::CompressionMethod::Unsupported(m) = e.compression() {
        return Err(Error::Unsupported(t!("「{a0}」은(는) 이 프로그램이 모르는 ZIP 압축 방식이에요 (방식 번호 {a1})", a0 = it.raw_name, a1 = m)));
    }
    // 일반 목적 비트 6 = PKWARE 강력 암호화 (SES): 머리말만 읽어 우리가 푸는 방식인지 본다
    if e.flags().as_u16() & 0x40 != 0 {
        let (crc, size) = (e.crc32(), e.size());
        match crate::zipstrong::read_header(&mut e, crc, size) {
            Ok(_) => {}
            Err(crate::zipstrong::SesError::Unsupported(alg)) => {
                return Err(Error::Unsupported(ses_unsupported(it, alg)));
            }
            Err(_) => return Err(Error::Damaged(t!("'{a0}' 의 암호 정보가 손상됐어요", a0 = it.raw_name))),
        }
    }
    Ok(())
}

/// 「손상된 파일만 빼고 풀기」에서 앞 머리말이 지워진 항목: 끝 목록의 위치·크기로 데이터를 찾아 검사값이 맞을 때만 푼다
/// (고치기와 같은 [`crate::ziprepair::find_lost_data`]). 풀면서 검사값을 한 번 더 확인한다. 찾지 못하면 false (손상으로 남김).
fn zip_lost_header_entry<R: Read + std::io::Seek>(za: &zip::ZipArchive<R>, listing: &ArchiveListing, it: &Planned, sink: &mut Sink<'_>) -> Result<bool> {
    use std::io::Seek;
    let Ok(d) = za.by_index_data(it.index) else { return Ok(false) };
    let method = match d.compression() {
        zip::CompressionMethod::Stored => 0u16,
        zip::CompressionMethod::Deflated => 8,
        _ => return Ok(false),
    };
    if d.encrypted() {
        return Ok(false);
    }
    let (off, nl, cdh, csize, size, crc) = (d.header_start(), d.name_raw().len() as u64, d.central_header_start(), d.compressed_size(), d.size(), d.crc32());
    let mut r = crate::open::zip_listing_reader(listing)?;
    let len = r.seek(std::io::SeekFrom::End(0))?;
    // 끝 목록 머리의 덧붙임 길이 (앞 머리말도 보통 같은 길이)
    let mut h = [0u8; 46];
    r.seek(std::io::SeekFrom::Start(cdh))?;
    let xl = if r.read_exact(&mut h).is_ok() && &h[..4] == b"PK\x01\x02" { u16::from_le_bytes([h[30], h[31]]) as u64 } else { 0 };
    let Some(data) = crate::ziprepair::find_lost_data(&mut r, len, off, nl, &[xl], method, csize, size, crc, sink.ctl)? else { return Ok(false) };
    r.seek(std::io::SeekFrom::Start(data))?;
    let take = r.take(csize);
    let inner: Box<dyn Read + '_> = if method == 0 { Box::new(take) } else { Box::new(flate2::read::DeflateDecoder::new(take)) };
    let mut cr = crate::ziprepair::CheckedRead::new(inner, crc, size);
    sink.write_file(it, &mut cr)?;
    Ok(true)
}

/// 항목 하나의 머리말을 읽지 못함 (그 자리가 0 등으로 지워짐): 압축 파일 전체가 아니라 그 항목의 손상으로
fn zip_entry_err(it: &Planned, e: zip::result::ZipError) -> Error {
    match e {
        zip::result::ZipError::InvalidArchive(_) => Error::Damaged(t!("'{a0}' 데이터가 손상되었어요", a0 = it.raw_name)),
        e => e.into(),
    }
}

fn ses_unsupported(it: &Planned, alg: &str) -> String {
    let a1 = if alg == crate::zipstrong::CERT { t!("인증서 방식").to_string() } else { alg.to_string() };
    t!("「{a0}」은(는) 지원하지 않는 특수 암호화({a1})로 잠겨 있어 풀 수 없어요. 만든 프로그램으로 열어 주세요", a0 = it.raw_name, a1 = a1)
}

/// PKWARE 강력 암호화(SES, 암호 + AES) 항목 하나 풀기.
/// 암호 확인은 `zipstrong`(확인 값 CRC32)이 하므로 틀리면 WrongPassword, 그 뒤의 오류는 데이터 손상이다.
/// 압축 해제·CRC 검사는 zip 크레이트가 그대로 한다(풀린 데이터 앞에 암호 없는 머리말을 붙여 넘김).
fn zip_ses_write<R: Read + std::io::Seek>(za: &mut zip::ZipArchive<R>, it: &Planned, pw: &[u8], sink: &mut Sink<'_>) -> Result<()> {
    use crate::zipstrong::{self as ses, SesError};
    let mut raw = za.by_index_raw(it.index)?;
    let (crc, size, csize, flags) = (raw.crc32(), raw.size(), raw.compressed_size(), raw.flags().as_u16());
    #[allow(deprecated)]
    let method = raw.compression().to_u16();
    let damaged = || Error::Damaged(t!("'{a0}' 의 암호 정보가 손상됐어요", a0 = it.raw_name));
    let h = ses::read_header(&mut raw, crc, size).map_err(|e| match e {
        SesError::Unsupported(alg) => Error::Unsupported(ses_unsupported(it, alg)),
        _ => damaged(),
    })?;
    let cbc = h.unlock(pw).map_err(|e| if e == SesError::WrongPassword { Error::WrongPassword } else { damaged() })?;
    let clen = csize.checked_sub(h.len).ok_or_else(damaged)?;
    let dec = ses::Reader::new(&mut raw, cbc, clen).map_err(|_| damaged())?;
    let mut src = std::io::Cursor::new(ses::plain_local_header(method, flags)).chain(dec);
    let o = zip::ZipReadOptions::new().override_compressed_size(clen).override_uncompressed_size(size).override_crc(crc);
    let mut ze = zip::read::read_zipfile_from_stream_with_options(&mut src, o)?.ok_or_else(damaged)?;
    sink.write_file(it, &mut ze)
}

/// 첫 암호로 풀다 난 오류 중 두 번째 암호(CP949)로 다시 해 볼 것
fn zip_retry_with_alt(e: &Error) -> bool {
    match e {
        Error::WrongPassword | Error::Damaged(_) => true,
        Error::Io(io) => crate::error::is_corrupt(io),
        _ => false,
    }
}

/// ZipCrypto 틀린 암호 (앞 검사 1바이트 우연 통과)
fn zip_weak_wrong(e: Error, weak_unconfirmed: bool) -> Error {
    if weak_unconfirmed && zip_retry_with_alt(&e) {
        Error::WrongPassword
    } else {
        e
    }
}

fn extract_zip_into(listing: &ArchiveListing, plan: &Plan, sink: &mut Sink<'_>, pw: Option<&Secret>) -> Result<()> {
    let t = prof::start();
    let mut za = crate::open::zip_open_listing(listing)?;
    prof::add(Stage::Open, t);
    for it in plan.items.iter().filter(|i| i.kind == EntryKind::File) {
        if let Err(e) = zip_check_supported(&mut za, it) {
            if !sink.can_skip(it, &e) {
                return Err(e);
            }
        }
    }
    // 지금 쓰는 암호 바이트. 한글 암호는 UTF-8 → (틀리면 한 번만) CP949 로 바꿔 본 뒤 계속 그것을 쓴다
    // 암호 없는 ZIP 에 파일이 많으면 여러 일꾼이 항목을 나눠 푼다 (항목마다 따로 압축돼 있어 서로 기다릴 일이 없음)
    let workers = zip_parallel_workers(plan, sink);
    if workers > 1 {
        let meta = za.metadata();
        drop(za);
        return extract_zip_parallel(listing, &plan.items, plan, sink, workers, None, meta);
    }
    let mut cur: Option<Secret> = pw.cloned();
    let mut alt: Option<Secret> = pw.and_then(zip_password_alt);
    let mut confirmed = false; // 한 항목이라도 이 암호로 제대로 풀렸음
    let mut first_err: Option<Error> = None;
    for (pos, it) in plan.items.iter().enumerate() {
        sink.ctl.check()?;
        // 암호 ZIP: 앞 파일로 암호가 맞는 것을 확인했으면 나머지는 여러 일꾼이 같은 암호로 푼다 (AES 는 파일마다 키 계산이 무거움)
        if confirmed {
            let rest = &plan.items[pos..];
            let workers = zip_parallel_count(rest, sink);
            if workers > 1 {
                let meta = za.metadata();
                drop(za);
                return extract_zip_parallel(listing, rest, plan, sink, workers, cur.as_ref(), meta);
            }
        }
        match it.kind {
            EntryKind::Dir => sink.make_dir(it)?,
            EntryKind::File if it.encrypted => loop {
                let p = cur.as_ref().ok_or(Error::PasswordRequired)?;
                let before = sink.total_written;
                let damaged_before = sink.damaged.len();
                let ses = za.by_index_raw(it.index)?.flags().as_u16() & 0x40 != 0;
                let r = if ses {
                    zip_ses_write(&mut za, it, p.as_bytes(), sink)
                } else { match za.by_index_decrypt(it.index, p.as_bytes()) {
                    Ok(mut ze) => sink.write_file(it, &mut ze).map_err(|e| zip_decrypt_read_err(it, e)),
                    Err(e) => Err(e.into()),
                } };
                match r {
                    Ok(()) => {
                        confirmed = true;
                        break;
                    }
                    // ZipCrypto 앞 검사 우연 통과
                    Err(e) if !confirmed && alt.is_some() && zip_retry_with_alt(&e) => {
                        // 쓰다 만 파일을 지우고 CP949 암호로 한 번만 다시
                        let path = sink.target(&it.comps);
                        sink.discard_partial(Some(path), sink.total_written - before);
                        sink.damaged.truncate(damaged_before);
                        cur = alt.take();
                        first_err = Some(e);
                    }
                    // 두 번째 암호 앞 검사 실패: 첫 오류 안내
                    Err(Error::WrongPassword) if first_err.is_some() => return Err(zip_weak_wrong(first_err.take().unwrap_or(Error::WrongPassword), it.weak_crypto && !confirmed)),
                    Err(e) => return Err(zip_weak_wrong(e, it.weak_crypto && !confirmed)),
                }
            },
            EntryKind::File => {
                let failed = match za.by_index(it.index).map_err(|e| zip_entry_err(it, e)) {
                    Ok(mut ze) => {
                        sink.write_file(it, &mut ze)?;
                        None
                    }
                    Err(e) => Some(e),
                };
                if let Some(e) = failed {
                    if !sink.can_skip(it, &e) {
                        return Err(e);
                    }
                    if !zip_lost_header_entry(&za, listing, it, sink)? {
                        sink.note_damaged(it, &e);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// ZIP 을 여러 일꾼으로 풀 수 있으면 일꾼 수, 아니면 1.
/// 암호가 있으면 처음부터는 쓰지 않음(암호 재시도가 필요, 암호를 확인한 뒤에 `zip_parallel_count`). 미리 보기·흘려보내기에도 쓰지 않음(순서). 파일이 적으면 한 줄이 더 빠름.
fn zip_parallel_workers(plan: &Plan, sink: &Sink<'_>) -> usize {
    if plan.items.iter().any(|i| i.encrypted) {
        return 1;
    }
    zip_parallel_count(&plan.items, sink)
}

/// `items` 를 여러 일꾼으로 풀 때 일꾼 수 (암호 여부는 보지 않음)
fn zip_parallel_count(items: &[Planned], sink: &Sink<'_>) -> usize {
    if sink.capture.is_some() {
        return 1;
    }
    // 받개는 항목 이름별로 쌓으므로, 받개가 허락하고 파일 이름이 모두 다를 때만 나눠 푼다 (같은 이름이 둘이면 한 줄로 풀 때의 순서가 필요)
    if let Some(t) = &sink.tap {
        if !t.parallel_ok() || !file_names_unique(items) {
            return 1;
        }
    }
    let files = items.iter().filter(|i| i.kind == EntryKind::File).count();
    if files < ZIP_PAR_MIN_FILES {
        return 1;
    }
    if let Some(n) = std::env::var("HZ_ZIP_X_WORKERS").ok().and_then(|v| v.parse::<usize>().ok()) {
        return n.clamp(1, 16);
    }
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    cpus.saturating_sub(1).clamp(1, ZIP_PAR_MAX_WORKERS).min(files / 16 + 1)
}
fn file_names_unique(items: &[Planned]) -> bool {
    let mut seen = std::collections::HashSet::with_capacity(items.len());
    items.iter().filter(|i| i.kind == EntryKind::File).all(|i| seen.insert(i.raw_name.as_str()))
}
/// 이보다 파일이 적으면 여러 일꾼을 쓰지 않음
const ZIP_PAR_MIN_FILES: usize = 64;
/// ZIP 풀기 일꾼 상한 (디스크·백신이 감당하는 정도)
const ZIP_PAR_MAX_WORKERS: usize = 8;
/// 일꾼이 한 번에 가져가는 항목 수 (가까운 항목끼리 읽어 디스크를 덜 오감)
const ZIP_PAR_CHUNK: usize = 32;

/// `items` (계획의 뒷부분일 수 있음) 를 여러 일꾼으로 푼다. `pw` 는 이미 맞는 것을 확인한 암호
/// `meta` 는 이미 읽은 중앙 목록. 일꾼마다 파일만 따로 열고 목록은 나눠 쓴다 (예전엔 일꾼마다 중앙 목록을 다시 읽어 항목이 많으면 시간·메모리가 일꾼 수만큼 늘었음)
fn extract_zip_parallel(listing: &ArchiveListing, items: &[Planned], plan: &Plan, sink: &mut Sink<'_>, workers: usize, pw: Option<&Secret>, meta: Arc<zip::read::ZipArchiveMetadata>) -> Result<()> {
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    // 폴더 항목은 먼저 (한 줄로 풀 때와 같은 폴더가 생김)
    for it in items.iter().filter(|i| i.kind == EntryKind::Dir) {
        sink.make_dir(it)?;
    }
    let files: Vec<(usize, &Planned)> = items.iter().enumerate().filter(|(_, i)| i.kind == EntryKind::File).collect();
    let shared = Arc::new(AtomicU64::new(sink.total_written));
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    // 가장 앞 항목의 오류를 알림 (한 줄로 풀 때와 같은 오류가 나오도록)
    let first_err: Mutex<Option<(usize, Error)>> = Mutex::new(None);
    let results: Mutex<Vec<(u64, u64, Vec<String>, HashMap<String, crate::results::Why>)>> = Mutex::new(Vec::new());
    let fail = |k: usize, e: Error| {
        stop.store(true, Ordering::Relaxed);
        let mut g = first_err.lock().unwrap_or_else(|p| p.into_inner());
        if g.as_ref().is_none_or(|(ok, _)| k < *ok) {
            *g = Some((k, e));
        }
    };
    let (limits, ctl, staging, archive_len, space_left, declared, skip_damaged, buf_len) =
        (sink.limits, sink.ctl, sink.staging.clone(), sink.archive_len, sink.space_left, sink.declared, sink.skip_damaged, sink.buf.len().max(4096));
    let discard = sink.discard;
    let tap = sink.tap.clone();
    let closer = sink.closer.clone();
    let dirs = sink.ensured_dirs.clone();
    let prio = platform::current_thread_priority();
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| {
                platform::set_current_thread_priority(prio);
                platform::prep_worker_cpu();
                let mut ws = Sink {
                    staging: staging.clone(),
                    limits,
                    ctl,
                    archive_len,
                    total_written: 0,
                    files: 0,
                    dirs: 0,
                    buf: vec![0u8; buf_len],
                    discard,
                    space_left,
                    declared,
                    skip_damaged,
                    outer_trailer_bad: false,
                    damaged: Vec::new(),
                    damage_why: HashMap::new(),
                    shared_total: Some(shared.clone()),
                    capture: None,
                    tap: tap.clone(),
                    closer: closer.clone(),
                    ensured_dirs: dirs.clone(),
                    defer_small: false,
                    progress_by_input: false,
                    stream_cut: false,
                };
                let t = prof::start();
                let opened = crate::open::zip_listing_reader(listing).map(|r| {
                    // SAFETY: 메모리 안전과는 무관한 약속 표시 — 같은 압축 파일(같은 읽기 경로)에서 읽은 목록이라 짝이 맞음
                    unsafe { zip::ZipArchive::unsafe_new_with_metadata(r, meta.clone()) }
                });
                prof::add(Stage::Open, t);
                let mut za = match opened {
                    Ok(z) => z,
                    Err(e) => return fail(0, e),
                };
                loop {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let start = next.fetch_add(ZIP_PAR_CHUNK, Ordering::Relaxed);
                    if start >= files.len() {
                        break;
                    }
                    for &(k, it) in &files[start..(start + ZIP_PAR_CHUNK).min(files.len())] {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        let r = ctl.check().and_then(|_| zip_entry_with(&mut za, listing, it, pw, &mut ws));
                        if let Err(e) = r {
                            return fail(k, e);
                        }
                    }
                }
                results.lock().unwrap_or_else(|p| p.into_inner()).push((ws.total_written, ws.files, ws.damaged, ws.damage_why));
            });
        }
    });
    for (w, f, dmg, why) in results.into_inner().unwrap_or_else(|p| p.into_inner()) {
        sink.total_written += w;
        sink.files += f;
        sink.damaged.extend(dmg);
        sink.damage_why.extend(why);
    }
    if let Some((_, e)) = first_err.into_inner().unwrap_or_else(|p| p.into_inner()) {
        return Err(e);
    }
    // 손상 목록은 항목 순서대로 (한 줄로 풀 때와 같게)
    let order: HashMap<&str, usize> = plan.items.iter().enumerate().map(|(i, it)| (it.raw_name.as_str(), i)).collect();
    sink.damaged.sort_by_key(|n| order.get(n.as_str()).copied().unwrap_or(usize::MAX));
    ctl.check()?;
    Ok(())
}

/// 병렬 풀기 일꾼 하나가 항목 하나를 풂. 암호 항목은 한 줄로 풀 때와 같은 오류로 (깨진 데이터 = 암호가 틀림)
fn zip_entry_with<R: Read + std::io::Seek>(za: &mut zip::ZipArchive<R>, listing: &ArchiveListing, it: &Planned, pw: Option<&Secret>, ws: &mut Sink<'_>) -> Result<()> {
    if !it.encrypted {
        let e = match za.by_index(it.index).map_err(|e| zip_entry_err(it, e)) {
            Ok(mut ze) => return ws.write_file(it, &mut ze),
            Err(e) => e,
        };
        if !ws.can_skip(it, &e) {
            return Err(e);
        }
        if !zip_lost_header_entry(za, listing, it, ws)? {
            ws.note_damaged(it, &e);
        }
        return Ok(());
    }
    let p = pw.ok_or(Error::PasswordRequired)?;
    if za.by_index_raw(it.index)?.flags().as_u16() & 0x40 != 0 {
        return zip_ses_write(za, it, p.as_bytes(), ws);
    }
    let mut ze = za.by_index_decrypt(it.index, p.as_bytes())?;
    ws.write_file(it, &mut ze).map_err(|e| zip_decrypt_read_err(it, e))
}

/// 암호 항목을 풀다 난 오류. ZipCrypto 는 틀린 암호도 앞 검사(1바이트)를 1/256 확률로 통과하므로,
/// 이미 다른 항목으로 암호를 확인했더라도 그 항목의 압축·검사값 오류는 「암호가 틀림」으로 안내
fn zip_decrypt_read_err(it: &Planned, e: Error) -> Error {
    match e {
        Error::Io(io) if matches!(io.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof) => Error::WrongPassword,
        e if it.weak_crypto && e.is_damaged() => Error::WrongPassword,
        e => e,
    }
}

/// 7Z 블록 여럿을 동시에 풀 때 블록 하나 안의 LZMA2 병렬 수 (블록끼리 이미 나눠 푸므로 1)
pub const SEVENZ_DECODE_THREADS: u32 = 1;
/// 블록이 하나뿐(고체)일 때 그 안의 LZMA2 독립 단위를 동시에 푸는 일꾼 수 상한
pub const SEVENZ_SOLID_WORKERS: u32 = 4;
/// 그때 동시에 들고 있는 압축·풀린 데이터·사전의 합 상한. 한 단위가 절반을 넘으면 한 줄로 바꿈.
/// 실제 상한은 `sevenz_solid_mem` = 전체 메모리의 1/16 (128MB~1GiB): 4GB 노트북 256MB, 8GB 512MB, 16GB 이상 1GiB.
/// 512MB 에서는 7Z 최대(조각 128MiB, 단위 비용 ~250MB)를 2개씩만 풀었음
pub const SEVENZ_SOLID_MEM: u64 = 1 << 30;

pub fn sevenz_solid_mem() -> u64 {
    sevenz_solid_mem_for(crate::diag::sys::ram_now().0.unwrap_or(4 << 30))
}

pub fn sevenz_solid_mem_for(total: u64) -> u64 {
    (total / 16).clamp(128 << 20, SEVENZ_SOLID_MEM)
}

/// 고체 블록 안 병렬 풀기 일꾼 수 (HZ_7Z_SERIAL=1 이면 1 = 예전처럼 한 줄)
pub fn sevenz_solid_threads() -> u32 {
    if std::env::var_os("HZ_7Z_SERIAL").is_some() {
        return 1;
    }
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as u32;
    cpus.min(SEVENZ_SOLID_WORKERS)
}

fn sevenz_par_setup() {
    sevenz_rust2::hz_lzma2_par::PAR_BUDGET.store(sevenz_solid_mem(), std::sync::atomic::Ordering::Relaxed);
    let _ = sevenz_rust2::hz_lzma2_par::THREAD_START_HOOK.set(platform::inherit_thread_priority);
}
/// 서로 다른 7z 블록을 동시에 푸는 일꾼 수 상한
pub const SEVENZ_BLOCK_WORKERS: usize = 4;
/// 동시에 푸는 블록들의 사전·모델 메모리 합 상한. 넘으면 일꾼 수를 줄이고, 1 이면 한 줄로 푼다
pub const SEVENZ_PARALLEL_MEM: u64 = 768 << 20;

/// 블록 하나를 푸는 데 드는 사전·모델 메모리 어림 (LZMA·LZMA2·PPMd 는 속성에서, 나머지는 넉넉히 32MB)
fn block_mem_estimate(b: &sevenz_rust2::Block) -> u64 {
    use sevenz_rust2::EncoderMethod as M;
    b.coders
        .iter()
        .map(|c| {
            let id = c.encoder_method_id();
            let pr = c.properties();
            let u32at = |i: usize| pr.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as u64);
            if id == M::ID_LZMA {
                u32at(1).unwrap_or(u64::MAX)
            } else if id == M::ID_LZMA2 {
                match pr.first() {
                    Some(&p) if p <= 40 => (2 | (p as u64 & 1)) << (p / 2 + 11),
                    Some(_) => 0xFFFF_FFFF,
                    None => u64::MAX,
                }
            } else if id == M::ID_PPMD {
                u32at(1).unwrap_or(u64::MAX)
            } else {
                32 << 20
            }
        })
        .fold(0u64, |a, x| a.saturating_add(x))
}

/// 7z 블록이 여럿이면 (솔리드 블록 여러 개·비솔리드) 블록마다 따로 열어 동시에 푼다.
/// 메모리는 '일꾼 수 × 가장 큰 블록의 사전' 이 SEVENZ_PARALLEL_MEM 안일 때만. 쓰기 한도·공간 검사는 모든 일꾼의 합으로.
fn extract_7z_into(listing: &ArchiveListing, plan: &Plan, sink: &mut Sink<'_>, pw: Option<&Secret>) -> Result<()> {
    let src = std::io::BufReader::with_capacity(64 * 1024, crate::source::MultiReader::open(&listing.parts.paths)?);
    let mut rd = sevenz_rust2::ArchiveReader::new(src, crate::open::pw7_for_extract(pw))?;
    // 라이브러리 기본은 CPU 개수만큼 LZMA2 병렬 풀기인데, 일꾼마다 풀린 조각을 통째로 쌓아 두어
    // 잘 압축된 큰 파일(4.4GB)에서 메모리가 8.9GB 까지 올랐다 (32코어 PC). 부터는 vendor 의
    // 메모리 상한이 있는 병렬 풀기(`hz_lzma2_par`, SEVENZ_SOLID_MEM)로 바꿨고, 블록을 나눠 푸는 경로는 블록 안을 한 줄로.
    sevenz_par_setup();
    let workers = sevenz_parallel_workers(rd.archive());
    rd.set_thread_count(if workers >= 2 { SEVENZ_DECODE_THREADS } else { sevenz_solid_threads() });
    let encrypted = plan.items.iter().any(|i| i.encrypted);
    let bad = |e: &Error| encrypted && matches!(e, Error::Format(_) | Error::Damaged(_) | Error::WrongPassword)
        || encrypted && matches!(e, Error::Io(io) if io.kind() == std::io::ErrorKind::InvalidInput || crate::error::is_corrupt(io));
    let res = match workers {
        n if n >= 2 => extract_7z_parallel(listing, plan, sink, pw, rd.archive(), n),
        _ => extract_7z_seq(plan, sink, &mut rd),
    };
    res.map_err(|e| if bad(&e) { Error::WrongPassword } else { e })
}

fn sevenz_parallel_workers(ar: &sevenz_rust2::Archive) -> usize {
    let blocks = ar.blocks.len();
    if blocks < 2 || std::env::var_os("HZ_7Z_SERIAL").is_some() {
        return 1;
    }
    // 무거운 블록(실제 압축)이 하나뿐이고 나머지가 COPY(「이미 압축된 파일은 그대로 담기」)면
    // 블록을 나눠 풀지 않고, 그 큰 블록 안의 LZMA2 조각을 동시에 푸는 쪽이 훨씬 빠름
    if heavy_blocks(ar) < 2 {
        return 1;
    }
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let biggest = ar.blocks.iter().map(block_mem_estimate).max().unwrap_or(u64::MAX).max(1);
    let by_mem = (SEVENZ_PARALLEL_MEM / biggest) as usize;
    blocks.min(cpus).min(SEVENZ_BLOCK_WORKERS).min(by_mem)
}

/// 실제로 압축을 푸는 블록 수 (코더가 COPY·AES 뿐인 블록은 빼고 셈)
fn heavy_blocks(ar: &sevenz_rust2::Archive) -> usize {
    use sevenz_rust2::EncoderMethod as M;
    ar.blocks.iter().filter(|b| b.coders.iter().any(|c| { let id = c.encoder_method_id(); id != M::ID_COPY && id != M::ID_AES256_SHA256 })).count()
}

/// 라이브러리가 항목을 건네는 순서 (블록 순서대로 데이터 있는 항목 → 데이터 없는 항목) 그대로
/// 같은 이름 줄에서 하나씩 꺼내 '항목 번호 → 풀 항목' 을 정한다 (한 줄로 풀 때와 똑같은 짝짓기)
fn sevenz_assign<'p>(ar: &sevenz_rust2::Archive, plan: &'p Plan) -> HashMap<usize, &'p Planned> {
    let mut by_name: HashMap<&str, std::collections::VecDeque<&Planned>> = HashMap::new();
    for it in &plan.items {
        by_name.entry(it.raw_name.as_str()).or_default().push_back(it);
    }
    let fbi = &ar.stream_map.file_block_index;
    let mut order: Vec<usize> = Vec::with_capacity(ar.files.len());
    for b in 0..ar.blocks.len() {
        order.extend((0..ar.files.len()).filter(|&i| fbi.get(i).copied().flatten() == Some(b) && ar.files[i].has_stream()));
    }
    order.extend((0..ar.files.len()).filter(|&i| fbi.get(i).copied().flatten().is_none()));
    let mut out = HashMap::new();
    for i in order {
        let name = normalize_name(ar.files[i].name());
        if let Some(it) = by_name.get_mut(name.as_str()).and_then(|q| q.pop_front()) {
            out.insert(i, it);
        }
    }
    out
}

fn sink_entry(sink: &mut Sink<'_>, it: &Planned, reader: &mut dyn Read) -> Result<()> {
    match it.kind {
        EntryKind::Dir => sink.make_dir(it),
        EntryKind::File => sink.write_file(it, reader),
        _ => Ok(()),
    }
}

/// 다른 일꾼이 실패하면 지금 풀던 파일도 바로 멈추게 하는 읽기 감싸개
struct StopRead<'a> {
    inner: &'a mut dyn Read,
    stop: &'a std::sync::atomic::AtomicBool,
}

impl Read for StopRead<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(std::io::Error::other("hamsooni-stop"));
        }
        self.inner.read(buf)
    }
}

fn extract_7z_parallel(listing: &ArchiveListing, plan: &Plan, sink: &mut Sink<'_>, pw: Option<&Secret>, ar: &sevenz_rust2::Archive, workers: usize) -> Result<()> {
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    let assign = sevenz_assign(ar, plan);
    let fbi = &ar.stream_map.file_block_index;
    // 고른 항목이 하나도 없는 블록은 아예 풀지 않음
    let blocks: Vec<usize> = (0..ar.blocks.len()).filter(|&b| assign.keys().any(|&i| fbi.get(i).copied().flatten() == Some(b))).collect();
    let password = crate::open::pw7_for_extract(pw);
    let shared = Arc::new(AtomicU64::new(sink.total_written));
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let first_err: Mutex<Option<(usize, Error)>> = Mutex::new(None);
    // 블록별 결과 (센 값·손상 목록) — 끝난 뒤 블록 순서대로 합친다
    let results: Mutex<Vec<(usize, u64, u64, u64, Vec<String>)>> = Mutex::new(Vec::new());
    let fail = |b: usize, e: Error| {
        stop.store(true, Ordering::Relaxed);
        let mut g = first_err.lock().unwrap_or_else(|p| p.into_inner());
        // 가장 앞 블록의 오류를 알림 (한 줄로 풀 때와 같은 오류가 나오도록)
        if g.as_ref().is_none_or(|(ob, _)| b < *ob) {
            *g = Some((b, e));
        }
    };
    let (limits, ctl, staging, archive_len, discard, space_left, declared, skip_damaged, buf_len) =
        (sink.limits, sink.ctl, sink.staging.clone(), sink.archive_len, sink.discard, sink.space_left, sink.declared, sink.skip_damaged, sink.buf.len().max(4096));
    let capture = sink.capture.clone();
    let tap = sink.tap.clone();
    let closer = sink.closer.clone();
    let dirs = sink.ensured_dirs.clone();
    // 작업 스레드와 같은 CPU 우선순위로 (화면에서는 '보통보다 낮게'; 에서는 빠져 있었음)
    let prio = platform::current_thread_priority();
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| { platform::set_current_thread_priority(prio); platform::prep_worker_cpu(); loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let k = next.fetch_add(1, Ordering::Relaxed);
                let Some(&b) = blocks.get(k) else { return };
                let mut ws = Sink {
                    staging: staging.clone(),
                    limits,
                    ctl,
                    archive_len,
                    total_written: 0,
                    files: 0,
                    dirs: 0,
                    buf: vec![0u8; buf_len],
                    discard,
                    space_left,
                    declared,
                    skip_damaged,
                    outer_trailer_bad: false,
                    damaged: Vec::new(),
                    damage_why: HashMap::new(),
                    shared_total: Some(shared.clone()),
                    capture: capture.clone(),
                    tap: tap.clone(),
                    closer: closer.clone(),
                    ensured_dirs: dirs.clone(),
                    defer_small: false,
                    progress_by_input: false,
                    stream_cut: false,
                };
                let mut src = match crate::source::MultiReader::open(&listing.parts.paths) {
                    Ok(m) => std::io::BufReader::with_capacity(64 * 1024, m),
                    Err(e) => return fail(b, e.into()),
                };
                let mut stored: Option<Error> = None;
                let idx: Vec<usize> = (0..ar.files.len()).filter(|&i| fbi.get(i).copied().flatten() == Some(b) && ar.files[i].has_stream()).collect();
                let mut pos = 0usize;
                let dec = sevenz_rust2::BlockDecoder::new(SEVENZ_DECODE_THREADS, b, ar, &password, &mut src);
                let r = dec.for_each_entries(&mut |_entry, reader| {
                    let fi = idx.get(pos).copied();
                    pos += 1;
                    let Some(it) = fi.and_then(|i| assign.get(&i)) else { return Ok(true) };
                    let mut rr = StopRead { inner: reader, stop: &stop };
                    match sink_entry(&mut ws, it, &mut rr) {
                        Ok(()) => Ok(true),
                        Err(e) => {
                            stored = Some(e);
                            Err(sevenz_rust2::Error::Other("hamsooni-abort".into()))
                        }
                    }
                });
                if stop.load(Ordering::Relaxed) && first_err.lock().map(|g| g.as_ref().is_some_and(|(ob, _)| *ob != b)).unwrap_or(true) {
                    // 다른 블록이 먼저 실패해 멈춘 것: 이 블록 오류는 알리지 않음
                    return;
                }
                if let Some(e) = stored {
                    return fail(b, e);
                }
                if let Err(e) = r {
                    let e: Error = e.into();
                    // 넘겨준 항목은 이미 검사값까지 확인됨: 블록이 그 뒤(남은 데이터 비우기 등)에서 깨졌으면 아직 못 받은 항목만 이름과 함께 손상으로 적고 다음 블록으로
                    let rest: Vec<&Planned> = idx.iter().skip(pos).filter_map(|i| assign.get(i).copied()).collect();
                    if !rest.iter().all(|it| ws.can_skip(it, &e)) {
                        return fail(b, e);
                    }
                    for it in rest {
                        ws.note_damaged(it, &e);
                    }
                }
                results.lock().unwrap_or_else(|p| p.into_inner()).push((b, ws.total_written, ws.files, ws.dirs, ws.damaged));
            } });
        }
    });
    let mut res = results.into_inner().unwrap_or_else(|p| p.into_inner());
    res.sort_by_key(|r| r.0);
    for (_, w, f, d, dmg) in res {
        sink.total_written += w;
        sink.files += f;
        sink.dirs += d;
        sink.damaged.extend(dmg);
    }
    if let Some((_, e)) = first_err.into_inner().unwrap_or_else(|p| p.into_inner()) {
        return Err(e);
    }
    ctl.check()?;
    // 데이터 없는 항목 (폴더·빈 파일): 한 줄로 풀 때처럼 마지막에
    let mut empty: Vec<usize> = assign.keys().copied().filter(|&i| fbi.get(i).copied().flatten().is_none()).collect();
    empty.sort_unstable();
    for i in empty {
        let it = assign[&i];
        sink_entry(sink, it, &mut std::io::empty())?;
    }
    Ok(())
}

fn extract_7z_seq<R: Read + std::io::Seek>(plan: &Plan, sink: &mut Sink<'_>, rd: &mut sevenz_rust2::ArchiveReader<R>) -> Result<()> {
    // 같은 이름(NFC 로 맞춘 뒤)이 여러 번 나올 수 있어 순서대로 하나씩 꺼냄 ('이름 (2)' 로 바꾼 항목)
    let mut by_name: HashMap<&str, std::collections::VecDeque<&Planned>> = HashMap::new();
    for it in &plan.items {
        by_name.entry(it.raw_name.as_str()).or_default().push_back(it);
    }
    let mut stored: Option<Error> = None;
    let res = rd.for_each_entries(|entry, reader| {
        let name = normalize_name(entry.name());
        let Some(it) = by_name.get_mut(name.as_str()).and_then(|q| q.pop_front()) else {
            return Ok(true); // 건너뛴 항목(심볼릭 링크 등): 데이터는 라이브러리가 알아서 소비
        };
        match sink_entry(sink, it, reader) {
            Ok(()) => Ok(true),
            Err(e) => {
                stored = Some(e);
                Err(sevenz_rust2::Error::Other("hamsooni-abort".into()))
            }
        }
    });
    // 우리 쪽 검사(폭탄 등) 오류가 먼저 (복호화 실패 → 암호 오류 바꾸기는 부르는 쪽에서)
    if let Some(e) = stored {
        return Err(e);
    }
    if let Err(e) = res {
        // 넘겨준 항목은 이미 검사값까지 확인됨: 그 뒤에서 깨졌으면 아직 못 받은 데이터 항목만 이름과 함께 손상으로 적는다 (말없이 빠지지 않게)
        let e: Error = e.into();
        let mut rest: Vec<&Planned> = by_name.into_values().flatten().collect();
        rest.sort_by_key(|it| it.index);
        if !rest.iter().filter(|it| it.kind == EntryKind::File && it.size > 0).all(|it| sink.can_skip(it, &e)) {
            return Err(e);
        }
        for it in rest {
            if it.kind == EntryKind::File && it.size > 0 {
                sink.note_damaged(it, &e);
            } else {
                sink_entry(sink, it, &mut std::io::empty())?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- 배치

fn archive_stem(archive: &Path) -> String {
    let name = archive.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = crate::open::display_stem(&name);
    if let PathVerdict::Ok { mut comps, .. } = check_path(&stem, &Limits::default()) {
        if comps.len() == 1 {
            if let Some(c) = comps.pop() {
                return c;
            }
        }
    }
    t!("압축 풀기").to_string()
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// 이름을 (앞부분, 확장자)로 나눔. 파일은 확장자 앞에 번호를 붙일 수 있게, 폴더는 통째로 앞부분.
/// 겹 확장자는 통째로: `a (2).tar.gz` (`a.tar (2).gz` 아님). 맨 앞 점(`.gitignore`)은 확장자가 아님.
pub(crate) fn split_stem_ext(name: &str, is_dir: bool) -> (String, String) {
    if is_dir {
        return (name.to_string(), String::new());
    }
    let lower = name.to_ascii_lowercase();
    let double = [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tar.lz4"].iter().find(|e| lower.ends_with(*e) && name.len() > e.len());
    match (double, name.rfind('.')) {
        (Some(e), _) => (name[..name.len() - e.len()].to_string(), name[name.len() - e.len()..].to_string()),
        (None, Some(i)) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

/// 겹치지 않는 이름 찾기: `name (2)`, `name (3)` ... (파일은 확장자 앞에 번호)
pub fn unique_path(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    let (stem, ext) = split_stem_ext(name, is_dir);
    for n in 2u32.. {
        let p = dir.join(format!("{stem} ({n}){ext}"));
        if !exists(&p) {
            return p;
        }
    }
    dir.join(format!("{stem} ({}){ext}", std::process::id()))
}

/// `dest` 를 만들고, 이번에 새로 만든 폴더들을 바깥→안쪽 순서로 돌려준다 (이미 있던 폴더는 넣지 않음)
fn create_dir_tracked(dest: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut missing = Vec::new();
    let mut cur = Some(dest);
    while let Some(p) = cur {
        if p.as_os_str().is_empty() || p.exists() {
            break;
        }
        missing.push(p.to_path_buf());
        cur = p.parent();
    }
    fs::create_dir_all(dest)?;
    missing.reverse();
    Ok(missing)
}

/// 새로 만든 폴더를 안쪽부터 지운다. 비어 있을 때만 지워지므로(remove_dir) 그 사이 누가 넣은 파일은 안전하다.
fn remove_created_dirs(created: &[PathBuf]) {
    for p in created.iter().rev() {
        let _ = fs::remove_dir(p);
    }
}

#[cfg(test)]
thread_local! {
    static FAIL_PLACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn place(
    plan: &Plan,
    staging: &Path,
    dest_dir: &Path,
    archive: &Path,
    mode: Mode,
    run: &crate::tempdir::TempRun,
) -> Result<(Vec<PathBuf>, HashMap<String, PathBuf>)> {
    #[cfg(test)]
    if FAIL_PLACE.with(|c| c.replace(false)) {
        return Err(Error::Io(std::io::Error::from(std::io::ErrorKind::StorageFull)));
    }
    let wrap = mode == Mode::AlwaysFolder || (mode == Mode::Smart && plan.tops.len() > 1);
    if wrap {
        // 절대 덮어쓰지 않음: 그 사이 같은 이름이 생겨도 '이름 (2)' 로
        let stem = archive_stem(archive);
        let target = crate::safemove::place_unique(staging, dest_dir, &stem, true, Some(run)).map_err(|e| name_write_err(&stem, e))?;
        // 5: 대상 폴더 안 숨긴 임시 폴더를 그대로 이름만 바꿨으면 숨김을 풂
        crate::platform::set_hidden(&target, false);
        let map = plan.tops.iter().map(|n| (n.clone(), target.join(n))).collect();
        return Ok((vec![target], map));
    }
    let mut placed: Vec<PathBuf> = Vec::new();
    let mut map = HashMap::new();
    for ent in fs::read_dir(staging)? {
        let ent = ent?;
        let is_dir = ent.file_type()?.is_dir();
        let top_name = ent.file_name().to_string_lossy().into_owned();
        match crate::safemove::place_unique(&ent.path(), dest_dir, &top_name, is_dir, Some(run)).map_err(|e| name_write_err(&top_name, e)) {
            Ok(target) => {
                map.insert(ent.file_name().to_string_lossy().into_owned(), target.clone());
                placed.push(target);
            },
            Err(e) => {
                // 이번에 우리가 놓은 것만 되돌림 (원래 있던 것은 건드리지 않음)
                for p in &placed {
                    let _ = crate::safemove::remove_any(p);
                }
                return Err(e.into());
            }
        }
    }
    Ok((placed, map))
}

fn restore_folder_times(plan: &Plan, staging: &Path) {
    let mut dirs: Vec<_> = plan.items.iter().filter(|it| it.kind == EntryKind::Dir).collect();
    dirs.sort_by_key(|it| std::cmp::Reverse(it.comps.len()));
    for it in dirs {
        if let Some(t) = it.modified.as_ref().and_then(platform::stamp_to_system_time) {
            let path = it.comps.iter().fold(staging.to_path_buf(), |p, c| p.join(c));
            platform::set_folder_modified(&path, t);
        }
    }
}

/// MOTW 를 붙일 파일 모으기: 링크는 따라가지 않음 (폴더 목록의 종류를 써서 파일마다 따로 열지 않음)
fn motw_files(p: &Path, out: &mut Vec<PathBuf>) {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_file() => out.push(p.to_path_buf()),
        Ok(m) if m.is_dir() => motw_dir(p, out),
        _ => {}
    }
}

fn motw_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        match e.file_type() {
            Ok(t) if t.is_file() => out.push(e.path()),
            Ok(t) if t.is_dir() => motw_dir(&e.path(), out),
            _ => {}
        }
    }
}

/// 이보다 파일이 많으면 MOTW 쓰기를 여러 일꾼이 나눠 함
const MOTW_PAR_MIN: usize = 256;

/// MOTW 붙이기 (붙인 수, 못 붙인 수). 스트림을 못 담는 드라이브면 쓰지 않고 모두 못 붙임으로 셈
/// `ctl` 이 있으면 파일마다 진행 막대를 올림
fn apply_motw_all(files: &[PathBuf], zone: &[u8], streams: bool, ctl: Option<&Control>) -> (u64, u64) {
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    let tick = |n: usize| {
        if let Some(c) = ctl {
            c.add_done(n as u64);
            c.files_done.fetch_add(n as u64, Ordering::Relaxed);
        }
    };
    if !streams {
        tick(files.len());
        return (0, files.len() as u64);
    }
    let (ok, failed, next) = (AtomicU64::new(0), AtomicU64::new(0), AtomicUsize::new(0));
    let prio = platform::current_thread_priority();
    let work = || {
        platform::set_current_thread_priority(prio);
        platform::prep_worker_cpu();
        loop {
            let k = next.fetch_add(64, Ordering::Relaxed);
            if k >= files.len() {
                return;
            }
            let part = &files[k..(k + 64).min(files.len())];
            for f in part {
                if platform::write_zone_identifier(f, zone) { &ok } else { &failed }.fetch_add(1, Ordering::Relaxed);
            }
            tick(part.len());
        }
    };
    let threads = if files.len() >= MOTW_PAR_MIN { std::thread::available_parallelism().map(|c| c.get()).unwrap_or(1).clamp(1, 4) } else { 1 };
    std::thread::scope(|s| {
        if threads <= 1 || crate::workers::spawn_scoped(s, threads, &work) == 0 {
            work();
        }
    });
    (ok.into_inner(), failed.into_inner())
}

/// MOTW 를 붙이지 못했을 때 끝난 화면에 넣을 한 줄 (꾸밈 없이). 실패가 없으면 None
pub fn motw_failed_line(rep: &ExtractReport) -> Option<String> {
    if rep.motw_failed == 0 {
        return None;
    }
    Some(if rep.motw_no_streams {
        crate::t!("이 드라이브(FAT32·exFAT 등)는 인터넷에서 받은 파일 표시를 담을 수 없어서 {a0}개에 붙이지 못했어요. 믿을 수 있는 파일인지 확인한 뒤 여세요", a0 = rep.motw_failed)
    } else {
        crate::t!("인터넷에서 받은 파일 표시를 {a0}개에 붙이지 못했어요. 믿을 수 있는 파일인지 확인한 뒤 여세요", a0 = rep.motw_failed)
    })
}

/// 압축 결과 파일 배치용: 이미 있으면 바꾼다(저장 창에서 사용자가 확인했거나 압축 파일 자체를 고칠 때).
/// 바꾸기는 한 번에(원자적) — 도중에 꺼져도 원래 파일이 남는다. 자세한 것은 [`crate::safemove`].
pub(crate) fn move_path_replace(from: &Path, to: &Path, run: Option<&crate::tempdir::TempRun>) -> Result<()> {
    crate::safemove::move_replace(from, to, run).map_err(Into::into)
}

/// `used` 에 없는 이름 만들기 (대소문자 무시): `a`, `a (2)`... 파일은 확장자 앞에 번호 (`a (2).txt`), 폴더는 끝에
pub(crate) fn unique_name_among(name: &str, is_dir: bool, used: &[String]) -> String {
    let taken = |n: &str| used.iter().any(|u| u.eq_ignore_ascii_case(n));
    if !taken(name) {
        return name.to_string();
    }
    let (stem, ext) = split_stem_ext(name, is_dir);
    for n in 2u32.. {
        let cand = format!("{stem} ({n}){ext}");
        if !taken(&cand) {
            return cand;
        }
    }
    format!("{stem} ({}){ext}", std::process::id())
}

#[cfg(test)]
mod tests {
    /// BUG-1: 겹치는 이름에 번호를 붙일 때 파일은 확장자 앞, 폴더는 끝 (압축·풀기 모두 같은 규칙)
    #[test]
    fn unique_name_among_keeps_the_extension() {
        let used = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(unique_name_among("readme.txt", false, &used(&[])), "readme.txt");
        assert_eq!(unique_name_among("readme.txt", false, &used(&["readme.txt"])), "readme (2).txt");
        assert_eq!(unique_name_among("readme.txt", false, &used(&["Readme.TXT", "readme (2).txt"])), "readme (3).txt");
        assert_eq!(unique_name_among("카페.txt", false, &used(&["카페.txt"])), "카페 (2).txt");
        assert_eq!(unique_name_among("a.tar.gz", false, &used(&["a.tar.gz"])), "a (2).tar.gz");
        assert_eq!(unique_name_among(".env", false, &used(&[".env"])), ".env (2)");
        assert_eq!(unique_name_among("noext", false, &used(&["noext"])), "noext (2)");
        assert_eq!(unique_name_among("v1.2", true, &used(&["v1.2"])), "v1.2 (2)", "폴더는 끝에 번호");
        assert_eq!(unique_name_among("src", true, &used(&["src"])), "src (2)");
        // 압축 쪽과 풀기 쪽(unique_path)이 같은 이름을 만든다
        let d = std::env::temp_dir().join(format!("hz-unique-same-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        for n in ["a.tar.gz", ".env", "readme.txt"] {
            fs::write(d.join(n), b"x").unwrap();
            let by_path = unique_path(&d, n, false);
            assert_eq!(by_path.file_name().unwrap().to_string_lossy(), unique_name_among(n, false, &used(&[n])), "{n}");
        }
        let _ = fs::remove_dir_all(&d);
    }

    use super::*;

    /// 솔리드 LZMA2 블록 하나 + 「그대로 담기」 COPY 블록 → 블록 나눠 풀기 대신 큰 블록 안을 병렬로
    #[test]
    fn copy_side_block_does_not_disable_lzma2_parallel() {
        use crate::compress::{compress, CompressOptions, Format};
        let d = std::env::temp_dir().join(format!("hz-heavy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("in")).unwrap();
        std::fs::write(d.join("in").join("a.txt"), "햄순이 ".repeat(20000)).unwrap();
        let mut x = 0x9E3779B97F4A7C15u64;
        let rnd: Vec<u8> = (0..400_000).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 24) as u8 }).collect();
        std::fs::write(d.join("in").join("b.jpg"), rnd).unwrap();
        let tmp = crate::tempdir::TempRoot::at(d.join("tmp"));
        let o = CompressOptions { format: Format::SevenZ, keep_compressed: true, ..Default::default() };
        let r = compress(&[d.join("in")], &d.join("x.7z"), &o, &Control::new(), &tmp).unwrap();
        assert_eq!(r.kept_as_is, 1);
        let rd = sevenz_rust2::ArchiveReader::new(File::open(&r.output).unwrap(), sevenz_rust2::Password::empty()).unwrap();
        assert_eq!(rd.archive().blocks.len(), 2);
        assert_eq!(heavy_blocks(rd.archive()), 1);
        assert_eq!(sevenz_parallel_workers(rd.archive()), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn tiny_zip(path: &Path) {
        let mut w = zip::ZipWriter::new(File::create(path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for n in ["a.txt", "b.txt"] {
            w.start_file(n, o).unwrap();
            w.write_all(b"hello").unwrap();
        }
        w.finish().unwrap();
    }

    /// 실제 256MB VHD 에서 찾은 문제: 임시 폴더에 다 푼 뒤 대상 드라이브로 옮기다 공간이 모자라면
    /// 파일은 지워졌지만 새로 만든 빈 대상 폴더가 남았다. 이제 이번에 만든 폴더만 지우고, 원래 있던 폴더는 그대로 둔다.
    #[test]
    fn disk_full_while_placing_leaves_no_new_empty_dest_dir() {
        let base = std::env::temp_dir().join(format!("hz-placefail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let zip = base.join("t.zip");
        tiny_zip(&zip);
        let tmp = TempRoot::at(base.join("tmp"));
        // 1) 없는 폴더(두 단계) 로 풀다 실패 → 둘 다 남지 않음
        let dest = base.join("out").join("inner");
        FAIL_PLACE.with(|c| c.set(true));
        let e = extract(&zip, &dest, &ExtractOptions::default(), &Control::new(), &tmp).unwrap_err();
        assert!(matches!(&e, Error::Io(io) if crate::error::is_disk_full(io)), "{e:?}");
        assert!(!base.join("out").exists());
        // 2) 이미 있던 폴더(안에 파일)로 풀다 실패 → 폴더와 기존 파일 그대로
        let keep = base.join("keep");
        fs::create_dir_all(&keep).unwrap();
        fs::write(keep.join("mine.txt"), b"MINE").unwrap();
        FAIL_PLACE.with(|c| c.set(true));
        assert!(extract(&zip, &keep, &ExtractOptions::default(), &Control::new(), &tmp).is_err());
        assert_eq!(fs::read(keep.join("mine.txt")).unwrap(), b"MINE");
        assert_eq!(fs::read_dir(&keep).unwrap().count(), 1);
        // 3) 이미 있던 빈 폴더도 지우지 않음
        let empty = base.join("empty");
        fs::create_dir_all(&empty).unwrap();
        FAIL_PLACE.with(|c| c.set(true));
        assert!(extract(&zip, &empty, &ExtractOptions::default(), &Control::new(), &tmp).is_err());
        assert!(empty.is_dir());
        // 4) 다음 실행은 정상
        extract(&zip, &dest, &ExtractOptions::default(), &Control::new(), &tmp).unwrap();
        assert_eq!(fs::read(dest.join("t").join("a.txt")).unwrap(), b"hello");
        let _ = fs::remove_dir_all(&base);
    }

    fn planned(size: u64, compressed: u64) -> Planned {
        Planned {
            raw_name: "x".into(),
            comps: vec!["x".into()],
            kind: EntryKind::File,
            size,
            compressed,
            modified: None,
            index: 0,
            encrypted: false,
            weak_crypto: false,
            attrs: 0,
            win_renamed: None,
        }
    }

    fn sink<'a>(dir: &Path, l: &'a Limits, c: &'a Control) -> Sink<'a> {
        Sink {
            staging: dir.to_path_buf(),
            limits: l,
            ctl: c,
            archive_len: 1000,
            total_written: 0,
            files: 0,
            dirs: 0,
            buf: vec![0; 4096],
            discard: false,
            space_left: u64::MAX,
            declared: 0,
            skip_damaged: false,
            outer_trailer_bad: false,
            damaged: Vec::new(),
            damage_why: HashMap::new(),
            shared_total: None,
            capture: None,
            tap: None,
            closer: None,
            ensured_dirs: Arc::new(Mutex::new(HashSet::new())),
            defer_small: false,
            progress_by_input: false,
            stream_cut: false,
        }
    }

    /// 헤더(size)가 거짓이고 데이터가 끝없이 나와도 우리 쪽 스트리밍 계수가 중단시킨다 (라이브러리 검사와 별개의 2번째 방어선)
    #[test]
    fn streaming_guard_stops_endless_stream_with_lying_header() {
        let dir = std::env::temp_dir().join(format!("hz-sink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (l, c) = (Limits::default(), Control::new());
        let mut s = sink(&dir, &l, &c);
        let mut endless = std::io::repeat(0u8);
        let err = s.write_file(&planned(100, 0), &mut endless).unwrap_err();
        assert!(matches!(err, Error::Bomb(_)), "{err:?}");
        // 헤더는 정직(큰 값)해도 총량 한도로 끊김
        let l2 = Limits { max_total_bytes: 1 << 20, ratio_min_bytes: u64::MAX, ..Limits::default() };
        let mut s = sink(&dir, &l2, &c);
        let _ = fs::remove_file(dir.join("x"));
        let err = s.write_file(&planned(u64::MAX / 2, 0), &mut std::io::repeat(1u8)).unwrap_err();
        assert!(matches!(err, Error::Bomb(_)), "{err:?}");
        // 전체 압축률(파일 1000바이트 대비)이 비정상이면 (몇 GB 풀린 뒤) 멈추고 물어봄 (거부 대신 질문)
        let l3 = Limits { max_total_ratio: 10, ratio_min_bytes: 1 << 16, ..Limits::default() };
        let mut s = sink(&dir, &l3, &c);
        let _ = fs::remove_file(dir.join("x"));
        let err = s.write_file(&planned(u64::MAX / 2, 0), &mut std::io::repeat(1u8)).unwrap_err();
        assert!(matches!(err, Error::NeedsConfirm(Ask::Ratio { .. })), "{err:?}");
        // '그래도 풀기'를 골랐어도 남은 디스크 공간에서는 반드시 멈춤
        let l4 = Limits { max_total_ratio: 10, ratio_min_bytes: 1 << 16, allow_ratio: true, ..Limits::default() };
        let mut s = sink(&dir, &l4, &c);
        s.space_left = 3 << 20;
        let _ = fs::remove_file(dir.join("x"));
        let err = s.write_file(&planned(u64::MAX / 2, 0), &mut std::io::repeat(1u8)).unwrap_err();
        assert!(matches!(err, Error::NoSpace { .. }), "{err:?}");
        // 크기를 모르는 항목이 아주 크게 풀리면 물어봄, 허락하면 계속
        let l5 = Limits { big_bytes: 1 << 20, ..Limits::default() };
        let mut s = sink(&dir, &l5, &c);
        let _ = fs::remove_file(dir.join("x"));
        let err = s.write_file(&planned(SIZE_UNKNOWN, 0), &mut std::io::Read::take(std::io::repeat(1u8), 2 << 20)).unwrap_err();
        assert!(matches!(err, Error::NeedsConfirm(Ask::Big { .. })), "{err:?}");
        let l6 = Limits { big_bytes: 1 << 20, allow_big: true, ..Limits::default() };
        let mut s = sink(&dir, &l6, &c);
        let _ = fs::remove_file(dir.join("x"));
        s.write_file(&planned(SIZE_UNKNOWN, 0), &mut std::io::Read::take(std::io::repeat(1u8), 2 << 20)).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    /// 기본 한도에서: 압축 파일에 비해 1GiB 넘게 크게 불어나면 4GiB 아래여도 풀다가 멈추고 물어보고, 압축률이 보통인 큰 파일은 묻지 않는다
    #[test]
    fn default_limits_ask_for_big_ratio_from_one_gib_and_stay_quiet_for_normal_big_files() {
        let dir = std::env::temp_dir().join(format!("hz-sink-ratio-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (l, c) = (Limits::default(), Control::new());
        assert!(l.ratio_min_bytes >= 4 << 30, "예전 기준(4GiB)은 그대로");
        assert_eq!(l.ratio_floor(), 1 << 30);
        let read = |len: u64| std::io::Read::take(std::io::repeat(0u8), len);
        // 2MiB 짜리가 1.5GiB 로 (약 750배는 한도 아래): 묻지 않음
        let mut s = sink(&dir, &l, &c);
        s.discard = true;
        s.archive_len = 2 << 20;
        s.write_file(&planned(SIZE_UNKNOWN, 0), &mut read(3 << 29)).unwrap();
        // 1MiB 짜리가 1.5GiB 로 (1536배): 한도(1000배) 위라 묻는다
        let mut s = sink(&dir, &l, &c);
        s.discard = true;
        s.archive_len = 1 << 20;
        let err = s.write_file(&planned(SIZE_UNKNOWN, 0), &mut read(3 << 29)).unwrap_err();
        assert!(matches!(err, Error::NeedsConfirm(Ask::Ratio { .. })), "{err:?}");
        // 같은 크기라도 압축 파일이 크면(보통 압축률) 묻지 않음
        let mut s = sink(&dir, &l, &c);
        s.discard = true;
        s.archive_len = 700 << 20;
        s.write_file(&planned(SIZE_UNKNOWN, 0), &mut read(3 << 29)).unwrap();
        // 1GiB 아래는 압축률이 아무리 높아도 묻지 않음 (예전과 같음)
        let mut s = sink(&dir, &l, &c);
        s.discard = true;
        s.archive_len = 1000;
        s.write_file(&planned(SIZE_UNKNOWN, 0), &mut read((1 << 30) - 1)).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    /// 풀기 뒤처리(옮기기·정리)를 분모에 남겨, 본 풀기만 끝났다고 막대가 가득 차지 않음
    #[test]
    fn extract_finalize_adds_tail_and_records_place_and_cleanup() {
        use crate::open::open_archive_with;
        use std::sync::{Arc, Mutex};
        use std::sync::atomic::Ordering;
        let base = std::env::temp_dir().join(format!("hz-extprog-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let zip = base.join("t.zip");
        tiny_zip(&zip);
        let tmp = TempRoot::at(base.join("tmp"));
        let log = Arc::new(Mutex::new(Vec::new()));
        let ctl = Control::with_step_log(log.clone());
        let listing = open_archive_with(&zip, None).unwrap();
        let dest = base.join("out");
        fs::create_dir_all(&dest).unwrap();
        extract_listing(&listing, &dest, &ExtractOptions { mode: Mode::Direct, ..Default::default() }, &ctl, &tmp).unwrap();
        let steps = log.lock().unwrap().clone();
        for need in [Step::Write, Step::Place, Step::Cleanup] {
            assert!(steps.contains(&need), "단계 {need:?} 가 있어야 함: {steps:?}");
        }
        let (done, total) = (ctl.done.load(Ordering::Relaxed), ctl.total.load(Ordering::Relaxed));
        assert!(done <= total, "{done}/{total}");
        assert!(total >= 4, "뒤처리 몫이 분모에 있어야 함: {total}");
        let _ = fs::remove_dir_all(&base);
    }

    fn named(name: &str, size: u64) -> Planned {
        Planned { raw_name: name.into(), comps: vec!["d".into(), name.into()], ..planned(size, 0) }
    }

    /// 작은 파일 나눠 쓰기: 내용·시각이 한 줄로 쓸 때와 같고, 큰 파일·크기 모름은 바로 씀
    #[test]
    fn deferred_small_writes_same_result() {
        let dir = std::env::temp_dir().join(format!("hz-defer-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (l, c) = (Limits::default(), Control::new());
        let mut s = sink(&dir, &l, &c);
        s.closer = Some(ClosePool::new());
        s.defer_small = true;
        let stamp = Stamp { year: 2020, month: 5, day: 6, hour: 7, minute: 8, second: 10, nanos: 0 };
        let want_time = platform::stamp_to_system_time(&stamp).unwrap();
        let mut sizes = vec![0u64, 1, 4096, DEFER_MAX, DEFER_MAX + 1, 3 << 20];
        sizes.extend((0..200).map(|i| (i * 37) as u64));
        for (i, &n) in sizes.iter().enumerate() {
            let data: Vec<u8> = (0..n).map(|k| (k as usize * 31 + i) as u8).collect();
            let it = Planned { modified: Some(stamp), ..named(&format!("f{i}"), n) };
            s.write_file(&it, &mut &data[..]).unwrap();
        }
        let unknown = named("unknown", SIZE_UNKNOWN);
        s.write_file(&unknown, &mut &b"abc"[..]).unwrap();
        s.finish_closes().unwrap();
        for (i, &n) in sizes.iter().enumerate() {
            let p = dir.join("d").join(format!("f{i}"));
            let data: Vec<u8> = (0..n).map(|k| (k as usize * 31 + i) as u8).collect();
            assert_eq!(fs::read(&p).unwrap(), data, "f{i}");
            assert_eq!(fs::metadata(&p).unwrap().modified().unwrap(), want_time, "f{i}");
        }
        assert_eq!(fs::read(dir.join("d").join("unknown")).unwrap(), b"abc");
        assert_eq!(s.files, sizes.len() as u64 + 1);
        let _ = fs::remove_dir_all(&dir);
    }

    /// 나눠 쓰기에서도 이미 있는 이름은 덮어쓰지 않고 오류, 기록보다 많은 데이터는 파일을 만들기 전에 멈춤
    #[test]
    fn deferred_small_writes_keep_guards() {
        let dir = std::env::temp_dir().join(format!("hz-defer-g-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("d")).unwrap();
        fs::write(dir.join("d").join("taken"), b"old").unwrap();
        let (l, c) = (Limits::default(), Control::new());
        let mut s = sink(&dir, &l, &c);
        s.closer = Some(ClosePool::new());
        s.defer_small = true;
        let err = s.write_file(&named("lying", 10), &mut std::io::repeat(7u8)).unwrap_err();
        assert!(matches!(err, Error::Bomb(_)), "{err:?}");
        assert!(!dir.join("d").join("lying").exists());
        let _ = s.write_file(&named("taken", 3), &mut &b"new"[..]);
        let mut later = Ok(());
        for i in 0..50 {
            later = later.and(s.write_file(&named(&format!("n{i}"), 1), &mut &b"x"[..]));
        }
        let done = later.and(s.finish_closes());
        match done {
            Err(Error::Io(e)) => assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists),
            other => panic!("{other:?}"),
        }
        assert_eq!(fs::read(dir.join("d").join("taken")).unwrap(), b"old");
        let _ = fs::remove_dir_all(&dir);
    }

    /// 작은 파일을 쓰던 일꾼이 패닉으로 죽으면 풀기는 성공으로 끝나면 안 된다 (빠진 파일을 알려야 함)
    #[test]
    fn deferred_writer_panic_is_reported_not_swallowed() {
        let dir = std::env::temp_dir().join(format!("hz-defer-p-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (l, c) = (Limits::default(), Control::new());
        let mut s = sink(&dir, &l, &c);
        s.closer = Some(ClosePool::new());
        s.defer_small = true;
        let mut r = Ok(());
        for i in 0..5 {
            r = r.and(s.write_file(&named(&format!("ok{i}"), 2), &mut &b"ok"[..]));
        }
        r = r.and(s.write_file(&named("hz-test-panic-write.txt", 3), &mut &b"bad"[..]));
        let done = r.and(s.finish_closes());
        assert!(matches!(done, Err(Error::Io(_))), "일꾼이 죽었는데 성공으로 끝났어요: {done:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// MOTW 를 붙일 파일: 폴더 안까지 모든 일반 파일, 링크는 빼고. 여러 일꾼으로 나눠도 센 수가 같음
    #[test]
    fn motw_targets_and_counts() {
        let dir = std::env::temp_dir().join(format!("hz-motw-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("top").join("a").join("b")).unwrap();
        for i in 0..300 {
            fs::write(dir.join("top").join("a").join(format!("f{i}")), b"x").unwrap();
        }
        fs::write(dir.join("top").join("a").join("b").join("deep"), b"y").unwrap();
        fs::write(dir.join("one.txt"), b"z").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("one.txt"), dir.join("top").join("link")).unwrap();
        let mut files = Vec::new();
        motw_files(&dir.join("top"), &mut files);
        motw_files(&dir.join("one.txt"), &mut files);
        motw_files(&dir.join("missing"), &mut files);
        assert_eq!(files.len(), 302);
        assert!(files.iter().all(|f| fs::symlink_metadata(f).unwrap().is_file()));
        assert_eq!(apply_motw_all(&files, b"[ZoneTransfer]\r\nZoneId=3\r\n", true, None), (302, 0));
        assert_eq!(apply_motw_all(&files[..5], b"[ZoneTransfer]\r\nZoneId=3\r\n", true, None), (5, 0));
        assert_eq!(apply_motw_all(&files, b"[ZoneTransfer]\r\nZoneId=3\r\n", false, None), (0, 302));
        // 여러 일꾼으로 붙여도 진행 막대는 파일 수만큼 정확히 오름 (붙이지 못한 드라이브도)
        use std::sync::atomic::Ordering;
        for streams in [true, false] {
            let c = Control::new();
            let _ = apply_motw_all(&files, b"[ZoneTransfer]\r\nZoneId=3\r\n", streams, Some(&c));
            assert_eq!((c.done.load(Ordering::Relaxed), c.files_done.load(Ordering::Relaxed)), (302, 302), "streams={streams}");
        }
        let _ = fs::remove_dir_all(&dir);
    }
    fn plan_item(name: &str, kind: EntryKind) -> Planned {
        Planned { raw_name: name.to_string(), comps: Vec::new(), kind, size: 0, compressed: 0, modified: None, index: 0, encrypted: false, weak_crypto: false, attrs: 0, win_renamed: None }
    }

    /// 받개가 있을 때 ZIP 을 나눠 푸는 조건: 파일 이름이 모두 달라야 하고, 폴더 줄은 이름이 같아도 상관없음
    #[test]
    fn tap_allows_parallel_only_for_unique_file_names() {
        let uniq: Vec<Planned> = (0..10).map(|i| plan_item(&format!("a/{i}"), EntryKind::File)).collect();
        assert!(file_names_unique(&uniq));
        let mut dup = uniq.iter().map(|p| plan_item(&p.raw_name, p.kind)).collect::<Vec<_>>();
        dup.push(plan_item("a/3", EntryKind::File));
        assert!(!file_names_unique(&dup));
        let mut dirs = uniq.iter().map(|p| plan_item(&p.raw_name, p.kind)).collect::<Vec<_>>();
        dirs.push(plan_item("a/", EntryKind::Dir));
        dirs.push(plan_item("a/", EntryKind::Dir));
        assert!(file_names_unique(&dirs));
        // 받개는 기본이 "나눠 풀기 안 함" — 허락한 것만 나눔
        #[derive(Debug)]
        struct Plain;
        impl TapSink for Plain {
            fn begin(&self, _: &str, _: u64) {}
            fn data(&self, _: &str, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn end(&self, _: &str) -> Result<()> {
                Ok(())
            }
        }
        assert!(!Plain.parallel_ok());
        assert!(crate::compare::Hashes::default().parallel_ok());
    }

}

/// 풀다가 파일을 만들거나 쓰다 막히면(백신 225·226, 권한 없음 등) 어느 파일인지 붙여 알린다.
/// GUI 풀기·7Z·TAR·RAR 풀기·미리 보기·끌어내기는 모두 이 Sink 를 지난다.
#[cfg(test)]
mod extract_write_name_tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[cfg(unix)]
    fn ro(p: &Path, on: bool) {
        let m = if on { 0o555 } else { 0o755 };
        fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
    }

    #[test]
    fn write_error_names_the_file_for_antivirus_and_access_denied() {
        for code in [225, 226] {
            let e = name_write_err("문서/보고서.docx", std::io::Error::from_raw_os_error(code));
            let s = format!("{e}");
            assert!(s.contains("문서/보고서.docx"), "{s}");
            assert!(s.contains(t!("보안 프로그램(백신)이 이 파일을 막았어요. 파일을 확인한 뒤 다시 해 주세요")), "{s}");
            assert!(!s.contains("225") && !s.contains("226") && !s.contains("os error"), "{s}");
        }
        let e = name_write_err("a.txt", std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let s = format!("{e}");
        assert!(s.contains("a.txt") && !s.contains("os error"), "{s}");
        // 이미 쉬운 말로 적은 오류는 그대로
        let p = crate::error::plain_io("이미 쉬운 말");
        let s = format!("{}", name_write_err("a.txt", p));
        assert!(s.contains("이미 쉬운 말") && !s.contains("a.txt"), "{s}");
        // 압축이 아닌 오류(형식 오류)는 건드리지 않음
        let f = name_write_result::<()>("a.txt", Err(Error::Format("형식".into()))).unwrap_err();
        assert!(matches!(f, Error::Format(_)));
    }

    fn build(dir: &Path, fmt: crate::compress::Format) -> PathBuf {
        build_ai(dir, fmt, false)
    }

    fn build_ai(dir: &Path, fmt: crate::compress::Format, ai: bool) -> PathBuf {
        let src = dir.join("in");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), "가나다 ".repeat(50)).unwrap();
        fs::write(src.join("sub").join("b.txt"), "라마바 ".repeat(50)).unwrap();
        fs::write(src.join("big.bin"), vec![7u8; 200_000]).unwrap();
        let out = dir.join(format!("o.{}", fmt.ext()));
        let opts = crate::compress::CompressOptions { format: fmt, level: crate::compress::Level::Fast, ai_index: ai, ai_index_always: ai, ..Default::default() };
        crate::compress::compress(&[src], &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
        out
    }

    /// 실제 풀기: 저장 폴더에 쓸 수 없으면 ZIP·7Z·TAR 모두 막힌 파일 이름이 오류에 나온다
    #[cfg(unix)] // 읽기 전용 폴더(0o555)로 막음. 윈도우는 폴더 읽기 전용으로 쓰기가 막히지 않아 리눅스에서만
    #[test]
    fn blocked_write_during_extraction_names_the_file_in_zip_7z_tar() {
        for fmt in [crate::compress::Format::Zip, crate::compress::Format::SevenZ, crate::compress::Format::Tar] {
            let dir = std::env::temp_dir().join(format!("hz-xname-{}-{fmt:?}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let arc = build(&dir, fmt);
            let dest = dir.join("out");
            fs::create_dir_all(&dest).unwrap();
            ro(&dest, true);
            let r = extract(&arc, &dest, &ExtractOptions::default(), &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp")));
            ro(&dest, false);
            let e = r.err().unwrap_or_else(|| panic!("{fmt:?}: 막혔는데 성공했어요"));
            let s = format!("{e}");
            assert!(s.contains("a.txt") || s.contains("b.txt") || s.contains("big.bin") || s.contains("in"), "{fmt:?}: 파일 이름이 없어요: {s}");
            assert!(!s.contains("os error"), "{fmt:?}: {s}");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// 미리 보기(메모리로 풀기)는 파일을 쓰지 않으므로 이 오류와 상관없고, 저장 폴더 없이 읽힌다
    #[test]
    fn preview_reads_entry_without_writing_files() {
        let dir = std::env::temp_dir().join(format!("hz-xname-prev-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let arc = build(&dir, crate::compress::Format::Zip);
        let l = crate::open::open_archive(&arc).unwrap();
        let b = crate::preview::read_entry(&l, "in/a.txt", None, 1 << 20, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
        assert!(String::from_utf8_lossy(&b).starts_with("가나다"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// 공간 부족·파일 크기 한도는 이름을 붙이지 않고 원래의 쉬운 안내를 그대로 냄 (safety_more 의 disk_full 시험과 같은 뜻)
    #[test]
    fn disk_full_and_too_large_keep_their_clear_message() {
        for e in [std::io::Error::from(std::io::ErrorKind::StorageFull), std::io::Error::from(std::io::ErrorKind::FileTooLarge)] {
            let want = format!("{}", Error::Io(std::io::Error::new(e.kind(), "")));
            let got = format!("{}", name_write_err("src/f0.bin", e));
            assert_eq!(got, want);
            assert!(!got.contains("src/f0.bin"), "{got}");
        }
        let d = format!("{}", name_write_err("src/f0.bin", std::io::Error::from(std::io::ErrorKind::StorageFull)));
        assert!(d.contains("공간"), "{d}");
        let t = format!("{}", name_write_err("src/f0.bin", std::io::Error::from(std::io::ErrorKind::FileTooLarge)));
        assert!(t.contains("너무 커"), "{t}");
    }

    /// 복구(손상 ZIP 살림 풀기): 저장 폴더에 쓸 수 없으면 막힌 파일 이름이 오류에 나온다
    #[cfg(unix)] // 위와 같음
    #[test]
    fn blocked_write_during_salvage_extraction_names_the_file() {
        use std::io::{Read, Seek, SeekFrom, Write};
        let dir = std::env::temp_dir().join(format!("hz-xname-salv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let arc = build_ai(&dir, crate::compress::Format::Zip, true);
        let dmg = dir.join("dmg.zip");
        fs::copy(&arc, &dmg).unwrap();
        {
            let mut f = fs::OpenOptions::new().read(true).write(true).open(&dmg).unwrap();
            let len = f.seek(SeekFrom::End(0)).unwrap();
            let tail = len.min(1 << 20);
            f.seek(SeekFrom::Start(len - tail)).unwrap();
            let mut buf = vec![0u8; tail as usize];
            f.read_exact(&mut buf).unwrap();
            let i = (0..buf.len().saturating_sub(21)).rev().find(|&i| &buf[i..i + 4] == b"PK\x05\x06").unwrap();
            f.seek(SeekFrom::Start(len - tail + i as u64)).unwrap();
            f.write_all(&[0, 0, 0, 0]).unwrap();
        }
        let l = crate::open::open_archive_ex(&dmg, None, &Default::default()).unwrap();
        assert!(l.salvage, "살림 풀기로 열리지 않았어요");
        let dest = dir.join("out");
        fs::create_dir_all(&dest).unwrap();
        ro(&dest, true);
        let r = extract_listing(&l, &dest, &ExtractOptions::default(), &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp")));
        ro(&dest, false);
        let e = r.err().expect("막혔는데 성공했어요");
        let s = format!("{e}");
        assert!(s.contains("a.txt") || s.contains("b.txt") || s.contains("big.bin") || s.contains("in"), "파일 이름이 없어요: {s}");
        assert!(!s.contains("os error"), "{s}");
        let _ = fs::remove_dir_all(&dir);
    }
}
