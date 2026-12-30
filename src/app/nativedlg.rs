//! 마우스·화면 자동 검사 중에는 윈도우 파일·폴더 고르기 창을 열지 않는다.
use std::path::{Path, PathBuf};

pub fn should_suppress(mouse: Option<&std::ffi::OsStr>, audit: Option<&std::ffi::OsStr>) -> bool {
    mouse.is_some() || audit.is_some()
}

fn suppressed() -> bool {
    should_suppress(std::env::var_os("HZ_UI_MOUSE").as_deref(), std::env::var_os("HZ_UI_AUDIT").as_deref())
}

pub struct FileDialog {
    inner: Option<rfd::FileDialog>,
}

impl FileDialog {
    pub fn new() -> Self {
        Self { inner: if suppressed() { None } else { Some(rfd::FileDialog::new()) } }
    }
    pub fn set_title(self, title: impl Into<String>) -> Self {
        Self { inner: self.inner.map(|d| d.set_title(title)) }
    }
    pub fn add_filter(self, name: impl Into<String>, exts: &[impl ToString]) -> Self {
        Self { inner: self.inner.map(|d| d.add_filter(name, exts)) }
    }
    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        Self { inner: self.inner.map(|d| d.set_file_name(name)) }
    }
    pub fn set_directory<P: AsRef<Path>>(self, dir: P) -> Self {
        let real = hamsooni_zip::platform::external_path(dir.as_ref());
        Self { inner: self.inner.map(|d| d.set_directory(real)) }
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        self.inner.and_then(|d| d.pick_folder())
    }
    pub fn pick_file(self) -> Option<PathBuf> {
        self.inner.and_then(|d| d.pick_file())
    }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        self.inner.and_then(|d| d.pick_files())
    }
    pub fn save_file(self) -> Option<PathBuf> {
        self.inner.and_then(|d| d.save_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_or_audit_env_is_treated_as_cancel() {
        assert!(should_suppress(Some(std::ffi::OsStr::new("report.txt")), None));
        assert!(should_suppress(None, Some(std::ffi::OsStr::new("1"))));
        assert!(!should_suppress(None, None));
    }

    /// 창을 만들지 않은 고르기는 바로 취소(None) — 실제 OS 창을 열지 않음
    #[test]
    fn empty_dialog_returns_none_without_opening() {
        let d = FileDialog { inner: None };
        assert!(d.pick_folder().is_none());
        let d = FileDialog { inner: None };
        assert!(d.pick_file().is_none());
        let d = FileDialog { inner: None };
        assert!(d.pick_files().is_none());
        let d = FileDialog { inner: None };
        assert!(d.save_file().is_none());
    }
}
