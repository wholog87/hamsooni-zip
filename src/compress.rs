//! 폴더/파일 → ZIP 압축. Deflate(기본, 어디서나 열림) / Zstd(작고 빠름, 고를 때만) / 저장(무압축).
//! 결과는 전용 임시 폴더에 먼저 만들고, 끝까지 성공했을 때만 목적지로 옮긴다 (실패·취소 시 흔적 없음).
//! 심볼릭 링크/재분석 지점은 따라가지 않고 건너뛴다.

use crate::t;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use zip::write::FullFileOptions;
use zip::{AesMode, CompressionMethod, ZipWriter};

use crate::error::{Error, Result};
use crate::extract::unique_name_among;
use crate::safemove;
use crate::limits::Limits;
use crate::model::{Control, EntryKind, SkipNote, Step};
use crate::platform::system_time_to_stamp;
use crate::secret::Secret;
use crate::tempdir::TempRoot;

mod aizip;
pub use aizip::{is_ai_index_name, is_ai_zip, is_hidden_indexed, open_hidden, open_hidden_at, open_hidden_with, read_front_index, FrontIndex, HiddenInner, FULL_NAME as AI_INDEX_FULL_NAME, INDEX_NAME as AI_INDEX_NAME, HIDDEN_PAYLOAD_NAME};
pub(crate) use aizip::peek_index_extra;

/// 새로 쓰는 사람의 ZIP 기본 압축 방식 (창·명령줄 공통). 결정: Deflate, Zstd 는 직접 고를 때만.
/// 기본을 바꾸려면 이 한 줄만 바꾸면 된다 (창 처음 값·설정 기본값·명령줄·시험이 모두 이 값을 따름).
/// 새 압축 파일의 기본 이름 (확장자 없이). 파일 하나 = 확장자를 뺀 이름, 폴더 하나 = 폴더 이름
/// 여러 개 = 들어 있는 폴더 이름. 모르면 「압축」. `date` 를 주면 뒤에 ` yyyy-mm-dd`.
pub fn default_stem(inputs: &[PathBuf], date: Option<(u16, u8, u8)>) -> String {
    let name_of = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty());
    let stem = match inputs {
        [one] if one.is_file() => {
            let full = name_of(one);
            one.file_stem().map(|n| n.to_string_lossy().into_owned()).filter(|s| !s.is_empty() && !s.starts_with('.') || full.is_none()).or(full)
        }
        [one] => name_of(one),
        [first, ..] => first.parent().and_then(name_of),
        [] => None,
    }
    .unwrap_or_else(|| t!("압축").to_string());
    match date {
        Some((y, m, d)) => format!("{stem} {y:04}-{m:02}-{d:02}"),
        None => stem,
    }
}

/// 오늘 날짜 (이 PC 시간대)
pub fn today() -> (u16, u8, u8) {
    let s = crate::platform::system_time_to_stamp(std::time::SystemTime::now());
    (s.year, s.month, s.day)
}

/// 나누기 미리 정한 크기 — 메일(20MB 제한, 첨부가 약 1.37배로 커지므로 13MB, 에서 25MB→20MB), FAT32(파일 하나 4GB 미만 → 4095MB)
pub const SPLIT_EMAIL: u64 = 13 << 20;
/// 일반 첨부가 파일 하나 10MB 까지인 메일(네이버 등)용 조각 9MB (네이버 기준은 파일 크기)
pub const SPLIT_EMAIL_10: u64 = 9 << 20;
pub const SPLIT_FAT32: u64 = 4095 << 20;

/// 명령줄 `--split` 값: 바이트 수, 단위(K·M·G, 1024 기준), 또는 이름(email·fat32)
pub fn parse_split(v: &str) -> Option<u64> {
    let t = v.trim().to_ascii_lowercase();
    match t.as_str() {
        "email" | "mail" => return Some(SPLIT_EMAIL),
        "fat32" | "usb" => return Some(SPLIT_FAT32),
        _ => {}
    }
    let t = t.strip_suffix('b').unwrap_or(&t);
    let (num, mul) = match t.chars().last()? {
        'k' => (&t[..t.len() - 1], 1u64 << 10),
        'm' => (&t[..t.len() - 1], 1 << 20),
        'g' => (&t[..t.len() - 1], 1 << 30),
        _ => (t, 1),
    };
    let n = num.trim().parse::<u64>().ok()?.checked_mul(mul)?;
    (n > 0).then_some(n)
}

pub const DEFAULT_ZIP_METHOD: Method = Method::Deflate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// 높은 압축률 + 빠름 (윈도우 탐색기 기본 기능은 못 엽니다 → 호환이 필요하면 Deflate)
    Zstd,
    /// 어디서나 열리는 호환 방식
    Deflate,
    /// 압축 없이 묶기만
    Store,
}

impl Method {
    /// 설정 파일에 쓰는 이름
    pub fn key(self) -> &'static str {
        match self {
            Method::Zstd => "zstd",
            Method::Deflate => "deflate",
            Method::Store => "store",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "zstd" => Some(Method::Zstd),
            "deflate" => Some(Method::Deflate),
            "store" => Some(Method::Store),
            _ => None,
        }
    }
}

/// 만들 압축 파일 형식
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Zip,
    /// 7Z (LZMA2). 방식(Method)은 무시하고 강도(Level)만 쓴다.
    SevenZ,
    /// TAR 계열 (암호 없음): 묶기만 / gzip / xz / zstd
    Tar,
    TarGz,
    TarXz,
    TarZst,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
        }
    }
    pub fn is_tar(self) -> bool {
        matches!(self, Format::Tar | Format::TarGz | Format::TarXz | Format::TarZst)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Fast,
    Normal,
    Max,
}

impl Level {
    /// 설정 파일에 쓰는 이름
    pub fn key(self) -> &'static str {
        match self {
            Level::Fast => "fast",
            Level::Normal => "normal",
            Level::Max => "max",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "fast" => Some(Level::Fast),
            "normal" => Some(Level::Normal),
            "max" => Some(Level::Max),
            _ => None,
        }
    }
}

/// 목차 ZIP을 암호로 만들 때, 목차를 밖에 둘지(공개) 파일과 함께 숨길지(비공개)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiIndexAccess {
    /// 암호 없음 (기본). 암호를 쓰려면 상세 모드에서 Public 또는 Hidden을 고른다
    #[default]
    Open,
    /// 목차(목록·메모)는 암호 없이, 파일만 AES-256
    Public,
    /// 안쪽에 목차 ZIP을 두고, 바깥은 AES-256 저장 항목으로 감싼다
    Hidden,
}

/// 목차 메모 최대 글자 수
pub const AI_MEMO_MAX: usize = 5_000;

/// 압축 파일 맨 끝에 항목 하나를 덧붙이는 갈고리 (예약 백업 기록 파일용).
/// 받는 것: 압축하려던 파일들(폴더 제외, 이름·크기·수정 시각), 열 수 없어 건너뛴 항목들. 돌려주는 것: (이름, 내용). None 이면 덧붙이지 않음.
/// 임시 파일에만 덧붙이고(저장 위치로 옮기기 전), 압축 파일 전체를 다시 쓰지 않는다.
#[derive(Clone)]
pub struct Trailer(pub std::sync::Arc<dyn Fn(&[TrailerFile], &[SkipNote]) -> Option<(String, Vec<u8>)> + Send + Sync>);

/// [`Trailer`] 갈고리에 넘기는 파일 하나의 정보
#[derive(Clone, Debug)]
pub struct TrailerFile {
    pub name: String,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
}

impl std::fmt::Debug for Trailer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Trailer")
    }
}

#[derive(Clone, Debug)]
pub struct CompressOptions {
    pub method: Method,
    pub level: Level,
    pub limits: Limits,
    pub format: Format,
    /// 있으면 AES-256 으로 암호화 (ZIP: WinZip AES-256, 7Z: AES-256 + SHA-256)
    pub password: Option<Secret>,
    /// 7Z 만: 파일 이름까지 숨기기(헤더 암호화)
    pub encrypt_names: bool,
    /// 7Z 만: 솔리드(전체를 한 덩어리로 압축 → 더 작지만 일부만 풀기는 느림)
    pub solid: bool,
    /// 지정하면 이 크기(바이트)로 쪼갬: `이름.zip.001`, `.002` …
    pub split_bytes: Option<u64>,
    /// ZIP 만: 항목 이름을 CP949 로 저장하고 UTF-8 플래그를 끄기 (윈도우 기본 압축 폴더·옛 프로그램 호환).
    /// 기본은 false(UTF-8 + 플래그). 넣을 수 없는 문자가 있으면 그 항목만 UTF-8 로 되돌린다.
    pub legacy_names: bool,
    /// ZIP + 암호만: AES 대신 옛 방식 암호(ZipCrypto)로. 윈도우 탐색기 기본 기능으로도 열리지만 훨씬 약하다.
    /// 켜면 압축 방식도 탐색기가 여는 Deflate 로 바꾼다 (Zstd 는 탐색기가 못 엶).
    pub zip_crypto: bool,
    /// 결과 이름이 이미 있을 때: true = 바꾸기(저장 창에서 사용자가 덮어쓰기를 확인한 경우만, 한 번에 바꿔서 반쪽 상태 없음)
    /// false(기본) = 덮어쓰지 않고 `이름 (2).zip` 처럼 새 이름으로. 실제 이름은 보고서의 `output`.
    pub replace_existing: bool,
    /// 「압축 파일 정보 지우기」(기본 꺼짐): 폴더 안 보조 파일 빼기, ZIP 시각은 현지 시각만
    /// 사진 위치 정보 찾아 알리기. 파일 내용은 바꾸지 않음. 자세한 것은 `cleaninfo` 모듈.
    pub clean_info: crate::cleaninfo::CleanOpts,
    /// 「여러 코어로 만들기」(기본 켜짐): ZIP 항목 여러 개를 동시에, 7Z 는 여러 조각을 동시에.
    /// 끄면 코어 하나만 씀. 결과 바이트는 일꾼 수와 상관없이 같다.
    pub fast: bool,
    /// 일꾼 수를 직접 정함 (0 = 자동: 코어 − 1, 최대 8 · 256MiB 이상 큰 작업 16). 시험·명령줄 `--threads=N` 용
    pub threads: usize,
    /// 「이미 압축된 파일은 그대로 담기」: 사진·동영상·압축 파일처럼 안 줄어드는 파일은 압축하지 않고 저장 (`storeguess`)
    pub keep_compressed: bool,
    /// 만든 뒤 끝까지 풀어 보며 검사하고, 통과하면 SHA-256 도 계산
    pub verify: bool,
    /// 빼고 압축할 폴더(절대 경로, `devdirs::find` 가 찾은 것). 안의 것은 하나도 넣지 않음
    pub exclude_dirs: Vec<PathBuf>,
    /// 목차 ZIP (ZIP 만, 필드명 `ai_index`, 기본 꺼짐): 맨 앞 `AI_INDEX.json` 목차 + 파일마다 따로 압축. 나눠 담기는 함께 못 씀. 암호는 상세 모드에서 목차 공개/비공개와 AES-256만
    pub ai_index: bool,
    /// 목차 ZIP + 암호일 때 목차 공개/비공개. 기본 Open(암호 없음)
    pub ai_index_access: AiIndexAccess,
    /// 목차에 붙는 메모 (최대 `AI_MEMO_MAX` 자). 비면 JSON에 넣지 않음
    pub ai_memo: String,
    /// 켜면 16KiB 미만으로 보통 ZIP에 넘기지 않고 목차를 넣는다
    pub ai_index_always: bool,
    /// 보통 ZIP(암호·목차·나눠 담기 없음)일 때만: 맨 끝에 기록 항목 하나를 덧붙임. 기본 None.
    pub trailer: Option<Trailer>,
}

impl Default for CompressOptions {
    fn default() -> Self {
        CompressOptions {
            method: DEFAULT_ZIP_METHOD,
            level: Level::Normal,
            limits: Limits::default(),
            format: Format::Zip,
            password: None,
            encrypt_names: true,
            solid: true,
            split_bytes: None,
            legacy_names: false,
            zip_crypto: false,
            replace_existing: false,
            clean_info: crate::cleaninfo::CleanOpts::NONE,
            fast: true,
            threads: 0,
            keep_compressed: true,
            verify: false,
            exclude_dirs: Vec::new(),
            ai_index: false,
            ai_index_access: AiIndexAccess::Open,
            ai_memo: String::new(),
            ai_index_always: false,
            trailer: None,
        }
    }
}

/// 쪼개기 최소 크기 (너무 작으면 조각이 수만 개가 됨)
pub const MIN_SPLIT_BYTES: u64 = 4096;

impl CompressOptions {
    fn zip_method(&self) -> CompressionMethod {
        if self.zip_crypto && self.password.as_ref().is_some_and(|p| !p.is_empty()) && self.method == Method::Zstd {
            return CompressionMethod::Deflated; // 탐색기 호환 암호: 탐색기가 여는 방식으로
        }
        match self.method {
            Method::Zstd => CompressionMethod::Zstd,
            Method::Deflate => CompressionMethod::Deflated,
            Method::Store => CompressionMethod::Stored,
        }
    }
    fn zip_level(&self) -> Option<i64> {
        let method = if self.zip_method() == CompressionMethod::Deflated { Method::Deflate } else { self.method };
        match (method, self.level) {
            (Method::Store, _) => None,
            (Method::Zstd, Level::Fast) => Some(1),
            (Method::Zstd, Level::Normal) => Some(6),
            (Method::Zstd, Level::Max) => Some(19),
            (Method::Deflate, Level::Fast) => Some(deflate_fast_level()),
            (Method::Deflate, Level::Normal) => Some(6),
            (Method::Deflate, Level::Max) => Some(9),
        }
    }
}

/// 전문가 모드: 이 설정으로 엔진에 실제로 넘기는 방식·강도 (예: 「Deflate 6」「Zstandard 19」「LZMA2 7」).
/// 엔진 이름과 숫자뿐이라 번역하지 않음. 계산은 압축할 때 쓰는 값(`zip_level`·`write_7z`·`write_tar`)과 같다
pub fn engine_label(o: &CompressOptions) -> String {
    let n = |fast: i64, normal: i64, max: i64| match o.level {
        Level::Fast => fast,
        Level::Normal => normal,
        Level::Max => max,
    };
    match o.format {
        Format::Zip => {
            let has_pw = o.password.as_ref().is_some_and(|p| !p.is_empty());
            match (o.zip_method(), o.zip_level()) {
                (_, None) => "Store".into(),
                (CompressionMethod::Deflated, Some(_)) if !has_pw && o.level == Level::Normal && o.method == Method::Deflate => "Deflate 7".into(),
                (CompressionMethod::Deflated, Some(l)) => format!("Deflate {l}"),
                (_, Some(l)) => format!("Zstandard {l}"),
            }
        }
        Format::SevenZ => format!("LZMA2 {}", n(1, 5, 7)),
        Format::Tar => "TAR".into(),
        Format::TarGz => format!("TAR + gzip {}", n(1, 6, 9)),
        Format::TarXz => format!("TAR + xz {}", n(1, 5, 7)),
        Format::TarZst => format!("TAR + Zstandard {}", n(1, 6, 19)),
    }
}

/// 전문가 모드: 7Z 사전 크기의 이 PC 상한 (실제는 자료 크기·묶는 방식에 맞춰 이보다 작거나 같음)
pub fn sevenz_dict_max(level: Level) -> u32 {
    let split = lzma2_dict_cap(level, SolidPlan::Split);
    let split = if level == Level::Max { lzma2_max_dict_cap(1 << 30, split, ram_total()) } else { split };
    split.max(lzma2_dict_cap(level, SolidPlan::Big))
}

/// ZIP 빠르게의 Deflate 강도. 1 이면 섞인 자료에서 약 42.6% 로 너무 컸고
/// 2 는 같은 자료에서 약 37.4% 로 38% 이하를 맞추는 가장 빠른 값이다 (상자 실측.
/// 시험·속도 측정용: `HZ_DEFLATE_LEVEL=0..9` 로 덮어쓸 수 있다.
pub const DEFLATE_FAST_LEVEL: i64 = 2;

fn deflate_fast_level() -> i64 {
    if let Ok(v) = std::env::var("HZ_DEFLATE_LEVEL") {
        if let Ok(n) = v.parse::<i64>() {
            return n.clamp(0, 9);
        }
    }
    DEFLATE_FAST_LEVEL
}

#[derive(Clone, Debug, Default)]
pub struct CompressReport {
    pub output: PathBuf,
    pub files: u64,
    pub dirs: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub skipped: Vec<SkipNote>,
    /// 쪼갰다면 만들어진 모든 조각 (첫 조각이 output)
    pub parts: Vec<PathBuf>,
    pub encrypted: bool,
    /// 한글 이름 호환을 켰지만 CP949 로 넣지 못해 UTF-8 로 저장한 항목 수
    pub name_fallbacks: u64,
    /// 암호를 옛 방식(ZipCrypto)으로 걸었음
    pub zip_crypto: bool,
    /// ZIP 항목을 실제로 Zstd 로 썼음 (윈도우 기본 압축 풀기 안내용). 옛 방식 암호는 Zstd 를 골라도 Deflate 로 쓰므로 false.
    pub zip_zstd: bool,
    /// 「압축 파일 정보 지우기」에서 고른 것 (모두 꺼짐이면 끈 것)
    pub clean_info: crate::cleaninfo::CleanOpts,
    /// 그 결과: 뺀 보조 파일·지운 위치 정보·못 지운 것
    pub clean: crate::cleaninfo::CleanTally,
    /// 「이미 압축된 파일은 그대로 담기」로 압축하지 않고 저장한 파일 수
    pub kept_as_is: u64,
    /// 만든 뒤 검사 결과 (None = 검사하지 않음)
    pub verify: Option<crate::verify::Verify>,
    /// 만든 파일(조각마다)의 SHA-256. 검사를 통과했을 때만 채움
    pub sha256: Vec<(PathBuf, String)>,
    /// 다른 프로그램이 잠가 두었거나(공유 위반) 읽을 권한이 없거나 사이에 사라져서 뺀 파일 (작업 전체는 계속)
    pub locked: Vec<SkipNote>,
    /// 「개발 폴더 빼기」로 뺀 폴더 (압축 안 이름)
    pub dev_excluded: Vec<String>,
    /// plan2 5: 영수증 (None = 만들지 않음, Err = 만들지 못한 까닭). 압축 자체의 성공과는 따로
    pub receipt: Option<std::result::Result<PathBuf, String>>,
    /// 7Z 최대 솔리드에서 고른 묶는 방식 (그 밖의 형식·강도는 None)
    pub solid_plan: Option<SolidPlan>,
    /// 목차 ZIP 모드에서 보통 ZIP 최대가 16KiB 미만이라 목차 없이 그 방식으로 만듦
    pub ai_zip_plain: bool,
    /// 따로 고른 입력끼리 이름이 같아 번호를 붙인 것 (원래 이름, 압축 파일 안 이름). 결과 안내·명령줄에 알림
    pub renamed_inputs: Vec<(String, String)>,
}

#[derive(Clone)]
pub(crate) struct Item {
    pub(crate) abs: PathBuf,
    pub(crate) name: String,
    pub(crate) is_dir: bool,
    pub(crate) size: u64,
    modified: Option<std::time::SystemTime>,
    #[allow(dead_code)]
    mode: Option<u32>,
}

fn is_reparse(_md: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        _md.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn unix_mode(md: &fs::Metadata, _is_dir: bool) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(md.permissions().mode() & 0o777)
    }
    #[cfg(not(unix))]
    {
        // 윈도우의 '읽기 전용'도 담는다 (전에는 늘 0o644 라 ZIP·7Z 에서 빠졌음)
        Some(if _is_dir { 0o755 } else if md.permissions().readonly() { 0o444 } else { 0o644 })
    }
}

/// ZIP 외부 속성: 위 16비트 유닉스 모드(종류+권한) + 아래 바이트 DOS 속성.
/// 실기: zip 크레이트는 윈도우(DOS 표시)에서 '읽기 전용' 비트를 `권한 & 0o444 == 0`(읽기 권한 없음)일 때만 켜서
/// 윈도우에서 만든 ZIP 은 읽기 전용이 늘 빠졌다 → 쓰기 권한이 없으면(0o222 없음) 직접 켠다. 폴더 비트는 윈도우에서만(전과 같은 바이트)
fn zip_external_attrs(mode: u32, is_dir: bool, windows: bool) -> u32 {
    let ty: u32 = if is_dir { 0o040000 } else { 0o100000 };
    let mut dos = 0u32;
    if is_dir && windows {
        dos |= 0x10;
    }
    if !is_dir && mode & 0o222 == 0 {
        dos |= 0x01;
    }
    ((ty | (mode & 0o777)) << 16) | dos
}

struct Walker<'a> {
    items: Vec<Item>,
    skipped: Vec<SkipNote>,
    limits: &'a Limits,
    ctl: &'a Control,
    out_canon: Option<PathBuf>,
    /// 「압축 파일 정보 지우기」: 폴더 안(깊이 1 이상)의 보조 파일을 뺌
    clean: bool,
    side_skipped: u64,
    exclude: &'a [PathBuf],
    excluded: Vec<String>,
    /// 파일은 폴더 목록에 함께 온 정보를 씀 (윈도우는 파일마다 따로 열지 않음). 크기·시각은 나중에 열어 보기에서 다시 읽음. 폴더는 예전처럼 따로 읽음
    dir_meta: bool,
}

/// 이름 끝이 점·공백인 절대 경로를 `\\?\` 형태로
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn verbatim_form(abs: &str) -> Option<String> {
    if abs.starts_with(r"\\?\") || abs.starts_with(r"\\.\") {
        return None;
    }
    let last = abs.rsplit(['\\', '/']).next().unwrap_or(abs);
    if last == "." || last == ".." || !(last.ends_with('.') || last.ends_with(' ')) {
        return None;
    }
    if let Some(unc) = abs.strip_prefix(r"\\") {
        return Some(format!(r"\\?\UNC\{unc}"));
    }
    let b = abs.as_bytes();
    (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')).then(|| format!(r"\\?\{}", abs.replace('/', "\\")))
}

/// 이름 끝이 점·공백이면 윗 폴더만 절대 경로로 바꾼 뒤 이름을 붙여 `\\?\` 형태로 (이름째 바꾸면 윈도우가 끝의 점·공백을 떼어 버림)
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn exact_with(p: &Path, absolute: impl Fn(&Path) -> Option<String>) -> PathBuf {
    if let Some(name) = p.file_name().and_then(|n| n.to_str()).filter(|n| n.ends_with('.') || n.ends_with(' ')) {
        let parent = p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        if let Some(v) = absolute(parent).and_then(|d| verbatim_form(&format!("{}\\{name}", d.trim_end_matches(['\\', '/'])))) {
            return PathBuf::from(v);
        }
    }
    p.to_path_buf()
}

/// 압축할 원본을 여는 경로 (윈도우에서 이름 끝이 점·공백이면 `\\?\` 형태)
pub(crate) fn exact_path(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        exact_with(p, |d| std::path::absolute(d).ok()?.to_str().map(String::from))
    }
    #[cfg(not(windows))]
    {
        p.to_path_buf()
    }
}

impl Walker<'_> {
    fn walk(&mut self, abs: &Path, name: String, depth: usize) -> Result<()> {
        self.walk_md(abs, name, depth, None)
    }

    fn walk_md(&mut self, abs: &Path, name: String, depth: usize, listed: Option<fs::Metadata>) -> Result<()> {
        self.ctl.check()?;
        if depth > self.limits.max_depth {
            return Err(Error::Unsafe(t!("폴더가 너무 깊어요: {name}", name = name)));
        }
        if self.items.len() >= self.limits.max_entries {
            return Err(Error::Bomb(t!("파일이 너무 많아서 안전하게 열 수 없어요").into()));
        }
        if self.clean && depth > 0 && crate::cleaninfo::is_side_file(&name) {
            self.side_skipped += 1;
            return Ok(());
        }
        if depth > 0 && self.exclude.iter().any(|e| e == abs) {
            self.excluded.push(name);
            return Ok(());
        }
        let md = match listed {
            Some(m) => m,
            None => fs::symlink_metadata(abs)?,
        };
        if md.file_type().is_symlink() || is_reparse(&md) {
            self.skipped.push(SkipNote { path: name, reason: t!("심볼릭 링크/연결 지점은 따라가지 않고 건너뛰었어요").into(), entry: Some(EntryKind::Symlink) });
            return Ok(());
        }
        if md.is_dir() {
            self.items.push(Item {
                abs: abs.to_path_buf(),
                name: name.clone(),
                is_dir: true,
                size: 0,
                modified: md.modified().ok(),
                mode: unix_mode(&md, true),
            });
            let mut kids: Vec<_> = fs::read_dir(abs)?.collect::<std::io::Result<_>>()?;
            kids.sort_by_key(|k| k.file_name());
            // 이름은 NFC 로 (macOS 등에서 온 '분해된 한글'이 다른 프로그램에서 자모로 갈라져 보이지 않게).
            // 바꾼 이름이 옆 파일과 같아지면(NFC·NFD 쌍, 깨진 이름) 'café (2).txt' 처럼 나눠 둘 다 담는다
            let kid_names = child_names(kids.iter().map(|k| k.file_name()));
            for (k, kn) in kids.into_iter().zip(kid_names) {
                let child = format!("{name}/{kn}");
                let listed = if self.dir_meta { k.metadata().ok().filter(|m| m.is_file() && !is_reparse(m)) } else { None };
                self.walk_md(&exact_path(&k.path()), child, depth + 1, listed)?;
            }
        } else if md.is_file() {
            // 결과 파일 자신은 넣지 않음. 이름이 같을 수 있을 때만 실제 경로를 확인 (윈도우는 확인할 때마다 파일을 열어서 파일이 많으면 느렸음)
            if let Some(o) = &self.out_canon {
                if (depth == 0 || maybe_same_name(abs, o)) && fs::canonicalize(abs).is_ok_and(|c| *o == c) {
                    return Ok(());
                }
            }
            self.items.push(Item {
                abs: abs.to_path_buf(),
                name,
                is_dir: false,
                size: md.len(),
                modified: md.modified().ok(),
                mode: unix_mode(&md, false),
            });
        } else {
            // 장치·파이프·소켓 같은 특수 파일: 읽으면 끝이 없거나 멈출 수 있어 담지 않고, 건너뛴 이름을 알린다
            self.skipped.push(SkipNote { path: name, reason: t!("일반 파일이 아니라서 건너뛰었어요").into(), entry: Some(special_kind(&md)) });
        }
        Ok(())
    }
}

/// 일반 파일·폴더·링크가 아닌 항목의 종류 (유닉스: 장치·파이프, 그 밖: 소켓·윈도우 특수 항목)
fn special_kind(md: &fs::Metadata) -> EntryKind {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        let ft = md.file_type();
        if ft.is_char_device() || ft.is_block_device() {
            return EntryKind::Device;
        }
        if ft.is_fifo() {
            return EntryKind::Fifo;
        }
    }
    #[cfg(not(unix))]
    let _ = md;
    EntryKind::Other
}

/// 두 경로의 마지막 이름이 같을 수 있는지 (대소문자 무시). 윈도우 짧은 이름(`ABC~1.ZIP`)일 수 있으면 늘 true
fn maybe_same_name(a: &Path, b: &Path) -> bool {
    let (Some(x), Some(y)) = (a.file_name(), b.file_name()) else { return true };
    let (x, y) = (x.to_string_lossy(), y.to_string_lossy());
    if x.contains('~') || y.contains('~') {
        return true;
    }
    x == y || x.to_lowercase() == y.to_lowercase()
}

/// 한 폴더 안 항목 이름들을 압축 파일에 넣을 이름으로 (NFC). 정규화·깨진 글자 바꾸기로 이름이 같아진 항목은
/// 원래 이름 그대로인 항목은 그대로 두고, 바뀐 쪽만 `이름 (2).확장자` 로 나눈다 (예전엔 ZIP 이 통째로 실패하거나 같은 이름이 둘 들어갔음).
/// 바뀐 이름이 하나도 없으면(거의 모든 폴더) 비교 없이 그대로.
pub(crate) fn child_names<I: IntoIterator<Item = std::ffi::OsString>>(raw: I) -> Vec<String> {
    let mut changed = false;
    let mut out: Vec<(String, bool)> = raw
        .into_iter()
        .map(|r| {
            let n = nfc(&r.to_string_lossy());
            let same = r.to_str() == Some(n.as_str());
            changed |= !same;
            (n, same)
        })
        .collect();
    if !changed {
        return out.into_iter().map(|(n, _)| n).collect();
    }
    let mut taken: std::collections::HashSet<String> = out.iter().filter(|(_, same)| *same).map(|(n, _)| n.clone()).collect();
    for (n, same) in out.iter_mut() {
        if *same {
            continue;
        }
        if !taken.insert(n.clone()) {
            let (stem, ext) = match n.rfind('.') {
                Some(i) if i > 0 => (n[..i].to_string(), n[i..].to_string()),
                _ => (n.clone(), String::new()),
            };
            let mut k = 2u32;
            let pick = loop {
                let c = format!("{stem} ({k}){ext}");
                if !taken.contains(&c) {
                    break c;
                }
                k += 1;
            };
            taken.insert(pick.clone());
            *n = pick;
        }
    }
    out.into_iter().map(|(n, _)| n).collect()
}

/// 유니코드 NFC 정규화 (압축 파일에 넣는 이름)
pub(crate) fn nfc(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfc().collect()
}

fn canon_out(out_path: &Path) -> Option<PathBuf> {
    out_path
        .parent()
        .and_then(|p| fs::canonicalize(p).ok())
        .zip(out_path.file_name())
        .map(|(p, n)| p.join(n))
}

/// 모은 항목, 건너뛴 것, (정보 지우기로) 뺀 보조 파일 수
pub(crate) type Walked = (Vec<Item>, Vec<SkipNote>, u64);

pub(crate) fn walk_inputs(inputs: &[PathBuf], limits: &Limits, ctl: &Control, out_canon: Option<PathBuf>, clean: bool) -> Result<Walked> {
    walk_inputs_ex(inputs, limits, ctl, out_canon, clean, &[], false).map(|(w, _, _)| w)
}

/// `exclude` 폴더는 빼고 모음. 두 번째 값 = 뺀 폴더 이름. `dir_meta` 면 크기·시각을 `drop_unopenable` 에서 다시 읽어야 함
pub(crate) fn walk_inputs_ex(inputs: &[PathBuf], limits: &Limits, ctl: &Control, out_canon: Option<PathBuf>, clean: bool, exclude: &[PathBuf], dir_meta: bool) -> Result<(Walked, Vec<String>, Vec<(String, String)>)> {
    ctl.set_step(Step::Scan);
    let mut w = Walker { items: Vec::new(), skipped: Vec::new(), limits, ctl, out_canon, clean, side_skipped: 0, exclude, excluded: Vec::new(), dir_meta };
    let mut used: Vec<String> = Vec::new();
    let mut renamed: Vec<(String, String)> = Vec::new();
    for inp in inputs {
        let base = inp
            .file_name()
            .map(|n| nfc(&n.to_string_lossy()))
            .ok_or_else(|| Error::Format(t!("이름 없는 경로는 압축할 수 없어요").into()))?;
        let name = unique_name_among(&base, inp.is_dir(), &used);
        if name != base {
            renamed.push((base.clone(), name.clone()));
        }
        used.push(name.clone());
        w.walk(&exact_path(inp), name, 0)?;
    }
    ctl.set_step(Step::None);
    Ok(((w.items, w.skipped, w.side_skipped), w.excluded, renamed))
}

/// 기존 ZIP 쓰기 도구에 파일/폴더를 덧붙인다 (modify.rs 에서 사용). 돌려주는 값: (파일 수, 폴더 수, 넣은 항목 이름들, 건너뜀)
pub(crate) fn zip_append_paths<W: Write + std::io::Seek>(
    zw: &mut ZipWriter<W>,
    inputs: &[PathBuf],
    prefix: &str,
    opts: &CompressOptions,
    password: Option<&Secret>,
    ctl: &Control,
    existing_dirs: &[String],
    scratch: &Path,
    pw_as_is: bool,
    name_map: Option<&std::collections::HashMap<String, String>>,
) -> Result<(u64, u64, Vec<SkipNote>, Vec<(Vec<u8>, Vec<u8>)>, crate::cleaninfo::CleanTally, Vec<SkipNote>)> {
    let (mut items, skipped, side) = walk_inputs(inputs, &opts.limits, ctl, None, opts.clean_info.side)?;
    let mut tally = crate::cleaninfo::CleanTally { side_skipped: side, ..Default::default() };
    prepare_clean(&mut items, opts.clean_info, scratch, ctl, &mut tally)?;
    let total: u64 = items.iter().map(|i| i.size).sum();
    if total > opts.limits.max_total_bytes {
        return Err(Error::Bomb(t!("추가할 총 크기가 한도를 넘어요").into()));
    }
    ctl.set_total(ctl.done.load(std::sync::atomic::Ordering::Relaxed).saturating_add(total).max(1));
    let pre = if prefix.is_empty() { String::new() } else { format!("{}/", prefix.trim_matches('/')) };
    let items: Vec<Item> = items
        .into_iter()
        .filter_map(|mut i| {
            let planned = format!("{pre}{}", i.name);
            let lc = planned.trim_end_matches('/').to_lowercase();
            if let Some(map) = name_map {
                match map.get(&lc) {
                    Some(s) if s.is_empty() => return None,
                    Some(s) => {
                        i.name = s.strip_prefix(&pre).unwrap_or(s.as_str()).to_string();
                    }
                    None => {}
                }
            }
            if i.is_dir && existing_dirs.iter().any(|d| *d == format!("{pre}{}", i.name)) {
                return None;
            }
            Some(i)
        })
        .collect();
    let mut locked = Vec::new();
    let (f, d, _fb, patches, _kept) = add_items_to_zip(zw, &items, prefix, opts, password, pw_as_is, ctl, scratch, &mut locked)?;
    // 링크라서 건너뛴 것(skipped)과 열 수 없거나 읽는 사이 바뀌어 뺀 것(locked)은 따로 돌려줌
    Ok((f, d, skipped, patches, tally, locked))
}

/// 「압축 파일 정보 지우기」 준비: 위치 지우기를 골랐으면 JPEG·PNG 의 위치를 지운 **사본**을 `scratch` 에 만들고
/// 그 항목이 사본을 가리키게 한다 (원본 파일은 열어 읽기만). 고르지 않았으면 위치가 있는지 알리기만.
pub(crate) fn prepare_clean(items: &mut [Item], co: crate::cleaninfo::CleanOpts, scratch: &Path, ctl: &Control, tally: &mut crate::cleaninfo::CleanTally) -> Result<()> {
    use crate::cleaninfo::{self as ci, Gps};
    use crate::gpsstrip::{self as gs, Strip};
    if !co.any() {
        return Ok(());
    }
    let dir = scratch.join("gps");
    let mut made = false;
    for (i, it) in items.iter_mut().enumerate().filter(|(_, i)| !i.is_dir) {
        ctl.check()?;
        let photo = ci::is_photo(&it.name);
        if !photo {
            if ci::may_hold_inner_info(&it.name) {
                tally.inner_unchecked += 1;
            }
            continue;
        }
        if !co.gps {
            match ci::photo_gps(&it.abs) {
                Gps::Found => tally.gps_found += 1,
                Gps::None => {}
                Gps::Unknown => tally.photos_unchecked += 1,
            }
            continue;
        }
        // 위치 지우기: JPEG·PNG 만 고치고, 나머지는 위치가 있거나 확인 못 하면 '못 지움'
        let found = || !matches!(ci::photo_gps(&it.abs), Gps::None);
        if !ci::is_strippable_photo(&it.name) {
            if found() {
                tally.gps_kept_format += 1;
            }
            continue;
        }
        if it.size > gs::MAX_BYTES {
            if found() {
                tally.gps_kept_big += 1;
            }
            continue;
        }
        let mut b = Vec::with_capacity(it.size as usize);
        let src = match open_shared(&it.abs) {
            Ok(f) => f,
            Err(e) if unopenable_reason(&e).is_some() => continue,
            Err(e) => return Err(named_open_error(&it.name, &e)),
        };
        src.take(gs::MAX_BYTES + 1).read_to_end(&mut b)?;
        if b.len() as u64 > gs::MAX_BYTES {
            tally.gps_kept_big += 1;
            continue;
        }
        match gs::strip_gps(&b) {
            Strip::Clean => {}
            Strip::Stripped(v) => {
                if !made {
                    fs::create_dir_all(&dir)?;
                    made = true;
                }
                let p = dir.join(format!("{i}.bin"));
                fs::write(&p, &v)?;
                it.abs = p;
                it.size = v.len() as u64;
                tally.gps_removed += 1;
            }
            Strip::Unsafe => tally.gps_kept_unsafe += 1,
            // 이름은 .jpg 인데 속은 다른 형식
            Strip::Unsupported => {
                if gs::has_gps(&b) || !matches!(ci::gps_in_bytes(&b[..b.len().min(1 << 20)]), Gps::None) {
                    tally.gps_kept_format += 1;
                }
            }
        }
    }
    Ok(())
}

/// 만든 ZIP(임시 파일)의 맨 끝에 작은 항목 하나를 덧붙인다. 새 중앙 목록만 다시 쓰고 앞쪽 내용은 건드리지 않는다.
/// 이름에 한글이 있으면 ZIP 의 「UTF-8 이름」 표시를 켠다(zip 크레이트가 켬 — 시험이 확인). 암호가 걸린 압축이면 같은 암호(AES-256)로 잠가 넣는다.
/// 잠글 수 없는 경우(옛 방식 암호 등)는 평문으로 넣지 않고 `Ok(false)` 로 뺀다.
fn append_zip_entry(part: &Path, name: &str, body: &[u8], password: Option<&Secret>, legacy_crypto: bool) -> Result<bool> {
    if password.is_some() && legacy_crypto {
        return Ok(false);
    }
    let f = fs::OpenOptions::new().read(true).write(true).open(part)?;
    let mut zw = ZipWriter::new_append(f)?;
    let mut o = FullFileOptions::default().compression_method(CompressionMethod::Deflated);
    let zip_pw = password.map(zip_password_bytes);
    if let Some(p) = zip_pw.as_ref() {
        o = o.with_aes_encryption_bytes(AesMode::Aes256, p.as_bytes());
    }
    zw.start_file(name, o)?;
    zw.write_all(body)?;
    let f = zw.finish()?;
    f.sync_all()?;
    Ok(true)
}

/// 추가될 이름 목록 (겹치는 기존 항목을 미리 알기 위해)
pub(crate) fn planned_names(inputs: &[PathBuf], prefix: &str, limits: &Limits, ctl: &Control, clean: bool) -> Result<Vec<String>> {
    let (items, _, _) = walk_inputs(inputs, limits, ctl, None, clean)?;
    let pre = if prefix.is_empty() { String::new() } else { format!("{}/", prefix.trim_matches('/')) };
    Ok(items.iter().map(|i| format!("{pre}{}", i.name)).collect())
}

pub fn compress(
    inputs: &[PathBuf],
    out_path: &Path,
    opts: &CompressOptions,
    ctl: &Control,
    tmp: &TempRoot,
) -> Result<CompressReport> {
    crate::platform::prep_worker_cpu();
    if inputs.is_empty() {
        return Err(Error::Format(t!("압축할 파일이 없어요").into()));
    }
    let out_canon = canon_out(out_path);
    let ((items, skipped, side_skipped), dev_excluded, renamed_inputs) = walk_inputs_ex(inputs, &opts.limits, ctl, out_canon, opts.clean_info.side, &opts.exclude_dirs, true)?;
    let run = tmp.new_run()?;
    // 정보 지우기: 사진 위치 지우기(사본) 또는 알리기, 확인하지 않는 형식 세기
    let mut items = items;
    let mut clean = crate::cleaninfo::CleanTally { side_skipped, ..Default::default() };
    // ZIP 은 쓸 때 한 번만 연다. 다른 형식은 고체 묶음 전에 건너뛸 항목을 가려 둔다
    let mut locked = Vec::new();
    if opts.format != Format::Zip {
        locked = drop_unopenable(&mut items, ctl)?;
        if items.is_empty() && !locked.is_empty() {
            return Err(Error::Format(t!("압축할 수 있는 파일이 없어요 (모두 다른 프로그램이 쓰고 있거나 읽을 수 없어요)").into()));
        }
    }
    prepare_clean(&mut items, opts.clean_info, run.path(), ctl, &mut clean)?;
    let total: u64 = items.iter().map(|i| i.size).sum();
    if total > opts.limits.max_total_bytes {
        return Err(Error::Bomb(t!("압축할 총 크기가 한도를 넘어요").into()));
    }
    // 나눠 담기: 나누는 몫을 미리 분모에 둬 나누기 시작할 때 막대가 뒤로 가지 않게
    let split_room = if opts.split_bytes.is_some_and(|s| s > 0) { total.saturating_add(total / 64).saturating_add(64 << 10) } else { 0 };
    // 내려 쓰기 몫도 처음부터 분모에 둬, 본문이 끝난 뒤 분모가 늘어 막대가 뒤로 가지 않게 (실제 크기는 끝에서 바꿈)
    let flush_room = safemove::flush_reserve(total);
    ctl.set_total(total.saturating_add(split_room).saturating_add(flush_room).max(1));

    let part = run.join(format!("out.{}.part", opts.format.ext()));
    let password = opts.password.as_ref().filter(|p| !p.is_empty());
    if password.is_some() && opts.format.is_tar() {
        return Err(Error::Unsupported(t!("TAR 형식은 암호를 지원하지 않아요 (ZIP 이나 7Z 를 쓰세요)").into()));
    }
    if opts.ai_index {
        if opts.format != Format::Zip {
            return Err(Error::Unsupported(t!("목차 ZIP은 ZIP 형식에서만 만들 수 있어요").into()));
        }
        if opts.zip_crypto && password.is_some() {
            return Err(Error::Unsupported(t!("목차 ZIP의 암호는 AES-256만 쓸 수 있어요").into()));
        }
        if password.is_some() && opts.ai_index_access == AiIndexAccess::Open {
            return Err(Error::Unsupported(t!("목차 ZIP에 암호를 쓰려면 상세 모드에서 목차 공개 또는 목차 비공개를 고르세요").into()));
        }
        if opts.ai_index_access != AiIndexAccess::Open && password.is_none() {
            return Err(Error::Unsupported(t!("목차 공개·비공개는 암호와 함께 쓰세요").into()));
        }
        if opts.split_bytes.is_some_and(|s| s > 0) {
            return Err(Error::Unsupported(t!("목차 ZIP은 나눠 담을 수 없어요").into()));
        }
    }
    let mut solid_plan = None;
    let mut ai_zip_plain = false;
    let (files, dirs, name_fallbacks, kept_as_is) = match opts.format {
        Format::Zip => {
            let r = if opts.ai_index {
                // 작은 묶음도 일반 ZIP으로 떨어지지만, 이 이름이 있으면 읽는 쪽이 목차 ZIP으로 오해함
                if let Some(i) = items.iter().find(|i| is_ai_index_name(&i.name)) {
                    return Err(Error::Format(t!("맨 위에 '{a0}' 파일이 있어 목차 ZIP을 만들 수 없어요. 이름을 바꿔 주세요", a0 = i.name.as_str()).into()));
                }
                if let Some(plain) = try_plain_zip_max(&items, &part, opts, ctl, &mut locked)? {
                    ai_zip_plain = true;
                    plain
                } else {
                    let (f, d, n, k, _) = aizip::write(&items, &part, opts, ctl, &mut locked)?;
                    if let Some(pw) = password {
                        match opts.ai_index_access {
                            AiIndexAccess::Hidden => aizip::wrap_hidden(&part, pw)?,
                            AiIndexAccess::Public => aizip::rewrite_public(&part, pw, opts)?,
                            AiIndexAccess::Open => {}
                        }
                    }
                    (f, d, n, k)
                }
            } else {
                write_zip(&items, &part, opts, password, ctl, &mut locked)?
            };
            if r.0 == 0 && r.1 == 0 && !locked.is_empty() {
                return Err(Error::Format(t!("압축할 수 있는 파일이 없어요 (모두 다른 프로그램이 쓰고 있거나 읽을 수 없어요)").into()));
            }
            r
        }
        Format::SevenZ => {
            // 읽는 사이 바뀐 파일로 멈췄으면 「손상」·「읽거나 쓰지 못했어요」 대신 그 까닭을 그대로
            // 기록 파일: 7Z 는 끝에 덧붙일 수 없어서 쓰기 전에 임시 파일로 만들어 한 항목으로 같이 담는다 (암호가 있으면 다른 항목과 같은 암호로 잠김)
            let mut note_added = false;
            if let Some(tr) = opts.trailer.as_ref() {
                let files_seen: Vec<TrailerFile> = items.iter().filter(|i| !i.is_dir).map(|i| TrailerFile { name: i.name.clone(), size: i.size, modified: i.modified }).collect();
                if let Some((name, body)) = (tr.0)(&files_seen, &locked) {
                    let np = run.join("backup-note.txt");
                    fs::write(&np, &body)?;
                    items.push(Item { abs: np, name, is_dir: false, size: body.len() as u64, modified: Some(std::time::SystemTime::now()), mode: None });
                    note_added = true;
                }
            }
            // 읽는 사이 바뀐 파일은 ZIP 처럼 빼고 나머지를 담아 알림 (예전엔 7Z 만 통째로 실패했음)
            let (f, d, k, plan) = retry_changed(&items, ctl, &mut locked, |cur| write_7z(cur, &part, opts, password, ctl)).map_err(|e| match &e {
                Error::Io(io) if io.to_string().contains(changed_note("").reason.as_str()) => Error::Format(io.to_string()),
                _ => e,
            })?;
            if f == 0 && d == 0 && !locked.is_empty() {
                return Err(Error::Format(t!("압축할 수 있는 파일이 없어요 (모두 다른 프로그램이 쓰고 있거나 읽을 수 없어요)").into()));
            }
            solid_plan = plan;
            // 기록 파일은 파일 개수에 세지 않음
            (if note_added { f.saturating_sub(1) } else { f }, d, 0, k)
        }
        f => {
            let (f, d) = retry_changed(&items, ctl, &mut locked, |cur| write_tar(cur, &part, f, opts, ctl))?;
            if f == 0 && d == 0 && !locked.is_empty() {
                return Err(Error::Format(t!("압축할 수 있는 파일이 없어요 (모두 다른 프로그램이 쓰고 있거나 읽을 수 없어요)").into()));
            }
            (f, d, 0, 0)
        }
    };
    // 기록 파일 넣기. ZIP(일반·목차·나누기 모두 — 나누기는 이 뒤에 쪼개므로 영향 없음)은 끝에 덧붙이고, 7Z 는 위에서 항목으로 이미 넣었다.
    // 암호가 걸린 ZIP 은 같은 암호로 잠가 넣고, 잠글 수 없으면(옛 방식 암호·암호 걸린 목차 ZIP) 평문으로 넣지 않고 뺀다.
    if let Some(tr) = opts.trailer.as_ref().filter(|_| opts.format == Format::Zip) {
        let lockable = password.is_none() || !opts.ai_index;
        if lockable {
            let files_seen: Vec<TrailerFile> = items.iter().filter(|i| !i.is_dir).map(|i| TrailerFile { name: i.name.clone(), size: i.size, modified: i.modified }).collect();
            if let Some((name, body)) = (tr.0)(&files_seen, &locked) {
                append_zip_entry(&part, &name, &body, password, opts.zip_crypto)?;
            }
        }
    }
    let bytes_guess = fs::metadata(&part).map(|m| m.len()).unwrap_or(1);
    let flush = safemove::flush_reserve(bytes_guess);
    ctl.set_step(Step::Flush);
    ctl.swap_reserved(flush_room, flush);
    safemove::sync_file(&part)?;
    ctl.add_done(flush);
    let bytes_out = fs::metadata(&part)?.len();
    ctl.check()?;
    if split_room > 0 && opts.split_bytes.filter(|s| *s < bytes_out).is_none() {
        ctl.set_total(ctl.done.load(std::sync::atomic::Ordering::Relaxed).max(1));
    }

    let mut parts_out: Vec<PathBuf> = Vec::new();
    // 다른 드라이브(USB 등)로 옮겨 쓰는 동안은 「저장 위치로 옮기기」 단계로 실제로 내려 쓴 만큼 진행을 알린다
    let placed = safemove::with_save_progress(ctl, || -> Result<PathBuf> {
        Ok(if let Some(sz) = opts.split_bytes.filter(|s| *s > 0 && *s < bytes_out) {
            if sz < MIN_SPLIT_BYTES {
                return Err(Error::Format(t!("조각 크기는 최소 {a0} 바이트예요", a0 = MIN_SPLIT_BYTES)));
            }
            let pieces = bytes_out.div_ceil(sz);
            if pieces > 99_999 {
                return Err(Error::Format(t!("조각이 너무 많아져요. 조각 크기를 키워 주세요").into()));
            }
            // 조각들을 임시 폴더에 만든 뒤 하나씩 옮김 (중간에 실패하면 이미 옮긴 조각도 지움)
            // ZIP 은 가능하면 표준 분할(.z01 .z02 … .zip) 로, 아니면 이름.zip.001 방식으로
            let zspan = if opts.format == Format::Zip { crate::zipspan::split_zip(&part, &run.join("zpieces"), sz, ctl)? } else { None };
            let dir = out_path.parent().map(Path::to_path_buf).unwrap_or_default();
            let fname = out_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let (staged, zsplit) = match zspan {
                Some(zp) => (zp, true),
                None => (split_file(&part, &run.join("pieces"), sz, ctl)?, false),
            };
            let width = 3.max(pieces.to_string().len());
            // 조각 이름들: 표준 분할은 이름.z01 … 이름.zip, 아니면 이름.zip.001 …
            let names_for = |fname: &str| -> Vec<PathBuf> {
                let n = staged.len();
                if zsplit {
                    let (stem, ext) = match fname.rfind('.') {
                        Some(i) if i > 0 => (&fname[..i], &fname[i..]),
                        _ => (fname, ""),
                    };
                    (0..n).map(|i| if i + 1 == n { dir.join(format!("{stem}{ext}")) } else { dir.join(format!("{stem}.z{:02}", i + 1)) }).collect()
                } else {
                    (0..n).map(|i| dir.join(format!("{fname}.{:0width$}", i + 1))).collect()
                }
            };
            let mut dests = names_for(&fname);
            if !opts.replace_existing {
                // 조각 중 하나라도 이미 있으면 전체 이름을 '이름 (2).zip' 식으로 바꿔 남의 파일을 피함
                let (stem, ext) = match fname.rfind('.') {
                    Some(i) if i > 0 => (fname[..i].to_string(), fname[i..].to_string()),
                    _ => (fname.clone(), String::new()),
                };
                let mut k = 2u32;
                while dests.iter().any(|d| fs::symlink_metadata(d).is_ok()) && k < 100_000 {
                    dests = names_for(&format!("{stem} ({k}){ext}"));
                    k += 1;
                }
            }
            for sp in &staged {
                safemove::sync_file(sp)?;
            }
            if opts.replace_existing {
                let extras = leftover_split_parts(&dir, &dests, &fname, zsplit);
                safemove::replace_split_set(&staged, &dests, &extras, Some(&run))?;
                parts_out.extend(dests.iter().cloned());
            } else {
                for (sp, dest) in staged.iter().zip(&dests) {
                    if let Err(e) = safemove::move_noreplace(sp, dest, Some(&run)) {
                        for d in &parts_out {
                            let _ = fs::remove_file(d);
                        }
                        return Err(e.into());
                    }
                    parts_out.push(dest.clone());
                }
            }
            let _ = fs::remove_file(&part);
            if zsplit { dests.last().cloned().unwrap_or_default() } else { parts_out[0].clone() }
        } else if opts.replace_existing {
            replace_to_bin(&part, out_path, &run).map_err(Error::from)?;
            parts_out.push(out_path.to_path_buf());
            out_path.to_path_buf()
        } else {
            let dir = match out_path.parent() {
                Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
                _ => PathBuf::from("."),
            };
            fs::create_dir_all(&dir)?;
            let fname = out_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| format!("archive.{}", opts.format.ext()));
            let placed = safemove::place_unique(&part, &dir, &fname, false, Some(&run))?;
            parts_out.push(placed.clone());
            placed
        })
    });
    let output = match placed {
        Err(_) if ctl.is_cancelled() => return Err(Error::Cancelled),
        r => r?,
    };
    let left_out: std::collections::HashSet<&str> = locked.iter().map(|n| n.path.as_str()).collect();
    let bytes_in = total.saturating_sub(items.iter().filter(|i| !i.is_dir && left_out.contains(i.name.as_str())).map(|i| i.size).sum::<u64>());
    Ok(CompressReport {
        output,
        files,
        dirs,
        bytes_in,
        bytes_out,
        skipped,
        parts: parts_out,
        encrypted: password.is_some(),
        name_fallbacks,
        zip_crypto: password.is_some() && opts.zip_crypto && opts.format == Format::Zip,
        zip_zstd: opts.format == Format::Zip && !opts.ai_index && opts.zip_method() == CompressionMethod::Zstd,
        clean_info: opts.clean_info,
        clean,
        kept_as_is,
        verify: None,
        sha256: vec![],
        locked,
        dev_excluded,
        receipt: None,
        solid_plan,
        ai_zip_plain,
        renamed_inputs,
    })
    .map(|mut rep| {
        if opts.verify {
            verify_into(&mut rep, password, ctl, tmp);
        }
        rep
    })
}

/// 만든 압축 파일을 검사하고, 통과하면 SHA-256 을 계산해 보고서에 넣는다 (검사를 멈추면 SHA-256 도 건너뜀)
pub fn verify_into(rep: &mut CompressReport, password: Option<&Secret>, ctl: &Control, tmp: &TempRoot) {
    for p in &rep.parts {
        let _ = safemove::sync_file(p);
    }
    let v = crate::verify::verify_archive(&rep.output, password, ctl, tmp);
    if v.passed() {
        rep.sha256 = crate::verify::sha256_parts(&rep.parts, ctl).unwrap_or_default();
    }
    ctl.begin_phase(0);
    rep.verify = Some(v);
}

/// SystemTime → 윈도우 FILETIME (1601년부터 100ns). 1601년 이전·너무 먼 미래는 None
/// NTFS 시각 칸(0x000A, 36바이트)을 중앙 디렉터리에만 넣는다.
fn zip_ntfs_central_only<'a, 'b>(mut o: FullFileOptions<'a, 'b>, m: u64) -> Result<FullFileOptions<'a, 'b>> {
    let mut data = Vec::with_capacity(32);
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&0x0001u16.to_le_bytes());
    data.extend_from_slice(&24u16.to_le_bytes());
    data.extend_from_slice(&m.to_le_bytes());
    data.extend_from_slice(&m.to_le_bytes());
    data.extend_from_slice(&m.to_le_bytes());
    o.add_extra_field(0x000A, data, true)?;
    Ok(o)
}

fn filetime_of(t: std::time::SystemTime) -> Option<u64> {
    const EPOCH_DIFF: u64 = 116_444_736_000_000_000;
    match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => u64::try_from(d.as_nanos() / 100).ok()?.checked_add(EPOCH_DIFF),
        Err(e) => EPOCH_DIFF.checked_sub(u64::try_from(e.duration().as_nanos() / 100).ok()?),
    }
}

/// 같은 분할 세트의 옛 조각 중, 이번 새 세트 이름에 없는 것 (새 세트가 더 짧을 때). 이름 모양이 맞는 것만.
fn leftover_split_parts(dir: &Path, dests: &[PathBuf], fname: &str, zsplit: bool) -> Vec<PathBuf> {
    let want: std::collections::HashSet<&PathBuf> = dests.iter().collect();
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        if want.contains(&p) {
            continue;
        }
        let name = ent.file_name(); let Some(n) = name.to_str() else { continue };
        let hit = if zsplit {
            let stem = match fname.rfind('.') {
                Some(i) if i > 0 => &fname[..i],
                _ => fname,
            };
            let pre = format!("{stem}.z");
            n.starts_with(&pre) && n.len() > pre.len() && n[pre.len()..].bytes().all(|b| b.is_ascii_digit())
        } else {
            let pre = format!("{fname}.");
            n.starts_with(&pre) && n.len() > pre.len() && n[pre.len()..].bytes().all(|b| b.is_ascii_digit())
        };
        if hit {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// 큰 파일을 `size` 바이트씩 잘라 `dir/piece.NNNNN` 으로 저장 (원본은 다 쪼갠 뒤 호출자가 지움)
pub(crate) fn start_split_progress(ctl: &Control, len: u64) {
    ctl.set_step(Step::Split);
    ctl.set_total(ctl.done.load(std::sync::atomic::Ordering::Relaxed).saturating_add(len).max(1));
}

fn split_file(src: &Path, dir: &Path, size: u64, ctl: &Control) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(dir)?;
    let mut input = BufReader::new(File::open(src)?);
    let src_len = fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    start_split_progress(ctl, src_len);
    let mut out = Vec::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut idx = 0usize;
    loop {
        let path = dir.join(format!("piece.{idx:05}"));
        let mut w = BufWriter::new(File::create(&path)?);
        let mut left = size;
        let mut wrote = 0u64;
        while left > 0 {
            let want = (buf.len() as u64).min(left) as usize;
            let n = input.read(&mut buf[..want])?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n])?;
            left -= n as u64;
            wrote += n as u64;
            ctl.add_done(n as u64);
            ctl.check()?;
        }
        w.flush()?;
        drop(w);
        if wrote == 0 {
            let _ = fs::remove_file(&path);
            break;
        }
        out.push(path);
        idx += 1;
        if wrote < size {
            break;
        }
    }
    Ok(out)
}

/// 보통 ZIP 최대가 이보다 작으면 AI용 색인 없이 그 방식으로 씀
pub const AI_ZIP_PLAIN_MAX: u64 = 16 * 1024;
/// 이보다 큰 자료는 색인 없이 쓸지 미리 만들어 보지 않음 (큰 작업이 두 번 압축되지 않게)
const AI_ZIP_PLAIN_PROBE: u64 = 2 << 20;

fn zip_size_upper_bound(items: &[Item]) -> u64 {
    let mut n = 22u64;
    for it in items {
        let mut name = it.name.len() as u64;
        if it.is_dir && !it.name.ends_with('/') {
            name += 1;
        }
        let data = if it.is_dir { 0 } else { it.size };
        // 로컬·중앙 헤더 + UT·NTFS 시각 칸(최대)
        n += 30 + 45 + name + data + 46 + 45 + name;
    }
    n
}

fn zip_max_opts(opts: &CompressOptions) -> CompressOptions {
    CompressOptions { level: Level::Max, ai_index: false, ..opts.clone() }
}

/// 보통 ZIP 최대가 16KiB 미만이면 그 결과(색인 없음). 아니면 None.
fn try_plain_zip_max(items: &[Item], part: &Path, opts: &CompressOptions, ctl: &Control, locked: &mut Vec<SkipNote>) -> Result<Option<(u64, u64, u64, u64)>> {
    if opts.ai_index_always || opts.password.is_some() || !opts.ai_memo.is_empty() {
        return Ok(None);
    }
    let files_size: u64 = items.iter().filter(|i| !i.is_dir).map(|i| i.size).sum();
    let upper = zip_size_upper_bound(items);
    if upper >= AI_ZIP_PLAIN_MAX && files_size > AI_ZIP_PLAIN_PROBE {
        return Ok(None);
    }
    let sure = upper < AI_ZIP_PLAIN_MAX;
    let max_opts = zip_max_opts(opts);
    if sure {
        let r = write_zip(items, part, &max_opts, None, ctl, locked)?;
        let sz = std::fs::metadata(part).map(|m| m.len()).unwrap_or(u64::MAX);
        if sz < AI_ZIP_PLAIN_MAX {
            return Ok(Some(r));
        }
        let _ = std::fs::remove_file(part);
        return Ok(None);
    }
    let mut probe_locked = Vec::new();
    let probe_ctl = Control::new();
    let r = write_zip(items, part, &max_opts, None, &probe_ctl, &mut probe_locked)?;
    let sz = std::fs::metadata(part).map(|m| m.len()).unwrap_or(u64::MAX);
    if sz < AI_ZIP_PLAIN_MAX {
        locked.extend(probe_locked);
        ctl.add_done(files_size);
        return Ok(Some(r));
    }
    let _ = std::fs::remove_file(part);
    Ok(None)
}

fn write_zip(items: &[Item], part: &Path, opts: &CompressOptions, password: Option<&Secret>, ctl: &Control, locked: &mut Vec<SkipNote>) -> Result<(u64, u64, u64, u64)> {
    let file = File::create(part)?;
    let mut zw = ZipWriter::new(crate::seekbuf::SeekWriteBuf::with_capacity(crate::seekbuf::ZIP_WRITE_BUF, file)?);
    let scratch = part.parent().unwrap_or(Path::new("."));
    let (files, dirs, fallbacks, patches, kept) = add_items_to_zip(&mut zw, items, "", opts, password, false, ctl, scratch, locked)?;
    let mut inner = zw.finish()?;
    inner.flush()?;
    drop(inner);
    crate::zipname::patch_zip_file(part, &patches).map_err(Error::Io)?;
    Ok((files, dirs, fallbacks, kept))
}

/// ZIP 쓰기 도구에 항목들을 넣는다 (새로 만들 때와 기존 ZIP 에 추가할 때 같이 씀). `prefix` 는 압축 파일 안의 폴더("a/b" 또는 "")
/// 빠른 압축(`opts.fast`)이 켜져 있고 충분히 크면 항목들을 여러 일꾼이 동시에 압축한다 (`zippar`). `scratch` 는 큰 항목 임시 파일 자리.
fn add_items_to_zip<W: Write + std::io::Seek>(zw: &mut ZipWriter<W>, items: &[Item], prefix: &str, opts: &CompressOptions, password: Option<&Secret>, pw_as_is: bool, ctl: &Control, scratch: &Path, locked: &mut Vec<SkipNote>) -> Result<(u64, u64, u64, Vec<(Vec<u8>, Vec<u8>)>, u64)> {
    let (mut files, mut dirs, mut fallbacks) = (0u64, 0u64, 0u64);
    let pre = if prefix.is_empty() { String::new() } else { format!("{}/", prefix.trim_matches('/')) };
    let mut patches: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    // 한글 등 ASCII 가 아닌 ZIP 암호는 윈도우 한국어판 압축 프로그램·탐색기가 쓰는 CP949 바이트로 씀
    // (7-Zip 은 ZIP 암호를 시스템 ANSI 코드 페이지로 바꿔서 대조함. 예전 판은 UTF-8 → 다른 프로그램에서 "암호 틀림").
    // CP949 로 못 쓰는 글자가 있으면 UTF-8 그대로 (화면에서 미리 알림). 풀 때는 UTF-8 → CP949 둘 다 해 봄
    // 기존 ZIP 에 더할 때는 이미 들어 있는 항목과 같은 바이트 (`pw_as_is`): 한 압축 파일 안에서 암호 바이트가 섞이면 한 암호로 다 못 푼다
    let zip_pw: Option<Secret> = if pw_as_is { password.cloned() } else { password.map(zip_password_bytes) };
    let mut used_ph: std::collections::HashSet<Vec<u8>> = std::collections::HashSet::new();

    // 1) 이름·옵션은 언제나 앞에서부터 차례로 정한다 (자리표시 이름이 일꾼 수와 상관없이 같도록)
    let mut plans: Vec<(String, FullFileOptions<'_, '_>)> = Vec::with_capacity(items.len());
    for it in items {
        ctl.check()?;
        let mut name = format!("{pre}{}", it.name);
        let mut o = FullFileOptions::default()
            .compression_method(opts.zip_method())
            .compression_level(opts.zip_level());
        if let Some(m) = it.mode {
            o = o.unix_permissions(m).external_attributes(zip_external_attrs(m, it.is_dir, cfg!(windows)));
        }
        if let Some(t) = it.modified {
            let s = system_time_to_stamp(t);
            if let Ok(dt) = zip::DateTime::from_date_and_time(s.year, s.month, s.day, s.hour, s.minute, s.second) {
                o = o.last_modified_time(dt);
            }
            // DOS 시각은 2초 단위·시간대 없음이라, 정확한 시각(세계 표준시)을 확장 칸에 넣는다.
            // 0x5455(유닉스 초)는 로컬+중앙, 0x000A(NTFS 100ns)는 중앙만(로컬 36바이트 절약). 풀기는 중앙 NTFS → UT → DOS 순.
            // 정보 지우기를 켜면 세계 표준시 칸 둘 다 넣지 않음 (현지 시각과 비교해 시간대를 알 수 있어서). 현지 시각만, 2초 단위
            if let Some(u) = t.duration_since(std::time::UNIX_EPOCH).ok().and_then(|d| u32::try_from(d.as_secs()).ok()).filter(|_| !opts.clean_info.time) {
                o = o.with_extended_timestamp(Some(u), None, None)?;
            }
            // NTFS 칸의 '연 시각'·'만든 시각'에도 수정 시각을 쓴다. 진짜 값을 넣으면 받는 사람이
            // "이 파일을 언제 마지막으로 열었는지/언제 만들었는지"를 볼 수 있음 (ZIP 목록은 암호를 걸어도 보임).
            // 풀 때는 수정 시각만 되살리므로 되살리기 결과는 그대로.
            if let Some(m) = filetime_of(t).filter(|_| !opts.clean_info.time) {
                o = zip_ntfs_central_only(o, m)?;
            }
        }
        if it.is_dir && !name.ends_with('/') {
            name.push('/');
        }
        let encoded = crate::zipname::encode_zip_name(&name, opts.legacy_names && opts.format == Format::Zip);
        if encoded.fallback {
            fallbacks += 1;
        }
        // zip 9.1 은 공개 API 로 비 UTF-8 이름을 받지 못해, 같은 길이 ASCII 자리표시를 쓴 뒤 파일을 닫고 헤더를 고친다.
        let write_name = if let Ok(s) = std::str::from_utf8(&encoded.bytes) {
            used_ph.insert(encoded.bytes.clone());
            s.to_string()
        } else {
            let ph = crate::zipname::placeholder_for(&encoded.bytes, &mut used_ph);
            let s = String::from_utf8_lossy(&ph).into_owned();
            patches.push((ph, encoded.bytes));
            s
        };
        if !it.is_dir {
            o = o.large_file(it.size >= 0xFFFF_0000);
            if let Some(p) = zip_pw.as_ref() {
                if opts.zip_crypto {
                    // 탐색기 호환 옛 방식 암호 (약함 — 화면에서 경고하고 고른 경우만)
                    use zip::unstable::write::FileOptionsExt;
                    o = o.with_deprecated_encryption(p.as_bytes())?;
                } else {
                    o = o.with_aes_encryption_bytes(AesMode::Aes256, p.as_bytes());
                }
            }
        }
        plans.push((write_name, o));
    }

    // 「이미 압축된 파일은 그대로 담기」: 압축 방식이 저장이 아닐 때만 시험
    let trial = opts.keep_compressed && opts.zip_method() != CompressionMethod::Stored;
    let kept = std::sync::atomic::AtomicU64::new(0);
    // 2) 쓰기: 한 항목을 지금 스레드에서 바로 (폴더, 4GB 가까운 큰 파일, 한 스레드 모드)
    let mut buf = vec![0u8; 64 * 1024];
    let pd_total: u64 = items.iter().filter(|i| !i.is_dir).map(|i| i.size).sum();
    let pd_threads = pdeflate_threads(opts, password.is_some(), pd_total);
    let par_threads = zip_threads(items, opts);
    let file_workers = par_threads.max(1);
    let busy_files = items.iter().filter(|it| !it.is_dir && crate::libdeflatezip::level_for(opts, password.is_some(), it.size).is_some()).count();
    let mut write_direct = |i: usize, zw: &mut ZipWriter<W>| -> Result<()> {
        let it = &items[i];
        let (write_name, o) = &plans[i];
        if it.is_dir {
            zw.add_directory(write_name, o.clone())?;
            return Ok(());
        }
        let (mut f, md, size) = match open_for_compress(&it.abs, &it.name)? {
            Opened::Skip(n) => {
                ctl.add_done(it.size);
                locked.push(n);
                return Ok(());
            }
            Opened::File(f, md) => {
                let size = if md.is_file() { md.len() } else { it.size };
                (f, md, size)
            }
        };
        let mut o = o.clone().large_file(size >= 0xFFFF_0000);
        let mut stored = opts.zip_method() == CompressionMethod::Stored;
        if trial && crate::storeguess::should_store_reader(&mut f, write_name, size) {
            o = o.compression_method(CompressionMethod::Stored).compression_level(None);
            kept.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            stored = true;
        }
        // ZIP: libdeflate (암호 없음, 크기 한도 안). 64KiB 이하는 기존. 최대는 기존 flate2/pdeflate (수준 10 이 크기와 시간을 함께 이긴 구간이 없었음).
        // 보통은 7 (64KiB 초과~1MiB, 1.5MiB 초과~4MiB 미만). 1~1.5MiB 와 일꾼이 가득한 1MiB 초과는 flate2-6.
        if !stored {
            if let Some(level) = crate::libdeflatezip::level_for_job(opts, password.is_some(), size, file_workers, busy_files) {
                let chunk = crate::libdeflatezip::should_chunk(size, file_workers, busy_files, opts.level);
                let thr = if chunk { libdeflate_chunk_threads(opts, size) } else { 1 };
                let mut r = BufReader::with_capacity(1 << 20, f);
                let packed = crate::libdeflatezip::compress_reader(&mut r, size, level, thr, chunk, &it.name, ctl)?;
                if changed_while_reading(r.get_ref(), &md, Some(packed.read)) {
                    locked.push(changed_note(&it.name));
                    return Ok(());
                }
                return crate::libdeflatezip::write_entry(zw, write_name, o, &packed, Some(scratch), i);
            }
        }
        // 큰 파일 하나는 1MB 조각으로 나눠 여러 스레드가 Deflate (결과는 스레드 수와 상관없이 같음)
        if pd_threads >= 1 && !stored && pdeflate_fits(size) {
            let level = opts.zip_level().unwrap_or(6).clamp(0, 9) as u32;
            let mut r = BufReader::with_capacity(1 << 20, f);
            let limit = size.saturating_add(1 << 20);
            if size <= 64 << 20 {
                let f = crate::pdeflate::mini_zip(std::io::Cursor::new(Vec::with_capacity(size as usize / 2)), write_name, o, &mut r, level, pd_threads, limit, &it.name, ctl)?;
                if changed_while_reading(r.get_ref(), &md, None) {
                    locked.push(changed_note(&it.name));
                    return Ok(());
                }
                return crate::zippar::copy_raw(f, zw);
            }
            let tmp = scratch.join(format!("pd-{i}.zip"));
            let mut changed = false;
            let res = (|| -> Result<()> {
                let fh = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&tmp)?;
                let f = crate::pdeflate::mini_zip(fh, write_name, o, &mut r, level, pd_threads, limit, &it.name, ctl)?;
                if changed_while_reading(r.get_ref(), &md, None) {
                    changed = true;
                    return Ok(());
                }
                crate::zippar::copy_raw(BufReader::new(f), zw)
            })();
            let _ = std::fs::remove_file(&tmp);
            res?;
            if changed {
                locked.push(changed_note(&it.name));
            }
            return Ok(());
        }
        zw.start_file(write_name, o)?;
        let mut r = BufReader::new(f);
        let n = copy_limited(&mut r, zw, &mut buf, size, &it.name, ctl)?;
        if changed_while_reading(r.get_ref(), &md, Some(n)) {
            zw.abort_file()?;
            locked.push(changed_note(&it.name));
        }
        Ok(())
    };
    for it in items {
        if it.is_dir {
            dirs += 1;
        } else {
            files += 1;
        }
    }
    let threads = par_threads;
    if threads == 0 {
        for i in 0..items.len() {
            ctl.check()?;
            write_direct(i, zw)?;
        }
    } else {
        let mut jobs = Vec::new();
        let mut steps = Vec::with_capacity(items.len());
        for (i, it) in items.iter().enumerate() {
            let oneshot = crate::libdeflatezip::level_for_job(opts, password.is_some(), it.size, file_workers, busy_files).is_some();
            let stored = !it.is_dir && trial && pdeflate_fits(it.size) && crate::storeguess::should_store(&it.abs, &plans[i].0, it.size);
            let pdeflate_inline = pd_threads >= 1 && opts.zip_method() == CompressionMethod::Deflated && pdeflate_fits(it.size);
            if zip_write_inline(it.is_dir, it.size, stored, pdeflate_inline, oneshot) {
                steps.push(crate::zippar::Step::Inline(i));
            } else {
                steps.push(crate::zippar::Step::Job(jobs.len()));
                jobs.push(crate::zippar::Job {
                    src: it.abs.clone(),
                    size: it.size,
                    label: it.name.clone(),
                    write_name: plans[i].0.clone(),
                    opts: plans[i].1.clone(),
                    trial,
                    deflate_enc: crate::libdeflatezip::level_for_job(opts, password.is_some(), it.size, file_workers, busy_files),
                    deflate_threads: if crate::libdeflatezip::should_chunk(it.size, file_workers, busy_files, opts.level) { libdeflate_chunk_threads(opts, it.size) } else { 1 },
                    deflate_chunk: crate::libdeflatezip::should_chunk(it.size, file_workers, busy_files, opts.level),
                });
            }
        }
        let more = crate::zippar::run(zw, &jobs, &steps, threads, scratch, ctl, &kept, |i, zw| write_direct(i, zw))?;
        locked.extend(more);
    }
    let skipped = locked.len() as u64;
    files = files.saturating_sub(skipped);
    Ok((files, dirs, fallbacks, patches, kept.into_inner()))
}

/// ZIP 일꾼 수: 0 = 지금 스레드에서 차례로. 빠른 압축이 꺼져 있거나, 작거나(8MB 미만), 파일이 하나뿐이면 0.
/// `opts.threads` 를 정해 주면(시험·명령줄) 크기와 상관없이 그 수로.
/// 큰 파일 하나를 나눠 압축할 스레드 수 (0 = 나누지 않음). 빠른 압축이 켜져 있고 암호가 없을 때만.
/// 스레드가 1 이어도 조각으로 나눠 압축한다 → 결과 바이트가 스레드 수(코어 수)와 상관없이 같다.
fn pdeflate_threads(opts: &CompressOptions, has_password: bool, total_bytes: u64) -> usize {
    if !opts.fast || has_password || opts.zip_method() != CompressionMethod::Deflated {
        return 0;
    }
    if opts.threads > 0 {
        return opts.threads;
    }
    crate::zippar::default_threads_for(total_bytes)
}

/// libdeflate 조각 일꾼 수. 최소 1. `opts.threads` 가 있으면 그 수(시험·결정성). 바이트는 이 값과 무관.
fn libdeflate_chunk_threads(opts: &CompressOptions, total_bytes: u64) -> usize {
    if !opts.fast {
        return 1;
    }
    if opts.threads > 0 {
        return opts.threads.max(1);
    }
    crate::zippar::default_threads_for(total_bytes).max(1)
}

fn pdeflate_fits(size: u64) -> bool {
    (crate::pdeflate::MIN_SIZE..crate::pdeflate::MAX_SIZE).contains(&size)
}

/// 쓰는 쪽이 바로 처리할 항목: 폴더, ZIP64 큰 파일,
/// 「이미 압축된 파일은 그대로 담기」로 저장할 큰 파일(4MiB 이상),
/// 또는 pdeflate 로 나눌 큰 파일(libdeflate 한 번에 쓰는 경우는 제외).
/// 저장할 큰 파일을 일꾼의 작은 ZIP(임시 파일)로 보내면 같은 내용을 두 번 쓰게 되어 느려진다.
/// 작은·중간 저장 파일은 일꾼이 나눠 담는 편이 빠르다.
fn zip_write_inline(is_dir: bool, size: u64, stored: bool, pdeflate_inline: bool, oneshot: bool) -> bool {
    is_dir || size >= 0xFFFF_0000 || (stored && pdeflate_fits(size)) || (pdeflate_inline && !oneshot)
}

fn zip_threads(items: &[Item], opts: &CompressOptions) -> usize {
    if !opts.fast {
        return 0;
    }
    if opts.threads > 0 {
        return opts.threads;
    }
    let files = items.iter().filter(|i| !i.is_dir && i.size < 0xFFFF_0000).count();
    let total: u64 = items.iter().filter(|i| !i.is_dir).map(|i| i.size).sum();
    let n = crate::zippar::default_threads_for(total);
    if files < 2 || total < crate::zippar::PAR_MIN_BYTES || n < 2 {
        return 0;
    }
    n
}

/// 열 수 없는 파일을 목록에서 빼고 이유를 돌려준다. 잠김(공유·잠금 위반)·권한 없음·사라짐만 빼고, 그 밖의 오류는 그대로 실패.
fn drop_unopenable(items: &mut Vec<Item>, ctl: &Control) -> Result<Vec<SkipNote>> {
    // 파일마다 한 번 열어 보는 일(윈도우는 열 때마다 백신이 살핌)을 여러 일꾼이 나눠 함. 결과·순서는 한 줄로 할 때와 같음
    let files = items.iter().filter(|i| !i.is_dir).count();
    let threads = if files >= OPEN_CHECK_PAR_MIN { crate::zippar::default_threads().clamp(1, 8) } else { 1 };
    let verdicts = open_check_all(items, threads, ctl)?;
    let mut out = Vec::new();
    let mut keep = Vec::with_capacity(items.len());
    for (mut it, v) in items.drain(..).zip(verdicts) {
        match v {
            Ok(md) => {
                if let Some(md) = md.filter(|m| m.is_file()) {
                    it.size = md.len();
                    it.modified = md.modified().ok();
                    it.mode = unix_mode(&md, false);
                }
                keep.push(it)
            }
            Err(e) => match unopenable_reason(&e) {
                Some(r) => out.push(SkipNote::new(it.name, r)),
                None => return Err(named_open_error(&it.name, &e)),
            },
        }
    }
    *items = keep;
    Ok(out)
}

/// 파일이 이만큼 이상이면 열어 보기를 나눠서 (적으면 스레드를 띄우는 값이 더 큼)
const OPEN_CHECK_PAR_MIN: usize = 256;

/// 항목마다 열리는지 (폴더는 늘 Ok(None)). 열리면 그 손잡이로 읽은 정보. 결과는 `items` 와 같은 순서
fn open_check_all(items: &[Item], threads: usize, ctl: &Control) -> Result<Vec<std::io::Result<Option<fs::Metadata>>>> {
    let check = |it: &Item| -> std::io::Result<Option<fs::Metadata>> { if it.is_dir { Ok(None) } else { open_shared(&it.abs).map(|f| f.metadata().ok()) } };
    if threads <= 1 || items.len() < 2 {
        let mut v = Vec::with_capacity(items.len());
        for it in items {
            if !it.is_dir {
                ctl.check()?;
            }
            v.push(check(it));
        }
        return Ok(v);
    }
    // 차례대로 나눈 조각을 일꾼이 하나씩 가져감 (조각 512개 단위로 취소 확인)
    const SLICE: usize = 512;
    let slices: Vec<&[Item]> = items.chunks(SLICE).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<Vec<std::io::Result<Option<fs::Metadata>>>>>> = slices.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let prio = crate::platform::current_thread_priority();
    let work = || {
        crate::platform::set_current_thread_priority(prio.min(crate::platform::WORKER_THREAD_PRIORITY));
        loop {
            let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if k >= slices.len() || ctl.is_cancelled() {
                return;
            }
            let v: Vec<_> = slices[k].iter().map(check).collect();
            *results[k].lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
        }
    };
    // 6: 일꾼을 다 못 만들면 만든 만큼으로, 하나도 못 만들면 이 스레드에서
    std::thread::scope(|s| {
        if crate::workers::spawn_scoped(s, threads.min(slices.len()), &work) == 0 {
            work();
        }
    });
    ctl.check()?;
    let mut v = Vec::with_capacity(items.len());
    for r in results {
        match r.into_inner().unwrap_or_else(|e| e.into_inner()) {
            Some(part) => v.extend(part),
            None => {
                ctl.check()?;
                return Err(Error::Format("open check incomplete".into()));
            }
        }
    }
    Ok(v)
}

/// 빼도 되는 열기 오류면 사람이 읽을 이유 (아니면 None)
pub(crate) fn unopenable_reason(e: &std::io::Error) -> Option<&'static str> {
    // 윈도우: 32 = 공유 위반, 33 = 잠금 위반
    if matches!(e.raw_os_error(), Some(32) | Some(33)) {
        return Some(t!("다른 프로그램이 쓰고 있어서(잠김) 건너뛰었어요"));
    }
    // 윈도우 225·226: 보안 프로그램(백신)이 막은 파일. 압축 전체를 멈추지 않고, 어느 파일인지 적어 건너뛴다 (건너뜀 목록·종료 코드로 알림)
    if crate::error::is_av_block(e) {
        return Some(t!("보안 프로그램(백신)이 막아서 건너뛰었어요. 파일을 확인해 주세요"));
    }
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => Some(t!("읽을 권한이 없어서 건너뛰었어요")),
        std::io::ErrorKind::NotFound => Some(t!("압축하는 사이에 사라져서 건너뛰었어요")),
        _ => None,
    }
}

/// 압축할 원본 파일 열기: 다른 프로그램이 쓰는 중이어도 읽을 수 있게 (윈도우: 읽기·쓰기·지우기 공유 허용)
pub(crate) fn open_shared(p: &Path) -> std::io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        const FILE_SHARE_DELETE: u32 = 4;
        fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).open(p)
    }
    #[cfg(not(windows))]
    {
        File::open(p)
    }
}

/// 압축 때 연 결과: 손잡이+정보, 또는 잠김·권한·사라짐으로 건너뜀
pub(crate) enum Opened {
    File(File, fs::Metadata),
    Skip(SkipNote),
}

/// 잠김·권한 없음·사라짐을 건너뛰고, 열린 손잡이는 그대로 읽어 쓰기 쪽에 넘긴다
pub(crate) fn open_for_compress(path: &Path, name: &str) -> Result<Opened> {
    match open_shared(path) {
        Ok(f) => {
            let md = f.metadata()?;
            #[cfg(test)]
            run_open_hooks(path);
            Ok(Opened::File(f, md))
        }
        Err(e) => match unopenable_reason(&e) {
            Some(r) => Ok(Opened::Skip(SkipNote::new(name, r))),
            None => Err(named_open_error(name, &e)),
        },
    }
}

/// 읽는 사이에 바뀐 파일인가: 열 때와 읽은 뒤의 크기·고친 때가 다르거나, 읽은 바이트 수가 열 때 크기와 다르면 바뀐 것
/// (줄어든 파일이 잘린 채 담기거나, 같은 크기로 덮어쓰여 앞뒤가 섞인 채 담기는 일을 막는다). 확인이 안 되면 바뀐 것으로 본다.
pub(crate) fn changed_while_reading(f: &File, before: &fs::Metadata, read: Option<u64>) -> bool {
    if !before.is_file() {
        return false;
    }
    if read.is_some_and(|n| n != before.len()) {
        return true;
    }
    match f.metadata() {
        Ok(after) => after.len() != before.len() || after.modified().ok() != before.modified().ok(),
        Err(_) => true,
    }
}

/// 읽는 사이 바뀌어 담지 않은 파일의 건너뜀 쪽지
pub(crate) fn changed_note(name: &str) -> SkipNote {
    SkipNote::new(name, t!("압축하는 동안 파일이 바뀌어 담지 않았어요. 바뀌지 않을 때 다시 압축해 주세요"))
}

/// 열 수 없어서 멈출 때: 어느 파일인지 알려 줌 (예전엔 이름 없는 「파일을 읽거나 쓰지 못했어요」만 나왔음)
pub(crate) fn named_open_error(name: &str, e: &std::io::Error) -> Error {
    Error::Io(named_open_io(name, e))
}

fn named_open_io(name: &str, e: &std::io::Error) -> std::io::Error {
    crate::error::plain_io(t!("「{a0}」 파일에서 멈췄어요: {a1}", a0 = name, a1 = crate::error::io_plain(e)))
}

/// 7Z·TAR 이 읽다가 알아챈 「압축하는 동안 바뀐 파일」: 어느 파일인지 담아 멈추면, 바깥에서 그 파일만 빼고 다시 만든다
#[derive(Debug)]
pub(crate) struct ChangedFile(pub(crate) PathBuf);

impl std::fmt::Display for ChangedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&changed_note("").reason)
    }
}

impl std::error::Error for ChangedFile {}

pub(crate) fn changed_io(path: &Path) -> std::io::Error {
    std::io::Error::other(ChangedFile(path.to_path_buf()))
}

fn changed_path_of(e: &Error) -> Option<&Path> {
    match e {
        Error::Io(io) => io.get_ref().and_then(|r| r.downcast_ref::<ChangedFile>()).map(|c| c.0.as_path()),
        _ => None,
    }
}

/// 한 번에 빼고 다시 만드는 파일 수 한도 (그 뒤에도 계속 바뀌면 그대로 멈춤)
const MAX_CHANGED_RETRIES: usize = 16;

/// 7Z·TAR 쓰기: 읽는 사이 바뀐 파일을 만나면 ZIP 처럼 그 파일만 빼고 처음부터 다시 만든다 (뺀 파일은 건너뜀 목록에 이름과 함께 남음).
/// 바뀌지 않았으면 한 번만 돌고 달라지는 것이 없다.
fn retry_changed<T>(items: &[Item], ctl: &Control, locked: &mut Vec<SkipNote>, mut run: impl FnMut(&[Item]) -> Result<T>) -> Result<T> {
    use std::sync::atomic::Ordering;
    let mut rest: Option<Vec<Item>> = None;
    let mut tries = 0usize;
    loop {
        let cur: &[Item] = rest.as_deref().unwrap_or(items);
        let done0 = ctl.done.load(Ordering::Relaxed);
        let e = match run(cur) {
            Ok(v) => return Ok(v),
            Err(e) => e,
        };
        let Some(it) = changed_path_of(&e).and_then(|p| cur.iter().find(|i| !i.is_dir && i.abs == p)) else {
            return Err(e);
        };
        tries += 1;
        if tries > MAX_CHANGED_RETRIES {
            return Err(e);
        }
        let (name, abs, size) = (it.name.clone(), it.abs.clone(), it.size);
        locked.push(changed_note(&name));
        // 진행 막대는 이번 시도 전으로 되돌리고, 뺀 파일 크기만큼 분모에서 뺌
        ctl.done.store(done0, Ordering::Relaxed);
        let _ = ctl.total.try_update(Ordering::Relaxed, Ordering::Relaxed, |t| Some(t.saturating_sub(size).max(1)));
        let next: Vec<Item> = cur.iter().filter(|i| i.abs != abs).cloned().collect();
        rest = Some(next);
    }
}

/// 시험 전용: 연 직후 그 파일을 바꾸는 갈고리 (경로가 같을 때만)
#[cfg(test)]
pub(crate) static OPEN_HOOKS: std::sync::Mutex<Vec<(PathBuf, std::sync::Arc<dyn Fn() + Send + Sync>)>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn run_open_hooks(path: &Path) {
    let hooks: Vec<_> = OPEN_HOOKS.lock().unwrap().iter().filter(|(p, _)| p == path).map(|(_, h)| h.clone()).collect();
    for h in hooks {
        h();
    }
}

/// 열린 크기보다 1MiB 넘게 커지면 멈추고, 줄어들면 읽은 만큼만 쓴다 (바뀐 파일인지는 부른 쪽이 `changed_while_reading` 으로 본다)
pub(crate) fn copy_limited<R: Read, W: Write>(r: &mut R, w: &mut W, buf: &mut [u8], size_at_open: u64, name: &str, ctl: &Control) -> Result<u64> {
    let mut read_total = 0u64;
    loop {
        let n = r.read(buf)?;
        if n == 0 {
            break;
        }
        read_total += n as u64;
        if read_total > size_at_open.saturating_add(1 << 20) {
            return Err(Error::Format(t!("'{a0}' 읽는 중 파일이 계속 커져요", a0 = name)));
        }
        w.write_all(&buf[..n])?;
        ctl.add_done(n as u64);
        ctl.check()?;
    }
    Ok(read_total)
}


/// TAR / TAR.GZ / TAR.XZ / TAR.ZST 만들기 (스트리밍: 파일을 읽으며 바로 압축)
fn write_tar(items: &[Item], part: &Path, f: Format, opts: &CompressOptions, ctl: &Control) -> Result<(u64, u64)> {
    let file = BufWriter::new(File::create(part)?);
    let lvl = |fast: u32, normal: u32, max: u32| match opts.level {
        Level::Fast => fast,
        Level::Normal => normal,
        Level::Max => max,
    };
    // 압축기 종류마다 감싸는 방식이 달라 enum 으로 통일
    enum Out {
        Plain(BufWriter<File>),
        Gz(flate2::write::GzEncoder<BufWriter<File>>),
        Xz(Box<lzma_rust2::XzWriter<BufWriter<File>>>),
        Zst(zstd::Encoder<'static, BufWriter<File>>),
    }
    impl Write for Out {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            match self {
                Out::Plain(w) => w.write(b),
                Out::Gz(w) => w.write(b),
                Out::Xz(w) => w.write(b),
                Out::Zst(w) => w.write(b),
            }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            match self {
                Out::Plain(w) => w.flush(),
                Out::Gz(w) => w.flush(),
                Out::Xz(w) => w.flush(),
                Out::Zst(w) => w.flush(),
            }
        }
    }
    let out = match f {
        Format::TarGz => Out::Gz(flate2::write::GzEncoder::new(file, flate2::Compression::new(lvl(1, 6, 9)))),
        Format::TarXz => Out::Xz(Box::new(lzma_rust2::XzWriter::new(file, lzma_rust2::XzOptions::with_preset(lvl(1, 5, 7))).map_err(Error::Io)?)),
        Format::TarZst => Out::Zst(zstd::Encoder::new(file, lvl(1, 6, 19) as i32).map_err(Error::Io)?),
        _ => Out::Plain(file),
    };
    let mut tb = tar::Builder::new(out);
    tb.mode(tar::HeaderMode::Deterministic);
    let (mut files, mut dirs) = (0u64, 0u64);
    let (pf, pf_ids) = prefetch_for(items.iter().collect(), opts, ctl);
    for (ii, it) in items.iter().enumerate() {
        ctl.check()?;
        let mut h = tar::Header::new_gnu();
        let mtime = it.modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        h.set_mtime(mtime);
        h.set_mode(it.mode.unwrap_or(if it.is_dir { 0o755 } else { 0o644 }));
        h.set_uid(0);
        h.set_gid(0);
        if it.is_dir {
            h.set_entry_type(tar::EntryType::Directory);
            h.set_size(0);
            crate::tarwrite::append(&mut tb, &it.name, true, &mut h, std::io::empty())?;
            dirs += 1;
            continue;
        }
        h.set_entry_type(tar::EntryType::Regular);
        h.set_size(it.size);
        // 읽는 도중 파일이 커지거나 줄어도 헤더 크기와 어긋나지 않게 크기만큼만 읽는다.
        // 모자라거나(줄어듦) 크기만큼 읽은 뒤에도 더 있으면(늘어남) 어느 파일인지 담은 오류로 멈추고, 바깥에서 그 파일만 빼고 다시 만든다 (retry_changed)
        struct Counting<'a> {
            inner: Box<dyn Read + 'a>,
            left: u64,
            fresh: bool,
            path: &'a Path,
            ctl: &'a Control,
        }
        impl Counting<'_> {
            fn probe(&mut self) -> std::io::Result<()> {
                let mut one = [0u8; 1];
                match self.inner.read(&mut one)? {
                    0 => Ok(()),
                    _ => Err(changed_io(self.path)),
                }
            }
        }
        impl Read for Counting<'_> {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                if self.ctl.is_cancelled() {
                    return Err(crate::error::io_cancelled());
                }
                if self.left == 0 || b.is_empty() {
                    if self.left == 0 && self.fresh {
                        self.fresh = false;
                        self.probe()?;
                    }
                    return Ok(0);
                }
                self.fresh = false;
                let want = (b.len() as u64).min(self.left) as usize;
                let n = self.inner.read(&mut b[..want])?;
                if n == 0 {
                    return Err(changed_io(self.path));
                }
                self.left -= n as u64;
                self.ctl.add_done(n as u64);
                if self.left == 0 {
                    self.probe()?;
                }
                Ok(n)
            }
        }
        let src: Box<dyn Read> = match pf_ids[ii].map(|k| pf.take(k)) {
            Some(crate::prefetch::Got::Data(d)) => Box::new(std::io::Cursor::new(d)),
            Some(crate::prefetch::Got::Err(e)) => return Err(named_open_error(&it.name, &e)),
            _ => {
                let f = open_shared(&it.abs).map_err(|e| named_open_error(&it.name, &e))?;
                #[cfg(test)]
                run_open_hooks(&it.abs);
                Box::new(BufReader::new(f))
            }
        };
        let rd = Counting { inner: src, left: it.size, fresh: true, path: &it.abs, ctl };
        crate::tarwrite::append(&mut tb, &it.name, false, &mut h, rd).map_err(|e| if ctl.is_cancelled() { Error::Cancelled } else { Error::Io(e) })?;
        files += 1;
    }
    let out = tb.into_inner()?;
    match out {
        Out::Plain(mut w) => w.flush()?,
        Out::Gz(w) => {
            let mut inner = w.finish()?;
            inner.flush()?;
        }
        Out::Xz(w) => {
            let mut inner = w.finish()?;
            inner.flush()?;
        }
        Out::Zst(w) => {
            let mut inner = w.finish()?;
            inner.flush()?;
        }
    }
    Ok((files, dirs))
}

/// 파일을 열 때까지 미루는 읽기기(솔리드 압축에서 파일 수천 개를 한꺼번에 열지 않기 위해) + 진행률/취소
struct LazyFile<'a> {
    path: PathBuf,
    file: Option<BufReader<File>>,
    ctl: &'a Control,
    done: bool,
    /// 미리 읽기에서 받을 번호
    pre: Option<(&'a crate::prefetch::Prefetch, usize)>,
    mem: Option<std::io::Cursor<Vec<u8>>>,
    /// 목록을 만들 때의 크기와 지금까지 읽은 바이트: 끝까지 읽었는데 다르면 읽는 사이 바뀐 파일 (잘린 채 담지 않고 오류로 멈춤)
    want: u64,
    got: u64,
}

impl Read for LazyFile<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.ctl.is_cancelled() {
            return Err(crate::error::io_cancelled());
        }
        if self.done {
            return Ok(0);
        }
        if self.file.is_none() && self.mem.is_none() {
            match self.pre.take().map(|(p, k)| p.take(k)) {
                Some(crate::prefetch::Got::Data(d)) => self.mem = Some(std::io::Cursor::new(d)),
                Some(crate::prefetch::Got::Err(e)) => return Err(named_open_io(&self.path.to_string_lossy(), &e)),
                _ => {
                    let f = open_shared(&self.path).map_err(|e| named_open_io(&self.path.to_string_lossy(), &e))?;
                    #[cfg(test)]
                    run_open_hooks(&self.path);
                    self.file = Some(BufReader::new(f));
                }
            }
        }
        let n = match (self.mem.as_mut(), self.file.as_mut()) {
            (Some(m), _) => m.read(buf)?,
            (None, Some(f)) => f.read(buf)?,
            (None, None) => return Ok(0),
        };
        if n == 0 {
            self.done = true;
            self.file = None; // 다 읽으면 바로 닫음
            self.mem = None;
            if self.got != self.want {
                return Err(changed_io(&self.path));
            }
        } else {
            self.got += n as u64;
            self.ctl.add_done(n as u64);
        }
        Ok(n)
    }
}

/// 읽을 순서(`order`)대로 작은 파일 미리 읽기를 시작. 두 번째 값 = `order` 의 각 항목이 받을 번호 (미리 읽지 않으면 None)
/// 「코어 1개」로 정했으면 미리 읽지 않음 (예전처럼 한 줄)
fn prefetch_for(order: Vec<&Item>, opts: &CompressOptions, ctl: &Control) -> (crate::prefetch::Prefetch, Vec<Option<usize>>) {
    let small = |it: &Item| !it.is_dir && it.size <= crate::prefetch::MAX_FILE;
    let on = order.iter().filter(|it| small(it)).count() >= crate::prefetch::MIN_FILES;
    let mut paths = Vec::new();
    let ids = order
        .iter()
        .map(|it| {
            (on && small(it)).then(|| {
                paths.push(it.abs.clone());
                paths.len() - 1
            })
        })
        .collect();
    let threads = match opts.threads {
        _ if !on => 0,
        1 => 0,
        0 => crate::zippar::default_threads().clamp(1, 4),
        n => n.min(4),
    };
    (crate::prefetch::Prefetch::start(paths, threads, ctl), ids)
}

fn map7(e: sevenz_rust2::Error, ctl: &Control) -> Error {
    if ctl.is_cancelled() {
        Error::Cancelled
    } else {
        e.into()
    }
}


/// 7-Zip 처럼 데이터 크기에 맞춰 LZMA2 사전을 고른다 (최소 4KiB, cap 이하, 2의 거듭제곱).
fn lzma2_dict_size(data_size: u64, cap: u32) -> u32 {
    const MIN: u32 = 4 * 1024;
    let cap = cap.max(MIN);
    if data_size <= 1 {
        return MIN;
    }
    // 사전은 입력보다 클 필요 없음. 예전에 2배로 올린 뒤 2의 거듭제곱으로 반올림해서
    // 2.4MiB 입력이 8MiB 사전이 되었고 맞추개·해시 표만 커졌다.
    // 7-Zip 처럼 입력 이상인 가장 가까운 단계(2^k 또는 3·2^{k-1})로 올리고 상한에서 자른다.
    // 입력이 상한보다 크면 예전과 같이 상한(큰 자료의 결과 바이트는 그대로).
    let need = data_size.min(u64::from(cap)).max(u64::from(MIN));
    lzma2_dict_step(need).min(u64::from(cap)) as u32
}

/// 7-Zip 사전 단계: 4KiB, 6KiB, 8KiB, 12KiB, … 2MiB, 3MiB, 4MiB, 6MiB, 8MiB, 12MiB, 16MiB, 24MiB, …
fn lzma2_dict_step(need: u64) -> u64 {
    let mut step = 4 * 1024u64;
    loop {
        if step >= need {
            return step;
        }
        let mid = step + step / 2;
        if mid >= need {
            return mid;
        }
        step = step.saturating_mul(2);
        if step == 0 {
            return need;
        }
    }
}

/// LZMA2 독립 조각 크기: 사전의 4배 (7-Zip 의 LZMA2 블록 기본과 같은 비율), 1MiB~256MiB
pub fn lzma2_chunk_size(dict: u32) -> u64 {
    (u64::from(dict) * 4).clamp(1 << 20, 256 << 20)
}

/// 데이터 크기에 맞춘 조각 크기 — 조각이 8개쯤 되게 (2의 거듭제곱), 사전 2배~4배 사이.
/// 사전 4배 조각은 150MB 자료에서 조각이 3개뿐이라 코어 3개만 일했음. 사전 2배까지 줄이면 크기는 +0.2% 쯤, 시간은 절반 가까이.
/// 조각 크기는 데이터 크기와 사전으로만 정함 → 일꾼 수·CPU 수와 상관없이 결과 바이트가 같음.
/// 조각이 너무 많아지지 않게 — 조각 수를 약 256개 이하로 (조각 크기 상한 16MiB 안에서).
/// 7Z 빠르게(사전 64KiB)는 예전엔 조각이 늘 1MiB 라 1GiB 에서 조각 1024개, 조각마다 드는 비용이 커서 느렸음
/// (상자: 1GiB 11.1초 → 8.3초, 크기 조금 작아짐). 256MiB 이하 자료는 예전과 같은 조각(바이트 같음).
/// 보통·최대는 원래 조각이 자료/8 이상이라 바뀌지 않음. 조각 크기는 자료 크기와 사전으로만 정함(일꾼 수와 무관)
pub const CHUNK_COUNT_SOFT_MAX: u64 = 256;
pub const CHUNK_HI_MIN: u64 = 16 << 20;

pub fn lzma2_chunk_for(dict: u32, data_size: u64) -> u64 {
    let hi = lzma2_chunk_size(dict);
    let lo = (u64::from(dict) * 2).clamp(1 << 20, hi);
    let base = data_size.div_ceil(8).max(1).next_power_of_two().clamp(lo, hi);
    let few = data_size.div_ceil(CHUNK_COUNT_SOFT_MAX).max(1).next_power_of_two().min(CHUNK_HI_MIN);
    base.max(few)
}

fn ram_total() -> u64 {
    crate::diag::sys::ram_now().0.unwrap_or(4 << 30)
}

fn ram_encode_budget() -> u64 {
    crate::workers::apply_mem_cap((ram_total() / 8).max(256 << 20))
}

/// 강도별 사전 상한. 최대는 메모리가 충분하면 64MiB, 부족하면 32MiB.
/// 나눠 묶기(Split)는 64MiB 사전으로도 일꾼 4개 이상이 메모리 예산(RAM/8)에 들어갈 때만 64MiB.
/// (16GB PC 는 64MiB 면 일꾼이 1개뿐이라 32MiB 로 — 일꾼 3개.) 큰 덩어리(Big)는 어차피 조각이 2개쯤이라.
fn lzma2_dict_cap(level: Level, plan: SolidPlan) -> u32 {
    lzma2_dict_cap_with(level, plan, ram_encode_budget())
}

/// 다른 PC 램 기준 사전 상한 (설정 가져오기의 메모리 맞추기용, 나눠 묶기 기준)
pub fn lzma2_dict_cap_for(level: Level, ram: u64) -> u32 {
    lzma2_dict_cap_with(level, SolidPlan::Split, (ram / 8).max(256 << 20))
}

fn lzma2_dict_cap_with(level: Level, plan: SolidPlan, budget: u64) -> u32 {
    const BIG: u32 = 64 * 1024 * 1024;
    match level {
        Level::Fast => 64 * 1024,
        Level::Normal => 16 * 1024 * 1024,
        Level::Max => {
            let ok = match plan {
                SolidPlan::Big => budget >= 768 << 20,
                // 일꾼 하나 ≈ 조각(=사전)×2 + 사전×11, 일꾼 수 계산이 하나를 빼므로 5개분
                SolidPlan::Split => budget >= 5 * 13 * u64::from(BIG),
            };
            if ok { BIG } else { 32 * 1024 * 1024 }
        }
    }
}

/// 7Z 최대 큰 사전 (128MiB)
pub const LZMA2_HUGE_DICT: u32 = 128 * 1024 * 1024;

/// 7Z 최대 큰 사전 상한
pub fn lzma2_max_dict_cap(data_size: u64, cap: u32, total_ram: u64) -> u32 {
    if cap != 64 * 1024 * 1024 || data_size <= u64::from(cap) {
        return cap;
    }
    let budget = lzma2_worker_budget_from(total_ram, total_ram);
    let together = |dict: u32| {
        let chunk = lzma2_chunk_for_plan(Level::Max, SolidPlan::Split, dict, data_size);
        data_size.div_ceil(chunk.max(1)).min(lzma2_by_mem_with(budget, lzma2_worker_bytes(dict, chunk)))
    };
    let huge = u64::from(LZMA2_HUGE_DICT);
    let fits_ram8 = huge * 11 + (huge * 4).min(512 << 20) * 2 <= crate::workers::apply_mem_cap((total_ram / 8).max(256 << 20));
    if fits_ram8 && together(LZMA2_HUGE_DICT) >= together(cap) {
        LZMA2_HUGE_DICT
    } else {
        cap
    }
}

/// 데이터 크기와 메모리 예산에 맞춘 사전. 일꾼 하나(사전×11 + 조각×2)가 예산 안에 들어오게 줄인다.
fn lzma2_dict_size_capped(data_size: u64, cap: u32) -> u32 {
    lzma2_dict_size_within(data_size, cap, ram_encode_budget())
}

fn lzma2_dict_size_within(data_size: u64, cap: u32, budget: u64) -> u32 {
    let mut dict = lzma2_dict_size(data_size, cap);
    while dict > 4 * 1024 {
        let chunk = (u64::from(dict) * 4).clamp(1 << 20, 512 << 20);
        let need = u64::from(dict) * 11 + chunk * 2;
        if need <= budget {
            break;
        }
        dict /= 2;
    }
    dict
}

/// 7Z 최대 솔리드의 묶는 방식. 파일 목록(개수·크기)만 보고 정한다 — 미리 압축해 보지 않음.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolidPlan {
    /// 기본: 여러 덩어리(약 8조각)로 나눠 일꾼 여럿이 함께 압축 (와 같은 나누기, 사전은 64MiB 까지)
    Split,
    /// 작은 파일이 아주 많을 때: 큰 덩어리(약 2조각)로 묶어 크기를 더 줄임 (방식)
    Big,
}

/// 「큰 덩어리」로 갈라지는 기준: 파일이 이만큼 이상이고
pub const BIG_SOLID_MIN_FILES: u64 = 1000;
/// 평균 파일 크기가 이보다 작을 때 (데스크톱 실측: 평균 2.2KB 는 큰 덩어리가 8.2% → 5.9%, 평균 16KB 는 0.1%p 뿐이고 2배 느림)
pub const BIG_SOLID_MAX_AVG: u64 = 8 * 1024;

/// 파일 수와 합한 크기로 묶는 방식을 고른다 (갈래 하나)
pub fn solid_plan_for(files: u64, data_size: u64) -> SolidPlan {
    if files >= BIG_SOLID_MIN_FILES && data_size < files.saturating_mul(BIG_SOLID_MAX_AVG) {
        SolidPlan::Big
    } else {
        SolidPlan::Split
    }
}

/// 조각 크기. 빠르게·보통은 예전 공식. 최대는 묶는 방식에 따라
/// - Split: 조각이 8개쯤 되게, 사전 1배~4배 사이 (사전 64MiB 면 64~256MiB — 데스크톱에서 잰 「덩어리 64MB」와 같음)
/// - Big: 사전 4~8배, 상한 512MiB, 약 2조각
pub fn lzma2_chunk_for_plan(level: Level, plan: SolidPlan, dict: u32, data_size: u64) -> u64 {
    if level != Level::Max {
        return lzma2_chunk_for(dict, data_size);
    }
    match plan {
        SolidPlan::Split => {
            let lo = u64::from(dict).max(1 << 20);
            let hi = (u64::from(dict) * 4).min(256 << 20).max(lo);
            data_size.div_ceil(8).max(1).next_power_of_two().clamp(lo, hi)
        }
        SolidPlan::Big => {
            let hi = (u64::from(dict) * 8).clamp((u64::from(dict) * 4).max(1 << 20), 512 << 20);
            let lo = (u64::from(dict) * 4).clamp(1 << 20, hi);
            data_size.div_ceil(2).max(1).next_power_of_two().clamp(lo, hi)
        }
    }
}

/// 사전을 미리 채우는 조각의 크기 = 사전의 1/4 (1~16MiB). 조각마다 사전 크기만큼 미리 채우므로(다시 훑기) 너무 작으면 손해
pub fn primed_chunk_for(dict: u32) -> u64 {
    (u64::from(dict) / 4).clamp(1 << 20, 16 << 20)
}

/// 미리 채우는 조각을 쓸 만한 일꾼 수 (상자 8스레드 실측: 일꾼 4개는 이득 없음, 2개는 2배 느림)
pub const PRIMED_MIN_WORKERS: u32 = 6;

/// 미리 채우는 조각을 쓸지 — 일꾼이 충분하고, 데이터가 조각 셋 이상일 때만
pub fn primed_worth(workers: u32, dict: u32, data_size: u64) -> bool {
    workers >= PRIMED_MIN_WORKERS && data_size > primed_chunk_for(dict) * 2
}

/// 예전 이름 (시험·다른 곳에서 씀): 최대는 큰 덩어리 공식
pub fn lzma2_chunk_for_level(level: Level, dict: u32, data_size: u64) -> u64 {
    lzma2_chunk_for_plan(level, SolidPlan::Big, dict, data_size)
}

/// 7Z 최대 솔리드: 확장자(대소문자 무시) 다음 경로 이름으로 모아, 비슷한 파일이 사전을 같이 쓰게 한다.
fn solid_sort_key(name: &str) -> (String, String) {
    let base = name.rsplit('/').next().unwrap_or(name);
    let ext = match base.rsplit_once('.') {
        Some((stem, e)) if !stem.is_empty() && !e.is_empty() => e.to_ascii_lowercase(),
        _ => String::new(),
    };
    (ext, name.to_ascii_lowercase())
}

fn order_for_7z<'a>(items: &'a [Item], opts: &CompressOptions) -> Vec<&'a Item> {
    let mut v: Vec<&Item> = items.iter().collect();
    if !opts.solid {
        return v;
    }
    let files = items.iter().filter(|it| !it.is_dir).count() as u64;
    let data_size: u64 = items.iter().filter(|it| !it.is_dir).map(|it| it.size).sum();
    // 최대는 언제나 확장자 순. 보통도 작은 파일이 많아 큰 덩어리로 묶을 때는 같은 순서를 쓴다.
    if opts.level == Level::Max || solid_plan_for(files, data_size) == SolidPlan::Big {
        v.sort_by(|a, b| match (a.is_dir, b.is_dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (true, true) => a.name.cmp(&b.name),
            (false, false) => solid_sort_key(&a.name).cmp(&solid_sort_key(&b.name)),
        });
    }
    v
}

/// 7Z LZMA2 일꾼 메모리 예산. 사전 크기는 예전처럼 RAM/8 로 정하고, 일꾼 수만 이 예산을 쓴다.
/// 16GB 급은 최대 8GiB, 더 큰 PC 는 최대 24GiB. 시스템 몫으로 8GiB 를 남긴다.
fn lzma2_worker_budget_from(total: u64, avail: u64) -> u64 {
    let leave = 8 << 30;
    let cap = if total <= 20 << 30 { 8 << 30 } else { 24 << 30 };
    let raw = total.saturating_sub(leave).min(cap).min(avail).max(256 << 20);
    crate::workers::apply_mem_cap(raw)
}

fn lzma2_worker_budget() -> u64 {
    let (total, avail) = crate::diag::sys::ram_now();
    let total = total.unwrap_or(4 << 30);
    let avail = avail.unwrap_or(total);
    lzma2_worker_budget_from(total, avail)
}

fn lzma2_worker_bytes(dict: u32, chunk: u64) -> u64 {
    chunk * 2 + u64::from(dict) * 11
}

fn lzma2_by_mem_with(budget: u64, per: u64) -> u64 {
    (budget / per.max(1)).saturating_sub(1).max(1)
}

fn lzma2_by_mem(per: u64) -> u64 {
    lzma2_by_mem_with(lzma2_worker_budget(), per)
}

/// 7Z 압축 일꾼 수: ZIP과 같은 자동 규칙(코어 − 1, 작은 작업 최대 8, 256MiB 이상 16)과 일꾼 메모리 예산 안에서. 조각이 하나뿐이면 1.
/// 일꾼 하나 ≈ 입력 조각 + 출력 조각 + 사전×11(부호기 찾기 표) — 대기 중인 조각 하나도 더 셈
pub fn lzma2_threads(dict: u32, chunk: u64, data_size: u64) -> u32 {
    let chunks = data_size.div_ceil(chunk.max(1)).max(1);
    let per = lzma2_worker_bytes(dict, chunk);
    let by_mem = lzma2_by_mem(per);
    let want = crate::zippar::default_threads_for(data_size) as u64;
    crate::workers::fit_by_reserve(want.min(chunks).min(by_mem).max(1), per) as u32
}

/// 일꾼 메모리 예산 안에서 둘 수 있는 LZMA2 일꾼 수
pub fn lzma2_mem_threads(dict: u32, chunk: u64) -> u32 {
    let per = lzma2_worker_bytes(dict, chunk);
    crate::workers::fit_by_reserve(lzma2_by_mem(per).min(u32::MAX as u64), per) as u32
}

/// 여러 스레드 압축의 일꾼도 지금 작업 스레드와 같은 CPU 우선순위로 (창에서 낮은 우선순위 작업이 다른 프로그램을 방해하지 않게)
fn set_lzma_worker_priority() {
    use std::sync::atomic::{AtomicI32, Ordering};
    static PRIO: AtomicI32 = AtomicI32::new(0);
    PRIO.store(crate::platform::current_thread_priority(), Ordering::Relaxed);
    crate::platform::prep_encode_worker_cpu();
    let set = lzma_rust2::HZ_WORKER_INIT.set(|| {
        crate::platform::set_current_thread_priority(PRIO.load(Ordering::Relaxed));
        crate::platform::prep_encode_worker_cpu();
    });
    match set {
        Ok(()) | Err(_) => {}
    }
}

fn sevenz_attrs(is_dir: bool, mode: Option<u32>) -> u32 {
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
    const UNIX_EXT: u32 = 0x8000;
    let typ = if is_dir { 0o040000u32 } else { 0o100000 };
    let perm = mode.unwrap_or(if is_dir { 0o755 } else { 0o644 }) & 0o777;
    const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
    let ro = if !is_dir && perm & 0o222 == 0 { FILE_ATTRIBUTE_READONLY } else { 0 };
    let win = if is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE | ro };
    win | UNIX_EXT | ((typ | perm) << 16)
}

fn write_7z(items: &[Item], part: &Path, opts: &CompressOptions, password: Option<&Secret>, ctl: &Control) -> Result<(u64, u64, u64, Option<SolidPlan>)> {
    use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options};
    use sevenz_rust2::{EncoderMethod, ArchiveEntry, ArchiveWriter, NtTime, Password, SourceReader};

    let lvl = match opts.level {
        Level::Fast => 1,
        Level::Normal => 5,
        Level::Max => 7,
    };
    let file = BufWriter::new(File::create(part)?);
    let mut w = ArchiveWriter::new(file).map_err(|e| map7(e, ctl))?;
    let mut methods = Vec::new();
    if let Some(p) = password {
        methods.push(AesEncoderOptions::new(Password::new(&p.as_string())).into());
    }
    // 7Z 최대 솔리드만 묶는 방식을 고름 (파일 목록의 개수·크기만 봄, 미리 압축해 보지 않음)
    let data_size: u64 = items.iter().filter(|i| !i.is_dir).map(|i| i.size).sum();
    let file_count = items.iter().filter(|i| !i.is_dir).count() as u64;
    let plan = if opts.solid { solid_plan_for(file_count, data_size) } else { SolidPlan::Split };
    // 7-Zip 기본과 맞추기: 강도별 사전 크기 상한 + 실제 데이터 크기·남은 메모리에 맞게 줄임
    let mut cap = lzma2_dict_cap(opts.level, plan);
    if opts.level == Level::Max && plan == SolidPlan::Split {
        cap = lzma2_max_dict_cap(data_size, cap, ram_total());
    }
    let dict = lzma2_dict_size_capped(data_size, cap);
    let mut used_plan = None;
    // 7-Zip(-mmt) 처럼 LZMA2 를 독립 조각(사전 4배 크기)으로 나눠 씀 → 풀 때 조각마다 동시에 풀 수 있고
    // 압축도 여러 스레드로. 조각 경계마다 사전이 비워져 압축률이 아주 조금 줄어듦 (HZ_7Z_ONE_CHUNK=1 이면 예전처럼 한 줄기)
    let one_chunk = std::env::var_os("HZ_7Z_ONE_CHUNK").is_some_and(|v| v == "1");
    let mut lz = if one_chunk {
        Lzma2Options::from_level(lvl)
    } else {
        let chunk = lzma2_chunk_for_plan(opts.level, plan, dict, data_size);
        if opts.level == Level::Max && opts.solid && file_count > 0 {
            used_plan = Some(plan);
        }
        // yy: 정한 수(명령줄 --threads)도 메모리 한도 안에서
        let threads = if !opts.fast { 1 } else if opts.threads > 0 { (opts.threads as u32).min(lzma2_mem_threads(dict, chunk)) } else { lzma2_threads(dict, chunk, data_size) };
        set_lzma_worker_priority();
        let mut o = Lzma2Options::from_level_mt(lvl, threads, chunk);
        // 큰 솔리드(작은 파일 많음)는 한 덩어리를 「앞 데이터로 사전을 채운 조각」들로 나눠 여러 스레드로.
        // 사전을 비우지 않아 크기는 거의 그대로(+0.1% 안팎), 표준 LZMA2 라 7-Zip 으로 풀림.
        // 일꾼이 충분할 때만 (적으면 미리 채우는 일 때문에 오히려 느려짐) — HZ_7Z_PRIMED=0 끔, =1 일꾼 수와 상관없이 켬
        if used_plan == Some(SolidPlan::Big) && opts.fast {
            let force = std::env::var("HZ_7Z_PRIMED").ok();
            let pchunk = primed_chunk_for(dict);
            let workers = if opts.threads > 0 { (opts.threads as u32).min(lzma2_mem_threads(dict, pchunk)) } else { lzma2_threads(dict, pchunk, data_size) };
            let on = match force.as_deref() {
                Some("0") => false,
                Some("1") => data_size > pchunk,
                _ => primed_worth(workers, dict, data_size),
            };
            if on {
                o = Lzma2Options::from_level_mt(lvl, workers.max(1), pchunk);
                o.set_primed_chunks(pchunk, dict);
            }
        }
        o
    };
    lz.set_dictionary_size(dict);
    // 「이미 압축된 파일은 그대로 담기」: 안 줄어드는 파일은 COPY(무압축)로. 솔리드면 그 파일들만 따로 한 덩어리로
    let mut copy_methods = methods.clone();
    copy_methods.push(EncoderMethod::COPY.into());
    methods.push(lz.into());
    let keep = |it: &Item| opts.keep_compressed && !it.is_dir && crate::storeguess::should_store(&it.abs, &it.name, it.size);
    let bcj_of = |it: &Item| if it.is_dir { None } else { crate::bcjguess::sevenz_bcj_filter(&it.abs) };
    let mut kept = 0u64;
    w.set_content_methods(methods.clone());
    w.set_encrypt_header(password.is_some() && opts.encrypt_names);

    let mk_entry = |it: &Item| {
        let mut e = if it.is_dir { ArchiveEntry::new_directory(&it.name) } else { ArchiveEntry::new_file(&it.name) };
        if let Some(t) = it.modified {
            if let Ok(d) = NtTime::try_from(t) {
                e.last_modified_date = d;
                e.has_last_modified_date = true;
            }
        }
        // 7-Zip 과 같이 윈도우 속성 + 유닉스 모드를 넣어 옛 압축 프로그램이 헤더를 덜 의심하게 한다
        e.windows_attributes = sevenz_attrs(it.is_dir, it.mode);
        e.has_windows_attributes = true;
        e
    };
    let (mut files, mut dirs) = (0u64, 0u64);
    let ordered = order_for_7z(items, opts);
    let keeps: Vec<bool> = ordered.iter().map(|it| keep(it)).collect();
    // 라이브러리가 읽는 순서: 고체면 압축할 파일 다음 그대로 담을 파일, 아니면 차례대로
    let read_order: Vec<usize> = if opts.solid {
        (0..ordered.len()).filter(|&i| !keeps[i]).chain((0..ordered.len()).filter(|&i| keeps[i])).collect()
    } else {
        (0..ordered.len()).collect()
    };
    let (pf, pf_ids) = prefetch_for(read_order.iter().map(|&i| &*ordered[i]).collect(), opts, ctl);
    let mut pf_of: Vec<Option<usize>> = vec![None; ordered.len()];
    for (pos, &i) in read_order.iter().enumerate() {
        pf_of[i] = pf_ids[pos];
    }
    let lazy = |i: usize, it: &Item| LazyFile { path: it.abs.clone(), file: None, ctl, done: false, pre: pf_of[i].map(|k| (&pf, k)), mem: None, want: it.size, got: 0 };
    if opts.solid {
        let (mut entries, mut readers) = (Vec::new(), Vec::new());
        let (mut c_entries, mut c_readers) = (Vec::new(), Vec::new());
        let mut bcj_groups: Vec<(sevenz_rust2::EncoderMethod, Vec<ArchiveEntry>, Vec<SourceReader<LazyFile<'_>>>)> =
            crate::bcjguess::FILTER_ORDER.iter().copied().map(|f| (f, Vec::new(), Vec::new())).collect();
        let mut dir_entries = Vec::new();
        for (i, it) in ordered.iter().enumerate() {
            ctl.check()?;
            if it.is_dir {
                dir_entries.push(mk_entry(it));
                dirs += 1;
            } else {
                let r = SourceReader::new(lazy(i, it));
                if keeps[i] {
                    c_entries.push(mk_entry(it));
                    c_readers.push(r);
                    kept += 1;
                } else if let Some(f) = bcj_of(it) {
                    if let Some((_, e, rd)) = bcj_groups.iter_mut().find(|(g, _, _)| *g == f) {
                        e.push(mk_entry(it));
                        rd.push(r);
                    } else {
                        entries.push(mk_entry(it));
                        readers.push(r);
                    }
                } else {
                    entries.push(mk_entry(it));
                    readers.push(r);
                }
                files += 1;
            }
        }
        for d in dir_entries {
            w.push_archive_entry::<std::io::Empty>(d, None).map_err(|e| map7(e, ctl))?;
        }
        if !entries.is_empty() {
            w.set_content_methods(methods.clone());
            w.push_archive_entries(entries, readers).map_err(|e| map7(e, ctl))?;
        }
        for (f, e, rd) in bcj_groups {
            if e.is_empty() {
                continue;
            }
            w.set_content_methods(crate::bcjguess::with_filter(methods.clone(), f));
            w.push_archive_entries(e, rd).map_err(|e| map7(e, ctl))?;
        }
        if !c_entries.is_empty() {
            w.set_content_methods(copy_methods);
            w.push_archive_entries(c_entries, c_readers).map_err(|e| map7(e, ctl))?;
        }
    } else {
        for (i, it) in ordered.iter().enumerate() {
            ctl.check()?;
            if it.is_dir {
                w.push_archive_entry::<std::io::Empty>(mk_entry(it), None).map_err(|e| map7(e, ctl))?;
                dirs += 1;
            } else {
                let k = keeps[i];
                let methods_i = if k {
                    copy_methods.clone()
                } else if let Some(f) = bcj_of(it) {
                    crate::bcjguess::with_filter(methods.clone(), f)
                } else {
                    methods.clone()
                };
                w.set_content_methods(methods_i);
                kept += u64::from(k);
                let lf = lazy(i, it);
                w.push_archive_entry(mk_entry(it), Some(lf)).map_err(|e| map7(e, ctl))?;
                files += 1;
            }
        }
    }
    let mut inner = w.finish()?;
    inner.flush()?;
    Ok((files, dirs, kept, used_plan))
}

/// 이미 있는 결과 파일을 새 것으로 바꾼다. 바꾸는 일은 한 번에(원자적) 하고, 밀려난 원래 파일은 휴지통으로 보낸다
/// (같은 드라이브에서 하드 링크를 못 만드는 곳은 예전처럼 그냥 바꿈).
fn replace_to_bin(from: &Path, to: &Path, run: &crate::tempdir::TempRun) -> std::io::Result<()> {
    let old = crate::undo::Hold::make(to);
    safemove::move_replace(from, to, Some(run))?;
    if let Some(h) = old {
        h.release();
    }
    Ok(())
}

#[cfg(test)]
mod split_preset_tests {
    use super::*;
    #[test]
    fn split_values() {
        assert_eq!(parse_split("email"), Some(13 << 20));
        assert_eq!(parse_split("FAT32"), Some(4095 << 20));
        assert!(parse_split("fat32").unwrap() < 4 << 30);
        assert_eq!(parse_split("10M"), Some(10 << 20));
        assert_eq!(parse_split("10mb"), Some(10 << 20));
        assert_eq!(parse_split("2g"), Some(2 << 30));
        assert_eq!(parse_split("12345"), Some(12345));
        assert_eq!(parse_split("0"), None);
        assert_eq!(parse_split("x"), None);
        // 메일: 13MB 를 base64+줄바꿈(약 1.37배)으로 부풀려도 20MB(20,000,000 B) 안
        const { assert!(SPLIT_EMAIL * 137 / 100 < 20_000_000) };
        assert_eq!(crate::sizeguess::MAIL_LIMIT, 20 << 20);
    }
}

/// 작은 램 PC(주입한 램 값)에서 7Z 일꾼 하나가 쓰는 메모리가 램 안에 머무는지
#[cfg(test)]
mod low_ram_tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn plan(level: Level, plan: SolidPlan, data: u64, ram: u64) -> (u32, u64) {
        let budget = (ram / 8).max(256 << 20);
        let mut cap = lzma2_dict_cap_with(level, plan, budget);
        if level == Level::Max && plan == SolidPlan::Split {
            cap = lzma2_max_dict_cap(data, cap, ram);
        }
        let dict = lzma2_dict_size_within(data, cap, budget);
        let chunk = lzma2_chunk_for_plan(level, plan, dict, data);
        (dict, lzma2_worker_bytes(dict, chunk))
    }

    #[test]
    fn seven_z_worker_stays_inside_small_ram() {
        for ram in [GB, 2 * GB, 3 * GB, 4 * GB, 6 * GB, 8 * GB, 16 * GB, 32 * GB] {
            for level in [Level::Normal, Level::Max] {
                for p in [SolidPlan::Split, SolidPlan::Big] {
                    for data in [1u64 << 20, 100 << 20, GB, 8 * GB] {
                        let (dict, per) = plan(level, p, data, ram);
                        assert!(per <= ram / 4, "{} GB RAM {level:?} {p:?} 자료 {} MB: 사전 {} MB, 일꾼 하나 {} MB 는 램의 1/4 을 넘음", ram / GB, data >> 20, dict >> 20, per >> 20);
                    }
                }
            }
        }
    }

    #[test]
    fn seven_z_dict_never_shrinks_when_ram_grows() {
        for level in [Level::Normal, Level::Max] {
            let mut last = 0;
            for ram in [GB, 2 * GB, 4 * GB, 8 * GB, 16 * GB, 32 * GB, 64 * GB] {
                let (dict, _) = plan(level, SolidPlan::Split, 8 * GB, ram);
                assert!(dict >= last, "{level:?}: 램 {} GB 에서 사전이 줄었어요", ram / GB);
                last = dict;
            }
        }
    }

    #[test]
    fn four_gb_pc_runs_one_seven_z_worker_with_16_mb_dict_at_most() {
        for level in [Level::Normal, Level::Max] {
            let (dict, per) = plan(level, SolidPlan::Split, 8 * GB, 4 * GB);
            assert!(dict <= 16 << 20, "{level:?}: 4GB 램인데 사전 {} MB", dict >> 20);
            let budget = lzma2_worker_budget_from(4 * GB, 4 * GB);
            assert_eq!(lzma2_by_mem_with(budget, per), 1, "{level:?}: 4GB 램은 일꾼 하나");
        }
    }
}

#[cfg(test)]
mod default_name_tests {
    use super::*;
    #[test]
    fn names() {
        let d = std::env::temp_dir().join(format!("hz-qq-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("여행 사진")).unwrap();
        fs::write(d.join("보고서.docx"), "x").unwrap();
        fs::write(d.join(".env"), "x").unwrap();
        fs::write(d.join("a.tar.gz"), "x").unwrap();
        let dn = d.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(default_stem(&[d.join("보고서.docx")], None), "보고서");
        assert_eq!(default_stem(&[d.join(".env")], None), ".env");
        assert_eq!(default_stem(&[d.join("a.tar.gz")], None), "a.tar");
        assert_eq!(default_stem(&[d.join("여행 사진")], None), "여행 사진");
        assert_eq!(default_stem(&[d.join("보고서.docx"), d.join("여행 사진")], None), dn);
        assert_eq!(default_stem(&[d.join("여행 사진")], Some((2026, 11, 6))), "여행 사진 2026-11-06");
        let _ = fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod speed_3za_tests {
    use super::*;

    #[test]
    fn deflate_fast_default_is_two() {
        assert_eq!(DEFLATE_FAST_LEVEL, 2);
        // 환경 변수가 없으면 2
        if std::env::var("HZ_DEFLATE_LEVEL").is_err() {
            let o = CompressOptions { level: Level::Fast, method: Method::Deflate, ..Default::default() };
            assert_eq!(o.zip_level(), Some(2));
        }
    }

    #[test]
    fn max_chunk_is_at_least_as_large_as_normal_formula() {
        let dict = 32 * 1024 * 1024u32;
        let data = 180u64 << 20;
        let normal = lzma2_chunk_for(dict, data);
        let maxc = lzma2_chunk_for_level(Level::Max, dict, data);
        assert!(maxc >= normal, "max {maxc} < normal {normal}");
    }

    #[test]
    fn solid_plan_one_branch_by_count_and_average() {
        // 파일 1,000개 이상 + 평균 8KiB 미만일 때만 큰 덩어리
        assert_eq!(solid_plan_for(50_000, 108_689_735), SolidPlan::Big); // 작은 파일 5만 개 (평균 2.2KB)
        assert_eq!(solid_plan_for(11_486, 183_998_490), SolidPlan::Split); // 섞인 자료 (평균 16KB)
        assert_eq!(solid_plan_for(3, 384 << 20), SolidPlan::Split); // 큰 파일 3개
        assert_eq!(solid_plan_for(1, 1 << 30), SolidPlan::Split);
        assert_eq!(solid_plan_for(999, 999), SolidPlan::Split); // 개수가 모자람
        assert_eq!(solid_plan_for(1000, 1000 * 8192 - 1), SolidPlan::Big);
        assert_eq!(solid_plan_for(1000, 1000 * 8192), SolidPlan::Split); // 평균이 딱 8KiB 면 기본
        assert_eq!(solid_plan_for(0, 0), SolidPlan::Split);
    }

    #[test]
    fn split_plan_chunks_like_measured_on_desktop() {
        let dict = 64 * 1024 * 1024u32;
        // 섞인 184MB·큰 파일 3개 384MB: 덩어리 64MiB (데스크톱 「덩어리 64MB」 시험과 같음)
        assert_eq!(lzma2_chunk_for_plan(Level::Max, SolidPlan::Split, dict, 183_998_490), 64 << 20);
        assert_eq!(lzma2_chunk_for_plan(Level::Max, SolidPlan::Split, dict, 384 << 20), 64 << 20);
        // 1GiB: 8조각
        assert_eq!(lzma2_chunk_for_plan(Level::Max, SolidPlan::Split, dict, 1 << 30), 128 << 20);
        // 아주 큰 자료도 256MiB 넘지 않음
        assert_eq!(lzma2_chunk_for_plan(Level::Max, SolidPlan::Split, dict, 100 << 30), 256 << 20);
        // 큰 덩어리는 공식 그대로
        assert_eq!(lzma2_chunk_for_plan(Level::Max, SolidPlan::Big, dict, 183_998_490), lzma2_chunk_for_level(Level::Max, dict, 183_998_490));
        assert!(lzma2_chunk_for_plan(Level::Max, SolidPlan::Big, dict, 183_998_490) >= 256 << 20);
        // 빠르게·보통은 묶는 방식과 상관없음
        for lv in [Level::Fast, Level::Normal] {
            assert_eq!(lzma2_chunk_for_plan(lv, SolidPlan::Big, 16 << 20, 1 << 30), lzma2_chunk_for(16 << 20, 1 << 30));
        }
        // 작은 사전(메모리 부족 PC)에서도 겁나는 값 없이
        for d in [4096u32, 1 << 20, 32 << 20] {
            for data in [0u64, 1, 5 << 20, 1 << 30, u64::MAX / 4] {
                let c = lzma2_chunk_for_plan(Level::Max, SolidPlan::Split, d, data);
                assert!((1 << 20..=256 << 20).contains(&c), "{d} {data} {c}");
            }
        }
    }

    #[test]
    fn lzma2_dict_follows_input_until_cap() {
        let cap64 = 64 * 1024 * 1024u32;
        let cap32 = 32 * 1024 * 1024u32;
        // 작은 입력: 7-Zip 단계로 입력 이상 (2.47MiB→3MiB, 9MiB→12MiB, 21MiB→24MiB)
        assert_eq!(lzma2_dict_size(2_472_517, cap64), 3 << 20);
        assert_eq!(lzma2_dict_size(2_472_517, cap32), 3 << 20);
        assert_eq!(lzma2_dict_size(9 * 1024 * 1024, cap64), 12 << 20);
        assert_eq!(lzma2_dict_size(21_106_176, cap64), 24 << 20);
        assert_eq!(lzma2_dict_step(3 << 20), 3 << 20);
        assert_eq!(lzma2_dict_step((3 << 20) + 1), 4 << 20);
        // 입력이 상한보다 크면 상한 (1GiB · 32MiB 상한은 예전과 같음)
        assert_eq!(lzma2_dict_size(1 << 30, cap32), cap32);
        assert_eq!(lzma2_dict_size(1 << 30, cap64), cap64);
        assert_eq!(lzma2_dict_size(1, cap64), 4 * 1024);
        assert_eq!(lzma2_dict_size(0, cap64), 4 * 1024);
    }

    #[test]
    fn max_dictionary_fits_enough_workers() {
        let mb = 1u64 << 20;
        // 64GB PC (예산 8GB): 둘 다 64MiB
        assert_eq!(lzma2_dict_cap_with(Level::Max, SolidPlan::Split, 8192 * mb), 64 << 20);
        assert_eq!(lzma2_dict_cap_with(Level::Max, SolidPlan::Big, 8192 * mb), 64 << 20);
        // 16GB PC (예산 2GB): 나눠 묶기는 32MiB (일꾼 3개), 큰 덩어리는 64MiB
        assert_eq!(lzma2_dict_cap_with(Level::Max, SolidPlan::Split, 2048 * mb), 32 << 20);
        assert_eq!(lzma2_dict_cap_with(Level::Max, SolidPlan::Big, 2048 * mb), 64 << 20);
        // 4GB PC: 둘 다 32MiB
        assert_eq!(lzma2_dict_cap_with(Level::Max, SolidPlan::Big, 512 * mb), 32 << 20);
        assert_eq!(lzma2_dict_cap_with(Level::Normal, SolidPlan::Big, 8192 * mb), 16 << 20);
        assert_eq!(lzma2_dict_cap_with(Level::Fast, SolidPlan::Split, 8192 * mb), 64 << 10);
        // 64MiB 를 고르면 일꾼 4개가 정말 들어감
        let per = 2 * (64 * mb) + 11 * (64 * mb);
        assert!((5 * 13 * 64 * mb) / per > 4);
    }

    // 7Z 최대 큰 사전
    #[test]
    fn huge_dict_only_when_parallel_chunks_stay_the_same() {
        let gb = 1u64 << 30;
        let big = 64u32 << 20;
        let ram64 = 64 * gb - 200 * (1 << 20);
        assert_eq!(lzma2_max_dict_cap(gb, big, ram64), LZMA2_HUGE_DICT);
        assert_eq!(lzma2_max_dict_cap(2 * gb, big, ram64), LZMA2_HUGE_DICT);
        assert_eq!(lzma2_max_dict_cap(8 * gb, big, ram64), big);
        assert_eq!(lzma2_max_dict_cap(100 << 20, big, ram64), big);
        assert_eq!(lzma2_max_dict_cap(64 << 20, big, ram64), big);
        assert_eq!(lzma2_max_dict_cap(gb, 32 << 20, 16 * gb), 32 << 20);
        assert_eq!(lzma2_max_dict_cap(gb, big, 33 * gb), LZMA2_HUGE_DICT);
        assert_eq!(lzma2_max_dict_cap(gb, big, ram64), lzma2_max_dict_cap(gb, big, ram64));
    }

    #[test]
    fn worker_budget_keeps_16gb_under_cap() {
        let gb = 1u64 << 30;
        let budget16 = lzma2_worker_budget_from(16 * gb, 16 * gb);
        assert_eq!(budget16, 8 * gb);
        // 시험용 노트북급 15.6GiB 도 8GiB 를 넘지 않고, 시스템 몫 8GiB 를 남긴다
        let test_laptop = 15 * gb + 600 * (1 << 20);
        let budget_gram = lzma2_worker_budget_from(test_laptop, test_laptop);
        assert!(budget_gram <= 8 * gb);
        assert_eq!(budget_gram, test_laptop - 8 * gb);
        // 사전 상한은 예전처럼 RAM/8 이라 16GB 나눠 묶기는 32MiB
        let dict = lzma2_dict_cap_with(Level::Max, SolidPlan::Split, (16 * gb) / 8);
        assert_eq!(dict, 32 << 20);
        let data = 1u64 << 30;
        let chunk = lzma2_chunk_for_plan(Level::Max, SolidPlan::Split, dict, data);
        let per = lzma2_worker_bytes(dict, chunk);
        let n = lzma2_by_mem_with(budget16, per);
        assert!(n >= 1);
        assert!(
            n.saturating_add(1).saturating_mul(per) <= budget16,
            "16GB n={n} per={per} budget={budget16}"
        );
        // 남은 메모리가 더 적으면 그 한도를 따른다
        let tight = lzma2_worker_budget_from(16 * gb, 3 * gb);
        assert_eq!(tight, 3 * gb);
        let n_tight = lzma2_by_mem_with(tight, per);
        assert!(n_tight.saturating_add(1).saturating_mul(per) <= tight);
        // 64GB 는 일꾼 예산 24GiB, 사전은 여전히 RAM/8 로 64MiB
        let budget64 = lzma2_worker_budget_from(64 * gb, 64 * gb);
        assert_eq!(budget64, 24 * gb);
        let dict64 = lzma2_dict_cap_with(Level::Max, SolidPlan::Split, (64 * gb) / 8);
        assert_eq!(dict64, 64 << 20);
        let chunk64 = lzma2_chunk_for_plan(Level::Max, SolidPlan::Split, dict64, data);
        let per64 = lzma2_worker_bytes(dict64, chunk64);
        let n64 = lzma2_by_mem_with(budget64, per64);
        assert!(n64.saturating_add(1).saturating_mul(per64) <= budget64);
    }

    /// 7Z 자동 일꾼은 ZIP과 같이 코어 − 1 (상한은 작업 크기에 따라 8 또는 16), 메모리 예산은 그대로
    #[test]
    fn sevenz_auto_threads_leave_one_core_like_zip() {
        let prev = crate::zippar::user_threads();
        struct Restore(Option<usize>);
        impl Drop for Restore {
            fn drop(&mut self) {
                crate::zippar::set_user_threads(self.0.unwrap_or(0));
            }
        }
        let _restore = Restore(prev);
        crate::zippar::set_user_threads(0);
        let cores = crate::zippar::logical_cores() as u32;
        let cases = [
            (16u32 << 20, 64u64 << 20, 10u64 << 20),
            (64 << 10, 1 << 20, 1u64 << 30),
            (16 << 20, 64 << 20, 8u64 << 30),
        ];
        for (dict, chunk, data) in cases {
            let t = lzma2_threads(dict, chunk, data);
            let cap = crate::zippar::default_threads_for(data) as u32;
            let chunks = data.div_ceil(chunk.max(1)).max(1) as u32;
            assert!(t >= 1, "t={t} data={data}");
            assert!(t <= cap, "자동 {t}가 ZIP 한도 {cap}을 넘음 (data={data})");
            assert!(t <= chunks, "t={t} chunks={chunks}");
            if cores > 1 {
                assert!(t <= cores - 1, "코어를 하나 남겨야 함: t={t} cores={cores}");
            }
        }
        crate::zippar::set_user_threads(2);
        let t = lzma2_threads(64 << 10, 1 << 20, 1 << 30);
        assert!((1..=2).contains(&t), "직접 정한 2개를 넘지 않음: t={t}");
    }

    #[test]
    fn report_says_which_plan_for_7z_max_only() {
        let dir = std::env::temp_dir().join(format!("hz-3zb-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        for i in 0..1000 {
            std::fs::write(src.join(format!("f{i:04}.txt")), format!("small file {i}\n").repeat(3)).unwrap();
        }
        std::fs::write(dir.join("one.txt"), "x".repeat(10_000)).unwrap();
        let tmp = crate::tempdir::TempRoot::at(dir.join("tmp"));
        let ctl = Control::new();
        let run = |inp: &Path, out: &str, fmt: Format, level: Level| {
            let o = CompressOptions { format: fmt, level, ..Default::default() };
            compress(&[inp.to_path_buf()], &dir.join(out), &o, &ctl, &tmp).unwrap()
        };
        assert_eq!(run(&src, "a.7z", Format::SevenZ, Level::Max).solid_plan, Some(SolidPlan::Big));
        assert_eq!(run(&dir.join("one.txt"), "b.7z", Format::SevenZ, Level::Max).solid_plan, Some(SolidPlan::Split));
        assert_eq!(run(&src, "c.7z", Format::SevenZ, Level::Normal).solid_plan, None);
        assert_eq!(run(&src, "d.zip", Format::Zip, Level::Max).solid_plan, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn max_solid_same_bytes_any_input_order() {
        let dir = std::env::temp_dir().join(format!("hz-3za-order-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.txt"), "hello text that compresses
".repeat(200)).unwrap();
        std::fs::write(dir.join("a.bin"), b"AAAA".repeat(200)).unwrap();
        std::fs::write(dir.join("c.rs"), "fn main() { println!(123); }\n".repeat(80)).unwrap();
        let a = dir.join("a.bin");
        let b = dir.join("b.txt");
        let c = dir.join("c.rs");
        let mk = |inputs: Vec<PathBuf>, name: &str| {
            let out = dir.join(name);
            let opts = CompressOptions { format: Format::SevenZ, level: Level::Max, keep_compressed: false, fast: true, threads: 1, ..Default::default() };
            compress(&inputs, &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
            std::fs::read(&out).unwrap()
        };
        let x = mk(vec![a.clone(), b.clone(), c.clone()], "one.7z");
        let y = mk(vec![c.clone(), a.clone(), b.clone()], "two.7z");
        assert_eq!(x, y, "7Z 최대는 넣는 순서가 달라도 확장자 정렬 때문에 바이트가 같아야 해요");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normal_big_solid_same_bytes_any_input_order() {
        // 작은 파일 1,000개(평균 < 8KiB)는 Big 계획. 보통도 확장자 순이라 입력 순서와 바이트가 같다.
        let dir = std::env::temp_dir().join(format!("hz-3za-norder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let mut paths: Vec<PathBuf> = Vec::new();
        for i in 0..1000 {
            let ext = if i % 2 == 0 { "txt" } else { "rs" };
            let p = src.join(format!("f{i:04}.{ext}"));
            std::fs::write(&p, format!("row {i} data
").repeat(4)).unwrap();
            paths.push(p);
        }
        assert_eq!(solid_plan_for(1000, paths.iter().map(|p| std::fs::metadata(p).unwrap().len()).sum()), SolidPlan::Big);
        let mk = |inputs: Vec<PathBuf>, name: &str| {
            let out = dir.join(name);
            let opts = CompressOptions { format: Format::SevenZ, level: Level::Normal, keep_compressed: false, fast: true, threads: 1, ..Default::default() };
            compress(&inputs, &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
            std::fs::read(&out).unwrap()
        };
        let mut rev = paths.clone();
        rev.reverse();
        let x = mk(paths, "one.7z");
        let y = mk(rev, "two.7z");
        assert_eq!(x, y, "7Z 보통+Big 도 넣는 순서가 달라도 확장자 정렬 때문에 바이트가 같아야 해요");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod zip_attr_tests {
    use super::*;
    /// 실기: 윈도우에서 만든 ZIP 에 '읽기 전용'이 빠지던 것 (zip 크레이트가 0o444 를 쓰기 가능으로 봄)
    #[test]
    fn readonly_and_folder_bits() {
        // 윈도우: 읽기 전용 파일은 DOS 0x01, 보통 파일 0, 폴더 0x10
        assert_eq!(zip_external_attrs(0o444, false, true) & 0xff, 0x01);
        assert_eq!(zip_external_attrs(0o644, false, true) & 0xff, 0);
        assert_eq!(zip_external_attrs(0o755, true, true) & 0xff, 0x10);
        // 리눅스: 폴더 비트는 전처럼 안 넣고(같은 바이트), 읽기 전용만 0x01
        assert_eq!(zip_external_attrs(0o755, true, false), (0o040755 << 16));
        assert_eq!(zip_external_attrs(0o644, false, false), (0o100644 << 16));
        assert_eq!(zip_external_attrs(0o444, false, false), (0o100444 << 16) | 1);
        assert_eq!(zip_external_attrs(0o555, false, false) & 1, 1);
        // 실제 ZIP: 쓰고 다시 읽으면 읽기 전용 표시가 남음 (윈도우 표시로 써도)
        for windows in [false, true] {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let mut o = zip::write::SimpleFileOptions::default().unix_permissions(0o444).external_attributes(zip_external_attrs(0o444, false, windows));
            if windows {
                o = o.system(zip::System::Dos);
            }
            z.start_file("ro.txt", o).unwrap();
            let buf = z.finish().unwrap().into_inner();
            let mut r = zip::ZipArchive::new(std::io::Cursor::new(buf)).unwrap();
            let e = r.by_index(0).unwrap();
            assert_eq!(e.external_attributes() & 1, 1, "windows={windows}");
        }
    }
}

/// ZIP 에 실제로 넣을 암호 바이트 (ASCII 는 그대로, 한글 등은 CP949, CP949 로 못 쓰면 UTF-8)
pub fn zip_password_bytes(p: &Secret) -> Secret {
    crate::extract::zip_password_alt(p).unwrap_or_else(|| p.clone())
}

/// 이 암호로 만든 ZIP 을 다른 압축 프로그램도 열 수 있는지 (ASCII 이거나 CP949 로 쓸 수 있으면 true)
pub fn zip_password_portable(pw: &str) -> bool {
    pw.is_ascii() || !encoding_rs::EUC_KR.encode(pw).2
}

#[cfg(test)]
mod split_replace_safety_tests {
    use super::*;
    use crate::model::Control;
    use crate::tempdir::TempRoot;
    use std::fs;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hz-srs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn split_replace_failpoints_keep_old_archive_set() {
        for at in [1u8, 2, 3] {
            let d = scratch(&format!("at{at}"));
            let src = d.join("old");
            fs::create_dir_all(&src).unwrap();
            for i in 0..8 {
                fs::write(src.join(format!("f{i}.bin")), vec![b'O'; 70_000]).unwrap();
            }
            let out = d.join("pack.zip");
            let tmp = TempRoot::at(d.join("tmp"));
            let old = compress(
                std::slice::from_ref(&src),
                &out,
                &CompressOptions { method: Method::Store, split_bytes: Some(64 * 1024), ..Default::default() },
                &Control::new(),
                &tmp,
            )
            .unwrap();
            assert!(old.parts.len() >= 2);
            let snap: Vec<_> = old.parts.iter().map(|p| (p.clone(), fs::read(p).unwrap())).collect();
            let neu = d.join("new");
            fs::create_dir_all(&neu).unwrap();
            for i in 0..8 {
                fs::write(neu.join(format!("n{i}.bin")), vec![b'N'; 80_000]).unwrap();
            }
            crate::safemove::fail_split_at(at);
            let r = compress(
                &[neu],
                &out,
                &CompressOptions { method: Method::Store, split_bytes: Some(64 * 1024), replace_existing: true, ..Default::default() },
                &Control::new(),
                &tmp,
            );
            assert!(r.is_err(), "at={at} {r:?}");
            for (p, b) in &snap {
                assert_eq!(fs::read(p).unwrap(), *b, "at={at} {p:?}");
            }
            crate::safemove::recover_split_txns_in(&d);
            let _ = tmp.cleanup_stale();
            for (p, b) in &snap {
                assert_eq!(fs::read(p).unwrap(), *b, "at={at} after recover {p:?}");
            }
            let _ = fs::remove_dir_all(&d);
        }
    }
}

#[cfg(test)]
mod open_once_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn unopenable_reason_locked_permission_vanished() {
        let lock = std::io::Error::from_raw_os_error(32);
        assert_eq!(unopenable_reason(&lock), Some(t!("다른 프로그램이 쓰고 있어서(잠김) 건너뛰었어요")));
        let lock2 = std::io::Error::from_raw_os_error(33);
        assert_eq!(unopenable_reason(&lock2), Some(t!("다른 프로그램이 쓰고 있어서(잠김) 건너뛰었어요")));
        let perm = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "x");
        assert_eq!(unopenable_reason(&perm), Some(t!("읽을 권한이 없어서 건너뛰었어요")));
        let gone = std::io::Error::new(std::io::ErrorKind::NotFound, "x");
        assert_eq!(unopenable_reason(&gone), Some(t!("압축하는 사이에 사라져서 건너뛰었어요")));
        let other = std::io::Error::other("disk");
        assert_eq!(unopenable_reason(&other), None);
    }

    #[test]
    fn names_ending_in_dot_or_space_get_the_verbatim_form() {
        // 끝이 점·공백인 이름은 \\?\ 로 (윈도우가 끝을 떼면 없는 이름이 됨)
        assert_eq!(verbatim_form(r"C:\데이터\a.").as_deref(), Some(r"\\?\C:\데이터\a."));
        assert_eq!(verbatim_form(r"C:\데이터\b..").as_deref(), Some(r"\\?\C:\데이터\b.."));
        assert_eq!(verbatim_form(r"C:\데이터\c ").as_deref(), Some(r"\\?\C:\데이터\c "));
        assert_eq!(verbatim_form(r"\\서버\공유\d.").as_deref(), Some(r"\\?\UNC\서버\공유\d."));
        assert_eq!(verbatim_form("C:/x/e.").as_deref(), Some(r"\\?\C:\x\e."));
        // 그 밖의 이름·이미 \\?\ 인 경로·상대 경로는 그대로
        for keep in [r"C:\x\a.txt", r"C:\x\.hidden", r"C:\x\.", r"C:\x\..", r"\\?\C:\x\a.", r"\\.\C:\x\a.", r"x\a.", "a."] {
            assert_eq!(verbatim_form(keep), None, "{keep}");
        }
    }

    #[test]
    fn exact_with_keeps_the_name_and_makes_only_the_parent_absolute() {
        let fake = |d: &Path| Some(if d == Path::new(".") { r"C:\작업\".to_string() } else { d.to_string_lossy().into_owned() });
        assert_eq!(exact_with(Path::new("C:/x/a."), fake), PathBuf::from(r"\\?\C:\x\a."));
        assert_eq!(exact_with(Path::new("b "), fake), PathBuf::from(r"\\?\C:\작업\b "));
        assert_eq!(exact_with(Path::new("C:/x/ok.txt"), fake), PathBuf::from("C:/x/ok.txt"));
        assert_eq!(exact_with(Path::new("C:/x/a."), |_| None), PathBuf::from("C:/x/a."));
    }

    /// 끝이 점·공백인 파일·폴더도 걷기에 담김 (이름은 그대로)
    #[test]
    fn walk_lists_names_ending_in_dot_or_space() {
        let d = std::env::temp_dir().join(format!("hz-dotname-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("dir.")).unwrap();
        fs::write(d.join("dir.").join("in.txt"), b"1").unwrap();
        fs::write(d.join("a."), b"2").unwrap();
        fs::write(d.join("b "), b"3").unwrap();
        let (w, _, _) = walk_inputs_ex(&[d.join("a."), d.join("dir."), d.join("b ")], &Limits::default(), &Control::new(), None, false, &[], false).unwrap();
        let names: Vec<&str> = w.0.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["a.", "dir.", "dir./in.txt", "b "]);
        assert!(w.1.is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn open_for_compress_skips_a_vanished_file() {
        let p = std::env::temp_dir().join(format!("hz-open-once-gone-{}", std::process::id()));
        let _ = fs::remove_file(&p);
        match open_for_compress(&p, "사라진.bin").unwrap() {
            Opened::Skip(n) => {
                assert_eq!(n.path, "사라진.bin");
                assert!(n.reason.contains("사라"), "{}", n.reason);
            }
            Opened::File(..) => panic!("있어야 할 파일이 없는데 열림"),
        }
    }

    #[test]
    fn copy_limited_allows_shrink_and_rejects_growth_over_one_meg() {
        let ctl = Control::new();
        let mut buf = [0u8; 64];
        // 줄어듦: 열린 크기는 100, 실제는 20
        let mut src = Cursor::new(vec![7u8; 20]);
        let mut out = Vec::new();
        let n = copy_limited(&mut src, &mut out, &mut buf, 100, "a.bin", &ctl).unwrap();
        assert_eq!(n, 20);
        assert_eq!(out, vec![7u8; 20]);
        // 1MiB 넘게 커짐
        let mut src = Cursor::new(vec![1u8; (1 << 20) + 40]);
        let mut out = Vec::new();
        let e = copy_limited(&mut src, &mut out, &mut buf, 10, "커짐.bin", &ctl).unwrap_err();
        let s = format!("{e}");
        assert!(s.contains("커져요"), "{s}");
    }
}

/// 압축하는 동안 원본이 바뀌면 (줄어듦·늘어남·같은 크기로 덮어씀) 그 파일은 담지 않고 건너뜀 쪽지로 알린다 (잘린·섞인 내용이 OK 로 저장되던 것)
#[cfg(test)]
mod changed_during_compress_tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Clone, Copy, Debug)]
    enum Change {
        None,
        Shrink,
        Grow,
        SameSizeNewTime,
    }

    fn pattern(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i.wrapping_mul(31) % 251) as u8).collect()
    }

    fn run_case(len: usize, change: Change, threads: usize, level: Level) {
        let dir = std::env::temp_dir().join(format!("hz-changed-{}-{len}-{change:?}-{threads}-{level:?}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("src");
        fs::create_dir_all(&src).unwrap();
        let victim = src.join("a.bin");
        fs::write(&victim, pattern(len)).unwrap();
        fs::write(src.join("b.txt"), b"bbb unchanged").unwrap();
        let v = victim.clone();
        let hook: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let f = fs::OpenOptions::new().write(true).open(&v).unwrap();
            match change {
                Change::None => {}
                Change::Shrink => f.set_len(len as u64 / 2).unwrap(),
                Change::Grow => {
                    use std::io::{Seek, SeekFrom};
                    let mut f = &f;
                    f.seek(SeekFrom::End(0)).unwrap();
                    f.write_all(&[9u8; 1000]).unwrap();
                }
                Change::SameSizeNewTime => {
                    let mut f2 = &f;
                    f2.write_all(&vec![0xAAu8; len]).unwrap();
                    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
                }
            }
        });
        OPEN_HOOKS.lock().unwrap().push((victim.clone(), hook));
        let opts = CompressOptions { format: Format::Zip, level, keep_compressed: false, threads, ..Default::default() };
        let out = dir.join("o.zip");
        let r = compress(&[src.clone()], &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp")));
        OPEN_HOOKS.lock().unwrap().retain(|(p, _)| p != &victim);
        let r = r.unwrap();
        let mut z = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
        let names: Vec<String> = (0..z.len()).map(|i| z.by_index_raw(i).unwrap().name().unwrap().to_string()).collect();
        let tag = format!("len={len} {change:?} threads={threads} {level:?}: {names:?} locked={:?}", r.locked.iter().map(|s| &s.path).collect::<Vec<_>>());
        assert!(names.iter().any(|n| n.ends_with("b.txt")), "{tag}");
        match change {
            Change::None => {
                assert!(r.locked.is_empty(), "{tag}");
                let mut e = z.by_name(names.iter().find(|n| n.ends_with("a.bin")).unwrap()).unwrap();
                let mut got = Vec::new();
                e.read_to_end(&mut got).unwrap();
                assert_eq!(got, pattern(len), "{tag}");
            }
            _ => {
                assert_eq!(r.locked.len(), 1, "{tag}");
                assert!(r.locked[0].path.ends_with("a.bin"), "{tag}");
                assert!(!names.iter().any(|n| n.ends_with("a.bin")), "바뀐 파일이 담겼어요: {tag}");
                // 건너뛴 뒤에도 보관함은 온전해야 함
                for i in 0..z.len() {
                    let mut e = z.by_index(i).unwrap();
                    let mut sink = Vec::new();
                    e.read_to_end(&mut sink).unwrap();
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    fn hook_for(victim: &Path, len: usize, change: Change) -> Arc<dyn Fn() + Send + Sync> {
        let v = victim.to_path_buf();
        Arc::new(move || {
            let f = fs::OpenOptions::new().write(true).open(&v).unwrap();
            match change {
                Change::Shrink => f.set_len(len as u64 / 2).unwrap(),
                _ => panic!("only shrink here"),
            }
        })
    }

    /// 「넣기」(이미 있는 ZIP 에 파일 추가)도 같은 길: 줄어든 파일은 담지 않고 건너뜀으로 알림
    #[test]
    fn add_to_existing_zip_skips_a_file_that_shrinks_meanwhile() {
        for len in [200usize, 300_000, 3_000_000] {
            let dir = std::env::temp_dir().join(format!("hz-changed-add-{}-{len}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let base = dir.join("base.txt");
            fs::write(&base, b"base").unwrap();
            let opts = CompressOptions { format: Format::Zip, keep_compressed: false, ..Default::default() };
            let tmp = crate::tempdir::TempRoot::at(dir.join("tmp"));
            let out = dir.join("o.zip");
            compress(&[base], &out, &opts, &Control::new(), &tmp).unwrap();
            let victim = dir.join("a.bin");
            fs::write(&victim, pattern(len)).unwrap();
            OPEN_HOOKS.lock().unwrap().push((victim.clone(), hook_for(&victim, len, Change::Shrink)));
            let op = crate::modify::Op::Add { inputs: vec![victim.clone()], prefix: String::new(), existing: Default::default() };
            let r = crate::modify::modify_archive(&out, &op, None, &opts, &Control::new(), &tmp);
            OPEN_HOOKS.lock().unwrap().retain(|(p, _)| p != &victim);
            let r = r.unwrap();
            let z = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
            let names: Vec<String> = z.file_names().map(|s| s.unwrap().to_string()).collect();
            // 977aaf9 부터 링크로 건너뛴 것은 skipped, 열 수 없거나 읽는 사이 바뀌어 뺀 것은 locked 로 따로 알림
            assert_eq!(r.locked.len(), 1, "len={len} {names:?}");
            assert!(r.locked[0].path.ends_with("a.bin"), "len={len}");
            assert!(r.skipped.is_empty(), "바뀐 파일을 링크로 알리면 안 돼요: len={len}");
            assert!(!names.iter().any(|n| n.ends_with("a.bin")), "잘린 파일이 담겼어요: len={len} {names:?}");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// 7Z: 읽는 사이 줄어든 파일은 잘린 채 담기지 않는다 (이름은 예전 시험 그대로 둠: 예전엔 오류로 통째로 멈췄고, BUG-4 로 이제는
    /// 그 파일만 빼고 이름과 함께 알린다. 「잘린 파일이 OK 로 담기지 않음·남는 찌꺼기 없음」 약속은 그대로).
    #[test]
    fn sevenz_stops_when_a_file_shrinks_meanwhile() {
        let dir = std::env::temp_dir().join(format!("hz-changed-7z-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("src");
        fs::create_dir_all(&src).unwrap();
        let victim = src.join("a.bin");
        fs::write(&victim, pattern(5000)).unwrap();
        fs::write(src.join("b.txt"), b"bbb").unwrap();
        OPEN_HOOKS.lock().unwrap().push((victim.clone(), hook_for(&victim, 5000, Change::Shrink)));
        let opts = CompressOptions { format: Format::SevenZ, level: Level::Fast, ..Default::default() };
        let out = dir.join("o.7z");
        let r = compress(&[src], &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp")));
        OPEN_HOOKS.lock().unwrap().retain(|(p, _)| p != &victim);
        let r = r.expect("바뀐 파일 하나 때문에 통째로 실패하면 안 돼요");
        assert_eq!(r.locked.len(), 1);
        assert!(r.locked[0].path.ends_with("a.bin") && r.locked[0].reason.contains("바뀌"), "{:?}", r.locked[0]);
        let names: Vec<String> = crate::open::open_archive(&out).unwrap().entries.iter().map(|e| e.path.clone()).collect();
        assert!(!names.iter().any(|n| n.ends_with("a.bin")), "잘린 파일이 담겼어요: {names:?}");
        assert!(names.iter().any(|n| n.ends_with("b.txt")), "{names:?}");
        let left: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("part")).collect();
        assert!(left.is_empty(), "임시 결과가 남았어요: {left:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    fn grow_hook(victim: &Path) -> Arc<dyn Fn() + Send + Sync> {
        let v = victim.to_path_buf();
        Arc::new(move || {
            use std::io::{Seek, SeekFrom};
            let mut f = fs::OpenOptions::new().write(true).open(&v).unwrap();
            f.seek(SeekFrom::End(0)).unwrap();
            f.write_all(&[9u8; 1000]).unwrap();
        })
    }

    fn listing_names(out: &Path) -> Vec<String> {
        crate::open::open_archive(out).unwrap().entries.iter().map(|e| e.path.clone()).collect()
    }

    /// 7Z·TAR: 읽는 사이 줄어들거나 커진 파일은 ZIP 처럼 담지 않고 이름과 함께 알리며, 나머지는 온전히 담는다
    /// (BUG-4: 예전엔 7Z 가 통째로 실패하고 결과 파일이 없었음. 잘린 파일이 OK 로 담기지 않는 것은 그대로)
    #[test]
    fn sevenz_and_tar_skip_a_file_that_changes_meanwhile_and_name_it() {
        for (fmt, solid) in [(Format::SevenZ, true), (Format::SevenZ, false), (Format::TarGz, false), (Format::Tar, false), (Format::TarZst, false)] {
            for change in [Change::Shrink, Change::Grow] {
                for len in [5000usize, 400_000] {
                    let dir = std::env::temp_dir().join(format!("hz-changed-multi-{}-{fmt:?}-{solid}-{change:?}-{len}", std::process::id()));
                    let _ = fs::remove_dir_all(&dir);
                    let src = dir.join("src");
                    fs::create_dir_all(&src).unwrap();
                    let victim = src.join("a.bin");
                    fs::write(&victim, pattern(len)).unwrap();
                    fs::write(src.join("b.txt"), b"bbb unchanged").unwrap();
                    fs::write(src.join("c.txt"), b"ccc unchanged").unwrap();
                    let hook = match change {
                        Change::Shrink => hook_for(&victim, len, Change::Shrink),
                        _ => grow_hook(&victim),
                    };
                    OPEN_HOOKS.lock().unwrap().push((victim.clone(), hook));
                    let opts = CompressOptions { format: fmt, level: Level::Fast, solid, ..Default::default() };
                    let out = dir.join(format!("o.{}", fmt.ext()));
                    let ctl = Control::new();
                    let r = compress(&[src], &out, &opts, &ctl, &crate::tempdir::TempRoot::at(dir.join("tmp")));
                    OPEN_HOOKS.lock().unwrap().retain(|(p, _)| p != &victim);
                    let tag = format!("{fmt:?} solid={solid} {change:?} len={len}");
                    let r = r.unwrap_or_else(|e| panic!("통째로 실패하면 안 돼요: {tag}: {e}"));
                    assert_eq!(r.locked.len(), 1, "{tag}");
                    assert!(r.locked[0].path.ends_with("a.bin"), "파일 이름이 있어야 해요: {tag}: {}", r.locked[0].path);
                    assert!(r.locked[0].reason.contains("바뀌"), "{tag}: {}", r.locked[0].reason);
                    let names = listing_names(&out);
                    assert!(!names.iter().any(|n| n.ends_with("a.bin")), "바뀐 파일이 담겼어요: {tag}: {names:?}");
                    assert!(names.iter().any(|n| n.ends_with("b.txt")) && names.iter().any(|n| n.ends_with("c.txt")), "{tag}: {names:?}");
                    // 진행 막대가 두 번 센 만큼 넘치지 않음 (다시 만들 때 되돌림)
                    let (done, total) = (ctl.done.load(std::sync::atomic::Ordering::Relaxed), ctl.total.load(std::sync::atomic::Ordering::Relaxed));
                    assert!(done <= total.max(1) + 4096, "{tag}: done={done} total={total}");
                    let _ = fs::remove_dir_all(&dir);
                }
            }
        }
    }

    /// 7Z·TAR: 담을 파일이 모두 바뀌면 빈 보관함을 OK 로 만들지 않고 오류로 알림 (결과 파일 없음)
    #[test]
    fn sevenz_and_tar_fail_clearly_when_every_file_changes() {
        for fmt in [Format::SevenZ, Format::TarGz] {
            let dir = std::env::temp_dir().join(format!("hz-changed-all-{}-{fmt:?}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let victim = dir.join("only.bin");
            fs::write(&victim, pattern(5000)).unwrap();
            OPEN_HOOKS.lock().unwrap().push((victim.clone(), hook_for(&victim, 5000, Change::Shrink)));
            let opts = CompressOptions { format: fmt, level: Level::Fast, ..Default::default() };
            let out = dir.join(format!("o.{}", fmt.ext()));
            let r = compress(&[victim.clone()], &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp")));
            OPEN_HOOKS.lock().unwrap().retain(|(p, _)| p != &victim);
            assert!(r.is_err(), "{fmt:?}: 담은 파일이 하나도 없는데 성공으로 끝났어요");
            assert!(!out.exists(), "{fmt:?}: 결과 파일이 남았어요");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// 바뀌지 않는 7Z·TAR 은 그대로 한 번에 담김 (건너뜀 없음)
    #[test]
    fn sevenz_and_tar_without_change_have_no_skip() {
        for fmt in [Format::SevenZ, Format::TarGz] {
            let dir = std::env::temp_dir().join(format!("hz-changed-none-{}-{fmt:?}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let src = dir.join("src");
            fs::create_dir_all(&src).unwrap();
            fs::write(src.join("a.bin"), pattern(70_000)).unwrap();
            fs::write(src.join("b.txt"), b"bbb").unwrap();
            let opts = CompressOptions { format: fmt, level: Level::Fast, ..Default::default() };
            let out = dir.join(format!("o.{}", fmt.ext()));
            let r = compress(&[src], &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
            assert!(r.locked.is_empty(), "{fmt:?}");
            assert_eq!(listing_names(&out).iter().filter(|n| n.ends_with(".bin") || n.ends_with(".txt")).count(), 2, "{fmt:?}");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn file_that_changes_while_compressing_is_skipped_not_stored_mixed() {
        for len in [200usize, 300_000, 3_000_000] {
            for change in [Change::None, Change::Shrink, Change::Grow, Change::SameSizeNewTime] {
                for threads in [0usize, 1] {
                    for level in [Level::Fast, Level::Normal] {
                        run_case(len, change, threads, level);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod zip_write_inline_tests {
    use super::*;

    #[test]
    fn stored_large_file_is_inline_even_when_libdeflate_oneshot_applies() {
        let big = 48u64 << 20;
        assert!(pdeflate_fits(big));
        assert!(zip_write_inline(false, big, true, true, true), "저장할 큰 파일은 바로 써야 해요");
        assert!(!zip_write_inline(false, big, false, true, true), "압축할 큰 파일은 libdeflate 일꾼으로");
        assert!(zip_write_inline(false, big, false, true, false), "pdeflate 큰 파일은 바로");
        assert!(zip_write_inline(true, 0, false, false, false));
        assert!(!zip_write_inline(false, 256 << 10, false, false, true), "중간 파일은 일꾼");
        assert!(!zip_write_inline(false, 256 << 10, true, false, true), "저장할 중간 파일은 일꾼이 나눠 담음");
        assert!(zip_write_inline(false, 0xFFFF_0000, false, false, true));
    }
}

/// BUG-3: 보안 프로그램(백신)이 막은 파일은 이름과 함께 알리고, 알 수 없는 열기 오류도 어느 파일인지 말한다
#[cfg(test)]
mod av_block_tests {
    use super::*;

    #[test]
    fn antivirus_blocked_file_is_skipped_with_its_name_not_a_generic_error() {
        for code in [225, 226] {
            let e = std::io::Error::from_raw_os_error(code);
            assert!(crate::error::is_av_block(&e));
            let reason = unopenable_reason(&e).expect("백신이 막은 파일은 건너뜀으로 알려야 해요");
            assert_eq!(reason, t!("보안 프로그램(백신)이 막아서 건너뛰었어요. 파일을 확인해 주세요"));
            // 어느 파일인지는 SkipNote 의 경로로 나가고, 건너뜀 목록·종료 코드(일부만 담음)로 알림
            let n = SkipNote::new("report.docx", reason);
            assert_eq!(n.path, "report.docx");
        }
        // 다른 오류는 이 갈래로 오지 않음
        assert!(!crate::error::is_av_block(&std::io::Error::from_raw_os_error(2)));
    }

    #[test]
    fn antivirus_error_text_is_plain_and_has_no_error_number() {
        let s = crate::error::io_plain(&std::io::Error::from_raw_os_error(225));
        assert!(!s.contains("225") && !s.contains("os error"), "{s}");
        assert_eq!(s, t!("보안 프로그램(백신)이 이 파일을 막았어요. 파일을 확인한 뒤 다시 해 주세요"));
        assert_ne!(s, crate::error::io_plain(&std::io::Error::from(std::io::ErrorKind::PermissionDenied)), "일반 권한 오류와 같은 문구면 안 돼요");
    }

    /// 건너뛸 수 없는 열기 오류: 이름 없는 「파일을 읽거나 쓰지 못했어요」가 아니라 어느 파일인지 알려 줌
    #[test]
    fn open_error_that_cannot_be_skipped_names_the_file() {
        let d = std::env::temp_dir().join(format!("hz-av-name-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("plain.txt"), b"x").unwrap();
        // 파일 아래의 경로는 열 수 없음 (NotADirectory: 건너뜀 이유에 없는 종류)
        let bad = d.join("plain.txt").join("child.bin");
        let e = open_for_compress(&bad, "하위/child.bin").err().expect("열리면 안 돼요");
        let s = format!("{e}");
        assert!(s.contains("하위/child.bin") || s.contains("child.bin"), "파일 이름이 없어요: {s}");
        assert!(!s.contains("os error"), "{s}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn named_open_error_keeps_the_file_name_and_the_plain_reason() {
        let e = named_open_error("보고서 (최종).docx", &std::io::Error::from_raw_os_error(225));
        let s = format!("{e}");
        assert!(s.contains("보고서 (최종).docx"), "{s}");
        assert!(!s.contains("225") && !s.contains("os error"), "{s}");
    }
}

/// BUG-1: 따로 고른 같은 이름 파일은 확장자 앞에 번호가 붙고 (readme (2).txt), 폴더는 끝에 붙는다. ZIP·7Z·TAR·파일 추가 모두 같은 길
#[cfg(test)]
mod same_name_inputs_tests {
    use super::*;

    fn make(dir: &Path) -> Vec<PathBuf> {
        let mut v = Vec::new();
        for (sub, file) in [("a", "readme.txt"), ("b", "readme.txt"), ("c", "readme.txt"), ("a", ".env"), ("b", ".env"), ("a", "x.tar.gz"), ("b", "x.tar.gz"), ("a", "noext"), ("b", "noext")] {
            let p = dir.join(sub).join(file);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, format!("{sub}/{file}")).unwrap();
            v.push(p);
        }
        for sub in ["a", "b"] {
            let p = dir.join(sub).join("docs.d");
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join("in.txt"), sub).unwrap();
            v.push(p);
        }
        v
    }

    const WANT: [&str; 11] = ["readme.txt", "readme (2).txt", "readme (3).txt", ".env", ".env (2)", "x.tar.gz", "x (2).tar.gz", "noext", "noext (2)", "docs.d", "docs.d (2)"];

    #[test]
    fn same_named_inputs_keep_their_extension_in_every_format() {
        for fmt in [Format::Zip, Format::SevenZ, Format::Tar, Format::TarGz] {
            let dir = std::env::temp_dir().join(format!("hz-samename-{}-{fmt:?}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let inputs = make(&dir);
            let opts = CompressOptions { format: fmt, level: Level::Fast, keep_compressed: false, ..Default::default() };
            let out = dir.join(format!("o.{}", fmt.ext()));
            compress(&inputs, &out, &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
            let names: Vec<String> = crate::open::open_archive(&out).unwrap().entries.iter().map(|e| e.path.clone()).collect();
            for w in WANT {
                assert!(names.iter().any(|n| n == w), "{fmt:?}: {w} 가 없어요: {names:?}");
            }
            assert!(!names.iter().any(|n| n.contains(".txt (") || n.contains(".gz (") || n.contains(".tar (")), "{fmt:?}: 확장자 뒤에 번호가 붙었어요: {names:?}");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// 「넣기」(이미 있는 ZIP 에 파일 추가)도 같은 이름 만들기를 씀
    #[test]
    fn add_to_zip_keeps_the_extension_of_same_named_files() {
        let dir = std::env::temp_dir().join(format!("hz-samename-add-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let inputs = make(&dir);
        let opts = CompressOptions { format: Format::Zip, keep_compressed: false, ..Default::default() };
        let tmp = crate::tempdir::TempRoot::at(dir.join("tmp"));
        let out = dir.join("o.zip");
        compress(&inputs[3..4], &out, &opts, &Control::new(), &tmp).unwrap();
        let op = crate::modify::Op::Add { inputs: vec![inputs[0].clone(), inputs[1].clone(), inputs[2].clone()], prefix: String::new(), existing: Default::default() };
        crate::modify::modify_archive(&out, &op, None, &opts, &Control::new(), &tmp).unwrap();
        let names: Vec<String> = crate::open::open_archive(&out).unwrap().entries.iter().map(|e| e.path.clone()).collect();
        assert!(names.iter().any(|n| n == "readme.txt") && names.iter().any(|n| n == "readme (2).txt") && names.iter().any(|n| n == "readme (3).txt"), "{names:?}");
        assert!(names.iter().any(|n| n.ends_with(".txt")) && !names.iter().any(|n| n.contains(".txt (")), "{names:?}");
        assert_eq!(names.iter().filter(|n| n.starts_with("readme")).count(), 3, "{names:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}

/// BUG-1 후속: 따로 고른 같은 이름 파일에 번호를 붙였으면 결과에 어느 이름이 어떻게 바뀌었는지 남긴다 (결과 안내·명령줄에서 알림)
#[cfg(test)]
mod renamed_inputs_tests {
    use super::*;

    #[test]
    fn renamed_inputs_are_reported_with_old_and_new_names() {
        let dir = std::env::temp_dir().join(format!("hz-renamed-inputs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for sub in ["a", "b", "c"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
            fs::write(dir.join(sub).join("readme.txt"), sub).unwrap();
        }
        fs::write(dir.join("only.txt"), b"o").unwrap();
        let inputs = vec![dir.join("a/readme.txt"), dir.join("b/readme.txt"), dir.join("only.txt"), dir.join("c/readme.txt")];
        let opts = CompressOptions { format: Format::Zip, level: Level::Fast, ..Default::default() };
        let r = compress(&inputs, &dir.join("o.zip"), &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
        assert_eq!(r.renamed_inputs, vec![("readme.txt".to_string(), "readme (2).txt".to_string()), ("readme.txt".to_string(), "readme (3).txt".to_string())]);
        // 겹친 이름이 없으면 비어 있음
        let r2 = compress(&[dir.join("only.txt")], &dir.join("o2.zip"), &opts, &Control::new(), &crate::tempdir::TempRoot::at(dir.join("tmp"))).unwrap();
        assert!(r2.renamed_inputs.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    /// 안내 문구는 12개 언어 모두 있고, 개수 자리가 남아 있다
    #[test]
    fn rename_notice_exists_in_all_languages() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lang");
        let keys = fs::read_to_string(root.join("_keys.txt")).unwrap();
        let n = keys.lines().position(|l| l.starts_with("이름이 같은 것이 있어 번호를 붙였어요")).expect("열쇠 문구");
        for f in ["_keys.txt", "de.txt", "en.txt", "es.txt", "fr.txt", "id.txt", "ja.txt", "pt.txt", "ru.txt", "vi.txt", "zh-Hans.txt", "zh-Hant.txt"] {
            let t = fs::read_to_string(root.join(f)).unwrap();
            let line = t.lines().nth(n).unwrap_or("");
            assert!(line.contains("{a0}") && line.trim().len() > 3, "{f}: {line}");
        }
    }
}
