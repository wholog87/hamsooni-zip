//! 목차 ZIP 암호: 공개(목차는 그대로, 파일만 AES-256)와 비공개(안쪽 목차 ZIP을 바깥 AES-256 저장 항목으로 감쌈).

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{AesMode, CompressionMethod, ZipArchive, ZipWriter};

use super::{is_ai_index_name, json_str, INDEX_NAME};
use crate::compress::{CompressOptions, AI_MEMO_MAX};
use crate::error::Result;
use crate::secret::Secret;

/// 비공개 목차 ZIP의 바깥 저장 항목 이름 (안쪽 목차 ZIP 전체)
pub const HIDDEN_PAYLOAD_NAME: &str = "CONTENTS.zip";
/// 바깥에 암호 없이 두는 잠긴 목차 (해바라기씨 찾기가 잠김으로 표시, 옛 읽개는 새 칸을 무시)
pub const LOCKED_INDEX_JSON: &str = r#"{"format":"ai-zip-index","version":3,"locked":true}"#;

/// 안쪽 목차 ZIP을 `CONTENTS.zip` AES-256 저장 항목으로 감싸고, 맨 앞에 잠긴 목차를 둔다.
pub(crate) fn wrap_hidden(part: &Path, password: &Secret) -> Result<()> {
    let inner = sibling(part, "inner");
    std::fs::rename(part, &inner)?;
    let r = (|| -> Result<()> {
        let mut zw = ZipWriter::new(File::create(part)?);
        let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zw.start_file(INDEX_NAME, plain)?;
        zw.write_all(LOCKED_INDEX_JSON.as_bytes())?;
        let enc = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .with_aes_encryption_bytes(AesMode::Aes256, password.as_bytes());
        zw.start_file(HIDDEN_PAYLOAD_NAME, enc)?;
        let mut f = File::open(&inner)?;
        std::io::copy(&mut f, &mut zw)?;
        zw.finish()?;
        Ok(())
    })();
    restore_or_drop(part, &inner, r)
}

/// 암호 없는 목차 ZIP을, 목차는 그대로 두고 파일만 AES-256 으로 다시 담는다. 목차에서 SHA 는 뺀다.
pub(crate) fn rewrite_public(part: &Path, password: &Secret, opts: &CompressOptions) -> Result<()> {
    let inner = sibling(part, "pubsrc");
    std::fs::rename(part, &inner)?;
    let r = (|| -> Result<()> {
        let mut za = ZipArchive::new(File::open(&inner)?)?;
        let mut files: Vec<(String, bool, u64)> = Vec::new();
        let mut bytes = 0u64;
        for i in 0..za.len() {
            let f = za.by_index(i)?;
            let name = f.name()?.to_string();
            if is_ai_index_name(&name) {
                continue;
            }
            let dir = f.is_dir() || name.ends_with('/');
            let size = f.size();
            if !dir {
                bytes += size;
            }
            files.push((name, dir, size));
        }
        let memo: String = opts.ai_memo.chars().take(AI_MEMO_MAX).collect();
        let index = public_index(&files, bytes, &memo);
        let mut zw = ZipWriter::new(File::create(part)?);
        let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zw.start_file(INDEX_NAME, plain)?;
        zw.write_all(index.as_bytes())?;
        let enc = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .with_aes_encryption_bytes(AesMode::Aes256, password.as_bytes());
        let dir_opt = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, dir, _) in &files {
            if *dir {
                zw.add_directory(name, dir_opt)?;
                continue;
            }
            zw.start_file(name.as_str(), enc)?;
            std::io::copy(&mut za.by_name(name)?, &mut zw)?;
        }
        zw.finish()?;
        Ok(())
    })();
    restore_or_drop(part, &inner, r)
}

fn public_index(files: &[(String, bool, u64)], bytes: u64, memo: &str) -> String {
    let rows: Vec<&(String, bool, u64)> = files.iter().filter(|(_, d, _)| !*d).collect();
    let mut dirs: Vec<String> = rows.iter().map(|(n, _, _)| dir_of(n).to_string()).collect();
    dirs.sort();
    dirs.dedup();
    let n = rows.len();
    let d = dirs.len();
    let mut s = String::from("{\"format\":\"ai-zip-index\",\"version\":3,\"visibility\":\"public\",");
    if !memo.is_empty() {
        s.push_str(&format!("\"memo\":{},", json_str(memo)));
    }
    s.push_str(&format!(
        "\"complete\":true,\"dirs_here\":{d},\"dirs_total\":{d},\"rows_here\":{n},\"rows_step\":1,\"rows_total\":{n},\"kinds\":[\"file\"],\"full\":null,"
    ));
    s.push_str("\"summary\":{");
    s.push_str(&format!("\"files\":{n},\"dirs\":{d},\"size\":{bytes},\"packed\":0,"));
    s.push_str(&format!("\"kinds\":{{\"file\":{{\"files\":{n},\"size\":{bytes}}}}}"));
    s.push_str("},");
    s.push_str("\"dirs\":[");
    for (i, dir) in dirs.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let (cnt, sz) = rows
            .iter()
            .filter(|(name, _, _)| dir_of(name) == dir)
            .fold((0u64, 0u64), |a, (_, _, z)| (a.0 + 1, a.1 + z));
        s.push_str(&format!("[{},{cnt},{sz},0,0,[0]]", json_str(dir)));
    }
    s.push_str("],\"rows\":[");
    for (i, (name, _, size)) in rows.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let dir = dir_of(name);
        let di = dirs.iter().position(|x| x == dir).unwrap_or(0);
        let base = &name[dir.len()..];
        s.push_str(&format!("[{di},{},{size},0,0,0]", json_str(base)));
    }
    s.push_str("]}");
    s
}

fn dir_of(name: &str) -> &str {
    if name.ends_with('/') {
        return name;
    }
    name.rfind('/').map(|i| &name[..=i]).unwrap_or("")
}

fn sibling(part: &Path, tag: &str) -> std::path::PathBuf {
    let name = part.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "out".into());
    part.with_file_name(format!(".{name}.{tag}"))
}

fn restore_or_drop(part: &Path, inner: &Path, r: Result<()>) -> Result<()> {
    if r.is_ok() {
        let _ = std::fs::remove_file(inner);
        r
    } else {
        let _ = std::fs::remove_file(part);
        let _ = std::fs::rename(inner, part);
        r
    }
}

/// 바깥에 잠긴 목차가 있고 `CONTENTS.zip` 이 있는 비공개 목차 ZIP인가 (암호 없이 판단)
pub fn is_hidden_indexed(path: &Path) -> bool {
    let Ok(file) = File::open(path) else { return false };
    let Ok(mut za) = ZipArchive::new(file) else { return false };
    is_hidden_archive(&mut za)
}

fn is_hidden_archive<R: Read + std::io::Seek>(za: &mut ZipArchive<R>) -> bool {
    if za.len() < 2 {
        return false;
    }
    let Some(Ok(name)) = za.name_for_index(0) else { return false };
    if name != INDEX_NAME {
        return false;
    }
    if za.by_index_data(0).ok().is_some_and(|e| e.encrypted()) {
        return false;
    }
    let mut head = String::new();
    if za.by_index(0).and_then(|mut f| f.read_to_string(&mut head).map_err(zip::result::ZipError::from)).is_err() {
        return false;
    }
    if !head.contains("\"locked\":true") {
        return false;
    }
    (0..za.len()).any(|i| za.name_for_index(i).and_then(|r| r.ok()).as_deref() == Some(HIDDEN_PAYLOAD_NAME))
}

/// 비공개 목차 ZIP의 안쪽 목차 ZIP을, 바깥 저장 항목의 연속 구간에서 바로 풀어 읽는다.
/// 안쪽 전체를 메모리에 올리지 않고, 임시 파일도 만들지 않는다.
/// `verified` 는 이 열기에서 바깥 암호문 HMAC을 통과했다는 표시이며, 메모리에만 두고 디스크에는 쓰지 않는다.
#[derive(Clone)]
pub struct HiddenInner {
    path: std::path::PathBuf,
    key: [u8; 32],
    cipher_start: u64,
    inner_len: u64,
    verified: bool,
}

impl Drop for HiddenInner {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.key.zeroize();
    }
}

impl HiddenInner {
    /// 이 안쪽 ZIP을 처음부터 읽는 보기. 호출할 때마다 파일을 따로 연다.
    pub fn open_reader(&self) -> crate::error::Result<HiddenInnerReader> {
        if !self.verified {
            return Err(crate::error::Error::Format(
                crate::t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into(),
            ));
        }
        Ok(HiddenInnerReader {
            file: File::open(&self.path)?,
            key: self.key,
            cipher_start: self.cipher_start,
            inner_len: self.inner_len,
            pos: 0,
        })
    }

    pub fn inner_len(&self) -> u64 {
        self.inner_len
    }

    /// 이 열기에서 바깥 HMAC을 통과했으면 true.
    pub fn is_verified(&self) -> bool {
        self.verified
    }

    /// HMAC을 통과하지 못한 안쪽 ZIP도 읽는다. 살릴 항목을 찾을 때만 쓴다.
    pub fn open_reader_unverified(&self) -> crate::error::Result<HiddenInnerReader> {
        Ok(HiddenInnerReader {
            file: File::open(&self.path)?,
            key: self.key,
            cipher_start: self.cipher_start,
            inner_len: self.inner_len,
            pos: 0,
        })
    }
}

/// 안쪽 목차 ZIP의 임의 위치 읽기 (WinZip AES-256 CTR을 오프셋에서 다시 맞춤)
pub struct HiddenInnerReader {
    file: File,
    key: [u8; 32],
    cipher_start: u64,
    inner_len: u64,
    pos: u64,
}

impl Drop for HiddenInnerReader {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.key.zeroize();
    }
}

fn aes256_ctr_xor(key: &[u8; 32], offset: u64, buf: &mut [u8]) {
    use aes::cipher::{BlockCipherEncrypt, KeyInit};
    use aes::Aes256;
    let cipher = Aes256::new_from_slice(key).expect("AES-256 키");
    let mut block_i = offset / 16;
    let mut skip = (offset % 16) as usize;
    let mut i = 0;
    while i < buf.len() {
        let ctr = 1u128 + block_i as u128;
        let mut ks = aes::Block::from(ctr.to_le_bytes());
        cipher.encrypt_block(&mut ks);
        let n = (16 - skip).min(buf.len() - i);
        for j in 0..n {
            buf[i + j] ^= ks[skip + j];
        }
        i += n;
        skip = 0;
        block_i += 1;
    }
}

fn pbkdf2_hmac_sha1(password: &[u8], salt: &[u8], rounds: u32, out: &mut [u8]) {
    use hmac::{Hmac, KeyInit, Mac};
    use sha1::Sha1;
    type HmacSha1 = Hmac<Sha1>;
    let mut block = 1u32;
    let mut off = 0;
    while off < out.len() {
        let mut mac = HmacSha1::new_from_slice(password).expect("HMAC");
        mac.update(salt);
        mac.update(&block.to_be_bytes());
        let mut u = mac.finalize().into_bytes();
        let mut t = u;
        for _ in 1..rounds {
            let mut mac = HmacSha1::new_from_slice(password).expect("HMAC");
            mac.update(&u);
            u = mac.finalize().into_bytes();
            for (a, b) in t.iter_mut().zip(u.iter()) {
                *a ^= b;
            }
        }
        let n = (out.len() - off).min(t.len());
        out[off..off + n].copy_from_slice(&t[..n]);
        off += n;
        block += 1;
    }
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut d = 0u8;
    for (x, y) in a.iter().zip(b) {
        d |= x ^ y;
    }
    d == 0
}

/// 바깥 `CONTENTS.zip` 암호문 전체에 대해 WinZip AES HMAC-SHA1(앞 10바이트)을 흐르며 확인한다.
/// 고정 크기 버퍼만 쓰고, 임시 파일은 만들지 않는다. 잘리거나 값이 다르면 손상으로 거절한다.
fn verify_hidden_hmac(
    file: &mut File,
    hmac_key: &[u8; 32],
    cipher_start: u64,
    inner_len: u64,
    ctl: Option<&crate::model::Control>,
) -> crate::error::Result<()> {
    use crate::error::Error;
    use hmac::{Hmac, KeyInit, Mac};
    use sha1::Sha1;
    use std::io::SeekFrom;
    let damaged = || Error::Format(crate::t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into());
    type HmacSha1 = Hmac<Sha1>;
    let mut mac = HmacSha1::new_from_slice(hmac_key).expect("HMAC");
    file.seek(SeekFrom::Start(cipher_start)).map_err(|_| damaged())?;
    if let Some(c) = ctl {
        c.set_total(inner_len.max(1));
    }
    let mut buf = [0u8; 64 * 1024];
    let mut left = inner_len;
    while left > 0 {
        if let Some(c) = ctl {
            c.check()?;
        }
        let n = left.min(buf.len() as u64) as usize;
        if file.read_exact(&mut buf[..n]).is_err() {
            return Err(damaged());
        }
        mac.update(&buf[..n]);
        left -= n as u64;
        if let Some(c) = ctl {
            c.add_done(n as u64);
        }
    }
    let mut auth = [0u8; 10];
    if file.read_exact(&mut auth).is_err() {
        return Err(damaged());
    }
    let computed = mac.finalize().into_bytes();
    if !ct_eq(&computed[..10], &auth) {
        return Err(damaged());
    }
    Ok(())
}

/// 비공개 목차 ZIP의 안쪽을, 바깥 `CONTENTS.zip`(저장+AES-256)의 연속 구간에서 풀어 연다 (임시 파일·전체 적재 없음).
/// 처음 열 때 바깥 암호문 전체를 한 번 흘려 HMAC을 확인하고, 이 열기에서만 `verified` 를 기억한다.
pub fn open_hidden(path: &Path, password: &Secret) -> crate::error::Result<HiddenInner> {
    open_hidden_with(path, password, None)
}

/// `open_hidden` 과 같고, 진행·취소를 `ctl` 로 알린다.
pub fn open_hidden_with(
    path: &Path,
    password: &Secret,
    ctl: Option<&crate::model::Control>,
) -> crate::error::Result<HiddenInner> {
    use crate::error::Error;
    let damaged = || Error::Format(crate::t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into());
    let mut za = ZipArchive::new(File::open(path)?)?;
    if !is_hidden_archive(&mut za) {
        return Err(damaged());
    }
    let idx = (0..za.len())
        .find(|&i| za.name_for_index(i).and_then(|r| r.ok()).as_deref() == Some(HIDDEN_PAYLOAD_NAME))
        .ok_or_else(damaged)?;
    let raw = za.by_index_raw(idx)?;
    if raw.compression() != CompressionMethod::Stored {
        return Err(damaged());
    }
    let data_start = raw.data_start().ok_or_else(damaged)?;
    let compressed = raw.compressed_size();
    drop(raw);
    drop(za);
    open_hidden_at(path, data_start, compressed, password, true, ctl)
}

/// `CONTENTS.zip` 저장 구간의 위치만 알면, 끝 목록이 없어도 안쪽을 연다.
/// `verify_hmac` 이 false 이면 바깥 검사값을 건너뛰고 `verified` 를 켜지 않는다 (살림 전용).
pub fn open_hidden_at(
    path: &Path,
    data_start: u64,
    compressed: u64,
    password: &Secret,
    verify_hmac: bool,
    ctl: Option<&crate::model::Control>,
) -> crate::error::Result<HiddenInner> {
    use crate::error::Error;
    use std::io::SeekFrom;
    use zeroize::Zeroize;
    let damaged = || Error::Format(crate::t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into());
    const SALT: usize = 16;
    const VERIFY: usize = 2;
    const AUTH: usize = 10;
    const META: u64 = (SALT + VERIFY + AUTH) as u64;
    if compressed < META {
        return Err(damaged());
    }
    let inner_len = compressed - META;
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(data_start))?;
    let mut head = [0u8; SALT + VERIFY];
    file.read_exact(&mut head).map_err(|_| damaged())?;
    let salt = &head[..SALT];
    let verify = &head[SALT..];
    let mut derived = [0u8; 32 + 32 + 2];
    pbkdf2_hmac_sha1(password.as_bytes(), salt, 1000, &mut derived);
    let mut key = [0u8; 32];
    key.copy_from_slice(&derived[..32]);
    let mut hmac_key = [0u8; 32];
    hmac_key.copy_from_slice(&derived[32..64]);
    let ok = ct_eq(&derived[64..], verify);
    derived.zeroize();
    if !ok {
        key.zeroize();
        hmac_key.zeroize();
        return Err(Error::WrongPassword);
    }
    let cipher_start = data_start + (SALT + VERIFY) as u64;
    if verify_hmac {
        let hmac_res = verify_hidden_hmac(&mut file, &hmac_key, cipher_start, inner_len, ctl);
        hmac_key.zeroize();
        hmac_res?;
    } else {
        hmac_key.zeroize();
    }
    let inner = HiddenInner {
        path: path.to_path_buf(),
        key,
        cipher_start,
        inner_len,
        verified: verify_hmac,
    };
    if verify_hmac {
        let mut r = inner.open_reader()?;
        let mut magic = [0u8; 4];
        r.read_exact(&mut magic).map_err(|_| damaged())?;
        if magic != [0x50, 0x4b, 0x03, 0x04] {
            return Err(Error::WrongPassword);
        }
    }
    Ok(inner)
}

impl Read for HiddenInnerReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let remain = self.inner_len.saturating_sub(self.pos);
        if remain == 0 || buf.is_empty() {
            return Ok(0);
        }
        let n = (buf.len() as u64).min(remain) as usize;
        self.file.seek(std::io::SeekFrom::Start(self.cipher_start + self.pos))?;
        let n = self.file.read(&mut buf[..n])?;
        aes256_ctr_xor(&self.key, self.pos, &mut buf[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl std::io::Seek for HiddenInnerReader {
    fn seek(&mut self, from: std::io::SeekFrom) -> std::io::Result<u64> {
        let next = match from {
            std::io::SeekFrom::Start(o) => o as i128,
            std::io::SeekFrom::Current(d) => self.pos as i128 + d as i128,
            std::io::SeekFrom::End(d) => self.inner_len as i128 + d as i128,
        };
        if next < 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "음수 위치"));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}
