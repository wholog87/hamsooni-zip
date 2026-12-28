//! 열어 둔 압축 파일의 개수·크기·주석 요약. 목록에 이미 읽은 값만 모으고, ZIP 주석만 파일 끝에서 한 번 더 읽는다.
use crate::model::{ArchiveKind, EntryKind, SIZE_UNKNOWN};
use crate::open::ArchiveListing;

const COMMENT_MAX_CHARS: usize = 2000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Props {
    pub files: usize,
    pub folders: usize,
    /// 풀면 차지하는 크기 (크기를 모르는 항목은 빼고 더함)
    pub unpacked: u64,
    pub unknown_size: usize,
    pub packed: u64,
    pub encrypted: usize,
    pub comment: Option<String>,
}

pub fn collect(l: &ArchiveListing) -> Props {
    let mut p = Props { packed: l.file_len, ..Props::default() };
    for e in &l.entries {
        if e.kind == EntryKind::Dir {
            p.folders += 1;
            continue;
        }
        p.files += 1;
        if e.size == SIZE_UNKNOWN {
            p.unknown_size += 1;
        } else {
            p.unpacked = p.unpacked.saturating_add(e.size);
        }
        if e.encrypted {
            p.encrypted += 1;
        }
    }
    if l.kind == ArchiveKind::Zip && l.parts.paths.len() == 1 {
        p.comment = zip_comment(&l.path);
    }
    p
}

fn zip_comment(path: &std::path::Path) -> Option<String> {
    let f = std::fs::File::open(path).ok()?;
    let z = zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?;
    clean_comment(z.comment())
}

/// 글자로 읽고 제어 문자는 공백으로, 너무 길면 자른다. 비었으면 None
pub fn clean_comment(raw: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(raw);
    let s: String = s.chars().map(|c| if c.is_control() && c != '\n' { ' ' } else { c }).take(COMMENT_MAX_CHARS).collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// 이름 목록 글: 폴더는 끝에 '/', 한 줄에 하나
pub fn list_text(entries: &[crate::model::EntryInfo], only: Option<&std::collections::BTreeSet<String>>) -> String {
    let mut out = String::new();
    for e in entries {
        if only.is_some_and(|s| !s.contains(&e.path)) {
            continue;
        }
        out.push_str(&e.path);
        if e.kind == EntryKind::Dir {
            out.push('/');
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EntryInfo, SalvageHealth};

    fn ent(p: &str, k: EntryKind, size: u64, enc: bool) -> EntryInfo {
        EntryInfo { path: p.into(), kind: k, size, compressed: 0, modified: None, encrypted: enc, weak_crypto: false, attrs: 0, crc32: None, salvage: SalvageHealth::Unchecked }
    }

    #[test]
    fn comment_cleaning() {
        assert_eq!(clean_comment(b""), None);
        assert_eq!(clean_comment(b"  \r\n "), None);
        assert_eq!(clean_comment("가나\x01다".as_bytes()).as_deref(), Some("가나 다"));
        assert_eq!(clean_comment(&vec![b'a'; 5000]).unwrap().chars().count(), COMMENT_MAX_CHARS);
    }

    #[test]
    fn list_text_all_and_selected() {
        let v = vec![ent("a", EntryKind::Dir, 0, false), ent("a/b.txt", EntryKind::File, 3, false), ent("c.txt", EntryKind::File, 1, false)];
        assert_eq!(list_text(&v, None), "a/\na/b.txt\nc.txt\n");
        let sel: std::collections::BTreeSet<String> = ["c.txt".to_string()].into();
        assert_eq!(list_text(&v, Some(&sel)), "c.txt\n");
    }
}
