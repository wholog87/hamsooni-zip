//! 압축 폭탄 방어 한도. 헤더 값은 믿지 않고, 실제로 쓰는 바이트도 스트리밍으로 센다.
//!

//! 예전에는 32GB(전체)·16GB(한 파일)를 넘으면 무조건 거부했다 (경쟁 앱 조사에서 '큰 백업을 못 푼다'는 불만).
//! 이제 고정 한도 대신 **남은 디스크 공간**으로 막고, 아주 큰 파일·아주 높은 압축률은 **물어본 뒤** 푼다.
//! 헤더보다 많이 나오는 데이터(조작)와 공간 부족은 물어보지 않고 언제나 멈춘다.

#[derive(Clone, Debug)]
pub struct Limits {
    pub zip_names: crate::zipname::NameEncoding,
    /// 맥 전용 보조 파일도 그대로 풀지
    pub keep_mac_files: bool,
    /// 전체 압축 해제 크기 절대 상한 (기본: 없음 — 남은 디스크 공간이 실제 한도). 시험·특수 용도로만 줄인다.
    pub max_total_bytes: u64,
    /// 항목 하나의 압축 해제 크기 절대 상한 (기본: 없음)
    pub max_entry_bytes: u64,
    /// 항목 개수 절대 상한 (메모리로 정함: 넘으면 언제나 멈춤)
    pub max_entries: usize,
    /// 항목이 이보다 많으면 "파일이 아주 많아요. 그래도 풀까요?" 하고 물어봄
    pub many_entries: usize,
    /// 사용자가 '파일이 아주 많아요' 질문에 '풀기'를 골랐음
    pub allow_many: bool,
    /// 항목별 압축률 상한 (압축 해제 / 압축 크기) — 넘으면 물어봄
    pub max_ratio: u64,
    /// 전체 압축률 상한 (압축 해제 합계 / 압축 파일 크기) — 넘으면 물어봄
    pub max_total_ratio: u64,
    /// 압축률 검사는 이 크기 이상 풀렸을 때부터 (보통 파일 오탐 방지: 몇 GB 는 풀려야 따짐)
    pub ratio_min_bytes: u64,
    /// 압축률이 한도를 넘으면 이 크기부터 물어봄 (기본 1GiB). 실제로 쓰는 시작 크기는 이 값과 `ratio_min_bytes` 중 작은 쪽 ([`Limits::ratio_floor`]).
    /// gzip 은 아무리 같은 값이 이어져도 약 1030배까지만 줄어서, 약 2MB 짜리 tar.gz 가 2GB 로 풀려도 4GiB 아래라 묻지 않고 풀리던 것을 막는다
    pub ratio_ask_bytes: u64,
    /// 풀 크기가 이보다 크면 "아주 큰 파일이에요. 그래도 풀까요?" 하고 물어봄
    pub big_bytes: u64,
    /// 사용자가 '아주 큰 파일' 질문에 '풀기'를 골랐음
    pub allow_big: bool,
    /// 사용자가 '압축률이 아주 높아요' 질문에 '풀기'를 골랐음
    pub allow_ratio: bool,
    /// 목록 단계(안에 든 압축 파일을 임시로 꺼내 보기 등)에서 물어볼 수 없을 때의 상한
    pub listing_cap_bytes: u64,
    /// 경로 길이 상한 (윈도우 기준 UTF-16 글자 수)
    pub max_path_units: usize,
    /// 폴더 깊이 상한
    pub max_depth: usize,
    /// 시험용: 남은 디스크 공간을 이 값으로 본다 (None = 실제 드라이브에서 읽음)
    pub free_space_override: Option<u64>,
    /// 목록을 읽을 때 임시 파일을 하나도 만들지 않기 (압축 파일 정리 — 흔적 없음). 꺼내 봐야 하는 형식은 오류로
    pub listing_no_temp: bool,
}

pub const GIB: u64 = 1 << 30;

static KEEP_MAC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 설정의 '맥 전용 보조 파일도 풀기'. 이후 만드는 `Limits::default` 가 따른다.
pub fn set_keep_mac_files(on: bool) {
    KEEP_MAC.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// 항목 하나에 목록·계획·이름 확인으로 드는 메모리를 넉넉히 1KiB 로 잡고, 실제 메모리의 절반까지만 쓴다.
/// (최소 100만 개, 최대 2천만 개.) 메모리를 읽을 수 없으면 200만 개.
pub fn hard_entry_cap() -> usize {
    static CAP: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *CAP.get_or_init(|| match crate::diag::sys::ram_now().0 {
        Some(total) => ((total / 2 / 1024) as usize).clamp(1_000_000, 20_000_000),
        None => 2_000_000,
    })
}

/// 디스크에 꼭 남겨 둘 여유 (윈도우·다른 프로그램이 숨 쉴 공간)
pub const DISK_RESERVE: u64 = 256 << 20;
/// 윈도우가 깔린 드라이브는 더 넉넉히 1GB (가득 차면 윈도우 자체가 불안정해짐)
pub const SYSTEM_DISK_RESERVE: u64 = 1 << 30;

/// 이 경로가 있는 드라이브에 남겨 둘 여유 — 시스템 드라이브면 1GB, 아니면 256MB
pub fn reserve_near(p: &std::path::Path) -> u64 {
    // 리눅스(시험·개발)에서는 시험용 HZ_FAKE_SYSTEM_DRIVE 가 있을 때만 1GB — 그 밖에는 예전처럼 256MB
    #[cfg(not(windows))]
    if std::env::var_os("HZ_FAKE_SYSTEM_DRIVE").is_none() {
        return DISK_RESERVE;
    }
    if crate::platform::same_volume(p, &crate::platform::system_drive()) {
        SYSTEM_DISK_RESERVE
    } else {
        DISK_RESERVE
    }
}

static CONFIRM_BIG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(32 * GIB);
static CONFIRM_MANY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(500_000);

/// 상세 모드에서 정한 풀기 확인 기준. 0 이 아닌 값만 적용.
pub fn set_confirm_thresholds(big_bytes: u64, many_entries: u64) {
    CONFIRM_BIG.store(big_bytes.max(1), std::sync::atomic::Ordering::Relaxed);
    CONFIRM_MANY.store((many_entries.max(1) as usize).max(1), std::sync::atomic::Ordering::Relaxed);
}

impl Limits {
    /// 압축률이 한도(`max_ratio`·`max_total_ratio`)를 넘는지 따지기 시작하는 풀린 크기
    pub fn ratio_floor(&self) -> u64 {
        self.ratio_min_bytes.min(self.ratio_ask_bytes)
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            zip_names: Default::default(),
            keep_mac_files: KEEP_MAC.load(std::sync::atomic::Ordering::Relaxed),
            max_total_bytes: u64::MAX,
            max_entry_bytes: u64::MAX,
            max_entries: hard_entry_cap(),
            many_entries: CONFIRM_MANY.load(std::sync::atomic::Ordering::Relaxed),
            allow_many: false,
            max_ratio: 1000,
            max_total_ratio: 1000,
            ratio_min_bytes: 4 * GIB,
            ratio_ask_bytes: GIB,
            big_bytes: CONFIRM_BIG.load(std::sync::atomic::Ordering::Relaxed),
            allow_big: false,
            allow_ratio: false,
            listing_cap_bytes: 32 * GIB,
            max_path_units: 32_000,
            max_depth: 64,
            free_space_override: None,
            listing_no_temp: false,
        }
    }
}
