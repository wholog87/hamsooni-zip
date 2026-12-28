//! 목차 ZIP: 맨 앞에 무압축 요약 목차(`AI_INDEX.json`), 두 번째에 Deflate 전체 목차(`AI_INDEX_FULL.json`)를 둔 표준 ZIP.
//!
//! - 새 형식이 아니다. 차례도 보통 ZIP 항목이라 어느 프로그램으로 풀어도 같은 파일들이 나온다.
//! - 요약 차례(앞 64KiB 안): 요약(파일 수·크기·종류) + 폴더 색인(폴더마다 파일 수·바이트 구간) + 파일 표
//!   (폴더 번호·이름·크기·압축 크기·방식·데이터 위치·종류). 다 못 실으면 앞쪽만 싣고 `complete:false`.
//! - 전체 차례: 항목마다 경로·크기·방식·종류·MIME·수정 시각(UTC)·SHA-256·로컬 헤더 위치·데이터 위치.
//! - 항목은 폴더별·이름순으로 놓아 한 폴더의 파일이 한 구간에 붙는다. 파일이 든 폴더는 폴더 항목을 따로 두지 않는다.
//! - 시각은 DOS 시각 + UT(초 단위)만 넣는다 (NTFS 시각 칸은 항목마다 72바이트라 뺌).
//! - 파일마다 따로 압축(솔리드 아님): 1MiB 이하 libdeflate 10, 8MiB 이하 통째 11, 그 위는 8MiB 조각 11 을 병렬로 압축해 잇는다.
//! - 나눠 담기는 받지 않는다. 암호는 상세 모드에서 목차 공개(파일만 AES-256, 목차에서 SHA 생략) 또는 목차 비공개(안쪽 목차 ZIP을 AES-256 저장 항목으로 감쌈). 정보 지우기의 시각 옵션이면 시각 칸을 넣지 않는다.
//! - 결과 바이트는 일꾼 수와 상관없이 같다. 차례에는 절대 경로·사용자 이름·만든 시각·파일 내용 미리보기를 넣지 않는다.

mod front;
mod join;
mod password;

pub(super) use password::{rewrite_public, wrap_hidden};
pub use password::{is_hidden_indexed, open_hidden, open_hidden_at, open_hidden_with, HiddenInner, HIDDEN_PAYLOAD_NAME};
pub use front::{read_front_index, FrontIndex};
pub(crate) use front::peek_index_extra;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::{open_for_compress, zip_external_attrs, CompressOptions, Item, Opened};
use crate::error::{Error, Result};
use crate::model::{Control, SkipNote};

/// 색인 항목 이름 (압축 파일 맨 위)
pub const INDEX_NAME: &str = "AI_INDEX.json";
/// 전체 차례 (요약 차례에 다 안 들어갈 때만, 두 번째 항목, Deflate)
pub const FULL_NAME: &str = "AI_INDEX_FULL.json";
/// 요약 차례(로컬 헤더 포함)가 들어가는 앞부분 크기: 처음 이만큼만 받으면 요약을 다 읽음
const HEAD_MAX: u64 = 65_536;
/// 전체 차례 압축 강도 (12 와 크기 차이 0.2% 안, 두 배 빠름)
const LEVEL_INDEX: i32 = 10;

/// 맨 위의 차례 파일 이름인지 (만들 때 이름 겹침 거절·풀 때 빼기·변환 때 빼기)
pub fn is_ai_index_name(name: &str) -> bool {
    name == INDEX_NAME || name == FULL_NAME
}
/// 큰 파일 조각 크기. 이보다 작은 파일은 통째로 압축 (ZIP 최대와 같은 결과 크기)
const CHUNK: usize = 8 << 20;
/// 이 크기까지는 큰 파일도 조각 내지 않고 한 번에 압축. 조각 이음은 libdeflate 사전을 잇지 못해
/// 한 번 압축보다 커질 수 있음 (ZIP 최대 `1ffe835` 과 같은 이유).
const ONESHOT: usize = 64 << 20;
/// 큰 파일에서 10 vs 11을 고를 때 앞부분 샘플 크기
#[cfg(test)]
const LEVEL_SAMPLE: usize = 1 << 20;
/// 이 크기까지는 10 (12 와 크기 차이 0.02%, 1.7배 빠름), 그 위는 11 (큰 글 파일에서 10 보다 0.5% 작음)
const SMALL_MAX: usize = 1 << 20;
const LEVEL_SMALL: i32 = 10;
const LEVEL_BIG: i32 = 11;
/// 한 번에 들고 있는 압축 전 조각 바이트 상한 (메모리)
const WINDOW_BYTES: usize = 192 << 20;
const Z64: u64 = 0xFFFF_FFFF;
const MADE_BY: u16 = (3 << 8) | 63;

struct Entry {
    name: String,
    is_dir: bool,
    size: u64,
    packed: u64,
    crc: u32,
    sha: String,
    method: u16,
    spool_at: u64,
    unix: Option<u32>,
    dos: (u16, u16),
    mode: Option<u32>,
    kind: &'static str,
    offset: u64,
    data: u64,
}

impl Entry {
    /// 차례 항목용: 시각·권한만 같은 빈 항목
    fn clone_meta(&self) -> Entry {
        Entry { name: String::new(), is_dir: false, size: 0, packed: 0, crc: 0, sha: String::new(), method: self.method, spool_at: 0, unix: self.unix, dos: self.dos, mode: self.mode, kind: self.kind, offset: 0, data: 0 }
    }
    fn big(&self) -> bool {
        self.size >= Z64 || self.packed >= Z64
    }
    fn local_extra(&self) -> Vec<u8> {
        let mut e = Vec::new();
        if self.big() {
            e.extend_from_slice(&1u16.to_le_bytes());
            e.extend_from_slice(&16u16.to_le_bytes());
            e.extend_from_slice(&self.size.to_le_bytes());
            e.extend_from_slice(&self.packed.to_le_bytes());
        }
        // 시각 칸(UT)은 중앙 디렉터리에만 (로컬 헤더에는 DOS 시각)
        e
    }
    fn time_extra(&self, e: &mut Vec<u8>) {
        if let Some(u) = self.unix {
            e.extend_from_slice(&0x5455u16.to_le_bytes());
            e.extend_from_slice(&5u16.to_le_bytes());
            e.push(1);
            e.extend_from_slice(&u.to_le_bytes());
        }
    }
    fn local_len(&self) -> u64 {
        30 + self.name.len() as u64 + self.local_extra().len() as u64
    }
    fn flags(&self) -> u16 {
        if self.name.is_ascii() {
            0
        } else {
            0x0800
        }
    }
    fn write_local<W: Write>(&self, w: &mut W) -> std::io::Result<()> {
        let ex = self.local_extra();
        let mut h = Vec::with_capacity(30 + self.name.len() + ex.len());
        h.extend_from_slice(&0x04034b50u32.to_le_bytes());
        h.extend_from_slice(&(if self.big() { 45u16 } else { 20 }).to_le_bytes());
        h.extend_from_slice(&self.flags().to_le_bytes());
        h.extend_from_slice(&self.method.to_le_bytes());
        h.extend_from_slice(&self.dos.0.to_le_bytes());
        h.extend_from_slice(&self.dos.1.to_le_bytes());
        h.extend_from_slice(&self.crc.to_le_bytes());
        let (c, u) = if self.big() { (u32::MAX, u32::MAX) } else { (self.packed as u32, self.size as u32) };
        h.extend_from_slice(&c.to_le_bytes());
        h.extend_from_slice(&u.to_le_bytes());
        h.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        h.extend_from_slice(&(ex.len() as u16).to_le_bytes());
        h.extend_from_slice(self.name.as_bytes());
        h.extend_from_slice(&ex);
        w.write_all(&h)
    }
    fn write_central<W: Write>(&self, w: &mut W) -> std::io::Result<()> {
        let (bu, bc, bo) = (self.size >= Z64, self.packed >= Z64, self.offset >= Z64);
        let mut ex = Vec::new();
        if bu || bc || bo {
            let mut z = Vec::new();
            if bu {
                z.extend_from_slice(&self.size.to_le_bytes());
            }
            if bc {
                z.extend_from_slice(&self.packed.to_le_bytes());
            }
            if bo {
                z.extend_from_slice(&self.offset.to_le_bytes());
            }
            ex.extend_from_slice(&1u16.to_le_bytes());
            ex.extend_from_slice(&(z.len() as u16).to_le_bytes());
            ex.extend_from_slice(&z);
        }
        self.time_extra(&mut ex);
        let attrs = self.mode.map(|m| zip_external_attrs(m, self.is_dir, cfg!(windows))).unwrap_or(if self.is_dir { 0x10 } else { 0 });
        let mut h = Vec::with_capacity(46 + self.name.len() + ex.len());
        h.extend_from_slice(&0x02014b50u32.to_le_bytes());
        h.extend_from_slice(&MADE_BY.to_le_bytes());
        h.extend_from_slice(&(if bu || bc || bo { 45u16 } else { 20 }).to_le_bytes());
        h.extend_from_slice(&self.flags().to_le_bytes());
        h.extend_from_slice(&self.method.to_le_bytes());
        h.extend_from_slice(&self.dos.0.to_le_bytes());
        h.extend_from_slice(&self.dos.1.to_le_bytes());
        h.extend_from_slice(&self.crc.to_le_bytes());
        h.extend_from_slice(&(if bc { u32::MAX } else { self.packed as u32 }).to_le_bytes());
        h.extend_from_slice(&(if bu { u32::MAX } else { self.size as u32 }).to_le_bytes());
        h.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        h.extend_from_slice(&(ex.len() as u16).to_le_bytes());
        h.extend_from_slice(&[0u8; 6]);
        h.extend_from_slice(&attrs.to_le_bytes());
        h.extend_from_slice(&(if bo { u32::MAX } else { self.offset as u32 }).to_le_bytes());
        h.extend_from_slice(self.name.as_bytes());
        h.extend_from_slice(&ex);
        w.write_all(&h)
    }

    fn central_len(&self) -> u64 {
        let (bu, bc, bo) = (self.size >= Z64, self.packed >= Z64, self.offset >= Z64);
        let mut n = 0u64;
        if bu {
            n += 8;
        }
        if bc {
            n += 8;
        }
        if bo {
            n += 8;
        }
        if n > 0 {
            n += 4;
        }
        if self.unix.is_some() {
            n += 9;
        }
        46 + self.name.len() as u64 + n
    }
}

/// 맨 앞 항목이 `AI_INDEX.json` 인 ZIP 인지 (앞 43바이트만 읽음)
pub fn is_ai_zip(path: &Path) -> bool {
    let mut h = [0u8; 30 + INDEX_NAME.len()];
    let ok = File::open(path).and_then(|mut f| f.read_exact(&mut h)).is_ok();
    ok && h[..4] == 0x04034b50u32.to_le_bytes() && u16::from_le_bytes([h[26], h[27]]) as usize == INDEX_NAME.len() && &h[30..] == INDEX_NAME.as_bytes()
}

fn dos_of(t: Option<std::time::SystemTime>) -> (u16, u16) {
    let Some(t) = t else { return (0, (1 << 5) | 1) };
    let s = crate::platform::system_time_to_stamp(t);
    if !(1980..=2107).contains(&s.year) {
        return (0, (1 << 5) | 1);
    }
    let time = ((s.hour as u16) << 11) | ((s.minute as u16) << 5) | ((s.second as u16) / 2);
    let date = ((s.year - 1980) << 9) | ((s.month as u16) << 5) | (s.day as u16);
    (time, date)
}

fn ext_of(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    match base.rfind('.') {
        Some(i) if i > 0 => base[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// 색인의 종류 칸. 이름 끝(확장자)만 보고, 모르면 앞부분이 UTF-8 글이면 text.
fn kind_of(name: &str, head: &[u8]) -> &'static str {
    let k = match ext_of(name).as_str() {
        "rs" | "c" | "h" | "cpp" | "hpp" | "cs" | "py" | "js" | "ts" | "tsx" | "jsx" | "go" | "java" | "kt" | "swift" | "rb" | "php" | "sh" | "ps1" | "bat"
        | "cmd" | "sql" | "lua" | "toml" | "yaml" | "yml" | "ini" | "cfg" | "html" | "htm" | "css" | "scss" | "xml" | "vue" | "svelte" => "code",
        "md" | "txt" | "rst" | "adoc" | "tex" | "log" | "csv" | "tsv" | "srt" | "vtt" | "resw" | "po" => "text",
        "json" | "jsonl" | "ndjson" | "geojson" => "json",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "avif" | "svg" | "ico" => "image",
        "mp4" | "mkv" | "mov" | "webm" | "avi" => "video",
        "mp3" | "aac" | "m4a" | "ogg" | "opus" | "flac" | "wav" => "audio",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "hwp" | "hwpx" | "odt" | "ods" | "odp" | "epub" | "rtf" => "document",
        "zip" | "7z" | "rar" | "gz" | "tgz" | "xz" | "zst" | "bz2" | "tar" | "cab" | "iso" => "archive",
        "exe" | "dll" | "so" | "dylib" | "msi" | "sys" | "o" | "a" | "lib" => "program",
        "safetensors" | "gguf" | "onnx" | "pt" | "bin" | "npy" | "npz" | "parquet" | "arrow" => "data",
        _ => "",
    };
    if !k.is_empty() {
        k
    } else if !head.is_empty() && !head.contains(&0) && std::str::from_utf8(head).map(|_| true).unwrap_or_else(|e| e.valid_up_to() + 4 > head.len()) {
        "text"
    } else {
        "binary"
    }
}

/// 색인의 mime 칸 (IANA 이름). 확장자로 정하고, 모르면 종류로.
fn mime_of(name: &str, kind: &str) -> &'static str {
    match ext_of(name).as_str() {
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "tsv" => "text/tab-separated-values",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "xml" => "application/xml",
        "json" | "geojson" => "application/json",
        "jsonl" | "ndjson" => "application/x-ndjson",
        "js" => "text/javascript",
        "ts" | "tsx" => "text/x-typescript",
        "py" => "text/x-python",
        "rs" => "text/x-rust",
        "c" | "h" => "text/x-c",
        "cpp" | "hpp" => "text/x-c++",
        "java" => "text/x-java",
        "go" => "text/x-go",
        "sh" => "text/x-shellscript",
        "toml" => "application/toml",
        "yaml" | "yml" => "application/yaml",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "avif" => "image/avif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "7z" => "application/x-7z-compressed",
        "zst" => "application/zstd",
        "parquet" => "application/vnd.apache.parquet",
        _ => match kind {
            "text" => "text/plain",
            "code" => "text/plain",
            "json" => "application/json",
            _ => "application/octet-stream",
        },
    }
}

fn hex(b: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(b.len() * 2);
    for &x in b {
        s.push(D[(x >> 4) as usize] as char);
        s.push(D[(x & 0x0f) as usize] as char);
    }
    s
}

pub(super) fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn iso_utc(t: i64) -> String {
    let days = t.div_euclid(86400);
    let secs = t.rem_euclid(86400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs / 60 % 60, secs % 60)
}

fn summary_json(es: &[Entry], dirs: u64) -> String {
    let (mut n, mut size, mut packed) = (0u64, 0u64, 0u64);
    let mut kinds: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for f in es.iter().filter(|e| !e.is_dir) {
        n += 1;
        size += f.size;
        packed += f.packed;
        let k = kinds.entry(f.kind).or_default();
        k.0 += 1;
        k.1 += f.size;
    }
    let kinds = kinds.iter().map(|(k, (c, b))| format!("{}:{{\"files\":{c},\"size\":{b}}}", json_str(k))).collect::<Vec<_>>().join(",");
    format!("\"summary\":{{\"files\":{n},\"dirs\":{dirs},\"size\":{size},\"packed\":{packed},\"kinds\":{{{kinds}}}}}")
}

/// 폴더 경로 (끝 '/' 포함, 맨 위는 "")
fn dir_of(name: &str) -> &str {
    if name.ends_with('/') {
        return name;
    }
    name.rfind('/').map(|i| &name[..=i]).unwrap_or("")
}

/// ZIP 안 순서: 폴더별로 모아 이름순 (폴더 항목이 그 폴더 파일들 바로 앞). 폴더 하나의 파일들이 한 덩어리로 붙는다.
fn order_key(e: &Entry) -> (&[u8], &[u8]) {
    let d = dir_of(&e.name);
    (d.as_bytes(), &e.name.as_bytes()[d.len()..])
}

/// 요약 차례의 폴더 색인: [경로, 바로 아래 파일 수, 그 파일들 크기 합, 첫 로컬 헤더, 마지막 데이터 끝].
/// 정렬 덕분에 한 폴더의 파일은 [from, to) 한 구간에 이어져 있어 Range 한 번으로 통째로 받을 수 있다.
struct DirRow {
    path: String,
    /// 이 폴더 파일들의 종류 (요약 차례의 kinds 번호로 적음)
    kinds: std::collections::BTreeSet<&'static str>,
    files: u64,
    size: u64,
    from: u64,
    to: u64,
}

fn dir_rows(es: &[Entry]) -> Vec<DirRow> {
    let mut v: Vec<DirRow> = Vec::new();
    for e in es {
        let d = dir_of(&e.name);
        if v.last().map(|r| r.path.as_str()) != Some(d) {
            v.push(DirRow { path: d.to_string(), kinds: Default::default(), files: 0, size: 0, from: e.offset, to: e.offset });
        }
        let r = v.last_mut().expect("pushed");
        if !e.is_dir {
            if r.files == 0 {
                r.from = e.offset;
            }
            r.files += 1;
            r.size += e.size;
            r.kinds.insert(e.kind);
            r.to = e.data + e.packed;
        }
    }
    v
}

fn kind_list(es: &[Entry]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = es.iter().filter(|e| !e.is_dir).map(|e| e.kind).collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn head_dir_json(d: &DirRow, kinds: &[&str]) -> String {
    let ks: Vec<String> = d.kinds.iter().map(|k| kinds.iter().position(|x| x == k).unwrap_or(0).to_string()).collect();
    format!("[{},{},{},{},{},[{}]]", json_str(&d.path), d.files, d.size, d.from, d.to, ks.join(","))
}

fn head_row_json(e: &Entry, dir: usize, kinds: &[&str]) -> String {
    let k = kinds.iter().position(|x| *x == e.kind).unwrap_or(0);
    format!("[{dir},{},{},{},{},{k}]", json_str(&e.name[dir_of(&e.name).len()..]), e.size, e.packed, e.data)
}

const SHA_HEX: usize = 32;

/// 목차 JSON에 필요할 때만 붙는 칸. 기본값은 예전과 같은 바이트(메모·공개 여부 없음, SHA 유지).
#[derive(Clone, Debug)]
struct IndexExtra {
    memo: String,
    visibility: Option<&'static str>,
    with_sha: bool,
}

impl Default for IndexExtra {
    fn default() -> Self {
        Self { memo: String::new(), visibility: None, with_sha: true }
    }
}

impl IndexExtra {
    fn from_opts(opts: &CompressOptions) -> Self {
        let memo = opts.ai_memo.chars().take(super::AI_MEMO_MAX).collect();
        let visibility = match opts.ai_index_access {
            super::AiIndexAccess::Open => None,
            super::AiIndexAccess::Public => Some("public"),
            super::AiIndexAccess::Hidden => Some("hidden"),
        };
        let with_sha = opts.ai_index_access != super::AiIndexAccess::Public;
        Self { memo, visibility, with_sha }
    }
}

fn extra_json(extra: &IndexExtra) -> String {
    let mut s = String::new();
    if !extra.memo.is_empty() {
        s.push_str(&format!("\"memo\":{},", json_str(&extra.memo)));
    }
    if let Some(v) = extra.visibility {
        s.push_str(&format!("\"visibility\":\"{v}\","));
    }
    s
}

/// 맨 앞 요약 차례 (무압축, 앞 64KiB 안). 표 형태: 폴더 색인 `dirs` + 파일 표 `rows`(폴더 번호·이름만, 경로 앞부분은 폴더 표와 공유).
/// 파일이 너무 많으면 `rows` 에 `rows_step` 번째마다 한 줄씩(정렬된 표의 이정표)만 싣는다: 찾는 이름이 이정표 i 와 i+1 사이면
/// [rows[i].data, rows[i+1].data) 한 번만 받아 로컬 헤더를 차례로 읽으면 된다. 폴더 표가 넘치면 앞쪽 `dirs_n` 폴더만, 파일 줄은 없이.
fn render_head(es: &[Entry], dirs: &[DirRow], dirs_n: usize, rows_n: usize, full: Option<&Entry>, extra: &IndexExtra) -> String {
    let kinds = kind_list(es);
    let files = es.iter().filter(|e| !e.is_dir).count();
    let rows_n = if dirs_n < dirs.len() { 0 } else { rows_n.min(files) };
    let step = if rows_n == 0 { 0 } else { files.div_ceil(rows_n) };
    let complete = dirs_n == dirs.len() && step == 1;
    let embed = full.is_none() && complete;
    let mut s = String::with_capacity(HEAD_MAX as usize);
    s.push_str("{\"format\":\"ai-zip-index\",\"version\":3,");
    s.push_str(&extra_json(extra));
    s.push_str(&summary_json(es, (es.len() - files) as u64));
    s.push(',');
    let here = if step == 0 { 0 } else { files.div_ceil(step) };
    s.push_str(&format!("\"complete\":{complete},\"dirs_here\":{dirs_n},\"dirs_total\":{},\"rows_here\":{here},\"rows_step\":{step},\"rows_total\":{files},", dirs.len()));
    if let Some(full) = full {
        s.push_str(&format!("\"full\":{{\"path\":\"{FULL_NAME}\",\"size\":{},\"packed\":{},\"method\":8,\"offset\":{},\"data\":{}}},", full.size, full.packed, full.offset, full.data));
    } else {
        s.push_str("\"full\":null,");
    }
    s.push_str(&format!("\"kinds\":[{}],", kinds.iter().map(|k| json_str(k)).collect::<Vec<_>>().join(",")));
    let mimes = if embed { mime_list(es) } else { Vec::new() };
    let time = embed && es.iter().any(|e| e.unix.is_some());
    if embed {
        s.push_str(&format!("\"mimes\":[{}],", mimes.iter().map(|c| json_str(c)).collect::<Vec<_>>().join(",")));
        let sha_col = if extra.with_sha { ",\"sha256_128\"" } else { "" };
        if time {
            s.push_str(&format!("\"row_cols\":[\"dir\",\"name\",\"size\",\"packed\",\"data\",\"kind\",\"offset\",\"mime\",\"mtime\"{sha_col}],"));
        } else {
            s.push_str(&format!("\"row_cols\":[\"dir\",\"name\",\"size\",\"packed\",\"data\",\"kind\",\"offset\",\"mime\"{sha_col}],"));
        }
    }
    s.push_str("\"dirs\":[");
    s.push_str(&dirs[..dirs_n].iter().map(|d| head_dir_json(d, &kinds)).collect::<Vec<_>>().join(","));
    s.push_str("],\"rows\":[");

    let mut di = 0usize;
    let mut out = Vec::with_capacity(here);
    if step > 0 {
        for e in es.iter().filter(|e| !e.is_dir).step_by(step) {
            let d = dir_of(&e.name);
            while di < dirs.len() && dirs[di].path != d {
                di += 1;
            }
            if embed {
                out.push(head_row_embed(e, di, &kinds, &mimes, time, extra.with_sha));
            } else {
                out.push(head_row_json(e, di, &kinds));
            }
        }
    }
    s.push_str(&out.join(","));
    s.push_str("]}");
    s
}

fn mime_list(es: &[Entry]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = es.iter().filter(|e| !e.is_dir).map(|e| mime_of(&e.name, e.kind)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn head_row_embed(e: &Entry, dir: usize, kinds: &[&str], mimes: &[&str], time: bool, with_sha: bool) -> String {
    let mut s = head_row_json(e, dir, kinds);
    s.pop(); // trailing ]
    let m = mimes.iter().position(|x| *x == mime_of(&e.name, e.kind)).unwrap_or(0);
    s.push_str(&format!(",{},{m}", e.offset));
    if time {
        match e.unix {
            Some(u) => s.push_str(&format!(",\"{}\"", iso_utc(i64::from(u)))),
            None => s.push_str(",null"),
        }
    }
    if with_sha {
        let sha = &e.sha[..SHA_HEX.min(e.sha.len())];
        s.push_str(&format!(",\"{sha}\"]"));
    } else {
        s.push(']');
    }
    s
}

/// 해시는 SHA-256 의 앞 128비트(32자리)만 싣는다 (우연한 겹침은 사실상 없음, 크기는 절반)

/// 전체 차례 (두 번째 항목, Deflate): 파일마다 한 줄, 요약 차례의 `rows` 와 같은 순서.
/// 요약 차례가 완전하면 거기 없는 칸(위치·MIME·시각·해시)만, 아니면 모든 칸을 싣는다.
fn render_full(es: &[Entry], complete: bool, extra: &IndexExtra) -> String {
    let files: Vec<&Entry> = es.iter().filter(|e| !e.is_dir).collect();
    let mut mimes: Vec<&str> = files.iter().map(|e| mime_of(&e.name, e.kind)).collect();
    mimes.sort_unstable();
    mimes.dedup();
    let time = files.iter().any(|e| e.unix.is_some());
    let mut cols: Vec<&str> = if complete { vec![] } else { vec!["path", "size", "packed", "method", "data", "kind"] };
    cols.extend(["offset", "mime"]);
    if time {
        cols.push("mtime");
    }
    if extra.with_sha {
        cols.push("sha256_128");
    }
    let mut s = String::with_capacity(256 + files.len() * 120);
    s.push_str("{\"format\":\"ai-zip-index-full\",\"version\":3,");
    s.push_str(&format!("\"columns\":[{}],", cols.iter().map(|c| json_str(c)).collect::<Vec<_>>().join(",")));
    s.push_str(&format!("\"mimes\":[{}],", mimes.iter().map(|c| json_str(c)).collect::<Vec<_>>().join(",")));
    s.push_str("\"rows\":[");
    let rows: Vec<String> = files
        .iter()
        .map(|e| {
            let mut r = String::from("[");
            if !complete {
                r.push_str(&format!("{},{},{},{},{},{},", json_str(&e.name), e.size, e.packed, e.method, e.data, json_str(e.kind)));
            }
            let m = mimes.iter().position(|x| *x == mime_of(&e.name, e.kind)).unwrap_or(0);
            r.push_str(&format!("{},{m},", e.offset));
            if time {
                match e.unix {
                    Some(u) => r.push_str(&format!("\"{}\",", iso_utc(i64::from(u)))),
                    None => r.push_str("null,"),
                }
            }
            if extra.with_sha {
                r.push_str(&format!("\"{}\"]", &e.sha[..SHA_HEX.min(e.sha.len())]));
            } else {
                if r.ends_with(',') {
                    r.pop();
                }
                r.push(']');
            }
            r
        })
        .collect();
    s.push_str(&rows.join(","));
    s.push_str("],\"empty_dirs\":[");
    s.push_str(&es.iter().filter(|e| e.is_dir).map(|e| format!("[{},{}]", json_str(&e.name), e.offset)).collect::<Vec<_>>().join(","));
    s.push_str("]}");
    s
}

/// 전체 차례를 정확히 `target` 바이트(압축 뒤)로 만든다. 모자라면 필요한 최소 길이를 `Err` 로.
/// libdeflate 흐름의 BFINAL 을 지우고, 끝에 공백이 든 마지막 저장 블록을 붙여 길이를 맞춘다 (JSON 끝 공백은 뜻이 없음).
fn fit_deflate(json: &str, target: u64) -> Result<std::result::Result<(Vec<u8>, Vec<u8>), u64>> {
    let body = json.trim_end();
    let mut c = crate::libdeflatezip::compress_raw(body.as_bytes(), LEVEL_INDEX)?;
    let info = join::clear_bfinal(&mut c).map_err(|e| Error::Format(e.0))?;
    let head = (info.bit_len + 3).div_ceil(8);
    let need = head + 4 + 1;
    if target < need || target - need > 60_000 {
        return Ok(Err(need));
    }
    let m = (target - head - 4) as usize;
    let mut pad = " ".repeat(m - 1);
    pad.push('\n');
    let mut pk = join::BitPacker::new();
    pk.append_stream_bits(&c, info.bit_len).map_err(|e| Error::Format(e.0))?;
    pk.write_bits(1, 1);
    pk.write_bits(0, 2);
    let used = (info.bit_len + 3) % 8;
    if used != 0 {
        pk.write_bits(0, (8 - used) as u32);
    }
    pk.write_bits(m as u64, 16);
    pk.write_bits(u64::from(!(m as u16)), 16);
    for b in pad.bytes() {
        pk.write_bits(u64::from(b), 8);
    }
    let mut full = body.as_bytes().to_vec();
    full.extend_from_slice(pad.as_bytes());
    Ok(Ok((full, pk.finish())))
}

/// 색인을 정확히 `target` 바이트로 만든다(무압축). 모자라면 필요한 최소 길이를 `Err` 로.
/// 끝을 공백으로 채워 길이를 맞춘다 (JSON 끝 공백은 뜻이 없음). 오프셋 자릿수가 바뀌어도 몇 번이면 맞는다.
fn fit_index(json: &str, target: u64) -> std::result::Result<Vec<u8>, u64> {
    let body = json.trim_end();
    let need = body.len() as u64 + 1;
    if target < need || target - need > 4096 {
        return Err(need);
    }
    let mut v = Vec::with_capacity(target as usize);
    v.extend_from_slice(body.as_bytes());
    v.resize(target as usize - 1, b' ');
    v.push(b'\n');
    Ok(v)
}

/// 일 하나: 작은 파일 통째(일꾼이 읽기·CRC·해시·압축까지) 또는 큰 파일의 8MiB 조각(본 줄이 읽음)
struct Unit {
    entry: usize,
    data: Vec<u8>,
    level: i32,
    whole: bool,
    last: bool,
    /// 통째 일: 일꾼이 읽을 파일과 이름·읽기 한도·이미 압축된 파일이면 그대로 담기를 볼지(판별도 일꾼이 함)
    file: Option<(File, String, u64, bool)>,
    /// 메모리 셈용 크기 (조각이면 조각 길이, 통째면 연 때 크기)
    bytes: usize,
}

fn window_full(units: &[Unit], window: usize) -> bool {
    units.len() >= window || units.iter().map(|u| u.bytes).sum::<usize>() >= WINDOW_BYTES
}

/// 일꾼이 끝낸 일: 압축 결과 (+ 통째 일이면 원본·CRC·해시·종류)
struct Done {
    out: Vec<u8>,
    whole: Option<WholeInfo>,
}

struct WholeInfo {
    raw: Vec<u8>,
    store: bool,
    crc: u32,
    sha: String,
    kind: &'static str,
}

thread_local! {
    /// 일꾼마다 강도별 압축기를 다시 쓴다 (작은 파일 수천 개에서 만들기·지우기 비용이 큼)
    static COMP: std::cell::RefCell<Vec<(i32, libdeflater::Compressor)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn deflate(data: &[u8], level: i32) -> Result<Vec<u8>> {
    COMP.with(|c| {
        let mut c = c.borrow_mut();
        let i = match c.iter().position(|(l, _)| *l == level) {
            Some(i) => i,
            None => {
                let lvl = libdeflater::CompressionLvl::new(level).map_err(|e| Error::Format(format!("libdeflate 강도: {e:?}")))?;
                c.push((level, libdeflater::Compressor::new(lvl)));
                c.len() - 1
            }
        };
        let comp = &mut c[i].1;
        let mut out = vec![0u8; comp.deflate_compress_bound(data.len())];
        let n = comp.deflate_compress(data, &mut out).map_err(|e| Error::Format(format!("libdeflate: {e:?}")))?;
        out.truncate(n);
        Ok(out)
    })
}

/// 8–64MiB 글 파일은 조각 내지 않고 한 번에 압축해도 크기가 커지지 않았음(md·jsonl·txt 계열).
/// 로그는 어떤 파일은 8MiB 조각 이음이 한 번 압축보다 작아, 이쪽에는 쓰지 않음.
fn oneshot_large(name: &str, size: u64) -> bool {
    if size < CHUNK as u64 || size > ONESHOT as u64 {
        return false;
    }
    matches!(
        ext_of(name).as_str(),
        "md" | "txt" | "csv" | "tsv" | "json" | "jsonl" | "ndjson" | "geojson" | "rst" | "adoc"
    )
}

/// 앞 1MiB만 10과 11로 압축해, 11이 실제로 더 작을 때만 11. (측정·시험용. 로그에서는 샘플이 전체를 못 맞춰 제품 경로에는 아직 쓰지 않음.)
#[cfg(test)]
fn level_for_large(data: &[u8]) -> Result<i32> {
    if data.len() <= SMALL_MAX {
        return Ok(LEVEL_SMALL);
    }
    let n = data.len().min(LEVEL_SAMPLE);
    let a = deflate(&data[..n], LEVEL_SMALL)?;
    let b = deflate(&data[..n], LEVEL_BIG)?;
    Ok(if b.len() < a.len() { LEVEL_BIG } else { LEVEL_SMALL })
}

/// 통째 일: 읽고(한도 안), CRC·SHA-256을 한 번에 재고, 크기에 맞는 강도로 압축
fn do_whole(f: &mut File, name: &str, limit: u64, keep: bool, ctl: &Control) -> Result<Done> {
    // 이미 압축된 파일인지 판별도 일꾼이 한다
    let store = keep && crate::storeguess::should_store_reader(f, name, limit.saturating_sub(1 << 20));
    let cap = f.metadata().ok().map(|m| m.len() as usize).unwrap_or(0).min(usize::try_from(limit).unwrap_or(usize::MAX));
    let mut raw = Vec::with_capacity(cap);
    let mut crc = crc32fast::Hasher::new();
    let mut sha = Sha256::new();
    let mut buf = [0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if raw.len() as u64 + n as u64 > limit {
            return Err(Error::Format(crate::t!("'{a0}' 읽는 중 파일이 계속 커져요", a0 = name)));
        }
        crc.update(&buf[..n]);
        sha.update(&buf[..n]);
        raw.extend_from_slice(&buf[..n]);
    }
    ctl.add_done(raw.len() as u64);
    let level = if raw.len() <= SMALL_MAX { LEVEL_SMALL } else { LEVEL_BIG };
    let out = if raw.is_empty() || store { Vec::new() } else { deflate(&raw, level)? };
    let info = WholeInfo { crc: crc.finalize(), sha: hex(&sha.finalize()), store, kind: kind_of(name, &raw[..raw.len().min(4096)]), raw };
    Ok(Done { out, whole: Some(info) })
}

/// 지금 쓰는 큰 파일의 조각 잇기 상태
struct Open {
    entry: usize,
    packer: join::BitPacker,
    raw: u64,
}

/// 압축 결과를 차례가 정해질 때까지 모아 두는 곳. 한도(메모리 예산)까지는 메모리, 넘으면 임시 파일로 옮김
/// (사진처럼 그대로 담는 자료에서 임시 파일 쓰기·읽기 한 번씩을 줄인다)
struct Spool {
    w: BufWriter<File>,
    mem: Option<Vec<u8>>,
    limit: usize,
    at: u64,
}

impl Spool {
    fn put(&mut self, b: &[u8]) -> Result<()> {
        match self.mem.as_mut() {
            Some(m) if m.len() + b.len() <= self.limit => m.extend_from_slice(b),
            Some(_) => {
                let m = self.mem.take().unwrap_or_default();
                self.w.write_all(&m)?;
                self.w.write_all(b)?;
            }
            None => self.w.write_all(b)?,
        }
        self.at += b.len() as u64;
        Ok(())
    }
}

/// 일꾼 수: 자료 합(파일 32개 이상이면 큰 작업 상한)으로 정한다
fn threads_for(opts: &CompressOptions, total_bytes: u64, files: u64) -> usize {
    if !opts.fast {
        1
    } else if opts.threads > 0 {
        opts.threads
    } else {
        let bytes = if files >= 32 { total_bytes.max(crate::zippar::BIG_JOB_BYTES) } else { total_bytes };
        crate::workers::zip_threads(crate::zippar::default_threads_for(bytes).max(1)).max(1)
    }
}

fn compress_window(units: &mut [Unit], threads: usize, ctl: &Control) -> Vec<Result<Done>> {
    let n = units.len();
    let cells: Vec<std::sync::Mutex<&mut Unit>> = units.iter_mut().map(std::sync::Mutex::new).collect();
    let slots: Vec<std::sync::Mutex<Option<Result<Done>>>> = (0..n).map(|_| std::sync::Mutex::new(None)).collect();
    // 큰 일부터 나눠 준다 (가장 큰 파일이 늦게 시작해 혼자 끝까지 도는 일을 줄임). 결과 자리는 원래 순서 그대로
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(cells[i].lock().map(|u| u.bytes).unwrap_or(0)), i));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || loop {
        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if k >= n || ctl.is_cancelled() {
            return;
        }
        let i = order[k];
        let mut u = cells[i].lock().unwrap_or_else(|e| e.into_inner());
        let r = match u.file.as_mut() {
            Some((f, name, limit, keep)) => {
                let (name, limit, keep) = (name.clone(), *limit, *keep);
                do_whole(f, &name, limit, keep, ctl)
            }
            None => deflate(&u.data, u.level).map(|out| Done { out, whole: None }),
        };
        *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
    };
    if threads <= 1 || n <= 1 {
        work();
    } else {
        std::thread::scope(|s| {
            if crate::workers::spawn_scoped(s, threads.min(n), &work) == 0 {
                work();
            }
        });
    }
    slots.into_iter().map(|s| s.into_inner().unwrap_or_else(|e| e.into_inner()).unwrap_or(Err(Error::Cancelled))).collect()
}

/// 압축이 1% 도 못 줄였으면 저장으로 (푸는 쪽이 빠르고, 색인의 범위를 그대로 쓰면 됨)
fn worth(packed: u64, size: u64) -> bool {
    packed.saturating_mul(100) < size.saturating_mul(99)
}


/// 그대로 담을 파일을 읽어 메모리에 올린다 (창 압축과 겹칠 때).
fn read_for_store(
    f: &mut File,
    name: &str,
    limit: u64,
    buf: &mut [u8],
    crc: &mut crc32fast::Hasher,
    sha: &mut Sha256,
    head: &mut Vec<u8>,
    read: &mut u64,
    ctl: &Control,
) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    loop {
        ctl.check()?;
        let n = f.read(buf)?;
        if n == 0 {
            break;
        }
        *read += n as u64;
        if *read > limit {
            return Err(Error::Format(crate::t!("'{a0}' 읽는 중 파일이 계속 커져요", a0 = name)));
        }
        if head.len() < 4096 {
            head.extend_from_slice(&buf[..n.min(4096 - head.len())]);
        }
        crc.update(&buf[..n]);
        sha.update(&buf[..n]);
        raw.extend_from_slice(&buf[..n]);
        ctl.add_done(n as u64);
    }
    Ok(raw)
}

/// 그대로 담을 파일을 메모리에 올릴 최대 크기. 이보다 크면 창을 먼저 붙인 뒤 흘려 담는다.
const OVERLAP_STORE: u64 = 64 << 20;

/// 창 하나만큼 압축한 결과를 차례대로 임시 파일에 붙인다
fn flush_window(units: &mut Vec<Unit>, es: &mut [Entry], open: &mut Option<Open>, spool: &mut Spool, kept: &mut u64, threads: usize, ctl: &Control) -> Result<Vec<usize>> {
    let outs = compress_window(units, threads, ctl);
    ctl.check()?;
    write_window(units, outs, es, open, spool, kept)
}

/// 이미 압축해 둔 창을 임시 파일에 붙인다
fn write_window(units: &mut Vec<Unit>, outs: Vec<Result<Done>>, es: &mut [Entry], open: &mut Option<Open>, spool: &mut Spool, kept: &mut u64) -> Result<Vec<usize>> {
    let mut redo = Vec::new();
    for (u, done) in units.drain(..).zip(outs) {
        let Done { mut out, whole } = done?;
        let e = &mut es[u.entry];
        if u.whole {
            let mut store = false;
            // 일꾼이 읽은 파일이면 크기·CRC·해시·종류도 여기서 (본 줄이 읽은 조각이면 이미 채워 둠)
            let raw = match whole {
                Some(w) => {
                    store = w.store;
                    *kept += u64::from(store);
                    e.size = w.raw.len() as u64;
                    e.crc = w.crc;
                    e.sha = w.sha;
                    e.kind = w.kind;
                    w.raw
                }
                None => u.data,
            };
            e.spool_at = spool.at;
            if !store && worth(out.len() as u64, raw.len() as u64) {
                e.method = 8;
                e.packed = out.len() as u64;
                spool.put(&out)?;
            } else {
                e.method = 0;
                e.packed = raw.len() as u64;
                spool.put(&raw)?;
            }
            continue;
        }
        if open.as_ref().map(|o| o.entry) != Some(u.entry) {
            e.spool_at = spool.at;
            *open = Some(Open { entry: u.entry, packer: join::BitPacker::new(), raw: 0 });
        }
        let o = open.as_mut().ok_or(Error::Cancelled)?;
        o.raw += u.data.len() as u64;
        let info = if u.last { join::walk_stream(&out) } else { join::clear_bfinal(&mut out) }.map_err(|e| Error::Format(e.0))?;
        o.packer.append_stream_bits(&out, info.bit_len).map_err(|e| Error::Format(e.0))?;
        let bytes = o.packer.drain();
        spool.put(&bytes)?;
        if u.last {
            let o = open.take().ok_or(Error::Cancelled)?;
            let raw = o.raw;
            spool.put(&o.packer.finish())?;
            let e = &mut es[u.entry];
            e.method = 8;
            e.packed = spool.at - e.spool_at;
            if !worth(e.packed, raw) {
                redo.push(u.entry);
            }
        }
    }
    Ok(redo)
}

/// 압축 파일을 `part` 에 쓴다. 돌려주는 값은 (파일 수, 폴더 수, 이름 대체 수=0, 그대로 담은 수, 색인 때문에 보통 ZIP보다 큼)
pub(super) fn write(items: &[Item], part: &Path, opts: &CompressOptions, ctl: &Control, locked: &mut Vec<SkipNote>) -> Result<(u64, u64, u64, u64, bool)> {
    if let Some(i) = items.iter().find(|i| is_ai_index_name(&i.name)) {
        return Err(Error::Format(crate::t!("맨 위에 '{a0}' 파일이 있어 목차 ZIP을 만들 수 없어요. 이름을 바꿔 주세요", a0 = i.name.as_str())));
    }
    let files = items.iter().filter(|i| !i.is_dir).count() as u64;
    let threads = threads_for(opts, items.iter().filter(|i| !i.is_dir).map(|i| i.size).sum(), files);
    let window = (threads * 32).max(32).min(512);
    let spool_path = part.with_extension("spool");
    let spool_file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&spool_path)?;
    let res = (|| -> Result<(u64, u64, u64, u64, bool)> {
        let limit = usize::try_from(crate::zippar::mem_budget()).unwrap_or(usize::MAX);
        let mut spool = Spool { w: BufWriter::with_capacity(1 << 20, spool_file.try_clone()?), mem: Some(Vec::new()), limit, at: 0 };
        let mut es: Vec<Entry> = Vec::with_capacity(items.len());
        let mut handles: Vec<Option<std::path::PathBuf>> = Vec::with_capacity(items.len());
        let mut units: Vec<Unit> = Vec::new();
        let mut open: Option<Open> = None;
        let mut redo: Vec<usize> = Vec::new();
        let mut kept = 0u64;
        let mut buf = vec![0u8; 64 << 10];
        let no_time = opts.clean_info.time;
        for it in items {
            ctl.check()?;
            let mut name = it.name.clone();
            if it.is_dir && !name.ends_with('/') {
                name.push('/');
            }
            let unix = it.modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).and_then(|d| u32::try_from(d.as_secs()).ok()).filter(|_| !no_time);
            let e = Entry { name, is_dir: it.is_dir, size: 0, packed: 0, crc: 0, sha: String::new(), method: 0, spool_at: spool.at, unix, dos: dos_of(it.modified), mode: it.mode, kind: "dir", offset: 0, data: 0 };
            if it.is_dir {
                es.push(e);
                handles.push(None);
                continue;
            }
            let (mut f, size_at_open) = match open_for_compress(&it.abs, &it.name)? {
                Opened::Skip(n) => {
                    ctl.add_done(it.size);
                    locked.push(n);
                    continue;
                }
                Opened::File(f, md) => (f, if md.is_file() { md.len() } else { it.size }),
            };
            let idx = es.len();
            let limit = size_at_open.saturating_add(1 << 20);
            let mut crc = crc32fast::Hasher::new();
            let mut sha = Sha256::new();
            let mut read = 0u64;
            let mut head: Vec<u8> = Vec::new();
            if size_at_open < CHUNK as u64 || oneshot_large(&it.name, size_at_open) {
                // 작은 파일은 통째. 8–64MiB 글 파일(md·jsonl 등)도 통째: 조각 이음보다 작거나 같았고,
                // 로그는 어떤 파일은 조각이 더 작아 통째로 바꾸지 않음.
                es.push(e);
                handles.push(Some(it.abs.clone()));
                units.push(Unit { entry: idx, data: Vec::new(), level: 0, whole: true, last: true, file: Some((f, it.name.clone(), limit, opts.keep_compressed)), bytes: size_at_open as usize });
                if window_full(&units, window) {
                    redo.extend(flush_window(&mut units, &mut es, &mut open, &mut spool, &mut kept, threads, ctl)?);
                }
                continue;
            }
            let store = opts.keep_compressed && crate::storeguess::should_store_reader(&mut f, &it.name, size_at_open);
            if store {
                // 그대로 담기. 앞에 압축 일이 있고 파일이 너무 크지 않으면, 읽는 동안 창을 같이 돌린다.
                es.push(e);
                handles.push(Some(it.abs.clone()));
                let overlap = !units.is_empty() && size_at_open > 0 && size_at_open <= OVERLAP_STORE;
                if overlap {
                    let mut pending = std::mem::take(&mut units);
                    let (raw, outs) = std::thread::scope(|s| -> Result<(Vec<u8>, Vec<Result<Done>>)> {
                        let h = s.spawn(|| compress_window(&mut pending, threads, ctl));
                        let raw = read_for_store(&mut f, &it.name, limit, &mut buf, &mut crc, &mut sha, &mut head, &mut read, ctl)?;
                        let outs = h.join().unwrap_or_else(|p| std::panic::resume_unwind(p));
                        Ok((raw, outs))
                    })?;
                    ctl.check()?;
                    redo.extend(write_window(&mut pending, outs, &mut es, &mut open, &mut spool, &mut kept)?);
                    let e = &mut es[idx];
                    e.spool_at = spool.at;
                    e.method = 0;
                    e.packed = read;
                    spool.put(&raw)?;
                    kept += 1;
                } else {
                    redo.extend(flush_window(&mut units, &mut es, &mut open, &mut spool, &mut kept, threads, ctl)?);
                    let e = &mut es[idx];
                    e.spool_at = spool.at;
                    loop {
                        let n = f.read(&mut buf)?;
                        if n == 0 {
                            break;
                        }
                        read += n as u64;
                        if read > limit {
                            return Err(Error::Format(crate::t!("'{a0}' 읽는 중 파일이 계속 커져요", a0 = it.name.as_str())));
                        }
                        if head.len() < 4096 {
                            head.extend_from_slice(&buf[..n.min(4096 - head.len())]);
                        }
                        crc.update(&buf[..n]);
                        sha.update(&buf[..n]);
                        spool.put(&buf[..n])?;
                        ctl.add_done(n as u64);
                    }
                    e.method = 0;
                    e.packed = read;
                    kept += 1;
                }
            } else {
                // 8MiB 씩 읽는다. 다음 조각을 읽어 봐야 지금 조각이 마지막인지 안다
                let mut cur: Vec<u8> = read_chunk(&mut f, &mut buf)?;
                let mut first = true;
                es.push(e);
                handles.push(Some(it.abs.clone()));
                loop {
                    ctl.check()?;
                    read += cur.len() as u64;
                    if read > limit {
                        return Err(Error::Format(crate::t!("'{a0}' 읽는 중 파일이 계속 커져요", a0 = it.name.as_str())));
                    }
                    if head.len() < 4096 {
                        head.extend_from_slice(&cur[..cur.len().min(4096 - head.len())]);
                    }
                    crc.update(&cur);
                    sha.update(&cur);
                    ctl.add_done(cur.len() as u64);
                    let next = if cur.len() == CHUNK { read_chunk(&mut f, &mut buf)? } else { Vec::new() };
                    let last = next.is_empty();
                    if first && last {
                        if cur.is_empty() {
                            es[idx].spool_at = spool.at;
                            es[idx].method = 0;
                        } else {
                            let level = if cur.len() <= SMALL_MAX { LEVEL_SMALL } else { LEVEL_BIG };
                            let bytes = cur.len();
                            units.push(Unit { entry: idx, data: cur, level, whole: true, last: true, file: None, bytes });
                        }
                        break;
                    }
                    let bytes = cur.len();
                    units.push(Unit { entry: idx, data: cur, level: LEVEL_BIG, whole: false, last, file: None, bytes });
                    if window_full(&units, window) {
                        redo.extend(flush_window(&mut units, &mut es, &mut open, &mut spool, &mut kept, threads, ctl)?);
                    }
                    if last {
                        break;
                    }
                    cur = next;
                    first = false;
                }
            }
            let e = &mut es[idx];
            e.size = read;
            e.crc = crc.finalize();
            e.sha = hex(&sha.finalize());
            e.kind = kind_of(&e.name, &head);
            if window_full(&units, window) {
                redo.extend(flush_window(&mut units, &mut es, &mut open, &mut spool, &mut kept, threads, ctl)?);
            }
        }
        redo.extend(flush_window(&mut units, &mut es, &mut open, &mut spool, &mut kept, threads, ctl)?);
        // 조각으로 압축했는데 거의 안 줄었으면 원본을 다시 읽어 저장으로 (같은 내용인지 CRC 로 확인)
        for i in redo {
            let path = handles[i].clone().ok_or(Error::Cancelled)?;
            let mut f = super::open_shared(&path)?;
            let at = spool.at;
            let mut crc = crc32fast::Hasher::new();
            let mut n_all = 0u64;
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 || n_all >= es[i].size {
                    break;
                }
                let n = n.min((es[i].size - n_all) as usize);
                crc.update(&buf[..n]);
                spool.put(&buf[..n])?;
                n_all += n as u64;
            }
            if n_all != es[i].size || crc.finalize() != es[i].crc {
                return Err(Error::Format(crate::t!("'{a0}' 읽는 중 파일이 바뀌었어요", a0 = es[i].name.as_str())));
            }
            es[i].spool_at = at;
            es[i].packed = n_all;
            es[i].method = 0;
            kept += 1;
        }
        spool.w.flush()?;
        let mem = spool.mem.take();
        drop(spool);
        ctl.check()?;
        let files = es.iter().filter(|e| !e.is_dir).count() as u64;
        let dirs = es.len() as u64 - files;
        // 빈 폴더만 폴더 항목으로 남긴다 (파일이 든 폴더는 풀 때 저절로 생김). 그리고 폴더별·이름순으로.
        let implied: std::collections::HashSet<String> = es.iter().flat_map(|e| {
            let n = e.name.trim_end_matches('/');
            n.match_indices('/').map(|(i, _)| n[..=i].to_string()).collect::<Vec<_>>()
        }).collect();
        es.retain(|e| !e.is_dir || !implied.contains(&e.name));
        es.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        let extra = IndexExtra::from_opts(opts);
        let bigger = assemble(&mut es, part, &spool_file, mem.as_deref(), ctl, &extra)?;
        Ok((files, dirs, 0, kept, bigger))
    })();
    drop(spool_file);
    let _ = std::fs::remove_file(&spool_path);
    res
}

fn read_chunk(f: &mut File, buf: &mut [u8]) -> Result<Vec<u8>> {
    let mut v = Vec::with_capacity(CHUNK);
    while v.len() < CHUNK {
        let want = (CHUNK - v.len()).min(buf.len());
        let n = f.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        v.extend_from_slice(&buf[..n]);
    }
    Ok(v)
}

fn layout(es: &mut [Entry], start: u64) -> u64 {
    let mut off = start;
    for e in es.iter_mut() {
        e.offset = off;
        e.data = off + e.local_len();
        off = e.data + e.packed;
    }
    off
}

fn eocd_len(n: u64, cd_start: u64, cd_size: u64) -> u64 {
    if n >= 0xFFFF || cd_start >= Z64 || cd_size >= Z64 {
        56 + 20 + 22
    } else {
        22
    }
}

fn planned_size(ix: &Entry, fx: Option<&Entry>, es: &[Entry]) -> u64 {
    let mut pos = ix.local_len() + ix.packed;
    if let Some(f) = fx {
        pos += f.local_len() + f.packed;
    }
    for e in es {
        pos += e.local_len() + e.packed;
    }
    let cd_start = pos;
    let mut cd = ix.central_len();
    if let Some(f) = fx {
        cd += f.central_len();
    }
    for e in es {
        cd += e.central_len();
    }
    let n = es.len() as u64 + 1 + u64::from(fx.is_some());
    pos + cd + eocd_len(n, cd_start, cd)
}

fn planned_bare(es: &[Entry]) -> u64 {
    let mut pos = 0u64;
    let mut cd = 0u64;
    for e in es {
        pos += e.local_len() + e.packed;
        cd += e.central_len();
    }
    pos + cd + eocd_len(es.len() as u64, pos, cd)
}

/// 작은 묶음: 해시·위치를 요약 차례에 넣고 두 번째 차례를 생략
fn try_embed(ix: &mut Entry, es: &mut [Entry], budget: u64, hdr: u64, extra: &IndexExtra) -> Option<Vec<u8>> {
    let files_n = es.iter().filter(|e| !e.is_dir).count();
    let dirs_n = dir_rows(es).len();
    let mut h_len = 0u64;
    for _ in 0..16 {
        layout(es, hdr + h_len);
        let dirs = dir_rows(es);
        match fit_index(&render_head(es, &dirs, dirs_n, files_n, None, extra), h_len) {
            Ok(v) if v.len() as u64 <= budget => {
                ix.size = v.len() as u64;
                ix.packed = v.len() as u64;
                ix.crc = crc32fast::hash(&v);
                return Some(v);
            }
            Err(need) if need <= budget => h_len = need,
            _ => return None,
        }
    }
    None
}

/// 색인 → 항목들 → 중앙 디렉터리 → (ZIP64) → 끝 레코드
fn assemble(es: &mut [Entry], part: &Path, spool: &File, mem: Option<&[u8]>, ctl: &Control, extra: &IndexExtra) -> Result<bool> {
    let newest = es.iter().filter_map(|e| e.unix).max();
    let newest_dos = es.iter().map(|e| e.dos).max_by_key(|d| (d.1, d.0)).unwrap_or((0, (1 << 5) | 1));
    let mut ix = Entry { name: INDEX_NAME.into(), is_dir: false, size: 0, packed: 0, crc: 0, sha: String::new(), method: 0, spool_at: 0, unix: newest, dos: newest_dos, mode: Some(0o644), kind: "json", offset: 0, data: 0 };
    let mut fx = Entry { name: FULL_NAME.into(), method: 8, ..ix.clone_meta() };
    let hdr = ix.local_len();
    ix.data = hdr;
    let budget = HEAD_MAX - hdr;
    // 요약 차례에 실을 폴더·파일 줄 수: 머리말 + 한 줄씩 더해 앞 64KiB 안에 (위치 자릿수가 늘 여유 1KiB)
    let (mut dirs_n, mut rows_n) = {
        layout(es, 0);
        let dirs = dir_rows(es);
        let kinds = kind_list(es);
        let mut used = render_head(es, &dirs, 0, 0, Some(&fx), extra).len() as u64 + 256;
        let mut dn = 0;
        for d in &dirs {
            let l = head_dir_json(d, &kinds).len() as u64 + 2;
            if used + l > budget {
                break;
            }
            used += l;
            dn += 1;
        }
        let mut rn = 0;
        let mut di = 0;
        for e in es.iter().filter(|e| !e.is_dir) {
            while di < dirs.len() && dirs[di].path != dir_of(&e.name) {
                di += 1;
            }
            let l = head_row_json(e, di, &kinds).len() as u64 + 2 + 1;
            if di >= dn || used + l > budget {
                break;
            }
            used += l;
            rn += 1;
        }
        (dn, if dn < dirs.len() { 0 } else { rn })
    };
    // 위치 자릿수 때문에 차례 길이와 위치가 서로 얽힌다. 전체 차례 압축(비쌈)은 보통 두 번으로 끝나게:
    // 1) 요약 차례가 다 찬다고 보고 전체 차례를 한 번 압축해 길이를 잡고, 2) 요약 차례 길이는 압축 없이 맞춘 뒤 확인.
    let files_n = es.iter().filter(|e| !e.is_dir).count();
    let (mut h_len, mut f_len) = (budget, 0u64);
    {
        fx.offset = hdr + h_len;
        fx.data = fx.offset + fx.local_len();
        layout(es, fx.data);
        let complete = dirs_n == dir_rows(es).len() && rows_n == files_n;
        if let Err(need) = fit_deflate(&render_full(es, complete, extra), 0)? {
            f_len = need;
            fx.packed = f_len;
            fx.size = render_full(es, complete, extra).len() as u64;
        }
        for _ in 0..8 {
            fx.offset = hdr + h_len;
            fx.data = fx.offset + fx.local_len();
            layout(es, fx.data + f_len);
            let dirs = dir_rows(es);
            match fit_index(&render_head(es, &dirs, dirs_n, rows_n, Some(&fx), extra), 0) {
                Err(need) if need != h_len && need <= budget => h_len = need,
                _ => break,
            }
        }
    }
    let mut done = None;
    for _ in 0..32 {
        fx.offset = hdr + h_len;
        fx.data = fx.offset + fx.local_len();
        layout(es, fx.data + f_len);
        let complete = dirs_n == dir_rows(es).len() && rows_n == files_n;
        let full_raw = match fit_deflate(&render_full(es, complete, extra), f_len)? {
            Ok((raw, payload)) => {
                fx.size = raw.len() as u64;
                fx.packed = payload.len() as u64;
                fx.crc = crc32fast::hash(&raw);
                payload
            }
            Err(need) => {
                f_len = need;
                continue;
            }
        };
        let dirs = dir_rows(es);
        match fit_index(&render_head(es, &dirs, dirs_n, rows_n, Some(&fx), extra), h_len) {
            Ok(v) if v.len() as u64 <= budget => {
                done = Some((v, full_raw));
                break;
            }
            Err(need) if need <= budget => h_len = need,
            _ => {
                // 앞 64KiB 를 넘으면 줄 수를 줄여 다시
                if rows_n > 0 {
                    rows_n = rows_n * 9 / 10;
                } else {
                    dirs_n = dirs_n * 9 / 10;
                }
                h_len = 0;
            }
        }
    }
    let (mut raw, mut full_payload) = done.ok_or_else(|| Error::Format("AI_INDEX".into()))?;
    ix.size = raw.len() as u64;
    ix.packed = raw.len() as u64;
    ix.crc = crc32fast::hash(&raw);
    let complete = dirs_n == dir_rows(es).len() && rows_n == files_n;
    let mut with_full = true;
    if complete {
        let saved: Vec<(u64, u64)> = es.iter().map(|e| (e.offset, e.data)).collect();
        let size_full = planned_size(&ix, Some(&fx), es);
        if let Some(raw2) = try_embed(&mut ix, es, budget, hdr, extra) {
            if planned_size(&ix, None, es) < size_full {
                raw = raw2;
                full_payload.clear();
                with_full = false;
            } else {
                for (e, (o, d)) in es.iter_mut().zip(saved) {
                    e.offset = o;
                    e.data = d;
                }
                ix.size = raw.len() as u64;
                ix.packed = raw.len() as u64;
                ix.crc = crc32fast::hash(&raw);
            }
        }
    }
    let ai_sz = planned_size(&ix, if with_full { Some(&fx) } else { None }, es);
    let bare = planned_bare(es);
    // 작은 묶음에서만 (보통 ZIP 자리 16KiB 미만): 큰 자료는 색인보다 압축이 더 줄어 보통 ZIP보다 작음
    let bigger = ai_sz > bare && bare < 16 * 1024;
    let mut w = BufWriter::with_capacity(1 << 20, File::create(part)?);
    ix.write_local(&mut w)?;
    w.write_all(&raw)?;
    let mut pos = hdr + raw.len() as u64;
    if with_full {
        debug_assert_eq!(pos, fx.offset);
        fx.write_local(&mut w)?;
        w.write_all(&full_payload)?;
        pos = fx.data + full_payload.len() as u64;
    }
    let mut sp = spool.try_clone()?;
    for e in es.iter() {
        ctl.check()?;
        debug_assert_eq!(pos, e.offset);
        e.write_local(&mut w)?;
        let n = if let Some(m) = mem {
            let seg = m.get(e.spool_at as usize..(e.spool_at + e.packed) as usize).ok_or_else(|| Error::Format("AI ZIP spool".into()))?;
            w.write_all(seg)?;
            seg.len() as u64
        } else {
            sp.seek(SeekFrom::Start(e.spool_at))?;
            std::io::copy(&mut (&mut sp).take(e.packed), &mut w)?
        };
        if n != e.packed {
            return Err(Error::Format("AI ZIP spool".into()));
        }
        pos = e.data + e.packed;
    }
    let cd_start = pos;
    let mut cd = Vec::new();
    ix.write_central(&mut cd)?;
    if with_full {
        fx.write_central(&mut cd)?;
    }
    for e in es.iter() {
        e.write_central(&mut cd)?;
    }
    w.write_all(&cd)?;
    let cd_size = cd.len() as u64;
    let n = es.len() as u64 + 1 + u64::from(with_full);
    let z64 = n >= 0xFFFF || cd_start >= Z64 || cd_size >= Z64;
    let mut t = Vec::new();
    if z64 {
        let eocd64 = cd_start + cd_size;
        t.extend_from_slice(&0x06064b50u32.to_le_bytes());
        t.extend_from_slice(&44u64.to_le_bytes());
        t.extend_from_slice(&MADE_BY.to_le_bytes());
        t.extend_from_slice(&45u16.to_le_bytes());
        t.extend_from_slice(&[0u8; 8]);
        t.extend_from_slice(&n.to_le_bytes());
        t.extend_from_slice(&n.to_le_bytes());
        t.extend_from_slice(&cd_size.to_le_bytes());
        t.extend_from_slice(&cd_start.to_le_bytes());
        t.extend_from_slice(&0x07064b50u32.to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
        t.extend_from_slice(&eocd64.to_le_bytes());
        t.extend_from_slice(&1u32.to_le_bytes());
    }
    let n16 = if z64 { 0xFFFF } else { n as u16 };
    t.extend_from_slice(&0x06054b50u32.to_le_bytes());
    t.extend_from_slice(&[0u8; 4]);
    t.extend_from_slice(&n16.to_le_bytes());
    t.extend_from_slice(&n16.to_le_bytes());
    t.extend_from_slice(&(if z64 { u32::MAX } else { cd_size as u32 }).to_le_bytes());
    t.extend_from_slice(&(if z64 { u32::MAX } else { cd_start as u32 }).to_le_bytes());
    t.extend_from_slice(&0u16.to_le_bytes());
    w.write_all(&t)?;
    w.flush()?;
    Ok(bigger)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_and_kind() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_796_000_000), "2026-11-30T00:53:20Z");
        assert_eq!(kind_of("a/b.RS", b""), "code");
        assert_eq!(kind_of("x", b"hello"), "text");
        assert_eq!(kind_of("x", b"\0\x01"), "binary");
    }

    #[test]
    fn hex_is_lower_fixed_width() {
        assert_eq!(hex(&[0x00, 0x0f, 0x10, 0xff]), "000f10ff");
        assert_eq!(hex(&[]), "");
    }

    #[test]
    fn fit_index_hits_target_exactly() {
        let j = "{\"a\":1}\n";
        let need = fit_index(j, 0).unwrap_err();
        for extra in [0u64, 1, 7, 300] {
            let raw = fit_index(j, need + extra).unwrap();
            assert_eq!(raw.len() as u64, need + extra);
            assert!(raw.starts_with(b"{\"a\":1}") && raw.ends_with(b"\n"));
            assert!(std::str::from_utf8(&raw).unwrap().trim_end().ends_with('}'));
        }
    }

    #[test]
    fn fit_deflate_hits_target_and_inflates() {
        let j = format!("{{\"rows\":[{}]}}\n", (0..500).map(|i| format!("[{i},\"a{i}\"]")).collect::<Vec<_>>().join(","));
        let Err(need) = fit_deflate(&j, 0).unwrap() else { panic!("0 바이트에 맞으면 안 됨") };
        for extra in [0u64, 1, 9, 1000] {
            let (raw, payload) = fit_deflate(&j, need + extra).unwrap().unwrap();
            assert_eq!(payload.len() as u64, need + extra);
            let mut out = vec![0u8; raw.len()];
            let n = libdeflater::Decompressor::new().deflate_decompress(&payload, &mut out).unwrap();
            assert_eq!(&out[..n], &raw[..]);
            assert!(raw.starts_with(j.trim_end().as_bytes()));
        }
    }

    #[test]
    fn mime_from_name_and_kind() {
        assert_eq!(mime_of("a/B.JPG", "image"), "image/jpeg");
        assert_eq!(mime_of("x.rs", "code"), "text/x-rust");
        assert_eq!(mime_of("noext", "text"), "text/plain");
        assert_eq!(mime_of("noext", "binary"), "application/octet-stream");
    }

    #[test]
    fn index_json_has_no_decorative_newlines() {
        let e = Entry {
            name: "d/a.txt".into(),
            is_dir: false,
            size: 3,
            packed: 3,
            crc: 0,
            sha: "ab".repeat(16),
            method: 0,
            spool_at: 0,
            unix: Some(0),
            dos: (0, 0),
            mode: None,
            kind: "text",
            offset: 100,
            data: 130,
        };
        let es = [e];
        let dirs = dir_rows(&es);
        let h = render_head(&es, &dirs, dirs.len(), 1, None, &IndexExtra::default());
        assert!(!h.contains('\n'), "{h}");
        assert!(h.starts_with('{') && h.ends_with('}'));
        assert!(h.contains("\"full\":null") && h.contains("sha256_128"));
        let f = render_full(&es, true, &IndexExtra::default());
        assert!(!f.contains('\n'), "{f}");
        assert!(f.starts_with('{') && f.ends_with('}'));
    }

    #[test]
    fn oneshot_large_is_only_for_mid_text() {
        assert!(!oneshot_large("a.log", (16 << 20) as u64));
        assert!(!oneshot_large("a.md", (4 << 20) as u64));
        assert!(!oneshot_large("a.md", (80 << 20) as u64));
        assert!(oneshot_large("notes.MD", (16 << 20) as u64));
        assert!(oneshot_large("x.jsonl", (10 << 20) as u64));
        assert!(!oneshot_large("clip.mp4", (16 << 20) as u64));
    }

    #[test]
    fn level_for_large_is_10_at_or_below_small_max() {
        assert_eq!(level_for_large(&[1; 16]).unwrap(), LEVEL_SMALL);
        assert_eq!(level_for_large(&vec![b'a'; SMALL_MAX]).unwrap(), LEVEL_SMALL);
    }

    #[test]
    fn level_for_large_picks_11_only_when_sample_is_smaller() {
        let mut d = vec![0u8; LEVEL_SAMPLE + 64];
        for (i, b) in d.iter_mut().enumerate() {
            *b = (i.wrapping_mul(1_000_003) % 251) as u8;
        }
        let a = deflate(&d[..LEVEL_SAMPLE], LEVEL_SMALL).unwrap();
        let b = deflate(&d[..LEVEL_SAMPLE], LEVEL_BIG).unwrap();
        let got = level_for_large(&d).unwrap();
        if b.len() < a.len() {
            assert_eq!(got, LEVEL_BIG);
        } else {
            assert_eq!(got, LEVEL_SMALL);
        }
        // 앞이 같으면 뒤가 달라도 결정은 같음
        d.extend_from_slice(&[7; 1024]);
        assert_eq!(level_for_large(&d).unwrap(), got);
    }
}
