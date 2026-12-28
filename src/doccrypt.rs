//! 암호가 걸린 OOXML(docx·xlsx·pptx) 풀기. MS-OFFCRYPTO 의 Agile(4.4)과 표준(2.x/3.x/4.2) 암호화, 암호 방식만.
//! 모든 계산은 메모리 안에서 하고, 암호·키·풀린 데이터는 다 쓰면 0 으로 덮는다. 파일을 만들지 않고 통신하지 않는다.
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha384, Sha512};
use zeroize::Zeroizing;

use crate::error::{Error, Result};
use crate::t;
use crate::zipstrong::{AesAny, Cbc};

const SEGMENT: usize = 4096;
const MAX_SPIN: u32 = 10_000_000;
const BLOCK_VERIFIER_INPUT: [u8; 8] = [0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79];
const BLOCK_VERIFIER_VALUE: [u8; 8] = [0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e];
const BLOCK_KEY: [u8; 8] = [0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6];

fn bad() -> Error {
    Error::Format(t!("암호화된 문서의 머리말을 읽지 못했어요").into())
}

fn unsupported() -> Error {
    Error::Unsupported(t!("이 암호 방식은 지원하지 않아요. 암호로 잠긴 Office 2007 이후 문서만 풀어요").into())
}

/// `info` = EncryptionInfo 스트림, `package` = EncryptedPackage 스트림. 풀린 ZIP 바이트를 돌려준다.
pub fn decrypt_ooxml(info: &[u8], package: &[u8], password: &str) -> Result<Zeroizing<Vec<u8>>> {
    if info.len() < 8 || package.len() < 8 {
        return Err(bad());
    }
    let major = u16::from_le_bytes([info[0], info[1]]);
    let minor = u16::from_le_bytes([info[2], info[3]]);
    let pw: Zeroizing<Vec<u8>> = Zeroizing::new(password.encode_utf16().flat_map(u16::to_le_bytes).collect());
    match (major, minor) {
        (4, 4) => agile(&info[8..], package, &pw),
        (2..=4, 2) => standard(&info[4..], package, &pw),
        _ => Err(unsupported()),
    }
}

fn rd32(b: &[u8], o: usize) -> Result<u32> {
    b.get(o..o + 4).map(|x| crate::le::u32(x, 0)).ok_or_else(bad)
}

fn plain_size(package: &[u8]) -> usize {
    crate::le::u64(package, 0).min(usize::MAX as u64) as usize
}

fn aes_key(key: &[u8]) -> Result<AesAny> {
    if matches!(key.len(), 16 | 24 | 32) {
        Ok(AesAny::new(key))
    } else {
        Err(unsupported())
    }
}

fn ecb(key: &[u8], data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let a = aes_key(key)?;
    let mut out = Zeroizing::new(data[..data.len() / 16 * 16].to_vec());
    #[allow(clippy::chunks_exact_to_as_chunks)]
    for ch in out.chunks_exact_mut(16) {
        let mut b = aes::Block::try_from(&*ch).map_err(|_| bad())?;
        a.dec(&mut b);
        ch.copy_from_slice(&b);
    }
    Ok(out)
}

fn cbc(key: &[u8], iv: &[u8], data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    aes_key(key)?;
    let mut ivb = [0u8; 16];
    let n = iv.len().min(16);
    ivb[..n].copy_from_slice(&iv[..n]);
    let mut out = Zeroizing::new(data[..data.len() / 16 * 16].to_vec());
    Cbc::new(key, &ivb).decrypt(&mut out);
    Ok(out)
}

fn standard(info: &[u8], package: &[u8], pw: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let flags = rd32(info, 0)?;
    let hsize = rd32(info, 4)? as usize;
    if !(32..=4096).contains(&hsize) || flags & 0x24 != 0x24 {
        return Err(unsupported());
    }
    let h = info.get(8..8 + hsize).ok_or_else(bad)?;
    let alg = rd32(h, 8)?;
    let hash_alg = rd32(h, 12)?;
    let key_bits = rd32(h, 16)? as usize;
    if !matches!(alg, 0x660E..=0x6610) || !matches!(hash_alg, 0 | 0x8004) || !matches!(key_bits, 128 | 192 | 256) {
        return Err(unsupported());
    }
    let v = &info[8 + hsize..];
    if rd32(v, 0)? != 16 {
        return Err(unsupported());
    }
    let salt = v.get(4..20).ok_or_else(bad)?;
    let enc_ver = v.get(20..36).ok_or_else(bad)?;
    let hash_size = rd32(v, 36)? as usize;
    let enc_hash = v.get(40..72).ok_or_else(bad)?;
    if hash_size != 20 {
        return Err(unsupported());
    }

    let mut x = Zeroizing::new(sha1(&[salt, pw]));
    for i in 0..50_000u32 {
        *x = sha1(&[&i.to_le_bytes(), &*x]);
    }
    let fin = Zeroizing::new(sha1(&[&*x, &0u32.to_le_bytes()]));
    let (mut b1, mut b2) = (Zeroizing::new([0x36u8; 64]), Zeroizing::new([0x5cu8; 64]));
    for i in 0..20 {
        b1[i] ^= fin[i];
        b2[i] ^= fin[i];
    }
    let mut key = Zeroizing::new(sha1(&[&*b1]));
    key.extend_from_slice(&sha1(&[&*b2]));
    let key = &key[..key_bits / 8];

    let ver = ecb(key, enc_ver)?;
    let ver_hash = ecb(key, enc_hash)?;
    if sha1(&[&ver]) != ver_hash[..20] {
        return Err(Error::WrongPassword);
    }
    let mut out = ecb(key, &package[8..])?;
    out.truncate(plain_size(package));
    Ok(out)
}

fn sha1(parts: &[&[u8]]) -> Vec<u8> {
    let mut h = Sha1::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().to_vec()
}

#[derive(Clone, Copy)]
enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    fn from_name(s: &str) -> Option<Hash> {
        match s {
            "SHA1" => Some(Hash::Sha1),
            "SHA256" => Some(Hash::Sha256),
            "SHA384" => Some(Hash::Sha384),
            "SHA512" => Some(Hash::Sha512),
            _ => None,
        }
    }
    fn digest(self, parts: &[&[u8]]) -> Zeroizing<Vec<u8>> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut h = D::new();
            for p in parts {
                h.update(p);
            }
            h.finalize().to_vec()
        }
        Zeroizing::new(match self {
            Hash::Sha1 => run::<Sha1>(parts),
            Hash::Sha256 => run::<Sha256>(parts),
            Hash::Sha384 => run::<Sha384>(parts),
            Hash::Sha512 => run::<Sha512>(parts),
        })
    }
}

struct Params {
    salt: Vec<u8>,
    hash: Hash,
    key_bytes: usize,
}

fn params(tag: &str) -> Result<Params> {
    let salt = b64(&attr(tag, "saltValue").ok_or_else(bad)?).ok_or_else(bad)?;
    let size = |n: &str| attr(tag, n).and_then(|v| v.parse::<usize>().ok()).ok_or_else(bad);
    let ok = attr(tag, "cipherAlgorithm").as_deref() == Some("AES") && attr(tag, "cipherChaining").as_deref() == Some("ChainingModeCBC") && size("blockSize")? == 16;
    let hash = attr(tag, "hashAlgorithm").and_then(|n| Hash::from_name(&n));
    match (ok, hash) {
        (true, Some(hash)) if salt.len() >= 8 => Ok(Params { salt, hash, key_bytes: size("keyBits")? / 8 }),
        _ => Err(unsupported()),
    }
}

fn agile(xml: &[u8], package: &[u8], pw: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let xml = String::from_utf8_lossy(xml);
    let xml = xml.trim_start_matches('\u{feff}');
    let data = params(&find_tag(xml, "keyData", None).ok_or_else(bad)?)?;
    let ek = find_tag(xml, "encryptedKey", Some("encryptedVerifierHashInput")).ok_or_else(unsupported)?;
    let kp = params(&ek)?;
    let spin: u32 = attr(&ek, "spinCount").and_then(|v| v.parse().ok()).ok_or_else(bad)?;
    if spin > MAX_SPIN || !matches!(kp.key_bytes, 16 | 24 | 32) || !matches!(data.key_bytes, 16 | 24 | 32) {
        return Err(unsupported());
    }
    let field = |n: &str| attr(&ek, n).and_then(|v| b64(&v)).ok_or_else(bad);
    let (enc_in, enc_val, enc_key) = (field("encryptedVerifierHashInput")?, field("encryptedVerifierHashValue")?, field("encryptedKeyValue")?);

    let mut h = kp.hash.digest(&[&kp.salt, pw]);
    for i in 0..spin {
        h = kp.hash.digest(&[&i.to_le_bytes(), &h]);
    }
    let derive = |block: &[u8]| {
        let mut k = kp.hash.digest(&[&h, block]);
        k.resize(kp.key_bytes, 0x36);
        k
    };
    let vin = cbc(&derive(&BLOCK_VERIFIER_INPUT), &kp.salt, &enc_in)?;
    let vval = cbc(&derive(&BLOCK_VERIFIER_VALUE), &kp.salt, &enc_val)?;
    let want = kp.hash.digest(&[&vin[..vin.len().min(kp.salt.len())]]);
    if vval.len() < want.len() || vval[..want.len()] != want[..] {
        return Err(Error::WrongPassword);
    }
    let secret = cbc(&derive(&BLOCK_KEY), &kp.salt, &enc_key)?;
    if secret.len() < data.key_bytes {
        return Err(bad());
    }
    let secret = &secret[..data.key_bytes];

    let body = &package[8..];
    let mut out = Zeroizing::new(Vec::with_capacity(body.len()));
    for (i, seg) in body.chunks(SEGMENT).enumerate() {
        let mut iv = data.hash.digest(&[&data.salt, &(i as u32).to_le_bytes()]);
        iv.resize(16, 0x36);
        out.extend_from_slice(&cbc(secret, &iv, seg)?);
    }
    out.truncate(plain_size(package));
    Ok(out)
}

/// 이름이 `local` 인 첫 요소(접두사 무시)의 여는 태그 글. `need` 가 있으면 그 속성이 있는 요소만.
fn find_tag(xml: &str, local: &str, need: Option<&str>) -> Option<String> {
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let end = rest.find('>')?;
        let tag = &rest[..end];
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        if name.rsplit(':').next() == Some(local) && need.is_none_or(|n| attr(tag, n).is_some()) {
            return Some(tag.to_string());
        }
        rest = &rest[end..];
    }
    None
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let at = from + i;
        let before_ok = at > 0 && tag[..at].ends_with(char::is_whitespace);
        let after = &tag[at + name.len()..];
        if before_ok {
            if let Some(v) = after.trim_start().strip_prefix('=') {
                let v = v.trim_start();
                let q = v.chars().next().filter(|c| *c == '"' || *c == '\'')?;
                let v = &v[1..];
                return v.find(q).map(|e| v[..e].to_string());
            }
        }
        from = at + name.len();
    }
    None
}

fn b64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_attributes() {
        assert_eq!(b64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(b64("aGk").unwrap(), b"hi");
        assert!(b64("a$b").is_none());
        let tag = r#"p:encryptedKey spinCount="100000" saltSize="16" xsaltValue="no" saltValue="QUJD""#;
        assert_eq!(attr(tag, "saltValue").as_deref(), Some("QUJD"));
        assert_eq!(attr(tag, "spinCount").as_deref(), Some("100000"));
        assert!(attr(tag, "missing").is_none());
        let xml = r#"<a><keyData saltValue="x"/><p:encryptedKey encryptedKeyValue="k" spinCount="1"/><p:encryptedKey encryptedVerifierHashInput="v" spinCount="2"/></a>"#;
        assert!(find_tag(xml, "keyData", None).is_some());
        assert_eq!(attr(&find_tag(xml, "encryptedKey", Some("encryptedVerifierHashInput")).unwrap(), "spinCount").as_deref(), Some("2"));
    }

    #[test]
    fn garbage_never_panics() {
        for i in 0..64usize {
            let info: Vec<u8> = (0..i * 7).map(|k| (k * 13 + i) as u8).collect();
            let pkg: Vec<u8> = (0..i * 11).map(|k| (k * 5 + i) as u8).collect();
            let _ = decrypt_ooxml(&info, &pkg, "pw");
            let mut a = vec![4, 0, 4, 0, 0x40, 0, 0, 0];
            a.extend_from_slice(&info);
            let _ = decrypt_ooxml(&a, &pkg, "pw");
            let mut s = vec![3, 0, 2, 0];
            s.extend_from_slice(&info);
            let _ = decrypt_ooxml(&s, &pkg, "pw");
        }
    }
}
