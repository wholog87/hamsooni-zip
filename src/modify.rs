//! 이미 있는 압축 파일 고치기: 파일 추가 / 삭제 / 다른 형식으로 변환.
//! ZIP 은 압축된 채로 옮겨 적는 방식(다시 압축하지 않아 빠르고 내용이 그대로)으로 새 파일을 만든 뒤 한 번에 바꿔치기하고
//! 7Z 는 바뀌지 않은 블록을 그대로 옮기며, 안 되면 풀어서 다시 묶는다. 어느 쪽이든 도중에 실패/취소하면 원본은 그대로 남는다.
use crate::t;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use zip::{ZipArchive, ZipWriter};

use crate::compress::{compress, planned_names, zip_append_paths, CompressOptions, CompressReport, Format};
use crate::error::{Error, Result};
use crate::extract::{extract_listing, move_path_replace, ExtractOptions, Mode};
use crate::model::{ArchiveKind, Control, SkipNote};
use crate::open::{normalize_name, open_archive_with, ArchiveListing};
use crate::secret::Secret;
use crate::source::SplitStyle;
use crate::tempdir::TempRoot;

#[derive(Clone, Debug)]
pub enum Op {
    /// 파일/폴더를 압축 파일 안의 `prefix` 폴더("" = 맨 위)에 넣기. 같은 이름 처리는 `existing`.
    Add { inputs: Vec<PathBuf>, prefix: String, existing: AddExisting },
    /// 압축 파일 안의 경로들(폴더면 그 아래 전부)을 지우기
    Delete { paths: Vec<String> },
    /// 압축 파일 안의 이름 바꾸기: (예전 전체 경로, 새 전체 경로). 폴더면 그 아래 경로도 따라 바뀜. 내용은 다시 압축하지 않음
    Rename { items: Vec<(String, String)> },
}

/// 고칠 때 새로 넣는 파일의 압축 방식과 정도.
/// 방식: 이 ZIP 에 이미 든 파일이 Zstd 위주면 Zstd (그대로 열리는 범위를 넓히지 않음), 아니면 Deflate(어디서나 열림).
/// 안 눌린 채 담긴 파일(Store)은 「이미 압축된 파일」일 수 있어 따르지 않는다. 정도: 사용자가 정한 값, 없으면 보통.
/// ZIP 은 정도를 기록하지 않아 원래 파일의 정도를 알 수 없다 (그래서 사용자가 정한 값을 쓴다).
pub fn edit_compress_options(archive: &Path, user_level: Option<crate::compress::Level>) -> (crate::compress::Method, crate::compress::Level) {
    use crate::compress::{Level, Method};
    (archive_method(archive).unwrap_or(Method::Deflate), user_level.unwrap_or(Level::Normal))
}

/// 보통 ZIP 에 든 파일의 방식: Zstd 가 Deflate 보다 많으면 Zstd, Deflate 가 있으면 Deflate, 그 밖(비었거나 Store 뿐·못 읽음)은 None.
/// 앞쪽 항목 몇천 개만 본다 (파일이 아주 많아도 느려지지 않게). 크기로 가중.
pub fn archive_method(archive: &Path) -> Option<crate::compress::Method> {
    use crate::compress::Method;
    use zip::CompressionMethod as M;
    let mut z = ZipArchive::new(File::open(archive).ok()?).ok()?;
    let (mut zstd, mut defl) = (0u128, 0u128);
    for i in 0..z.len().min(4096) {
        let Ok(f) = z.by_index_raw(i) else { continue };
        if f.is_dir() {
            continue;
        }
        let w = u128::from(f.size()) + 1;
        match f.compression() {
            M::Zstd => zstd += w,
            M::Deflated | M::Deflate64 => defl += w,
            _ => {}
        }
    }
    match (zstd, defl) {
        (0, 0) => None,
        (z, d) if z > d => Some(Method::Zstd),
        _ => Some(Method::Deflate),
    }
}

/// 같은 이름이 이미 있을 때
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AddExisting {
    /// 새 것으로 바꿈 (명령줄과 예전 동작, 기본값)
    #[default]
    Replace,
    /// 넣지 않음
    Skip,
    /// 새 이름을 붙여 둘 다 둠
    KeepBoth,
    /// 이름마다 다르게 (키는 경로를 소문자로)
    Each(HashMap<String, AddChoice>),
}

/// 같은 이름 하나를 어떻게 할지
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddChoice {
    #[default]
    Replace,
    Skip,
    KeepBoth,
}

impl AddExisting {
    pub(crate) fn choice(&self, name_lc: &str) -> AddChoice {
        match self {
            AddExisting::Replace => AddChoice::Replace,
            AddExisting::Skip => AddChoice::Skip,
            AddExisting::KeepBoth => AddChoice::KeepBoth,
            AddExisting::Each(m) => m.get(name_lc).copied().unwrap_or(AddChoice::Replace),
        }
    }
}

#[derive(Debug, Default)]
pub struct ModifyReport {
    pub added_files: u64,
    pub added_dirs: u64,
    pub removed: u64,
    pub replaced: u64,
    pub renamed: u64,
    /// 링크 등 따라가지 않아 건너뛴 것
    pub skipped: Vec<SkipNote>,
    /// 다른 프로그램이 쓰고 있거나 읽을 수 없거나 넣는 동안 바뀌어 빼고 넣은 파일 (작업 전체는 계속, 일부만 담긴 것)
    pub locked: Vec<SkipNote>,
    pub bytes_out: u64,
    /// 「압축 파일 정보 지우기」 결과 (보조 파일·원래 ZIP 주석·사진 위치, · )
    pub clean: crate::cleaninfo::CleanTally,
    /// 파일 넣기에서 고른 「압축 파일 정보 지우기」 항목 (지우기·파일 빼기는 모두 꺼짐)
    pub clean_info: crate::cleaninfo::CleanOpts,
    /// 고치기 전 모습 (10초 안에 되돌리기). 앱에서만 채움
    pub undo: Option<crate::undo::Hold>,
}

/// 이 압축 파일을 고칠 수 있나? 안 되면 사용자에게 보여 줄 이유를 돌려준다.
pub fn can_modify(l: &ArchiveListing) -> std::result::Result<(), String> {
    // 보통 ZIP 읽기로 못 열어 7-Zip 엔진으로 연 ZIP (앞이 잘렸거나 구조가 손상됨): 「ZIP과 7Z만」이 아니라 손상이라고 알림
    if l.kind == ArchiveKind::Engine("zip") {
        return Err(t!("이 ZIP은 구조가 손상돼서 내용을 바꿀 수 없어요. 「🔧 ZIP 고치기…」로 살릴 수 있는 파일을 새 ZIP에 담은 뒤 작업해 주세요").into());
    }
    if !matches!(l.kind, ArchiveKind::Zip | ArchiveKind::SevenZ) {
        return Err(t!("ZIP과 7Z만 내용을 바꿀 수 있어요. 도구 › 「변환…」으로 ZIP으로 바꾼 뒤 작업해 주세요").into());
    }
    if l.parts.paths.len() != 1 || l.parts.style != SplitStyle::None {
        return Err(t!("여러 조각으로 나뉜 압축 파일은 내용을 바꿀 수 없어요 (먼저 변환해 주세요)").into());
    }
    if !l.hold.is_empty() {
        return Err(t!("다른 형식 안에 들어 있는 압축 파일이라 내용을 바꿀 수 없어요").into());
    }
    if crate::sfx::find_payload(&l.path).is_some() {
        return Err(t!("자동 풀기(exe) 파일은 내용을 바꿀 수 없어요").into());
    }
    if l.inner_zip.is_some() {
        // 비공개 목차 ZIP: 보이는 목록은 암호 안쪽 ZIP 이라 바깥 파일을 고칠 수 없음 (설계상 막음)
        return Err(t!("비공개 목차 ZIP은 내용을 바꿀 수 없어요. 풀어서 고친 뒤 다시 압축해 주세요").into());
    }
    Ok(())
}

fn zip_name(s: &str) -> String {
    normalize_name(s)
}

fn matches_sel(name: &str, sel: &[String]) -> bool {
    sel.iter().any(|p| name == p || (name.len() > p.len() && name.starts_with(p.as_str()) && name.as_bytes()[p.len()] == b'/'))
}

/// 윈도우에서 쓸 수 없는 글자가 있거나 비어 있는 이름인가
pub fn bad_leaf_name(n: &str) -> bool {
    let t = n.trim();
    t.is_empty() || t == "." || t == ".." || t != n || n.ends_with('.') || n.chars().count() > 200 || n.chars().any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))
}

/// 이름 바꾸기 목록 검사: 새 이름이 말이 되고, 바꾼 뒤 같은 이름(대소문자 무시)이 둘 생기지 않는지
pub(crate) fn plan_renames(items: &[(String, String)], names: &[String]) -> Result<Vec<(String, String)>> {
    let mut v = Vec::new();
    for (f, to) in items {
        let (f, to) = (normalize_name(f), normalize_name(to));
        let leaf = to.rsplit('/').next().unwrap_or("");
        if f.is_empty() || to.split('/').any(|c| c.is_empty() || c == "." || c == "..") || bad_leaf_name(leaf) {
            return Err(Error::Unsafe(t!("쓸 수 없는 이름이라 바꾸지 않았어요: {p}", p = to)));
        }
        if f != to {
            v.push((f, to));
        }
    }
    let mut after = std::collections::HashSet::new();
    for nm in names {
        let n = renamed_name(nm, &v).unwrap_or_else(|| nm.clone());
        if !after.insert(n.to_lowercase()) {
            return Err(Error::Format(t!("같은 이름이 이미 있어서 바꾸지 않았어요: {p}", p = n)));
        }
    }
    Ok(v)
}

pub(crate) fn renamed_name(nm: &str, items: &[(String, String)]) -> Option<String> {
    items.iter().find_map(|(f, to)| {
        if nm == f {
            Some(to.clone())
        } else if nm.len() > f.len() && nm.starts_with(f.as_str()) && nm.as_bytes()[f.len()] == b'/' {
            Some(format!("{to}{}", &nm[f.len()..]))
        } else {
            None
        }
    })
}

pub(crate) fn clean_sel(paths: &[String]) -> Result<Vec<String>> {
    let mut v = Vec::new();
    for p in paths {
        let n = normalize_name(p);
        if n.is_empty() || n.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
            return Err(Error::Unsafe(t!("이상한 경로라서 지우지 않았어요: {p}", p = p)));
        }
        v.push(n);
    }
    Ok(v)
}

/// 압축 파일 `archive` 에 `op` 를 적용한다.
pub fn modify_archive(archive: &Path, op: &Op, password: Option<&Secret>, copts: &CompressOptions, ctl: &Control, tmp: &TempRoot) -> Result<ModifyReport> {
    let _lock = crate::editlock::EditLock::acquire(archive)?;
    crate::zipfast::recover_locked(archive)?;
    // 읽기 전용 파일은 고치지 않는다 (윈도우는 바꿔 끼우기가 막히고, 그 밖에서도 똑같이 원본을 지킨다)
    if std::fs::metadata(archive).is_ok_and(|m| m.permissions().readonly()) {
        return Err(Error::Unsupported(t!("읽기 전용 파일이라 바꿀 수 없어요. 파일 속성에서 읽기 전용을 끈 뒤 다시 해 주세요").into()));
    }
    // 분모를 목록 읽기 앞에서 파일 크기로 먼저 둔다. 목록 읽기가 길어져도 분모가 0 으로 보이지 않게.
    // 각 고치기 길이 자기 분모를 다시 정할 때까지 진행(done)은 0 이라 막대가 뒤로 가지 않는다.
    ctl.set_total(std::fs::metadata(archive).map_or(1, |m| m.len()).max(1));
    let listing = open_archive_with(archive, password)?;
    // 겹침 폭탄: 항목을 그대로 복사하면 같은 데이터가 항목 수만큼 늘어난 파일이 되므로 고치지 않음
    if listing.zip_overlap {
        return Err(Error::Unsafe(crate::t!("여러 항목이 같은 데이터를 함께 가리켜요. 조작된 압축 파일 같아요").into()));
    }
    can_modify(&listing).map_err(Error::Unsupported)?;
    let ai = listing.kind == ArchiveKind::Zip && crate::compress::is_ai_zip(archive);
    // 목차 ZIP: 메모·공개 여부를 읽어 두었다가 목차를 다시 만들 때 그대로 쓴다
    let (memo, access) = if ai { crate::compress::peek_index_extra(archive) } else { (String::new(), crate::compress::AiIndexAccess::Open) };
    let public = access == crate::compress::AiIndexAccess::Public;
    let pw = password.filter(|p| !p.is_empty());
    if ai && !public && matches!(op, Op::Add { .. }) && pw.is_some() {
        return Err(Error::Unsupported(t!("일반 모드의 목차 ZIP에는 암호를 쓰지 않아요. 암호를 쓰려면 상세 모드에서 목차 공개 또는 목차 비공개를 고르세요.").into()));
    }
    if public && pw.is_none() {
        // 목차는 다시 만들 때 파일을 다시 암호로 담아야 하므로, 고치기 전에 암호부터 받는다 (반만 고친 파일을 남기지 않음)
        return Err(Error::PasswordRequired);
    }
    // 목차 ZIP은 고친 뒤 파일 전체를 새로 바꿔 끼우므로, 되돌리기용으로 원래 파일을 먼저 잡아 둔다
    let before = if ai { crate::undo::Hold::make(archive) } else { None };
    let zone = crate::platform::read_zone_identifier_raw(archive);
    let mut rep = match listing.kind {
        ArchiveKind::Zip => modify_zip(&listing, op, password, copts, ctl, tmp)?,
        _ => modify_7z(&listing, op, password, copts, ctl, tmp)?,
    };
    if ai {
        if let Err(e) = refresh_ai_index(archive, copts, if public { pw } else { None }, &memo, ctl, tmp) {
            // 목차를 다시 만들지 못하면 고치기 전으로 되돌린다 (낡은 목차가 남은 파일을 두지 않음)
            if let Some(u) = rep.undo.take() {
                let _ = u.restore();
            }
            return Err(e);
        }
        rep.undo = match (rep.undo.take(), before) {
            // 빠른 고치기(끝부분 기록)는 바뀌기 전 파일에 되돌려 적고, 잡아 둔 원래 파일로 되돌리게 한다
            (Some(u), Some(b)) if u.is_journal() => u.rewind_into(&b).ok().map(|_| b),
            (Some(u), _) if !u.is_journal() => Some(u),
            _ => None,
        };
    }
    if matches!(op, Op::Add { .. }) {
        rep.clean_info = copts.clean_info;
    }
    if let Some(z) = zone {
        crate::platform::write_zone_identifier(archive, &z);
    }
    // 옆에 있던 영수증은 내용이 바뀌면 더 이상 맞지 않으니, 같은 단계로 다시 적어 맞춘다
    if crate::receipt::exists_for(archive) {
        // 되돌리기를 누르면 영수증도 원래대로 돌아가게 원래 내용을 잡아 둔다
        let old = crate::receipt::path_for(archive).and_then(|p| std::fs::read(&p).ok().map(|b| (p, b)));
        crate::receipt::refresh_for(archive, copts, password, ctl, tmp);
        if let (Some(u), Some((p, b))) = (rep.undo.as_mut(), old) {
            u.keep_receipt(p, b);
        }
    }
    Ok(rep)
}

/// 압축 파일 옆에 새 임시 파일 (같은 드라이브 → 마지막에 한 번에 바꿈). 이미 있는 파일은 절대 열어 덮지 않고
/// 실행 기록에 적어 두어 강제 종료돼도 다음 시작 때 지운다.
fn adjacent_part(archive: &Path, run: &crate::tempdir::TempRun) -> Option<(PathBuf, File)> {
    let dir = archive.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    crate::safemove::create_sibling_file(&dir, Some(run)).ok()
}

fn modify_zip(l: &ArchiveListing, op: &Op, password: Option<&Secret>, copts: &CompressOptions, ctl: &Control, tmp: &TempRoot) -> Result<ModifyReport> {
    let archive = &l.path;
    if let Some(r) = crate::zipfast::try_modify(l, op, password, copts, ctl, tmp)? {
        return Ok(r);
    }
    // 분모를 준비 단계(되돌리기 원본 잡기·ZIP 다시 열기·목록 읽기) 앞에서 먼저 둔다.
    // 파일 크기로 잡아 두고, 아래에서 실제로 다시 쓸 압축 바이트 합으로 다시 정한다. 그동안 진행(done)은 0 이라 막대가 뒤로 가지 않는다.
    ctl.set_total(std::fs::metadata(archive).map_or(1, |m| m.len()).max(1));
    let hold = crate::undo::Hold::make(archive);
    // 되감기 버퍼 위에 표준 버퍼 읽기를 한 겹 더: 항목 복사(io::copy)가 항목마다 8KiB 를 0 으로 채우지 않게 (표준 BufReader 만 채우기 없이 읽음)
    let mut za = ZipArchive::new(std::io::BufReader::with_capacity(8 * 1024, crate::seekbuf::SeekBuf::with_capacity(crate::open::ZIP_READ_BUF, File::open(archive)?)?))?;
    let n = za.len();
    let mut names = Vec::with_capacity(n);
    let mut any_enc = false;
    for i in 0..n {
        let f = za.by_index_raw(i)?;
        any_enc |= f.encrypted();
        names.push(zip_name(&crate::zipname::from_zip_entry_with(&f, l.names_used)));
    }
    let mut rep = ModifyReport::default();

    // 무엇을 건너뛸지(지우거나 바꿀지) 정한다
    let (drop_sel, add_inputs, prefix, existing_policy): (Vec<String>, &[PathBuf], &str, &AddExisting) = match op {
        Op::Delete { paths } => (clean_sel(paths)?, &[], "", &AddExisting::Replace),
        Op::Add { inputs, prefix, existing } => (Vec::new(), inputs, prefix.as_str(), existing),
        Op::Rename { .. } => (Vec::new(), &[], "", &AddExisting::Replace),
    };
    let renames = match op {
        Op::Rename { items } => plan_renames(items, &names)?,
        _ => Vec::new(),
    };
    let new_names: Vec<Option<String>> = names.iter().map(|nm| renamed_name(nm, &renames)).collect();
    rep.renamed = new_names.iter().filter(|n| n.is_some()).count() as u64;
    if matches!(op, Op::Rename { .. }) && rep.renamed == 0 {
        return Err(Error::Format(t!("바꿀 항목을 압축 파일에서 찾지 못했어요").into()));
    }
    let planned: Vec<String> = if add_inputs.is_empty() { Vec::new() } else { planned_names(add_inputs, prefix, &copts.limits, ctl, copts.clean_info.side)? };
    let mut drop = vec![false; n];
    let (empty_dirs, adds_meta, name_map) = if add_inputs.is_empty() {
        (Vec::new(), Vec::new(), HashMap::new())
    } else {
        let mut ex = Vec::with_capacity(n);
        for (i, nm) in names.iter().enumerate() {
            ex.push((nm.clone(), za.by_index_raw(i)?.is_dir()));
        }
        let adds = add_names(add_inputs, prefix, copts, ctl)?;
        let empty = add_clashes(&ex, &adds)?;
        let map = plan_add_names(&ex, &adds, existing_policy);
        (empty, adds, map)
    };
    let planned_lc: Vec<String> = planned.iter().map(|p| p.to_lowercase()).collect();
    for (i, nm) in names.iter().enumerate() {
        let lc = nm.trim_end_matches('/').to_lowercase();
        if matches_sel(nm, &drop_sel) {
            drop[i] = true;
            rep.removed += 1;
        } else if empty_dirs.contains(&lc) && existing_policy.choice(&lc) == AddChoice::Replace {
            // 빈 폴더 자리에 같은 이름 파일을 넣음 → 빈 폴더 항목은 뺌
            drop[i] = true;
            rep.replaced += 1;
        } else if planned_lc.iter().any(|p| p == &lc) {
            // (대소문자만 다른 'Readme.txt' ↔ 'README.txt' 도 윈도우에선 같은 파일 → 바꿈)
            let is_dir = za.by_index_raw(i)?.is_dir();
            if !is_dir && existing_policy.choice(&lc) == AddChoice::Replace {
                drop[i] = true;
                rep.replaced += 1;
            }
        }
    }
    if !add_inputs.is_empty() && name_map.values().all(|v| v.is_empty()) && adds_meta.iter().all(|(n, is_dir)| {
        *is_dir || name_map.contains_key(&n.trim_end_matches('/').to_lowercase())
    }) && drop.iter().all(|d| !*d) {
        return Ok(rep);
    }
    if matches!(op, Op::Delete { .. }) && rep.removed == 0 {
        return Err(Error::Format(t!("지울 항목을 압축 파일에서 찾지 못했어요").into()));
    }
    let kept = drop.iter().filter(|d| !**d).count();
    if matches!(op, Op::Delete { .. }) && kept == 0 {
        return Err(Error::Unsupported(t!("모든 항목을 지우면 빈 압축 파일이 돼요. 파일 자체를 지워 주세요").into()));
    }
    if matches!(op, Op::Add { .. }) && any_enc && password.is_none() {
        return Err(Error::PasswordRequired);
    }
    let (enc_pw, pw_as_is) = match password.filter(|_| any_enc) {
        Some(p) => match existing_password_bytes(&mut za, p)? {
            Some(b) => (Some(b), true),
            None => (Some(p.clone()), false),
        },
        None => (None, false),
    };

    // 앞에서 파일 크기로 잡아 둔 분모를, 임시 파일 만들기 전에 실제로 다시 쓸 압축 바이트 합으로 다시 정한다.
    let cost: Vec<u64> = (0..n).map(|i| if drop[i] { 0 } else { za.by_index_raw(i).map_or(1, |f| f.compressed_size().max(1)) }).collect();
    let add_room = if add_inputs.is_empty() { 0 } else { crate::sizeguess::source_total(add_inputs, &[], std::time::Duration::from_secs(3)).unwrap_or(0) };
    ctl.set_total(cost.iter().sum::<u64>().saturating_add(add_room).max(1));

    let run = tmp.new_run()?;
    let (part, file, adjacent) = match adjacent_part(archive, &run) {
        Some((p, f)) => (p, f, true),
        None => {
            let p = run.join("new.zip");
            let f = File::create(&p)?;
            (p, f, false)
        }
    };
    let result = (|| -> Result<u64> {
        let mut zw = ZipWriter::new(crate::seekbuf::SeekWriteBuf::with_capacity(crate::seekbuf::ZIP_WRITE_BUF, file)?);
        let c = za.comment();
        // 원래 주석은 남의 데이터라 그대로 두지만, 「압축 파일 정보 지우기」를 켜고 파일을 넣을 때는 지운다
        // (주석에 만든 사람·PC 이름이 들어 있을 수 있음)
        if !c.is_empty() && !(copts.clean_info.comment && !add_inputs.is_empty()) {
            let _ = zw.set_raw_comment(c.to_vec().into_boxed_slice());
        }
        let comment_removed = !c.is_empty() && copts.clean_info.comment && !add_inputs.is_empty();
        for i in 0..n {
            ctl.check()?;
            if drop[i] {
                continue;
            }
            // 새로 넣는 폴더 항목과 겹치는 기존 폴더 항목은 한 번만 남김
            let f = za.by_index_raw(i)?;
            match &new_names[i] {
                Some(nn) => {
                    let nn = if f.is_dir() { format!("{nn}/") } else { nn.clone() };
                    zw.raw_copy_file_rename(f, nn)?
                }
                None => zw.raw_copy_file(f)?,
            }
            ctl.add_done(cost[i]);
        }
        let mut name_patches = Vec::new();
        if !add_inputs.is_empty() {
            let existing: Vec<String> = names.iter().enumerate().filter(|(i, _)| !drop[*i]).map(|(_, s)| s.clone()).collect();
            let (f, d, sk, patches, tally, lk) = zip_append_paths(&mut zw, add_inputs, prefix, copts, enc_pw.as_ref(), ctl, &existing, run.path(), pw_as_is, Some(&name_map))?;
            rep.clean = tally;
            rep.added_files = f;
            rep.added_dirs = d;
            rep.skipped = sk;
            rep.locked = lk;
            name_patches = patches;
        }
        rep.clean.comment_removed = comment_removed;
        let mut inner = zw.finish()?;
        inner.flush()?;
        drop_flush(inner);
        crate::zipname::patch_zip_file(&part, &name_patches).map_err(Error::Io)?;
        let flush = crate::safemove::flush_reserve(fs::metadata(&part).map_or(1, |m| m.len()));
        ctl.add_total(flush);
        crate::safemove::sync_file(&part)?;
        ctl.add_done(flush);
        // 새 파일이 제대로 읽히는지 확인
        let chk = ZipArchive::new(std::io::BufReader::new(File::open(&part)?))?;
        let expect = kept as u64 + rep.added_files + rep.added_dirs;
        if (chk.len() as u64) != expect {
            return Err(Error::Format(t!("새로 만든 ZIP 의 항목 수가 맞지 않아 원본을 그대로 뒀어요").into()));
        }
        Ok(fs::metadata(&part)?.len())
    })();
    match result {
        Ok(len) => {
            rep.bytes_out = len;
            let r = if adjacent {
                // 같은 폴더 안 새 파일로 바꿔 끼우면 원래 파일에 사용자가 준 권한이 빠지므로 읽어 두었다가 돌려 줌
                let prev = crate::platform::look_of(archive);
                crate::safemove::retry_busy(|| fs::rename(&part, archive)).map(|()| crate::safemove::settle_replaced(archive, prev)).map_err(Error::from)
            } else {
                move_path_replace(&part, archive, Some(&run))
            };
            if let Err(e) = r {
                let _ = fs::remove_file(&part);
                return Err(e);
            }
            rep.undo = hold;
            Ok(rep)
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(match e {
                Error::Io(_) if ctl.is_cancelled() => Error::Cancelled,
                e => e,
            })
        }
    }
}

fn drop_flush(_b: crate::seekbuf::SeekWriteBuf<File>) {}

/// 암호 확인으로 끝까지 풀어 보는 최대 크기 (넘으면 앞부분만 확인)
const CHECK_READ_MAX: u64 = 64 << 20;

/// 이미 들어 있는 암호 항목을 여는 암호 바이트 (CP949 → UTF-8 차례). 새로 넣는 항목도 같은 바이트로 암호화해야 한 암호로 다 풀린다.
/// 확인할 수 있는 암호 항목이 없으면 None (기본 규칙을 씀), 있는데 어느 쪽으로도 안 열리면 암호가 틀린 것
fn existing_password_bytes<R: std::io::Read + std::io::Seek>(za: &mut ZipArchive<R>, p: &Secret) -> Result<Option<Secret>> {
    // 암호 확인: 가장 작은 암호 항목을 검사값까지
    let Some(first) = (0..za.len())
        .filter_map(|i| za.by_index_raw(i).ok().filter(|f| f.encrypted() && !f.is_dir() && f.flags().as_u16() & 0x40 == 0).map(|f| (f.compressed_size(), i)))
        .min()
        .map(|(_, i)| i)
    else {
        return Ok(None);
    };
    let default = crate::compress::zip_password_bytes(p);
    let mut tries = vec![default];
    if tries[0].as_bytes() != p.as_bytes() {
        tries.push(p.clone());
    }
    let opens = |za: &mut ZipArchive<R>, c: &Secret| za.by_index_decrypt(first, c.as_bytes()).is_ok_and(|f| std::io::copy(&mut std::io::Read::take(f, CHECK_READ_MAX), &mut std::io::sink()).is_ok());
    match tries.into_iter().find(|c| opens(za, c)) {
        Some(c) => Ok(Some(c)),
        None => Err(Error::WrongPassword),
    }
}

/// 넣을 것과 이미 있는 것의 '파일 ↔ 폴더' 이름 겹침 (윈도우처럼 대소문자 무시) 확인.
/// 예전엔 그대로 만들어 '파일과 폴더 이름이 같은' 망가진 압축 파일이 생겼음 (성질 시험에서 발견).
/// 빈 폴더 자리에 같은 이름 파일을 넣는 것은 허용 → 지울 빈 폴더 이름(소문자)을 돌려줌.
/// 넣을 파일 가운데 이미 같은 이름(파일 또는 빈 폴더)이 있는 경로. 폴더 합치기는 넣지 않는다.
pub fn add_clash_names(l: &ArchiveListing, inputs: &[PathBuf], prefix: &str, copts: &CompressOptions, ctl: &Control) -> Result<Vec<String>> {
    let adds = add_names(inputs, prefix, copts, ctl)?;
    let ex: Vec<(String, bool)> = l.entries.iter().map(|e| (e.path.clone(), e.kind == crate::model::EntryKind::Dir)).collect();
    add_clashes(&ex, &adds)?;
    Ok(clash_file_names(&ex, &adds))
}

fn name_key(s: &str) -> String {
    s.trim_matches('/').to_lowercase()
}

fn clash_file_names(existing: &[(String, bool)], adds: &[(String, bool)]) -> Vec<String> {
    let mut ex_files: HashMap<String, String> = HashMap::new();
    let mut ex_dirs: HashSet<String> = HashSet::new();
    let mut nonempty: HashSet<String> = HashSet::new();
    for (n, is_dir) in existing {
        let k = name_key(n);
        if *is_dir {
            ex_dirs.insert(k.clone());
        } else {
            ex_files.entry(k.clone()).or_insert_with(|| n.trim_matches('/').to_string());
        }
        let mut cur = k.as_str();
        while let Some((parent, _)) = cur.rsplit_once('/') {
            ex_dirs.insert(parent.to_string());
            nonempty.insert(parent.to_string());
            cur = parent;
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (n, is_dir) in adds {
        if *is_dir {
            continue;
        }
        let k = name_key(n);
        let clash = ex_files.contains_key(&k) || (ex_dirs.contains(&k) && !nonempty.contains(&k));
        if clash && seen.insert(k.clone()) {
            let shown = ex_files.get(&k).cloned().unwrap_or_else(|| n.trim_matches('/').to_string());
            out.push(shown);
        }
    }
    out
}

/// 겹치는 이름에 대한 최종 이름. 빈 문자열은 건너뛰기. 키는 소문자 경로.
pub(crate) fn plan_add_names(existing: &[(String, bool)], adds: &[(String, bool)], policy: &AddExisting) -> HashMap<String, String> {
    let clashes: HashSet<String> = clash_file_names(existing, adds).into_iter().map(|s| name_key(&s)).collect();
    let mut used: HashSet<String> = existing.iter().map(|(n, _)| name_key(n)).collect();
    for (n, _) in adds {
        let k = name_key(n);
        if !clashes.contains(&k) {
            used.insert(k);
        }
    }
    let mut map = HashMap::new();
    for (n, is_dir) in adds {
        if *is_dir {
            continue;
        }
        let k = name_key(n);
        if !clashes.contains(&k) {
            continue;
        }
        match policy.choice(&k) {
            AddChoice::Skip => {
                map.insert(k, String::new());
            }
            AddChoice::Replace => {}
            AddChoice::KeepBoth => {
                let uniq = unique_entry_name(n.trim_matches('/'), &mut used);
                map.insert(k, uniq);
            }
        }
    }
    map
}

fn unique_entry_name(name: &str, used: &mut HashSet<String>) -> String {
    let taken = |n: &str, used: &HashSet<String>| used.contains(&n.to_lowercase());
    if !taken(name, used) {
        used.insert(name.to_lowercase());
        return name.to_string();
    }
    let (dir, base) = match name.rfind('/') {
        Some(i) => (&name[..=i], &name[i + 1..]),
        None => ("", name),
    };
    let lower = base.to_ascii_lowercase();
    let double = [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tar.lz4"];
    let (stem, ext) = match (double.iter().find(|e| lower.ends_with(*e) && base.len() > e.len()), base.rfind('.')) {
        (Some(e), _) => (base[..base.len() - e.len()].to_string(), base[base.len() - e.len()..].to_string()),
        (None, Some(i)) if i > 0 => (base[..i].to_string(), base[i..].to_string()),
        _ => (base.to_string(), String::new()),
    };
    for n in 2u32.. {
        let cand = format!("{dir}{stem} ({n}){ext}");
        if !taken(&cand, used) {
            used.insert(cand.to_lowercase());
            return cand;
        }
    }
    let cand = format!("{dir}{stem} ({}){ext}", std::process::id());
    used.insert(cand.to_lowercase());
    cand
}

pub(crate) fn add_clashes(existing: &[(String, bool)], adds: &[(String, bool)]) -> Result<Vec<String>> {

    use std::collections::HashSet;
    let key = |s: &str| s.trim_matches('/').to_lowercase();
    let mut ex_files: HashSet<String> = HashSet::new();
    let mut ex_dirs: HashSet<String> = HashSet::new();
    let mut nonempty: HashSet<String> = HashSet::new();
    for (n, is_dir) in existing {
        let k = key(n);
        if *is_dir {
            ex_dirs.insert(k.clone());
        } else {
            ex_files.insert(k.clone());
        }
        let mut cur = k.as_str();
        while let Some((parent, _)) = cur.rsplit_once('/') {
            ex_dirs.insert(parent.to_string());
            nonempty.insert(parent.to_string());
            cur = parent;
        }
    }
    let mut empty_dirs = Vec::new();
    for (n, is_dir) in adds {
        let k = key(n);
        let mut cur = k.as_str();
        while let Some((parent, _)) = cur.rsplit_once('/') {
            if ex_files.contains(parent) {
                let shown = n.trim_matches('/').get(..parent.len()).unwrap_or(parent).to_string();
                return Err(Error::Unsupported(t!("압축 파일 안에 '{a0}' 파일이 있어서 같은 이름의 폴더를 만들 수 없어요", a0 = shown)));
            }
            cur = parent;
        }
        if *is_dir && ex_files.contains(&k) {
            return Err(Error::Unsupported(t!("압축 파일 안에 '{a0}' 파일이 있어서 같은 이름의 폴더를 만들 수 없어요", a0 = n.trim_matches('/'))));
        }
        if !*is_dir && ex_dirs.contains(&k) {
            if nonempty.contains(&k) {
                return Err(Error::Unsupported(t!("압축 파일 안에 '{a0}' 폴더가 있어서 같은 이름의 파일을 넣을 수 없어요", a0 = n.trim_matches('/'))));
            }
            empty_dirs.push(k);
        }
    }
    Ok(empty_dirs)
}

pub(crate) fn add_names(inputs: &[PathBuf], prefix: &str, copts: &CompressOptions, ctl: &Control) -> Result<Vec<(String, bool)>> {
    let (items, _, _) = crate::compress::walk_inputs(inputs, &copts.limits, ctl, None, copts.clean_info.side)?;
    let pre = if prefix.is_empty() { String::new() } else { format!("{}/", prefix.trim_matches('/')) };
    Ok(items.iter().map(|i| (format!("{pre}{}", i.name), i.is_dir)).collect())
}

fn modify_7z(l: &ArchiveListing, op: &Op, password: Option<&Secret>, copts: &CompressOptions, ctl: &Control, tmp: &TempRoot) -> Result<ModifyReport> {
    if let Some(r) = crate::sevenzedit::try_modify(l, op, password, copts, ctl, tmp)? {
        return Ok(r);
    }
    let archive = &l.path;
    let hold = crate::undo::Hold::make(archive);
    let mut rep = ModifyReport::default();
    let run = tmp.new_run()?;
    let tree = run.join("tree");
    fs::create_dir_all(&tree)?;
    // 다시 만들 때 다른 항목이 빠지면 안 되므로 맥 파일(._·__MACOSX·.DS_Store)도 그대로 꺼낸다
    let mut lim = copts.limits.clone();
    lim.keep_mac_files = true;
    let eo = ExtractOptions { limits: lim, mode: Mode::Direct, password: password.cloned(), ..Default::default() };
    let er = extract_listing(l, &tree, &eo, ctl, tmp)?;
    // 꺼낼 때 빠지거나(링크) 이름이 바뀐(윈도우에서 못 쓰는 이름·대소문자만 다른 이름) 항목이 있으면
    // 다시 만든 7Z 에서 그 항목들이 말없이 바뀌므로 고치지 않고 멈춘다 (원본은 그대로)
    if !er.skipped.is_empty() || er.renamed > 0 || !er.case_renamed.is_empty() {
        return Err(Error::Unsupported(t!("이 7Z 에는 링크나 윈도우에서 그대로 쓸 수 없는 이름이 있어서, 바꾸면 다른 항목이 바뀌어요. 원본은 그대로 두었어요 (도구 › 「변환…」을 써 주세요)").into()));
    }
    match op {
        Op::Delete { paths } => {
            for p in clean_sel(paths)? {
                let target = tree.join(&p);
                if !target.starts_with(&tree) {
                    return Err(Error::Unsafe(t!("이상한 경로").into()));
                }
                if let Ok(md) = fs::symlink_metadata(&target) {
                    if md.is_dir() {
                        rep.removed += count_files(&target);
                        fs::remove_dir_all(&target)?;
                    } else {
                        fs::remove_file(&target)?;
                        rep.removed += 1;
                    }
                }
            }
            if rep.removed == 0 {
                return Err(Error::Format(t!("지울 항목을 압축 파일에서 찾지 못했어요").into()));
            }
        }
        Op::Rename { items } => {
            let names: Vec<String> = l.entries.iter().map(|e| normalize_name(&e.path)).collect();
            let plan = plan_renames(items, &names)?;
            // 서로 이름을 맞바꾸는 경우까지 안전하도록 먼저 임시 이름으로 옮긴 뒤 새 이름으로 옮긴다
            let mut moved = Vec::new();
            for (k, (f, to)) in plan.iter().enumerate() {
                let (src, dst) = (tree.join(f), tree.join(to));
                if !src.starts_with(&tree) || !dst.starts_with(&tree) {
                    return Err(Error::Unsafe(t!("이상한 경로").into()));
                }
                if fs::symlink_metadata(&src).is_err() {
                    continue;
                }
                let tmp_name = tree.join(format!(".hz-rename-{k}"));
                fs::rename(&src, &tmp_name)?;
                rep.renamed += names.iter().filter(|n| renamed_name(n, std::slice::from_ref(&(f.clone(), to.clone()))).is_some()).count() as u64;
                moved.push((tmp_name, dst));
            }
            for (tmp_name, dst) in moved {
                if let Some(pd) = dst.parent() {
                    fs::create_dir_all(pd)?;
                }
                fs::rename(&tmp_name, &dst)?;
            }
            if rep.renamed == 0 {
                return Err(Error::Format(t!("바꿀 항목을 압축 파일에서 찾지 못했어요").into()));
            }
        }
        Op::Add { inputs, prefix, existing } => {
            let base = if prefix.is_empty() { tree.clone() } else { tree.join(prefix.trim_matches('/')) };
            if !base.starts_with(&tree) {
                return Err(Error::Unsafe(t!("이상한 경로").into()));
            }
            let ex: Vec<(String, bool)> = l.entries.iter().map(|e| (e.path.clone(), e.kind == crate::model::EntryKind::Dir)).collect();
            let adds = add_names(inputs, prefix, copts, ctl)?;
            add_clashes(&ex, &adds)?;
            let name_map = plan_add_names(&ex, &adds, existing);
            fs::create_dir_all(&base)?;
            let (mut items, sk, side) = crate::compress::walk_inputs(inputs, &copts.limits, ctl, None, copts.clean_info.side)?;
            rep.skipped = sk;
            rep.clean.side_skipped = side;
            // 사진 위치: 사본을 만들어 그 사본을 넣음 (원본은 그대로)
            crate::compress::prepare_clean(&mut items, copts.clean_info, run.path(), ctl, &mut rep.clean)?;
            let pre = if prefix.is_empty() { String::new() } else { format!("{}/", prefix.trim_matches('/')) };
            for it in &items {
                ctl.check()?;
                let planned = format!("{pre}{}", it.name);
                let lc = planned.trim_end_matches('/').to_lowercase();
                if let Some(mapped) = name_map.get(&lc) {
                    if mapped.is_empty() {
                        continue;
                    }
                }
                let rel = match name_map.get(&lc) {
                    Some(m) if !m.is_empty() => m.strip_prefix(&pre).unwrap_or(m.as_str()).to_string(),
                    _ => it.name.clone(),
                };
                let dst = base.join(&rel);
                if it.is_dir {
                    fs::create_dir_all(&dst)?;
                    rep.added_dirs += 1;
                } else {
                    if let Some(pd) = dst.parent() {
                        fs::create_dir_all(pd)?;
                    }
                    let replacing = !name_map.contains_key(&lc);
                    if replacing {
                        if let (Some(pd), Some(fname)) = (dst.parent(), dst.file_name()) {
                            let want = fname.to_string_lossy().to_lowercase();
                            for e in fs::read_dir(pd)?.flatten() {
                                if e.file_name().to_string_lossy().to_lowercase() != want {
                                    continue;
                                }
                                if e.file_type()?.is_dir() {
                                    fs::remove_dir(e.path())?;
                                } else {
                                    fs::remove_file(e.path())?;
                                }
                                rep.replaced += 1;
                            }
                        }
                    }
                    fs::copy(&it.abs, &dst)?;
                    rep.added_files += 1;
                }
            }
        }
    }
    let mut tops: Vec<PathBuf> = fs::read_dir(&tree)?.collect::<std::io::Result<Vec<_>>>()?.into_iter().map(|e| e.path()).collect();
    tops.sort();
    if tops.is_empty() {
        return Err(Error::Unsupported(t!("모든 항목을 지우면 빈 압축 파일이 돼요. 파일 자체를 지워 주세요").into()));
    }
    let out = run.join("new.7z");
    let o = CompressOptions {
        format: Format::SevenZ,
        password: password.cloned(),
        encrypt_names: password.is_some(),
        solid: true,
        split_bytes: None,
        // 다시 묶을 때 원래 들어 있던 항목은 건드리지 않음 (새로 넣는 것은 위에서 이미 걸렀음)
        clean_info: crate::cleaninfo::CleanOpts::NONE,
        ..copts.clone()
    };
    ctl.begin_phase(0);
    let cr = compress(&tops, &out, &o, ctl, tmp)?;
    rep.bytes_out = cr.bytes_out;
    crate::safemove::sync_file(&out)?;
    move_path_replace(&out, archive, Some(&run))?;
    rep.undo = hold;
    Ok(rep)
}

fn count_files(d: &Path) -> u64 {
    fs::read_dir(d)
        .map(|rd| {
            rd.flatten()
                .map(|e| match e.file_type() {
                    Ok(t) if t.is_dir() => count_files(&e.path()),
                    _ => 1,
                })
                .sum()
        })
        .unwrap_or(0)
}

/// 목차 ZIP을 고친 뒤: 항목 위치가 바뀌어 옛 색인이 틀리므로 같은 내용으로 다시 만들어 바꾼다.
/// 메모·공개(암호) 여부는 원래 목차 그대로 두고, 작은 파일이라도 목차 ZIP으로 남긴다.
fn refresh_ai_index(archive: &Path, copts: &CompressOptions, password: Option<&Secret>, memo: &str, ctl: &Control, tmp: &TempRoot) -> Result<()> {
    let run = tmp.new_run()?;
    let out = run.join("ai-refresh.zip");
    let access = if password.is_some() { crate::compress::AiIndexAccess::Public } else { crate::compress::AiIndexAccess::Open };
    let o = CompressOptions {
        ai_index: true,
        ai_index_always: true,
        ai_index_access: access,
        ai_memo: memo.to_string(),
        password: password.cloned(),
        replace_existing: true,
        limits: copts.limits.clone(),
        fast: copts.fast,
        threads: copts.threads,
        ..Default::default()
    };
    convert(archive, &out, &o, password, ctl, tmp)?;
    crate::safemove::sync_file(&out)?;
    crate::safemove::move_replace(&out, archive, Some(&run))?;
    Ok(())
}

/// 어떤 형식이든 읽을 수 있는 압축 파일을 ZIP / 7Z / TAR 계열로 바꿔 `out` 에 만든다.
pub fn convert(archive: &Path, out: &Path, copts: &CompressOptions, password: Option<&Secret>, ctl: &Control, tmp: &TempRoot) -> Result<CompressReport> {
    let l = crate::open::open_archive_ctl(archive, password, &crate::limits::Limits::default(), ctl)?;
    let run = tmp.new_run()?;
    let tree = run.join("tree");
    fs::create_dir_all(&tree)?;
    let mut lim = copts.limits.clone();
    lim.keep_mac_files = true; // 변환은 내용을 그대로 옮긴다
    let eo = ExtractOptions { limits: lim, mode: Mode::Direct, password: password.cloned(), ..Default::default() };
    let er = extract_listing(&l, &tree, &eo, ctl, tmp)?;
    let mut tops = er.placed;
    if copts.ai_index {
        // 옛 색인은 새 색인으로 바뀐다
        tops.retain(|p| !(p.is_file() && p.file_name().is_some_and(|n| crate::compress::is_ai_index_name(&n.to_string_lossy())) && p.parent() == Some(tree.as_path())));
    }
    if tops.is_empty() {
        return Err(Error::Format(t!("바꿀 항목이 없어요").into()));
    }
    tops.sort();
    ctl.begin_phase(0);
    compress(&tops, out, copts, ctl, tmp)
}
