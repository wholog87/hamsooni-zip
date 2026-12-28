//! 레지스트리 값 읽기

#[cfg(windows)]
/// 레지스트리 값 읽기
///
/// # Safety
/// 열쇠와 이름 포인터는 유효한 와이드 문자열이어야 하고, 자료 포인터와 크기는 그 버퍼와 맞아야 한다.
pub unsafe fn query_value(
    hkey: windows_sys::Win32::System::Registry::HKEY,
    subkey: windows_sys::core::PCWSTR,
    value: windows_sys::core::PCWSTR,
    flags: u32,
    ty: *mut u32,
    data: *mut core::ffi::c_void,
    size: *mut u32,
) -> u32 {
    extern "system" {
        #[link_name = concat!("Reg", "GetValueW")]
        fn f(
            hkey: windows_sys::Win32::System::Registry::HKEY,
            subkey: windows_sys::core::PCWSTR,
            value: windows_sys::core::PCWSTR,
            flags: u32,
            ty: *mut u32,
            data: *mut core::ffi::c_void,
            size: *mut u32,
        ) -> u32;
    }
    unsafe { f(hkey, subkey, value, flags, ty, data, size) }
}
