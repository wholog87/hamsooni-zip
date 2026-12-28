//! 같은 압축 파일을 두 작업이 한꺼번에 고치지 못하게 막는다.
//! 잠금은 운영체제가 잡아 주므로, 프로그램이 갑자기 끝나도 파일이 남아도
//! 다음 열기가 그 파일을 다시 쓸 수 있다.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::t;
use crate::{Error, Result};

/// 이 파일이 잡혀 있는 동안 다른 작업은 같은 압축 파일을 고치지 못한다.
pub struct EditLock {
    file: File,
    path: PathBuf,
}

impl EditLock {
    /// 대상 압축 파일 옆에 잠금 파일을 만들고 잡는다.
    /// 이미 다른 작업이 잡고 있으면 바로 오류를 돌려준다.
    pub fn acquire(archive: &Path) -> Result<Self> {
        let path = lock_path(archive);
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(dir);
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(Error::Io)?;
        if file.try_lock().is_err() {
            return Err(Error::Unsupported(t!(
                "이 압축 파일을 다른 작업이 쓰고 있어요. 끝날 때까지 기다려 주세요"
            ).into()));
        }
        let _ = file.set_len(0);
        let _ = Write::write_all(&mut &file, format!("{}\n", std::process::id()).as_bytes());
        Ok(Self { file, path })
    }
}

impl Drop for EditLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn lock_path(archive: &Path) -> PathBuf {
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let dir = archive.parent().filter(|p| !p.as_os_str().is_empty());
    let file = format!(".{name}.hz-edit.lock");
    match dir {
        Some(d) => d.join(file),
        None => PathBuf::from(file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DirGuard(std::path::PathBuf);
    impl Drop for DirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn second_lock_is_rejected_and_stale_file_is_reused() {
        let _lang = crate::i18n::lang_lock(); // 언어를 바꾸는 시험과 겹치지 않게 (오류 글이 한국어인지 봄)
        crate::i18n::set_lang("ko");
        let dir = std::env::temp_dir().join(format!(
            "hz-editlock-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let arc = dir.join("a.zip");
        std::fs::write(&arc, b"pk").unwrap();
        let _guard = DirGuard(dir);
        let first = EditLock::acquire(&arc).expect("첫 잠금");
        let err = match EditLock::acquire(&arc) {
            Err(e) => e,
            Ok(_) => panic!("두 번째는 막혀야 해요"),
        };
        assert!(
            err.to_string().contains("다른 작업이 쓰고 있어요"),
            "{err}"
        );
        drop(first);
        assert!(!lock_path(&arc).exists());

        let stale = lock_path(&arc);
        std::fs::write(&stale, b"99999\n").unwrap();
        let again = EditLock::acquire(&arc).expect("남은 잠금 파일은 다시 쓸 수 있어야 해요");
        drop(again);
        assert!(!stale.exists(), "성공한 뒤 잠금 파일은 지워져야 해요");
    }
}
