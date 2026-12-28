//! 옛 압축 파일에 목차 넣기. 사용자가 고른 파일에만, 원본은 그대로 두고 같은 폴더에 `이름 (목차).zip` 을 만든다.
//! 새 형식이 아니라 기존 「변환」 길(`modify::convert` + 목차 ZIP)을 그대로 쓴다. 목차는 새 ZIP 안에만 있고 PC 에 따로 두지 않는다.
//! 클라우드에만 있는 파일은 읽지 않고(내려받기 없음) 건너뛴다. 만드는 동안 원본이 바뀌면 만든 새 파일을 남기지 않는다.
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::compress::{AiIndexAccess, CompressOptions, AI_ZIP_PLAIN_MAX};
use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::model::{ArchiveKind, Control, EntryKind};
use crate::secret::Secret;
use crate::tempdir::TempRoot;

/// 목차를 넣을 수 있는 형식
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OldKind {
    Zip,
    SevenZ,
    Rar,
}

impl OldKind {
    /// 확장자로 (읽지 않음)
    pub fn of(path: &Path) -> Option<OldKind> {
        match path.extension()?.to_string_lossy().to_ascii_lowercase().as_str() {
            "zip" => Some(OldKind::Zip),
            "7z" => Some(OldKind::SevenZ),
            "rar" => Some(OldKind::Rar),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            OldKind::Zip => "ZIP",
            OldKind::SevenZ => "7Z",
            OldKind::Rar => "RAR",
        }
    }
}

/// 시작 전에 살펴본 것 (목록만 읽음, 내용은 풀지 않음)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    pub kind: OldKind,
    /// 압축 파일 크기 (조각 합)
    pub size: u64,
    /// 풀린 크기 합 (임시 폴더에 그만큼 필요)
    pub unpacked: u64,
    pub files: u64,
    /// 암호가 있어 암호를 넣어야 만들 수 있음
    pub locked: bool,
    /// 이미 목차가 있음
    pub indexed: bool,
    /// 클라우드에만 있음 (읽지 않았음)
    pub cloud: bool,
    /// 새 ZIP 크기 가늠 (종류만으로, ±30%)
    pub est_low: u64,
    pub est_high: u64,
    /// 걸릴 시간 가늠 (초)
    pub secs: u64,
}

impl Probe {
    /// 16KB 미만: 목차를 넣으면 더 커질 수 있어 기본으로 넣지 않음
    pub fn too_small(&self) -> bool {
        self.size < AI_ZIP_PLAIN_MAX
    }
}

/// 압축 파일 목록만 읽어 살펴본다. 클라우드에만 있으면 열지 않는다.
pub fn probe(path: &Path) -> Result<Probe> {
    let kind = OldKind::of(path).ok_or_else(|| Error::Unsupported(crate::t!("목차 넣기는 ZIP·7Z·RAR 파일에만 쓸 수 있어요").into()))?;
    let size = std::fs::metadata(path)?.len();
    let blank = Probe { kind, size, unpacked: 0, files: 0, locked: false, indexed: false, cloud: false, est_low: 0, est_high: 0, secs: 0 };
    if crate::cloud::online_only(path) {
        return Ok(Probe { cloud: true, ..blank });
    }
    if kind == OldKind::Zip && (crate::compress::is_ai_zip(path) || crate::compress::is_hidden_indexed(path)) {
        return Ok(Probe { indexed: true, ..blank });
    }
    let l = match crate::open::open_archive(path) {
        Ok(l) => l,
        // 이름까지 암호: 크기는 모르지만 암호를 받으면 만들 수 있음 (가늠은 압축 파일 크기로)
        Err(Error::PasswordRequired) => {
            let (low, high, secs) = guess(&[], size, size, kind);
            return Ok(Probe { locked: true, unpacked: size, est_low: low, est_high: high, secs, ..blank });
        }
        Err(e) => return Err(e),
    };
    let files: Vec<(&str, u64)> = l.entries.iter().filter(|e| e.kind == EntryKind::File).map(|e| (e.path.as_str(), e.size)).collect();
    let unpacked: u64 = files.iter().map(|f| f.1).fold(0u64, u64::saturating_add);
    let locked = l.entries.iter().any(|e| e.encrypted);
    let kind = match l.kind {
        ArchiveKind::Zip => OldKind::Zip,
        ArchiveKind::SevenZ => OldKind::SevenZ,
        ArchiveKind::Rar => OldKind::Rar,
        _ => kind,
    };
    let (low, high, secs) = guess(&files, unpacked, l.file_len, kind);
    Ok(Probe { kind, size: l.file_len.max(size), unpacked, files: files.len() as u64, locked, est_low: low, est_high: high, secs, ..blank })
}

/// 새 ZIP 크기·시간 가늠: 이름(종류)만으로 (시험 압축은 하지 않음). 풀기 시간도 더함.
fn guess(files: &[(&str, u64)], unpacked: u64, size: u64, kind: OldKind) -> (u64, u64, u64) {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let e = crate::sizeguess::estimate_names(files, threads);
    let (mut low, mut high, secs) = match e {
        Some(e) => (e.low, e.high, e.secs),
        None => (size, size, 0),
    };
    if files.is_empty() {
        // 이름을 모를 때: 7Z·RAR 은 다시 만들면 커질 수 있어 위쪽을 넉넉히
        low = size;
        high = if kind == OldKind::Zip { size + size / 10 } else { size.saturating_mul(2) };
    }
    // 풀기(임시 폴더에 쓰기) 시간: 초당 150MB 로 가늠
    let unpack_secs = (unpacked as f64 / 150e6).ceil() as u64;
    (low.max(1), high.max(low).max(1), secs + unpack_secs)
}

/// 새 파일 자리: `이름 (목차).zip`, 이미 있으면 `이름 (목차) (2).zip`
pub fn out_path(src: &Path) -> PathBuf {
    let dir = src.parent().unwrap_or(Path::new("."));
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = crate::t!("{a0} (목차).zip", a0 = stem);
    crate::extract::unique_path(dir, &name, false)
}

/// 필요한 빈 공간: 새 파일(위쪽 가늠) + 임시 폴더에 풀 크기. 같은 드라이브면 합쳐서 본다.
/// 모자라면 `Error::NoSpace`. 남은 공간을 모르면 막지 않는다.
pub fn check_space(src: &Path, tmp: &Path, p: &Probe) -> Result<()> {
    check_space_all(&[(src, p)], tmp)
}

/// 여러 파일을 차례로 만들 때 필요한 빈 공간: 새 파일들은 쌓이고, 임시 폴더는 한 파일씩 쓰고 비운다.
/// 폴더(드라이브)마다 「그 폴더에 쌓일 새 파일 + (임시 폴더와 같은 드라이브면) 가장 큰 풀린 크기」를 본다.
pub fn check_space_all(items: &[(&Path, &Probe)], tmp: &Path) -> Result<()> {
    let max_tmp = items.iter().map(|(_, p)| p.unpacked).max().unwrap_or(0);
    let mut dirs: Vec<&Path> = Vec::new();
    for (src, _) in items {
        let d = src.parent().unwrap_or(Path::new("."));
        if !dirs.iter().any(|x| crate::platform::same_volume(x, d)) {
            dirs.push(d);
        }
    }
    let mut tmp_counted = false;
    for d in &dirs {
        let outs: u64 = items.iter().filter(|(s, _)| crate::platform::same_volume(s.parent().unwrap_or(Path::new(".")), d)).map(|(_, p)| p.est_high).sum();
        let with_tmp = crate::platform::same_volume(d, tmp);
        tmp_counted |= with_tmp;
        let need = outs.saturating_add(if with_tmp { max_tmp } else { 0 });
        if let Some(free) = crate::schedule::space_near(d) {
            if free < need {
                return Err(Error::NoSpace { need, free });
            }
        }
    }
    if !tmp_counted && max_tmp > 0 {
        if let Some(free) = crate::schedule::space_near(tmp) {
            if free < max_tmp {
                return Err(Error::NoSpace { need: max_tmp, free });
            }
        }
    }
    Ok(())
}

/// 만들 때 고른 것
#[derive(Clone, Default)]
pub struct Opts {
    /// 암호가 있는 파일에 쓸 암호 (암호 없는 파일에는 쓰지 않음)
    pub password: Option<Secret>,
    /// 암호 파일의 목차: Public(공개, SHA-256 빼기) 또는 Hidden(비공개). 암호 없는 파일은 늘 Open
    pub access: AiIndexAccess,
    /// 메모 (5,000자까지)
    pub memo: String,
    /// 16KB 미만에도 목차 넣기 (상세 모드)
    pub small_too: bool,
    pub threads: usize,
    pub limits: Limits,
}

/// 하지 않았거나 못 한 까닭
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    Cloud,
    Already,
    TooSmall,
    NeedPassword,
    WrongPassword,
    /// 다른 프로그램이 쓰고 있음 (잠김)
    InUse,
    /// 만드는 동안 원본이 바뀜 (새 파일은 남기지 않음)
    Changed,
    NoSpace { need: u64, free: u64 },
    Cancelled,
    /// 앞 파일에서 취소해서 시작하지 않음
    NotStarted,
    /// 그 밖의 오류 (오류 글 그대로)
    Failed(String),
}

/// 파일 하나의 결과
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Made { out: PathBuf, bytes: u64 },
    Skipped(Skip),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemResult {
    pub src: PathBuf,
    pub outcome: Outcome,
}

/// 원본이 그대로인지 볼 표 (크기·수정 시각)
fn stamp(p: &Path) -> Option<(u64, Option<SystemTime>)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()))
}

fn in_use(e: &Error) -> bool {
    match e {
        // ERROR_SHARING_VIOLATION(32) · ERROR_LOCK_VIOLATION(33)
        Error::Io(io) => matches!(io.raw_os_error(), Some(32 | 33)) && cfg!(windows),
        _ => false,
    }
}

/// 파일 하나에 목차를 넣는다. 원본은 읽기만 한다.
pub fn make_one(src: &Path, o: &Opts, ctl: &Control, tmp: &TempRoot) -> Outcome {
    let p = match probe(src) {
        Ok(p) => p,
        Err(e) if in_use(&e) => return Outcome::Skipped(Skip::InUse),
        Err(Error::Cancelled) => return Outcome::Skipped(Skip::Cancelled),
        Err(e) => return Outcome::Skipped(Skip::Failed(e.to_string())),
    };
    if p.cloud {
        return Outcome::Skipped(Skip::Cloud);
    }
    if p.indexed {
        return Outcome::Skipped(Skip::Already);
    }
    if p.too_small() && !o.small_too {
        return Outcome::Skipped(Skip::TooSmall);
    }
    if p.locked && o.password.is_none() {
        return Outcome::Skipped(Skip::NeedPassword);
    }
    if let Err(Error::NoSpace { need, free }) = check_space(src, tmp.path(), &p) {
        return Outcome::Skipped(Skip::NoSpace { need, free });
    }
    let before = stamp(src);
    let out = out_path(src);
    let pw = if p.locked { o.password.clone() } else { None };
    let access = match (&pw, o.access) {
        (None, _) => AiIndexAccess::Open,
        (Some(_), AiIndexAccess::Hidden) => AiIndexAccess::Hidden,
        (Some(_), _) => AiIndexAccess::Public,
    };
    let copts = CompressOptions {
        ai_index: true,
        ai_index_always: o.small_too,
        ai_index_access: access,
        ai_memo: o.memo.chars().take(crate::compress::AI_MEMO_MAX).collect(),
        password: pw.clone(),
        limits: o.limits.clone(),
        threads: o.threads,
        ..Default::default()
    };
    // 이 자리는 방금 비어 있었음: 실패하면 우리가 만든 것만 치운다
    let drop_out = |p: &Path| {
        if p.exists() {
            let _ = std::fs::remove_file(p);
        }
    };
    let r = crate::modify::convert(src, &out, &copts, pw.as_ref(), ctl, tmp);
    let rep = match r {
        Ok(rep) => rep,
        Err(e) => {
            drop_out(&out);
            return Outcome::Skipped(match e {
                Error::Cancelled => Skip::Cancelled,
                Error::WrongPassword => Skip::WrongPassword,
                Error::PasswordRequired => Skip::NeedPassword,
                Error::NoSpace { need, free } => Skip::NoSpace { need, free },
                e if in_use(&e) => Skip::InUse,
                e => Skip::Failed(e.to_string()),
            });
        }
    };
    // 실제로 쓴 이름 (덮어쓰지 않으므로 보통 `out` 과 같음)
    let out = rep.output.clone();
    if ctl.is_cancelled() {
        drop_out(&out);
        return Outcome::Skipped(Skip::Cancelled);
    }
    if stamp(src) != before {
        drop_out(&out);
        return Outcome::Skipped(Skip::Changed);
    }
    // 작은 묶음은 목차 없이 보통 ZIP 으로 써질 수 있음 → 목차가 없으면 남기지 않고 그대로 알림
    let has_index = crate::compress::is_ai_zip(&out) || crate::compress::is_hidden_indexed(&out);
    if !has_index {
        drop_out(&out);
        return Outcome::Skipped(Skip::TooSmall);
    }
    let bytes = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(rep.bytes_out);
    Outcome::Made { out, bytes }
}

/// 고른 파일들을 차례로. 취소하면 남은 파일은 시작하지 않는다.
pub fn make_all(srcs: &[PathBuf], o: &Opts, ctl: &Control, tmp: &TempRoot) -> Vec<ItemResult> {
    let mut out = Vec::with_capacity(srcs.len());
    for s in srcs {
        let outcome = if ctl.is_cancelled() { Outcome::Skipped(Skip::NotStarted) } else { make_one(s, o, ctl, tmp) };
        out.push(ItemResult { src: s.clone(), outcome });
    }
    out
}

/// 결과 한 줄 (끝 안내용)
pub fn skip_text(s: &Skip) -> String {
    use crate::model::human_size;
    match s {
        Skip::Cloud => crate::t!("클라우드에만 있어서 건너뛰었어요 (내려받지 않았어요)").into(),
        Skip::Already => crate::t!("이미 목차가 있어요").into(),
        Skip::TooSmall => crate::t!("16 KB보다 작아서 목차를 넣지 않았어요").into(),
        Skip::NeedPassword => crate::t!("암호가 있는 파일이에요. 암호를 넣어 주세요").into(),
        Skip::WrongPassword => crate::t!("암호가 맞지 않아요").into(),
        Skip::InUse => crate::t!("다른 프로그램이 쓰고 있어서 열 수 없어요").into(),
        Skip::Changed => crate::t!("만드는 동안 원본이 바뀌어서 새 파일을 남기지 않았어요. 다시 해 주세요").into(),
        Skip::NoSpace { need, free } => crate::t!("빈 공간이 모자라요. 필요한 공간 {a0}, 남은 공간 {a1}", a0 = human_size(*need), a1 = human_size(*free)),
        Skip::Cancelled => crate::t!("취소했어요. 만들던 파일은 남기지 않았어요").into(),
        Skip::NotStarted => crate::t!("취소해서 하지 않았어요").into(),
        Skip::Failed(e) => e.clone(),
    }
}
