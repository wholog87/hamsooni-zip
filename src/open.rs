//! 압축 파일 열기 + 목록 (ZIP / 7Z / RAR / TAR 계열 / 단일 압축 / ISO). 목록만 읽고 내용은 풀지 않는다.

use crate::t;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::model::{ArchiveKind, Comp, Control, EntryInfo, EntryKind, IndexStatus, SalvageHealth, Stamp};
use crate::secret::Secret;
use crate::source::{discover_parts, MultiReader, Parts, SplitStyle};

pub struct ArchiveListing {
    /// 사용자가 연 파일 (분할이면 그중 하나)
    pub path: PathBuf,
    pub parts: Parts,
    pub kind: ArchiveKind,
    /// 모든 조각 크기의 합
    pub file_len: u64,
    pub entries: Vec<EntryInfo>,
    /// 목록을 읽을 때 쓴 암호 (암호화된 헤더). 메모리에만 있고 버려질 때 지워짐.
    pub password: Option<Secret>,
    /// 겹쳐 담긴 형식(RPM·DEB·DMG·VHD…)을 열 때 꺼낸 임시 파일 보관자. 버려지면 임시 폴더가 지워진다.
    pub hold: Vec<std::sync::Arc<crate::tempdir::TempRun>>,
    /// ZIP 이름 중 UTF-8 표시 없이 옛 방식 글자로 적힌 것이 있음 (화면에 '이름 글자' 고르기를 보여 줌)
    pub legacy_names: bool,
    /// ZIP 이름에 실제로 쓴 글자 ('자동'이면 고른 결과)
    pub names_used: crate::zipname::NameEncoding,
    /// 이어 붙인 ZIP: 보이는 ZIP 앞에 다른 압축 파일이 있음
    pub hidden_before: bool,
    /// 비공개 목차 ZIP의 안쪽 ZIP을 파일 구간에서 바로 읽는 보기 (전체 적재·임시 파일 없음)
    pub inner_zip: Option<crate::compress::HiddenInner>,
    /// 목차·바깥 검사값 상태. 일반 열기는 Ok.
    pub index_status: crate::model::IndexStatus,
    /// 머리말을 훑어 검사값까지 확인한 목록이면 true. 멀쩡한 파일 열기에서는 false.
    pub salvage: bool,
    /// 살림 훑기에서 찾은 항목(오프셋·검사 결과). 일반 열기는 None.
    pub salvage_items: Option<Vec<crate::zipsalvage::SalvageItem>>,
    /// ZIP: 여러 항목이 같은 데이터 자리를 가리키거나 데이터 범위가 겹침 (겹침 폭탄). 목록은 보여 주고, 풀기·검사·미리보기·고치기는 멈춤
    pub zip_overlap: bool,
    /// tgz/txz 바깥 끝 검사값이 틀림. 목록·풀기는 그대로 두고 경고만 한다.
    pub outer_trailer_bad: bool,
    /// tar/tgz 등이 중간에 끊겨, 여기까지 읽은 항목만 있는 목록
    pub stream_cut: bool,
    /// 고치기·살림 훑기가 항목 한도에 걸려 나머지를 보지 못함
    pub entry_cap_hit: bool,
}

pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

fn is_tar_header(b: &[u8]) -> bool {
    if b.len() < 512 || b[0] == 0 {
        return false;
    }
    // 체크섬: 148..156 필드를 공백으로 보고 합산
    let field = &b[148..156];
    let txt: String = field.iter().take_while(|c| **c != 0).map(|c| *c as char).collect();
    let txt = txt.trim();
    let Ok(stored) = u32::from_str_radix(txt.trim_end_matches([' ', '\0']), 8) else { return false };
    let mut sum = 0u32;
    for (i, c) in b[..512].iter().enumerate() {
        sum += if (148..156).contains(&i) { 32 } else { *c as u32 };
    }
    sum == stored
}

/// 파일이 하나도 없는 tar (끝 표시인 0 블록만, `tar -cf x.tar -T /dev/null`): 빈 압축 파일로 알려 준다
fn is_empty_tar(b: &[u8]) -> bool {
    b.len() >= 512 && b.iter().all(|&c| c == 0)
}

fn read_head(parts: &Parts, n: usize) -> Result<Vec<u8>> {
    let mut f = File::open(parts.first())?;
    let mut v = vec![0u8; n];
    let mut got = 0;
    while got < n {
        let r = f.read(&mut v[got..])?;
        if r == 0 {
            break;
        }
        got += r;
    }
    v.truncate(got);
    Ok(v)
}

fn comp_of(m: &[u8], ext: &str) -> Option<Comp> {
    if m.starts_with(&[0x1f, 0x9d]) {
        Some(Comp::Z)
    } else if m.starts_with(b"LZIP") {
        Some(Comp::Lzip)
    } else if m.starts_with(&[0x04, 0x22, 0x4D, 0x18]) || m.starts_with(&[0x02, 0x21, 0x4C, 0x18]) {
        // 0x184D2204 = lz4 틀, 0x184C2102 = 옛(legacy) lz4 틀 (lz4 -l)
        Some(Comp::Lz4)
    } else if matches!(ext, "lzma" | "tlz" | "tlzma") && crate::streamcodec::looks_like_lzma_alone(m) {
        Some(Comp::Lzma)
    } else if m.starts_with(&[0x1f, 0x8b]) {
        Some(Comp::Gz)
    } else if m.starts_with(b"BZh") {
        Some(Comp::Bz2)
    } else if m.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0]) {
        Some(Comp::Xz)
    } else if m.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        Some(Comp::Zst)
    } else {
        None
    }
}

/// zstd·lz4 앞에 '건너뛰는 틀'(skippable frame, 0x184D2A5?)이 붙은 파일 (pzstd 결과물 등)
/// 틀을 건너뛴 다음 진짜 틀의 서명으로 판단. 머리 안에서 끝을 못 보면 확장자로.
fn comp_after_skippable(head: &[u8], ext: &str) -> Option<Comp> {
    let skippable = |b: &[u8]| b.len() >= 8 && b[0] & 0xF0 == 0x50 && b[1..4] == [0x2A, 0x4D, 0x18];
    if !skippable(head) {
        return None;
    }
    let mut pos = 0usize;
    for _ in 0..64 {
        let b = head.get(pos..)?;
        if !skippable(b) {
            break;
        }
        let size = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
        pos = pos.checked_add(8)?.checked_add(size)?;
        if pos + 4 > head.len() {
            return match ext {
                "zst" | "zstd" | "tzst" => Some(Comp::Zst),
                "lz4" | "tlz4" => Some(Comp::Lz4),
                _ => None,
            };
        }
    }
    let b = head.get(pos..pos + 4)?;
    if b == [0x28, 0xB5, 0x2F, 0xFD] {
        Some(Comp::Zst)
    } else if b == [0x04, 0x22, 0x4D, 0x18] {
        Some(Comp::Lz4)
    } else {
        None
    }
}

fn detect_parts(parts: &Parts) -> Result<ArchiveKind> {
    let head = read_head(parts, 1024)?;
    let m = &head[..head.len().min(8)];
    // 자동 풀기(SFX) exe: 앞의 프로그램은 무시하고 뒤에 붙은 ZIP 으로 취급
    if m.starts_with(b"MZ") && crate::sfx::find_payload(parts.first()).is_some() {
        return Ok(ArchiveKind::Zip);
    }
    if m.starts_with(b"PK\x03\x04") || m.starts_with(b"PK\x05\x06") || m.starts_with(b"PK\x07\x08") {
        return Ok(ArchiveKind::Zip);
    }
    if m.starts_with(&[b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C]) {
        return Ok(ArchiveKind::SevenZ);
    }
    if m.starts_with(b"Rar!\x1a\x07") {
        return Ok(ArchiveKind::Rar);
    }
    let ext = parts.first().extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if let Some(c) = comp_of(&head[..head.len().min(13)], &ext).or_else(|| comp_after_skippable(&head, &ext)) {
        // 안쪽이 tar 인지 맨 앞 512바이트만 풀어 확인
        let mut dec = crate::tarfmt::decoder(parts, c)?;
        let mut buf = vec![0u8; 512];
        let mut got = 0;
        let mut probe_err = false;
        while got < 512 {
            match dec.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => {
                    probe_err = true;
                    break;
                }
            }
        }
        buf.truncate(got);
        let tar_name = matches!(ext.as_str(), "tgz" | "tbz2" | "tbz" | "txz" | "tzst" | "tlz" | "taz") || parts.first().file_stem().is_some_and(|s| s.to_string_lossy().to_ascii_lowercase().ends_with(".tar"));
        // 이름이 tar 계열인데 앞부분을 하나도 못 풀고 오류가 났으면(한 블록 안에서 끊긴 zst 등) 단일 압축 파일로 조용히 열지 않고
        // tar 로 열어 끊김 경고나 오류로 알린다
        let cut_before_head = tar_name && probe_err && got == 0;
        return Ok(if is_tar_header(&buf) || tar_name && is_empty_tar(&buf) || cut_before_head { ArchiveKind::Tar(c) } else { ArchiveKind::Single(c) });
    }
    if is_tar_header(&head) || ext == "tar" && is_empty_tar(&head) {
        return Ok(ArchiveKind::Tar(Comp::None));
    }
    // ISO9660: 섹터 16(32768)의 "CD001"
    if let Ok(mut f) = File::open(parts.first()) {
        let mut sig = [0u8; 5];
        if f.seek(SeekFrom::Start(0x8001)).is_ok() && f.read_exact(&mut sig).is_ok() && &sig == b"CD001" {
            // UDF(DVD/블루레이/하이브리드)이면 UDF 쪽 파일이 더 많은지 비교해 고른다 (ISO9660 쪽은 안내 파일만 있는 경우가 흔함)
            if has_udf(&mut f) {
                let native = crate::iso::list(parts).map(|v| v.iter().filter(|e| e.kind == EntryKind::File).count()).unwrap_or(0);
                let udf = crate::engine::list_for(parts, "Udf", None).map(|v| v.iter().filter(|e| e.kind == EntryKind::File).count()).unwrap_or(0);
                if udf > native {
                    return Ok(ArchiveKind::Engine("Udf"));
                }
            }
            return Ok(ArchiveKind::Iso);
        }
    }
    // 7-Zip 엔진: 서명 → 확장자 순으로 인식 (CAB/LZH/ARJ/WIM/CPIO/RPM/DEB/XAR/DMG/MSI/CHM/VHD/디스크 이미지 …)
    if let Some(n) = crate::engine::sniff(parts).and_then(|f| crate::engine::static_name(&f)) {
        return Ok(ArchiveKind::Engine(n));
    }
    // 자기압축 exe (RAR / 7z): 앞의 실행 파일 뒤에 붙은 서명을 찾는다
    if head.starts_with(b"MZ") || head.starts_with(b"\x7fELF") {
        if crate::engine::find_7z_sig(parts).is_some() {
            return Ok(ArchiveKind::Engine("7z-sfx"));
        }
        if rar_sfx_near_start(parts) {
            return Ok(ArchiveKind::Rar);
        }
    }
    // 앞에 데이터가 붙은 자기압축 ZIP(SFX) 등: 끝의 중앙 디렉터리 표식(PK\x05\x06)을 찾아 ZIP 으로 처리
    if known_unsupported_magic(&head) {
        Err(Error::Unsupported(t!("지원하지 않는 압축 형식이에요").into()))
    } else if ext == "zip" || zip_eocd_near_end(parts) {
        Ok(ArchiveKind::Zip)
    } else if known_unsupported_ext(&ext) {
        Err(Error::Unsupported(t!("지원하지 않는 압축 형식이에요").into()))
    } else {
        Err(Error::Unsupported(t!("압축 파일이 아니에요").into()))
    }
}

/// 매직으로 알 수 있는, 열지 않는 압축 형식
fn known_unsupported_magic(head: &[u8]) -> bool {
    if head.starts_with(&[0x45, 0x47, 0x47, 0x41]) {
        return true;
    }
    if head.starts_with(&[0x41, 0x4C, 0x5A, 0x01]) {
        return true;
    }
    if head.len() >= 14 && &head[7..14] == b"**ACE**" {
        return true;
    }
    if head.starts_with(&[0xFD, 0xC4, 0xA7, 0xDC]) || head.starts_with(b"ZOO ") {
        return true;
    }
    if head.windows(5).any(|w| w == b"\x1aZOO ") {
        return true;
    }
    if head.starts_with(b"SIT!") || head.starts_with(b"StuffIt") {
        return true;
    }
    if head.starts_with(&[0x41, 0x72, 0x43, 0x01]) {
        return true;
    }
    false
}

/// 확장자로 알 수 있는, 열지 않는 압축 형식
fn known_unsupported_ext(ext: &str) -> bool {
    let egg: String = [101u8, 103, 103].into_iter().map(char::from).collect();
    let alz: String = [97u8, 108, 122].into_iter().map(char::from).collect();
    if ext == egg || ext == alz || ext == "ace" || ext == "zoo" || ext == "sit" || ext == "sitx" {
        return true;
    }
    // ACE 이어진 조각 (.c00, .c01 …)
    ext.len() > 1 && ext.as_bytes()[0] == b'c' && ext.as_bytes()[1..].iter().all(u8::is_ascii_digit)
}

/// 앞부분 4MB 안에 RAR 서명(RAR4 `Rar!\x1a\x07\x00` / RAR5 `Rar!\x1a\x07\x01\x00`)이 있는지
fn rar_sfx_near_start(parts: &Parts) -> bool {
    let Ok(f) = File::open(parts.first()) else { return false };
    let mut b = Vec::new();
    if std::io::Read::take(f, 4 << 20).read_to_end(&mut b).is_err() {
        return false;
    }
    b.windows(8).any(|w| w.starts_with(b"Rar!\x1a\x07\x00") || w == b"Rar!\x1a\x07\x01\x00")
}

/// 볼륨 인식 영역(섹터 16~)에 UDF 표식 "BEA01" 이 있는지
fn has_udf(f: &mut File) -> bool {
    let mut sig = [0u8; 5];
    for sector in 16u64..40 {
        if f.seek(SeekFrom::Start(sector * 2048 + 1)).is_err() || f.read_exact(&mut sig).is_err() {
            return false;
        }
        if &sig == b"BEA01" {
            return true;
        }
    }
    false
}

/// 파일 끝 64KB+22B 안에 ZIP 끝 레코드(EOCD)가 있는지 (앞에 실행 파일 등이 붙은 자기압축 ZIP 판별용)
fn zip_eocd_near_end(parts: &Parts) -> bool {
    let Ok(mut f) = File::open(parts.first()) else { return false };
    let Ok(len) = f.seek(SeekFrom::End(0)) else { return false };
    let n = len.min(65535 + 22);
    if f.seek(SeekFrom::Start(len - n)).is_err() {
        return false;
    }
    let mut b = vec![0u8; n as usize];
    if f.read_exact(&mut b).is_err() {
        return false;
    }
    b.windows(4).rposition(|w| w == b"PK\x05\x06").is_some_and(|i| i + 22 <= b.len())
}

/// 확장자가 아니라 파일 머리(매직 넘버)로 형식을 판별한다.
pub fn detect_kind(path: &Path) -> Result<ArchiveKind> {
    detect_parts(&discover_parts(path))
}

/// 압축 파일로 쓰이는 확장자 (이름 다듬기·읽지 못한 압축 파일 알림에 씀)
const ARCHIVE_EXTS: [&str; 38] = ["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "tbz", "xz", "txz", "zst", "tzst", "iso", "z", "taz", "lz", "tlz", "lzma", "lz4", "cab", "lzh", "lha", "arj", "wim", "esd", "cpio", "rpm", "deb", "xar", "pkg", "dmg", "msi", "chm", "vhd", "vhdx", "img", "udf"];

/// 이름이 압축 파일 확장자로 끝나는가 (내용은 보지 않음)
pub fn has_archive_ext(p: &Path) -> bool {
    p.extension().is_some_and(|e| ARCHIVE_EXTS.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}

/// 표시/폴더 이름용: 분할 번호와 압축 확장자를 떼어 낸 이름 (`a.tar.gz.001` → `a`)
pub fn display_stem(file_name: &str) -> String {
    let mut n = file_name.to_string();
    let strip = |n: &mut String, f: &dyn Fn(&str) -> Option<usize>| {
        // ASCII 만 소문자로: to_lowercase 는 글자에 따라 바이트 길이가 바뀌어(Ω→ω, İ→i̇) 찾은 자리로 원래 이름을 자르면 패닉했다
        if let Some(i) = f(&n.to_ascii_lowercase()) {
            n.truncate(i);
            true
        } else {
            false
        }
    };
    // 분할 번호: .001 / .z01 / .r00 / .partN
    strip(&mut n, &|l| {
        let i = l.rfind('.')?;
        let e = &l[i + 1..];
        // 첫 바이트가 ASCII 글자인지 먼저 본다 (한글 확장자에서 e[1..] 이 글자 가운데를 잘라 패닉했음)
        let numeric = e.len() >= 2 && e.as_bytes()[0].is_ascii_alphabetic() && e[1..].bytes().all(|b| b.is_ascii_digit());
        let allnum = e.len() >= 3 && e.bytes().all(|b| b.is_ascii_digit());
        (numeric && matches!(e.as_bytes()[0], b'z' | b'r' | b'a') || allnum).then_some(i)
    });
    for _ in 0..2 {
        let low = n.to_ascii_lowercase();
        if let Some(i) = low.rfind('.') {
            if i > 0 && ARCHIVE_EXTS.contains(&&low[i + 1..]) {
                n.truncate(i);
                continue;
            }
        }
        break;
    }
    // .part1 / .vol1 같은 볼륨 표시
    let low = n.to_ascii_lowercase();
    if let Some(i) = low.rfind(".part") {
        if low[i + 5..].bytes().all(|b| b.is_ascii_digit()) && i > 0 {
            n.truncate(i);
        }
    }
    if n.is_empty() { file_name.to_string() } else { n }
}

pub fn normalize_name(raw: &str) -> String {
    use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};
    let s = raw.replace('\\', "/");
    let t = s.trim_end_matches('/');
    // 항목마다 불리므로, 이미 NFC 인 이름(ASCII·보통 한글 대부분)은 다시 조합하지 않고 그대로 쓴다
    if is_nfc_quick(t.chars()) == IsNormalized::Yes {
        return t.to_string();
    }
    t.nfc().collect()
}

pub fn open_archive(path: &Path) -> Result<ArchiveListing> {
    open_archive_ex(path, None, &Limits::default())
}

pub fn open_archive_with(path: &Path, password: Option<&Secret>) -> Result<ArchiveListing> {
    open_archive_ex(path, password, &Limits::default())
}

pub fn open_archive_ex(path: &Path, password: Option<&Secret>, limits: &Limits) -> Result<ArchiveListing> {
    open_archive_ctl(path, password, limits, &Control::new())
}

/// 여는 중 취소 (`ctl`)
pub fn open_archive_ctl(path: &Path, password: Option<&Secret>, limits: &Limits, ctl: &Control) -> Result<ArchiveListing> {
    crate::zipfast::recover(path)?;
    // 0바이트 파일은 「지원하지 않는 형식」이 아니라 빈 파일이라고 알려 준다
    // 폴더를 압축 파일로 열면 「파일을 읽거나 쓰지 못했어요 … 진단」(윈도우는 「권한이 없어서」) 대신 쉬운 말
    ctl.check()?;
    if std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false) {
        return Err(Error::Format(t!("폴더예요. 폴더 안의 압축 파일을 골라 주세요").into()));
    }
    if std::fs::metadata(path).map(|m| m.is_file() && m.len() == 0).unwrap_or(false) {
        return Err(Error::Format(t!("빈 파일(0바이트)이에요").into()));
    }
    // 이름 있는 파이프(FIFO)·장치 같은 특수 파일은 열면 쓰는 쪽이 올 때까지 멈추므로 열지 않는다
    if is_special_file(path) {
        return Err(Error::Unsupported(t!("압축 파일이 아니에요").into()));
    }
    match crate::diag::catch_worker(|| open_archive_ex_inner(path, password, limits, ctl)) {
        Ok(r) => r,
        Err(_) => Err(Error::Damaged(t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into())),
    }
}

/// 보통 파일도 폴더도 아닌 것 (FIFO·문자/블록 장치·소켓). 링크는 따라가서 본다. 못 읽으면 아니라고 보고 원래대로 연다
/// 윈도우는 장치·파이프도 metadata 로는 보통 파일처럼 보이므로 경로 모양으로 가린다 (열어 보지 않음 — 남의 파이프에 붙지 않게)
fn is_special_file(path: &Path) -> bool {
    #[cfg(windows)]
    if is_windows_device_path(&path.to_string_lossy()) {
        return true;
    }
    std::fs::metadata(path).map(|m| !m.is_file() && !m.is_dir()).unwrap_or(false)
}

/// 윈도우 장치 경로: `\\.\` `\\?\` `\??\` 뒤가 드라이브 글자 경로·UNC·Volume{…} 경로가 아닌 것(파이프·PhysicalDrive·GLOBALROOT·`\\.\C:` 같은 볼륨 자체),
/// 또는 마지막 이름이 CON·NUL·COM1·CONIN$ 같은 예약 장치 이름(확장자가 붙어도)
#[cfg(any(windows, test))]
fn is_windows_device_path(s: &str) -> bool {
    let s = s.replace('/', "\\");
    let rest = ["\\\\.\\", "\\\\?\\", "\\??\\"].iter().find_map(|p| s.strip_prefix(p));
    if let Some(r) = rest {
        let b = r.as_bytes();
        let drive_path = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
        let unc = r.get(..4).is_some_and(|x| x.eq_ignore_ascii_case("UNC\\"));
        let volume = r.get(..7).is_some_and(|x| x.eq_ignore_ascii_case("Volume{")) && r.contains("}\\");
        if !(drive_path || unc || volume) {
            return true;
        }
    }
    let last = s.trim_end_matches('\\').rsplit('\\').next().unwrap_or("");
    let last = last.rsplit(':').next().unwrap_or(last); // C:con 같은 모양
    crate::pathsafe::is_reserved(last)
}

fn open_archive_ex_inner(path: &Path, password: Option<&Secret>, limits: &Limits, ctl: &Control) -> Result<ArchiveListing> {
    ctl.check()?;
    if cfg!(debug_assertions) && std::env::var_os("HZ_TEST_PANIC_OPEN").is_some() {
        panic!("test-injected archive open panic");
    }
    let mut parts = discover_parts(path);
    // RAR 은 자체적으로 다음 볼륨을 찾으므로 첫 조각 하나만 기준으로 삼는다(아래에서 판별)
    let kind = detect_parts(&parts)?;
    ctl.check()?;
    // 그냥 잘라 놓은 RAR (`x.rar.001 …`, 리눅스 `split` 의 `x_aa x_ab …`): UnRAR 는 한 파일만 읽으므로
    // 임시 폴더에 이어 붙인 뒤 연다. RAR 자체 볼륨(.part2.rar, .r00)은 UnRAR 가 알아서 이어 읽는다.
    let mut hold: Vec<std::sync::Arc<crate::tempdir::TempRun>> = Vec::new();
    if matches!(kind, ArchiveKind::Rar) && parts.style == crate::source::SplitStyle::Numbered && parts.paths.len() > 1 {
        if limits.listing_no_temp {
            return Err(Error::Format(t!("임시로 이어 붙여야 읽을 수 있는 압축 파일이에요").into()));
        }
        let total = parts.total_len()?;
        let run = crate::tempdir::TempRoot::locate().new_run()?;
        let out = run.join("joined.rar");
        if let Some(free) = limits.free_space_override.or_else(|| crate::diag::sys::free_disk_near(&out)) {
            let need = total.saturating_add(crate::limits::reserve_near(&out));
            if free < need {
                return Err(Error::NoSpace { need, free });
            }
        }
        let mut f = File::create(&out)?;
        std::io::copy(&mut crate::source::MultiReader::open(&parts.paths)?, &mut f)?;
        drop(f);
        ctl.check()?;
        let _ = crate::platform::copy_zone_identifier(path, &out);
        hold.push(std::sync::Arc::new(run));
        parts = Parts::single(&out);
    } else if matches!(kind, ArchiveKind::Rar) {
        parts = Parts::single(&crate::rar::first_volume(path));
    }
    // 겹쳐 담긴 형식(RPM → cpio, DEB → tar, DMG/VHD/VMDK → 파일시스템 …)은 안쪽을 임시 폴더로 꺼내 그것을 연다
    let mut kind = kind;
    for _ in 0..4 {
        ctl.check()?;
        match kind {
            ArchiveKind::Engine(f) => {
                let ok = |p: &Parts| match detect_parts(p) {
                    Ok(ArchiveKind::Single(_)) => !matches!(f, "VHD" | "VHDX" | "VMDK" | "VDI" | "QCOW" | "Sparse" | "MBR" | "GPT" | "APM" | "Dmg"),
                    Ok(_) => true,
                    Err(_) => false,
                };
                match crate::engine::unwrap_nested(&parts, f, limits, &ok, path)? {
                    Some((inner, run)) => {
                        let _ = crate::platform::copy_zone_identifier(path, &inner);
                        hold.push(std::sync::Arc::new(run));
                        parts = Parts::single(&inner);
                        kind = detect_parts(&parts)?;
                        continue;
                    }
                    None => break,
                }
            }
            ArchiveKind::Single(_) if !hold.is_empty() && limits.listing_no_temp => {
                return Err(Error::Format(t!("임시로 꺼내 봐야 읽을 수 있는 압축 파일이에요").into()));
            }
            ArchiveKind::Single(c) if !hold.is_empty() => {
                // 압축된 payload(gz/xz/…)면 한 번 더 풀어서 안쪽(cpio 등)을 연다
                let run = crate::tempdir::TempRoot::locate().new_run()?;
                let out = run.join("payload");
                let mut rd = crate::tarfmt::decoder(&parts, c)?;
                let mut g = std::io::Read::take(&mut rd, limits.listing_cap_bytes.saturating_add(1));
                let n = std::io::copy(&mut g, &mut File::create(&out)?).map_err(|e| Error::Format(t!("압축 데이터가 손상됐거나 잘렸어요", e = e)))?;
                if n > limits.listing_cap_bytes {
                    return Err(Error::Format(t!("안에 든 파일이 너무 커서 풀기를 멈췄어요 (압축 폭탄 방어)").into()));
                }
                let _ = crate::platform::copy_zone_identifier(path, &out);
                hold.push(std::sync::Arc::new(run));
                parts = Parts::single(&out);
                kind = detect_parts(&parts)?;
                continue;
            }
            _ => break,
        }
    }
    let file_len = if kind == ArchiveKind::Rar { crate::rar::volumes_len(parts.first()) } else { parts.total_len()? };
    let mut legacy_names = false;
    let mut names_used = limits.zip_names;
    let mut hidden_before = false;
    let mut stream_cut = false;
    let mut index_status = IndexStatus::Ok;
    let mut outer_trailer_bad = false;
    let entries = match kind {
        ArchiveKind::Zip => {
            if parts.paths.len() == 1 {
                if let Some(e) = crate::zipspan::eocd_disk(parts.first()).and_then(|d| crate::zipspan::missing_piece_error(parts.first(), d)) {
                    return Err(e);
                }
            }
            let listed = list_zip(&parts, limits, ctl);
            let (v, l, used, first) = match listed {
                Ok(t) => t,
                Err(e) if matches!(e, Error::Unsafe(_)) => return Err(e),
                Err(e) => {
                    match crate::zipsalvage::try_open_damaged(path, &parts, password, limits, ctl, file_len, hold)? {
                        Some(listing) => return Ok(listing),
                        None => {
                            // 앞부분이 잘린 ZIP: 「구조가 손상됐어요」 대신 몇 바이트가 없는지와 할 수 있는 일을 알림
                            if parts.paths.len() == 1 {
                                if let Some(n) = zip_reader(&parts).ok().and_then(|mut r| zip_front_missing(&mut *r)) {
                                    return Err(Error::Format(t!("압축 파일 앞부분 {a0}바이트가 없어요. 받다가 끊겼거나 잘린 파일일 수 있어요. 「🔧 ZIP 고치기…」로 남은 파일을 새 ZIP에 살려 볼 수 있어요", a0 = n)));
                                }
                            }
                            return Err(e);
                        }
                    }
                }
            };
            legacy_names = l;
            names_used = used;
            hidden_before = parts.paths.len() == 1 && archive_before(parts.first(), first);
            // 비공개 목차 ZIP 확인은 중앙 목록을 한 번 더 읽으므로, 방금 읽은 목록에 목차·안쪽 묶음 이름이 있을 때만 (항목이 많으면 여는 시간이 눈에 띄게 늘었음)
            if parts.paths.len() == 1 && may_be_hidden_indexed(&v) && crate::compress::is_hidden_indexed(parts.first()) {
                let pw = password.ok_or(Error::PasswordRequired)?;
                match crate::compress::open_hidden_with(parts.first(), pw, Some(ctl)) {
                    Ok(hidden) => {
                        let (iv, il, iused, _) = list_zip_reader(&mut hidden.open_reader()?, limits, ctl)?;
                        let hidden_overlap = hidden.open_reader().map(|mut hr| zip_entries_overlap(&mut hr)).unwrap_or(false);
                        legacy_names = il;
                        names_used = iused;
                        hidden_before = false;
                        return Ok(ArchiveListing {
                            path: path.to_path_buf(),
                            parts,
                            kind,
                            file_len,
                            entries: iv,
                            password: password.cloned(),
                            hold,
                            legacy_names,
                            names_used,
                            hidden_before,
                            inner_zip: Some(hidden),
                            index_status: IndexStatus::Ok,
                            salvage: false,
                            salvage_items: None,
                            zip_overlap: hidden_overlap,
                            outer_trailer_bad: false,
                            stream_cut: false,
                            entry_cap_hit: false,
                        });
                    }
                    Err(e) if matches!(e, Error::WrongPassword | Error::Cancelled | Error::PasswordRequired) => return Err(e),
                    Err(e) if matches!(e, Error::Format(_) | Error::Damaged(_)) => {
                        return crate::zipsalvage::open_hidden_salvage(path, &parts, pw, ctl, file_len, hold, IndexStatus::WrapperDamaged);
                    }
                    Err(e) => return Err(e),
                }
            }
            // 끝 목록은 살았는데 앞 목차만 망가진 목차 ZIP: 알림만 하고 목록은 끝 목록으로 (느린 전체 검사는 하지 않음)
            if parts.paths.len() == 1 && crate::compress::is_ai_zip(parts.first()) {
                if matches!(crate::compress::read_front_index(parts.first()), crate::compress::FrontIndex::None) {
                    index_status = IndexStatus::Damaged;
                }
            }
            v
        }
        ArchiveKind::SevenZ => list_7z(&parts, password, ctl)?,
        ArchiveKind::Rar => { ctl.check()?; crate::rar::list(parts.first(), password)? }
        ArchiveKind::Tar(c) => {
            ctl.check()?;
            let (v, l, used, trailer_bad, cut) = crate::tarfmt::list_tar(&parts, c, limits, file_len, ctl)?;
            legacy_names = l;
            names_used = used;
            outer_trailer_bad = trailer_bad;
            stream_cut = cut;
            v
        }
        ArchiveKind::Single(c) => { ctl.check()?; crate::tarfmt::list_single(parts.first(), c, file_len) }
        ArchiveKind::Iso => { ctl.check()?; crate::iso::list(&parts)? }
        ArchiveKind::Engine(f) => { ctl.check()?; crate::engine::list_for(&parts, f, password)? }
    };
    let zip_overlap = kind == ArchiveKind::Zip && zip_reader(&parts).map(|mut zr| zip_entries_overlap(&mut zr)).unwrap_or(false);
    Ok(ArchiveListing {
        path: path.to_path_buf(),
        parts,
        kind,
        file_len,
        entries,
        password: password.cloned(),
        hold,
        legacy_names,
        names_used,
        hidden_before,
        inner_zip: None,
        index_status,
        salvage: false,
        salvage_items: None,
        zip_overlap,
        outer_trailer_bad,
        stream_cut,
        entry_cap_hit: false,
    })
}

/// 비공개 목차 ZIP의 필요조건: 첫 항목이 목차 파일이고 안쪽 묶음 항목이 있음.
/// 두 이름 모두 ASCII 라 원래 이름이 같으면 정리한 이름도 같음 → 이것이 거짓이면 정밀 확인도 거짓.
fn may_be_hidden_indexed(entries: &[EntryInfo]) -> bool {
    entries.len() >= 2 && entries[0].path == crate::compress::AI_INDEX_NAME && entries.iter().any(|e| e.path == crate::compress::HIDDEN_PAYLOAD_NAME)
}

/// 이어 붙인 ZIP 확인: 첫 항목 앞이 ZIP 머리로 시작하면 참 (자동 풀기 exe 앞부분은 아님)
fn archive_before(path: &Path, first_header: u64) -> bool {
    if first_header < 4 || first_header == u64::MAX {
        return false;
    }
    let mut head = [0u8; 4];
    File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && [b"PK\x03\x04", b"PK\x05\x06"].contains(&&head)
}

/// ZIP 읽기 버퍼. 일꾼마다 항목 32개(작은 파일이면 수십 KB)를 맡으므로 그보다 크게 두면 남는 만큼 헛읽음
pub const ZIP_READ_BUF: usize = 16 * 1024;

/// ZIP 을 읽을 Read+Seek (분할이면 이어 붙이고 중앙 디렉터리 번호를 변환)
pub fn zip_reader(parts: &Parts) -> Result<Box<dyn ReadSeek>> {
    match parts.style {
        // 위치를 옮겨도 버퍼를 지키는 읽기 (항목마다 버퍼를 다시 채우지 않음)
        SplitStyle::None => Ok(Box::new(crate::seekbuf::SeekBuf::with_capacity(ZIP_READ_BUF, File::open(parts.first())?)?)),
        SplitStyle::Numbered => Ok(Box::new(crate::seekbuf::SeekBuf::with_capacity(ZIP_READ_BUF, MultiReader::open(&parts.paths)?)?)),
        SplitStyle::ZipSpan => Ok(Box::new(crate::zipspan::SpanZip::open(&parts.paths)?)),
        SplitStyle::Volumes => Err(Error::Unsupported(t!("이 형식의 분할 파일은 전용 경로로만 열 수 있어요").into())),
    }
}

/// 비공개 목차 ZIP이면 안쪽 구간 읽기, 아니면 바깥 파일. 임시 파일은 만들지 않는다.
pub fn zip_open_listing(listing: &ArchiveListing) -> Result<zip::ZipArchive<Box<dyn ReadSeek + '_>>> {
    Ok(zip::ZipArchive::new(zip_listing_reader(listing)?)?)
}

/// [`zip_open_listing`] 이 읽는 것과 같은 읽기 경로 (중앙 목록은 읽지 않음)
pub fn zip_listing_reader(listing: &ArchiveListing) -> Result<Box<dyn ReadSeek + '_>> {
    Ok(if let Some(inner) = &listing.inner_zip {
        Box::new(inner.open_reader()?)
    } else {
        zip_reader(&listing.parts)?
    })
}

/// 중앙 디렉터리 정보: (적힌 전체 항목 수, 중앙 디렉터리 시작, 크기). 못 읽으면 None (검사 생략).
/// 주석 안에 또 다른 '목록 끝' 표시가 숨어 있나? (별난 파일 시험에서 발견)
/// 진짜 끝 표시는 '끝 표시 + 주석 길이 = 파일 끝' 이 맞아떨어지는 것. 그 주석 안에 다른 끝 표시가 있으면
/// zip 라이브러리는 뒤의 가짜를 믿어서 다른 프로그램과 전혀 다른 파일 목록을 보여 줬음 → 조작된 파일로 거부.
pub(crate) fn zip_hidden_second_list(r: &mut dyn ReadSeek) -> bool {
    let Ok(len) = r.seek(SeekFrom::End(0)) else { return false };
    let take = len.min(65_557 + 22);
    if r.seek(SeekFrom::Start(len - take)).is_err() {
        return false;
    }
    let mut buf = vec![0u8; take as usize];
    if r.read_exact(&mut buf).is_err() {
        return false;
    }
    let sigs: Vec<usize> = (0..buf.len().saturating_sub(21)).filter(|&i| &buf[i..i + 4] == b"PK\x05\x06").collect();
    let base = len - take;
    sigs.iter().any(|&i| {
        let clen = u16::from_le_bytes([buf[i + 20], buf[i + 21]]) as u64;
        base + i as u64 + 22 + clen == len && clen > 0 && sigs.iter().any(|&j| j > i)
    })
}

/// 앞부분이 잘린 ZIP 이면 없어진 바이트 수: 끝 표시에 적힌 목록 위치에는 목록이 없고, 끝 표시 바로 앞(목록 크기만큼)에 목록이 있으며
/// 그 위치가 적힌 위치보다 앞일 때. ZIP64·분할은 보지 않음 (None)
fn zip_front_missing(r: &mut dyn ReadSeek) -> Option<u64> {
    let len = r.seek(SeekFrom::End(0)).ok()?;
    let take = len.min(65_557 + 22);
    r.seek(SeekFrom::Start(len - take)).ok()?;
    let mut tail = vec![0u8; take as usize];
    r.read_exact(&mut tail).ok()?;
    let i = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let rec = tail.get(i..i + 22)?;
    if u16::from_le_bytes([rec[4], rec[5]]) != 0 {
        return None;
    }
    let eocd_pos = len - take + i as u64;
    let size = u32::from_le_bytes(rec[12..16].try_into().ok()?) as u64;
    let off = u32::from_le_bytes(rec[16..20].try_into().ok()?) as u64;
    if size == 0xFFFF_FFFF || off == 0xFFFF_FFFF {
        return None;
    }
    let start = eocd_pos.checked_sub(size)?;
    if start >= off {
        return None;
    }
    let mut sig = [0u8; 4];
    r.seek(SeekFrom::Start(start)).ok()?;
    r.read_exact(&mut sig).ok()?;
    if &sig != b"PK\x01\x02" {
        return None;
    }
    // 적힌 위치가 파일 안이면 거기에 목록이 없는지도 확인 (있으면 잘린 것이 아님)
    if off + 4 <= len {
        r.seek(SeekFrom::Start(off)).ok()?;
        r.read_exact(&mut sig).ok()?;
        if &sig == b"PK\x01\x02" {
            return None;
        }
    }
    Some(off - start)
}

fn zip_cd_info(r: &mut dyn ReadSeek) -> Option<(u64, u64, u64)> {
    let len = r.seek(SeekFrom::End(0)).ok()?;
    let take = len.min(65_557 + 22);
    r.seek(SeekFrom::Start(len - take)).ok()?;
    let mut tail = vec![0u8; take as usize];
    r.read_exact(&mut tail).ok()?;
    let i = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let rec = tail.get(i..i + 22)?;
    let eocd_pos = len - take + i as u64;
    let total = u16::from_le_bytes([rec[10], rec[11]]) as u64;
    let size = u32::from_le_bytes(rec[12..16].try_into().ok()?) as u64;
    let off = u32::from_le_bytes(rec[16..20].try_into().ok()?) as u64;
    if total != 0xFFFF && size != 0xFFFF_FFFF && off != 0xFFFF_FFFF {
        // 앞에 다른 데이터가 붙은 경우(자동 풀기 exe 등): EOCD 바로 앞이 중앙 디렉터리
        let start = if eocd_pos >= size { eocd_pos - size } else { off };
        return Some((total, start, size));
    }
    // ZIP64: 바로 앞 20바이트의 위치 지시자 → ZIP64 EOCD
    let loc = tail.get(i.checked_sub(20)?..i)?;
    if &loc[..4] != b"PK\x06\x07" {
        return None;
    }
    let z64 = u64::from_le_bytes(loc[8..16].try_into().ok()?);
    r.seek(SeekFrom::Start(z64)).ok()?;
    let mut z = [0u8; 56];
    r.read_exact(&mut z).ok()?;
    if &z[..4] != b"PK\x06\x06" {
        return None;
    }
    let total = u64::from_le_bytes(z[32..40].try_into().ok()?);
    let size = u64::from_le_bytes(z[40..48].try_into().ok()?);
    let off = u64::from_le_bytes(z[48..56].try_into().ok()?);
    Some((total, off, size))
}

/// 같은 이름이 여러 번 나오는데 내용(CRC·크기)이 서로 다른 '파일'이 있는가.
/// 폴더 항목이 두 번 있거나 완전히 같은 파일이 두 번 있는 것은 빠져도 잃는 것이 없으니 괜찮음.
/// 중앙 디렉터리를 못 읽으면 None.
/// 끝 목록에서 `n` 개를 읽은 뒤에도 항목 머리(PK 01 02)가 더 있나 (끝 정보의 개수가 망가져 뒤 항목이 숨는 경우)
fn zip_cd_has_more(r: &mut dyn ReadSeek, start: u64, size: u64, n: u64) -> bool {
    if size > 512 << 20 || r.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut cd = vec![0u8; size as usize];
    if r.read_exact(&mut cd).is_err() {
        return false;
    }
    let mut p = 0usize;
    for _ in 0..n {
        let Some(h) = cd.get(p..p + 46) else { return false };
        if &h[..4] != b"PK\x01\x02" {
            return false;
        }
        p += 46 + u16::from_le_bytes([h[28], h[29]]) as usize + u16::from_le_bytes([h[30], h[31]]) as usize + u16::from_le_bytes([h[32], h[33]]) as usize;
    }
    cd.get(p..p + 4) == Some(b"PK\x01\x02")
}

fn zip_conflicting_duplicate(r: &mut dyn ReadSeek, start: u64, size: u64, total: u64) -> Option<Option<String>> {
    if size > 512 << 20 {
        return None;
    }
    r.seek(SeekFrom::Start(start)).ok()?;
    let mut cd = vec![0u8; size as usize];
    r.read_exact(&mut cd).ok()?;
    let mut seen: std::collections::HashMap<Vec<u8>, (u32, u64)> = std::collections::HashMap::new();
    let mut p = 0usize;
    for _ in 0..total {
        let h = cd.get(p..p + 46)?;
        if &h[..4] != b"PK\x01\x02" {
            return None;
        }
        let crc = u32::from_le_bytes(h[16..20].try_into().ok()?);
        let usize_ = u32::from_le_bytes(h[24..28].try_into().ok()?) as u64;
        let (nl, el, cl) = (u16::from_le_bytes([h[28], h[29]]) as usize, u16::from_le_bytes([h[30], h[31]]) as usize, u16::from_le_bytes([h[32], h[33]]) as usize);
        let name = cd.get(p + 46..p + 46 + nl)?.to_vec();
        p += 46 + nl + el + cl;
        if name.ends_with(b"/") || name.ends_with(b"\\") {
            continue;
        }
        match seen.get(&name) {
            Some(&(c, s)) if c != crc || s != usize_ => return Some(Some(String::from_utf8_lossy(&name).into_owned())),
            Some(_) => {}
            None => {
                seen.insert(name, (crc, usize_));
            }
        }
    }
    Some(None)
}

/// ZIP 겹침 폭탄(2019 David Fifield 방식) 확인: 중앙 디렉터리 항목들의 데이터 범위(로컬 머리 시작 ~ 압축 데이터 끝)가
/// 서로 같거나 겹치면 true. 정렬 한 번 + 한 번 훑기. 중앙 디렉터리를 못 읽거나 모양이 이상하면 false (기존 검사가 따로 판단).
/// 압축 크기는 중앙 디렉터리 값과 로컬 머리 값 중 큰 쪽으로 범위를 잡는다 (크기를 속여도 같은 위치를 가리키면 걸림).
pub(crate) fn zip_entries_overlap<R: Read + Seek>(r: &mut R) -> bool {
    let Some((_, start, size)) = zip_cd_info(r) else { return false };
    if size > 512 << 20 || r.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut cd = vec![0u8; size as usize];
    if r.read_exact(&mut cd).is_err() {
        return false;
    }
    let le16 = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as u64;
    let le32 = |b: &[u8], o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as u64;
    let le64 = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let mut items: Vec<(u64, u64)> = Vec::new();
    let mut p = 0usize;
    while p + 46 <= cd.len() {
        let h = &cd[p..p + 46];
        if &h[..4] != b"PK\x01\x02" {
            break;
        }
        let (nl, el, cl) = (le16(h, 28) as usize, le16(h, 30) as usize, le16(h, 32) as usize);
        let Some(extra) = cd.get(p + 46 + nl..p + 46 + nl + el) else { break };
        let (mut cs, mut off) = (le32(h, 20), le32(h, 42));
        if cs == 0xFFFF_FFFF || off == 0xFFFF_FFFF {
            let us_big = le32(h, 24) == 0xFFFF_FFFF;
            let mut q = 0usize;
            while q + 4 <= extra.len() {
                let (id, len) = (le16(extra, q) as usize, le16(extra, q + 2) as usize);
                let Some(body) = extra.get(q + 4..q + 4 + len) else { break };
                if id == 0x0001 {
                    let mut k = if us_big { 8 } else { 0 };
                    if cs == 0xFFFF_FFFF {
                        if k + 8 <= body.len() {
                            cs = le64(body, k);
                        }
                        k += 8;
                    }
                    if off == 0xFFFF_FFFF && k + 8 <= body.len() {
                        off = le64(body, k);
                    }
                    break;
                }
                q += 4 + len;
            }
        }
        items.push((off, cs));
        p += 46 + nl + el + cl;
    }
    if items.len() < 2 {
        return false;
    }
    items.sort_unstable();
    // 앞에 다른 데이터가 붙은 ZIP(자동 풀기 exe 등)은 오프셋이 그만큼 밀려 있을 수 있어 두 기준으로 본다
    let mut bases = vec![0u64];
    let first = items[0].0;
    let mut sig = [0u8; 4];
    let at_first = r.seek(SeekFrom::Start(first)).is_ok() && r.read_exact(&mut sig).is_ok() && &sig == b"PK\x03\x04";
    if !at_first {
        if let Some(shift) = zip_prepended_shift(r).filter(|&s| s > 0) {
            bases.push(shift);
        }
    }
    for base in bases {
        let mut ranges: Vec<(u64, u64)> = Vec::with_capacity(items.len());
        let mut ok = true;
        for &(off, cs) in &items {
            let hs = off + base;
            let mut lh = [0u8; 30];
            if !(r.seek(SeekFrom::Start(hs)).is_ok() && r.read_exact(&mut lh).is_ok()) || &lh[..4] != b"PK\x03\x04" {
                ok = false;
                break;
            }
            let lcs = le32(&lh, 18);
            let c = cs.max(if lcs == 0xFFFF_FFFF { 0 } else { lcs });
            let data = hs + 30 + le16(&lh, 26) + le16(&lh, 28);
            ranges.push((hs, data.saturating_add(c)));
        }
        if !ok {
            continue;
        }
        ranges.sort_unstable();
        let mut end = 0u64;
        for (s, e) in ranges {
            if s < end {
                return true;
            }
            end = end.max(e);
        }
        return false;
    }
    false
}

/// 앞에 붙은 데이터 길이: 끝 기록 바로 앞이 중앙 디렉터리라는 점으로 계산 (앞에 붙은 것이 없으면 0)
fn zip_prepended_shift<R: Read + Seek>(r: &mut R) -> Option<u64> {
    let len = r.seek(SeekFrom::End(0)).ok()?;
    let take = len.min(65_557 + 22);
    r.seek(SeekFrom::Start(len - take)).ok()?;
    let mut tail = vec![0u8; take as usize];
    r.read_exact(&mut tail).ok()?;
    let i = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let size = u32::from_le_bytes(tail[i + 12..i + 16].try_into().ok()?) as u64;
    let off = u32::from_le_bytes(tail[i + 16..i + 20].try_into().ok()?) as u64;
    if off == 0xFFFF_FFFF || size == 0xFFFF_FFFF {
        return None;
    }
    let eocd_pos = len - take + i as u64;
    eocd_pos.checked_sub(size)?.checked_sub(off)
}

fn list_zip(parts: &Parts, limits: &Limits, ctl: &Control) -> Result<(Vec<EntryInfo>, bool, crate::zipname::NameEncoding, u64)> {
    if zip_hidden_second_list(&mut *zip_reader(parts)?) {
        return Err(Error::Unsafe(t!("ZIP 끝부분의 설명 글 안에 다른 파일 목록이 숨겨져 있어요. 프로그램마다 다른 내용을 보여 주도록 조작된 파일일 수 있어서 열지 않았어요").into()));
    }
    let mut za = zip::ZipArchive::new(zip_reader(parts)?)?;
    let n = za.len();
    if let Ok(mut r) = zip_reader(parts) {
        if let Some((declared, start, size)) = zip_cd_info(&mut *r) {
            if declared > n as u64 {
                if let Some(Some(name)) = zip_conflicting_duplicate(&mut *r, start, size, declared) {
                    return Err(Error::Unsafe(t!("같은 경로의 파일이 중복돼요: {a0}", a0 = name)));
                }
            }
            // 끝 정보의 항목 수가 실제 끝 목록보다 적음: 뒤 항목이 말없이 안 보이므로 손상으로 알려 「살려 보기」(고치기)로 모두 살리게 한다
            // (끝 정보 개수가 더 크면 같은 이름 겹침을 zip 크레이트가 하나로 합친 것이라 위에서 따로 봄)
            if declared <= n as u64 && zip_cd_has_more(&mut *r, start, size, n as u64) {
                return Err(Error::Damaged(t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into()));
            }
        }
    }
    list_zip_entries(&mut za, limits, ctl)
}

fn list_zip_reader<R: Read + Seek>(r: &mut R, limits: &Limits, ctl: &Control) -> Result<(Vec<EntryInfo>, bool, crate::zipname::NameEncoding, u64)> {
    let mut za = zip::ZipArchive::new(r)?;
    list_zip_entries(&mut za, limits, ctl)
}

fn list_zip_entries<R: Read + Seek>(za: &mut zip::ZipArchive<R>, limits: &Limits, ctl: &Control) -> Result<(Vec<EntryInfo>, bool, crate::zipname::NameEncoding, u64)> {
    let mut legacy = false;
    let n = za.len();
    // '자동'이면 옛 방식 이름들을 모아 이 PC 코드 페이지 → 그럴듯한 후보 순으로 하나 고른다 (압축 파일마다 한 번)
    let enc = if limits.zip_names == crate::zipname::NameEncoding::Auto {
        let mut raws: Vec<Vec<u8>> = Vec::new();
        for i in 0..n.min(5000) {
            if i % 64 == 0 {
                ctl.check()?;
            }
            let e = match za.by_index_raw(i) {
                Err(zip::result::ZipError::InvalidArchive(_)) => continue,
                r => r?,
            };
            if crate::zipname::is_legacy_name(&e) {
                raws.push(e.name_raw().to_vec());
            }
        }
        let refs: Vec<&[u8]> = raws.iter().map(|v| v.as_slice()).collect();
        crate::zipname::resolve_auto(&refs, crate::zipname::system_default())
    } else {
        limits.zip_names
    };
    let mut out = Vec::with_capacity(n.min(1 << 20));
    let mut first_header = u64::MAX;
    let central = za.metadata();
    for i in 0..n {
        if i % 64 == 0 {
            ctl.check()?;
        }
        // by_index_raw: 압축을 풀지 않고 헤더만 읽음 (암호화된 항목도 목록 가능)
        let e = match za.by_index_raw(i) {
            Err(zip::result::ZipError::InvalidArchive(_)) => {
                let d = central.entry(i)?;
                first_header = first_header.min(d.header_start());
                out.push(zip_entry_from_central(&d, enc));
                continue;
            }
            r => r?,
        };
        first_header = first_header.min(e.header_start());
        let name = crate::zipname::from_zip_entry_with(&e, enc);
        legacy |= crate::zipname::is_legacy_name(&e);
        let kind = if e.is_symlink() {
            EntryKind::Symlink
        } else if e.is_dir() || zip_dos_dir(e.external_attributes(), e.unix_mode(), e.size()) {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        // 정확한 시각이 있으면 그것을 (NTFS 0x000A → 확장 0x5455 → DOS 시각 순)
        let mut ntfs = None;
        let mut ut = None;
        for f in e.extra_data_fields() {
            match f {
                zip::ExtraField::Ntfs(n) => ntfs = crate::platform::filetime_to_stamp(n.mtime()),
                zip::ExtraField::ExtendedTimestamp(x) => ut = x.mod_time().and_then(|t| crate::platform::unix_secs_to_stamp(t as i64)),
                _ => {}
            }
        }
        let modified = ntfs.or(ut).or_else(|| {
            e.last_modified().filter(|d| d.is_valid()).map(|d| Stamp {
                year: d.year(),
                month: d.month(),
                day: d.day(),
                hour: d.hour(),
                minute: d.minute(),
                second: d.second(),
                nanos: 0,
            })
        });
        out.push(EntryInfo {
            path: normalize_name(&name),
            kind,
            size: e.size(),
            compressed: e.compressed_size(),
            modified,
            encrypted: e.encrypted(),
            weak_crypto: e.encrypted() && e.flags().as_u16() & 0x40 == 0 && !e.extra_data_fields().any(|f| matches!(f, zip::ExtraField::AeXEncryption(_))),
            attrs: (e.external_attributes() as u8 & 3) | if e.unix_mode().is_some_and(|m| m & 0o222 == 0) { 1 } else { 0 },
            // AES(AE-2)는 CRC 칸이 0 이라 믿을 수 없음 → None
            crc32: if kind == EntryKind::File && !e.extra_data_fields().any(|f| matches!(f, zip::ExtraField::AeXEncryption(_))) { Some(e.crc32()) } else { None },
            salvage: SalvageHealth::Unchecked,
        });
    }
    Ok((out, legacy, enc, first_header))
}

/// 앞 머리말이 지워진 항목: 끝 목록에 적힌 것만으로 목록에 올림 (풀 때 그 항목만 손상으로 알림)
fn zip_entry_from_central(e: &zip::read::ZipFileEntry<'_>, enc: crate::zipname::NameEncoding) -> EntryInfo {
    let name = crate::zipname::decode_name(e.name_raw(), e.flags().as_u16() & 0x800 != 0, enc);
    let kind = if e.is_symlink() {
        EntryKind::Symlink
    } else if e.is_dir() || zip_dos_dir(e.external_attributes(), e.unix_mode(), e.size()) {
        EntryKind::Dir
    } else {
        EntryKind::File
    };
    EntryInfo {
        path: normalize_name(&name),
        kind,
        size: e.size(),
        compressed: e.compressed_size(),
        modified: e.last_modified().filter(|d| d.is_valid()).map(|d| Stamp {
            year: d.year(),
            month: d.month(),
            day: d.day(),
            hour: d.hour(),
            minute: d.minute(),
            second: d.second(),
            nanos: 0,
        }),
        encrypted: e.encrypted(),
        weak_crypto: e.encrypted() && e.flags().as_u16() & 0x40 == 0,
        attrs: (e.external_attributes() as u8 & 3) | if e.unix_mode().is_some_and(|m| m & 0o222 == 0) { 1 } else { 0 },
        crc32: (kind == EntryKind::File && !e.encrypted()).then(|| e.crc32()),
        salvage: SalvageHealth::Unchecked,
    }
}

/// MS-DOS 시절 ZIP: 폴더를 이름 끝 '/' 없이 DOS 속성(0x10)으로만 표시한 항목.
/// 유닉스 모드가 있으면 그쪽이 맞으므로 유닉스 모드가 없고 크기가 0 일 때만.
pub(crate) fn zip_dos_dir(external: u32, unix_mode: Option<u32>, size: u64) -> bool {
    external & 0x10 != 0 && size == 0 && unix_mode.is_none_or(|m| m & 0o170000 == 0o040000)
}

const UNIX_EXT_FLAG: u32 = 0x8000;
const S_IFMT: u32 = 0o170000;
const S_IFLNK: u32 = 0o120000;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

fn pw7(password: Option<&Secret>) -> sevenz_rust2::Password {
    match password {
        Some(p) if !p.is_empty() => sevenz_rust2::Password::new(&p.as_string()),
        _ => sevenz_rust2::Password::empty(),
    }
}

/// 안에 아무것도 없는 7z (7-Zip 이 빈 폴더를 압축하면 생김): 시작 머리의 검사값이 맞고
/// '다음 머리' 위치·크기·검사값이 모두 0 이다. sevenz-rust2 는 이를 손상으로 보므로 먼저 확인.
fn is_empty_7z(parts: &Parts) -> bool {
    let Ok(h) = read_head(parts, 33) else { return false };
    h.len() == 32 && h[12..32].iter().all(|&b| b == 0) && u32::from_le_bytes([h[8], h[9], h[10], h[11]]) == crc32fast::hash(&h[12..32])
}

/// 숫자 조각(.001 .002 …)으로 나눈 7Z 에서 빠진 조각 이름. 첫 조각 머리글이 가리키는 끝 목록이 지금 찾은 조각들 뒤에 있으면
/// 그 다음 번호가 없는 것이다 (조각 사이가 끊겼거나 마지막이 없을 때). 마지막으로 찾은 조각이 첫 조각보다 작으면(받다 만 파일일 수 있어) 말하지 않는다
fn missing_7z_piece(parts: &Parts) -> Option<Error> {
    if parts.style != crate::source::SplitStyle::Numbered {
        return None;
    }
    let first = parts.paths.first()?;
    let mut head = [0u8; 32];
    File::open(first).ok()?.read_exact(&mut head).ok()?;
    if head[..6] != [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C] {
        return None;
    }
    let off = u64::from_le_bytes(head[12..20].try_into().ok()?);
    let len = u64::from_le_bytes(head[20..28].try_into().ok()?);
    let need = 32u64.saturating_add(off).saturating_add(len);
    if parts.total_len().ok()? >= need {
        return None;
    }
    if parts.paths.len() > 1 {
        let last = std::fs::metadata(parts.paths.last()?).ok()?.len();
        if last != std::fs::metadata(first).ok()?.len() {
            return None;
        }
    }
    let name = first.file_name()?.to_string_lossy().into_owned();
    let (base, ext) = name.rsplit_once('.')?;
    let next = format!("{base}.{:0w$}", parts.paths.len() + 1, w = ext.len());
    Some(Error::Format(t!("나눠 압축한 파일의 조각 '{a0}'이(가) 없어요", a0 = next)))
}

fn list_7z(parts: &Parts, password: Option<&Secret>, ctl: &Control) -> Result<Vec<EntryInfo>> {
    if is_empty_7z(parts) {
        return Ok(Vec::new());
    }
    if let Some(e) = missing_7z_piece(parts) {
        return Err(e);
    }
    let mut rd = BufReader::with_capacity(64 * 1024, MultiReader::open(&parts.paths)?);
    let ar = sevenz_rust2::Archive::read(&mut rd, &pw7(password))?;
    // 암호화(AES) 여부: 어느 블록이든 AES 코더가 있으면 내용이 암호화된 것
    let enc = ar.blocks.iter().any(|b| b.coders.iter().any(|c| c.encoder_method_id() == sevenz_rust2::EncoderMethod::AES256_SHA256.id()));
    let mut out = Vec::with_capacity(ar.files.len());
    for (i, e) in ar.files.iter().enumerate() {
        if i % 64 == 0 {
            ctl.check()?;
        }
        if e.is_anti_item() {
            continue;
        }
        let attr = e.windows_attributes();
        let is_link = (attr & FILE_ATTRIBUTE_REPARSE_POINT != 0)
            || (attr & UNIX_EXT_FLAG != 0 && ((attr >> 16) & S_IFMT) == S_IFLNK);
        let kind = if is_link {
            EntryKind::Symlink
        } else if e.is_directory() {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        // SystemTime::from(NtTime) 은 아주 큰 값에서 (윈도우) 덧셈이 넘쳐 꺼질 수 있어 직접 바꾼다 (과 같은 종류)
        let modified = crate::platform::filetime_to_stamp(u64::from(e.last_modified_date()));
        out.push(EntryInfo {
            path: normalize_name(e.name()),
            kind,
            size: e.size(),
            compressed: 0,
            modified,
            encrypted: enc && e.has_stream(),
            weak_crypto: false,
            attrs: if e.has_windows_attributes {
                // 리눅스·맥 도구가 만든 7Z 는 읽기 전용을 유닉스 권한(위 16비트)으로만 적는다
                let unix_ro = attr & 0x8000 != 0 && attr & 0x10 == 0 && (attr >> 16) & 0o222 == 0 && (attr >> 16) & 0o170000 == 0o100000;
                (attr as u8 & 3) | if unix_ro { 1 } else { 0 }
            } else { 0 },
            crc32: if kind == EntryKind::File && e.has_crc { Some(e.crc as u32) } else { None },
            salvage: SalvageHealth::Unchecked,
        });
    }
    Ok(out)
}

pub(crate) fn pw7_for_extract(password: Option<&Secret>) -> sevenz_rust2::Password {
    pw7(password)
}

#[cfg(test)]
mod special_path_tests {
    use super::is_windows_device_path as dev;

    /// 윈도우에서 열면 멈추거나 장치 자체를 읽는 경로는 장치로, 보통 파일 경로는 아니라고 (열지 않고 모양만 봄)
    #[test]
    fn windows_device_paths_are_recognised_without_opening() {
        for p in [
            r"\\.\pipe\hz-test",
            r"\\?\pipe\x",
            r"//./pipe/x",
            r"\\.\PhysicalDrive0",
            r"\\.\physicaldrive1",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\a.zip",
            r"\\.\C:",
            r"\??\pipe\x",
            r"\\.\COM1",
            "CON",
            "nul",
            r"C:\temp\NUL.zip",
            r"C:\temp\com1.7z",
            r"C:\temp\CONIN$",
            r"D:\x\aux .zip",
            "C:con",
            r"\\?\가나다\a.zip",
        ] {
            assert!(dev(p), "{p}");
        }
        for p in [
            r"C:\temp\a.zip",
            r"\\?\C:\temp\a.zip",
            r"\\.\C:\temp\a.zip",
            r"\\?\UNC\srv\share\a.zip",
            r"\\srv\share\a.zip",
            r"\\?\Volume{0b4b1c2d-0000-0000-0000-100000000000}\a.zip",
            r"C:\temp\console.zip",
            r"C:\con\a.zip",
            r"C:\temp\com10.zip",
            "a.zip",
        ] {
            assert!(!dev(p), "{p}");
        }
    }
}
