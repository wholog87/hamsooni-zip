//! 찾기용: ZIP 맨 앞 목차만 읽는다(끝 목록·중앙 디렉터리는 보지 않음). 임시 파일 없음.
use super::{FULL_NAME, INDEX_NAME};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// 맨 앞 목차를 읽은 결과
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrontIndex {
    /// 목차가 없거나 읽을 수 없음 → 목록으로 찾으면 됨
    None,
    /// 목차 비공개(잠김). 암호 없이는 안쪽 이름을 보지 않음
    Locked,
    /// 목차에서 꺼낸 파일 경로
    Names(Vec<String>),
}

const HEAD_MAX: u64 = 256 * 1024;
const FULL_MAX: u64 = 32 * 1024 * 1024;

/// 파일 앞부분만 보고 목차 이름을 읽는다. 없거나 깨지면 `None`.
pub fn read_front_index(path: &Path) -> FrontIndex {
    read_front_index_inner(path).unwrap_or(FrontIndex::None)
}

/// 바깥 목차에서 메모·공개/비공개만 읽는다 (암호 없이). 잠긴 비공개 바깥 목차는 메모를 숨긴다.
pub(crate) fn peek_index_extra(path: &Path) -> (String, crate::compress::AiIndexAccess) {
    use crate::compress::AiIndexAccess;
    let fallback = (String::new(), AiIndexAccess::Open);
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return fallback,
    };
    let Some((name, body, _)) = read_local(&mut f, 0, HEAD_MAX) else { return fallback };
    if name != INDEX_NAME {
        return fallback;
    }
    let Ok(head) = std::str::from_utf8(&body) else { return fallback };
    if top_bool(head, "locked") == Some(true) {
        return (String::new(), AiIndexAccess::Hidden);
    }
    let memo = top_str(head, "memo").unwrap_or_default();
    let access = match top_str(head, "visibility").as_deref() {
        Some("public") => AiIndexAccess::Public,
        Some("hidden") => AiIndexAccess::Hidden,
        _ => AiIndexAccess::Open,
    };
    (memo, access)
}

fn read_front_index_inner(path: &Path) -> Option<FrontIndex> {
    let mut f = File::open(path).ok()?;
    match read_front_names(&mut f)? {
        // 다른 프로그램이 항목을 넣거나 빼도 맨 앞 목차는 그대로 남는다: 끝 목록과 다르면 목차를 믿지 않음
        FrontIndex::Names(n) if !matches_central(&mut f, &n) => Some(FrontIndex::None),
        r => Some(r),
    }
}

fn read_front_names(f: &mut File) -> Option<FrontIndex> {
    let (name, body, next) = read_local(f, 0, HEAD_MAX)?;
    if name != INDEX_NAME {
        return Some(FrontIndex::None);
    }
    let head = std::str::from_utf8(&body).ok()?;
    if top_bool(head, "locked") == Some(true) {
        return Some(FrontIndex::Locked);
    }
    if top_str(head, "format").as_deref() != Some("ai-zip-index") {
        return Some(FrontIndex::None);
    }
    let complete = top_bool(head, "complete") == Some(true);
    let step = top_u64(head, "rows_step").unwrap_or(1);
    if complete && step == 1 {
        return Some(FrontIndex::Names(paths_from_head(head)?));
    }
    // 요약이 일부만이면 두 번째 전체 목차에서 경로를 읽음
    let (fname, fbody, _) = read_local(f, next, FULL_MAX)?;
    if fname != FULL_NAME {
        // 전체 목차가 없으면 요약만이라도
        return Some(FrontIndex::Names(paths_from_head(head).unwrap_or_default()));
    }
    let full = std::str::from_utf8(&fbody).ok()?;
    if let Some(names) = paths_from_full(full) {
        return Some(FrontIndex::Names(names));
    }
    Some(FrontIndex::Names(paths_from_head(head).unwrap_or_default()))
}

/// 끝 목록에서 파일 이름만 읽는다 (폴더·목차 파일 제외). 끝 목록이 너무 크거나 못 읽으면 `None` (검사 생략)
fn central_file_names(f: &mut File) -> Option<Vec<String>> {
    const CD_MAX: u64 = 64 * 1024 * 1024;
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let back = len.min(65_557);
    f.seek(SeekFrom::Start(len - back)).ok()?;
    let mut tail = vec![0u8; back as usize];
    f.read_exact(&mut tail).ok()?;
    let at = (0..tail.len().saturating_sub(21)).rev().find(|&i| tail[i..i + 4] == *b"PK\x05\x06")?;
    let le32 = |b: &[u8], o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as u64;
    let le64 = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap_or([0; 8]));
    let (mut size, mut start) = (le32(&tail, at + 12), le32(&tail, at + 16));
    if size == 0xFFFF_FFFF || start == 0xFFFF_FFFF {
        // ZIP64: 바로 앞 위치표 → ZIP64 끝 목록 머리
        if at < 20 || tail[at - 20..at - 16] != *b"PK\x06\x07" {
            return None;
        }
        f.seek(SeekFrom::Start(le64(&tail, at - 12))).ok()?;
        let mut h = [0u8; 56];
        f.read_exact(&mut h).ok()?;
        if h[..4] != *b"PK\x06\x06" {
            return None;
        }
        size = le64(&h, 40);
        start = le64(&h, 48);
    }
    if size > CD_MAX || start.checked_add(size)? > len {
        return None;
    }
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut cd = vec![0u8; size as usize];
    f.read_exact(&mut cd).ok()?;
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 46 <= cd.len() && cd[i..i + 4] == *b"PK\x01\x02" {
        let n = u16::from_le_bytes([cd[i + 28], cd[i + 29]]) as usize;
        let x = u16::from_le_bytes([cd[i + 30], cd[i + 31]]) as usize;
        let c = u16::from_le_bytes([cd[i + 32], cd[i + 33]]) as usize;
        let name = cd.get(i + 46..i + 46 + n)?;
        let name = String::from_utf8_lossy(name).into_owned();
        if !name.ends_with('/') && !super::is_ai_index_name(&name) {
            out.push(name);
        }
        i += 46 + n + x + c;
    }
    Some(out)
}

/// 맨 앞 목차의 이름이 끝 목록의 파일 이름과 같은지 (다른 프로그램이 넣거나 빼면 다름). 못 읽으면 같다고 봄
fn matches_central(f: &mut File, names: &[String]) -> bool {
    let Some(mut cd) = central_file_names(f) else { return true };
    if cd.len() != names.len() {
        return false;
    }
    let mut ix: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    ix.sort_unstable();
    cd.sort_unstable();
    ix.iter().zip(&cd).all(|(a, b)| *a == b.as_str())
}

fn read_local(f: &mut File, at: u64, max_uncomp: u64) -> Option<(String, Vec<u8>, u64)> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut h = [0u8; 30];
    f.read_exact(&mut h).ok()?;
    if h[0..4] != *b"PK\x03\x04" {
        return None;
    }
    let flags = u16::from_le_bytes([h[6], h[7]]);
    let method = u16::from_le_bytes([h[8], h[9]]);
    let comp = u32::from_le_bytes([h[18], h[19], h[20], h[21]]) as u64;
    let uncomp = u32::from_le_bytes([h[22], h[23], h[24], h[25]]) as u64;
    let nlen = u16::from_le_bytes([h[26], h[27]]) as u64;
    let elen = u16::from_le_bytes([h[28], h[29]]) as u64;
    if flags & 1 != 0 || flags & 8 != 0 {
        return None;
    }
    if comp == 0xffff_ffff || uncomp == 0xffff_ffff {
        return None;
    }
    if uncomp > max_uncomp || comp > max_uncomp {
        return None;
    }
    if nlen > 4096 {
        return None;
    }
    let mut name = vec![0u8; nlen as usize];
    f.read_exact(&mut name).ok()?;
    if elen > 0 {
        f.seek(SeekFrom::Current(elen as i64)).ok()?;
    }
    let name = String::from_utf8(name).ok()?;
    let mut raw = vec![0u8; comp as usize];
    f.read_exact(&mut raw).ok()?;
    let next = at + 30 + nlen + elen + comp;
    let body = match method {
        0 => {
            if raw.len() as u64 != uncomp {
                return None;
            }
            raw
        }
        8 => {
            let mut out = Vec::new();
            let mut d = flate2::read::DeflateDecoder::new(&raw[..]).take(uncomp.saturating_add(1));
            if d.read_to_end(&mut out).is_err() || out.len() as u64 != uncomp {
                return None;
            }
            out
        }
        _ => return None,
    };
    Some((name, body, next))
}

fn paths_from_head(head: &str) -> Option<Vec<String>> {
    let dirs = top_array(head, "dirs")?;
    let rows = top_array(head, "rows")?;
    let dir_paths = parse_first_strings(dirs)?;
    let mut out = Vec::new();
    let mut i = skip_ws(rows, 0);
    if i >= rows.len() {
        return Some(out);
    }
    while i < rows.len() {
        i = skip_ws(rows, i);
        if i < rows.len() && rows.as_bytes()[i] == b',' {
            i += 1;
            i = skip_ws(rows, i);
        }
        if i >= rows.len() {
            break;
        }
        if rows.as_bytes()[i] != b'[' {
            return None;
        }
        i += 1;
        let (dir_i, n) = parse_u64(rows, i)?;
        i = skip_ws(rows, n);
        if i >= rows.len() || rows.as_bytes()[i] != b',' {
            return None;
        }
        i = skip_ws(rows, i + 1);
        let (name, n) = parse_string(rows, i)?;
        i = n;
        // 나머지 칸 건너뛰기
        let Some(end) = skip_to_matching_bracket(rows, i, 1) else { return None };
        i = end;
        let Some(dir) = dir_paths.get(dir_i as usize) else { return None };
        out.push(format!("{dir}{name}"));
    }
    Some(out)
}

fn paths_from_full(full: &str) -> Option<Vec<String>> {
    if top_str(full, "format").as_deref() != Some("ai-zip-index-full") {
        return None;
    }
    let cols = parse_string_array(top_array(full, "columns")?)?;
    let Some(p) = cols.iter().position(|c| c == "path") else { return None };
    let rows = top_array(full, "rows")?;
    let mut out = Vec::new();
    let mut i = skip_ws(rows, 0);
    while i < rows.len() {
        i = skip_ws(rows, i);
        if i < rows.len() && rows.as_bytes()[i] == b',' {
            i += 1;
            i = skip_ws(rows, i);
        }
        if i >= rows.len() {
            break;
        }
        if rows.as_bytes().get(i) != Some(&b'[') {
            return None;
        }
        i += 1;
        let mut col = 0usize;
        loop {
            i = skip_ws(rows, i);
            if i >= rows.len() {
                return None;
            }
            if rows.as_bytes()[i] == b']' {
                i += 1;
                break;
            }
            if col == p {
                let (s, n) = parse_string(rows, i)?;
                out.push(s);
                i = n;
            } else {
                i = skip_value(rows, i)?;
            }
            i = skip_ws(rows, i);
            if i < rows.len() && rows.as_bytes()[i] == b',' {
                i += 1;
            }
            col += 1;
        }
    }
    Some(out)
}

fn parse_first_strings(arr: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut i = skip_ws(arr, 0);
    while i < arr.len() {
        i = skip_ws(arr, i);
        if i < arr.len() && arr.as_bytes()[i] == b',' {
            i += 1;
            i = skip_ws(arr, i);
        }
        if i >= arr.len() {
            break;
        }
        if arr.as_bytes()[i] != b'[' {
            return None;
        }
        i += 1;
        let (s, n) = parse_string(arr, i)?;
        out.push(s);
        let Some(end) = skip_to_matching_bracket(arr, n, 1) else { return None };
        i = end;
    }
    Some(out)
}

fn parse_string_array(arr: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut i = skip_ws(arr, 0);
    while i < arr.len() {
        i = skip_ws(arr, i);
        if i < arr.len() && arr.as_bytes()[i] == b',' {
            i += 1;
            i = skip_ws(arr, i);
        }
        if i >= arr.len() {
            break;
        }
        let (s, n) = parse_string(arr, i)?;
        out.push(s);
        i = n;
    }
    Some(out)
}

fn skip_ws(s: &str, mut i: usize) -> usize {
    let b = s.as_bytes();
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn parse_u64(s: &str, i: usize) -> Option<(u64, usize)> {
    let i = skip_ws(s, i);
    let b = s.as_bytes();
    let mut n = 0u64;
    let mut j = i;
    if j >= b.len() || !b[j].is_ascii_digit() {
        return None;
    }
    while j < b.len() && b[j].is_ascii_digit() {
        n = n.saturating_mul(10).saturating_add((b[j] - b'0') as u64);
        j += 1;
    }
    Some((n, j))
}

fn parse_string(s: &str, i: usize) -> Option<(String, usize)> {
    let i = skip_ws(s, i);
    let b = s.as_bytes();
    if i >= b.len() || b[i] != b'"' {
        return None;
    }
    let mut out = String::new();
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'"' => return Some((out, j + 1)),
            b'\\' => {
                j += 1;
                if j >= b.len() {
                    return None;
                }
                match b[j] {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if j + 4 >= b.len() {
                            return None;
                        }
                        let hex = s.get(j + 1..j + 5)?;
                        let cp = u32::from_str_radix(hex, 16).ok()?;
                        out.push(char::from_u32(cp)?);
                        j += 4;
                    }
                    _ => return None,
                }
                j += 1;
            }
            c if c < 0x20 => return None,
            _ => {
                let ch = s[j..].chars().next()?;
                out.push(ch);
                j += ch.len_utf8();
            }
        }
    }
    None
}

fn skip_value(s: &str, i: usize) -> Option<usize> {
    let i = skip_ws(s, i);
    let b = s.as_bytes();
    if i >= b.len() {
        return None;
    }
    match b[i] {
        b'"' => parse_string(s, i).map(|(_, n)| n),
        b'{' => skip_to_matching(s, i + 1, b'{', b'}'),
        b'[' => skip_to_matching(s, i + 1, b'[', b']'),
        b't' if s[i..].starts_with("true") => Some(i + 4),
        b'f' if s[i..].starts_with("false") => Some(i + 5),
        b'n' if s[i..].starts_with("null") => Some(i + 4),
        b'-' | b'0'..=b'9' => {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_digit() || matches!(b[j], b'.' | b'e' | b'E' | b'+' | b'-')) {
                j += 1;
            }
            Some(j)
        }
        _ => None,
    }
}

fn skip_to_matching_bracket(s: &str, i: usize, open_already: usize) -> Option<usize> {
    // i is after some content inside an array that started earlier; close `open_already` brackets
    let b = s.as_bytes();
    let mut depth = open_already;
    let mut j = i;
    while j < b.len() && depth > 0 {
        match b[j] {
            b'"' => {
                j = parse_string(s, j)?.1;
                continue;
            }
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            _ => {}
        }
        j += 1;
    }
    (depth == 0).then_some(j)
}

fn skip_to_matching(s: &str, i: usize, open: u8, close: u8) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 1u32;
    let mut j = i;
    while j < b.len() && depth > 0 {
        match b[j] {
            b'"' => {
                j = parse_string(s, j)?.1;
                continue;
            }
            c if c == open => depth += 1,
            c if c == close => depth -= 1,
            _ => {}
        }
        j += 1;
    }
    (depth == 0).then_some(j)
}

fn top_key_pos(s: &str, key: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = skip_ws(s, 0);
    if i >= b.len() || b[i] != b'{' {
        return None;
    }
    i += 1;
    while i < b.len() {
        i = skip_ws(s, i);
        if i >= b.len() {
            return None;
        }
        if b[i] == b'}' {
            return None;
        }
        let (k, n) = parse_string(s, i)?;
        i = skip_ws(s, n);
        if i >= b.len() || b[i] != b':' {
            return None;
        }
        i += 1;
        if k == key {
            return Some(i);
        }
        i = skip_value(s, i)?;
        i = skip_ws(s, i);
        if i < b.len() && b[i] == b',' {
            i += 1;
        }
    }
    None
}

fn top_bool(s: &str, key: &str) -> Option<bool> {
    let i = skip_ws(s, top_key_pos(s, key)?);
    if s[i..].starts_with("true") {
        Some(true)
    } else if s[i..].starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn top_u64(s: &str, key: &str) -> Option<u64> {
    parse_u64(s, top_key_pos(s, key)?).map(|(n, _)| n)
}

fn top_str(s: &str, key: &str) -> Option<String> {
    parse_string(s, top_key_pos(s, key)?).map(|(v, _)| v)
}

fn top_array<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let i = skip_ws(s, top_key_pos(s, key)?);
    let b = s.as_bytes();
    if i >= b.len() || b[i] != b'[' {
        return None;
    }
    let end = skip_to_matching(s, i + 1, b'[', b']')?;
    Some(&s[i + 1..end - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_head_paths_and_locked_stub() {
        let head = r#"{"format":"ai-zip-index","version":3,"complete":true,"rows_step":1,"dirs":[["docs/",4,1,0,0,[1]],["docs/office/",2,1,0,0,[0]]],"rows":[[0,"app.log",1,1,1,1],[1,"memo1.docx",1,1,1,0]]}"#;
        assert_eq!(paths_from_head(head).unwrap(), vec!["docs/app.log".to_string(), "docs/office/memo1.docx".to_string()]);
        let stub = r#"{"format":"ai-zip-index","version":3,"locked":true}"#;
        assert_eq!(top_bool(stub, "locked"), Some(true));
        let full = r#"{"format":"ai-zip-index-full","version":3,"columns":["path","size","offset"],"rows":[["a/b.txt",3,10],["c.md",1,20]]}"#;
        assert_eq!(paths_from_full(full).unwrap(), vec!["a/b.txt".to_string(), "c.md".to_string()]);
        // complete 전체 목차에는 path 칸이 없음
        let full_extra = r#"{"format":"ai-zip-index-full","version":3,"columns":["offset","mime"],"rows":[[10,0],[20,1]]}"#;
        assert!(paths_from_full(full_extra).is_none());
    }
}
