//! 사진 위치 정보(GPS) 지우기. 원본은 절대 바꾸지 않고, 압축 파일에 들어갈 **사본 바이트**만 고친다.
//!

//! 원칙
//! - JPEG 는 **길이를 바꾸지 않고 제자리에서** 고친다. 그래서 MPF(여러 장 사진)·Ultra HDR 게인 맵·모션 포토(뒤에 붙은 동영상)
//!   의 위치·길이 값이 하나도 어긋나지 않는다.
//!   - EXIF: IFD0(또는 다른 IFD)의 GPS 가리킴(0x8825) 항목을 빼고(뒤 항목을 당기고 끝 12바이트는 0), GPS IFD 와 그 값들을 0 으로.
//!     GPS 자리가 다른 정보(날짜·방향·썸네일 등)와 겹치면 손대지 않고 '안전하게 못 지움'.
//!   - XMP: `exif:GPSLatitude="…"` 같은 속성, `<exif:GPS…>…</exif:GPS…>` 요소를 같은 길이의 공백으로 (XML 그대로 올바름).
//!   - 파일 안의 모든 JPEG(본 사진, EXIF 썸네일, MPF 둘째 사진, 게인 맵)을 찾아 각각 처리.
//!   - 확장 XMP(여러 조각, MD5 로 묶임)는 손대지 않음 → 거기에 위치가 있으면 '못 지움'.
//! - PNG: eXIf 청크(EXIF)와 XMP 글 청크(tEXt·zTXt·iTXt 'XML:com.adobe.xmp'). 고친 청크만 CRC 다시 계산.
//!   압축된 XMP 에 위치가 있으면 압축 안 한 iTXt 로 다시 씀(PNG 는 위치 값이 없어 길이가 바뀌어도 됨).
//! - HEIC·WebP·RAW·동영상은 바꾸지 않음.
//! - 고친 뒤 처음부터 다시 훑어 위치 정보가 하나라도 남으면 원래 바이트로 되돌리고 '못 지움'.
//! - 사진 한 장 64MB 까지만 (메모리 상한). 그보다 크면 건드리지 않음.
use std::io::Read;

/// 사진 한 장 최대 크기 (이보다 크면 지우지 않고 알림)
pub const MAX_BYTES: u64 = 64 << 20;
/// PNG 안의 압축된 글 청크를 풀 때 상한
const MAX_TEXT: u64 = 16 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Strip {
    /// 위치 정보가 없음 (바꿀 것 없음)
    Clean,
    /// 위치 정보를 지운 사본
    Stripped(Vec<u8>),
    /// 위치 정보가 있는데 안전하게 지울 수 없음 → 원본 그대로 넣어야 함
    Unsafe,
    /// 이 기능이 고치지 않는 형식 (HEIC·WebP·RAW 등)
    Unsupported,
}

pub fn is_jpeg(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF])
}
pub fn is_png(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG\r\n\x1a\n")
}

/// 사본에서 위치 정보를 지운다. `orig` 는 바꾸지 않는다.
pub fn strip_gps(orig: &[u8]) -> Strip {
    if orig.len() as u64 > MAX_BYTES {
        return Strip::Unsafe;
    }
    let out = if is_jpeg(orig) {
        let mut b = orig.to_vec();
        match strip_jpeg(&mut b) {
            Ok(_) => b,
            Err(()) => return Strip::Unsafe,
        }
    } else if is_png(orig) {
        match strip_png(orig) {
            Ok(Some(v)) => v,
            Ok(None) => orig.to_vec(),
            Err(()) => return Strip::Unsafe,
        }
    } else {
        return Strip::Unsupported;
    };
    // 다시 훑기: 하나라도 남았거나 구조가 달라졌으면 원본 그대로
    if has_gps(&out) || !same_structure(orig, &out) {
        return Strip::Unsafe;
    }
    if out == orig {
        Strip::Clean
    } else {
        Strip::Stripped(out)
    }
}

/// 위치 정보가 조금이라도 있는지 (JPEG·PNG 전체를 훑음, 검증용으로 엄격하게)
pub fn has_gps(b: &[u8]) -> bool {
    // 1) 어디에 있든 EXIF(TIFF) 의 GPS 가리킴
    for p in find_all(b, b"Exif\0\0") {
        if tiff_gps_pointer(&b[p + 6..]) {
            return true;
        }
    }
    if is_png(b) {
        let Some(chunks) = png_chunks(b) else { return true };
        for c in &chunks {
            let data = &b[c.data.clone()];
            if &c.ty == b"eXIf" && tiff_gps_pointer(data) {
                return true;
            }
            if let Some(t) = png_text(&c.ty, data) {
                match t {
                    PngText::Plain { text, .. } | PngText::Packed { text, .. } => {
                        if xmp_has_gps(&text) || raw_profile_has_gps(&text) {
                            return true;
                        }
                    }
                    PngText::Bad => return true,
                }
            }
        }
    }
    // 2) JPEG 의 모든 APP1(XMP·확장 XMP) 안에 위치 이름이 남았는지
    if is_jpeg(b) {
        for head in all_jpeg_heads(b) {
            for s in head.iter().filter(|s| s.marker == 0xE1) {
                let d = &b[s.data.clone()];
                if !d.starts_with(b"Exif\0\0") && xmp_has_gps(d) {
                    return true;
                }
            }
        }
    }
    // 3) 어디든 'exif:GPS' 글자가 그대로 있으면 (이상한 곳에 든 XMP)
    memfind(b, b"exif:GPS").is_some()
}

// ───────────────────────── JPEG ─────────────────────────

struct Seg {
    marker: u8,
    /// 길이 칸 다음부터 (식별자 포함)
    data: std::ops::Range<usize>,
}

/// SOI 부터 첫 SOS 까지의 머리 구간 (APP 구간은 모두 여기에 있음). 구조가 틀리면 None.
fn jpeg_head(b: &[u8], soi: usize) -> Option<Vec<Seg>> {
    if b.get(soi..soi + 2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut p = soi + 2;
    let mut v = Vec::new();
    for _ in 0..4096 {
        if *b.get(p)? != 0xFF {
            return None;
        }
        // 채움 0xFF 건너뛰기
        let mut q = p + 1;
        while *b.get(q)? == 0xFF {
            q += 1;
            if q - p > 64 {
                return None;
            }
        }
        let m = *b.get(q)?;
        match m {
            0xD8 | 0x00 => return None,
            0xD9 => return if v.is_empty() { None } else { Some(v) },
            0x01 | 0xD0..=0xD7 => {
                p = q + 1;
                continue;
            }
            _ => {}
        }
        let len = u16::from_be_bytes([*b.get(q + 1)?, *b.get(q + 2)?]) as usize;
        if len < 2 || q + 1 + len > b.len() {
            return None;
        }
        v.push(Seg { marker: m, data: q + 3..q + 1 + len });
        if m == 0xDA {
            return Some(v);
        }
        p = q + 1 + len;
    }
    None
}

/// 파일 안의 모든 JPEG(본 사진·썸네일·MPF·게인 맵)의 머리 구간
fn all_jpeg_heads(b: &[u8]) -> Vec<Vec<Seg>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        match memfind(&b[i..], &[0xFF, 0xD8, 0xFF]) {
            Some(k) => {
                let s = i + k;
                if let Some(h) = jpeg_head(b, s) {
                    // 본 사진(0)이 아니면 SOS 까지 온전해야 진짜 JPEG 로 본다
                    if s == 0 || h.last().is_some_and(|g| g.marker == 0xDA) {
                        out.push(h);
                    }
                }
                i = s + 2;
            }
            None => break,
        }
        if out.len() > 4096 {
            break;
        }
    }
    out
}

const XMP_ID: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

fn strip_jpeg(b: &mut [u8]) -> Result<bool, ()> {
    if jpeg_head(b, 0).is_none() {
        return Err(());
    }
    let mut changed = false;
    for head in all_jpeg_heads(b) {
        for s in head.iter().filter(|s| s.marker == 0xE1) {
            let d = s.data.clone();
            if b[d.clone()].starts_with(b"Exif\0\0") {
                changed |= strip_tiff(&mut b[d.start + 6..d.end])?;
            } else if b[d.clone()].starts_with(XMP_ID) {
                changed |= blank_xmp(&mut b[d.start + XMP_ID.len()..d.end])?;
            }
        }
    }
    Ok(changed)
}

/// 원본과 고친 것의 구조가 같은지: JPEG 는 길이·머리 구간 표시가 같아야, PNG 는 청크 순서가 같아야
fn same_structure(a: &[u8], b: &[u8]) -> bool {
    if is_jpeg(a) {
        if a.len() != b.len() {
            return false;
        }
        let (Some(x), Some(y)) = (jpeg_head(a, 0), jpeg_head(b, 0)) else { return false };
        return x.len() == y.len() && x.iter().zip(&y).all(|(s, t)| s.marker == t.marker && s.data == t.data);
    }
    if is_png(a) {
        let (Some(x), Some(y)) = (png_chunks(a), png_chunks(b)) else { return false };
        if x.len() != y.len() {
            return false;
        }
        for (s, t) in x.iter().zip(&y) {
            let text = |ty: &[u8; 4]| matches!(ty, b"tEXt" | b"zTXt" | b"iTXt");
            if s.ty != t.ty && !(text(&s.ty) && text(&t.ty)) {
                return false;
            }
            // 위치 정보와 상관없는 청크(그림·색·크기 등)는 한 바이트도 달라지면 안 됨
            if !text(&s.ty) && &s.ty != b"eXIf" && a[s.data.clone()] != b[t.data.clone()] {
                return false;
            }
            if crc32fast::hash(&b[t.data.start - 4..t.data.end]) != crate::le::u32(b, t.data.end).swap_bytes() && (text(&t.ty) || &t.ty == b"eXIf") {
                return false;
            }
        }
        return true;
    }
    false
}

// ───────────────────────── TIFF (EXIF) ─────────────────────────

#[derive(Clone, Copy)]
struct Tiff<'a> {
    t: &'a [u8],
    le: bool,
}

impl<'a> Tiff<'a> {
    fn new(t: &'a [u8]) -> Option<Self> {
        let le = match t.get(..4)? {
            [b'I', b'I', 42, 0] => true,
            [b'M', b'M', 0, 42] => false,
            _ => return None,
        };
        Some(Tiff { t, le })
    }
    fn u16(&self, o: usize) -> Option<u16> {
        let s = self.t.get(o..o.checked_add(2)?)?;
        Some(if self.le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
    }
    fn u32(&self, o: usize) -> Option<u32> {
        let s = self.t.get(o..o.checked_add(4)?)?;
        Some(if self.le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) })
    }
    /// IFD 를 읽는다: (항목 수, 다음 IFD)
    fn ifd(&self, off: usize) -> Option<(usize, usize)> {
        let n = self.u16(off)? as usize;
        if n == 0 || n > 1000 {
            return None;
        }
        let next = self.u32(off + 2 + n * 12)? as usize;
        Some((n, next))
    }
    /// 항목 값의 바깥 자리 (4바이트를 넘으면). 모르는 형식이면 Err
    fn value_range(&self, e: usize) -> Result<Option<std::ops::Range<usize>>, ()> {
        let typ = self.u16(e + 2).ok_or(())?;
        let cnt = self.u32(e + 4).ok_or(())? as u64;
        let unit: u64 = match typ {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return Err(()),
        };
        let size = unit.checked_mul(cnt).ok_or(())?;
        if size <= 4 {
            return Ok(None);
        }
        let off = self.u32(e + 8).ok_or(())? as u64;
        let end = off.checked_add(size).ok_or(())?;
        if end > self.t.len() as u64 {
            return Err(());
        }
        Ok(Some(off as usize..end as usize))
    }
}

/// TIFF 안에 GPS 가리킴(0x8825)이 하나라도 있는지 (IFD0·IFD1·Exif IFD)
fn tiff_gps_pointer(t: &[u8]) -> bool {
    let Some(tf) = Tiff::new(t) else { return false };
    let Some(first) = tf.u32(4) else { return false };
    let mut todo = vec![first as usize];
    let mut seen = Vec::new();
    while let Some(off) = todo.pop() {
        if off == 0 || seen.contains(&off) || seen.len() > 16 {
            continue;
        }
        seen.push(off);
        let Some((n, next)) = tf.ifd(off) else { continue };
        for k in 0..n {
            let e = off + 2 + k * 12;
            match tf.u16(e) {
                Some(0x8825) => return true,
                Some(0x8769) => todo.extend(tf.u32(e + 8).map(|v| v as usize)),
                _ => {}
            }
        }
        // IFD0 다음 = IFD1 (썸네일)
        if seen.len() <= 2 {
            todo.push(next);
        }
    }
    false
}

/// TIFF 에서 GPS 를 제자리(길이 그대로)에서 지운다. 바꿨으면 Ok(true), 위치가 없으면 Ok(false), 안전하지 않으면 Err
fn strip_tiff(t: &mut [u8]) -> Result<bool, ()> {
    if !tiff_gps_pointer(t) {
        return Ok(false);
    }
    // 읽기는 원래 모양 사본에서 (APP1 은 최대 64KB, eXIf 도 작음)
    let snap = t.to_vec();
    let Some(tf) = Tiff::new(&snap) else { return Ok(false) };
    let first = tf.u32(4).ok_or(())? as usize;
    // 지키는 자리: GPS 가 아닌 IFD(IFD0·IFD1·Exif·Interop) 구조와 값, 썸네일
    let mut keep: Vec<std::ops::Range<usize>> = Vec::new();
    keep.push(0..8);
    // GPS 가리킴 항목들: (IFD 위치, 항목 번호, GPS IFD 위치)
    let mut ptrs: Vec<(usize, usize, usize)> = Vec::new();
    let mut todo = vec![(first, true)];
    let mut seen = Vec::new();
    while let Some((off, chain)) = todo.pop() {
        if off == 0 || seen.contains(&off) {
            continue;
        }
        if seen.len() > 16 {
            return Err(());
        }
        seen.push(off);
        let (n, next) = tf.ifd(off).ok_or(())?;
        keep.push(off..off + 2 + n * 12 + 4);
        let (mut th_off, mut th_len) = (None, None);
        for k in 0..n {
            let e = off + 2 + k * 12;
            let tag = tf.u16(e).ok_or(())?;
            match tag {
                0x8825 => {
                    ptrs.push((off, k, tf.u32(e + 8).ok_or(())? as usize));
                    continue;
                }
                0x8769 | 0xA005 => todo.push((tf.u32(e + 8).ok_or(())? as usize, false)),
                0x0201 => th_off = tf.u32(e + 8),
                0x0202 => th_len = tf.u32(e + 8),
                _ => {}
            }
            if let Some(r) = tf.value_range(e)? {
                keep.push(r);
            }
        }
        if let (Some(o), Some(l)) = (th_off, th_len) {
            let (o, l) = (o as usize, l as usize);
            keep.push(o..o.saturating_add(l).min(t.len()));
        }
        if chain && seen.len() < 3 {
            todo.push((next, true));
        }
    }
    // 지울 자리: GPS IFD 와 그 값들
    let mut wipe: Vec<std::ops::Range<usize>> = Vec::new();
    for &(_, _, g) in &ptrs {
        let (n, _) = tf.ifd(g).ok_or(())?;
        wipe.push(g..g + 2 + n * 12 + 4);
        for k in 0..n {
            if let Some(r) = tf.value_range(g + 2 + k * 12)? {
                wipe.push(r);
            }
        }
    }
    let overlaps = |a: &std::ops::Range<usize>, b: &std::ops::Range<usize>| a.start < b.end && b.start < a.end;
    if wipe.iter().any(|w| w.end > t.len() || keep.iter().any(|k| overlaps(w, k))) {
        return Err(());
    }
    // 가리킴 항목 빼기: 같은 IFD 에 여럿이면 뒤에서부터
    ptrs.sort_by_key(|a| (a.0, std::cmp::Reverse(a.1)));
    for &(off, k, _) in &ptrs {
        let n = Tiff { t: &*t, le: tf.le }.u16(off).ok_or(())? as usize;
        if n < 2 {
            return Err(()); // 항목이 GPS 하나뿐인 IFD 는 비우면 틀린 TIFF 가 됨
        }
        let start = off + 2 + k * 12;
        let end = off + 2 + n * 12 + 4; // 다음 IFD 칸까지
        t.copy_within(start + 12..end, start);
        t[end - 12..end].fill(0);
        let nn = (n - 1) as u16;
        let bytes = if tf.le { nn.to_le_bytes() } else { nn.to_be_bytes() };
        t[off..off + 2].copy_from_slice(&bytes);
    }
    for w in wipe {
        t[w].fill(0);
    }
    Ok(true)
}

// ───────────────────────── XMP ─────────────────────────

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.') || c >= 0x80
}

/// XMP 글에서 위치 이름(접두어:GPS…)이 있는지
fn xmp_has_gps(b: &[u8]) -> bool {
    gps_names(b).next().is_some()
}

/// ':GPS' / ':Gps' 처럼 이름 앞 접두어 뒤에 오는 GPS 이름의 위치들 (대소문자 무시)
fn gps_names(b: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let mut i = 0usize;
    std::iter::from_fn(move || {
        while i + 4 <= b.len() {
            let p = i;
            i += 1;
            if b[p] == b':' && b[p + 1..p + 4].eq_ignore_ascii_case(b"gps") && p > 0 && is_name(b[p - 1]) {
                return Some(p + 1);
            }
        }
        None
    })
}

/// XMP 안의 GPS 속성·요소를 같은 길이의 공백으로. 바꿨으면 Ok(true). 모양을 모르겠으면 Err
fn blank_xmp(x: &mut [u8]) -> Result<bool, ()> {
    let mut changed = false;
    let mut guard = 0;
    loop {
        let next = gps_names(x).next();
        let Some(local) = next else { break };
        guard += 1;
        if guard > 10_000 {
            return Err(());
        }
        // 이름 전체(접두어:로컬) 범위
        let mut s = local - 1;
        while s > 0 && is_name(x[s - 1]) {
            s -= 1;
        }
        let mut e = local;
        while e < x.len() && is_name(x[e]) {
            e += 1;
        }
        let before = if s > 0 { x[s - 1] } else { b' ' };
        if before == b'<' {
            // 요소: <q …/> 또는 <q …>…</q>
            let lt = s - 1;
            let gt = find_tag_end(x, e).ok_or(())?;
            let end = if x[gt - 1] == b'/' {
                gt + 1
            } else {
                let mut close = b"</".to_vec();
                close.extend_from_slice(&x[s..e]);
                let c = memfind(&x[gt..], &close).ok_or(())? + gt;
                let cgt = memfind(&x[c..], b">").ok_or(())? + c;
                cgt + 1
            };
            x[lt..end].fill(b' ');
            changed = true;
        } else if before.is_ascii_whitespace() {
            // 속성: q="…" 또는 q='…'
            let mut p = e;
            while p < x.len() && x[p].is_ascii_whitespace() {
                p += 1;
            }
            if x.get(p) != Some(&b'=') {
                return Err(());
            }
            p += 1;
            while p < x.len() && x[p].is_ascii_whitespace() {
                p += 1;
            }
            let q = *x.get(p).ok_or(())?;
            if q != b'"' && q != b'\'' {
                return Err(());
            }
            let close = memfind(&x[p + 1..], &[q]).ok_or(())? + p + 1;
            x[s..=close].fill(b' ');
            changed = true;
        } else {
            // 닫는 태그만 남았거나 글 속의 낱말 등: 모양을 모르면 안전하게 포기
            return Err(());
        }
    }
    Ok(changed)
}

/// 여는 태그의 '>' 위치 (따옴표 안의 '>' 는 건너뜀)
fn find_tag_end(x: &[u8], from: usize) -> Option<usize> {
    let mut q: Option<u8> = None;
    for (i, &c) in x.iter().enumerate().skip(from) {
        match q {
            Some(qq) if c == qq => q = None,
            Some(_) => {}
            None if c == b'"' || c == b'\'' => q = Some(c),
            None if c == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

// ───────────────────────── PNG ─────────────────────────

struct Chunk {
    ty: [u8; 4],
    /// 데이터 자리 (길이 칸·종류 칸 뒤)
    data: std::ops::Range<usize>,
}

fn png_chunks(b: &[u8]) -> Option<Vec<Chunk>> {
    let mut p = 8;
    let mut v = Vec::new();
    while p < b.len() {
        let len = u32::from_be_bytes(b.get(p..p + 4)?.try_into().ok()?) as usize;
        let ty: [u8; 4] = b.get(p + 4..p + 8)?.try_into().ok()?;
        let end = p.checked_add(8)?.checked_add(len)?;
        if end.checked_add(4)? > b.len() {
            return None;
        }
        v.push(Chunk { ty, data: p + 8..end });
        p = end + 4;
        if &ty == b"IEND" {
            break;
        }
        if v.len() > 1_000_000 {
            return None;
        }
    }
    Some(v)
}

enum PngText {
    /// 압축 안 된 글 (tEXt, 압축 안 한 iTXt)
    Plain { keyword: Vec<u8>, text: Vec<u8> },
    /// 압축된 글을 푼 것 (zTXt, 압축한 iTXt)
    Packed { keyword: Vec<u8>, text: Vec<u8> },
    /// 풀 수 없음
    Bad,
}

fn inflate(z: &[u8]) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    flate2::read::ZlibDecoder::new(z).take(MAX_TEXT + 1).read_to_end(&mut v).ok()?;
    if v.len() as u64 > MAX_TEXT {
        return None;
    }
    Some(v)
}

fn png_text(ty: &[u8; 4], d: &[u8]) -> Option<PngText> {
    let nul = memfind(d, b"\0")?;
    let keyword = d[..nul].to_vec();
    match ty {
        b"tEXt" => Some(PngText::Plain { keyword, text: d[nul + 1..].to_vec() }),
        b"zTXt" => Some(match d.get(nul + 2..).and_then(inflate) {
            Some(text) => PngText::Packed { keyword, text },
            None => PngText::Bad,
        }),
        b"iTXt" => {
            let flag = *d.get(nul + 1)?;
            let rest = d.get(nul + 3..)?;
            let l = memfind(rest, b"\0")?;
            let t2 = memfind(&rest[l + 1..], b"\0")? + l + 1;
            let body = &rest[t2 + 1..];
            Some(if flag == 0 {
                PngText::Plain { keyword, text: body.to_vec() }
            } else {
                match inflate(body) {
                    Some(text) => PngText::Packed { keyword, text },
                    None => PngText::Bad,
                }
            })
        }
        _ => None,
    }
}

/// ImageMagick 등이 쓰는 'Raw profile type exif/APP1' (16진 글로 된 EXIF) 안에 GPS 가 있는지
fn raw_profile_has_gps(text: &[u8]) -> bool {
    // 머리 줄(이름·길이) 다음의 16진 숫자만 모아 바이트로
    let mut bytes = Vec::new();
    let mut hi: Option<u8> = None;
    let mut lines = 0;
    for &c in text {
        if lines < 3 {
            if c == b'\n' {
                lines += 1;
            }
            continue;
        }
        let v = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            _ => continue,
        };
        match hi.take() {
            Some(h) => bytes.push(h << 4 | v),
            None => hi = Some(v),
        }
    }
    if bytes.is_empty() {
        return false;
    }
    find_all(&bytes, b"Exif\0\0").into_iter().any(|p| tiff_gps_pointer(&bytes[p + 6..])) || tiff_gps_pointer(&bytes)
}

fn put_chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let crc = crc32fast::hash(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// PNG 사본 만들기. 바꿀 것이 없으면 Ok(None)
fn strip_png(b: &[u8]) -> Result<Option<Vec<u8>>, ()> {
    let chunks = png_chunks(b).ok_or(())?;
    let mut out = b[..8].to_vec();
    let mut changed = false;
    for c in &chunks {
        let d = &b[c.data.clone()];
        let raw = &b[c.data.start - 8..c.data.end + 4];
        if &c.ty == b"eXIf" {
            let mut t = d.to_vec();
            if strip_tiff(&mut t)? {
                put_chunk(&mut out, &c.ty, &t);
                changed = true;
                continue;
            }
        } else if let Some(txt) = png_text(&c.ty, d) {
            match txt {
                PngText::Bad => {
                    // 풀 수 없는 압축 글: 위치가 있는지 모름 → 손대지 않고 넘어감 (아래 검사에서 '못 지움')
                }
                PngText::Plain { keyword, mut text } | PngText::Packed { keyword, mut text } => {
                    if raw_profile_has_gps(&text) && keyword.starts_with(b"Raw profile type") {
                        return Err(()); // 16진 EXIF 를 고쳐 쓰지는 않음
                    }
                    if xmp_has_gps(&text) {
                        blank_xmp(&mut text)?;
                        // 위치를 지운 XMP 는 압축 안 한 iTXt 로 (UTF-8 그대로)
                        let mut nd = keyword.clone();
                        nd.extend_from_slice(b"\0\0\0\0\0");
                        nd.extend_from_slice(&text);
                        let ty: &[u8; 4] = if &c.ty == b"tEXt" { b"tEXt" } else { b"iTXt" };
                        if ty == b"tEXt" {
                            let mut td = keyword.clone();
                            td.push(0);
                            td.extend_from_slice(&text);
                            put_chunk(&mut out, ty, &td);
                        } else {
                            put_chunk(&mut out, ty, &nd);
                        }
                        changed = true;
                        continue;
                    }
                }
            }
        }
        out.extend_from_slice(raw);
    }
    // IEND 뒤에 붙은 것은 그대로
    if let Some(last) = chunks.last() {
        out.extend_from_slice(&b[last.data.end + 4..]);
    }
    Ok(if changed { Some(out) } else { None })
}

// ───────────────────────── 공통 ─────────────────────────

fn memfind(h: &[u8], n: &[u8]) -> Option<usize> {
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    h.windows(n.len()).position(|w| w == n)
}

fn find_all(h: &[u8], n: &[u8]) -> Vec<usize> {
    let mut v = Vec::new();
    let mut i = 0;
    while let Some(k) = memfind(&h[i..], n) {
        v.push(i + k);
        i += k + 1;
        if v.len() > 100_000 {
            break;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xmp_blanking_keeps_xml_shape() {
        let mut x = br#"<x:xmpmeta><rdf:Description exif:GPSLatitude="37,30.1N" exif:DateTimeOriginal="2026" exif:GPSLongitude='127,1E'><exif:GPSAltitude>12/1</exif:GPSAltitude><exif:GPSVersionID/></rdf:Description></x:xmpmeta>"#.to_vec();
        let n = x.len();
        assert!(blank_xmp(&mut x).unwrap());
        assert_eq!(x.len(), n);
        let s = String::from_utf8(x.clone()).unwrap();
        assert!(!s.to_lowercase().contains("gps"), "{s}");
        assert!(s.contains(r#"exif:DateTimeOriginal="2026""#));
        assert!(s.contains("</rdf:Description></x:xmpmeta>"));
    }

    #[test]
    fn xmp_odd_shape_refuses() {
        let mut x = b"<a>text with exif:GPSLatitude inside</a>".to_vec();
        // 글 속 낱말 앞이 공백이지만 '=' 가 없으니 포기
        assert!(blank_xmp(&mut x).is_err());
    }

    #[test]
    fn not_photo_is_unsupported() {
        assert_eq!(strip_gps(b"RIFF\0\0\0\0WEBPVP8 "), Strip::Unsupported);
        assert_eq!(strip_gps(b""), Strip::Unsupported);
    }
}
