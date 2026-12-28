//! 문서에서 글만 뽑기 (docx·xlsx·pptx·hwpx·HWP 5.0). 공개 규격만 사용. 통신 없음.
//! 본 제품은 한컴의 HWP 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.
//! 옛 형식(.doc·.xls·.ppt, HWP 3.0 이하)은 이 버전에서 다루지 않는다.
use std::io::{Cursor, Read};

use crate::error::{Error, Result};
use crate::preview::Text;
use crate::t;

pub const MAX_FILE: usize = 16 << 20;
const MAX_TEXT: usize = 256 << 10;
const MAX_ZIP: usize = 4_000;

pub fn is_supported(name: &str) -> bool {
    matches!(crate::openwith::ext_of(name).as_str(), "docx" | "xlsx" | "pptx" | "hwpx" | "hwp")
}

/// 옛 형식(.doc·.xls·.ppt). HWP 3.0 이하는 확장자만으로는 구별하지 못한다.
pub fn is_deferred(name: &str) -> bool {
    matches!(crate::openwith::ext_of(name).as_str(), "doc" | "xls" | "ppt")
}

/// 글 뽑기. 암호가 걸린 문서는 PasswordRequired. 지원하지 않거나 깨진 파일은 Format.
pub fn extract(name: &str, bytes: &[u8]) -> Result<Text> {
    extract_with(name, bytes, None)
}

/// 문서 자체의 암호(압축 파일 암호와 별개)를 받아 푼다. 틀리면 WrongPassword. 풀린 내용은 메모리에만 둔다.
pub fn extract_with(name: &str, bytes: &[u8], password: Option<&str>) -> Result<Text> {
    if bytes.len() > MAX_FILE {
        return Err(Error::Format(t!("문서가 너무 커서 글만 미리 보지 않아요").into()));
    }
    let ext = crate::openwith::ext_of(name);
    let (raw, enc, truncated) = match ext.as_str() {
        "docx" => (from_zip(&ooxml_zip(bytes, password)?, |n| n == "word/document.xml")?, "DOCX", false),
        "xlsx" => (from_zip(&ooxml_zip(bytes, password)?, |n| n == "xl/sharedStrings.xml" || (n.starts_with("xl/worksheets/") && n.ends_with(".xml")))?, "XLSX", false),
        "pptx" => (from_zip(&ooxml_zip(bytes, password)?, |n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))?, "PPTX", false),
        "hwpx" => (from_zip(bytes, |n| n.starts_with("Contents/") && (n.ends_with(".xml") || n.ends_with(".hpf")))?, "HWPX", false),
        "hwp" => hwp5(bytes)?,
        _ => return Err(Error::Format(t!("이 문서 형식의 글 미리 보기는 다음 버전에서 지원할 예정이에요").into())),
    };
    let (text, truncated) = cap_text(&raw, truncated);
    if text.trim().is_empty() {
        return Err(Error::Format(t!("이 문서에서 글을 찾지 못했어요").into()));
    }
    Ok(Text { text, encoding: enc, truncated })
}

pub fn contains(name: &str, bytes: &[u8], query: &str) -> bool {
    contains_with(name, bytes, query, None).unwrap_or(false)
}

/// 암호가 걸려 있거나 맞지 않으면 PasswordRequired·WrongPassword 로 알린다.
pub fn contains_with(name: &str, bytes: &[u8], query: &str, password: Option<&str>) -> Result<bool> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(false);
    }
    let t = extract_with(name, bytes, password)?;
    Ok(crate::casefold::fold(&t.text).contains(&crate::casefold::fold(q)))
}

const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// 암호가 걸린 OOXML 은 ZIP 이 아니라 복합 파일(CFB)이다. 풀어서 ZIP 바이트로 돌려주고, 평범한 ZIP 은 그대로 빌려 준다.
fn ooxml_zip<'a>(bytes: &'a [u8], password: Option<&str>) -> Result<Plain<'a>> {
    if !bytes.starts_with(&CFB_MAGIC) {
        return Ok(Plain::Borrowed(bytes));
    }
    let streams = cfb_streams(bytes).map_err(|_| Error::Format(t!("문서 묶음을 읽지 못했어요").into()))?;
    let (Some(info), Some(pkg)) = (streams.get("EncryptionInfo"), streams.get("EncryptedPackage")) else {
        return Err(Error::Format(t!("문서 묶음을 읽지 못했어요").into()));
    };
    let Some(pw) = password else { return Err(Error::PasswordRequired) };
    Ok(Plain::Owned(crate::doccrypt::decrypt_ooxml(info, pkg, pw)?))
}

/// 풀린 문서 바이트. 푼 것은 버릴 때 0 으로 덮인다.
enum Plain<'a> {
    Borrowed(&'a [u8]),
    Owned(zeroize::Zeroizing<Vec<u8>>),
}

impl std::ops::Deref for Plain<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Plain::Borrowed(b) => b,
            Plain::Owned(v) => v,
        }
    }
}

fn cap_text(s: &str, already: bool) -> (String, bool) {
    if s.len() <= MAX_TEXT {
        (s.to_string(), already)
    } else {
        let mut end = MAX_TEXT;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        (s[..end].to_string(), true)
    }
}

fn from_zip(bytes: &[u8], want: impl Fn(&str) -> bool) -> Result<String> {
    let mut za = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Error::Format(t!("문서 묶음을 읽지 못했어요").into()))?;
    if za.len() > MAX_ZIP {
        return Err(Error::Format(t!("문서가 너무 커서 글만 미리 보지 않아요").into()));
    }
    let mut out = String::new();
    for i in 0..za.len() {
        let f = match za.by_index(i) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let n = f.name().map(|s| s.replace('\\', "/")).unwrap_or_default();
        if !want(&n) || f.size() > MAX_FILE as u64 {
            continue;
        }
        let mut b = Vec::new();
        if f.take(MAX_FILE as u64 + 1).read_to_end(&mut b).is_err() || b.len() > MAX_FILE {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&xml_text(&b));
        if out.len() > MAX_TEXT * 2 {
            break;
        }
    }
    Ok(out)
}

fn xml_text(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    let mut out = String::new();
    let mut in_tag = false;
    let mut in_skip = false;
    let mut buf = String::new();
    let mut tag = String::new();
    for c in s.chars() {
        if in_tag {
            if c == '>' {
                in_tag = false;
                let t = tag.trim().trim_start_matches('/').to_ascii_lowercase();
                if t.starts_with("script") || t.starts_with("style") {
                    in_skip = !tag.trim().starts_with('/');
                }
                if tag.starts_with('/') || tag.starts_with("hp:p") || tag.starts_with("w:p") || t == "p" || t == "tr" || t == "br" || t.starts_with("br ") {
                    if !out.ends_with('\n') {
                        out.push('\n');
                    }
                } else if !out.ends_with(' ') && !out.ends_with('\n') && !out.is_empty() {
                    // 태그 사이 공백
                }
                tag.clear();
            } else if tag.len() < 64 {
                tag.push(c);
            }
            continue;
        }
        if c == '<' {
            in_tag = true;
            if !in_skip && !buf.is_empty() {
                out.push_str(&decode_ent(&buf));
                buf.clear();
            }
            continue;
        }
        if !in_skip && buf.len() < MAX_TEXT * 2 {
            buf.push(c);
        }
    }
    if !in_skip && !buf.is_empty() {
        out.push_str(&decode_ent(&buf));
    }
    collapse_ws(&out)
}

fn decode_ent(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '&' {
            o.push(c);
            continue;
        }
        let mut ent = String::new();
        while let Some(&n) = it.peek() {
            if n == ';' || ent.len() > 10 {
                break;
            }
            ent.push(n);
            it.next();
        }
        if it.peek() == Some(&';') {
            it.next();
        }
        match ent.as_str() {
            "amp" => o.push('&'),
            "lt" => o.push('<'),
            "gt" => o.push('>'),
            "quot" => o.push('"'),
            "apos" => o.push('\''),
            "nbsp" => o.push(' '),
            e if e.starts_with('#') => {
                let num = if let Some(h) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
                    u32::from_str_radix(h, 16).ok()
                } else {
                    e[1..].parse().ok()
                };
                if let Some(ch) = num.and_then(char::from_u32) {
                    o.push(ch);
                }
            }
            _ => {
                o.push('&');
                o.push_str(&ent);
            }
        }
    }
    o
}

fn collapse_ws(s: &str) -> String {
    let mut o = String::new();
    let mut nl = true;
    let mut sp = false;
    for c in s.chars() {
        if c == '\r' {
            continue;
        }
        if c == '\n' {
            if !nl {
                o.push('\n');
                nl = true;
            }
            sp = false;
            continue;
        }
        if c.is_whitespace() {
            sp = !nl;
            continue;
        }
        if sp {
            o.push(' ');
            sp = false;
        }
        o.push(c);
        nl = false;
    }
    o
}

fn hwp5(bytes: &[u8]) -> Result<(String, &'static str, bool)> {
    let streams = cfb_streams(bytes)?;
    let hdr = streams.get("FileHeader").ok_or_else(|| Error::Format(t!("HWP 5.0 문서가 아니거나 글을 읽지 못했어요").into()))?;
    if hdr.len() < 32 || !hdr.starts_with(b"HWP Document File") {
        return Err(Error::Format(t!("HWP 5.0 문서가 아니거나 글을 읽지 못했어요").into()));
    }
    // 공개 규격: 속성 비트 (0x24 근처). 암호·배포용은 글을 뽑지 않음.
    let flags = if hdr.len() >= 0x28 { crate::le::u32(hdr, 0x24) } else { 0 };
    let compressed = flags & 1 != 0;
    let encrypted = flags & 2 != 0;
    if encrypted {
        return Err(Error::Unsupported(t!("암호가 걸린 HWP 문서는 글 미리 보기를 지원하지 않아요 (공개 규격에 암호 푸는 방법이 없어요)").into()));
    }
    let mut text = String::new();
    let mut sections: Vec<&Vec<u8>> = streams.iter().filter(|(n, _)| n.starts_with("BodyText/Section") || n.starts_with("BodyText\\Section")).map(|(_, v)| v).collect();
    if sections.is_empty() {
        for (n, v) in &streams {
            if n.contains("Section") {
                sections.push(v);
            }
        }
    }
    for sec in sections {
        let data = if compressed { inflate(sec) } else { sec.clone() };
        text.push_str(&hwp_para_text(&data));
        text.push('\n');
        if text.len() > MAX_TEXT * 2 {
            break;
        }
    }
    // 본문을 못 읽으면 문서가 저장해 둔 미리 보기 글(PrvText, UTF-16)
    if text.trim().is_empty() {
        if let Some(prv) = streams.get("PrvText") {
            text = collapse_ws(&utf16le(prv));
        }
    }
    let long = text.len() > MAX_TEXT;
    Ok((text, "HWP 5.0", long))
}

/// HWP 본문 압축 풀기: 규격은 raw deflate, 일부 파일은 zlib 머리가 붙음
fn inflate(b: &[u8]) -> Vec<u8> {
    let cap = MAX_FILE as u64 + 1;
    let mut v = Vec::new();
    let zlib_ok = flate2::read::ZlibDecoder::new(Cursor::new(b)).take(cap).read_to_end(&mut v).is_ok();
    if !zlib_ok || v.is_empty() {
        v.clear();
        if flate2::read::DeflateDecoder::new(Cursor::new(b)).take(cap).read_to_end(&mut v).is_err() && v.is_empty() {
            return Vec::new();
        }
    }
    v.truncate(MAX_FILE);
    v
}

fn utf16le(b: &[u8]) -> String {
    let w: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take(MAX_TEXT).collect();
    String::from_utf16_lossy(&w).chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\r').collect()
}

fn hwp_para_text(data: &[u8]) -> String {
    let mut i = 0;
    let mut out = String::new();
    while i + 4 <= data.len() {
        let h = crate::le::u32(data, i);
        i += 4;
        let tag = h & 0x3FF;
        let mut size = (h >> 20) & 0xFFF;
        if size == 0xFFF {
            if i + 4 > data.len() {
                break;
            }
            size = crate::le::u32(data, i);
            i += 4;
        }
        let end = i.saturating_add(size as usize);
        if end > data.len() {
            break;
        }
        // HWPTAG_PARA_TEXT = 67
        if tag == 67 {
            let chunk = &data[i..end];
            let mut k = 0;
            while k + 2 <= chunk.len() {
                let w = crate::le::u16(chunk, k);
                k += 2;
                if (1..=31).contains(&w) {
                    // 제어 문자는 길이가 정해진 것이 있어 건너뜀 (공개 규격)
                    // 인라인·확장 제어는 제어 글자 포함 8글자(16바이트), 문자 제어는 1글자 (공개 규격)
                    let skip = match w {
                        1..=9 | 11 | 12 | 14..=23 => 14,
                        _ => 0,
                    };
                    k = k.saturating_add(skip);
                    if !out.ends_with('\n') && w == 13 {
                        out.push('\n');
                    } else if w == 10 || w == 24 {
                        out.push(' ');
                    }
                } else if let Some(c) = char::from_u32(w as u32) {
                    if !c.is_control() {
                        out.push(c);
                    }
                }
                if out.len() > MAX_TEXT * 2 {
                    break;
                }
            }
            out.push('\n');
        }
        i = end;
    }
    collapse_ws(&out)
}

/// 최소 CFB(OLE) 읽기. 공개 규격. 순환 참조는 끊는다.
fn cfb_streams(bytes: &[u8]) -> Result<std::collections::BTreeMap<String, Vec<u8>>> {
    if bytes.len() < 512 || bytes[0..8] != [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1] {
        return Err(Error::Format(t!("HWP 5.0 문서가 아니거나 글을 읽지 못했어요").into()));
    }
    let shift = crate::le::u16(bytes, 0x1E) as u32;
    let sec = 1usize << shift.min(16);
    if sec < 64 || bytes.len() < 512 + sec {
        return Err(Error::Format(t!("HWP 5.0 문서가 아니거나 글을 읽지 못했어요").into()));
    }
    let fat_count = crate::le::u32(bytes, 0x2C) as usize;
    let dir_start = crate::le::i32(bytes, 0x30);
    let mini_cut = crate::le::u32(bytes, 0x38) as usize;
    let mini_fat_start = crate::le::i32(bytes, 0x3C);
    let difat0: Vec<i32> = (0..109).map(|i| {
        let o = 0x4C + i * 4;
        crate::le::i32(bytes, o)
    }).collect();
    let mut fat_secs = difat0;
    // 109칸이 넘는 큰 파일(약 7MB 이상)은 DIFAT 구역이 이어진다
    let mut di = crate::le::i32(bytes, 0x44);
    for _ in 0..crate::le::u32(bytes, 0x48).min(256) {
        if di < 0 {
            break;
        }
        let o = 512 + di as usize * sec;
        let Some(blk) = bytes.get(o..o + sec) else { break };
        let n = sec / 4 - 1;
        fat_secs.extend((0..n).map(|k| crate::le::i32(blk, k * 4)));
        di = crate::le::i32(blk, n * 4);
    }
    fat_secs.retain(|&s| s >= 0);
    if fat_secs.len() > fat_count {
        fat_secs.truncate(fat_count.max(1));
    }
    let fat = read_fat(bytes, sec, &fat_secs);
    let dirb = read_chain(bytes, sec, &fat, dir_start, MAX_FILE * 2);
    if dirb.len() < 128 {
        return Err(Error::Format(t!("HWP 5.0 문서가 아니거나 글을 읽지 못했어요").into()));
    }
    let ents = dirb.len() / 128;
    let mut streams = std::collections::BTreeMap::new();
    let mut root_start = -2;
    let mut root_size = 0usize;
    for i in 0..ents.min(4_000) {
        let e = &dirb[i * 128..(i + 1) * 128];
        let typ = e[66];
        let name_len = crate::le::u16(e, 64) as usize;
        if typ == 0 || name_len < 2 {
            continue;
        }
        let n = (name_len.min(64) / 2).saturating_sub(1);
        let mut name = String::new();
        for k in 0..n {
            let w = crate::le::u16(e, k * 2);
            if let Some(c) = char::from_u32(w as u32) {
                if c != '\0' {
                    name.push(c);
                }
            }
        }
        let start = crate::le::i32(e, 116);
        let size = crate::le::u64(e, 120) as usize;
        if typ == 5 {
            root_start = start;
            root_size = size.min(MAX_FILE);
            continue;
        }
        if typ != 2 || name.is_empty() || size == 0 {
            continue;
        }
        let size = size.min(MAX_FILE);
        let data = if size < mini_cut {
            // mini stream later
            streams.insert(format!("\x00mini:{name}"), [start.to_le_bytes().to_vec(), size.to_le_bytes().to_vec()].concat());
            continue;
        } else {
            let mut d = read_chain(bytes, sec, &fat, start, size + sec);
            d.truncate(size);
            d
        };
        streams.insert(name, data);
    }
    // mini FAT
    let mini_fat = read_chain(bytes, sec, &fat, mini_fat_start, MAX_FILE);
    let mini_fat_i32: Vec<i32> = mini_fat.chunks(4).filter(|c| c.len()==4).map(|c| crate::le::i32(c, 0)).collect();
    let mini = read_chain(bytes, sec, &fat, root_start, root_size + sec);
    let mut mini = mini;
    mini.truncate(root_size);
    let msz = 64usize;
    let keys: Vec<String> = streams.keys().filter(|k| k.starts_with('\u{0}')).cloned().collect();
    for k in keys {
        let meta = streams.remove(&k).unwrap();
        if meta.len() < 8 {
            continue;
        }
        let start = crate::le::i32(&meta, 0);
        let size = {
                let mut a = [0u8; 8];
                let n = meta.len().saturating_sub(4).min(8);
                a[..n].copy_from_slice(&meta[4..4+n]);
                usize::from_le_bytes(a).min(MAX_FILE)
            };
        let mut data = read_mini(&mini, &mini_fat_i32, msz, start, size);
        data.truncate(size);
        let name = k.trim_start_matches('\u{0}').trim_start_matches("mini:").to_string();
        streams.insert(name, data);
    }
    // HWP 스트림은 종종 "BodyText/Section0" 계층. CFB는 형제 트리라 이름을 평탄하게만 모은다.
    // Section0 등 이름만으로도 찾도록 키를 복제
    let extra: Vec<(String, Vec<u8>)> = streams.iter().filter(|(n, _)| n.starts_with("Section")).map(|(n, v)| (format!("BodyText/{n}"), v.clone())).collect();
    for (n, v) in extra {
        streams.entry(n).or_insert(v);
    }
    Ok(streams)
}

fn read_fat(bytes: &[u8], sec: usize, secs: &[i32]) -> Vec<i32> {
    let mut fat = Vec::new();
    for &s in secs.iter().take(1_000) {
        if s < 0 {
            continue;
        }
        let off = 512 + s as usize * sec;
        if off + sec > bytes.len() {
            break;
        }
        for c in bytes[off..off + sec].chunks(4) {
            if c.len() == 4 {
                fat.push(crate::le::i32(c, 0));
            }
        }
        if fat.len() > 1_000_000 {
            break;
        }
    }
    fat
}

fn read_chain(bytes: &[u8], sec: usize, fat: &[i32], start: i32, max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut s = start;
    let mut seen = std::collections::HashSet::new();
    while s >= 0 && out.len() < max && seen.insert(s) && seen.len() < 50_000 {
        let off = 512 + s as usize * sec;
        if off >= bytes.len() {
            break;
        }
        let end = (off + sec).min(bytes.len());
        out.extend_from_slice(&bytes[off..end]);
        s = fat.get(s as usize).copied().unwrap_or(-2);
    }
    out
}

fn read_mini(mini: &[u8], fat: &[i32], msz: usize, start: i32, max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut s = start;
    let mut seen = std::collections::HashSet::new();
    while s >= 0 && out.len() < max && seen.insert(s) && seen.len() < 50_000 {
        let off = s as usize * msz;
        if off >= mini.len() {
            break;
        }
        let end = (off + msz).min(mini.len());
        out.extend_from_slice(&mini[off..end]);
        s = fat.get(s as usize).copied().unwrap_or(-2);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn zip_with(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (n, c) in files {
                w.start_file(*n, o).unwrap();
                w.write_all(c.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn docx_xlsx_pptx_hwpx_text_and_search() {
        let docx = zip_with(&[("word/document.xml", r#"<w:p><w:t>안녕 &amp; hello</w:t></w:p><w:p><w:t>둘째 줄</w:t></w:p>"#)]);
        let t = extract("a.DOCX", &docx).unwrap();
        assert!(t.text.contains("안녕 & hello") && t.text.contains("둘째 줄"), "{}", t.text);
        assert_eq!(t.encoding, "DOCX");
        assert!(contains("a.docx", &docx, "안녕"));
        assert!(!contains("a.docx", &docx, "없는말"));

        let xlsx = zip_with(&[("xl/sharedStrings.xml", r#"<si><t>매출</t></si><si><t>1,000</t></si>"#)]);
        let t = extract("b.xlsx", &xlsx).unwrap();
        assert!(t.text.contains("매출") && t.text.contains("1,000"));

        let pptx = zip_with(&[("ppt/slides/slide1.xml", r#"<a:t>발표 제목</a:t>"#)]);
        let t = extract("c.pptx", &pptx).unwrap();
        assert!(t.text.contains("발표 제목"));

        let hwpx = zip_with(&[("Contents/section0.xml", r#"<hp:p><hp:t>한글 문단</hp:t></hp:p>"#)]);
        let t = extract("d.hwpx", &hwpx).unwrap();
        assert!(t.text.contains("한글 문단"));
    }

    #[test]
    fn encrypted_and_old_formats_and_fuzz() {
        assert!(extract("a.doc", b"OLE").is_err());
        assert!(is_deferred("옛글.DOC") && is_deferred("표.xls") && is_deferred("장.ppt"));
        assert!(!is_deferred("a.docx") && !is_supported("a.doc"));
        assert!(extract("a.txt", b"hello").is_err());
        // 깨진 입력이 패닉하지 않음
        for i in 0..80 {
            let mut b: Vec<u8> = (0..i * 17).map(|k| (k as u8).wrapping_mul(31).wrapping_add(i as u8)).collect();
            if i % 3 == 0 {
                b.extend_from_slice(b"PK\x03\x04");
            }
            if i % 5 == 0 {
                b.extend_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
            }
            let _ = extract("x.docx", &b);
            let _ = extract("x.hwp", &b);
            let _ = extract("x.hwpx", &b);
            let _ = contains("x.xlsx", &b, "ab");
        }
    }

    const PW: &str = "문서암호1!";
    const FIXTURES: [(&str, &[u8]); 3] = [
        ("agile-aes256-sha512.docx", include_bytes!("../tests/data/agile-aes256-sha512.docx")),
        ("agile-aes128-sha256.docx", include_bytes!("../tests/data/agile-aes128-sha256.docx")),
        ("standard-aes128.docx", include_bytes!("../tests/data/standard-aes128.docx")),
    ];

    #[test]
    fn encrypted_documents_open_only_with_the_right_password() {
        for (n, b) in FIXTURES {
            assert!(matches!(extract(n, b), Err(Error::PasswordRequired)), "{n}");
            assert!(matches!(extract_with(n, b, Some("틀린암호")), Err(Error::WrongPassword)), "{n}");
            assert!(matches!(extract_with(n, b, Some("문서암호1")), Err(Error::WrongPassword)), "{n}");
            let t = extract_with(n, b, Some(PW)).unwrap_or_else(|e| panic!("{n}: {e}"));
            assert!(t.text.contains("숨은바늘 hello"), "{n}: {}", t.text);
            assert_eq!(t.encoding, "DOCX");
            assert!(contains_with(n, b, "숨은바늘", Some(PW)).unwrap());
            assert!(!contains_with(n, b, "없는말", Some(PW)).unwrap());
            assert!(matches!(contains_with(n, b, "숨은바늘", None), Err(Error::PasswordRequired)));
            assert!(!contains(n, b, "숨은바늘"));
        }
        // 다른 확장자로 바꿔도 같은 방식으로 풀림 (xlsx·pptx 도 같은 포장)
        assert!(matches!(extract("a.xlsx", FIXTURES[2].1), Err(Error::PasswordRequired)));
    }

    #[test]
    fn encrypted_document_damage_is_reported_not_panicked() {
        for (n, b) in FIXTURES {
            for cut in [600usize, 1500, b.len() - 700] {
                let _ = extract_with(n, &b[..cut.min(b.len())], Some(PW));
            }
            let mut c = b.to_vec();
            let i = c.len() - 900;
            c[i] ^= 0xff;
            let _ = extract_with(n, &c, Some(PW));
        }
    }

    /// HWP 5.0 본문: 규격의 raw deflate, zlib 머리, 압축 안 함 모두 읽고 확장 제어 뒤 글이 밀리지 않음.
    /// 본문을 못 읽으면 PrvText. 내용 찾기도 같은 길
    #[test]
    fn hwp5_body_raw_deflate_zlib_plain_and_prvtext() {
        let raw = include_bytes!("../tests/data/hwp5-raw-deflate.hwp");
        let zl = include_bytes!("../tests/data/hwp5-zlib.hwp");
        let plain = include_bytes!("../tests/data/hwp5-plain.hwp");
        let prv = include_bytes!("../tests/data/hwp5-prvtext-only.hwp");
        for (n, b) in [("raw", &raw[..]), ("zlib", &zl[..])] {
            let t = extract("a.hwp", b).unwrap_or_else(|e| panic!("{n}: {e}"));
            assert!(t.text.contains("햄순이 본문 바늘 hello"), "{n}: {}", t.text);
            assert!(t.text.contains("표 다음 글 둘째 줄"), "{n}: {}", t.text);
            assert!(t.text.contains("둘째 구역 셋째 바늘"), "{n}: {}", t.text);
            assert!(!t.text.contains("secd") && !t.text.contains("dces"), "{n}: {}", t.text);
            assert_eq!(t.encoding, "HWP 5.0");
            assert!(contains("문서.HWP", b, "셋째 바늘"), "{n}");
            assert!(!contains("문서.hwp", b, "없는말"), "{n}");
        }
        let t = extract("a.hwp", plain).unwrap();
        assert!(t.text.contains("햄순이 본문 바늘 hello") && t.text.contains("표 다음 글 둘째 줄"), "{}", t.text);
        let t = extract("a.hwp", prv).unwrap();
        assert!(t.text.contains("미리보기 글만 있음 바늘"), "{}", t.text);
        assert!(contains("a.hwp", prv, "미리보기 글만"));
    }

    #[test]
    fn hwp5_damaged_body_is_reported_not_panicked() {
        let raw = include_bytes!("../tests/data/hwp5-raw-deflate.hwp");
        for cut in [512usize, 1024, 1600, raw.len() - 300] {
            let r = extract("a.hwp", &raw[..cut.min(raw.len())]);
            assert!(r.is_ok() || matches!(r, Err(Error::Format(_))));
        }
        for i in (600..raw.len()).step_by(97) {
            let mut c = raw.to_vec();
            c[i] ^= 0x5a;
            let r = extract("a.hwp", &c);
            assert!(r.is_ok() || matches!(r, Err(Error::Format(_)) | Err(Error::Unsupported(_))));
        }
    }

    /// 실제 한글 파일 (저장소 밖, 매 판 `HZ_HWP_SAMPLES=폴더`): 깨지지 않고, 글이 있는 문서는 글이 나옴.
    /// 빈 서식 파일(본문·PrvText 모두 빔)은 「글을 찾지 못했어요」가 맞다
    #[test]
    #[ignore]
    fn hwp5_real_samples_have_text() {
        let Some(dir) = std::env::var_os("HZ_HWP_SAMPLES") else { return };
        let mut with_text = 0;
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("hwp") {
                continue;
            }
            let b = std::fs::read(&p).unwrap();
            match extract("a.hwp", &b) {
                Ok(t) => {
                    with_text += 1;
                    println!("{}\t{}\t{}", p.display(), t.text.chars().count(), t.text.chars().take(120).collect::<String>().replace('\n', " / "));
                }
                Err(Error::Format(m)) => println!("{}\tempty\t{m}", p.display()),
                Err(err) => panic!("{}: {err}", p.display()),
            }
        }
        let want: usize = std::env::var("HZ_HWP_WITH_TEXT").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        assert!(with_text >= want, "{with_text} < {want}");
    }

    #[test]
    fn encrypted_hwp_is_reported_as_unsupported() {
        let f = include_bytes!("../tests/data/password-flag.hwp");
        assert!(matches!(extract_with("a.hwp", f, Some("x")), Err(Error::Unsupported(_))));
        assert!(matches!(extract("a.hwp", f), Err(Error::Unsupported(_))));
    }
}
