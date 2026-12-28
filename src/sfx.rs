//! 자동 풀기(SFX) 파일: 햄순이zip 실행 파일 + ZIP + 꼬리표.
//! 만들어진 exe 를 실행하면 자기 안의 ZIP 을 일반 압축 파일처럼 열어 준다 (풀기는 평소와 같은 안전 검사를 모두 거침).
//! 꼬리표(16바이트) = 8바이트 표식 + ZIP 길이(u64, 작은 쪽 먼저). ZIP 은 앞에 다른 데이터가 붙어 있어도 읽힌다.
use crate::t;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::error::{Error, Result};
use crate::model::Control;

const MAGIC: &[u8; 8] = b"HZSFX\x01\0\0";
const TRAILER: u64 = 16;

/// 파일 끝의 꼬리표를 읽어 ZIP 위치를 돌려준다: (시작 위치, 길이). SFX 가 아니면 None.
pub fn find_payload(exe: &Path) -> Option<(u64, u64)> {
    let mut f = File::open(exe).ok()?;
    let len = f.metadata().ok()?.len();
    if len < TRAILER + 64 {
        return None;
    }
    f.seek(SeekFrom::Start(len - TRAILER)).ok()?;
    let mut t = [0u8; 16];
    f.read_exact(&mut t).ok()?;
    if &t[..8] != MAGIC {
        return None;
    }
    let zl = u64::from_le_bytes(t[8..].try_into().ok()?);
    if zl < 22 || zl > len - TRAILER {
        return None;
    }
    Some((len - TRAILER - zl, zl))
}

/// 지금 실행 중인 파일이 SFX 인가
pub fn self_payload() -> Option<(std::path::PathBuf, u64, u64)> {
    let exe = std::env::current_exe().ok()?;
    let (o, l) = find_payload(&exe)?;
    Some((exe, o, l))
}

/// `stub`(실행 파일) + `zip` → `out`. `stub` 가 이미 SFX 면 앞부분(프로그램)만 쓴다.
pub fn build(stub: &Path, zip: &Path, out: &Path, ctl: &Control) -> Result<u64> {
    let mut head = [0u8; 4];
    File::open(zip)?.read_exact(&mut head).map_err(|_| Error::Format(t!("ZIP 파일이 너무 작아요").into()))?;
    if &head[..2] != b"PK" {
        return Err(Error::Unsupported(t!("자동 풀기 파일은 ZIP 으로만 만들 수 있어요. 먼저 도구 › 「변환…」으로 ZIP 으로 바꿔 주세요").into()));
    }
    let stub_len = match find_payload(stub) {
        Some((o, _)) => o,
        None => std::fs::metadata(stub)?.len(),
    };
    let zlen = std::fs::metadata(zip)?.len();
    ctl.begin_phase(0);
    ctl.set_total(stub_len + zlen);
    // 결과 옆 새 임시 파일에 다 쓴 뒤 한 번에 바꿈: 도중에 꺼져도 최종 이름에 반쪽 exe 가 남지 않고
    // 덮어쓰기를 확인한 기존 파일도 마지막 순간까지 그대로. (임시 파일은 기록해 두어 다음 시작 때 정리)
    let ledger = crate::tempdir::TempRoot::locate().new_run().ok();
    let dir = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let (tmp_path, f) = crate::safemove::create_sibling_file(&dir, ledger.as_ref())?;
    let mut w = BufWriter::new(f);
    let r = (|| -> Result<()> {
        copy_n(&mut BufReader::new(File::open(stub)?), &mut w, stub_len, ctl)?;
        copy_n(&mut BufReader::new(File::open(zip)?), &mut w, zlen, ctl)?;
        w.write_all(MAGIC)?;
        w.write_all(&zlen.to_le_bytes())?;
        w.flush()?;
        Ok(())
    })();
    drop(w);
    // 덮어쓰기를 확인한 기존 파일이면 그 파일에 사용자가 준 권한을 이어 줌 (옆 임시 이름은 폴더 권한을 받고 만들어짐)
    let prev = crate::platform::look_of(out);
    let r = r.and_then(|()| std::fs::rename(&tmp_path, out).map_err(Error::from)).map(|()| crate::safemove::settle_replaced(out, prev));
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(stub_len + zlen + TRAILER)
}

fn copy_n(r: &mut impl Read, w: &mut impl Write, mut n: u64, ctl: &Control) -> Result<()> {
    let mut buf = vec![0u8; 256 * 1024];
    while n > 0 {
        let want = (buf.len() as u64).min(n) as usize;
        let got = r.read(&mut buf[..want])?;
        if got == 0 {
            return Err(Error::Format(t!("파일이 중간에 끝났어요").into()));
        }
        w.write_all(&buf[..got])?;
        n -= got as u64;
        ctl.add_done(got as u64);
        ctl.check()?;
    }
    Ok(())
}
