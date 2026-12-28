//! 메모리 절약 도구 (윈도우 전용 부분은 다른 OS 에서는 안전한 no-op/대체 동작).
//!

//! - `map_file_static`: 큰 글꼴 파일을 Vec 로 읽지 않고 메모리 맵으로 연다 → 개인(private) 메모리 0
//!   실제로 쓰는 페이지(글리프 몇 개)만 작업 집합에 올라온다.
//! - `trim_working_set`: 한가해졌을 때 한 번 작업 집합을 비운다. **작업 집합(WS)만** 줄고 private bytes 는 그대로다.
//! - `lab`: 측정 전용 빌드(`--features memlab`)에서만 환경변수 HZ_LAB=플래그,... 로 개선 항목을 개별로 켠다.
//!   일반 빌드에서는 항상 true (= 개선이 항상 켜짐). 측정이 끝나면 의미 없는 스위치이므로 일반 빌드에는 환경변수 읽기가 없다.

/// 개선 항목 스위치. 측정 빌드: HZ_LAB 에 이름이 있을 때만 true. 일반 빌드: 항상 true(개선이 켜짐).
#[cfg(feature = "memlab")]
pub fn lab(flag: &str) -> bool {
    lab_only(flag)
}
#[cfg(not(feature = "memlab"))]
#[inline]
pub fn lab(_flag: &str) -> bool {
    true
}

/// 측정 전용 스위치 (일반 빌드에서는 항상 false → 어떤 경우에도 배포 동작에 영향 없음).
#[cfg(feature = "memlab")]
pub fn lab_only(flag: &str) -> bool {
    std::env::var("HZ_LAB").map(|v| v.split(',').any(|f| f.trim() == flag)).unwrap_or(false)
}
#[cfg(not(feature = "memlab"))]
#[inline]
pub fn lab_only(_flag: &str) -> bool {
    false
}

/// 파일 전체를 읽기 전용으로 메모리 맵하고 프로그램 끝까지 유지하는 슬라이스로 돌려준다 (윈도우만). 실패하면 None.
#[cfg(windows)]
pub fn map_file_static(path: &std::path::Path) -> Option<&'static [u8]> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, GetFileSizeEx, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, OPEN_EXISTING};
    use windows_sys::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: 모든 핸들은 이 함수 안에서 검사하고 닫는다. 뷰는 일부러 닫지 않아 'static 으로 쓴다(읽기 전용).
    unsafe {
        let f = CreateFileW(wide.as_ptr(), GENERIC_READ, FILE_SHARE_READ, std::ptr::null(), OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut());
        if f == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut size: i64 = 0;
        if GetFileSizeEx(f, &mut size) == 0 || size <= 0 || size > (256 << 20) {
            CloseHandle(f);
            return None;
        }
        let m = CreateFileMappingW(f, std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null());
        CloseHandle(f);
        if m.is_null() {
            return None;
        }
        let view = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
        CloseHandle(m); // 뷰가 매핑 객체를 붙들고 있으므로 닫아도 유지됨
        if view.Value.is_null() {
            return None;
        }
        Some(std::slice::from_raw_parts(view.Value as *const u8, size as usize))
    }
}
#[cfg(not(windows))]
pub fn map_file_static(_path: &std::path::Path) -> Option<&'static [u8]> {
    None
}

/// 작업 집합 비우기(윈도우만). 필요한 페이지는 쓸 때 다시 올라온다. 개인 메모리(private bytes)는 줄지 않는다.
pub fn trim_working_set() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: 현재 프로세스 의사 핸들에 대한 단순 호출
        unsafe {
            K32EmptyWorkingSet(GetCurrentProcess());
        }
    }
}
