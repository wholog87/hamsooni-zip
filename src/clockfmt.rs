//! 예약 시각 표시: 오전·오후 또는 24시간. 저장 값은 항상 24시간(0–23시).
use std::sync::atomic::{AtomicU8, Ordering};

use crate::t;

/// 설정 값. 기본은 윈도우 시계를 따름.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ClockPref {
    #[default]
    Auto,
    Hours12,
    Hours24,
}

impl ClockPref {
    pub fn key(self) -> &'static str {
        match self {
            ClockPref::Auto => "auto",
            ClockPref::Hours12 => "12",
            ClockPref::Hours24 => "24",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(ClockPref::Auto),
            "12" => Some(ClockPref::Hours12),
            "24" => Some(ClockPref::Hours24),
            _ => None,
        }
    }
}

/// 실제로 쓰는 표시 방식
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockStyle {
    Hours12,
    Hours24,
}

// 0 = 12시간, 1 = 24시간. 기본은 24시간(리눅스·알 수 없으면 이 값).
static STYLE: AtomicU8 = AtomicU8::new(1);

pub fn style() -> ClockStyle {
    if STYLE.load(Ordering::Relaxed) == 0 { ClockStyle::Hours12 } else { ClockStyle::Hours24 }
}

pub fn set_style(s: ClockStyle) {
    STYLE.store(match s { ClockStyle::Hours12 => 0, ClockStyle::Hours24 => 1 }, Ordering::Relaxed);
}

/// 설정을 화면에 반영
pub fn apply(pref: ClockPref) {
    set_style(effective(pref));
}

pub fn effective(pref: ClockPref) -> ClockStyle {
    match pref {
        ClockPref::Auto => system_clock(),
        ClockPref::Hours12 => ClockStyle::Hours12,
        ClockPref::Hours24 => ClockStyle::Hours24,
    }
}

/// 윈도우 시계. 시험은 `HZ_CLOCK_SYSTEM=12` 또는 `24`. 알 수 없으면 24시간.
pub fn system_clock() -> ClockStyle {
    if let Ok(v) = std::env::var("HZ_CLOCK_SYSTEM") {
        match v.trim() {
            "12" => return ClockStyle::Hours12,
            "24" => return ClockStyle::Hours24,
            _ => {}
        }
    }
    windows_system_clock().unwrap_or(ClockStyle::Hours24)
}

pub fn clock_from_itime(s: &str) -> Option<ClockStyle> {
    match s.trim() {
        "0" => Some(ClockStyle::Hours12),
        "1" => Some(ClockStyle::Hours24),
        _ => None,
    }
}

/// 따옴표 안은 무시. `t` 또는 `h` 가 있으면 12시간, `H` 만 있으면 24시간.
pub fn clock_from_stimeformat(s: &str) -> Option<ClockStyle> {
    let mut out = String::new();
    let mut quoted = false;
    for c in s.chars() {
        if c == '\'' {
            quoted = !quoted;
            continue;
        }
        if !quoted {
            out.push(c);
        }
    }
    if out.contains('t') || out.contains('h') {
        Some(ClockStyle::Hours12)
    } else if out.contains('H') {
        Some(ClockStyle::Hours24)
    } else {
        None
    }
}

#[cfg(windows)]
fn windows_system_clock() -> Option<ClockStyle> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocaleInfoEx(locale: *const u16, lc_type: u32, data: *mut u16, cch: i32) -> i32;
    }
    const LOCALE_ITIME: u32 = 0x0000_0023;
    const LOCALE_STIMEFORMAT: u32 = 0x0000_1003;
    fn read(lc: u32) -> Option<String> {
        unsafe {
            let n = GetLocaleInfoEx(std::ptr::null(), lc, std::ptr::null_mut(), 0);
            if n <= 0 {
                return None;
            }
            let mut buf = vec![0u16; n as usize];
            let n = GetLocaleInfoEx(std::ptr::null(), lc, buf.as_mut_ptr(), n);
            if n <= 1 {
                return None;
            }
            Some(String::from_utf16_lossy(&buf[..n as usize - 1]))
        }
    }
    read(LOCALE_ITIME).as_deref().and_then(clock_from_itime)
        .or_else(|| read(LOCALE_STIMEFORMAT).as_deref().and_then(clock_from_stimeformat))
}

#[cfg(not(windows))]
fn windows_system_clock() -> Option<ClockStyle> {
    None
}

/// 0–23시 → (1–12, 오전이면 true)
pub fn to_12(hour: u8) -> (u8, bool) {
    match hour {
        0 => (12, true),
        1..=11 => (hour, true),
        12 => (12, false),
        h => (h.saturating_sub(12).max(1), false),
    }
}

pub fn from_12(h12: u8, am: bool) -> u8 {
    let h = h12.clamp(1, 12);
    match (h, am) {
        (12, true) => 0,
        (12, false) => 12,
        (h, true) => h,
        (h, false) => h + 12,
    }
}

pub fn format_hm(hour: u8, minute: u8, style: ClockStyle) -> String {
    match style {
        ClockStyle::Hours24 => format!("{hour:02}:{minute:02}"),
        ClockStyle::Hours12 => {
            let (h, am) = to_12(hour);
            let hm = format!("{h:02}:{minute:02}");
            if am { t!("오전 {a0}", a0 = hm) } else { t!("오후 {a0}", a0 = hm) }
        }
    }
}

pub fn format_hm_current(hour: u8, minute: u8) -> String {
    format_hm(hour, minute, style())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twelve_hour_edges_round_trip() {
        let cases = [
            (0, 12, true),
            (1, 1, true),
            (11, 11, true),
            (12, 12, false),
            (13, 1, false),
            (23, 11, false),
        ];
        for (h24, h12, am) in cases {
            assert_eq!(to_12(h24), (h12, am), "to_12({h24})");
            assert_eq!(from_12(h12, am), h24, "from_12({h12}, {am})");
        }
        for h in 0u8..=23 {
            let (h12, am) = to_12(h);
            assert_eq!(from_12(h12, am), h, "round trip {h}");
        }
        // 24시간 저장 값이 표시를 바꿔도 그대로
        assert_eq!(format_hm(0, 0, ClockStyle::Hours24), "00:00");
        assert_eq!(format_hm(12, 0, ClockStyle::Hours24), "12:00");
        assert_eq!(format_hm(23, 59, ClockStyle::Hours24), "23:59");
        let midnight = format_hm(0, 0, ClockStyle::Hours12);
        let noon = format_hm(12, 0, ClockStyle::Hours12);
        assert!(midnight.contains("12:00"), "{midnight}");
        assert!(noon.contains("12:00"), "{noon}");
        assert_ne!(midnight, noon);
        let am1 = format_hm(1, 5, ClockStyle::Hours12);
        let pm1 = format_hm(13, 5, ClockStyle::Hours12);
        assert!(am1.contains("01:05"), "{am1}");
        assert!(pm1.contains("01:05"), "{pm1}");
        assert_ne!(am1, pm1);
    }

    #[test]
    fn locale_strings_pick_12_or_24() {
        assert_eq!(clock_from_itime("0"), Some(ClockStyle::Hours12));
        assert_eq!(clock_from_itime("1"), Some(ClockStyle::Hours24));
        assert_eq!(clock_from_itime(" 1 "), Some(ClockStyle::Hours24));
        assert_eq!(clock_from_itime(""), None);
        assert_eq!(clock_from_stimeformat("h:mm:ss tt"), Some(ClockStyle::Hours12));
        assert_eq!(clock_from_stimeformat("hh:mm tt"), Some(ClockStyle::Hours12));
        assert_eq!(clock_from_stimeformat("HH:mm:ss"), Some(ClockStyle::Hours24));
        assert_eq!(clock_from_stimeformat("H:mm"), Some(ClockStyle::Hours24));
        // 따옴표 안의 H 는 무시
        assert_eq!(clock_from_stimeformat("h:mm 'H' tt"), Some(ClockStyle::Hours12));
        assert_eq!(ClockPref::from_key("auto"), Some(ClockPref::Auto));
        assert_eq!(ClockPref::from_key("12"), Some(ClockPref::Hours12));
        assert_eq!(ClockPref::from_key("24"), Some(ClockPref::Hours24));
        assert_eq!(ClockPref::from_key("system"), None);
        assert_eq!(effective(ClockPref::Hours12), ClockStyle::Hours12);
        assert_eq!(effective(ClockPref::Hours24), ClockStyle::Hours24);
    }

    #[test]
    fn switching_style_keeps_stored_24h_and_updates_display() {
        set_style(ClockStyle::Hours24);
        assert_eq!(style(), ClockStyle::Hours24);
        assert_eq!(format_hm_current(0, 0), "00:00");
        set_style(ClockStyle::Hours12);
        let shown = format_hm_current(0, 0);
        assert!(shown.contains("12:00"), "{shown}");
        set_style(ClockStyle::Hours24);
        assert_eq!(format_hm_current(0, 0), "00:00");
    }
}
