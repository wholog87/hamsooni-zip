//! PKWARE 강력 암호화(SES) ZIP 항목 풀기 — 암호(암호) 방식 + AES-128/192/256 만.
//!

//! 계산은 PKWARE APPNOTE 6.3.x §7.2 와 7-Zip `CPP/7zip/Crypto/ZipStrong.cpp`(우리 exe 에 이미 들어 있는 7-Zip 26.06)와 같다.
//! 암호 바이트 → SHA-1 → `derive_key`(윈도우 CryptDeriveKey 와 같음) = 주 키 → 무작위 값(ERD)을 풀어 PKCS#7 확인 →
//! SHA-1(IV ‖ 무작위 값) → `derive_key` = 파일 키 → 확인 값(VData)의 CRC32 가 맞으면 암호가 맞음.
//! 데이터는 같은 파일 키·같은 CBC 사슬로 이어서 풀고, 마지막 블록의 PKCS#7 채움을 떼어 낸다.
//!

//! 지원하지 않는 것(7-Zip 도 못 품): 3DES·RC2·RC4 같은 옛 알고리즘(공개 시험 자료·참조 구현이 없음)
//! 인증서(공개 키) 방식(받는 사람의 개인 키가 있어야 함), 가운데 목록까지 암호화된 ZIP(zip 목록 자체를 못 읽음).
//! 암호는 이 모듈 밖으로 나가지 않고, 만든 키는 버릴 때 지운다(로그에 남기지 않음).

use aes::cipher::{BlockCipherDecrypt, KeyInit};
use sha1::{Digest, Sha1};
use std::io::{self, Read};
use zeroize::Zeroize;

/// 인증서(공개 키) 방식 표시 — 화면에서는 번역된 「인증서 방식」으로 바꿔 보여 줌
pub const CERT: &str = "cert";

pub const ALG_AES128: u16 = 0x660E;
pub const ALG_AES192: u16 = 0x660F;
pub const ALG_AES256: u16 = 0x6610;

/// 왜 못 푸는지
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SesError {
    /// 우리가 모르는 알고리즘·방식 (사람이 읽을 이름)
    Unsupported(&'static str),
    WrongPassword,
    /// 머리말이 잘리거나 값이 말이 안 됨
    Corrupt,
}

/// 알고리즘 번호 → 이름 (APPNOTE 7.2.3.2)
pub fn alg_name(id: u16) -> &'static str {
    match id {
        0x6601 => "DES",
        0x6602 => "RC2",
        0x6603 => "3DES-168",
        0x6609 => "3DES-112",
        ALG_AES128 => "AES-128",
        ALG_AES192 => "AES-192",
        ALG_AES256 => "AES-256",
        0x6702 => "RC2",
        0x6720 => "Blowfish",
        0x6721 => "Twofish",
        0x6801 => "RC4",
        _ => "?",
    }
}

/// 파일 데이터 앞에 붙은 「풀기 머리말」(Decryption Header)
pub struct Header {
    iv: [u8; 16],
    /// SHA-1 에 넣는 IV 길이 (IV 가 없으면 CRC32 4 + 크기 8 = 12)
    iv_hash_len: usize,
    key_len: usize,
    erd: Vec<u8>,
    valid: Vec<u8>,
    /// 머리말 전체 길이 (IV 길이 칸부터 확인 값 끝까지)
    pub len: u64,
}

fn u16le(b: &[u8], i: usize) -> Option<u16> {
    b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]))
}

/// 윈도우 CryptDeriveKey(SHA-1, AES) 와 같은 키 늘리기: 0x36 · 0x5C 로 채운 64 바이트에 해시를 XOR 해 각각 SHA-1
fn derive_key(digest: &[u8]) -> [u8; 40] {
    let mut out = [0u8; 40];
    for (k, c) in [0x36u8, 0x5C].into_iter().enumerate() {
        let mut buf = [c; 64];
        for (b, d) in buf.iter_mut().zip(digest) {
            *b ^= d;
        }
        out[k * 20..k * 20 + 20].copy_from_slice(&Sha1::digest(buf));
        buf.zeroize();
    }
    out
}

/// 머리말 읽기. `crc`·`size` 는 가운데 목록의 값 (IV 가 없을 때 IV 를 만드는 데 씀)
pub fn read_header(r: &mut dyn Read, crc: u32, size: u64) -> Result<Header, SesError> {
    let rd = |r: &mut dyn Read, n: usize| -> Result<Vec<u8>, SesError> {
        let mut v = vec![0u8; n];
        r.read_exact(&mut v).map_err(|_| SesError::Corrupt)?;
        Ok(v)
    };
    let ivs = u16le(&rd(r, 2)?, 0).unwrap_or(0) as usize;
    let mut iv = [0u8; 16];
    let iv_hash_len = match ivs {
        0 => {
            iv[..4].copy_from_slice(&crc.to_le_bytes());
            iv[4..12].copy_from_slice(&size.to_le_bytes());
            12
        }
        16 => {
            iv.copy_from_slice(&rd(r, 16)?);
            16
        }
        // 8 바이트 IV 는 3DES·RC2 용 — 그 알고리즘은 지원하지 않음
        8 => return Err(SesError::Unsupported("3DES/RC2")),
        _ => return Err(SesError::Corrupt),
    };
    let b4 = rd(r, 4)?;
    let rem = u32::from_le_bytes([b4[0], b4[1], b4[2], b4[3]]) as usize;
    if !(16..=1 << 18).contains(&rem) {
        return Err(SesError::Corrupt);
    }
    let p = rd(r, rem)?;
    let g = |i| u16le(&p, i).ok_or(SesError::Corrupt);
    if g(0)? != 3 {
        return Err(SesError::Corrupt);
    }
    let alg = g(2)?;
    let bits = g(4)? as usize;
    let flags = g(6)?;
    let key_len = match alg {
        ALG_AES128 => 16,
        ALG_AES192 => 24,
        ALG_AES256 => 32,
        other => return Err(SesError::Unsupported(alg_name(other))),
    };
    if bits != key_len * 8 {
        return Err(SesError::Corrupt);
    }
    if flags & 2 != 0 {
        return Err(SesError::Unsupported(CERT));
    }
    if flags & 0x4000 != 0 {
        return Err(SesError::Unsupported("3DES"));
    }
    if flags & 1 == 0 {
        return Err(SesError::Corrupt);
    }
    let rds = g(8)? as usize;
    if rds < 16 || !rds.is_multiple_of(16) || 10 + rds + 6 > rem {
        return Err(SesError::Corrupt);
    }
    let erd = p[10..10 + rds].to_vec();
    let q = 10 + rds;
    if p[q..q + 4] != [0, 0, 0, 0] {
        // 받는 사람 수가 0 이 아님 = 인증서 방식
        return Err(SesError::Unsupported(CERT));
    }
    let vs = g(q + 4)? as usize;
    let vo = q + 6;
    if vs < 16 || !vs.is_multiple_of(16) || vo + vs != rem {
        return Err(SesError::Corrupt);
    }
    Ok(Header { iv, iv_hash_len, key_len, erd, valid: p[vo..].to_vec(), len: (2 + if ivs == 0 { 0 } else { 16 } + 4 + rem) as u64 })
}

pub(crate) enum AesAny {
    A128(aes::Aes128),
    A192(aes::Aes192),
    A256(aes::Aes256),
}

impl AesAny {
    pub(crate) fn new(key: &[u8]) -> Self {
        match key.len() {
            16 => AesAny::A128(aes::Aes128::new_from_slice(key).expect("16")),
            24 => AesAny::A192(aes::Aes192::new_from_slice(key).expect("24")),
            _ => AesAny::A256(aes::Aes256::new_from_slice(&key[..32]).expect("32")),
        }
    }
    pub(crate) fn dec(&self, b: &mut aes::Block) {
        match self {
            AesAny::A128(c) => c.decrypt_block(b),
            AesAny::A192(c) => c.decrypt_block(b),
            AesAny::A256(c) => c.decrypt_block(b),
        }
    }
}

/// AES-CBC 풀기 (사슬 값을 이어 감)
pub struct Cbc {
    aes: AesAny,
    prev: [u8; 16],
}

impl Cbc {
    pub(crate) fn new(key: &[u8], iv: &[u8; 16]) -> Self {
        Cbc { aes: AesAny::new(key), prev: *iv }
    }
    /// `data` 길이는 16 의 배수
    pub(crate) fn decrypt(&mut self, data: &mut [u8]) {
        #[allow(clippy::chunks_exact_to_as_chunks)]
        for ch in data.chunks_exact_mut(16) {
            let mut c = [0u8; 16];
            c.copy_from_slice(ch);
            let mut b = aes::Block::from(c);
            self.aes.dec(&mut b);
            for i in 0..16 {
                ch[i] = b[i] ^ self.prev[i];
            }
            self.prev = c;
        }
    }
}

impl Drop for Cbc {
    fn drop(&mut self) {
        self.prev.zeroize();
    }
}

fn pkcs7_ok(block_end: &[u8]) -> Option<usize> {
    let n = *block_end.last()? as usize;
    (1..=16).contains(&n).then_some(())?;
    block_end[block_end.len() - n..].iter().all(|&b| b as usize == n).then_some(n)
}

impl Header {
    /// 암호 확인. 맞으면 데이터를 풀 준비가 된 CBC (확인 값까지 사슬을 이어 둠)
    pub fn unlock(&self, password: &[u8]) -> Result<Cbc, SesError> {
        let mut pd = Sha1::digest(password);
        let mut master = derive_key(&pd);
        pd.zeroize();
        let mut rd = self.erd.clone();
        Cbc::new(&master[..self.key_len], &self.iv).decrypt(&mut rd);
        master.zeroize();
        // 무작위 값 끝의 채움이 정확히 16 바이트 × 0x10 이 아니면 암호가 틀림 (7-Zip 과 같음)
        let n = rd.len() - 16;
        if rd[n..].iter().any(|&b| b != 16) {
            rd.zeroize();
            return Err(SesError::WrongPassword);
        }
        let mut h = Sha1::new();
        h.update(&self.iv[..self.iv_hash_len]);
        h.update(&rd[..n]);
        rd.zeroize();
        let mut fd = h.finalize();
        let mut fkey = derive_key(&fd);
        fd.zeroize();
        let mut cbc = Cbc::new(&fkey[..self.key_len], &self.iv);
        fkey.zeroize();
        let mut v = self.valid.clone();
        cbc.decrypt(&mut v);
        let k = v.len() - 4;
        let ok = u32::from_le_bytes([v[k], v[k + 1], v[k + 2], v[k + 3]]) == crc32fast::hash(&v[..k]);
        v.zeroize();
        if ok { Ok(cbc) } else { Err(SesError::WrongPassword) }
    }
}

/// 암호문 `len` 바이트를 풀어 주는 읽기. 마지막 블록의 PKCS#7 채움은 떼고, 채움이 틀리면 손상(InvalidData)
pub struct Reader<R: Read> {
    inner: R,
    cbc: Cbc,
    left: u64,
    buf: Vec<u8>,
    pos: usize,
    end: usize,
}

impl<R: Read> Reader<R> {
    pub fn new(inner: R, cbc: Cbc, len: u64) -> io::Result<Self> {
        if len < 16 || !len.is_multiple_of(16) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "SES data length"));
        }
        Ok(Reader { inner, cbc, left: len, buf: vec![0u8; 64 * 1024], pos: 0, end: 0 })
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.pos == self.end {
            if self.left == 0 {
                return Ok(0);
            }
            let want = (self.buf.len() as u64).min(self.left) as usize;
            self.inner.read_exact(&mut self.buf[..want])?;
            self.left -= want as u64;
            self.cbc.decrypt(&mut self.buf[..want]);
            self.pos = 0;
            self.end = want;
            if self.left == 0 {
                let pad = pkcs7_ok(&self.buf[..want]).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "SES padding"))?;
                self.end -= pad;
            }
        }
        let n = out.len().min(self.end - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl<R: Read> Drop for Reader<R> {
    fn drop(&mut self) {
        self.buf.zeroize();
    }
}

/// 압축 해제는 zip 크레이트에 맡기려고, 풀린 데이터 앞에 붙일 「암호 없는」 로컬 머리말을 만든다.
/// 크기·CRC 는 `ZipReadOptions` 로 덮어쓰므로 0 으로 두고 데이터 설명자 비트(3)를 켠다.
/// 비트 1·2 (LZMA 끝 표시·Implode 설정)는 그대로 옮긴다.
pub fn plain_local_header(method: u16, flags: u16) -> Vec<u8> {
    let mut h = Vec::with_capacity(31);
    h.extend_from_slice(b"PK\x03\x04");
    h.extend_from_slice(&20u16.to_le_bytes());
    h.extend_from_slice(&((flags & 0x0006) | 0x0008).to_le_bytes());
    h.extend_from_slice(&method.to_le_bytes());
    h.extend_from_slice(&[0u8; 4]); // 시각
    h.extend_from_slice(&[0u8; 12]); // CRC·크기 (덮어씀)
    h.extend_from_slice(&1u16.to_le_bytes()); // 이름 길이
    h.extend_from_slice(&0u16.to_le_bytes());
    h.push(b'x');
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_key_matches_cryptderivekey_shape() {
        // 0x36 쪽은 HMAC 의 안쪽 패드와 같은 모양: SHA1((0x36^h)‖0x36…)
        let h = Sha1::digest(b"12345678");
        let k = derive_key(&h);
        let mut b = [0x36u8; 64];
        for i in 0..20 {
            b[i] ^= h[i];
        }
        assert_eq!(&k[..20], Sha1::digest(b).as_slice());
    }

    #[test]
    fn pkcs7() {
        let mut b = [7u8; 16];
        b[15] = 3;
        b[14] = 3;
        b[13] = 3;
        assert_eq!(pkcs7_ok(&b), Some(3));
        b[13] = 4;
        assert_eq!(pkcs7_ok(&b), None);
        assert_eq!(pkcs7_ok(&[0u8; 16]), None);
        assert_eq!(pkcs7_ok(&[16u8; 16]), Some(16));
    }

    #[test]
    fn short_or_odd_header_is_corrupt_not_panic() {
        for n in 0..40usize {
            let v: Vec<u8> = (0..n as u8).collect();
            let _ = read_header(&mut &v[..], 0, 0);
        }
        let bad = [16u8, 0];
        assert_eq!(read_header(&mut &bad[..], 0, 0).err(), Some(SesError::Corrupt));
    }
}
