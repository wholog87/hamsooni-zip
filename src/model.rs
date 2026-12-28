use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use crate::error::{Error, Result};

/// 날짜/시간 (표시·정렬용. 시간대 정보 없음 = ZIP 규격 그대로 로컬 시각)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// 초 아래 나노초 (0 = 모름/정확히 0). ZIP NTFS 칸·7Z 는 100ns 까지 있음
    pub nanos: u32,
}

impl fmt::Display for Stamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    /// TAR 하드 링크 중 가리키는 파일이 압축 파일 안에 없는 것 (안에 있으면 그 내용을 가진 File)
    HardLink,
    /// TAR 문자·블록 장치
    Device,
    /// TAR 이름 있는 파이프(FIFO)
    Fifo,
    /// TAR 의 그 밖에 모르는 종류
    Other,
}

impl EntryKind {
    /// 풀 때 만들지 않는 항목 (링크·장치·파이프 …). 파일도 폴더도 아님
    pub fn is_unextracted(self) -> bool {
        !matches!(self, EntryKind::File | EntryKind::Dir)
    }
}

#[derive(Clone, Debug)]
pub struct EntryInfo {
    /// 항상 '/' 구분, 끝 '/' 없음 (원본 이름 그대로 — 안전 검사는 pathsafe 에서)
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    /// 압축된 크기 (7Z 는 솔리드라 알 수 없으면 0)
    pub compressed: u64,
    pub modified: Option<Stamp>,
    pub encrypted: bool,
    /// 오래된 약한 암호(ZipCrypto 등)로 암호화됨 → 풀기만 지원, 경고 표시
    pub weak_crypto: bool,
    /// 지킬 수 있는 파일 속성 (ATTR_READONLY·ATTR_HIDDEN). 0 = 없음/모름
    pub attrs: u8,
    /// 목록에 적힌 내용 검사값 CRC32 (압축 파일 정리의 '이미 풀었어요' 정밀 검사용).
    /// 확실할 때만 Some — ZIP(AES 아님)·7Z(값 있을 때). 나머지·폴더는 None
    pub crc32: Option<u32>,
    /// 목차가 망가져 머리말로 찾은 목록에서만 채움. 일반 열기는 Unchecked.
    pub salvage: SalvageHealth,
}

/// 망가진 목차에서 항목을 검사한 결과. 일반 열기에서는 쓰지 않음.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SalvageHealth {
    #[default]
    Unchecked,
    /// 검사값(CRC-32)이 맞아 살릴 수 있음
    Recoverable,
    /// 검사값이 맞지 않거나 잘림
    Damaged,
    /// 암호가 걸려 여기서는 내용을 검사하지 못함 (온전하다고 말하지 않음)
    NeedPassword,
}

impl SalvageHealth {
    pub fn is_recoverable(self) -> bool {
        self == SalvageHealth::Recoverable
    }
}

/// 목차(앞 차례·끝 목록) 또는 비공개 바깥 검사값 상태
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IndexStatus {
    #[default]
    Ok,
    /// 목차(앞 차례 또는 끝 목록)가 망가짐
    Damaged,
    /// 비공개 바깥 HMAC 이 맞지 않음 (안쪽은 따로 검사)
    WrapperDamaged,
}

pub const ATTR_READONLY: u8 = 1;
pub const ATTR_HIDDEN: u8 = 2;

/// 크기를 미리 알 수 없는 항목 (.gz/.xz 같은 단일 파일 압축)
pub const SIZE_UNKNOWN: u64 = u64::MAX;

impl EntryInfo {
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }
    pub fn size_known(&self) -> bool {
        self.size != SIZE_UNKNOWN
    }
}

/// 바깥쪽 압축(스트림) 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comp {
    None,
    Gz,
    Bz2,
    Xz,
    Zst,
    /// 유닉스 compress (.Z)
    Z,
    /// lzip (.lz)
    Lzip,
    /// 구형 LZMA-alone (.lzma)
    Lzma,
    /// LZ4 프레임 (.lz4)
    Lz4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    SevenZ,
    Rar,
    /// TAR (바깥 압축이 있으면 TAR.GZ 등)
    Tar(Comp),
    /// 단일 파일 압축 (.gz .bz2 .xz .zst)
    Single(Comp),
    Iso,
    /// 7-Zip 엔진이 여는 형식 (CAB/LZH/ARJ/WIM/UDF/CPIO/RPM/DEB/XAR/DMG/MSI/CHM/VHD…). 값은 엔진의 형식 이름
    Engine(&'static str),
}

impl ArchiveKind {
    pub fn label(self) -> &'static str {
        match self {
            ArchiveKind::Zip => "ZIP",
            ArchiveKind::SevenZ => "7Z",
            ArchiveKind::Rar => "RAR",
            ArchiveKind::Tar(Comp::None) => "TAR",
            ArchiveKind::Tar(Comp::Gz) => "TAR.GZ",
            ArchiveKind::Tar(Comp::Bz2) => "TAR.BZ2",
            ArchiveKind::Tar(Comp::Xz) => "TAR.XZ",
            ArchiveKind::Tar(Comp::Zst) => "TAR.ZST",
            ArchiveKind::Tar(Comp::Z) => "TAR.Z",
            ArchiveKind::Tar(Comp::Lzip) => "TAR.LZ",
            ArchiveKind::Tar(Comp::Lzma) => "TAR.LZMA",
            ArchiveKind::Tar(Comp::Lz4) => "TAR.LZ4",
            ArchiveKind::Single(Comp::Z) => "Z",
            ArchiveKind::Single(Comp::Lzip) => "LZ",
            ArchiveKind::Single(Comp::Lzma) => "LZMA",
            ArchiveKind::Single(Comp::Lz4) => "LZ4",
            ArchiveKind::Single(Comp::Gz) => "GZ",
            ArchiveKind::Single(Comp::Bz2) => "BZ2",
            ArchiveKind::Single(Comp::Xz) => "XZ",
            ArchiveKind::Single(Comp::Zst) => "ZST",
            ArchiveKind::Single(Comp::None) => crate::i18n::tr("파일"),
            ArchiveKind::Iso => "ISO",
            ArchiveKind::Engine(n) => crate::engine::label_of(n),
        }
    }
}

/// 작업 제어 + 진행률 (UI 스레드와 작업 스레드 공유). 원자 변수뿐이라 락 없음.
#[derive(Clone, Default)]
pub struct Control {
    cancel: Arc<AtomicBool>,
    /// 일시 멈춤: `check` 가 풀릴 때까지 기다림 (작업 사이의 확인 지점에서만 멈춘다)
    pause: Arc<AtomicBool>,
    pub done: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
    /// 지금 단계 (0 = 본 작업, 1 = 만든 압축 파일 검사, 2 = SHA-256 계산, 3 = 저장 위치로 옮기기). 진행 글자만 바꿈
    pub phase: Arc<std::sync::atomic::AtomicU8>,
    /// 옮기는 곳이 USB 같은 이동식 드라이브인가 (3단계 글자: 「USB로 옮기는 중…」)
    pub removable: Arc<AtomicBool>,
    /// 풀기 안의 세부 단계 (`Step`, 0 = 없음). 실제 코드가 그 단계에 들어갈 때만 바꾼다. 진행 줄 회색 글씨용
    pub step: Arc<std::sync::atomic::AtomicU8>,
    /// 다 쓴(검사한) 파일 수 / 쓸 파일 수 (세부 단계 글씨용)
    pub files_done: Arc<AtomicU64>,
    pub files_total: Arc<AtomicU64>,
    /// 시험용: 있으면 `set_step` 이 들어간 단계를 차례로 적는다 (문구와 실제 단계가 맞는지 확인)
    pub step_log: Option<Arc<std::sync::Mutex<Vec<Step>>>>,
}

/// 풀기 세부 단계. 숫자는 `Control::step` 에 들어가는 값 (HZ_PROF 단계와 같은 자리에서 바꿈)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Step {
    None = 0,
    /// 압축을 풀어 임시 폴더에 쓰는 중 (폴더 만들기 포함)
    Write = 1,
    /// 검사만: 풀어 보며 확인하는 중 (디스크에 쓰지 않음)
    Test = 2,
    /// 닫기 일꾼이 파일 닫기를 끝내길 기다리는 중
    CloseWait = 3,
    /// 폴더 날짜 되돌리기
    FolderTimes = 4,
    /// 임시 폴더에서 제자리로 옮기기
    Place = 5,
    /// 인터넷에서 받은 파일 표시(MOTW) 붙이기 — 압축 파일에 그 표시가 있을 때만
    Motw = 6,
    /// 읽기 전용 등 속성 되돌리기 — 속성이 있는 항목이 있을 때만
    Attrs = 7,
    /// 위험한 이름의 파일을 백신이 막았는지 확인 — 그런 파일이 있을 때만
    AvCheck = 8,
    /// 임시 폴더 정리
    Cleanup = 9,
    /// 압축할 파일 목록을 읽는 중
    Scan = 10,
    /// 디스크에 내려 쓰는 중 (fsync). 이 동안 막대가 끝나 보이지 않게 함
    Flush = 11,
    /// 만든 파일을 조각으로 나누는 중
    Split = 12,
    /// 망가진 목차에서 살릴 항목을 찾는 중
    Salvage = 13,
}

impl Step {
    pub const ALL: [Step; 14] = [Step::None, Step::Write, Step::Test, Step::CloseWait, Step::FolderTimes, Step::Place, Step::Motw, Step::Attrs, Step::AvCheck, Step::Cleanup, Step::Scan, Step::Flush, Step::Split, Step::Salvage];
    pub fn from_u8(v: u8) -> Step {
        Step::ALL.get(v as usize).copied().unwrap_or(Step::None)
    }
}

/// 단계 번호: 다 만든 파일을 저장 위치(다른 드라이브)로 옮겨 쓰는 중
pub const PHASE_SAVE: u8 = 3;
/// 단계 번호: 망가진 목차에서 살릴 항목을 찾는 중 (진행 막대·취소)
pub const PHASE_SALVAGE: u8 = 4;

impl Control {
    pub fn new() -> Self {
        Self::default()
    }
    /// 시험용: 들어간 세부 단계를 `log` 에 차례로 적는 Control
    pub fn with_step_log(log: Arc<std::sync::Mutex<Vec<Step>>>) -> Self {
        Control { step_log: Some(log), ..Self::default() }
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        while self.pause.load(Ordering::Relaxed) && !self.is_cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if self.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    pub fn set_paused(&self, on: bool) {
        self.pause.store(on, Ordering::Relaxed);
    }
    pub fn is_paused(&self) -> bool {
        self.pause.load(Ordering::Relaxed)
    }
    /// 다음 단계로: 진행률을 처음부터
    pub fn begin_phase(&self, phase: u8) {
        self.phase.store(phase, Ordering::Relaxed);
        self.done.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
    }
    /// 세부 단계 바꾸기 (실제로 그 일을 시작할 때만 부름)
    pub fn set_step(&self, s: Step) {
        self.step.store(s as u8, Ordering::Relaxed);
        if let Some(log) = &self.step_log {
            log.lock().unwrap_or_else(|p| p.into_inner()).push(s);
        }
    }
    pub fn step(&self) -> Step {
        Step::from_u8(self.step.load(Ordering::Relaxed))
    }
    pub fn add_file(&self) {
        self.files_done.fetch_add(1, Ordering::Relaxed);
    }
    pub fn phase(&self) -> u8 {
        self.phase.load(Ordering::Relaxed)
    }
    pub fn add_done(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }
    pub fn set_total(&self, n: u64) {
        self.total.store(n, Ordering::Relaxed);
    }
    /// 미리 분모에 둔 몫(reserved)을 실제 값(actual)으로 바꿈. 분모가 진행 밑으로 내려가지 않고, 늘어나는 것은 차이만큼뿐.
    pub fn swap_reserved(&self, reserved: u64, actual: u64) {
        let t = self.total.load(Ordering::Relaxed);
        let d = self.done.load(Ordering::Relaxed);
        self.total.store(t.saturating_sub(reserved).saturating_add(actual).max(d).max(1), Ordering::Relaxed);
    }
    /// 남은 일(내리기·옮기기·표시 붙이기 등)을 진행 분모에 더함. 이미 다 찬 막대가 끝나 보이지 않게.
    pub fn add_total(&self, n: u64) {
        if n > 0 {
            self.total.fetch_add(n, Ordering::Relaxed);
        }
    }
    pub fn fraction(&self) -> f32 {
        let t = self.total.load(Ordering::Relaxed);
        if t == 0 {
            return 0.0;
        }
        (self.done.load(Ordering::Relaxed) as f64 / t as f64).min(1.0) as f32
    }
}

/// 건너뛴 항목과 이유 (심볼릭 링크 등)
#[derive(Clone, Debug)]
pub struct SkipNote {
    pub path: String,
    pub reason: String,
    /// 풀기에서 건너뛴 항목의 종류. 압축·넣기에서는 링크(Symlink)나 장치·파이프 같은 특수 파일일 때만 (잠긴 파일은 None)
    pub entry: Option<EntryKind>,
}

impl SkipNote {
    pub fn new(path: impl Into<String>, reason: impl Into<String>) -> SkipNote {
        SkipNote { path: path.into(), reason: reason.into(), entry: None }
    }

    /// 심볼릭 링크·연결 지점(junction)이라 따라가지 않고 건너뛴 항목인가
    pub fn is_link(&self) -> bool {
        matches!(self.entry, Some(EntryKind::Symlink))
    }

    /// 링크가 아닌 특수 파일(장치·파이프 …)이라 건너뛴 항목인가
    pub fn is_special(&self) -> bool {
        matches!(self.entry, Some(EntryKind::Device | EntryKind::Fifo | EntryKind::Other))
    }
}

/// 크기 숫자를 화면 언어대로. 한국어·영어·일본어·중국어는 소수점 점(`1.5 MB`), de/fr/es/pt/ru/vi/id 는 소수점 쉼표(`1,5 MB`)
/// 단위는 프랑스어 o/Ko/Mo/Go/To, 러시아어 Б/КБ/МБ/ГБ/ТБ. 천 단위 묶음도 언어대로(한·영·일·중은 쉼표, 5자리부터).
/// 명령줄은 언어를 바꾸지 않으므로(늘 한국어) 출력이 그대로이고, 영수증은 이 함수를 쓰지 않는다.
pub fn size_parts(n: u64) -> (f64, usize) {
    let mut v = n as f64;
    let mut i = 0;
    // 반올림하면 1024.0 이 되는 값(1,048,575 B → 「1024.0 KB」)은 다음 단위로 (→ 「1.0 MB」)
    while (v >= 1024.0 || (i > 0 && (v * 10.0).round() >= 10240.0) || (i == 0 && n >= 1024)) && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    (v, i)
}

/// 단위 글자 (0=B … 4=TB), 화면 언어대로
pub fn size_unit(i: usize) -> &'static str {
    size_unit_in(i, crate::i18n::lang())
}

fn size_unit_in(i: usize, code: &str) -> &'static str {
    const EN: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    const FR: [&str; 5] = ["o", "Ko", "Mo", "Go", "To"];
    const RU: [&str; 5] = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
    let i = i.min(4);
    match code {
        "fr" => FR[i],
        "ru" => RU[i],
        _ => EN[i],
    }
}

/// (소수점, 천 단위) 글자
fn num_marks_in(code: &str) -> (char, Option<char>) {
    match code {
        "de" | "es" | "pt" | "vi" | "id" => (',', Some('.')),
        "fr" => (',', Some('\u{202f}')),
        "ru" => (',', Some('\u{a0}')),
        _ => ('.', Some(',')),
    }
}

/// 수를 화면 언어대로 (소수 `decimals` 자리). 천 단위 묶음은 5자리 이상일 때만 (1023 은 그대로, 12 345 처럼)
pub fn local_number(v: f64, decimals: usize) -> String {
    local_number_in(v, decimals, crate::i18n::lang())
}

fn local_number_in(v: f64, decimals: usize, code: &str) -> String {
    let raw = format!("{v:.decimals$}");
    let (dec, group) = num_marks_in(code);
    let (int, frac) = match raw.split_once('.') {
        Some((a, b)) => (a.to_string(), Some(b.to_string())),
        None => (raw.clone(), None),
    };
    let int = match group {
        Some(g) if int.len() >= 5 => {
            let mut out = String::new();
            for (k, ch) in int.chars().enumerate() {
                if k > 0 && (int.len() - k) % 3 == 0 {
                    out.push(g);
                }
                out.push(ch);
            }
            out
        }
        _ => int,
    };
    match frac {
        Some(f) => format!("{int}{dec}{f}"),
        None => int,
    }
}

/// 개수처럼 소수 없는 정수를 화면 언어대로 (5자리부터 천 단위)
pub fn local_count(n: u64) -> String {
    local_number(n as f64, 0)
}

/// 네 자리부터 천 단위를 넣는 정수. 메모 글자 수처럼 작은 수도 묶음이 필요한 곳에 쓴다.
/// 크기·개수 표시의 `local_count` 는 다섯 자리부터만 묶으므로, 그쪽은 바꾸지 않는다.
pub fn local_grouped_int(n: u64) -> String {
    local_grouped_int_in(n, crate::i18n::lang())
}

pub fn local_grouped_int_in(n: u64, code: &str) -> String {
    let s = n.to_string();
    let (_, group) = num_marks_in(code);
    match group {
        Some(g) if s.len() >= 4 => {
            let mut out = String::new();
            for (k, ch) in s.chars().enumerate() {
                if k > 0 && (s.len() - k) % 3 == 0 {
                    out.push(g);
                }
                out.push(ch);
            }
            out
        }
        _ => s,
    }
}

/// 목차 메모 글자 수 표시. 화면 언어의 천 단위 묶음을 네 자리부터 쓴다
/// (ko/en/ja/zh `,` · de/es/pt/id/vi `.` · fr 좁은 칸 · ru 칸).
pub fn memo_char_count(n: usize, max: usize) -> String {
    memo_char_count_in(n, max, crate::i18n::lang())
}

pub fn memo_char_count_in(n: usize, max: usize, code: &str) -> String {
    format!(
        "{} / {}",
        local_grouped_int_in(n.min(max) as u64, code),
        local_grouped_int_in(max as u64, code)
    )
}

/// 천 단위 글자가 들어 있는 입력도 숫자로 읽음
pub fn parse_grouped_int(s: &str) -> Option<f64> {
    let t: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if t.is_empty() { None } else { t.parse().ok() }
}

/// 「10 MB」 같은 단추 글자 (정수 + 단위). 모든 언어에서 숫자와 단위 사이를 한 칸 띄움
pub fn unit_label(n: u64, unit: usize) -> String {
    unit_label_in(n, unit, crate::i18n::lang())
}

fn unit_label_in(n: u64, unit: usize, code: &str) -> String {
    format!("{} {}", local_number_in(n as f64, 0, code), size_unit_in(unit, code))
}

pub fn human_size(n: u64) -> String {
    human_size_in(n, crate::i18n::lang())
}

/// 언어를 정해서 (시험·다른 언어 시험과 겹쳐 돌 때 흔들리지 않게)
pub fn human_size_in(n: u64, code: &str) -> String {
    let (v, i) = size_parts(n);
    if i == 0 {
        format!("{} {}", local_number_in(n as f64, 0, code), size_unit_in(0, code))
    } else {
        format!("{} {}", local_number_in(v, 1, code), size_unit_in(i, code))
    }
}

#[cfg(test)]
mod size_tests {
    fn human_size(n: u64) -> String {
        super::human_size_in(n, "ko")
    }
    #[test]
    fn sizes_read_naturally_at_every_edge() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1), "1 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(1_048_575), "1.0 MB");
        assert_eq!(human_size(1_048_576), "1.0 MB");
        assert_eq!(human_size(1_073_741_823), "1.0 GB");
        assert_eq!(human_size((1u64 << 40) - 1), "1.0 TB");
        assert_eq!(human_size(u64::MAX), "16,777,216.0 TB");
        for n in (0..50).map(|k| 1u64 << k).flat_map(|x| [x.saturating_sub(1), x, x + x / 2]) {
            assert!(!human_size(n).starts_with("1024.0"), "{n} {}", human_size(n));
        }
    }

    #[test]
    fn memo_char_count_follows_ui_language_from_four_digits() {
        assert_eq!(super::memo_char_count_in(0, 5000, "ko"), "0 / 5,000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "ko"), "1,234 / 5,000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "en"), "1,234 / 5,000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "ja"), "1,234 / 5,000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "zh-Hans"), "1,234 / 5,000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "zh-Hant"), "1,234 / 5,000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "de"), "1.234 / 5.000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "es"), "1.234 / 5.000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "pt"), "1.234 / 5.000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "id"), "1.234 / 5.000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "vi"), "1.234 / 5.000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "fr"), "1\u{202f}234 / 5\u{202f}000");
        assert_eq!(super::memo_char_count_in(1234, 5000, "ru"), "1\u{a0}234 / 5\u{a0}000");
        assert_eq!(super::memo_char_count_in(5000, 5000, "ko"), "5,000 / 5,000");
        assert_eq!(super::memo_char_count_in(9000, 5000, "ko"), "5,000 / 5,000");
        assert_eq!(super::local_grouped_int_in(123, "de"), "123");
        assert_eq!(super::local_grouped_int_in(1234, "de"), "1.234");
    }

    #[test]
    fn size_marks_follow_chosen_ui_language_not_process_locale() {
        // de/fr 화면은 소수점 쉼표. 시스템 LANG 이 달라도 고른 화면 언어를 따른다.
        std::env::set_var("LANG", "en_US.UTF-8");
        std::env::set_var("LC_ALL", "en_US.UTF-8");
        assert_eq!(super::human_size_in(1536, "de"), "1,5 KB");
        assert_eq!(super::human_size_in(1536, "fr"), "1,5 Ko");
        assert_eq!(super::human_size_in(1536, "ko"), "1.5 KB");
        assert_eq!(super::human_size_in(1536, "en"), "1.5 KB");
        assert_eq!(super::human_size_in(1536, "ja"), "1.5 KB");
        assert_eq!(super::human_size_in(1536, "zh-Hans"), "1.5 KB");
        assert_eq!(super::human_size_in(1536, "zh-Hant"), "1.5 KB");
        assert_eq!(super::human_size_in(1536, "es"), "1,5 KB");
        assert_eq!(super::human_size_in(1536, "pt"), "1,5 KB");
        assert_eq!(super::human_size_in(1536, "vi"), "1,5 KB");
        assert_eq!(super::human_size_in(1536, "id"), "1,5 KB");
        assert_eq!(super::human_size_in(1536, "ru"), "1,5 КБ");
        assert_eq!(super::local_number_in(12_500.0, 0, "de"), "12.500");
        assert_eq!(super::local_number_in(12_500.0, 0, "es"), "12.500");
        assert_eq!(super::local_number_in(12_500.0, 0, "pt"), "12.500");
        assert_eq!(super::local_number_in(12_500.0, 0, "vi"), "12.500");
        assert_eq!(super::local_number_in(12_500.0, 0, "id"), "12.500");
        assert_eq!(super::local_number_in(12_500.0, 0, "fr"), "12\u{202f}500");
        assert_eq!(super::local_number_in(12_500.0, 0, "ru"), "12\u{a0}500");
        assert_eq!(super::local_number_in(12_500.0, 0, "ko"), "12,500");
        assert_eq!(super::local_number_in(12_500.0, 0, "en"), "12,500");
        assert_eq!(super::local_number_in(12_500.0, 0, "ja"), "12,500");
        assert_eq!(super::local_number_in(12_500.0, 0, "zh-Hans"), "12,500");
        assert_eq!(super::local_number_in(12_500.0, 0, "zh-Hant"), "12,500");
        // 날짜는 로캘과 무관하게 YYYY-MM-DD HH:MM
        let st = super::Stamp { year: 2026, month: 11, day: 22, hour: 20, minute: 7, second: 0, nanos: 0 };
        assert_eq!(st.to_string(), "2026-11-22 20:07");
        // 5자리부터 천 단위. 한국어·영어는 쉼표, 독일어는 점
        assert_eq!(super::local_number_in(1_250.0, 0, "ko"), "1250");
        assert_eq!(super::local_number_in(12_500.0, 0, "ko"), "12,500");
        assert_eq!(super::local_number_in(125_000.0, 0, "ko"), "125,000");
        assert_eq!(super::local_number_in(1_250_000.0, 0, "en"), "1,250,000");
        assert_eq!(super::local_number_in(1_250_000.0, 0, "de"), "1.250.000");
        assert_eq!(super::human_size_in(u64::MAX, "de"), "16.777.216,0 TB");
        assert_eq!(super::parse_grouped_int("1,250,000"), Some(1_250_000.0));
        assert_eq!(super::parse_grouped_int("1.250.000"), Some(1_250_000.0));
    }

    #[test]
    fn unit_labels_put_a_space_before_the_unit() {
        // 붙여 쓰던 「10MB」「500MB」를 띄움. 언어를 인자로 주어 다른 시험과 겹쳐도 흔들리지 않게
        assert_eq!(super::unit_label_in(10, 2, "ko"), "10 MB");
        assert_eq!(super::unit_label_in(500, 2, "ko"), "500 MB");
        assert_eq!(super::unit_label_in(4, 3, "ko"), "4 GB");
        assert_eq!(super::unit_label_in(10, 2, "de"), "10 MB");
        assert_eq!(super::unit_label_in(10, 2, "fr"), "10 Mo");
        assert_eq!(super::local_number_in(500_000.0, 0, "ko"), "500,000");
        assert_eq!(super::local_number_in(1023.0, 0, "ko"), "1023");
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn add_total_keeps_fraction_below_full_until_tail_is_done() {
        let c = Control::new();
        c.set_total(100);
        c.add_done(100);
        assert!((c.fraction() - 1.0).abs() < f32::EPSILON);
        c.add_total(20);
        assert!(c.fraction() < 1.0);
        assert!((c.fraction() - 100.0 / 120.0).abs() < 1e-6);
        c.add_done(20);
        assert!((c.fraction() - 1.0).abs() < f32::EPSILON);
        assert_eq!(c.done.load(Ordering::Relaxed), 120);
        assert_eq!(c.total.load(Ordering::Relaxed), 120);
    }

    #[test]
    fn fraction_is_zero_when_total_is_unknown() {
        let c = Control::new();
        c.add_done(10);
        assert_eq!(c.fraction(), 0.0);
    }
}
