//! gg: 만든 압축 파일 검사(끝까지 풀어 보기, 디스크에 쓰지 않음)와 SHA-256.
//! 검사값(CRC32)·AES 인증값을 모두 확인한다. 결과는 메모리에만.
use crate::error::Error;
use crate::extract::{extract_listing, ExtractOptions};
use crate::limits::Limits;
use crate::model::Control;
use crate::secret::Secret;
use crate::tempdir::TempRoot;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Verify {
    /// 모든 항목을 끝까지 풀어 검사값이 맞았음
    Passed { files: u64, bytes: u64 },
    /// 문제를 찾음 (이유)
    Failed(String),
    /// 사용자가 검사를 멈춤 (압축 파일은 이미 만들어짐)
    Cancelled,
}

impl Verify {
    pub fn passed(&self) -> bool {
        matches!(self, Verify::Passed { .. })
    }
}

/// 방금 만든 압축 파일을 끝까지 풀어 보며 검사한다. 우리가 만든 것이라 크기·압축률 질문은 하지 않음
pub fn verify_archive(path: &Path, password: Option<&Secret>, ctl: &Control, tmp: &TempRoot) -> Verify {
    ctl.begin_phase(1);
    let limits = Limits { allow_big: true, allow_ratio: true, allow_many: true, keep_mac_files: true, ..Limits::default() };
    let l = match crate::open::open_archive_ctl(path, password, &limits, ctl) {
        Ok(l) => l,
        Err(Error::Cancelled) => return Verify::Cancelled,
        Err(e) => return Verify::Failed(e.to_string()),
    };
    if ctl.is_cancelled() {
        return Verify::Cancelled;
    }
    let opts = ExtractOptions { password: password.cloned(), test_only: true, limits, ..Default::default() };
    match extract_listing(&l, Path::new("."), &opts, ctl, tmp) {
        Ok(r) => {
            let failed = r.rows.iter().filter(|x| x.status == crate::results::Status::Failed).count();
            if failed > 0 || !r.damaged.is_empty() {
                Verify::Failed(crate::t!("항목 {a0}개가 검사를 통과하지 못했어요", a0 = failed.max(r.damaged.len())))
            } else if r.outer_trailer_bad {
                // 풀기는 읽은 항목을 남기고 경고만 하지만, 검사는 끝 검사값이 틀린 파일을 통과로 알리지 않는다
                Verify::Failed(crate::t!("바깥 압축의 끝 검사값이 맞지 않아서 검사를 통과하지 못했어요. 파일 내용이 달라져 있을 수 있어요").to_string())
            } else if r.stream_cut {
                Verify::Failed(crate::tarfmt::stream_cut_msg())
            } else {
                Verify::Passed { files: r.files, bytes: r.bytes }
            }
        }
        Err(Error::Cancelled) => Verify::Cancelled,
        Err(e) => Verify::Failed(e.to_string()),
    }
}

/// 파일의 SHA-256 (소문자 16진수 64자). 진행률에 더하고 취소를 따름
pub fn sha256_file(path: &Path, ctl: &Control) -> crate::error::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        ctl.check()?;
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        ctl.add_done(n as u64);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// 여러 파일(분할 조각)의 SHA-256. 단계 2 로 진행률을 다시 셈
pub fn sha256_parts(paths: &[PathBuf], ctl: &Control) -> crate::error::Result<Vec<(PathBuf, String)>> {
    ctl.begin_phase(2);
    ctl.set_total(paths.iter().map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum::<u64>().max(1));
    paths.iter().map(|p| Ok((p.clone(), sha256_file(p, ctl)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha256_known_vectors() {
        let d = std::env::temp_dir().join(format!("hz-sha-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = d.join("abc");
        std::fs::write(&a, b"abc").unwrap();
        let e = d.join("empty");
        std::fs::write(&e, b"").unwrap();
        let ctl = Control::new();
        assert_eq!(sha256_file(&a, &ctl).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_file(&e, &ctl).unwrap(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        let v = sha256_parts(&[a.clone(), e.clone()], &ctl).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(ctl.phase(), 2);
        let c = Control::new();
        c.cancel();
        assert!(matches!(sha256_file(&a, &c), Err(Error::Cancelled)));
        let _ = std::fs::remove_dir_all(&d);
    }
}
