use crate::t;
use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// 압축 파일 형식 오류 / 손상
    Format(String),
    /// 지원하지 않는 형식·기능 (암호화 등)
    Unsupported(String),
    /// 경로 조작(zip-slip), 절대경로, 드라이브 문자 등 보안 위반 → 전체 중단
    Unsafe(String),
    /// 압축 폭탄 방어 한도 초과
    Bomb(String),
    /// 암호가 필요함 (UI 가 입력창을 띄움)
    PasswordRequired,
    /// 입력한 암호가 맞지 않음 (다시 입력)
    WrongPassword,
    Cancelled,
    /// 위험할 수도 있지만 정상일 수도 있는 경우: 사용자에게 물어본 뒤 다시 실행 (아주 큰 파일·아주 높은 압축률)
    NeedsConfirm(Ask),
    /// 풀 자리(드라이브)에 공간이 모자람 (필요한 양, 남은 양)
    NoSpace { need: u64, free: u64 },
    /// 항목 데이터가 손상됨 (검사값 불일치·잘림 등). '손상된 파일만 빼고 풀기'를 권할 수 있음
    Damaged(String),
    /// '기존 폴더에 합쳐 풀기': 같은 이름이 이미 있는 파일들 (대상 폴더 기준 상대 경로). 하나씩 물어본 뒤 다시 실행
    Conflicts(Vec<String>),
}

/// 풀기 전에 물어볼 것
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// 풀면 total 바이트 (아주 큼)
    Big { total: u64 },
    /// packed → unpacked (압축률이 아주 높음)
    Ratio { packed: u64, unpacked: u64 },
    /// 항목이 아주 많음 (count 개)
    Many { count: u64 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // 우리가 쉬운 말로 다시 적은 입출력 오류는 그대로 (검사만 할 때의 손상 안내 등)
            Error::Io(e) if e.get_ref().is_some_and(|r| r.is::<Plain>()) => f.write_str(&io_plain(e)),
            Error::Io(e) if is_disk_full(e) => f.write_str(t!("드라이브에 남은 공간이 부족해요. 공간을 비운 뒤 다시 해 주세요. (만들던 파일은 지웠어요)")),
            Error::Io(e) if e.kind() == std::io::ErrorKind::FileTooLarge => f.write_str(t!("파일이 너무 커서 이 드라이브에 쓸 수 없어요. FAT32 같은 드라이브는 한 파일이 4 GB까지라 NTFS 드라이브를 골라 주세요. (만들던 파일은 지웠어요)")),
            // 검사값(CRC) 불일치·망가진 압축 데이터: 영어 내부 설명(「Invalid checksum」 등) 대신 한국어로
            Error::Io(e) if is_corrupt(e) => f.write_str(t!("압축 파일의 데이터가 손상됐어요 (검사값이 맞지 않아요). 파일을 다시 받아 보세요. (만들던 파일은 지웠어요)")),
            Error::Io(e) => f.write_str(&io_plain(e)),
            // 「압축할 파일이 없어요」처럼 읽기 문제가 아닌 말에는 「압축 파일을 읽을 수 없어요:」를 붙이지 않음
            Error::Format(s) => {
                let s = crate::i18n::tr_s(s);
                if stands_alone(&s) { f.write_str(&s) } else { f.write_str(&t!("압축 파일을 읽을 수 없어요: {s}", s = s)) }
            }
            Error::Unsupported(s) => {
                let s = crate::i18n::tr_s(s);
                if stands_alone(&s) { f.write_str(&s) } else { f.write_str(&t!("지원하지 않아요: {s}", s = s)) }
            }
            Error::Unsafe(s) => f.write_str(&t!("위험한 압축 파일이라 중단했어요: {s}", s = crate::i18n::tr_s(s))),
            Error::Bomb(s) => f.write_str(&t!("압축 폭탄 의심으로 중단했어요: {s}", s = crate::i18n::tr_s(s))),
            Error::PasswordRequired => f.write_str(t!("암호가 필요해요")),
            Error::WrongPassword => f.write_str(t!("암호가 맞지 않아요")),
            Error::Cancelled => f.write_str(t!("취소했어요")),
            Error::NeedsConfirm(Ask::Big { total }) => f.write_str(&t!("아주 큰 파일이에요 ({a0}). 그래도 풀까요?", a0 = crate::model::human_size(*total))),
            Error::NeedsConfirm(Ask::Ratio { packed, unpacked }) => f.write_str(&t!("압축률이 아주 높아요 ({a0} → {a1}). 압축 폭탄일 수도 있어요. 그래도 풀까요?", a0 = crate::model::human_size(*packed), a1 = crate::model::human_size(*unpacked))),
            Error::NeedsConfirm(Ask::Many { count }) => f.write_str(&t!("파일이 아주 많아요 ({a0}개). 시간이 오래 걸리고 메모리를 많이 쓸 수 있어요. 그래도 풀까요?", a0 = crate::model::local_count(*count))),
            Error::Conflicts(v) => f.write_str(&t!("같은 이름의 파일이 이미 {a0}개 있어요", a0 = v.len())),
            Error::NoSpace { need, free } => f.write_str(&t!("드라이브 공간이 모자라요: {a0} 필요한데 {a1} 남았어요. 공간을 비우거나 다른 곳에 풀어 주세요", a0 = crate::model::human_size(*need), a1 = crate::model::human_size(*free))),
            Error::Damaged(s) => f.write_str(&t!("압축 파일을 읽을 수 없어요: {s}", s = crate::i18n::tr_s(s))),
        }
    }
}

/// 앞에 「압축 파일을 읽을 수 없어요:」를 붙이면 틀리거나 같은 말이 겹치는 문장 (번역된 것과도 비교, `{a0}` 앞까지)
const STANDALONE: &[&str] = &[
    "이름 없는 경로는 압축할 수 없어요",
    "압축할 파일이 없어요",
    "압축할 수 있는 파일이 없어요 (모두 다른 프로그램이 쓰고 있거나 읽을 수 없어요)",
    "조각 크기는 최소 {a0} 바이트예요",
    "조각이 너무 많아져요. 조각 크기를 키워 주세요",
    "'{a0}' 읽는 중 파일이 계속 커져요",
    "압축 파일이 손상되었거나 읽을 수 없어요",
    "빈 압축 파일이에요. 안에 든 파일이 없어요",
    "심볼릭 링크만 들어 있어요. 링크는 보안상 풀지 않아서 풀 파일이 없어요",
    "하드 링크만 들어 있어요. 가리키는 파일이 압축 파일 안에 없어서 풀 파일이 없어요",
    "장치 파일만 들어 있어요. 보안상 풀지 않아서 풀 파일이 없어요",
    "파이프 파일만 들어 있어요. 보안상 풀지 않아서 풀 파일이 없어요",
    "링크·장치·파이프 같은 항목만 들어 있어요. 보안상 풀지 않아서 풀 파일이 없어요",
    "풀 항목이 없어요",
    "그림을 읽을 수 없어요: {a0}",
    "지울 항목을 압축 파일에서 찾지 못했어요",
    "새로 만든 ZIP 의 항목 수가 맞지 않아 원본을 그대로 뒀어요",
    "바꿀 항목이 없어요",
    "살릴 수 있는 항목을 찾지 못했어요 (ZIP 이 아니거나 너무 많이 손상됐어요)",
    "고친 목록을 읽을 수 없어요: {a0}",
    "살릴 수 있는 항목이 없어요 (모두 손상됐어요)",
    "고친 파일을 다시 읽을 수 없어요: {a0}",
    "고친 파일의 항목 수가 맞지 않아요",
    "같은 이름의 파일이 이미 있어요: {a0}",
    "항목이 50만 개가 넘어서 비교하지 않았어요",
    "파일이 아니라서 열 수 없어요",
    "폴더예요. 폴더 안의 압축 파일을 골라 주세요",
    "지원하지 않는 압축 형식이에요",
    "압축 파일이 아니에요",
    "이 ZIP은 구조가 손상돼서 내용을 바꿀 수 없어요. 「🔧 ZIP 고치기…」로 살릴 수 있는 파일을 새 ZIP에 담은 뒤 작업해 주세요",
];

pub(crate) fn stands_alone(s: &str) -> bool {
    STANDALONE.iter().any(|k| {
        let tr = crate::i18n::tr(k);
        match tr.find('{') {
            // '{a0}' 로 시작하면 뒷부분으로 비교
            Some(0) => tr.split_once('}').is_some_and(|(_, rest)| !rest.is_empty() && s.ends_with(rest)),
            Some(i) => s.starts_with(&tr[..i]),
            None => s == tr,
        }
    })
}

/// 나눠 담은 파일의 조각이 빠졌다는 안내인가 (ZIP·7Z 가 같은 첫머리). 결과 요약이 「데이터가 손상됐어요」로 잘못 말하지 않게 한다.
/// 번역된 문장의 `{a0}` 앞까지로 비교 (화면 언어가 바뀌어도 맞음)
pub(crate) fn is_missing_piece(s: &str) -> bool {
    let tr = crate::i18n::tr("나눠 압축한 파일의 조각 '{a0}'이(가) 없어요. 모든 조각(.z01, .z02 … .zip)을 같은 폴더에 두고 마지막 .zip 파일을 열어 주세요");
    tr.find('{').is_some_and(|i| s.starts_with(&tr[..i]))
}

/// 우리가 직접 쓴 쉬운 말 설명을 담은 입출력 오류 (화면에 그대로 보여 줌)
#[derive(Debug)]
pub struct Plain(pub String);
impl fmt::Display for Plain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Plain {}
pub fn plain_io(msg: impl Into<String>) -> std::io::Error {
    std::io::Error::other(Plain(msg.into()))
}

/// 윈도우 오류 225(ERROR_VIRUS_INFECTED)·226(ERROR_VIRUS_DELETED): 보안 프로그램(백신)이 막은 파일 (리눅스에는 이 번호가 없음)
pub fn is_av_block(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(225) | Some(226))
}

/// 입출력 오류를 쉬운 말로. 운영체제의 기술 설명·오류 번호는 화면에 내지 않는다 (진단 기록에만 번호가 남음).
pub fn io_plain(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    if let Some(p) = e.get_ref().and_then(|r| r.downcast_ref::<Plain>()) {
        return crate::i18n::unpack(&p.0);
    }
    let raw = e.raw_os_error();
    let win = cfg!(windows);
    let s: &str = if win && matches!(raw, Some(32) | Some(33)) {
        t!("다른 프로그램이 그 파일을 쓰고 있어요. 그 프로그램을 닫고 다시 해 주세요")
    } else if is_av_block(e) {
        t!("보안 프로그램(백신)이 이 파일을 막았어요. 파일을 확인한 뒤 다시 해 주세요")
    } else if e.kind() == K::PermissionDenied {
        t!("권한이 없어서 파일을 읽거나 쓰지 못했어요. 보호된 폴더이거나 다른 프로그램이 쓰는 중일 수 있어요")
    } else if e.kind() == K::NotFound {
        t!("파일이나 폴더를 찾을 수 없어요 (옮겨졌거나 지워졌을 수 있어요)")
    } else if e.kind() == K::AlreadyExists {
        t!("같은 이름의 파일이 이미 있어요")
    } else if e.kind() == K::InvalidFilename || (win && matches!(raw, Some(123) | Some(206))) {
        t!("이름이나 경로가 너무 길거나 윈도우에서 쓸 수 없는 이름이에요")
    } else if win && matches!(raw, Some(21) | Some(1117) | Some(483) | Some(1167) | Some(55))
        || (!win && matches!(raw, Some(5) | Some(6) | Some(19) | Some(116) | Some(121) | Some(123)))
    {
        // 윈도우: 21·55·483·1117·1167 = 장치/네트워크 없음. 리눅스: EIO·ENXIO·ENODEV·ESTALE·EREMOTEIO·ENOMEDIUM
        t!("드라이브를 읽을 수 없어요 (USB 가 빠졌거나 드라이브·네트워크에 문제가 있어요)")
    } else if win && matches!(raw, Some(23) | Some(1784)) {
        t!("드라이브에서 읽다가 오류가 났어요. 디스크 상태를 확인해 주세요")
    } else if e.kind() == K::ReadOnlyFilesystem || (win && raw == Some(19)) {
        t!("쓰기가 막힌 드라이브예요 (읽기 전용)")
    } else {
        t!("파일을 읽거나 쓰지 못했어요. 다시 해 보고, 계속되면 ℹ 정보 → 진단 폴더의 기록을 보내 주세요")
    };
    s.to_string()
}

/// 데이터 손상(검사값 불일치·망가진 압축 흐름)으로 보이는 입출력 오류
pub fn is_corrupt(e: &std::io::Error) -> bool {
    if matches!(e.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof) {
        return true;
    }
    let m = e.to_string().to_ascii_lowercase();
    // 'dist overflow'·'rc not finished or lz has pending' = LZMA 풀기 중 망가진 데이터
    // (7Z 를 풀다가 압축 파일이 바뀌었을 때 실제로 나옴)
    m.contains("checksum") || m.contains("crc") || m.contains("corrupt") || m.contains("dist overflow") || m.contains("rc not finished") || m.contains("lz has pending")
}

impl Error {
    /// 진단 기록용 분류 (경로·파일명이 들어가지 않는 고정 문자열)
    pub fn category(&self) -> &'static str {
        match self {
            Error::Io(_) => "io",
            Error::Format(_) => "format",
            Error::Unsupported(_) => "unsupported",
            Error::Unsafe(_) => "unsafe",
            Error::Bomb(_) => "bomb",
            Error::PasswordRequired => "password_required",
            Error::WrongPassword => "wrong_password",
            Error::Cancelled => "cancelled",
            Error::NeedsConfirm(_) => "needs_confirm",
            Error::NoSpace { .. } => "no_space",
            Error::Damaged(_) => "damaged",
            Error::Conflicts(_) => "conflicts",
        }
    }

    /// 사용자 취소·보안 거부·지원 안 함·손상된 입력 파일이 아닌, "예상 밖" 오류인가?
    /// (진단 보고서를 남길 만한 것: 입출력 오류 등)
    /// 항목 데이터 손상인가? ('손상된 파일만 빼고 풀기'를 권할 수 있는 오류)
    pub fn is_damaged(&self) -> bool {
        match self {
            Error::Damaged(_) => true,
            Error::Io(e) => is_corrupt(e) && !is_disk_full(e),
            _ => false,
        }
    }

    pub fn is_unexpected(&self) -> bool {
        // 공간 부족·파일 크기 한도·압축 파일 데이터 손상은 프로그램 문제가 아니라 진단 보고서를 남기지 않음
        // (손상된 파일을 풀 때마다 다음 실행에 '햄순이가 놀랐던 것 같아요'가 뜨던 것 — 실제 GUI 시험에서 찾음)
        matches!(self, Error::Io(e) if !is_disk_full(e) && !is_corrupt(e) && e.kind() != std::io::ErrorKind::FileTooLarge)
    }
}

/// 디스크·할당량이 가득 찼는지 (윈도우 ERROR_DISK_FULL 112 / ERROR_HANDLE_DISK_FULL 39, 유닉스 ENOSPC·EDQUOT)
pub fn is_disk_full(e: &std::io::Error) -> bool {
    use std::io::ErrorKind as K;
    matches!(e.kind(), K::StorageFull | K::QuotaExceeded) || (cfg!(windows) && matches!(e.raw_os_error(), Some(112) | Some(39)))
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        use zip::result::ZipError as Z;
        match e {
            Z::Io(e) => Error::Io(e),
            Z::InvalidPassword => Error::WrongPassword,
            Z::UnsupportedArchive(m) if m.to_lowercase().contains("password") => Error::PasswordRequired,
            // zip 크레이트의 영어 설명 대신 쉬운 말로 (자세한 종류는 진단 기록의 분류로 남음)
            Z::UnsupportedArchive(m) if m.to_lowercase().contains("compression") => Error::Unsupported(t!("이 ZIP 의 압축 방식").into()),
            Z::UnsupportedArchive(m) if m.to_lowercase().contains("encrypt") => Error::Unsupported(t!("이 ZIP 의 암호 방식").into()),
            Z::UnsupportedArchive(_) => Error::Unsupported(t!("이 ZIP 의 기능").into()),
            // zip 크레이트의 영어 설명(예: "invalid Zip archive: Could not find EOCD")이 화면에 그대로 나오지 않게
            Z::InvalidArchive(_) => Error::Format(t!("ZIP 구조가 손상됐거나 ZIP 파일이 아니에요").into()),
            Z::FileNotFound => Error::Format(t!("압축 파일 안에서 그 항목을 찾지 못했어요").into()),
            _ => Error::Format(t!("ZIP 구조가 손상됐거나 ZIP 파일이 아니에요").into()),
        }
    }
}

impl From<sevenz_rust2::Error> for Error {
    fn from(e: sevenz_rust2::Error) -> Self {
        use sevenz_rust2::Error as S;
        match e {
            S::Io(e, _) => Error::Io(e),
            S::PasswordRequired => Error::PasswordRequired,
            S::MaybeBadPassword(_) => Error::WrongPassword,
            S::UnsupportedCompressionMethod(m) => Error::Unsupported(t!("7Z 압축 방식 {m}", m = m)),
            other => {
                let m = other.to_string();
                if m.to_lowercase().contains("password") {
                    Error::WrongPassword
                } else if m.to_lowercase().contains("checksum") || m.to_lowercase().contains("crc") {
                    Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, m))
                } else {
                    // sevenz 의 영어 내부 설명(예: Other("next header offset out of range")) 대신
                    Error::Format(t!("7Z 구조가 손상됐거나 분할 조각이 빠졌어요").into())
                }
            }
        }
    }
}


/// 취소로 읽기·쓰기를 끊을 때 쓰는 입출력 오류
pub fn io_cancelled() -> std::io::Error {
    std::io::Error::other("cancelled")
}

/// 취소로 만든 입출력 오류인가
pub fn is_io_cancelled(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::Other && e.to_string() == "cancelled"
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lzma_garbage_reads_as_corrupt_in_korean() {
        let e = Error::Io(std::io::Error::other("dist overflow"));
        assert!(e.to_string().contains("손상"), "{e}");
        assert!(!e.is_unexpected());
        let e = Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidInput, "rc not finished or lz has pending"));
        assert!(e.to_string().contains("손상"), "{e}");
        assert!(!e.is_unexpected());
        let e = Error::Io(std::io::Error::from(std::io::ErrorKind::StorageFull));
        assert!(e.to_string().contains("공간"));
    }

    #[test]
    fn many_files_confirm_groups_thousands() {
        let s = Error::NeedsConfirm(Ask::Many { count: 1_250_000 }).to_string();
        // 한국어·영어는 쉼표, 독일어는 점, 프랑스·러시아는 좁은/일반 공백. 다른 시험이 언어를 바꿔도 묶임은 남음
        let grouped = s.contains("1,250,000") || s.contains("1.250.000") || s.contains("1 250 000") || s.contains("1 250 000");
        assert!(grouped, "{s}");
    }
}

#[cfg(test)]
mod standalone_tests {
    use super::*;
    #[test]
    fn messages_that_are_not_about_reading_have_no_reading_prefix() {
        for k in STANDALONE {
            let msg = crate::i18n::fill(k, &[("a0", &"x.zip")]);
            assert_eq!(Error::Format(msg.clone()).to_string(), msg, "{k}");
        }
        assert_eq!(Error::Format("ZIP 구조가 손상됐거나 ZIP 파일이 아니에요".into()).to_string(), "압축 파일을 읽을 수 없어요: ZIP 구조가 손상됐거나 ZIP 파일이 아니에요");
        // 모두 실제로 쓰는 문장 (오타로 짝이 어긋나지 않게)
        let src: String = ["open.rs", "compress.rs", "engine.rs", "extract.rs", "preview.rs", "modify.rs", "ziprepair.rs", "pdeflate.rs", "compare.rs", "app/tools.rs"]
            .iter()
            .map(|f| std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(f)).unwrap())
            .collect();
        for k in STANDALONE {
            assert!(src.contains(&format!("t!(\"{k}\"")), "{k}");
        }
    }
}
