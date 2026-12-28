//! TAR 쓰기: ASCII·짧은 이름은 기존 ustar/GNU 머리말 그대로.
//! 한글·이모지 등 비 ASCII 이거나 이름 칸(100바이트)을 넘으면 POSIX pax `path=` 를 붙인다.
//! (윈도우 tar.exe/libarchive 는 ustar 칸의 UTF-8 이름을 목록은 읽지만, 풀 때 경로를 못 만드는 경우가 있음.)

use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::path::Path;

/// ustar 이름 칸 길이. 이보다 긴 ASCII 도 pax 가 필요하다.
const USTAR_NAME: usize = 100;

pub fn needs_pax_path(name: &str) -> bool {
    !name.is_ascii() || name.len() > USTAR_NAME
}

/// POSIX pax 레코드: `"LEN key=value\n"` (LEN 은 이 레코드 전체 길이).
pub fn pax_record(key: &str, value: &str) -> Vec<u8> {
    let rest = format!(" {key}={value}\n");
    let mut len = rest.len() + 1;
    loop {
        let s = format!("{len}{rest}");
        if s.len() == len {
            return s.into_bytes();
        }
        len = s.len();
    }
}

fn path_hash(path: &str) -> String {
    let d = Sha256::digest(path.as_bytes());
    hex_16(&d)
}

fn hex_16(d: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(16);
    for &b in &d[..8] {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 0xf) as usize] as char);
    }
    s
}

fn with_slash(name: &str, is_dir: bool) -> String {
    if is_dir && !name.ends_with('/') {
        format!("{name}/")
    } else {
        name.to_string()
    }
}

/// `tb` 에 항목 하나를 넣는다. `name` 은 저장소 안 경로(폴더는 슬래시 없어도 됨).
pub fn append<W: Write>(
    tb: &mut tar::Builder<W>,
    name: &str,
    is_dir: bool,
    header: &mut tar::Header,
    data: impl Read,
) -> io::Result<()> {
    let path = with_slash(name, is_dir);
    if !needs_pax_path(&path) {
        return tb.append_data(header, Path::new(&path), data);
    }
    let rec = pax_record("path", &path);
    let hash = path_hash(&path);
    let mut px = tar::Header::new_ustar();
    px.set_size(rec.len() as u64);
    px.set_mode(0o644);
    px.set_uid(0);
    px.set_gid(0);
    px.set_mtime(0);
    px.set_entry_type(tar::EntryType::XHeader);
    px.set_cksum();
    let px_name = format!("PaxHeaders/{hash}");
    tb.append_data(&mut px, Path::new(&px_name), rec.as_slice())?;

    let fallback = if path.ends_with('/') {
        format!("p/{hash}/")
    } else {
        format!("p/{hash}")
    };
    tb.append_data(header, Path::new(&fallback), data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn pack(names: &[(&str, bool, &[u8])]) -> Vec<u8> {
        let mut tb = tar::Builder::new(Vec::new());
        tb.mode(tar::HeaderMode::Deterministic);
        for (name, is_dir, data) in names {
            let mut h = tar::Header::new_gnu();
            h.set_mtime(1_700_000_000);
            h.set_mode(if *is_dir { 0o755 } else { 0o644 });
            h.set_uid(0);
            h.set_gid(0);
            h.set_entry_type(if *is_dir { tar::EntryType::Directory } else { tar::EntryType::Regular });
            h.set_size(data.len() as u64);
            append(&mut tb, name, *is_dir, &mut h, Cursor::new(*data)).unwrap();
        }
        tb.into_inner().unwrap()
    }

    fn list_paths(raw: &[u8]) -> Vec<(String, bool, u64, Option<String>)> {
        let mut ar = tar::Archive::new(Cursor::new(raw));
        let mut out = Vec::new();
        for e in ar.entries().unwrap() {
            let mut e = e.unwrap();
            let t = e.header().entry_type();
            let name = String::from_utf8_lossy(&e.path_bytes()).into_owned();
            let pax_path = e.pax_extensions().ok().flatten().and_then(|px| {
                px.flatten().find(|x| x.key() == Ok("path")).and_then(|x| x.value().ok().map(|s| s.to_string()))
            });
            out.push((name, t.is_pax_local_extensions(), e.size(), pax_path));
        }
        out
    }

    #[test]
    fn ascii_short_stays_ustar_without_pax() {
        let raw = pack(&[("src/readme.txt", false, b"hi"), ("src/dir", true, b"")]);
        let ents = list_paths(&raw);
        assert!(ents.iter().all(|e| !e.1), "pax header appeared for ascii: {ents:?}");
        let names: Vec<_> = ents.iter().map(|e| e.0.trim_end_matches('/').to_string()).collect();
        assert!(names.iter().any(|n| n == "src/readme.txt"));
        assert!(names.iter().any(|n| n == "src/dir"));
        assert!(!needs_pax_path("src/readme.txt"));
        assert!(needs_pax_path("src/한글.txt"));
        assert!(needs_pax_path(&("a".repeat(101))));
        assert!(!needs_pax_path(&("a".repeat(100))));
    }

    #[test]
    fn unicode_gets_pax_path_and_crate_reads_real_name() {
        let raw = pack(&[
            ("src", true, b""),
            ("src/한글 파일 😀.txt", false, b"hello-kr"),
            ("src/notes.txt", false, b"ascii"),
        ]);
        let ents = list_paths(&raw);
        // rust tar entries() hides type x and attaches pax to the following entry
        let notes = ents.iter().find(|e| e.0.ends_with("notes.txt")).unwrap();
        assert!(notes.3.is_none(), "ascii unexpectedly has pax: {notes:?}");
        let kr = ents.iter().find(|e| e.3.is_some()).expect("entry with pax path");
        let pax = kr.3.as_deref().unwrap();
        assert!(pax.contains("\u{d55c}\u{ae00}"), "pax path missing hangul: {kr:?}");
        assert!(kr.0.contains("\u{d55c}\u{ae00}"), "path_bytes missing hangul: {ents:?}");
        assert!(raw.windows(5).any(|w| w == b"path="), "raw stream has no path= pax record");
    }

    #[test]
    fn pax_record_length_is_self_consistent() {
        let r = pax_record("path", "src/자료 폴더/한글 파일 😀.txt");
        let s = String::from_utf8(r.clone()).unwrap();
        let n: usize = s.split(' ').next().unwrap().parse().unwrap();
        assert_eq!(n, r.len());
        assert!(s.ends_with('\n'));
    }
}
