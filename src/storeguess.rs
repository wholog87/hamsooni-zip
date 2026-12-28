//! 「이미 압축된 파일은 그대로 담기」: 더 줄지 않는 파일(사진·동영상·압축 파일 등)은 압축하지 않고 저장해서 시간을 아낀다.
//!

//! 판단: 이름(확장자)은 힌트일 뿐이고, 실제로 64KB 를 가장 빠른 강도(Deflate 1)로 압축해 본다.
//! 앞 64KB 만 보면 앞부분만 무작위인 큰 파일(1GiB 시험 파일)을 통째로 저장해 버렸다 → 큰 파일은 앞·가운데·끝 등
//! 여러 곳(`sample_offsets`)에서 64KB 씩 떠서 **모든 곳이** 3% 도 안 줄 때만 '저장'. 한 곳이라도 줄면 압축. 글 파일로 보이는 이름(txt·csv·json…)은 시험하지 않고 늘 압축한다.
//! 같은 파일이면 언제나 같은 판단 (결과 바이트가 일꾼 수와 상관없음).

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// 시험으로 압축해 보는 앞부분 크기
pub const TRIAL_BYTES: usize = 64 * 1024;
/// 이만큼(%)도 안 줄면 저장
pub const MIN_SAVING_PCT: u64 = 3;
/// 이보다 작은 파일은 시험하지 않음 (압축해도 시간이 거의 안 듦)
pub const MIN_SIZE: u64 = 4096;

fn ext_of(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rsplit_once('.') {
        Some((stem, e)) if !stem.is_empty() => e.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// 보통 이미 압축되어 있는 형식 (힌트)
pub fn hinted(name: &str) -> bool {
    matches!(
        ext_of(name).as_str(),
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "gif" | "webp" | "heic" | "heif" | "avif" | "jxl"
            | "mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "flac" | "wma"
            | "mp4" | "m4v" | "mov" | "mkv" | "avi" | "webm" | "wmv" | "flv" | "3gp"
            | "zip" | "7z" | "rar" | "gz" | "tgz" | "xz" | "txz" | "bz2" | "tbz2" | "zst" | "lz4" | "lzma" | "cab"
            | "docx" | "xlsx" | "pptx" | "hwpx" | "odt" | "ods" | "odp" | "epub" | "jar" | "apk" | "ipa" | "msix" | "appx" | "woff" | "woff2"
    )
}

/// 글·소스·무압축 그림·소리·실행 파일처럼 잘 줄어드는 이름: 시험 없이 늘 압축
pub fn always_compress(name: &str) -> bool {
    matches!(
        ext_of(name).as_str(),
        "txt" | "md" | "log" | "csv" | "tsv" | "json" | "jsonl" | "ndjson" | "geojson" | "xml" | "html" | "htm" | "css" | "js" | "ts" | "ini" | "cfg" | "conf" | "toml" | "yaml" | "yml"
            | "rs" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "py" | "go" | "sh" | "ps1" | "bat" | "sql" | "svg" | "rtf" | "tex" | "srt" | "smi"
            | "bmp" | "wav" | "tif" | "tiff" | "psd" | "exe" | "dll"
    )
}

/// 앞부분 `data` 를 빠르게 압축해 보고 3% 도 안 줄면 true
pub fn incompressible(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let mut enc = flate2::Compress::new(flate2::Compression::new(1), false);
    let mut out = Vec::with_capacity(data.len() + 1024);
    if enc.compress_vec(data, &mut out, flate2::FlushCompress::Finish).is_err() {
        return false;
    }
    let saved = (data.len() as u64).saturating_sub(enc.total_out());
    saved * 100 < data.len() as u64 * MIN_SAVING_PCT
}

/// 시험할 곳들(파일 앞에서부터의 위치). 작은 파일은 앞 한 곳, 1MiB 이상은 앞·가운데·끝, 64MiB 이상은 9곳.
/// 위치는 크기로만 정해서 같은 파일이면 언제나 같은 판단. 읽는 양은 많아야 9×64KB.
pub fn sample_offsets(size: u64) -> Vec<u64> {
    let t = TRIAL_BYTES as u64;
    if size <= 2 * t {
        return vec![0];
    }
    let last = size - t;
    let n: u64 = if size < 1 << 20 {
        2
    } else if size < 64 << 20 {
        3
    } else {
        9
    };
    // 0, last/(n-1), …, last — 앞과 끝은 꼭 포함
    let mut v: Vec<u64> = (0..n).map(|i| last / (n - 1) * i).collect();
    if let Some(l) = v.last_mut() {
        *l = last;
    }
    v.dedup();
    v
}

/// 열린 파일로 판단 (일꾼이 파일을 한 번만 열도록). 끝나면 읽는 위치를 맨 앞으로 되돌린다.
pub fn should_store_reader<R: Read + Seek>(r: &mut R, name: &str, size: u64) -> bool {
    if size < MIN_SIZE || always_compress(name) {
        return false;
    }
    let ans = (|| -> std::io::Result<bool> {
        let mut buf = Vec::with_capacity(TRIAL_BYTES);
        // 이미 압축된 이름: 앞 64KB만 시험
        let offs = if hinted(name) { vec![0] } else { sample_offsets(size) };
        for off in offs {
            r.seek(SeekFrom::Start(off))?;
            buf.clear();
            r.by_ref().take(TRIAL_BYTES as u64).read_to_end(&mut buf)?;
            if buf.is_empty() || !incompressible(&buf) {
                return Ok(false);
            }
        }
        Ok(true)
    })()
    .unwrap_or(false);
    // 되돌리지 못하면 저장 판단도 하지 않는다 (호출한 쪽이 처음부터 읽다가 오류를 보게)
    if r.seek(SeekFrom::Start(0)).is_err() {
        return false;
    }
    ans
}

/// 이 파일을 압축하지 않고 저장할지 (이름은 압축 파일 안 이름, `path` 는 읽을 파일)
pub fn should_store(path: &Path, name: &str, size: u64) -> bool {
    if size < MIN_SIZE || always_compress(name) {
        return false;
    }
    let Ok(mut f) = crate::compress::open_shared(path) else { return false };
    should_store_reader(&mut f, name, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert!(hinted("a/b/사진.JPG"));
        assert!(hinted("x.tar.zst") && !hinted("zst"));
        assert!(always_compress("a.CSV") && !always_compress("a.jpg"));
        assert!(always_compress("a.jsonl") && always_compress("b.NDJSON") && always_compress("c.geojson"));
        assert_eq!(ext_of(".bashrc"), "");
    }
    #[test]
    fn trial() {
        assert!(!incompressible(&b"hello hamsooni ".repeat(5000)));
        let mut x = 1u64;
        let r: Vec<u8> = (0..65536).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 33) as u8 }).collect();
        assert!(incompressible(&r));
        assert!(!incompressible(&[]));
    }

    fn rnd(n: usize, seed: u64) -> Vec<u8> {
        let mut x = seed;
        (0..n).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 33) as u8 }).collect()
    }

    #[test]
    fn offsets_cover_head_middle_tail() {
        let t = TRIAL_BYTES as u64;
        assert_eq!(sample_offsets(5000), vec![0]);
        assert_eq!(sample_offsets(2 * t), vec![0]);
        assert_eq!(sample_offsets(300_000), vec![0, 300_000 - t]);
        let o = sample_offsets(10 << 20);
        assert_eq!(o.len(), 3);
        assert_eq!(o[0], 0);
        assert_eq!(*o.last().unwrap(), (10 << 20) - t);
        let g = sample_offsets(1 << 30);
        assert_eq!(g.len(), 9);
        assert_eq!(*g.last().unwrap(), (1 << 30) - t);
        assert!(g.windows(2).all(|w| w[0] < w[1]));
        // 모든 곳이 파일 안
        for size in [2 * t + 1, 1 << 20, (64 << 20) - 1, 64 << 20, u64::MAX / 2] {
            for off in sample_offsets(size) {
                assert!(off + t <= size, "{size} {off}");
            }
        }
    }

    #[test]
    fn random_head_but_text_body_is_compressed() {
        // 고장: 앞 1MB 만 무작위인 큰 파일을 통째로 저장했다
        let mut data = rnd(1 << 20, 7);
        data.extend(b"hamsooni loves sunflower seeds. ".repeat((3 << 20) / 32));
        assert!(!should_store_reader(&mut std::io::Cursor::new(&data), "big.bin", data.len() as u64));
        // 무작위가 끝에만 있어도 마찬가지
        let mut tail = b"plain text body ".repeat((3 << 20) / 16);
        tail.extend(rnd(1 << 20, 9));
        assert!(!should_store_reader(&mut std::io::Cursor::new(&tail), "big.bin", tail.len() as u64));
    }

    #[test]
    fn all_random_is_stored_and_position_is_rewound() {
        let data = rnd(5 << 20, 11);
        let mut c = std::io::Cursor::new(&data);
        assert!(should_store_reader(&mut c, "movie.mp4", data.len() as u64));
        assert_eq!(c.position(), 0);
        let small = rnd(20_000, 3);
        let mut c = std::io::Cursor::new(&small);
        assert!(should_store_reader(&mut c, "a.jpg", small.len() as u64));
        assert_eq!(c.position(), 0);
        // 글 이름·작은 파일은 시험하지 않음
        assert!(!should_store_reader(&mut std::io::Cursor::new(&data), "a.txt", data.len() as u64));
        assert!(!should_store_reader(&mut std::io::Cursor::new(&small[..100]), "a.jpg", 100));
    }

    #[test]
    fn hinted_name_uses_head_only() {
        // 이미 압축된 이름: 앞부분만 시험
        let mut data = rnd(TRIAL_BYTES, 13);
        data.extend(b"hamsooni loves sunflower seeds. ".repeat((3 << 20) / 32));
        assert!(should_store_reader(&mut std::io::Cursor::new(&data), "a.jpg", data.len() as u64));
        assert!(!should_store_reader(&mut std::io::Cursor::new(&data), "big.bin", data.len() as u64));
        let text = b"hamsooni loves sunflower seeds. ".repeat((2 << 20) / 32);
        assert!(!should_store_reader(&mut std::io::Cursor::new(&text), "a.jpg", text.len() as u64));
    }

    #[test]
    fn shorter_than_said_is_not_stored() {
        // 목록에 적힌 크기보다 파일이 짧아졌으면(사이에 바뀜) 저장하지 않음
        let data = rnd(200_000, 5);
        assert!(!should_store_reader(&mut std::io::Cursor::new(&data), "x.bin", 100 << 20));
    }

    #[test]
    fn big_mixed_file_like_desktop_test_is_compressed() {
        // 데스크톱 시험 파일 모양: 1MB 마다 글 60% / 무작위 40% (여기서는 64MB 로 줄여서), 맨 앞 1MB 는 무작위
        let mut data = Vec::with_capacity(64 << 20);
        let mut x = 42u64;
        for i in 0..64u64 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
            if i == 0 || (x >> 40) % 10 < 4 {
                data.extend(rnd(1 << 20, x));
            } else {
                data.extend(b"The quick hamster stores seeds in her cheeks. ".repeat((1 << 20) / 47 + 1).into_iter().take(1 << 20));
            }
        }
        assert!(!should_store_reader(&mut std::io::Cursor::new(&data), "big.dat", data.len() as u64));
    }
}
