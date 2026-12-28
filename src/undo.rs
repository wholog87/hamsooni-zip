//! 압축 파일을 고치면 원래 파일은 곧바로 사라지지 않는다: 같은 드라이브에 하드 링크로 잡아 두었다가
//! 10초 안에 되돌리면 그대로 복원하고, 그 뒤에는 휴지통으로 보낸다. 복사하지 않으므로 큰 파일도 바로 끝난다.
//! 하드 링크를 못 만드는 곳(FAT·네트워크 등)은 잡아 두지 않고, 예전처럼 새 파일로 바꾼다.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// 되돌릴 수 있는 시간
pub const WINDOW_SECS: u64 = 10;

static SEQ: AtomicU64 = AtomicU64::new(0);

/// 잡아 둔 원래 파일. 그냥 버리면 잡아 둔 것만 지운다 (원래 이름의 파일은 건드리지 않음).
#[derive(Debug)]
pub struct Hold {
    dir: PathBuf,
    backup: PathBuf,
    archive: PathBuf,
    journal: Option<PathBuf>,
    /// 고치면서 옆 영수증을 다시 적었으면 원래 영수증 (경로, 내용). 되돌릴 때 같이 되돌린다
    receipt: Option<(PathBuf, Vec<u8>)>,
}

impl Hold {
    /// 고치기 전에 부른다. 못 잡으면 None
    pub fn make(archive: &Path) -> Option<Hold> {
        let name = archive.file_name()?;
        let parent = archive.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let dir = parent.join(format!(".hamsooni-undo-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&dir).ok()?;
        let backup = dir.join(name);
        if fs::hard_link(archive, &backup).is_err() {
            let _ = fs::remove_dir(&dir);
            return None;
        }
        Some(Hold { dir, backup, archive: archive.to_path_buf(), journal: None, receipt: None })
    }

    pub fn archive(&self) -> &Path {
        &self.archive
    }

    /// ZIP 끝부분 저널로 되돌릴 수 있게 잡는다
    pub fn from_journal(archive: &Path, journal: PathBuf) -> Hold {
        let parent = archive.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let dir = parent.join(format!(".hamsooni-undo-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        if fs::create_dir(&dir).is_ok() {
            let dest = dir.join("hz-zip-jnl");
            let moved = fs::rename(&journal, &dest).is_ok() || (fs::copy(&journal, &dest).is_ok() && fs::remove_file(&journal).is_ok());
            if moved {
                return Hold { dir, backup: PathBuf::new(), archive: archive.to_path_buf(), journal: Some(dest), receipt: None };
            }
            let _ = fs::remove_dir(&dir);
        }
        Hold { dir: PathBuf::new(), backup: PathBuf::new(), archive: archive.to_path_buf(), journal: Some(journal), receipt: None }
    }

    /// 끝부분 기록(빠른 고치기)으로 잡았는가
    pub fn is_journal(&self) -> bool {
        self.journal.is_some()
    }

    /// 목차 ZIP처럼 빠른 고치기 뒤 파일 전체를 새로 바꿔 끼운 경우: 끝부분 기록을 `before` 가 잡아 둔
    /// (제자리에서 고쳐진) 원래 파일에 되돌려 적는다. 그 뒤로는 `before` 로 되돌리면 된다.
    pub fn rewind_into(self, before: &Hold) -> std::io::Result<()> {
        match &self.journal {
            Some(j) if !before.backup.as_os_str().is_empty() => crate::zipfast::recover_journal(&before.backup, j).map_err(|e| std::io::Error::other(e.to_string())),
            _ => Err(std::io::Error::other("no journal")),
        }
    }

    /// 고치면서 다시 적은 영수증의 원래 내용을 같이 잡아 둔다 (되돌리면 영수증도 원래대로)
    pub fn keep_receipt(&mut self, path: PathBuf, old: Vec<u8>) {
        self.receipt = Some((path, old));
    }

    /// 고치기 전 모습으로 되돌린다 (다시 적은 영수증도 원래 내용으로)
    pub fn restore(mut self) -> std::io::Result<()> {
        let receipt = self.receipt.take();
        if let Some(j) = &self.journal {
            crate::zipfast::recover_journal(&self.archive, j).map_err(|e| std::io::Error::other(e.to_string()))?;
        } else {
            crate::safemove::move_replace(&self.backup, &self.archive, None)?;
        }
        if let Some((p, old)) = receipt {
            crate::receipt::put_back(&p, &old)?;
        }
        Ok(())
    }

    /// 시간이 지났다: 원래 파일을 휴지통으로 보낸다. 휴지통에 못 넣는 곳이면 잡아 둔 것만 지운다 (예전과 같음).
    /// 돌려줌: 휴지통으로 보냈는가
    pub fn release(self) -> bool {
        if let Some(j) = &self.journal {
            let _ = fs::remove_file(j);
            return false;
        }
        crate::platform::recycle(&self.backup).is_ok()
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(j) = &self.journal {
            let _ = fs::remove_file(j);
        }
        if !self.backup.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.backup);
        }
        if !self.dir.as_os_str().is_empty() {
            let _ = fs::remove_dir(&self.dir);
        }
    }
}

/// `.hamsooni-undo-<pid>-<번호>` 에서 pid (이 모양이 아니면 None)
fn hold_pid(name: &str) -> Option<u32> {
    let (pid, seq) = name.strip_prefix(".hamsooni-undo-")?.split_once('-')?;
    if seq.is_empty() || !seq.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    pid.parse().ok()
}

/// 강제 종료·전원 꺼짐으로 남은 다른 실행의 잡아 둔 폴더를 정리한다 (`min_age` 보다 오래되고 그 실행이 끝난 것만).
/// - 고치기 기록(`hz-zip-jnl`, 이미 끝난 고치기)은 지운다.
/// - 잡아 둔 파일이 옆의 압축 파일과 같은 파일(하드 링크: 크기·수정 시각이 같음)이면 이름 하나만 지우는 것이라 지운다.
/// - 다르면(고친 뒤의 옛 모습) 평소처럼 휴지통으로 보낸다. 휴지통에 못 넣으면 **그대로 둔다** (절대 영구히 지우지 않음).
///
/// 돌려줌: 폴더를 치웠는가
pub fn clear_stale_hold(p: &Path, min_age: std::time::Duration) -> bool {
    let Some(name) = p.file_name().and_then(|n| n.to_str()) else { return false };
    let Some(pid) = hold_pid(name) else { return false };
    if pid == std::process::id() || crate::platform::process_alive(pid) {
        return false;
    }
    let Ok(md) = fs::symlink_metadata(p) else { return false };
    if !md.is_dir() || !md.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a >= min_age) {
        return false;
    }
    let Some(parent) = p.parent() else { return false };
    let Ok(rd) = fs::read_dir(p) else { return false };
    for ent in rd.flatten() {
        let f = ent.path();
        let Ok(fm) = fs::symlink_metadata(&f) else { continue };
        if !fm.is_file() {
            continue;
        }
        if ent.file_name() == "hz-zip-jnl" {
            let _ = fs::remove_file(&f);
            continue;
        }
        let same = fs::metadata(parent.join(ent.file_name())).is_ok_and(|am| am.len() == fm.len() && am.modified().ok().is_some() && am.modified().ok() == fm.modified().ok());
        if same {
            let _ = fs::remove_file(&f);
        } else {
            let _ = crate::platform::recycle(&f);
        }
    }
    fs::remove_dir(p).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hz-undo-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn restore_brings_back_the_old_content() {
        let d = tmp("restore");
        let a = d.join("a.zip");
        fs::write(&a, b"old").unwrap();
        let h = Hold::make(&a).expect("hard link");
        let new = d.join("new.part");
        fs::write(&new, b"new").unwrap();
        crate::safemove::move_replace(&new, &a, None).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"new");
        h.restore().unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"old");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "잡아 둔 폴더가 남지 않아야 해요");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn dropping_or_releasing_leaves_no_trace_and_keeps_the_new_file() {
        let d = tmp("release");
        let a = d.join("a.zip");
        fs::write(&a, b"old").unwrap();
        drop(Hold::make(&a).unwrap());
        assert_eq!(fs::read(&a).unwrap(), b"old");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        let h = Hold::make(&a).unwrap();
        let new = d.join("n");
        fs::write(&new, b"new").unwrap();
        crate::safemove::move_replace(&new, &a, None).unwrap();
        let _ = h.release();
        assert_eq!(fs::read(&a).unwrap(), b"new");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&d);
    }
}
