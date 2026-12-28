//! 상세 모드 「추가 세부 조정」. 일반·쉬운 모드에서는 기본값만 쓴다. 이 PC 에만 저장, 통신 없음.
use crate::settings::UiMode;

pub const CONFIRM_BIG_GB_DEFAULT: u32 = 32;
pub const CONFIRM_BIG_GB_MIN: u32 = 1;
pub const CONFIRM_BIG_GB_MAX: u32 = 1024;
pub const CONFIRM_MANY_DEFAULT: u32 = 500_000;
pub const CONFIRM_MANY_MIN: u32 = 1_000;
pub const CONFIRM_MANY_MAX: u32 = 5_000_000;
pub const NOTIFY_MIN_S_DEFAULT: u16 = 10;
pub const NOTIFY_MIN_S_MAX: u16 = 300;
pub const PREVIEW_WINDOWS_DEFAULT: u8 = 4;
pub const PREVIEW_WINDOWS_MIN: u8 = 1;
pub const PREVIEW_WINDOWS_MAX: u8 = 16;
pub const SEVENZ_MEM_MAX_MB: u32 = 1_048_576;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tune {
    /// 0 = 자동(이 PC 메모리에 맞춤)
    pub sevenz_mem_mb: u32,
    pub confirm_big_gb: u32,
    pub confirm_many: u32,
    pub notify_min_s: u16,
    pub preview_windows: u8,
    pub sched_ok_notify: bool,
    /// 영상 장면: 이 크기(MB)를 넘으면 묻는다
    pub video_thumb_mb: u32,
    /// 영상 장면: 기다릴 초
    pub video_thumb_s: u8,
    /// 문서 미리 보기 도우미 (기본 꺼짐)
    pub doc_preview: bool,
}

impl Default for Tune {
    fn default() -> Self {
        Tune {
            sevenz_mem_mb: 0,
            confirm_big_gb: CONFIRM_BIG_GB_DEFAULT,
            confirm_many: CONFIRM_MANY_DEFAULT,
            notify_min_s: NOTIFY_MIN_S_DEFAULT,
            preview_windows: PREVIEW_WINDOWS_DEFAULT,
            sched_ok_notify: false,
            video_thumb_mb: crate::videothumb::CONFIRM_MB_DEFAULT,
            video_thumb_s: crate::videothumb::TIMEOUT_S_DEFAULT,
            doc_preview: false,
        }
    }
}

impl Tune {
    pub fn clamp(self) -> Self {
        Tune {
            sevenz_mem_mb: if self.sevenz_mem_mb == 0 { 0 } else { self.sevenz_mem_mb.clamp(64, SEVENZ_MEM_MAX_MB) },
            confirm_big_gb: self.confirm_big_gb.clamp(CONFIRM_BIG_GB_MIN, CONFIRM_BIG_GB_MAX),
            confirm_many: self.confirm_many.clamp(CONFIRM_MANY_MIN, CONFIRM_MANY_MAX),
            notify_min_s: self.notify_min_s.min(NOTIFY_MIN_S_MAX),
            preview_windows: self.preview_windows.clamp(PREVIEW_WINDOWS_MIN, PREVIEW_WINDOWS_MAX),
            sched_ok_notify: self.sched_ok_notify,
            video_thumb_mb: self.video_thumb_mb.clamp(1, crate::videothumb::SIZE_MB_MAX),
            video_thumb_s: crate::videothumb::timeout_s(self.video_thumb_s),
            doc_preview: self.doc_preview,
        }
    }
    pub fn preview_is_high(self) -> bool {
        self.preview_windows > PREVIEW_WINDOWS_DEFAULT
    }
    pub fn video_thumb_raised(self) -> bool {
        self.video_thumb_mb > crate::videothumb::CONFIRM_MB_DEFAULT || self.video_thumb_s > crate::videothumb::TIMEOUT_S_DEFAULT
    }
}

/// 예약 성공 알림을 뺀, 기본값과 다른 추가 세부 조정 (일반·쉬운 모드에서는 기본값으로 동작하고 값은 그대로 둠)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parked {
    SevenzMemMb { now: u32, default: u32 },
    ConfirmBigGb { now: u32, default: u32 },
    ConfirmMany { now: u32, default: u32 },
    NotifyMinS { now: u16, default: u16 },
    PreviewWindows { now: u8, default: u8 },
    VideoThumbMb { now: u32, default: u32 },
    VideoThumbS { now: u8, default: u8 },
    DocPreview { now: bool, default: bool },
}

impl Tune {
    /// 예약 성공 알림은 모든 모드에 적용되므로 여기에 넣지 않음
    pub fn parked_items(self) -> Vec<Parked> {
        let t = self.clamp();
        let d = Self::default();
        let mut v = Vec::new();
        if t.sevenz_mem_mb != d.sevenz_mem_mb {
            v.push(Parked::SevenzMemMb { now: t.sevenz_mem_mb, default: d.sevenz_mem_mb });
        }
        if t.confirm_big_gb != d.confirm_big_gb {
            v.push(Parked::ConfirmBigGb { now: t.confirm_big_gb, default: d.confirm_big_gb });
        }
        if t.confirm_many != d.confirm_many {
            v.push(Parked::ConfirmMany { now: t.confirm_many, default: d.confirm_many });
        }
        if t.notify_min_s != d.notify_min_s {
            v.push(Parked::NotifyMinS { now: t.notify_min_s, default: d.notify_min_s });
        }
        if t.preview_windows != d.preview_windows {
            v.push(Parked::PreviewWindows { now: t.preview_windows, default: d.preview_windows });
        }
        if t.video_thumb_mb != d.video_thumb_mb {
            v.push(Parked::VideoThumbMb { now: t.video_thumb_mb, default: d.video_thumb_mb });
        }
        if t.video_thumb_s != d.video_thumb_s {
            v.push(Parked::VideoThumbS { now: t.video_thumb_s, default: d.video_thumb_s });
        }
        if t.doc_preview != d.doc_preview {
            v.push(Parked::DocPreview { now: t.doc_preview, default: d.doc_preview });
        }
        v
    }
    pub fn is_parked(self) -> bool {
        !self.parked_items().is_empty()
    }
}

/// 일반·쉬운 모드면 기본값.
pub fn active(mode: UiMode, t: Tune) -> Tune {
    if mode == UiMode::Expert {
        t.clamp()
    } else {
        Tune::default()
    }
}

/// 풀기 확인 한도와 7Z 메모리 한도를 이 설정에 맞춘다.
pub fn apply(mode: UiMode, t: Tune) {
    let t = active(mode, t);
    crate::limits::set_confirm_thresholds(u64::from(t.confirm_big_gb) * crate::limits::GIB, u64::from(t.confirm_many));
    let cap = if t.sevenz_mem_mb == 0 { 0 } else { u64::from(t.sevenz_mem_mb) << 20 };
    crate::workers::set_mem_cap_bytes(cap);
}

/// 이 PC 메모리 (기가바이트, 없으면 "?")
pub fn ram_gb_text() -> String {
    match crate::diag::sys::ram_now().0 {
        Some(b) if b > 0 => format!("{:.0}", b as f64 / (1024.0 * 1024.0 * 1024.0)),
        _ => "?".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::Limits;

    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            apply(UiMode::Normal, Tune::default());
        }
    }

    #[test]
    fn clamp_and_defaults() {
        let d = Tune::default();
        assert_eq!(d.clamp(), d);
        let t = Tune { sevenz_mem_mb: 10, confirm_big_gb: 0, confirm_many: 10, notify_min_s: 400, preview_windows: 99, sched_ok_notify: true, video_thumb_mb: 9_999, video_thumb_s: 99, doc_preview: true };
        let c = t.clamp();
        assert_eq!(c.sevenz_mem_mb, 64);
        assert_eq!(c.confirm_big_gb, 1);
        assert_eq!(c.confirm_many, 1_000);
        assert_eq!(c.notify_min_s, 300);
        assert_eq!(c.preview_windows, 16);
        assert_eq!(c.video_thumb_mb, crate::videothumb::SIZE_MB_MAX);
        assert_eq!(c.video_thumb_s, crate::videothumb::TIMEOUT_S_MAX);
        assert!(c.sched_ok_notify && c.preview_is_high() && c.video_thumb_raised() && c.doc_preview);
        assert_eq!(active(UiMode::Normal, c), Tune::default());
        assert_eq!(active(UiMode::Expert, c), c);
    }

    #[test]
    fn apply_changes_limits_default() {
        let _g = Restore;
        apply(UiMode::Expert, Tune { confirm_big_gb: 8, confirm_many: 10_000, ..Tune::default() });
        let l = Limits::default();
        assert_eq!(l.big_bytes, 8 * crate::limits::GIB);
        assert_eq!(l.many_entries, 10_000);
        apply(UiMode::Normal, Tune { confirm_big_gb: 8, confirm_many: 10_000, ..Tune::default() });
        let l = Limits::default();
        assert_eq!(l.big_bytes, 32 * crate::limits::GIB);
        assert_eq!(l.many_entries, 500_000);
    }

    #[test]
    fn parked_ignores_sched_ok_notify_and_lists_other_changes() {
        assert!(!Tune::default().is_parked());
        assert!(!Tune { sched_ok_notify: true, ..Tune::default() }.is_parked());
        let t = Tune { confirm_big_gb: 8, doc_preview: true, sched_ok_notify: true, ..Tune::default() };
        let items = t.parked_items();
        assert_eq!(items, vec![
            Parked::ConfirmBigGb { now: 8, default: CONFIRM_BIG_GB_DEFAULT },
            Parked::DocPreview { now: true, default: false },
        ]);
        assert!(t.is_parked());
    }
}
