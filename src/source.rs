//! 분할 압축 파일(여러 조각)을 하나의 연속된 파일처럼 읽기.
//! 지원 이름: `a.zip.001 .002 …`, `a.7z.001 …`, `a.tar.gz.001 …`(숫자 조각 = 7-Zip 방식), `a.z01 … a.zip`(ZIP 분할).
//! 어느 조각을 열어도 전체 묶음을 찾는다.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// 조각 묶음의 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitStyle {
    /// 분할 아님
    None,
    /// `.001 .002 …` (그냥 이어 붙이면 원본)
    Numbered,
    /// `.z01 .z02 … .zip` (ZIP 분할: 중앙 디렉터리 번호를 변환해야 함)
    ZipSpan,
    /// 형식 자체가 볼륨 틀(머리/꼬리)을 갖는 묶음 — 각 형식 모듈이 직접 이어 읽음
    Volumes,
}

#[derive(Clone, Debug)]
pub struct Parts {
    pub style: SplitStyle,
    pub paths: Vec<PathBuf>,
}

impl Parts {
    pub fn single(path: &Path) -> Parts {
        Parts { style: SplitStyle::None, paths: vec![path.to_path_buf()] }
    }
    pub fn first(&self) -> &Path {
        &self.paths[0]
    }
    pub fn total_len(&self) -> io::Result<u64> {
        let mut t = 0u64;
        for p in &self.paths {
            t += std::fs::metadata(p)?.len();
        }
        Ok(t)
    }
}

fn file_name_lower(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// 파일 이름만 보고 분할 조각인지 판단 (.z01, .001, .r00, .part1.rar 등).
pub fn name_is_split_volume(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    let Some((_, ext)) = low.rsplit_once('.') else { return false };
    if ext.len() >= 3 && ext.bytes().all(|b| b.is_ascii_digit()) {
        return true; // .001 .002 …
    }
    // 첫 바이트로 본다: 확장자가 한글(여러 바이트 글자)로 시작하면 split_at(1) 이 글자 가운데를 잘라 패닉했다 (목록에 「보고서.한글」만 있어도)
    if ext.len() >= 3 && matches!(ext.as_bytes()[0], b'z' | b'r' | b'a') && ext.as_bytes()[1..].iter().all(u8::is_ascii_digit) {
        return true; // .z01 .r00
    }
    // foo.part1.rar / foo.part01.rar
    let stem = low.rsplit_once('.').map(|(s, _)| s).unwrap_or(&low);
    if let Some(i) = stem.rfind(".part") {
        let n = &stem[i + 5..];
        if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    false
}


/// 열려는 파일이 분할 묶음의 일부면 모든 조각을 순서대로 찾아 돌려준다. 아니면 그 파일 하나.
pub fn discover_parts(path: &Path) -> Parts {
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let full = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let low = file_name_lower(path);

    // 1) name.ext.001
    if let Some(dot) = low.rfind('.') {
        let ext = &low[dot + 1..];
        if ext.len() >= 3 && ext.bytes().all(|b| b.is_ascii_digit()) {
            let base = &full[..dot];
            let width = ext.len();
            let mut paths = Vec::new();
            for n in 1u32.. {
                let cand = dir.join(format!("{base}.{n:0width$}"));
                if cand.is_file() {
                    paths.push(cand);
                } else {
                    break;
                }
                if n >= 100_000 {
                    break;
                }
            }
            if !paths.is_empty() {
                return Parts { style: SplitStyle::Numbered, paths };
            }
        }
        // 2) name.z01 … + name.zip
        let zip_part = ext.len() >= 3 && ext.starts_with('z') && ext[1..].bytes().all(|b| b.is_ascii_digit());
        if zip_part || ext == "zip" {
            let base = &full[..dot];
            let width = if zip_part { ext.len() - 1 } else { 2 };
            let mut paths = Vec::new();
            for n in 1u32.. {
                let cand = dir.join(format!("{base}.z{n:0width$}"));
                if cand.is_file() {
                    paths.push(cand);
                } else {
                    break;
                }
                if n >= 10_000 {
                    break;
                }
            }
            if !paths.is_empty() {
                // 마지막 조각 = .zip (대소문자 무시로 찾기)
                let last = ["zip", "ZIP", "Zip"]
                    .iter()
                    .map(|e| dir.join(format!("{base}.{e}")))
                    .find(|p| p.is_file());
                if let Some(l) = last {
                    paths.push(l);
                    return Parts { style: SplitStyle::ZipSpan, paths };
                }
            }
        }
    }
    // 3) 리눅스 `split` 식 이름: `x_aa x_ab …` / `xaa xab …` (끝 두 글자가 aa, ab, … zz). 'aa' 와 'ab' 가 모두 있어야 함
    if let Some(paths) = letter_split(&dir, &full) {
        return Parts { style: SplitStyle::Numbered, paths };
    }
    Parts::single(path)
}

fn letter_split(dir: &Path, full: &str) -> Option<Vec<PathBuf>> {
    let b = full.as_bytes();
    if b.len() < 3 || !b[b.len() - 2..].iter().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    let base = &full[..full.len() - 2];
    let name = |i: usize| format!("{base}{}{}", (b'a' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char);
    if !dir.join(name(0)).is_file() || !dir.join(name(1)).is_file() {
        return None;
    }
    let mut paths = Vec::new();
    for i in 0..26 * 26 {
        let p = dir.join(name(i));
        if !p.is_file() {
            break;
        }
        paths.push(p);
    }
    Some(paths)
}

/// 여러 파일을 이어 붙여 하나로 읽는 Read+Seek. 한 번에 파일 하나만 열어 둠.
pub struct MultiReader {
    paths: Vec<PathBuf>,
    starts: Vec<u64>, // 각 조각의 시작 오프셋
    total: u64,
    pos: u64,
    cur: Option<(usize, File)>,
}

impl MultiReader {
    pub fn open(paths: &[PathBuf]) -> io::Result<MultiReader> {
        let mut starts = Vec::with_capacity(paths.len());
        let mut total = 0u64;
        for p in paths {
            starts.push(total);
            total += std::fs::metadata(p)?.len();
        }
        Ok(MultiReader { paths: paths.to_vec(), starts, total, pos: 0, cur: None })
    }
    pub fn len(&self) -> u64 {
        self.total
    }
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }
    /// 각 조각의 시작 오프셋
    pub fn starts(&self) -> &[u64] {
        &self.starts
    }
    fn part_of(&self, pos: u64) -> usize {
        match self.starts.binary_search(&pos) {
            Ok(i) => {
                // 같은 시작점이 여럿(빈 파일)일 수 있으니 마지막 것
                let mut i = i;
                while i + 1 < self.starts.len() && self.starts[i + 1] == pos {
                    i += 1;
                }
                i
            }
            Err(i) => i - 1,
        }
    }
}

impl Read for MultiReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.total || buf.is_empty() {
            return Ok(0);
        }
        let idx = self.part_of(self.pos);
        let part_end = if idx + 1 < self.starts.len() { self.starts[idx + 1] } else { self.total };
        let within = self.pos - self.starts[idx];
        let need_open = !matches!(&self.cur, Some((i, _)) if *i == idx);
        if need_open {
            self.cur = Some((idx, File::open(&self.paths[idx])?));
        }
        let Some((_, f)) = self.cur.as_mut() else { return Ok(0) };
        f.seek(SeekFrom::Start(within))?;
        let max = ((part_end - self.pos) as usize).min(buf.len());
        let n = f.read(&mut buf[..max])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for MultiReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let np = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(d) => self.total as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if np < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        self.pos = np as u64;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod split_name_tests {
    use super::name_is_split_volume;
    #[test]
    fn detects_common_split_names() {
        for n in ["한글.z01", "a.z02", "pack.zip.001", "x.7z.001", "foo.r00", "bar.a01", "영화.part1.rar", "영화.part01.rar"] {
            assert!(name_is_split_volume(n), "{n}");
        }
        for n in ["한글.zip", "a.7z", "pack.rar", "readme.txt", "foo.part.rar", "z01"] {
            assert!(!name_is_split_volume(n), "{n}");
        }
    }
}
