//! 프로세스/시스템 수치 수집. Windows 는 Win32 API, 그 외(개발용 Linux)는 /proc. 모두 읽기 전용.
use super::report::{ProcStats, SysInfo};
use std::path::Path;

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX, OSVERSIONINFOW};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessTimes};
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;

    fn ft(f: FILETIME) -> u64 {
        ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
    }

    pub fn cpu_time_ms() -> Option<u64> {
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut c, mut e, mut k, mut u) = (z, z, z, z);
        // SAFETY: 모두 유효한 로컬 변수 포인터
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
        if ok == 0 {
            return None;
        }
        Some((ft(k) + ft(u)) / 10_000) // 100ns → ms
    }

    pub fn memory() -> (Option<u64>, Option<u64>, Option<u64>) {
        // SAFETY: 구조체는 0 초기화 + cb 설정 후 전달
        unsafe {
            let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            m.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let ok = K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb);
            if ok == 0 {
                return (None, None, None);
            }
            (Some(m.WorkingSetSize as u64), Some(m.PrivateUsage as u64), Some(m.PeakWorkingSetSize as u64))
        }
    }

    pub fn thread_count() -> Option<u32> {
        // SAFETY: 스냅샷 핸들은 사용 후 닫음, 구조체 dwSize 설정
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return None;
            }
            let pid = GetCurrentProcessId();
            let mut te: THREADENTRY32 = std::mem::zeroed();
            te.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            let mut n = 0u32;
            let mut ok = Thread32First(snap, &mut te);
            while ok != 0 {
                if te.th32OwnerProcessID == pid {
                    n += 1;
                }
                ok = Thread32Next(snap, &mut te);
            }
            CloseHandle(snap);
            Some(n)
        }
    }

    fn reg_string(subkey: &str, value: &str) -> Option<String> {
        let sk: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
        let v: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        let mut buf = [0u16; 256];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: 버퍼/크기 유효
        let r = unsafe { crate::regquery::query_value(HKEY_LOCAL_MACHINE, sk.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
        if r != 0 {
            return None;
        }
        let len = (size as usize / 2).saturating_sub(1).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]).trim().to_string())
    }

    /// 윈도우 빌드 번호 (예: 26100). 윈도우 11 새 메뉴(포터블판)만 씀
    #[cfg(not(feature = "store"))]
    pub fn os_build() -> Option<u32> {
        // SAFETY: RtlGetVersion 은 항상 성공하는 ntdll 함수
        let b = unsafe {
            let mut v: OSVERSIONINFOW = std::mem::zeroed();
            v.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
            RtlGetVersion(&mut v);
            v.dwBuildNumber
        };
        Some(b)
    }

    pub fn os_string() -> String {
        // SAFETY: RtlGetVersion 은 항상 성공하는 ntdll 함수
        let (maj, min, build) = unsafe {
            let mut v: OSVERSIONINFOW = std::mem::zeroed();
            v.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
            RtlGetVersion(&mut v);
            (v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber)
        };
        let mut product = reg_string("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "ProductName").unwrap_or_default();
        // 윈도 11 도 레지스트리 ProductName 에는 "Windows 10" 으로 남아 있음 → 빌드 번호(22000 이상)로 바로잡음
        if build >= 22000 {
            product = product.replacen("Windows 10", "Windows 11", 1);
        }
        let disp = reg_string("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "DisplayVersion").unwrap_or_default();
        format!("{product} {disp} (Windows {maj}.{min}, build {build})").trim().to_string()
    }

    pub fn cpu_model() -> String {
        reg_string("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString").unwrap_or_default()
    }

    pub fn ram() -> (Option<u64>, Option<u64>) {
        // SAFETY: dwLength 설정
        unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut m) == 0 {
                return (None, None);
            }
            (Some(m.ullTotalPhys), Some(m.ullAvailPhys))
        }
    }

    pub fn free_disk(p: &Path) -> Option<u64> {
        let w: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut avail = 0u64;
        // SAFETY: 널 종료 경로, 유효 포인터
        let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut()) };
        if ok == 0 { None } else { Some(avail) }
    }
}

#[cfg(not(windows))]
mod lin {
    use super::*;

    fn status_kb(key: &str) -> Option<u64> {
        let s = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = s.lines().find(|l| l.starts_with(key))?;
        line.split_whitespace().nth(1)?.parse::<u64>().ok().map(|kb| kb * 1024)
    }

    pub fn cpu_time_ms() -> Option<u64> {
        let s = std::fs::read_to_string("/proc/self/stat").ok()?;
        let rest = s.rsplit_once(')')?.1;
        let f: Vec<&str> = rest.split_whitespace().collect();
        let (u, k) = (f.get(11)?.parse::<u64>().ok()?, f.get(12)?.parse::<u64>().ok()?);
        Some((u + k) * 10) // 100 ticks/s
    }
    pub fn memory() -> (Option<u64>, Option<u64>, Option<u64>) {
        (status_kb("VmRSS:"), status_kb("RssAnon:"), status_kb("VmHWM:"))
    }
    pub fn thread_count() -> Option<u32> {
        std::fs::read_to_string("/proc/self/status").ok()?.lines().find(|l| l.starts_with("Threads:"))?.split_whitespace().nth(1)?.parse().ok()
    }
    pub fn os_string() -> String {
        std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|s| s.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
            .unwrap_or_else(|| "Linux".into())
    }
    pub fn cpu_model() -> String {
        std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|s| s.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split_once(':')).map(|(_, v)| v.trim().to_string()))
            .unwrap_or_default()
    }
    pub fn ram() -> (Option<u64>, Option<u64>) {
        let s = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let get = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok()).map(|kb| kb * 1024);
        (get("MemTotal:"), get("MemAvailable:"))
    }
    pub fn free_disk(p: &Path) -> Option<u64> {
        use std::os::unix::ffi::OsStrExt;
        let p = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
        // SAFETY: 유효한 널 종료 경로와 statvfs 출력 버퍼. 읽기 전용 조회.
        unsafe {
            let mut s: libc::statvfs = std::mem::zeroed();
            if libc::statvfs(p.as_ptr(), &mut s) == 0 {
                Some((s.f_bavail as u64).saturating_mul(s.f_frsize as u64))
            } else {
                None
            }
        }
    }
}

#[cfg(windows)]
use win as imp;
#[cfg(not(windows))]
use lin as imp;

/// 가까운 기존 상위 폴더를 찾아 여유 공간 조회
pub fn free_disk_near(p: &Path) -> Option<u64> {
    let mut cur = Some(p);
    while let Some(c) = cur {
        if c.exists() {
            return imp::free_disk(c);
        }
        cur = c.parent();
    }
    None
}

pub fn proc_stats(uptime_ms: u64, op_cpu_start_ms: Option<u64>) -> ProcStats {
    let cpu = imp::cpu_time_ms();
    let (ws, private, peak) = imp::memory();
    ProcStats {
        uptime_ms,
        cpu_time_ms: cpu,
        op_cpu_ms: match (cpu, op_cpu_start_ms) {
            (Some(c), Some(s)) => Some(c.saturating_sub(s)),
            _ => None,
        },
        working_set: ws,
        private_bytes: private,
        peak_working_set: peak,
        threads: imp::thread_count(),
    }
}

pub fn cpu_time_ms() -> Option<u64> {
    imp::cpu_time_ms()
}

pub fn ram_now() -> (Option<u64>, Option<u64>) {
    imp::ram()
}

/// 바뀌지 않는 시스템 정보 (시작할 때 한 번 수집해 보관 → 크래시 중 재수집 불필요)
pub fn static_info() -> SysInfo {
    let (total, avail) = imp::ram();
    SysInfo {
        os: imp::os_string(),
        ram_total: total,
        ram_avail: avail,
        cpu_model: imp::cpu_model(),
        cores: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
    }
}

/// 윈도우 빌드 번호 (윈도우가 아니면 None)
#[cfg(all(windows, not(feature = "store")))]
pub fn os_build() -> Option<u32> {
    imp::os_build()
}
