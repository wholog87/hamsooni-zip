//! 풀기 결과 목록: 항목마다 성공·실패·건너뜀·이름 바뀜과 쉬운 말 이유.
//!

//! 메모리에만 둔다 (디스크·진단 기록에 쓰지 않음). 암호는 들어가지 않는다 (이유는 고정된 종류뿐, 오류 문장은 암호를 담지 않음).
//! 10만 개 항목도 다룰 수 있게 줄마다 경로 문자열 하나와 작은 값만 든다.

use std::collections::{HashMap, HashSet};

use crate::error::Error;
use crate::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Ok,
    Failed,
    Skipped,
    Renamed,
}

impl Status {
    pub const ALL: [Status; 4] = [Status::Ok, Status::Failed, Status::Skipped, Status::Renamed];
    pub fn label(self) -> &'static str {
        match self {
            Status::Ok => t!("성공"),
            Status::Failed => t!("실패"),
            Status::Skipped => t!("건너뜀"),
            Status::Renamed => t!("이름 바뀜"),
        }
    }
}

/// 이유 (쉬운 말). 사용자에게 보여 주는 문장은 `label`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    None,
    WrongPassword,
    NoPassword,
    Damaged,
    Crc,
    Truncated,
    /// 나눠 담은 파일의 조각이 빠짐 (어느 조각인지는 안내 본문에)
    MissingPiece,
    DiskFull,
    NameTooLong,
    /// 윈도우에서 못 쓰는 이름·글자라 바꿈
    Reserved,
    /// 폴더가 너무 깊어 안쪽 폴더를 이름 하나로 합침
    Deep,
    /// 대소문자만 다른 같은 이름이 있어 (2) 를 붙임
    SameName,
    /// 이미 있는 파일과 겹쳐 둘 다 둠
    KeptBoth,
    /// 원래 파일은 휴지통으로 보내고 바꿈
    Overwrote,
    /// 링크·위험한 경로라 보안상 풀지 않음
    Unsafe,
    /// 맥 전용 보조 파일
    Mac,
    /// 사용자가 고른 대로 건너뜀
    UserSkip,
    Cancelled,
    NotArchive,
    /// 그 밖의 오류 (이미 쉬운 말로 된 오류 문장)
    Other(String),
}

impl Why {
    pub fn label(&self) -> String {
        match self {
            Why::None => String::new(),
            Why::WrongPassword => t!("암호가 맞지 않아요").into(),
            Why::NoPassword => t!("암호를 입력하지 않아 건너뛰었어요").into(),
            Why::Damaged => t!("데이터가 손상됐어요").into(),
            Why::Crc => t!("검사값이 맞지 않아요 (내용이 손상됨)").into(),
            Why::Truncated => t!("파일이 중간에 끊겼어요").into(),
            Why::MissingPiece => t!("조각이 없어요").into(),
            Why::DiskFull => t!("디스크 공간이 모자라요").into(),
            Why::NameTooLong => t!("이름이나 경로가 너무 길어요").into(),
            Why::Reserved => t!("윈도우에서 못 쓰는 이름이라 바꿨어요").into(),
            Why::Deep => t!("폴더가 너무 깊어서 안쪽 폴더를 이름 하나로 합쳤어요").into(),
            Why::SameName => t!("이름이 겹쳐 번호를 붙였어요").into(),
            Why::KeptBoth => t!("이미 있는 파일과 둘 다 두려고 이름을 바꿨어요").into(),
            Why::Overwrote => t!("원래 파일은 휴지통으로 보냈어요").into(),
            Why::Unsafe => t!("위험한 경로·링크라 막았어요").into(),
            Why::Mac => t!("맥 전용 보조 파일이라 뺐어요").into(),
            Why::UserSkip => t!("고른 대로 건너뛰었어요").into(),
            Why::Cancelled => t!("취소했어요").into(),
            Why::NotArchive => t!("압축 파일이 아니거나 지원하지 않는 형식이에요").into(),
            Why::Other(s) => crate::i18n::unpack(s),
        }
    }
}

/// 오류 → 이유 (암호 같은 값은 담지 않음)
pub fn why_from_error(e: &Error) -> Why {
    match e {
        Error::WrongPassword => Why::WrongPassword,
        Error::PasswordRequired => Why::NoPassword,
        Error::NoSpace { .. } => Why::DiskFull,
        Error::Cancelled => Why::Cancelled,
        Error::Unsafe(_) => Why::Unsafe,
        Error::Io(io) if crate::error::is_disk_full(io) => Why::DiskFull,
        Error::Io(io) if is_name_too_long(io) => Why::NameTooLong,
        Error::Io(io) if io.kind() == std::io::ErrorKind::UnexpectedEof => Why::Truncated,
        Error::Io(io) if crate::error::is_corrupt(io) => {
            let m = io.to_string().to_ascii_lowercase();
            if m.contains("crc") || m.contains("checksum") {
                Why::Crc
            } else {
                Why::Damaged
            }
        }
        Error::Damaged(s) => {
            let m = s.to_ascii_lowercase();
            if m.contains("crc") || m.contains("checksum") || s.contains("검사값") {
                Why::Crc
            } else if s.contains("잘") || m.contains("truncat") || m.contains("eof") {
                Why::Truncated
            } else {
                Why::Damaged
            }
        }
        // 「빈 압축 파일이에요」 같은 말을 「데이터가 망가졌어요」로 바꾸지 않음
        Error::Format(s) if crate::error::stands_alone(s) || s == t!("빈 파일(0바이트)이에요") => Why::Other(s.clone()),
        // 조각이 빠진 것을 「데이터가 손상됐어요」라고 하지 않음 (본문은 어느 조각인지 말하는데 요약만 틀렸음)
        Error::Format(s) if crate::error::is_missing_piece(s) => Why::MissingPiece,
        Error::Format(_) => Why::Damaged,
        other => Why::Other(other.to_string()),
    }
}

fn is_name_too_long(e: &std::io::Error) -> bool {
    // 윈도우 ERROR_FILENAME_EXCED_RANGE 206, 유닉스 ENAMETOOLONG 36 (리눅스)·63 (맥)
    matches!(e.raw_os_error(), Some(206)) || (!cfg!(windows) && matches!(e.raw_os_error(), Some(36 | 63)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// 압축 파일 안의 경로 (여러 압축 파일을 풀 때는 「압축 파일 › 경로」)
    pub path: String,
    pub status: Status,
    pub why: Why,
    /// 이름이 바뀐 경우 새 이름
    pub new_name: Option<String>,
}

impl Row {
    pub fn new(path: impl Into<String>, status: Status, why: Why) -> Row {
        Row { path: path.into(), status, why, new_name: None }
    }
    /// 목록·복사용 이유 문장 (새 이름이 있으면 「→ 새 이름」)
    pub fn reason(&self) -> String {
        let mut s = self.why.label();
        if let Some(n) = &self.new_name {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(&format!("→ {n}"));
        }
        s
    }
}

#[derive(Clone, Debug, Default)]
pub struct ResultList {
    pub rows: Vec<Row>,
    /// 풀린 곳 (「폴더 열기」)
    pub folder: Option<std::path::PathBuf>,
    /// 풀기가 아니라 검사 결과 (창 제목·요약 말이 다름)
    pub test: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub ok: u64,
    pub failed: u64,
    pub skipped: u64,
    pub renamed: u64,
}

impl Counts {
    /// 풀린 수 (이름이 바뀌어도 풀린 것)
    pub fn extracted(&self) -> u64 {
        self.ok + self.renamed
    }
    pub fn problems(&self) -> bool {
        self.failed > 0 || self.skipped > 0
    }
    /// 폴더만 든 압축 파일은 「0개 풀었어요」 대신 만든 폴더 수
    pub fn summary_with_dirs(&self, dirs: u64) -> String {
        if self.extracted() == 0 && self.failed == 0 && self.skipped == 0 && dirs > 0 {
            t!("빈 폴더 {a0}개를 만들었어요 (안에 파일은 없어요)", a0 = dirs)
        } else {
            self.summary()
        }
    }
    /// 'n개 풀었어요 · m개 실패 · k개 건너뜀' (0 인 것은 뺌, 풀린 수는 늘 넣음)
    pub fn summary(&self) -> String {
        let mut parts = vec![t!("{a0}개 풀었어요", a0 = self.extracted())];
        if self.renamed > 0 {
            parts.push(t!("{a0}개 이름 바뀜", a0 = self.renamed));
        }
        if self.failed > 0 {
            parts.push(t!("{a0}개 실패", a0 = self.failed));
        }
        if self.skipped > 0 {
            parts.push(t!("{a0}개 건너뜀", a0 = self.skipped));
        }
        parts.join(" · ")
    }
}

impl ResultList {
    pub fn counts(&self) -> Counts {
        let mut c = Counts::default();
        for r in &self.rows {
            match r.status {
                Status::Ok => c.ok += 1,
                Status::Failed => c.failed += 1,
                Status::Skipped => c.skipped += 1,
                Status::Renamed => c.renamed += 1,
            }
        }
        c
    }

    /// 고른 상태만의 줄 번호 (가상 목록용)
    pub fn filtered(&self, show: &HashSet<Status>) -> Vec<u32> {
        self.rows.iter().enumerate().filter(|(_, r)| show.contains(&r.status)).map(|(i, _)| i as u32).collect()
    }

    /// 「목록 복사」: 상태<TAB>경로<TAB>이유 (암호·내부 경로 없음)
    pub fn to_text(&self, idx: &[u32]) -> String {
        let mut s = String::with_capacity(idx.len() * 48);
        for &i in idx {
            let r = &self.rows[i as usize];
            s.push_str(r.status.label());
            s.push('\t');
            s.push_str(&r.path);
            let why = r.reason();
            if !why.is_empty() {
                s.push('\t');
                s.push_str(&why);
            }
            s.push_str("\r\n");
        }
        s
    }

    pub fn extend_prefixed(&mut self, prefix: &str, rows: Vec<Row>) {
        self.rows.extend(rows.into_iter().map(|mut r| {
            r.path = format!("{prefix} › {}", r.path);
            r
        }));
    }
}

/// 풀기 결과를 항목별 줄로 만드는 재료 (extract.rs 가 채움)
#[derive(Default)]
pub(crate) struct Facts<'a> {
    pub damaged: &'a [String],
    pub damage_why: Option<&'a HashMap<String, Why>>,
    pub case_renamed: &'a [(String, String)],
    pub merge_skipped: Option<&'a HashSet<String>>,
    pub merge_kept_both: Option<&'a HashMap<String, String>>,
    pub merge_overwritten: Option<&'a HashSet<String>>,
}

/// (raw_name, 대상 경로 '/', 이름을 바꾼 까닭, 파일인지)
pub(crate) fn build_rows<'p>(items: impl Iterator<Item = (&'p str, String, Option<Why>, bool)>, skipped_unsafe: &[crate::model::SkipNote], mac: &[String], f: &Facts) -> Vec<Row> {
    let damaged: HashSet<&str> = f.damaged.iter().map(|s| s.as_str()).collect();
    let case: HashMap<&str, &str> = f.case_renamed.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let mut rows = Vec::new();
    for (raw, rel, win_renamed, is_file) in items {
        if !is_file {
            continue;
        }
        let row = if damaged.contains(raw) {
            let why = f.damage_why.and_then(|m| m.get(raw)).cloned().unwrap_or(Why::Damaged);
            Row::new(raw, Status::Failed, why)
        } else if f.merge_skipped.is_some_and(|s| s.contains(&rel)) {
            Row::new(raw, Status::Skipped, Why::UserSkip)
        } else if let Some(n) = f.merge_kept_both.and_then(|m| m.get(&rel)) {
            Row { new_name: Some(n.clone()), ..Row::new(raw, Status::Renamed, Why::KeptBoth) }
        } else if let Some(n) = case.get(raw) {
            Row { new_name: Some((*n).to_string()), ..Row::new(raw, Status::Renamed, Why::SameName) }
        } else if let Some(why) = win_renamed {
            let new = if why == Why::Deep { rel.clone() } else { rel.rsplit('/').next().unwrap_or(&rel).to_string() };
            Row { new_name: Some(new), ..Row::new(raw, Status::Renamed, why) }
        } else if f.merge_overwritten.is_some_and(|s| s.contains(&rel)) {
            Row::new(raw, Status::Ok, Why::Overwrote)
        } else {
            Row::new(raw, Status::Ok, Why::None)
        };
        rows.push(row);
    }
    for s in skipped_unsafe {
        // 심볼릭 링크는 예전 그대로 「위험한 경로·링크」, 하드 링크·장치·파이프는 제 종류의 이유 (건너뛴 쪽지에 적힌 말)
        let why = match s.entry {
            None | Some(crate::model::EntryKind::Symlink) => Why::Unsafe,
            Some(_) => Why::Other(s.reason.clone()),
        };
        rows.push(Row::new(s.path.clone(), Status::Skipped, why));
    }
    for m in mac {
        rows.push(Row::new(m.clone(), Status::Skipped, Why::Mac));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_summary_and_filter() {
        let l = ResultList {
            rows: vec![
                Row::new("a.txt", Status::Ok, Why::None),
                Row::new("b.txt", Status::Failed, Why::Crc),
                Row { new_name: Some("CON_".into()), ..Row::new("CON", Status::Renamed, Why::Reserved) },
                Row::new("._x", Status::Skipped, Why::Mac),
            ],
            folder: None,
            test: false,
        };
        let c = l.counts();
        assert_eq!((c.ok, c.failed, c.skipped, c.renamed, c.extracted()), (1, 1, 1, 1, 2));
        assert!(c.problems());
        let s = c.summary();
        assert!(s.contains('2') && s.contains(" · "), "{s}");
        let only_bad: HashSet<Status> = [Status::Failed].into_iter().collect();
        assert_eq!(l.filtered(&only_bad), vec![1]);
        let txt = l.to_text(&[0, 1, 2]);
        assert_eq!(txt.lines().count(), 3);
        assert!(txt.contains("CON_"));
    }

    #[test]
    fn error_reasons_are_plain_and_have_no_secrets() {
        assert_eq!(why_from_error(&Error::WrongPassword), Why::WrongPassword);
        assert_eq!(why_from_error(&Error::NoSpace { need: 1, free: 0 }), Why::DiskFull);
        let crc = Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid checksum"));
        assert_eq!(why_from_error(&crc), Why::Crc);
        let eof = Error::Io(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "eof"));
        assert_eq!(why_from_error(&eof), Why::Truncated);
        #[cfg(windows)]
        assert_eq!(why_from_error(&Error::Io(std::io::Error::from_raw_os_error(206))), Why::NameTooLong);
        #[cfg(target_os = "linux")]
        assert_eq!(why_from_error(&Error::Io(std::io::Error::from_raw_os_error(36))), Why::NameTooLong);
    }

    #[test]
    fn hundred_thousand_rows_filter_fast() {
        let rows: Vec<Row> = (0..100_000).map(|i| Row::new(format!("d/{i}.txt"), if i % 10 == 0 { Status::Failed } else { Status::Ok }, Why::None)).collect();
        let l = ResultList { rows, folder: None, test: false };
        let t = std::time::Instant::now();
        let all: HashSet<Status> = Status::ALL.into_iter().collect();
        assert_eq!(l.filtered(&all).len(), 100_000);
        let bad: HashSet<Status> = [Status::Failed].into_iter().collect();
        assert_eq!(l.filtered(&bad).len(), 10_000);
        assert!(t.elapsed().as_millis() < 2000);
    }
}
