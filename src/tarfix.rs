//! tar 머리말 고치기: `tar` 크레이트가 거부하는 옛 tar 의 흔한 모양을 읽기 전에 다듬는다.
//! - 빈 숫자 칸(크기·시각·권한이 공백/NUL 만, GNU 볼륨 이름 등) → 0
//! - Solaris 의 'X' 확장 머리말 → pax 'x' 와 같은 뜻이라 'x' 로
//! - GNU 긴 이름('L'/'K')이 연달아 두 번 오면 앞의 것은 버림 (GNU tar 처럼 마지막 것을 씀)
//!   머리말 검사값이 원래 맞을 때만 고치고 다시 계산한다 (망가진 머리말을 '맞게' 만들지 않음).
//!   데이터는 그대로 흘려보내며, 크기를 읽을 수 없는 머리말은 손대지 않는다 (그다음은 tar 크레이트가 판단).

use std::io::{self, Read};

const BLOCK: usize = 512;
/// 긴 이름 하나의 최대 크기 (이보다 크면 붙잡지 않고 그대로 흘려보냄)
const MAX_LONGNAME: u64 = 1 << 20;

pub struct TarFix<R> {
    inner: R,
    out: Vec<u8>,
    out_pos: usize,
    /// 그대로 흘려보낼 남은 바이트 (데이터 + 채움)
    pass: u64,
    /// 옛 GNU 성긴 파일('S')의 확장 블록이 더 남았는지, 그다음에 흘려보낼 데이터 크기
    sparse_ext: bool,
    after_ext: u64,
    /// 붙잡아 둔 긴 이름 ('L' 또는 'K', 머리말+데이터)
    held: Vec<(u8, Vec<u8>)>,
    eof: bool,
}

impl<R: Read> TarFix<R> {
    pub fn new(inner: R) -> Self {
        TarFix { inner, out: Vec::new(), out_pos: 0, pass: 0, sparse_ext: false, after_ext: 0, held: Vec::new(), eof: false }
    }

    pub(crate) fn inner_mut(&mut self) -> &mut R {
        &mut self.inner
    }

    fn read_block(&mut self) -> io::Result<Option<[u8; BLOCK]>> {
        let mut b = [0u8; BLOCK];
        let mut got = 0;
        while got < BLOCK {
            let n = self.inner.read(&mut b[got..])?;
            if n == 0 {
                break;
            }
            got += n;
        }
        if got == 0 {
            return Ok(None);
        }
        if got < BLOCK {
            // 잘린 마지막 블록: 있는 만큼만 내보낸다 (tar 크레이트가 잘림으로 판단)
            self.out.extend_from_slice(&b[..got]);
            self.eof = true;
            return Ok(None);
        }
        Ok(Some(b))
    }

    fn flush_held(&mut self) {
        for (_, v) in self.held.drain(..) {
            self.out.extend_from_slice(&v);
        }
    }

    /// 다음 머리말 하나를 처리해 self.out 에 내보낼 것을 채운다
    fn next_header(&mut self) -> io::Result<()> {
        let Some(mut b) = self.read_block()? else {
            self.flush_held();
            self.eof = true;
            return Ok(());
        };
        if self.sparse_ext {
            self.sparse_ext = b[504] != 0;
            if !self.sparse_ext {
                self.pass = round(self.after_ext);
            }
            self.out.extend_from_slice(&b);
            return Ok(());
        }
        if b.iter().all(|&x| x == 0) {
            self.flush_held();
            self.out.extend_from_slice(&b);
            return Ok(());
        }
        let ck_ok = checksum_ok(&b);
        let mut changed = false;
        if ck_ok {
            // 빈 숫자 칸 → 0 (mode, uid, gid, size, mtime)
            for (o, l) in [(100, 8), (108, 8), (116, 8), (124, 12), (136, 12)] {
                let f = &b[o..o + l];
                // 앞 공백 다음이 NUL 이면 (libarchive·7-Zip 처럼) 값이 없는 칸 = 0. 뒤에 남은 글자는 쓰레기로 본다
                if f[0] & 0x80 == 0 && f.iter().find(|&&c| c != b' ').is_none_or(|&c| c == 0) {
                    b[o..o + l - 1].fill(b'0');
                    b[o + l - 1] = 0;
                    changed = true;
                }
            }
            if b[156] == b'X' {
                b[156] = b'x';
                changed = true;
            }
            if changed {
                set_checksum(&mut b);
            }
        }
        let size = parse_size(&b[124..136]);
        let tf = b[156];
        if ck_ok && matches!(tf, b'L' | b'K') {
            if let Some(sz) = size.filter(|&s| s <= MAX_LONGNAME) {
                let mut v = b.to_vec();
                let mut left = round(sz);
                let mut buf = [0u8; 8192];
                while left > 0 {
                    let want = left.min(buf.len() as u64) as usize;
                    let n = self.inner.read(&mut buf[..want])?;
                    if n == 0 {
                        break;
                    }
                    v.extend_from_slice(&buf[..n]);
                    left -= n as u64;
                }
                // 같은 종류의 긴 이름이 이미 있으면 앞의 것을 버림 (redundant L)
                self.held.retain(|(t, _)| *t != tf);
                self.held.push((tf, v));
                return Ok(());
            }
        }
        self.flush_held();
        self.out.extend_from_slice(&b);
        let sz = size.unwrap_or(0);
        if tf == b'S' && b[482] != 0 {
            self.sparse_ext = true;
            self.after_ext = sz;
        } else {
            self.pass = round(sz);
        }
        Ok(())
    }
}

fn round(n: u64) -> u64 {
    n.div_ceil(BLOCK as u64).saturating_mul(BLOCK as u64)
}

/// 크기 칸: 8진수(공백·NUL 허용) 또는 base-256(양수만)
fn parse_size(f: &[u8]) -> Option<u64> {
    if f[0] & 0x80 != 0 {
        if f[0] & 0x40 != 0 {
            return None; // 음수 크기
        }
        let mut v: u64 = (f[0] & 0x3f) as u64;
        for &c in &f[1..] {
            v = v.checked_mul(256)?.checked_add(c as u64)?;
        }
        return Some(v);
    }
    let s: Vec<u8> = f.iter().copied().filter(|&c| c != 0 && c != b' ').collect();
    if s.is_empty() {
        return Some(0);
    }
    let mut v: u64 = 0;
    for c in s {
        if !(b'0'..=b'7').contains(&c) {
            return None;
        }
        v = v.checked_mul(8)?.checked_add((c - b'0') as u64)?;
    }
    Some(v)
}

fn checksum_ok(b: &[u8; BLOCK]) -> bool {
    let Some(want) = parse_size(&b[148..156]) else { return false };
    let mut u: u64 = 0;
    let mut s: i64 = 0;
    for (i, &c) in b.iter().enumerate() {
        let c = if (148..156).contains(&i) { b' ' } else { c };
        u += c as u64;
        s += c as i8 as i64;
    }
    want == u || want as i64 == s
}

fn set_checksum(b: &mut [u8; BLOCK]) {
    b[148..156].fill(b' ');
    let sum: u32 = b.iter().map(|&c| c as u32).sum();
    let s = format!("{sum:06o}\0 ");
    b[148..156].copy_from_slice(s.as_bytes());
}

impl<R: Read> Read for TarFix<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.out_pos < self.out.len() {
                let n = (self.out.len() - self.out_pos).min(buf.len());
                buf[..n].copy_from_slice(&self.out[self.out_pos..self.out_pos + n]);
                self.out_pos += n;
                if self.out_pos == self.out.len() {
                    self.out.clear();
                    self.out_pos = 0;
                }
                return Ok(n);
            }
            if self.pass > 0 {
                let want = (self.pass.min(buf.len() as u64)) as usize;
                let n = self.inner.read(&mut buf[..want])?;
                if n == 0 {
                    self.pass = 0;
                    self.eof = true;
                    return Ok(0);
                }
                self.pass -= n as u64;
                return Ok(n);
            }
            if self.eof {
                return Ok(0);
            }
            self.next_header()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hdr(name: &str, tf: u8, size: Option<u64>) -> [u8; BLOCK] {
        let mut b = [0u8; BLOCK];
        b[..name.len()].copy_from_slice(name.as_bytes());
        b[100..108].copy_from_slice(b"0000644\0");
        if let Some(s) = size {
            b[124..136].copy_from_slice(format!("{s:011o}\0").as_bytes());
        }
        b[136..148].copy_from_slice(b"14000000000\0");
        b[156] = tf;
        b[257..263].copy_from_slice(b"ustar\0");
        b[263..265].copy_from_slice(b"00");
        set_checksum(&mut b);
        b
    }

    fn names(data: &[u8]) -> Vec<(String, u64)> {
        let mut ar = tar::Archive::new(TarFix::new(data));
        ar.entries()
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (String::from_utf8_lossy(&e.path_bytes()).into_owned(), e.size())
            })
            .collect()
    }

    #[test]
    fn empty_size_field_is_zero_and_x_becomes_pax() {
        let mut t = Vec::new();
        t.extend_from_slice(&hdr("label", b'V', None));
        // Solaris 'X': path=real.txt
        let rec = "17 path=real.txt\n";
        t.extend_from_slice(&hdr("/tmp/PaxHeaders.1/x", b'X', Some(rec.len() as u64)));
        let mut d = rec.as_bytes().to_vec();
        d.resize(BLOCK, 0);
        t.extend_from_slice(&d);
        t.extend_from_slice(&hdr("x", b'0', Some(3)));
        let mut d = b"abc".to_vec();
        d.resize(BLOCK, 0);
        t.extend_from_slice(&d);
        t.extend_from_slice(&[0u8; 1024]);
        let n = names(&t);
        assert_eq!(n, vec![("label".to_string(), 0), ("real.txt".to_string(), 3)]);
    }

    #[test]
    fn redundant_long_name_keeps_last() {
        let mut t = Vec::new();
        for nm in ["first-long-name", "second-long-name"] {
            t.extend_from_slice(&hdr("././@LongLink", b'L', Some(nm.len() as u64 + 1)));
            let mut d = nm.as_bytes().to_vec();
            d.push(0);
            d.resize(BLOCK, 0);
            t.extend_from_slice(&d);
        }
        t.extend_from_slice(&hdr("short", b'0', Some(0)));
        t.extend_from_slice(&[0u8; 1024]);
        assert_eq!(names(&t), vec![("second-long-name".to_string(), 0)]);
    }

    #[test]
    fn bad_checksum_is_not_fixed() {
        let mut b = hdr("label", b'V', None);
        b[148] = b'7'; // 검사값 틀리게
        let mut t = b.to_vec();
        t.extend_from_slice(&[0u8; 1024]);
        let mut ar = tar::Archive::new(TarFix::new(&t[..]));
        assert!(ar.entries().unwrap().next().unwrap().is_err());
    }
}
