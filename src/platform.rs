//! 플랫폼 의존 기능 (Windows 에서만 실제 동작, 그 외에는 안전한 no-op).

use crate::model::Stamp;
use std::fs::File;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ---------- 날짜 계산 (외부 크레이트 없이) ----------

pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn civil_to_unix(s: &Stamp) -> i64 {
    days_from_civil(s.year as i64, s.month as i64, s.day as i64) * 86400
        + s.hour as i64 * 3600
        + s.minute as i64 * 60
        + s.second as i64
}

fn unix_to_civil(t: i64) -> Stamp {
    let days = t.div_euclid(86400);
    let rem = t.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    Stamp {
        year: y.clamp(1601, 9999) as u16,
        month: m as u8,
        day: d as u8,
        hour: (rem / 3600) as u8,
        minute: (rem % 3600 / 60) as u8,
        second: (rem % 60) as u8,
        nanos: 0,
    }
}

/// ZIP/7Z 의 "로컬 시각" 도장 → 실제 시각(SystemTime). Windows 는 시스템 시간대를 적용.
pub fn stamp_to_system_time(s: &Stamp) -> Option<SystemTime> {
    if s.month == 0 || s.day == 0 {
        return None;
    }
    let local = civil_to_unix(s);
    let utc = local_to_utc(local);
    let ns = Duration::from_nanos(u64::from(s.nanos.min(999_999_999)));
    if utc >= 0 {
        UNIX_EPOCH.checked_add(Duration::from_secs(utc as u64))?.checked_add(ns)
    } else {
        // 1970년 이전 (옛 tar 등). 윈도우 파일 시각은 1601년부터라 그보다 앞이면 시각을 쓰지 않는다.
        if utc < UNIX_MIN_SECS {
            return None;
        }
        UNIX_EPOCH.checked_sub(Duration::from_secs(utc.unsigned_abs()))?.checked_add(ns)
    }
}

/// 다룰 수 있는 시각 범위 (윈도우 FILETIME 1601-01-01 ~ 9999-12-31)
pub const UNIX_MIN_SECS: i64 = -11_644_473_600;
pub const UNIX_MAX_SECS: i64 = 253_402_300_799;

/// 윈도우 FILETIME(1601년부터 100ns 단위, 믿을 수 없는 값) → 도장. 0 이나 범위 밖이면 None
pub fn filetime_to_stamp(ft: u64) -> Option<Stamp> {
    if ft == 0 {
        return None;
    }
    let secs = i64::try_from(ft / 10_000_000).ok()? + UNIX_MIN_SECS;
    let mut s = unix_secs_to_stamp(secs)?;
    s.nanos = (ft % 10_000_000) as u32 * 100;
    Some(s)
}

/// 예약 압축: 지금 이 PC 의 벽시계 시각을 「UTC 인 척한 초」로 (날짜·요일·시각 계산용)
pub fn local_now_secs() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0).clamp(UNIX_MIN_SECS, UNIX_MAX_SECS);
    utc_to_local(now)
}

/// `local_now_secs` 같은 벽시계 초 → 도장
pub fn local_secs_stamp(t: i64) -> Stamp {
    unix_to_civil(t)
}

/// plan2 5: 지금 이 PC 시각과 UTC 와의 차이(분). 영수증 「만든 때」용
pub fn now_local_with_offset() -> (Stamp, i32) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0).clamp(UNIX_MIN_SECS, UNIX_MAX_SECS);
    let loc = utc_to_local(now);
    (unix_to_civil(loc), ((loc - now) / 60) as i32)
}

/// 압축 파일에 적힌 유닉스 초(믿을 수 없는 값) → 도장. 범위 밖이면 None (꺼지지 않게: )
pub fn unix_secs_to_stamp(secs: i64) -> Option<Stamp> {
    if !(UNIX_MIN_SECS..=UNIX_MAX_SECS).contains(&secs) {
        return None;
    }
    Some(unix_to_civil(utc_to_local(secs)))
}

/// 실제 시각 → 로컬 시각 도장 (ZIP 에 기록·목록 표시용)
pub fn system_time_to_stamp(t: SystemTime) -> Stamp {
    let (secs, nanos) = match t.duration_since(UNIX_EPOCH) {
        Ok(d) => (i64::try_from(d.as_secs()).unwrap_or(UNIX_MAX_SECS), d.subsec_nanos()),
        Err(e) => {
            // 1970년 이전: -1.3초 = -2초 + 0.7초
            let d = e.duration();
            let s = i64::try_from(d.as_secs()).map(|s| -s).unwrap_or(UNIX_MIN_SECS);
            if d.subsec_nanos() == 0 { (s, 0) } else { (s.saturating_sub(1), 1_000_000_000 - d.subsec_nanos()) }
        }
    };
    let c = secs.clamp(UNIX_MIN_SECS, UNIX_MAX_SECS);
    let mut st = unix_to_civil(utc_to_local(c));
    st.nanos = if c == secs { nanos } else { 0 };
    st
}

#[cfg(windows)]
fn local_to_utc(local: i64) -> i64 {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::TzSpecificLocalTimeToSystemTime;
    let s = unix_to_civil(local);
    let st = SYSTEMTIME {
        wYear: s.year,
        wMonth: s.month as u16,
        wDayOfWeek: 0,
        wDay: s.day as u16,
        wHour: s.hour as u16,
        wMinute: s.minute as u16,
        wSecond: s.second as u16,
        wMilliseconds: 0,
    };
    let mut out: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: 유효한 포인터 2개, 시간대 포인터 null = 현재 시스템 시간대
    let ok = unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &st, &mut out) };
    if ok == 0 {
        return local;
    }
    civil_to_unix(&Stamp {
        year: out.wYear,
        month: out.wMonth as u8,
        day: out.wDay as u8,
        hour: out.wHour as u8,
        minute: out.wMinute as u8,
        second: out.wSecond as u8,
        nanos: 0,
    })
}

#[cfg(windows)]
fn utc_to_local(utc: i64) -> i64 {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let s = unix_to_civil(utc);
    let st = SYSTEMTIME {
        wYear: s.year,
        wMonth: s.month as u16,
        wDayOfWeek: 0,
        wDay: s.day as u16,
        wHour: s.hour as u16,
        wMinute: s.minute as u16,
        wSecond: s.second as u16,
        wMilliseconds: 0,
    };
    let mut out: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: 위와 동일
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &st, &mut out) };
    if ok == 0 {
        return utc;
    }
    civil_to_unix(&Stamp {
        year: out.wYear,
        month: out.wMonth as u8,
        day: out.wDay as u8,
        hour: out.wHour as u8,
        minute: out.wMinute as u8,
        second: out.wSecond as u8,
        nanos: 0,
    })
}

#[cfg(not(windows))]
fn local_to_utc(local: i64) -> i64 {
    local // 개발용(Linux): UTC 로 취급
}
#[cfg(not(windows))]
fn utc_to_local(utc: i64) -> i64 {
    utc
}

// ---------- 스레드 우선순위 ----------

/// 작업 스레드 시작 시 호출: 배경 모드(CPU·I/O·메모리 우선순위 낮춤). 실패하면 BELOW_NORMAL.
/// 스레드가 끝나면 자동으로 사라지므로 되돌릴 필요 없음.
/// 작업 스레드 우선순위: CPU 만 '보통보다 낮게'(-1). 디스크 I/O 우선순위는 보통 그대로.
/// 예전엔 THREAD_MODE_BACKGROUND_BEGIN(0x10000) 을 썼는데, 이건 I/O 우선순위를 '매우 낮음'으로 내려
/// 다른 프로그램이 디스크를 조금만 써도 풀기가 0.4~0.6 MB/s 로 굶었다 (명령줄 10.7초 ↔ 화면 1분 이상).
/// 사용자가 직접 누른 작업이라 색인 같은 배경 작업 등급은 맞지 않는다. CPU 만 낮춰 다른 프로그램을 방해하지 않는다.
pub const WORKER_THREAD_PRIORITY: i32 = -1; // THREAD_PRIORITY_BELOW_NORMAL

pub fn lower_current_thread_priority() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
        // SAFETY: GetCurrentThread 는 의사 핸들(항상 유효)을 돌려준다.
        unsafe {
            SetThreadPriority(GetCurrentThread(), WORKER_THREAD_PRIORITY);
        }
    }
}

/// 지금 스레드의 CPU 우선순위 (윈도우 값, 보통 = 0). 윈도우가 아니면 0.
pub fn current_thread_priority() -> i32 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
        // SAFETY: GetCurrentThread 는 의사 핸들(항상 유효)을 돌려준다.
        let p = unsafe { GetThreadPriority(GetCurrentThread()) };
        if p == 0x7FFF_FFFF { 0 } else { p }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// 지금 스레드의 CPU 우선순위를 `p` 로 (0 이면 아무것도 안 함)
pub fn set_current_thread_priority(_p: i32) {
    #[cfg(windows)]
    if _p != 0 {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
        // SAFETY: 위와 같음
        unsafe {
            SetThreadPriority(GetCurrentThread(), _p);
        }
    }
    #[cfg(not(windows))]
    {}
}

/// 지금 스레드의 CPU 우선순위를 새로 만든 일꾼 스레드에 그대로 옮기는 함수를 돌려준다.
/// 화면에서 시작한 작업은 '보통보다 낮게' 이므로 7Z 병렬 풀기 일꾼도 같게 맞춘다 (명령줄은 보통 그대로).
pub fn inherit_thread_priority() -> Box<dyn FnOnce() + Send> {
    let p = current_thread_priority();
    Box::new(move || {
        set_current_thread_priority(p);
        prep_worker_cpu();
    })
}

/// 예약 압축(`--run-schedule`)처럼 사람이 앞에서 기다리지 않는 작업이면 true
static SCHEDULED_JOB: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `--run-schedule` 진입에서 한 번 켠다. 밤 백업·예약은 배터리에서 절전을 유지하기 위함
pub fn mark_scheduled_job() {
    SCHEDULED_JOB.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_scheduled_job() -> bool {
    SCHEDULED_JOB.load(std::sync::atomic::Ordering::Relaxed)
}

/// 예약 작업이면서 배터리로 돌아가면 성능 CPU(EcoQoS 해제·낮은 등급 회피)를 쓰지 않는다.
/// 어댑터로 하는 예약(밤 백업)과, 사람이 누른 압축은 성능을 쓴다.
pub fn use_performance_cpu(scheduled: bool, on_battery: bool) -> bool {
    !scheduled || !on_battery
}

/// 지금 배터리를 쓰는지. 데스크톱·알 수 없음·실패는 false(어댑터로 봄)
pub fn running_on_battery() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut s = SYSTEM_POWER_STATUS::default();
        // SAFETY: 스택 구조체 포인터. ACLineStatus 0 = 배터리, 1 = 어댑터, 255 = 모름
        let ok = unsafe { GetSystemPowerStatus(&mut s) };
        ok != 0 && s.ACLineStatus == 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 작업 일꾼 CPU: 절전 제한(EcoQoS)을 끄고, 효율 등급이 세 단계 이상이면 가장 낮은 등급은 피한다.
/// 제조사 이름은 보지 않는다. 윈도우 `EfficiencyClass` 와 CPU set 만 쓴다
/// (Intel P/E, AMD Zen5/Zen5c 같이 등급이 다른 논리 프로세서에 동일하게 적용).
/// 등급이 하나뿐이면(일반 Ryzen·SMT·여러 CCD) CPU set 은 건드리지 않는다.
/// 예약 작업이 배터리면 끄지 않는다(밤 백업·절전).
pub fn prep_worker_cpu() {
    #[cfg(windows)]
    {
        if !use_performance_cpu(is_scheduled_job(), running_on_battery()) {
            return;
        }
        disable_thread_execution_throttling();
        apply_non_lowest_efficiency_cpu_sets();
    }
}

/// 압축 일꾼용 이름. `prep_worker_cpu` 와 같다
pub fn prep_encode_worker_cpu() {
    prep_worker_cpu();
}

/// 벤치·기록용: 이 프로세스에서 본 효율 등급 요약 (없으면 빈 문자열)
pub fn encode_cpu_summary() -> String {
    #[cfg(windows)]
    {
        encode_cpu_plan().summary.clone()
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}

#[cfg(windows)]
fn disable_thread_execution_throttling() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadInformation, ThreadPowerThrottling,
        THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        THREAD_POWER_THROTTLING_STATE,
    };
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    // SAFETY: 의사 핸들과 스택의 고정 크기 구조체. 구형 윈도우는 실패해도 그냥 둠
    unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&state as *const THREAD_POWER_THROTTLING_STATE).cast(),
            std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

/// 한 핵심의 (그룹, 마스크, 효율 등급)
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CoreClass {
    group: u16,
    mask: usize,
    class: u8,
}

/// 가장 낮은 효율 등급만 뺀 그룹 마스크. 등급이 3개 미만이면 None (CPU set 을 바꾸지 않음)
#[cfg(any(windows, test))]
fn masks_excluding_lowest(cores: &[CoreClass]) -> Option<Vec<(u16, usize)>> {
    if cores.is_empty() {
        return None;
    }
    let mut classes: Vec<u8> = cores.iter().map(|c| c.class).collect();
    classes.sort_unstable();
    classes.dedup();
    if classes.len() < 3 {
        return None;
    }
    let lowest = classes[0];
    let mut by_group: Vec<(u16, usize)> = Vec::new();
    for c in cores {
        if c.class == lowest || c.mask == 0 {
            continue;
        }
        if let Some(e) = by_group.iter_mut().find(|(g, _)| *g == c.group) {
            e.1 |= c.mask;
        } else {
            by_group.push((c.group, c.mask));
        }
    }
    if by_group.is_empty() { None } else { Some(by_group) }
}

#[cfg(any(windows, test))]
fn summarize_cores(cores: &[CoreClass], dropped_lowest: bool) -> String {
    let mut counts: Vec<(u8, usize)> = Vec::new();
    for c in cores {
        let n = c.mask.count_ones() as usize;
        if let Some(e) = counts.iter_mut().find(|(k, _)| *k == c.class) {
            e.1 += n;
        } else {
            counts.push((c.class, n));
        }
    }
    counts.sort_unstable_by_key(|(k, _)| *k);
    let parts: Vec<String> = counts.iter().map(|(k, n)| format!("{k}:{n}")).collect();
    format!(
        "classes={} drop_lowest={} qos=off",
        parts.join(","),
        i32::from(dropped_lowest)
    )
}

#[cfg(windows)]
struct EncodeCpuPlan {
    masks: Option<Vec<(u16, usize)>>,
    summary: String,
}

#[cfg(windows)]
fn encode_cpu_plan() -> &'static EncodeCpuPlan {
    use std::sync::OnceLock;
    static PLAN: OnceLock<EncodeCpuPlan> = OnceLock::new();
    PLAN.get_or_init(|| {
        let cores = read_processor_efficiency_classes();
        let masks = masks_excluding_lowest(&cores);
        let summary = summarize_cores(&cores, masks.is_some());
        EncodeCpuPlan { masks, summary }
    })
}

#[cfg(windows)]
fn apply_non_lowest_efficiency_cpu_sets() {
    use windows_sys::Win32::System::SystemInformation::GROUP_AFFINITY;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadSelectedCpuSetMasks};
    let Some(masks) = encode_cpu_plan().masks.as_ref() else { return };
    let aff: Vec<GROUP_AFFINITY> = masks
        .iter()
        .map(|(group, mask)| GROUP_AFFINITY { Mask: *mask, Group: *group, Reserved: [0; 3] })
        .collect();
    if aff.is_empty() {
        return;
    }
    // SAFETY: 현재 스레드 의사 핸들, aff 는 호출 동안 유지. 미지원이면 그냥 둠
    unsafe {
        SetThreadSelectedCpuSetMasks(GetCurrentThread(), aff.as_ptr(), aff.len() as u16);
    }
}

#[cfg(windows)]
fn read_processor_efficiency_classes() -> Vec<CoreClass> {
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError};
    use windows_sys::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, RelationProcessorCore,
    };
    // 유니온 전체 크기만큼을 최소 레코드로 쓰면 안 됨. 먼저 넉넉한 버퍼로 읽고, 모자르면 늘린다.
    let mut needed: u32 = 16 * 1024;
    for _ in 0..3 {
        let mut buf = vec![0u8; needed as usize];
        let mut len = needed;
        // SAFETY: buf 는 len 바이트, 길이 포인터는 유효
        let ok = unsafe {
            GetLogicalProcessorInformationEx(RelationProcessorCore, buf.as_mut_ptr().cast(), &mut len)
        };
        if ok != 0 {
            return parse_processor_core_classes(&buf[..len as usize]);
        }
        if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || len <= needed {
            return Vec::new();
        }
        needed = len;
    }
    Vec::new()
}

/// 레코드는 `Size` 만 믿는다. 러스트 유니온 전체 크기(큰 Cache/Group 멤버)보다 실제 핵 레코드가 작다.
#[cfg(any(windows, test))]
fn parse_processor_core_classes(buf: &[u8]) -> Vec<CoreClass> {
    const HDR: usize = 8; // Relationship i32 + Size u32
    const PROC: usize = 8; // union starts here
    const GROUP_COUNT_OFF: usize = PROC + 22;
    const GROUP_MASK_OFF: usize = PROC + 24;
    const GROUP_AFF: usize = 16;
    let rel_core: i32 = 0; // RelationProcessorCore
    let mut cores = Vec::new();
    let mut off = 0usize;
    while off + HDR <= buf.len() {
        let relationship = i32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
        let size = u32::from_le_bytes(buf[off + 4..off + 8].try_into().unwrap()) as usize;
        if size < HDR + 24 + GROUP_AFF || off + size > buf.len() {
            break;
        }
        if relationship == rel_core {
            let class = buf[off + PROC + 1];
            let group_count = u16::from_le_bytes(
                buf[off + GROUP_COUNT_OFF..off + GROUP_COUNT_OFF + 2].try_into().unwrap(),
            ) as usize;
            let mut ga = off + GROUP_MASK_OFF;
            for _ in 0..group_count.clamp(1, 8) {
                if ga + GROUP_AFF > off + size {
                    break;
                }
                let mask = usize::from_le_bytes(buf[ga..ga + 8].try_into().unwrap());
                let group = u16::from_le_bytes(buf[ga + 8..ga + 10].try_into().unwrap());
                if mask != 0 {
                    cores.push(CoreClass { group, mask, class });
                }
                ga += GROUP_AFF;
            }
        }
        off += size;
    }
    cores
}


// ---------- DLL 가로채기 막기 (실기) ----------
/// 실행 파일 옆(받은 폴더·다운로드 폴더)에 같은 이름의 가짜 DLL 이 있어도 읽지 않게, DLL 은 System32 에서만 찾는다.
/// main 맨 앞에서 부른다. 윈도우가 늘 쓰는 DLL(KnownDLLs) 밖의 것들(dwmapi·uxtheme·opengl32 등)은 빌드 때
/// 미리 읽지 않게(delay-load) 해 두었으므로, 이 설정 뒤에 처음 쓸 때 System32 에서 읽힌다. 돌려주는 값: 설정됐는지
pub fn harden_dll_search() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::LibraryLoader::{SetDefaultDllDirectories, SetDllDirectoryW, LOAD_LIBRARY_SEARCH_SYSTEM32};
        // 현재 폴더도 찾는 곳에서 뺀다 (빈 문자열)
        let empty = [0u16];
        // SAFETY: NUL 로 끝나는 빈 문자열, 단순 설정 호출
        unsafe { SetDllDirectoryW(empty.as_ptr()) };
        // SAFETY: 플래그 값만 넘김
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) != 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 예약 실행(`--run-schedule`, 화면 없음) 프로세스만 단단히: 예약 암호를 메모리에 들고 있으므로
/// ① 같은 사용자의 다른 프로그램이 이 프로세스 메모리를 읽거나 쓰지 못하게 프로세스 권한(DACL)을 좁히고
/// ② 네트워크 폴더·낮은 무결성 DLL 을 읽지 않고 System32 DLL 을 먼저 쓰며 ③ 옛 확장 지점(AppInit DLL·전역 훅 등)을 끈다.
/// 잘못된 핸들 검사(strict handle)는 넣지 않음: 우리 실수가 있으면 이유 없이 꺼질 수 있어서.
/// 관리자(디버그 권한)는 막을 수 없음. 돌려주는 값: 적용된 항목 비트 (1 권한, 2 DLL 읽기, 4 확장 지점)
pub fn harden_unattended_process() -> u32 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
        use windows_sys::Win32::Security::SetKernelObjectSecurity;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessMitigationPolicy};
        const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
        // ProcessImageLoadPolicy = 10: NoRemoteImages | NoLowMandatoryLabelImages | PreferSystem32Images
        const IMAGE_LOAD: i32 = 10;
        const IMAGE_FLAGS: u32 = 0x1 | 0x2 | 0x4;
        // ProcessExtensionPointDisablePolicy = 6: DisableExtensionPoints
        const EXT_POINT: i32 = 6;
        let mut done = 0u32;
        if let Some(sid) = current_user_sid() {
            // 사용자·소유자: 끝내기·상태 보기·기다리기만 (0x101001). 메모리 읽기/쓰기·스레드 넣기·권한 바꾸기 없음
            let sddl = format!("D:P(A;;0x101001;;;{sid})(A;;0x101001;;;OW)(A;;GA;;;SY)");
            let w: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
            let mut sd: *mut core::ffi::c_void = std::ptr::null_mut();
            // SAFETY: NUL 로 끝나는 SDDL, 돌려받은 설명자는 LocalFree 로 놓음
            unsafe {
                if ConvertStringSecurityDescriptorToSecurityDescriptorW(w.as_ptr(), 1, &mut sd, std::ptr::null_mut()) != 0 && !sd.is_null() {
                    if SetKernelObjectSecurity(GetCurrentProcess(), DACL_SECURITY_INFORMATION, sd) != 0 {
                        done |= 1;
                    }
                    let _ = LocalFree(sd.cast());
                }
            }
        }
        let img: u32 = IMAGE_FLAGS;
        // SAFETY: 4바이트 정책 구조체 (비트 필드)
        if unsafe { SetProcessMitigationPolicy(IMAGE_LOAD, (&img as *const u32).cast(), 4) } != 0 {
            done |= 2;
        }
        let ext: u32 = 0x1;
        // SAFETY: 위와 같음
        if unsafe { SetProcessMitigationPolicy(EXT_POINT, (&ext as *const u32).cast(), 4) } != 0 {
            done |= 4;
        }
        done
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// 이 프로세스에 디버거가 붙어 있는지 (IsDebuggerPresent · CheckRemoteDebuggerPresent).
/// 예약 암호를 풀기 전에만 본다. 숨기는 디버거·커널 디버거는 못 찾을 수 있어 수고를 늘리는 정도다.
pub fn debugger_attached() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{CheckRemoteDebuggerPresent, IsDebuggerPresent};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: 인자 없는 조회 / 우리 프로세스 손잡이와 지역 변수 주소
        unsafe {
            if IsDebuggerPresent() != 0 {
                return true;
            }
            let mut b: windows_sys::core::BOOL = 0;
            CheckRemoteDebuggerPresent(GetCurrentProcess(), &mut b) != 0 && b != 0
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 윈도우 보안 센터가 아는 백신(Defender·V3·알약 등 등록된 모든 백신)의 실시간 보호 상태를 읽기만 한다.
/// Some(true) = 꺼짐·주의(POOR·SNOOZE), Some(false) = 켜짐, None = 알 수 없음(API 없음·서버 윈도우·감시 안 함).
/// 진단·검사는 하지 않는다. 읽지 못하면 None 으로 조용히 넘어간다.
pub fn antivirus_off() -> Option<bool> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
        const WSC_SECURITY_PROVIDER_ANTIVIRUS: u32 = 0x4;
        type Health = unsafe extern "system" fn(u32, *mut i32) -> i32;
        let name: Vec<u16> = "wscapi.dll".encode_utf16().chain(Some(0)).collect();
        // SAFETY: System32 에서만 읽고, 이름으로 찾은 함수를 문서의 형태로 부름
        unsafe {
            let m = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if m.is_null() {
                return None;
            }
            let f = GetProcAddress(m, c"WscGetSecurityProviderHealth".as_ptr().cast())?;
            let f: Health = std::mem::transmute(f);
            let mut h: i32 = -1;
            if f(WSC_SECURITY_PROVIDER_ANTIVIRUS, &mut h) < 0 {
                return None;
            }
            // 0 GOOD, 1 NOTMONITORED, 2 POOR, 3 SNOOZE
            match h {
                0 => Some(false),
                2 | 3 => Some(true),
                _ => None,
            }
        }
    }
    #[cfg(not(windows))]
    {
        match std::env::var("HZ_FAKE_AV").ok().as_deref() {
            Some("off") => Some(true),
            Some("on") => Some(false),
            _ => None,
        }
    }
}

/// 빌드 때 미리 읽지 않게(delay-load) 하는 DLL — KnownDLLs 가 아니어서 exe 옆 같은 이름 파일이 먼저 읽힐 수 있는 것들.
/// build-windows.sh 의 --delayload 목록과 같아야 한다 (시험: delayload_list_matches_build_script)
pub const DELAY_LOADED_DLLS: &[&str] = &["dwmapi.dll", "uxtheme.dll", "opengl32.dll", "uiautomationcore.dll", "bcrypt.dll", "bcryptprimitives.dll"];

/// 백신이 이 파일을 막았는지: 열어 보기만 해서 ERROR_VIRUS_INFECTED(225)·ERROR_VIRUS_DELETED(226) 이거나 이미 치워졌으면 true.
/// (윈도우 밖 시험: HZ_FAKE_AV_BLOCK 에 적은 글자가 이름에 있으면 true)
pub fn av_blocked(p: &Path) -> bool {
    #[cfg(windows)]
    {
        match std::fs::File::open(p) {
            Ok(_) => false,
            Err(e) => matches!(e.raw_os_error(), Some(225 | 226)) || (e.kind() == std::io::ErrorKind::NotFound && std::fs::symlink_metadata(p).is_err()),
        }
    }
    #[cfg(not(windows))]
    {
        std::env::var("HZ_FAKE_AV_BLOCK").is_ok_and(|k| !k.is_empty() && p.to_string_lossy().contains(&k))
    }
}

// ---------- Mark-of-the-Web (Zone.Identifier) ----------

#[cfg(windows)]
fn ads_path(p: &Path) -> std::path::PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    std::path::PathBuf::from(s)
}

/// 풀어낸 파일에 이어 붙일 Zone.Identifier: 원본 압축 파일의 표시를 최소(ZoneId 만)로 줄인 것 (없으면 None)
pub fn read_zone_identifier(archive: &Path) -> Option<Vec<u8>> {
    read_zone_identifier_raw(archive).and_then(|d| minimal_zone_identifier(&d))
}

/// 원본 압축 파일의 Zone.Identifier 내용을 그대로 읽는다 (없으면 None). Windows(NTFS) 전용.
/// 압축 파일 자체를 고쳐 쓸 때 그 파일의 원래 표시를 되돌려 놓는 데만 쓴다 (modify.rs).
pub fn read_zone_identifier_raw(_archive: &Path) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        use std::io::Read;
        let mut data = Vec::new();
        std::fs::File::open(ads_path(_archive)).ok()?.take(ZONE_MAX as u64 + 1).read_to_end(&mut data).ok()?;
        zone_limit(data)
    }
    #[cfg(not(windows))]
    {
        // 시험용: 리눅스에서 「인터넷에서 받은 압축 파일」 흉내
        std::env::var("HZ_FAKE_ZONE").ok().filter(|_| _archive.exists()).and_then(|s| zone_limit(s.into_bytes()))
    }
}

/// Zone.Identifier 로 읽는 최대 크기 (받은 주소가 아주 길어도 담기는 크기)
const ZONE_MAX: usize = 1 << 20;

/// 표시가 너무 크면 버리지 않고 '인터넷(ZoneId=3)'으로 본다
fn zone_limit(data: Vec<u8>) -> Option<Vec<u8>> {
    if data.is_empty() {
        return None;
    }
    if data.len() > ZONE_MAX {
        return Some(b"[ZoneTransfer]\r\nZoneId=3\r\n".to_vec());
    }
    Some(data)
}

/// 풀어낸 파일에 붙일 Zone.Identifier 를 최소로 줄인다.
/// 원본에는 받은 주소(HostUrl·ReferrerUrl)가 들어 있을 수 있는데, 그걸 풀린 파일마다 복사하면 개인 정보가 퍼진다.
/// 윈도우·오피스가 경고에 쓰는 것은 ZoneId 뿐이라 `[ZoneTransfer]` + `ZoneId=값` 만 남긴다.
/// ZoneId 가 없거나 이상하면: 주소 줄(…Url=)만 빼고 나머지는 그대로 (동작을 바꾸지 않되 주소는 남기지 않음). 남는 게 없으면 None.
pub fn minimal_zone_identifier(data: &[u8]) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(data);
    let text = text.trim_start_matches('\u{feff}');
    let mut in_zt = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_zt = l.eq_ignore_ascii_case("[ZoneTransfer]");
            continue;
        }
        if !in_zt {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let v = v.trim();
            if k.trim().eq_ignore_ascii_case("ZoneId") && !v.is_empty() && v.len() <= 4 && v.bytes().all(|b| b.is_ascii_digit()) {
                return Some(format!("[ZoneTransfer]\r\nZoneId={v}\r\n").into_bytes());
            }
        }
    }
    // ZoneId 를 못 찾음: 주소 줄만 뺀다
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| !l.split_once('=').is_some_and(|(k, _)| k.trim().to_ascii_lowercase().ends_with("url")))
        .filter(|l| !l.trim().is_empty())
        .collect();
    if kept.iter().all(|l| l.trim().starts_with('[')) {
        return None;
    }
    let mut out = kept.join("\r\n");
    out.push_str("\r\n");
    Some(out.into_bytes())
}

/// 폴더에 '내용 색인 안 함' 속성을 붙인다. 미리 보기로 잠깐 풀어 둔(암호 풀린) 파일을 윈도우 검색이 색인하지 않게.
/// 폴더에 붙이면 그 안에 새로 생기는 파일·폴더도 이어받는다. best-effort.
pub fn mark_not_content_indexed(_dir: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, INVALID_FILE_ATTRIBUTES};
        let wide: Vec<u16> = _dir.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let old = GetFileAttributesW(wide.as_ptr());
            if old != INVALID_FILE_ATTRIBUTES && old & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED == 0 {
                let _ = SetFileAttributesW(wide.as_ptr(), old | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED);
            }
        }
    }
}

/// 폴더·파일의 '숨김' 속성을 켜거나 끔 (대상 폴더 안 임시 폴더용). best-effort
pub fn set_hidden(_p: &Path, _on: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, INVALID_FILE_ATTRIBUTES};
        let wide: Vec<u16> = _p.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let old = GetFileAttributesW(wide.as_ptr());
            if old != INVALID_FILE_ATTRIBUTES && (old & FILE_ATTRIBUTE_HIDDEN != 0) != _on {
                let _ = SetFileAttributesW(wide.as_ptr(), if _on { old | FILE_ATTRIBUTE_HIDDEN } else { old & !FILE_ATTRIBUTE_HIDDEN });
            }
        }
    }
}

/// 파일의 읽기 전용 속성을 켜거나 끔. 윈도우는 FILE_ATTRIBUTE_READONLY, 그 밖은 set_readonly.
pub fn set_file_readonly(path: &Path, ro: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_READONLY, INVALID_FILE_ATTRIBUTES};
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let old = GetFileAttributesW(wide.as_ptr());
            if old != INVALID_FILE_ATTRIBUTES && (old & FILE_ATTRIBUTE_READONLY != 0) != ro {
                let _ = SetFileAttributesW(wide.as_ptr(), if ro { old | FILE_ATTRIBUTE_READONLY } else { old & !FILE_ATTRIBUTE_READONLY });
            }
        }
    }
    #[cfg(not(windows))]
    {
        let Ok(meta) = std::fs::metadata(path) else { return };
        let mut perms = meta.permissions();
        if perms.readonly() == ro {
            return;
        }
        #[allow(clippy::permissions_set_readonly_false)]
        {
            perms.set_readonly(ro);
        }
        let _ = std::fs::set_permissions(path, perms);
    }
}

/// 풀어낸 파일에 Zone.Identifier 를 붙인다. 붙였으면 true (실패를 세어 끝난 화면에 알림).
/// 리눅스 시험: `HZ_FAKE_ZONE_FAIL` 이 있으면 실패로.
pub fn write_zone_identifier(_file: &Path, _data: &[u8]) -> bool {
    #[cfg(windows)]
    {
        std::fs::write(ads_path(_file), _data).is_ok()
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HZ_FAKE_ZONE_FAIL").is_none()
    }
}

/// 원본 압축의 받은 파일 표시를 임시·안쪽 파일에 이어 붙인다. 주소는 복사하지 않고 ZoneId 만 옮기며, 밖으로 보내지 않음.
pub fn copy_zone_identifier(from: &Path, to: &Path) -> bool {
    match read_zone_identifier(from) {
        Some(z) => write_zone_identifier(to, &z),
        None => true,
    }
}

/// 덮어쓰기 전 원래 파일의 권한(사용자가 직접 준 것만)과 「색인 안 함」 상태. 바꿔 끼운 새 파일에 그대로 돌려 준다.
pub struct FileLook {
    #[cfg_attr(not(windows), allow(dead_code))]
    not_indexed: bool,
    #[cfg(windows)]
    sd: *mut core::ffi::c_void,
    #[cfg(windows)]
    dacl: *mut windows_sys::Win32::Security::ACL,
    #[cfg(windows)]
    protected: bool,
}

#[cfg(windows)]
impl Drop for FileLook {
    fn drop(&mut self) {
        if !self.sd.is_null() {
            // SAFETY: GetNamedSecurityInfoW 가 LocalAlloc 으로 준 것을 한 번만 돌려준다
            unsafe {
                let _ = windows_sys::Win32::Foundation::LocalFree(self.sd);
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// 시험용: 옮긴 뒤 권한·색인 맞추기를 어디에 불렀는지 (종류, 경로)
    pub(crate) static LOOK_LOG: std::cell::RefCell<Vec<(&'static str, std::path::PathBuf)>> = const { std::cell::RefCell::new(Vec::new()) };
}
#[cfg(test)]
fn look_log(kind: &'static str, p: &Path) {
    LOOK_LOG.with(|l| l.borrow_mut().push((kind, p.to_path_buf())));
}
#[cfg(not(test))]
#[inline(always)]
fn look_log(_kind: &'static str, _p: &Path) {}

#[cfg(windows)]
fn wide_fs(p: &Path) -> Option<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    Some(crate::safemove::prep_fs(p).ok()?.as_os_str().encode_wide().chain(Some(0)).collect())
}

#[cfg(windows)]
fn attrs_of(p: &Path) -> Option<u32> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
    let w = wide_fs(p)?;
    // SAFETY: NUL 로 끝나는 경로
    let a = unsafe { GetFileAttributesW(w.as_ptr()) };
    (a != INVALID_FILE_ATTRIBUTES).then_some(a)
}

/// 「색인 안 함」을 켜거나 끔. 이미 같으면 그대로. 바꿨거나 같으면 true
#[cfg(windows)]
fn set_not_indexed(p: &Path, on: bool) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_NOT_CONTENT_INDEXED};
    let Some(old) = attrs_of(p) else { return false };
    if (old & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED != 0) == on {
        return true;
    }
    let new = if on { old | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED } else { old & !FILE_ATTRIBUTE_NOT_CONTENT_INDEXED };
    let Some(w) = wide_fs(p) else { return false };
    // SAFETY: NUL 로 끝나는 경로. 속성이 하나도 안 남으면 NORMAL 로
    unsafe { SetFileAttributesW(w.as_ptr(), if new == 0 { FILE_ATTRIBUTE_NORMAL } else { new }) != 0 }
}

/// 덮어쓸 파일의 지금 권한·색인 상태를 읽어 둔다. 파일이 없거나 읽지 못하면 None
pub fn look_of(p: &Path) -> Option<FileLook> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
        use windows_sys::Win32::Security::{GetSecurityDescriptorControl, DACL_SECURITY_INFORMATION, SE_DACL_PROTECTED};
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
        let a = attrs_of(p)?;
        let w = wide_fs(p)?;
        let mut dacl = std::ptr::null_mut();
        let mut sd = std::ptr::null_mut();
        // SAFETY: NUL 로 끝나는 경로, 받은 sd 는 FileLook 이 LocalFree 함
        let rc = unsafe { GetNamedSecurityInfoW(w.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(), &mut dacl, std::ptr::null_mut(), &mut sd) };
        let mut look = FileLook { not_indexed: a & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED != 0, sd: std::ptr::null_mut(), dacl: std::ptr::null_mut(), protected: false };
        if rc == 0 && !sd.is_null() {
            look.sd = sd;
            look.dacl = dacl;
            let (mut ctl, mut rev) = (0u16, 0u32);
            // SAFETY: 위에서 받은 sd
            if unsafe { GetSecurityDescriptorControl(sd, &mut ctl, &mut rev) } != 0 {
                look.protected = ctl & SE_DACL_PROTECTED != 0;
            }
        }
        Some(look)
    }
    #[cfg(not(windows))]
    {
        std::fs::symlink_metadata(p).ok().map(|_| FileLook { not_indexed: false })
    }
}

/// 바꿔 끼운 새 파일에 원래 파일의 권한(직접 준 것)과 색인 상태를 돌려 준다. 물려받는 권한은 폴더에서 다시 받는다.
/// 다 맞췄으면 true
pub fn put_look(p: &Path, look: &FileLook) -> bool {
    look_log("keep", p);
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Authorization::{SetNamedSecurityInfoW, SE_FILE_OBJECT};
        use windows_sys::Win32::Security::{DeleteAce, GetAce, ACE_HEADER, DACL_SECURITY_INFORMATION, INHERITED_ACE, PROTECTED_DACL_SECURITY_INFORMATION, UNPROTECTED_DACL_SECURITY_INFORMATION};
        let mut ok = set_not_indexed(p, look.not_indexed);
        if !look.dacl.is_null() {
            // SAFETY: dacl 은 look.sd 안을 가리키고 look 이 살아 있는 동안 유효. 물려받은 항목만 지우고(폴더에서 다시 받음) 직접 준 것만 남긴다
            unsafe {
                let n = (*look.dacl).AceCount as u32;
                for i in (0..n).rev() {
                    let mut ace = std::ptr::null_mut();
                    if GetAce(look.dacl, i, &mut ace) != 0 && !ace.is_null() && (*(ace as *const ACE_HEADER)).AceFlags as u32 & INHERITED_ACE != 0 {
                        DeleteAce(look.dacl, i);
                    }
                }
                let flag = if look.protected { PROTECTED_DACL_SECURITY_INFORMATION } else { UNPROTECTED_DACL_SECURITY_INFORMATION };
                ok &= match wide_fs(p) {
                    Some(w) => SetNamedSecurityInfoW(w.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | flag, std::ptr::null_mut(), std::ptr::null_mut(), look.dacl, std::ptr::null()) == 0,
                    None => false,
                };
            }
        }
        ok
    }
    #[cfg(not(windows))]
    {
        let _ = look;
        true
    }
}

/// 폴더가 새 파일에 물려주는 권한이 있는가 (없으면 새로 만든 파일도 프로그램 기본 권한을 받으므로 그대로 둔다)
#[cfg(windows)]
fn folder_gives_inherit(dir: &Path) -> bool {
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{GetAce, ACE_HEADER, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, OBJECT_INHERIT_ACE};
    let Some(w) = wide_fs(dir) else { return false };
    let mut dacl = std::ptr::null_mut();
    let mut sd = std::ptr::null_mut();
    // SAFETY: NUL 로 끝나는 경로. sd 는 아래에서 LocalFree
    unsafe {
        if GetNamedSecurityInfoW(w.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(), &mut dacl, std::ptr::null_mut(), &mut sd) != 0 || sd.is_null() {
            return false;
        }
        let mut found = false;
        if !dacl.is_null() {
            for i in 0..(*dacl).AceCount as u32 {
                let mut ace = std::ptr::null_mut();
                if GetAce(dacl, i, &mut ace) != 0 && !ace.is_null() && (*(ace as *const ACE_HEADER)).AceFlags as u32 & (OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE) != 0 {
                    found = true;
                    break;
                }
            }
        }
        let _ = windows_sys::Win32::Foundation::LocalFree(sd);
        found
    }
}

/// 다른 곳(잠긴 임시 폴더 등)에서 옮겨 온 결과(파일 또는 폴더 통째)를 그 폴더에서 새로 만든 것처럼 맞춘다:
/// 권한은 폴더에서 물려받고(직접 붙은 것은 없앰), 「색인 안 함」은 폴더를 따른다. 다 맞췄으면 true
pub fn fit_to_folder(p: &Path) -> bool {
    look_log("fit", p);
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Security::Authorization::{TreeResetNamedSecurityInfoW, SE_FILE_OBJECT};
        use windows_sys::Win32::Security::{InitializeAcl, ACL, ACL_REVISION, DACL_SECURITY_INFORMATION, UNPROTECTED_DACL_SECURITY_INFORMATION};
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
        let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) else { return false };
        let mut ok = true;
        if folder_gives_inherit(dir) {
            // 빈 목록 + 물려받기 켬 = 폴더 것만 (아래 항목까지 한 번에)
            // SAFETY: ACL 은 정수만 든 머리 구조라 0 으로 채워도 됨 (바로 아래 InitializeAcl 이 채움)
            let mut acl: ACL = unsafe { std::mem::zeroed() };
            // SAFETY: acl 은 머리만 있는 빈 목록 크기
            ok &= unsafe { InitializeAcl(&mut acl, std::mem::size_of::<ACL>() as u32, ACL_REVISION) } != 0;
            ok &= match wide_fs(p) {
                // SAFETY: NUL 로 끝나는 경로, 진행 콜백 없음
                Some(w) if ok => unsafe { TreeResetNamedSecurityInfoW(w.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(), &acl, std::ptr::null(), 0, None, 0, std::ptr::null()) == 0 },
                _ => false,
            };
        }
        let want = attrs_of(dir).is_some_and(|a| a & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED != 0);
        // 맨 위가 이미 폴더와 같으면 아래도 같은 곳에서 물려받은 것이라 다 훑지 않음 (큰 폴더를 풀 때 시간을 아낌)
        let top_differs = attrs_of(p).is_some_and(|a| (a & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED != 0) != want);
        ok &= set_not_indexed(p, want);
        if top_differs && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
            let mut stack = vec![p.to_path_buf()];
            while let Some(d) = stack.pop() {
                let Ok(rd) = std::fs::read_dir(&d) else {
                    ok = false;
                    continue;
                };
                for ent in rd.flatten() {
                    // 폴더 목록에서 같이 오는 속성으로 먼저 보고, 다를 때만 바꾼다
                    let Ok(m) = ent.metadata() else {
                        ok = false;
                        continue;
                    };
                    if (m.file_attributes() & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED != 0) != want {
                        ok &= set_not_indexed(&ent.path(), want);
                    }
                    if m.is_dir() && !m.file_type().is_symlink() {
                        stack.push(ent.path());
                    }
                }
            }
        }
        ok
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// 파일이나 폴더(아래 전부)의 「색인 안 함」을 끈다. 끌어서 꺼내기처럼, 임시 폴더에 풀어 둔 것을 탐색기가 사용자 자리로
/// 복사할 때 임시 폴더의 「색인 안 함」이 따라가지 않게 넘기기 전에 부른다 (BUG-2). 권한은 건드리지 않는다. best-effort.
pub fn clear_not_content_indexed_tree(_p: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
        let mut stack = vec![_p.to_path_buf()];
        while let Some(q) = stack.pop() {
            let Ok(m) = std::fs::symlink_metadata(&q) else { continue };
            if m.file_attributes() & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED != 0 {
                set_not_indexed(&q, false);
            }
            if m.is_dir() && !m.file_type().is_symlink() {
                if let Ok(rd) = std::fs::read_dir(&q) {
                    stack.extend(rd.flatten().map(|e| e.path()));
                }
            }
        }
    }
}

/// 폴더를 지금 사용자만 읽고 쓰게 잠근다. 네트워크로 보내지 않음. NTFS 가 아니면 조용히 넘어간다.
pub fn restrict_to_current_user(_dir: &Path) {
    #[cfg(windows)]
    {
        restrict_acl_windows(_dir);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = std::fs::metadata(_dir) {
            let mut p = m.permissions();
            p.set_mode(0o700);
            let _ = std::fs::set_permissions(_dir, p);
        }
    }
}

/// 지금 윈도우 사용자의 SID 문자열 (예: S-1-5-21-…). 네트워크로 보내지 않음.
#[cfg(windows)]
pub fn current_user_sid() -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token: HANDLE = 0 as HANDLE;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut needed: u32 = 0;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        if needed == 0 || needed > 4096 {
            let _ = CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), needed, &mut needed);
        let _ = CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_str: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid_str) == 0 || sid_str.is_null() {
            return None;
        }
        let mut n = 0usize;
        while *sid_str.add(n) != 0 {
            n += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(sid_str, n));
        let _ = LocalFree(sid_str.cast());
        Some(sid)
    }
}

#[cfg(windows)]
fn restrict_acl_windows(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::SetFileSecurityW;
    use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;

    const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
    const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;
    const SDDL_REVISION_1: u32 = 1;

    let Some(sid) = current_user_sid() else { return };
    unsafe {
        let sddl = format!("D:P(A;;FA;;;SY)(A;;FA;;;{sid})");
        let wide_sddl: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let mut sd: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut sd_size: u32 = 0;
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide_sddl.as_ptr(), SDDL_REVISION_1, &mut sd, &mut sd_size) == 0 || sd.is_null() {
            return;
        }
        let wide_path: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
        let _ = SetFileSecurityW(wide_path.as_ptr(), DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, sd);
        let _ = LocalFree(sd.cast());
    }
}

/// 그래픽 초기화 실패처럼 창을 띄우기 전에 이유를 알릴 때. 네트워크로 보내지 않음.
pub fn alert(_title: &str, _body: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK};
        let title: Vec<u16> = _title.encode_utf16().chain(Some(0)).collect();
        let body: Vec<u16> = _body.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let _ = MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("{}: {}", _title, _body);
    }
}

/// 치명 오류 안내: 다른 창 뒤에 숨지 않게 맨 위·앞으로 띄운다 (말없이 꺼진 것처럼 보이지 않게)
pub fn alert_fatal(_title: &str, _body: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST};
        let title: Vec<u16> = _title.encode_utf16().chain(Some(0)).collect();
        let body: Vec<u16> = _body.encode_utf16().chain(Some(0)).collect();
        // SAFETY: NUL 로 끝나는 UTF-16 문자열, 주인 창 없음
        unsafe {
            let _ = MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("{}: {}", _title, _body);
    }
}

/// 이 경로의 드라이브가 대체 스트림(ADS)을 담을 수 있는지 (FAT32·exFAT 는 못 담음). 모르면 true.
/// 리눅스 시험: `HZ_FAKE_NO_STREAMS` 가 있으면 false.
pub fn volume_has_streams(_path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW};
        const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
        let mut cur = Some(_path);
        while let Some(c) = cur.filter(|c| !c.exists()) {
            cur = c.parent();
        }
        let Some(p) = cur else { return true };
        let Ok(abs) = std::path::absolute(p) else { return true };
        let wide: Vec<u16> = abs.as_os_str().encode_wide().chain([0]).collect();
        let mut root = [0u16; 1024];
        // SAFETY: NUL 로 끝나는 경로, 버퍼 길이 전달
        if unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
            return true;
        }
        let mut flags = 0u32;
        // SAFETY: root 는 NUL 로 끝남, 쓰지 않는 칸은 null
        let ok = unsafe { GetVolumeInformationW(root.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), &mut flags, std::ptr::null_mut(), 0) };
        ok == 0 || flags & FILE_NAMED_STREAMS != 0
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HZ_FAKE_NO_STREAMS").is_none()
    }
}


/// 파일 손잡이를 닫고, 닫기 오류를 돌려준다 (`File` 을 그냥 버리면 오류를 잃어버린다).
/// 윈도우에서는 닫는 순간 디펜더가 살펴서 느려질 수 있어, 풀기는 이 닫기를 여러 일꾼에게 맡긴다.
pub fn close_file(file: File) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::io::IntoRawFd;
        let fd = file.into_raw_fd();
        let rc = unsafe { libc::close(fd) };
        if rc != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::IntoRawHandle;
        use windows_sys::Win32::Foundation::CloseHandle;
        let h = file.into_raw_handle();
        let ok = unsafe { CloseHandle(h) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(any(unix, windows)))]
    {
        drop(file);
        Ok(())
    }
}

// ---------- 탐색기 ----------

/// 시험·화면 감사·자동 실행(HZ_UI_AUDIT, HZ_UI_SHOW, HZ_NO_ASSOC, HZ_NO_REVEAL)에서는 탐색기 창을 열지 않는다.
pub fn shell_browse_ok() -> bool {
    if cfg!(test) {
        return false;
    }
    for k in ["HZ_UI_AUDIT", "HZ_UI_SHOW", "HZ_NO_ASSOC", "HZ_NO_REVEAL"] {
        if std::env::var_os(k).is_some() {
            return false;
        }
    }
    true
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn strip_verbatim_wide(wide: &[u16]) -> Vec<u16> {
    const PFX_UNC: [u16; 8] = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16, b'U' as u16, b'N' as u16, b'C' as u16, b'\\' as u16];
    const PFX_DOS: [u16; 4] = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16];
    if let Some(rest) = wide.strip_prefix(&PFX_UNC) {
        let mut out = Vec::with_capacity(2 + rest.len());
        out.extend_from_slice(&[b'\\' as u16, b'\\' as u16]);
        out.extend_from_slice(rest);
        return out;
    }
    if let Some(rest) = wide.strip_prefix(&PFX_DOS) {
        if rest.len() <= 248 {
            return rest.to_vec();
        }
    }
    wide.to_vec()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn path_under_root_ci(path: &str, root: &str) -> bool {
    let norm = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
    let p = norm(path);
    let r = norm(root);
    if r.is_empty() {
        return false;
    }
    p == r || p.strip_prefix(&r).is_some_and(|rest| rest.starts_with('\\'))
}

#[cfg(windows)]
fn is_msix_virtualized_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let mut roots = vec![std::env::temp_dir().to_string_lossy().into_owned()];
    for k in ["LOCALAPPDATA", "APPDATA"] {
        if let Ok(v) = std::env::var(k) {
            roots.push(v);
        }
    }
    roots.iter().any(|r| path_under_root_ci(&s, r))
}

#[cfg(windows)]
fn final_dos_path(path: &Path) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFinalPathNameByHandleW, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, VOLUME_NAME_DOS,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: NUL 끝 UTF-16 경로, 메타데이터 전용 핸들, 사용 뒤 닫음
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut buf = vec![0u16; 512];
    let mut n = unsafe { GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, VOLUME_NAME_DOS) };
    if n as usize > buf.len() {
        buf.resize(n as usize + 1, 0);
        n = unsafe { GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, VOLUME_NAME_DOS) };
    }
    unsafe { CloseHandle(h) };
    if n == 0 || (n as usize) >= buf.len() {
        return None;
    }
    let cleaned = strip_verbatim_wide(&buf[..n as usize]);
    Some(std::path::PathBuf::from(std::ffi::OsString::from_wide(&cleaned)))
}

/// MSIX 패키지 안에서 앱 데이터·임시 폴더 가상화 경로를 외부 프로세스가 읽을 수 있는 실제 경로로 푼다.
pub fn external_path(path: &Path) -> std::path::PathBuf {
    #[cfg(windows)]
    if is_packaged() && is_msix_virtualized_path(path) {
        if let Some(real) = final_dos_path(path) {
            return real;
        }
        if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
            if let Some(real_parent) = final_dos_path(parent) {
                return real_parent.join(name);
            }
        }
    }
    path.to_path_buf()
}

#[cfg(windows)]
fn decode_windows_cp(bytes: &[u8], cp: u32, strict: bool) -> Option<String> {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, MB_ERR_INVALID_CHARS};
    if bytes.is_empty() {
        return Some(String::new());
    }
    let len = i32::try_from(bytes.len()).ok()?;
    let flags = if strict { MB_ERR_INVALID_CHARS } else { 0 };
    // SAFETY: bytes 포인터와 길이가 일치하고, 필요한 길이만큼 할당한 뒤 변환
    let need = unsafe { MultiByteToWideChar(cp, flags, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
    if need <= 0 {
        return None;
    }
    let mut out = vec![0u16; need as usize];
    let got = unsafe { MultiByteToWideChar(cp, flags, bytes.as_ptr(), len, out.as_mut_ptr(), need) };
    if got <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&out[..got as usize]))
}

/// 외부 윈도우 명령(schtasks 등) 출력 바이트를 UTF-8 문자열로 바꾼다.
/// UTF-8 이면 그대로 쓰고, 아니면 윈도우 콘솔(OEM) → 시스템(ANSI) 코드페이지로 풀어 한글 깨짐을 막는다.
pub fn decode_cmd_output(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Globalization::{GetACP, GetOEMCP};
        let oem = unsafe { GetOEMCP() };
        let acp = unsafe { GetACP() };
        if let Some(s) = decode_windows_cp(bytes, oem, true) {
            return s;
        }
        if acp != oem {
            if let Some(s) = decode_windows_cp(bytes, acp, true) {
                return s;
            }
        }
        if let Some(s) = decode_windows_cp(bytes, oem, false) {
            return s;
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// 탐색기에서 해당 항목을 선택해서 보여준다 (Windows 전용; 상주 프로세스 아님)
pub fn reveal_in_file_manager(_path: &Path) {
    #[cfg(windows)]
    if shell_browse_ok() {
        use std::os::windows::process::CommandExt;
        let real = external_path(_path);
        let mut arg = std::ffi::OsString::from("/select,\"");
        arg.push(real.as_os_str());
        arg.push("\"");
        let _ = std::process::Command::new("explorer")
            .raw_arg(arg)
            .spawn();
    }
}

/// 7-Zip 엔진의 RtlGenRandom 대신 (vendor/7zip/CPP/7zip/Hz/hz_rng.h). advapi32!SystemFunction036 은
/// cryptbase.dll 로 전달되는 이름이라, 정적으로 가져오면 exe 를 읽는 순간(main 전) exe 옆의 가짜 cryptbase.dll 이 읽혔다.
/// BCryptGenRandom(시스템 RNG) 은 bcrypt.dll 에서 바로 오고, bcrypt 는 DependentLoadFlags 로 System32 에서만 읽힌다.
#[cfg(windows)]
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)] // 널 검사 뒤 OS 난수 함수에 그대로 넘김
pub extern "C" fn hz_RtlGenRandom(buf: *mut u8, len: u32) -> u8 {
    use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    if buf.is_null() {
        return 0;
    }
    (unsafe { BCryptGenRandom(std::ptr::null_mut(), buf, len, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } >= 0) as u8
}

/// MSIX 꾸러미(마이크로소프트 스토어 등) 안에서 실행 중인가 — 「새 집」 알림을 스토어판에서 끄는 데 씀
pub fn is_packaged() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
        let mut len: u32 = 0;
        // 꾸러미가 없으면 APPMODEL_ERROR_NO_PACKAGE(15700), 있으면 ERROR_INSUFFICIENT_BUFFER(122)
        let r = unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) };
        r != 15700
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 꾸러미 계열 이름(Package Family Name). 꾸러미 밖에서 돌면 None
#[cfg(feature = "store")]
pub fn package_family_name() -> Option<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let r = unsafe { GetCurrentPackageFamilyName(&mut len, buf.as_mut_ptr()) };
        (r == 0 && len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 탐색기로 폴더 열기 (Windows 전용)
pub fn open_folder(_dir: &Path) {
    #[cfg(windows)]
    if shell_browse_ok() {
        let real = external_path(_dir);
        let _ = std::process::Command::new("explorer").arg(real).spawn();
    }
}

/// 파일/폴더를 따라가지 않고, 지킬 수 있는 속성만 붙인다. 폴더 읽기 전용은 Windows 에서 뜻이 달라 빼고 숨김만.
pub fn restore_safe_attributes(path: &Path, attrs: u8, is_dir: bool) {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return };
    if meta.is_symlink() { return; }
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{GetFileAttributesW, SetFileAttributesW, INVALID_FILE_ATTRIBUTES};
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: 문자열 끝에 NUL, 디렉터리는 우리가 푼 것만. 읽기 전용/숨김 외의 비트는 건드리지 않음.
        unsafe {
            let old = GetFileAttributesW(wide.as_ptr());
            if old != INVALID_FILE_ATTRIBUTES {
                let add = (attrs as u32 & 2) | if !is_dir { attrs as u32 & 1 } else { 0 };
                if add != 0 { let _ = SetFileAttributesW(wide.as_ptr(), old | add); }
            }
        }
    }
    #[cfg(not(windows))] {
        if !is_dir && attrs & 1 != 0 {
            let mut perms = meta.permissions();
            perms.set_readonly(true);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
}

pub fn set_folder_modified(path: &Path, time: SystemTime) {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES};
        opts.access_mode(FILE_WRITE_ATTRIBUTES).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    if let Ok(f) = opts.open(path) { let _ = f.set_modified(time); }
}

/// 이 경로가 있는 드라이브에 휴지통이 있는가 (고정 디스크이고 휴지통 조회가 됨). 모르면 false.
/// USB·네트워크 드라이브는 휴지통이 없어 윈도우가 영구 삭제하므로 묻지도 않는다.
pub fn has_recycle_bin(_path: &Path) -> bool {
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
        use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
        let Ok(abs) = std::path::absolute(_path) else { return false };
        let wide: Vec<u16> = abs.as_os_str().encode_wide().chain([0]).collect();
        let mut root = [0u16; 1024];
        // SAFETY: NUL 로 끝나는 경로, 버퍼 길이 전달
        if unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
            return false;
        }
        // DRIVE_FIXED = 3
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
            return false;
        }
        let mut info: SHQUERYRBINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
        // SAFETY: root 는 NUL 로 끝남, info 크기 지정
        if unsafe { SHQueryRecycleBinW(root.as_ptr(), &mut info) } < 0 {
            return false;
        }
        // 휴지통을 꺼 둔 경우(정책·드라이브별 '휴지통으로 이동하지 않고 바로 제거')도 없는 것으로 본다
        bin_limit_mb(&root).is_some()
    }
    #[cfg(not(windows))] {
        std::env::var_os("HZ_FAKE_NO_RECYCLE").is_none()
    }
}


/// 이 드라이브(볼륨 루트, NUL 로 끝남)의 휴지통 크기 한도(MB). 휴지통을 꺼 두었으면 None, 한도를 모르면 u64::MAX
#[cfg(windows)]
fn bin_limit_mb(root: &[u16]) -> Option<u64> {
    use crate::desktop::{reg, HKLM};
    const POL: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    const BB: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket";
    if reg::get_dword(POL, "NoRecycleFiles") == Some(1) || reg::get_dword(&format!("{HKLM}{POL}"), "NoRecycleFiles") == Some(1) {
        return None;
    }
    let mut limit = u64::MAX;
    if reg::get_dword(BB, "NukeOnDelete") == Some(1) && reg::get_dword(BB, "UseGlobalSettings") != Some(0) {
        return None;
    }
    let mut vol = [0u16; 64];
    // SAFETY: root 는 NUL 로 끝나는 볼륨 루트, 버퍼 길이 전달
    if unsafe { windows_sys::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW(root.as_ptr(), vol.as_mut_ptr(), vol.len() as u32) } != 0 {
        let v = String::from_utf16_lossy(&vol[..vol.iter().position(|c| *c == 0).unwrap_or(vol.len())]);
        if let (Some(a), Some(b)) = (v.find('{'), v.find('}')) {
            let key = format!(r"{BB}\Volume\{}", &v[a..=b]);
            if reg::get_dword(&key, "NukeOnDelete") == Some(1) {
                return None;
            }
            if let Some(mb) = reg::get_dword(&key, "MaxCapacity") {
                limit = mb as u64;
            }
        }
    }
    Some(limit)
}

/// 네트워크 위치인가 (\\서버\공유 UNC 경로이거나, 연결된 네트워크 드라이브). 일반 파일 접근만 씀
pub fn is_network_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{r}")).unwrap_or_else(|| s.into_owned());
    if (s.starts_with(r"\\") || s.starts_with("//")) && !s.starts_with(r"\\?\") && !s.starts_with(r"\\.\") {
        return true;
    }
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        let b = s.as_bytes();
        if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
            let root: Vec<u16> = std::ffi::OsStr::new(&format!("{}:\\", b[0] as char)).encode_wide().chain([0]).collect();
            // DRIVE_REMOTE = 4
            // SAFETY: NUL 로 끝나는 드라이브 루트
            return unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) } == 4;
        }
        false
    }
    #[cfg(not(windows))] {
        // 시험용: 이 접두사로 시작하면 네트워크로 봄
        std::env::var_os("HZ_FAKE_NETWORK").is_some_and(|pre| s.starts_with(&*pre.to_string_lossy()))
    }
}

/// 휴지통에 들어갈 크기인지 (너무 크면 윈도우가 휴지통 대신 바로 지우려 함 — )
pub fn fits_recycle_bin(_path: &Path) -> bool {
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        let Ok(abs) = std::path::absolute(_path) else { return false };
        let wide: Vec<u16> = abs.as_os_str().encode_wide().chain([0]).collect();
        let mut root = [0u16; 1024];
        // SAFETY: NUL 로 끝나는 경로, 버퍼 길이 전달
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
            return false;
        }
        let Some(mb) = bin_limit_mb(&root) else { return false };
        let size = std::fs::symlink_metadata(_path).map(|m| m.len()).unwrap_or(u64::MAX);
        mb == u64::MAX || size <= mb.saturating_mul(1 << 20)
    }
    #[cfg(not(windows))] {
        std::env::var_os("HZ_FAKE_BIN_TOO_SMALL").is_none()
    }
}

/// 휴지통으로 보내기 (지우지 않음). 못 보내면(취소·휴지통 없음·쓰는 중) 오류이고 파일은 그대로
pub fn recycle(path: &Path) -> std::io::Result<()> {
    // 휴지통이 없거나 꺼졌거나 너무 큰 파일이면 윈도우가 바로(영구히) 지우므로 아예 하지 않음
    if !has_recycle_bin(path) || !fits_recycle_bin(path) {
        return Err(crate::error::plain_io(crate::t!("휴지통에 넣을 수 없는 곳이라 지우지 않고 그대로 뒀어요")));
    }
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
        let abs = std::path::absolute(path)?;
        let wide: Vec<u16> = abs.as_os_str().encode_wide().chain([0, 0]).collect();
        let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
        op.wFunc = FO_DELETE;
        op.pFrom = wide.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | 0x4000) as u16;
        // SAFETY: pFrom 은 NUL 두 개로 끝나는 경로 하나, 창 없음
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted != 0 || std::fs::symlink_metadata(path).is_ok() {
            if op.fAnyOperationsAborted != 0 {
                return Err(crate::error::plain_io(crate::t!("휴지통으로 보내지 못했어요 (쓰는 중이거나 취소됨)")));
            }
            set_file_readonly(path, false);
            let r = unsafe { SHFileOperationW(&mut op) };
            if r != 0 || op.fAnyOperationsAborted != 0 || std::fs::symlink_metadata(path).is_ok() {
                return Err(crate::error::plain_io(crate::t!("휴지통으로 보내지 못했어요 (쓰는 중이거나 취소됨)")));
            }
        }
        Ok(())
    }
    #[cfg(not(windows))] {
        if std::env::var_os("HZ_FAKE_NO_RECYCLE").is_some() {
            return Err(crate::error::plain_io(crate::t!("휴지통으로 보내지 못했어요 (쓰는 중이거나 취소됨)")));
        }
        match std::fs::remove_file(path) {
            Err(_) => {
                set_file_readonly(path, false);
                std::fs::remove_file(path)
            }
            ok => ok,
        }
    }
}

/// 합쳐 풀기 '덮어쓰기': 원래 파일을 지우지 않고 휴지통으로 보낸다. 휴지통에 못 넣으면 오류 (덮어쓰지 않음).
pub fn move_to_recycle_bin(path: &Path) -> std::io::Result<()> {
    // USB·네트워크·클라우드 자리처럼 휴지통이 없으면 윈도우가 영구 삭제할 수 있음.
    // FOF_SILENT·FOF_NOERRORUI 와 함께면 '영구 삭제' 경고도 안 뜰 수 있어, 보내기 전에 거절한다.
    if !has_recycle_bin(path) || !fits_recycle_bin(path) {
        return Err(crate::error::plain_io(crate::t!("원래 파일을 휴지통으로 보내지 못해서 덮어쓰지 않았어요")));
    }
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
        let abs = std::path::absolute(path)?;
        let wide: Vec<u16> = abs.as_os_str().encode_wide().chain([0, 0]).collect();
        let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
        op.wFunc = FO_DELETE;
        op.pFrom = wide.as_ptr();
        // FOF_WANTNUKEWARNING(0x4000): 휴지통이 없는 드라이브(USB·네트워크)에서는 NOCONFIRMATION 이어도 '영구 삭제' 경고를 띄움.
        // 이게 없으면 윈도우가 말없이 영구 삭제한다. 사용자가 취소하면 fAnyOperationsAborted → 덮어쓰지 않음
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | 0x4000) as u16;
        // SAFETY: pFrom 은 NUL 두 개로 끝나는 경로 하나, 창 없음
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted != 0 || std::fs::symlink_metadata(path).is_ok() {
            if op.fAnyOperationsAborted != 0 {
                return Err(crate::error::plain_io(crate::t!("원래 파일을 휴지통으로 보내지 못해서 덮어쓰지 않았어요")));
            }
            set_file_readonly(path, false);
            let r = unsafe { SHFileOperationW(&mut op) };
            if r != 0 || op.fAnyOperationsAborted != 0 || std::fs::symlink_metadata(path).is_ok() {
                return Err(crate::error::plain_io(crate::t!("원래 파일을 휴지통으로 보내지 못해서 덮어쓰지 않았어요")));
            }
        }
        Ok(())
    }
    #[cfg(not(windows))] {
        match std::fs::remove_file(path) {
            Err(_) => {
                set_file_readonly(path, false);
                std::fs::remove_file(path)
            }
            ok => ok,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn move_to_recycle_bin_refuses_when_no_bin_and_leaves_file() {
        let base = std::env::temp_dir().join(format!("hz-permadelete-{}-{}", std::process::id(), "nobin"));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let p = base.join("keep.txt");
        std::fs::write(&p, b"keep").unwrap();
        std::env::set_var("HZ_FAKE_NO_RECYCLE", "1");
        let e = move_to_recycle_bin(&p).unwrap_err();
        std::env::remove_var("HZ_FAKE_NO_RECYCLE");
        assert!(p.exists(), "휴지통이 없으면 영구 삭제하면 안 됨");
        assert_eq!(std::fs::read(&p).unwrap(), b"keep");
        let msg = e.to_string();
        assert!(msg.contains("휴지통") || msg.contains("덮어"), "{msg}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn civil_roundtrip() {
        for t in [951782400i64, 1_700_000_000, 4_102_444_800] {
            assert_eq!(civil_to_unix(&unix_to_civil(t)), t);
        }
        let s = Stamp { year: 2026, month: 10, day: 30, hour: 12, minute: 34, second: 56, nanos: 0 };
        assert_eq!(unix_to_civil(civil_to_unix(&s)), s);
    }

    #[test]
    fn close_file_ok() {
        let p = std::env::temp_dir().join(format!("hz-close-{}", std::process::id()));
        std::fs::write(&p, b"ok").unwrap();
        let f = std::fs::File::open(&p).unwrap();
        close_file(f).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"ok");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn tests_do_not_open_the_file_manager() {
        assert!(!shell_browse_ok(), "cargo test 에서는 탐색기를 열면 안 됨");
    }

    #[test]
    fn strip_verbatim_wide_handles_dos_unc_and_utf16_len() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let s = |v: Vec<u16>| String::from_utf16(&v).unwrap();
        assert_eq!(s(strip_verbatim_wide(&w(r"\\?\C:\Users\a\LocalCache\한글.txt"))), r"C:\Users\a\LocalCache\한글.txt");
        assert_eq!(s(strip_verbatim_wide(&w(r"\\?\UNC\nas\share\a.zip"))), r"\\nas\share\a.zip");
        assert_eq!(s(strip_verbatim_wide(&w(r"C:\normal\path.txt"))), r"C:\normal\path.txt");
        // 한글 100자 = UTF-8 300바이트지만 UTF-16 100단위이므로 접두사를 벗긴다
        let ko100 = format!(r"\\?\C:\{}", "가".repeat(100));
        assert_eq!(s(strip_verbatim_wide(&w(&ko100))), format!(r"C:\{}", "가".repeat(100)));
        let long = format!(r"\\?\C:\{}", "a".repeat(260));
        assert_eq!(s(strip_verbatim_wide(&w(&long))), long);
    }

    #[test]
    fn path_under_root_ci_matches_only_subpaths() {
        assert!(path_under_root_ci(r"C:\Users\A\AppData\Local\HamsooniZip\x.xml", r"c:\users\a\appdata\local"));
        assert!(!path_under_root_ci(r"C:\Users\A\AppData\Local2\x.xml", r"C:\Users\A\AppData\Local"));
        assert!(!path_under_root_ci(r"D:\MyLink\a.zip", r"C:\Users\A\AppData\Local"));
    }

    #[test]
    fn decode_cmd_output_preserves_utf8() {
        assert_eq!(decode_cmd_output("오류: 지정된 경로를 찾을 수 없습니다.".as_bytes()), "오류: 지정된 경로를 찾을 수 없습니다.");
        assert_eq!(decode_cmd_output(b""), "");
    }
}

/// 파일을 기본 프로그램으로 연다 (미리 보기용; 상주 프로세스 아님)
pub fn open_file(path: &Path) {
    #[cfg(windows)]
    {
        let real = external_path(path);
        let _ = std::process::Command::new("explorer").arg(real).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// 열면 프로그램이 실행될 수 있는 파일인가 (압축 파일 안의 이런 파일은 '열어 보기'를 막고, 풀어서 직접 확인하게 함)
pub fn is_runnable_name(name: &str) -> bool {
    crate::risky::is_runnable_name(name)
}

#[cfg(test)]
mod priority_tests {
    #[test]
    fn worker_priority_is_cpu_only_not_background_mode() {
        // THREAD_MODE_BACKGROUND_BEGIN(0x10000)·END(0x20000) 은 I/O 우선순위까지 '매우 낮음'으로 내려 풀기가 굶는다
        assert_eq!(super::WORKER_THREAD_PRIORITY, -1);
        const { assert!(super::WORKER_THREAD_PRIORITY != 0x10000 && super::WORKER_THREAD_PRIORITY != 0x20000) };
        let src = include_str!("platform.rs");
        let code: String = src.lines().filter(|l| !l.trim_start().starts_with("//") && !l.contains("assert")).collect();
        assert!(!code.contains(concat!("THREAD_MODE_", "BACKGROUND")));
    }

    #[test]
    fn lowest_efficiency_class_dropped_only_when_three_or_more() {
        let a = super::CoreClass { group: 0, mask: 0b0000_1111, class: 0 };
        let b = super::CoreClass { group: 0, mask: 0b1111_0000, class: 1 };
        assert_eq!(super::masks_excluding_lowest(&[a]), None);
        assert_eq!(super::masks_excluding_lowest(&[a, b]), None);
        let c = super::CoreClass { group: 0, mask: 0b0011_0000_0000, class: 2 };
        let got = super::masks_excluding_lowest(&[a, b, c]).expect("drop lowest");
        assert_eq!(got, vec![(0, 0b0011_1111_0000)]);
        // 등급만 다르고 그룹이 갈리면 그룹별로 합침
        let d = super::CoreClass { group: 1, mask: 0b1, class: 2 };
        let got = super::masks_excluding_lowest(&[a, b, c, d]).expect("groups");
        assert_eq!(got, vec![(0, 0b0011_1111_0000), (1, 0b1)]);
        let s = super::summarize_cores(&[a, b, c], true);
        assert!(s.contains("classes=0:4,1:4,2:2") && s.contains("drop_lowest=1") && s.contains("qos=off"));
        assert!(super::use_performance_cpu(false, false));
        assert!(super::use_performance_cpu(false, true));
        assert!(super::use_performance_cpu(true, false));
        assert!(!super::use_performance_cpu(true, true));
        assert!(!super::running_on_battery());
    }

    #[test]
    fn parse_processor_core_record_uses_size_not_union_sizeof() {
        // Relationship=0, Size=48, EfficiencyClass=2, GroupCount=1, Group=0, Mask=0xF
        let mut buf = [0u8; 48];
        buf[4] = 48; // Size
        buf[9] = 2; // EfficiencyClass
        buf[30] = 1; // GroupCount
        buf[32] = 0x0F; // Mask low byte (usize LE)
        let got = super::parse_processor_core_classes(&buf);
        assert_eq!(got, vec![super::CoreClass { group: 0, mask: 0x0F, class: 2 }]);
    }
}


#[cfg(test)]
mod zone_tests {
    use super::minimal_zone_identifier as m;
    #[test]
    fn long_zone_identifier_keeps_internet_mark() {
        let long = format!("[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://example.com/?{}\r\nHostUrl=https://cdn.example.com/a.zip?t={}\r\n", "r".repeat(6000), "t".repeat(9000));
        let raw = super::zone_limit(long.into_bytes()).unwrap();
        assert_eq!(m(&raw).unwrap(), b"[ZoneTransfer]\r\nZoneId=3\r\n");
        let huge = format!("[ZoneTransfer]\r\nHostUrl=https://x/?{}\r\nZoneId=3\r\n", "u".repeat(super::ZONE_MAX));
        assert_eq!(m(&super::zone_limit(huge.into_bytes()).unwrap()).unwrap(), b"[ZoneTransfer]\r\nZoneId=3\r\n");
        assert!(super::zone_limit(Vec::new()).is_none());
    }
    #[test]
    fn q_zone_keeps_only_zone_id() {
        let full = b"[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://example.com/page?u=me\r\nHostUrl=https://cdn.example.com/a.zip\r\n";
        assert_eq!(m(full).unwrap(), b"[ZoneTransfer]\r\nZoneId=3\r\n");
        // BOM·소문자·공백·LF 만
        assert_eq!(m("\u{feff}[zonetransfer]\n zoneid = 4 \nHostUrl=x\n".as_bytes()).unwrap(), b"[ZoneTransfer]\r\nZoneId=4\r\n");
        // ZoneId 가 없으면 주소 줄만 빠지고 나머지는 그대로
        let odd = b"[ZoneTransfer]\r\nLastWriterPackageFamilyName=App\r\nHostUrl=https://x\r\n";
        let out = String::from_utf8(m(odd).unwrap()).unwrap();
        assert!(!out.contains("http") && out.contains("LastWriterPackageFamilyName=App"), "{out}");
        // 주소밖에 없으면 붙이지 않음
        assert!(m(b"[ZoneTransfer]\r\nHostUrl=https://x\r\n").is_none());
        // 다른 섹션의 ZoneId 는 무시
        let other = String::from_utf8(m(b"[Other]\r\nZoneId=3\r\n").unwrap_or_default()).unwrap();
        assert!(!other.contains("[ZoneTransfer]\r\nZoneId=3"));
    }
}

#[cfg(test)]
mod dll_tests {
    /// build-windows.sh 가 같은 DLL 들을 --delayload 로 넘기는지 (목록이 어긋나면 그 DLL 은 exe 옆 가짜가 먼저 읽힐 수 있음)
    /// 7-Zip 엔진이 RtlGenRandom(SystemFunction036 → cryptbase.dll 전달)을 정적으로 가져오지 않게
    #[test]
    fn seven_zip_rng_does_not_import_cryptbase_forwarder() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let b = std::fs::read_to_string(root.join("build.rs")).unwrap();
        assert!(b.contains("CPP/7zip/Hz/hz_rng.h") && b.contains("\"-include\""), "build.rs 가 hz_rng.h 를 강제 포함해야 함");
        let h = std::fs::read_to_string(root.join("vendor/7zip/CPP/7zip/Hz/hz_rng.h")).unwrap();
        assert!(h.contains("#define RtlGenRandom hz_RtlGenRandom"));
        let r = std::fs::read_to_string(root.join("vendor/7zip/CPP/7zip/Crypto/RandGen.cpp")).unwrap();
        assert!(r.contains("#ifndef RtlGenRandom"), "7-Zip 이 RtlGenRandom 을 #ifndef 로 감싸야 우리 이름으로 바뀜");
    }

    #[test]
    fn delayload_list_matches_build_script() {
        for (name, sh) in [("build-windows.sh", include_str!("../build-windows.sh")), ("build-win-tests.sh", include_str!("../tools/build-win-tests.sh"))] {
            let line = sh.lines().find(|l| l.contains("--delayload=$d")).unwrap_or_else(|| panic!("{name}: --delayload 없음"));
            let listed: Vec<&str> = line.split("for d in ").nth(1).unwrap().split(';').next().unwrap().split_whitespace().collect();
            assert_eq!(listed, super::DELAY_LOADED_DLLS, "{name}");
            assert!(sh.contains("$DELAY"), "{name}: RUSTFLAGS 에 안 넣음");
            // 미리 읽는(정적) DLL 도 System32 에서만: 실행 파일 머리의 DependentLoadFlags = LOAD_LIBRARY_SEARCH_SYSTEM32
            // (Rust·C 코드가 주소를 바로 쓰는 dwmapi·bcrypt 는 delay-load 가 안 됨 → 이 깃발이 막음)
            assert!(line.contains("--dependent-load-flag=0x800"), "{name}: --dependent-load-flag=0x800 없음");
        }
    }
}

/// FAT32 한 파일 최대 크기
pub const FAT32_MAX_FILE: u64 = u32::MAX as u64;

/// 이 경로가 있는 드라이브가 FAT32 인가 (한 파일 4GB 미만). 모르면 false.
/// 리눅스 시험용: HZ_FAKE_FAT32 가 있으면 true
pub fn is_fat32(_path: &Path) -> bool {
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW};
        let mut cur = Some(_path);
        while let Some(c) = cur.filter(|c| !c.exists()) {
            cur = c.parent();
        }
        let Some(p) = cur else { return false };
        let Ok(abs) = std::path::absolute(p) else { return false };
        let wide: Vec<u16> = abs.as_os_str().encode_wide().chain([0]).collect();
        let mut root = [0u16; 1024];
        // SAFETY: NUL 로 끝나는 경로, 버퍼 길이 전달
        if unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
            return false;
        }
        let mut fs = [0u16; 64];
        // SAFETY: root 는 NUL 로 끝남, 쓰지 않는 칸은 null, 버퍼 길이 전달
        let ok = unsafe { GetVolumeInformationW(root.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), fs.len() as u32) };
        if ok == 0 {
            return false;
        }
        let n = fs.iter().position(|&c| c == 0).unwrap_or(fs.len());
        String::from_utf16_lossy(&fs[..n]).eq_ignore_ascii_case("FAT32")
    }
    #[cfg(not(windows))] {
        if let Some(p) = std::env::var_os("HZ_FAKE_FAT32_PATH") {
            let mark = std::path::PathBuf::from(p);
            if _path == mark || _path.starts_with(&mark) {
                return true;
            }
        }
        std::env::var_os("HZ_FAKE_FAT32").is_some()
    }
}

fn nearest_existing(p: &Path) -> Option<&Path> {
    let mut cur = Some(p);
    while let Some(c) = cur.filter(|c| !c.exists()) {
        cur = c.parent();
    }
    cur
}

/// 두 경로(없으면 가까운 상위 폴더)가 같은 드라이브(볼륨)에 있는가. 모르면 true (= 지금처럼 동작).
/// 리눅스 시험: `HZ_FAKE_OTHER_VOLUME` 이 있으면 false.
pub fn same_volume(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW;
        let root = |p: &Path| -> Option<String> {
            let abs = std::path::absolute(nearest_existing(p)?).ok()?;
            let wide: Vec<u16> = abs.as_os_str().encode_wide().chain([0]).collect();
            let mut buf = [0u16; 1024];
            // SAFETY: NUL 로 끝나는 경로, 버퍼 길이 전달
            if unsafe { GetVolumePathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } == 0 {
                return None;
            }
            let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..n]).to_lowercase())
        };
        match (root(a), root(b)) {
            (Some(x), Some(y)) => x == y,
            _ => true,
        }
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::MetadataExt;
        if std::env::var_os("HZ_FAKE_OTHER_VOLUME").is_some() {
            return false;
        }
        let dev = |p: &Path| nearest_existing(p).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.dev());
        match (dev(a), dev(b)) {
            (Some(x), Some(y)) => x == y,
            _ => true,
        }
    }
}

/// 윈도우가 깔린 드라이브의 뿌리 (`C:\`). 리눅스는 `HZ_FAKE_SYSTEM_DRIVE` 또는 `/`
pub fn system_drive() -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let d = std::env::var_os("SystemDrive").map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "C:".into());
        std::path::PathBuf::from(format!("{d}\\"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HZ_FAKE_SYSTEM_DRIVE").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("/"))
    }
}

/// 이 경로(없으면 가까운 상위 폴더)가 있는 드라이브의 남은 공간. 모르면 None.
pub fn free_space_near(p: &Path) -> Option<u64> {
    crate::diag::sys::free_disk_near(p)
}

/// 이 번호의 프로세스가 지금 돌고 있는가 (모르면 돌고 있다고 본다: 남의 파일을 지우지 않게)
pub fn process_alive(pid: u32) -> bool {
    #[cfg(windows)] {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        // SAFETY: 핸들은 열렸을 때만 쓰고 닫는다
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0;
            CloseHandle(h);
            !ok || code == STILL_ACTIVE as u32
        }
    }
    #[cfg(not(windows))] {
        Path::new(&format!("/proc/{pid}")).exists()
    }
}

/// 이 번호 프로세스의 시작 시각(비교용 숫자). 모르면 None. 잠금의 pid 가 재사용됐는지 볼 때 씀.
pub fn process_start_key(pid: u32) -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        // SAFETY: 핸들은 열렸을 때만 쓰고 닫는다
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let z = windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut c, mut e, mut k, mut u) = (z, z, z, z);
            let ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
            CloseHandle(h);
            if ok == 0 {
                return None;
            }
            Some(((c.dwHighDateTime as u64) << 32) | (c.dwLowDateTime as u64))
        }
    }
    #[cfg(not(windows))]
    {
        let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let rest = s.rsplit_once(')')?.1;
        let f: Vec<&str> = rest.split_whitespace().collect();
        // /proc/pid/stat 필드 22 starttime = comm 다음(필드 3)부터 세면 20번째(인덱스 19)
        f.get(19)?.parse().ok()
    }
}

/// 이 경로가 있던 드라이브가 없어졌는가 (USB 를 뺐거나 메모리 카드를 꺼냄, 네트워크 공유가 끊김)
pub fn volume_missing(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{r}")).unwrap_or_else(|| s.strip_prefix(r"\\?\").unwrap_or(&s).to_string());
    #[cfg(windows)] {
        let b = s.as_bytes();
        let root = if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
            format!("{}:\\", b[0] as char)
        } else if let Some(rest) = s.strip_prefix(r"\\") {
            let mut it = rest.split('\\').filter(|x| !x.is_empty());
            match (it.next(), it.next()) {
                (Some(server), Some(share)) => format!(r"\\{server}\{share}\"),
                _ => return false,
            }
        } else {
            return false;
        };
        std::fs::metadata(&root).is_err()
    }
    #[cfg(not(windows))] {
        // 시험용: 이 접두사로 시작하는 경로는 드라이브가 빠진 것으로 본다
        std::env::var_os("HZ_FAKE_GONE_VOLUME").is_some_and(|pre| !pre.is_empty() && s.starts_with(&*pre.to_string_lossy()))
    }
}

/// 안내 문구에 쓸 드라이브 이름 (윈도우 `E:`, 네트워크는 `\\서버\공유`, 그 밖은 폴더 이름)
pub fn volume_label(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let s = raw.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{r}")).unwrap_or_else(|| raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string());
    let b = s.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        return format!("{}:", (b[0] as char).to_ascii_uppercase());
    }
    if let Some(rest) = s.strip_prefix(r"\\") {
        let mut it = rest.split(['\\', '/']).filter(|x| !x.is_empty());
        if let (Some(server), Some(share)) = (it.next(), it.next()) {
            return format!(r"\\{server}\{share}");
        }
    }
    path.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| s.trim_end_matches(['/', '\\']).to_string())
}

/// 이 경로가 USB·메모리 카드 같은 이동식 드라이브에 있는가 (모르면 false)
pub fn is_removable_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    #[cfg(windows)] {
        use std::os::windows::ffi::OsStrExt;
        let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
        let b = s.as_bytes();
        if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
            let root: Vec<u16> = std::ffi::OsStr::new(&format!("{}:\\", b[0] as char)).encode_wide().chain([0]).collect();
            // DRIVE_REMOVABLE = 2
            // SAFETY: NUL 로 끝나는 드라이브 루트
            return unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) } == 2;
        }
        false
    }
    #[cfg(not(windows))] {
        // 시험용: 이 접두사로 시작하면 이동식 드라이브로 봄
        std::env::var_os("HZ_FAKE_REMOVABLE").is_some_and(|pre| !pre.is_empty() && s.starts_with(&*pre.to_string_lossy()))
    }
}

/// 윈도우에서 실제 권한·속성을 읽어 확인 (5070 가상 PC 등 윈도우에서 `cargo test` 로 돎)
#[cfg(all(test, windows))]
mod acl_tests {
    use super::*;
    use windows_sys::Win32::Security::Authorization::{ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{SetFileSecurityW, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION};
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;

    fn sddl_of(p: &Path) -> String {
        let w = wide_fs(p).unwrap();
        let (mut dacl, mut sd) = (std::ptr::null_mut(), std::ptr::null_mut());
        unsafe {
            assert_eq!(GetNamedSecurityInfoW(w.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(), &mut dacl, std::ptr::null_mut(), &mut sd), 0);
            let mut s: *mut u16 = std::ptr::null_mut();
            assert!(ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, 1, DACL_SECURITY_INFORMATION, &mut s, std::ptr::null_mut()) != 0);
            let mut n = 0;
            while *s.add(n) != 0 {
                n += 1;
            }
            let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
            windows_sys::Win32::Foundation::LocalFree(s.cast());
            windows_sys::Win32::Foundation::LocalFree(sd);
            out
        }
    }

    fn set_sddl(p: &Path, sddl: &str, protect: bool) {
        let ws: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let w = wide_fs(p).unwrap();
        unsafe {
            let mut sd = std::ptr::null_mut();
            assert!(ConvertStringSecurityDescriptorToSecurityDescriptorW(ws.as_ptr(), 1, &mut sd, std::ptr::null_mut()) != 0);
            let flags = DACL_SECURITY_INFORMATION | if protect { PROTECTED_DACL_SECURITY_INFORMATION } else { 0 };
            assert!(SetFileSecurityW(w.as_ptr(), flags, sd) != 0);
            windows_sys::Win32::Foundation::LocalFree(sd);
        }
    }

    /// 괄호 하나씩 = 권한 항목 하나
    fn aces(sddl: &str) -> Vec<String> {
        sddl.split('(').skip(1).map(|a| a.trim_end_matches(')').to_string()).collect()
    }

    fn not_indexed(p: &Path) -> bool {
        attrs_of(p).unwrap() & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED != 0
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("hz-acl-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 대상 폴더: 모든 사용자 읽기(BU)를 물려줌. 잠긴 임시 폴더에서 만든 결과를 옮긴 뒤 맞추면 그 권한만 남고 「색인 안 함」도 빠져야 함
    #[test]
    fn acl_result_from_locked_temp_inherits_dest_and_index_flag() {
        let d = scratch("fit");
        let (tmp, dst) = (d.join("tmp"), d.join("dst"));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        set_sddl(&dst, "D:(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;AU)(A;OICI;FR;;;BU)", true);
        restrict_to_current_user(&tmp);
        mark_not_content_indexed(&tmp);
        std::fs::write(tmp.join("r.zip"), b"PK").unwrap();
        std::fs::create_dir_all(tmp.join("t/sub")).unwrap();
        std::fs::write(tmp.join("t/sub/x.txt"), b"x").unwrap();
        assert!(not_indexed(&tmp.join("r.zip")), "시험 전제: 임시 폴더 안 파일은 색인 안 함을 물려받음");
        std::fs::rename(tmp.join("r.zip"), dst.join("r.zip")).unwrap();
        std::fs::rename(tmp.join("t"), dst.join("t")).unwrap();
        assert!(aces(&sddl_of(&dst.join("r.zip"))).iter().all(|a| !a.contains(";ID;")), "시험 전제: 옮기기만 하면 폴더 권한을 못 받음");
        assert!(fit_to_folder(&dst.join("r.zip")));
        assert!(fit_to_folder(&dst.join("t")));
        for p in [dst.join("r.zip"), dst.join("t"), dst.join("t/sub"), dst.join("t/sub/x.txt")] {
            let s = sddl_of(&p);
            let a = aces(&s);
            assert!(!a.is_empty() && a.iter().all(|x| x.contains("ID")), "{}: 물려받은 것만 남아야 함: {s}", p.display());
            assert!(a.iter().any(|x| x.ends_with(";BU") && x.contains("FR")), "{}: 모든 사용자 읽기를 물려받아야 함: {s}", p.display());
            assert!(!s.starts_with("D:P"), "{}: 물려받기가 막혀 있으면 안 됨: {s}", p.display());
            assert!(!not_indexed(&p), "{}: 색인 안 함이 남으면 안 됨", p.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 대상 폴더가 색인 안 함이면 결과도 따름
    #[test]
    fn acl_index_flag_follows_dest_folder_when_set() {
        let d = scratch("nci");
        let (tmp, dst) = (d.join("tmp"), d.join("dst"));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        mark_not_content_indexed(&dst);
        std::fs::write(tmp.join("r.7z"), b"7z").unwrap();
        std::fs::rename(tmp.join("r.7z"), dst.join("r.7z")).unwrap();
        assert!(!not_indexed(&dst.join("r.7z")));
        assert!(fit_to_folder(&dst.join("r.7z")));
        assert!(not_indexed(&dst.join("r.7z")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 덮어쓴 파일: 원래 파일에 사용자가 직접 준 권한(손님 읽기)은 남고, 물려받는 것은 폴더에서 다시
    #[test]
    fn acl_replaced_file_keeps_user_given_entry() {
        let d = scratch("keep");
        let (tmp, dst) = (d.join("tmp"), d.join("dst"));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        set_sddl(&dst, "D:(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;AU)(A;OICI;FR;;;BU)", true);
        let old = dst.join("a.zip");
        std::fs::write(&old, b"old").unwrap();
        set_sddl(&old, "D:(A;;FR;;;BG)", false);
        let look = look_of(&old).unwrap();
        restrict_to_current_user(&tmp);
        mark_not_content_indexed(&tmp);
        std::fs::write(tmp.join("n"), b"new").unwrap();
        std::fs::rename(tmp.join("n"), &old).unwrap();
        assert!(put_look(&old, &look));
        let s = sddl_of(&old);
        let a = aces(&s);
        assert!(a.iter().any(|x| x == "A;;FR;;;BG"), "직접 준 손님 읽기가 남아야 함: {s}");
        assert!(a.iter().any(|x| x.contains("ID") && x.ends_with(";BU")), "폴더 것도 물려받아야 함: {s}");
        assert_eq!(a.iter().filter(|x| !x.contains("ID")).count(), 1, "임시 폴더 권한이 섞이면 안 됨: {s}");
        assert!(!not_indexed(&old));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 폴더가 물려주는 권한이 하나도 없으면 손대지 않음 (빈 권한으로 아무도 못 여는 일 막기)
    #[test]
    fn acl_folder_without_inheritable_entries_is_left_alone() {
        let d = scratch("noinh");
        let dst = d.join("dst");
        std::fs::create_dir_all(&dst).unwrap();
        set_sddl(&dst, "D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;AU)", true);
        std::fs::write(dst.join("f"), b"f").unwrap();
        let before = sddl_of(&dst.join("f"));
        assert!(fit_to_folder(&dst.join("f")));
        let after = sddl_of(&dst.join("f"));
        assert_eq!(before, after);
        assert!(!aces(&after).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
