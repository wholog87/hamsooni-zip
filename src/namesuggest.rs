//! plan2 4: 내용으로 이름 제안 — 「핵심말_종류_시기」 (예: 제주여행_사진_2019-03). 이름·확장자·날짜만 보고 내용은 읽지 않는다.
//! 제안만 한다(자동으로 바꾸지 않음). 지금 기본 이름이 의미 없을 때만, 세 조각 중 둘 이상 나올 때만.
use crate::tidy::kinds::{kind_of, Kind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// 훑을 최대 파일 수·시간 (압축 창을 늦추지 않게)
const MAX_FILES: usize = 20_000;
const MAX_TIME: Duration = Duration::from_millis(300);
/// 제안 이름 최대 길이 (글자)
pub const MAX_LEN: usize = 60;

/// 의미 없는 폴더 이름 (새 폴더·다운로드·바탕 화면·숫자뿐 …)
pub fn meaningless(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    // 「새 폴더 (2)」 같은 꼬리 번호는 떼고 본다
    let base = match n.rsplit_once(" (") {
        Some((b, tail)) if tail.ends_with(')') && tail[..tail.len() - 1].chars().all(|c| c.is_ascii_digit()) => b.to_string(),
        _ => n.clone(),
    };
    const WORDS: &[&str] = &["새 폴더", "new folder", "newfolder", "downloads", "다운로드", "바탕 화면", "바탕화면", "desktop", "documents", "문서", "새폴더", "untitled folder", "folder", "temp", "tmp", "새 폴더 - 복사본"];
    base.is_empty() || WORDS.contains(&base.as_str()) || base.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '_' || c == ' ')
}

fn kind_word(k: Kind) -> Option<&'static str> {
    Some(match k {
        Kind::Photo => crate::t!("사진"),
        Kind::Video => crate::t!("영상"),
        Kind::Music => crate::t!("음악"),
        Kind::Doc => crate::t!("문서"),
        Kind::Program => crate::t!("프로그램"),
        Kind::Archive => crate::t!("압축 파일"),
        Kind::Code => crate::t!("소스 코드"),
        Kind::Other => return None,
    })
}

/// 못 쓰는 글자·예약 이름·끝 점/빈칸을 고치고 60자로 자른 이름 (빈 이름이면 None)
pub fn safe_name(s: &str) -> Option<String> {
    let mut t: String = s.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) || crate::risky::is_invisible(c) { '_' } else { c }).collect();
    t = t.chars().take(MAX_LEN).collect();
    let t = t.trim_end_matches(['.', ' ']).trim_start().to_string();
    if t.is_empty() || t.chars().all(|c| c == '_') {
        return None;
    }
    let stem = t.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    Some(if reserved { format!("_{t}").chars().take(MAX_LEN).collect() } else { t })
}

/// 이름들의 공통 앞부분 (3글자 이상, 끝의 _ - 빈칸 떼고)
fn common_prefix(names: &[String]) -> Option<String> {
    let first = names.first()?;
    let mut n = first.chars().count();
    for s in &names[1..] {
        n = n.min(first.chars().zip(s.chars()).take_while(|(a, b)| a == b).count());
    }
    let p: String = first.chars().take(n).collect();
    // 번호 앞부분(IMG_0…)은 떼고 본다
    let p = p.trim_end_matches(|c: char| c.is_ascii_digit() || "_- .(".contains(c)).to_string();
    (p.chars().count() >= 3 && !p.chars().all(|c| c.is_ascii_digit())).then_some(p)
}

struct Seen {
    kinds: std::collections::HashMap<Kind, usize>,
    files: usize,
    lo: Option<(i32, u8)>,
    hi: Option<(i32, u8)>,
}

fn visit(p: &Path, s: &mut Seen, start: Instant) {
    if s.files >= MAX_FILES || start.elapsed() > MAX_TIME {
        return;
    }
    let Ok(md) = std::fs::symlink_metadata(p) else { return };
    if md.file_type().is_symlink() {
        return;
    }
    if md.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                visit(&e.path(), s, start);
            }
        }
        return;
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if crate::extract::is_mac_junk(&name) {
        return;
    }
    s.files += 1;
    *s.kinds.entry(kind_of(&name)).or_default() += 1;
    if let Ok(m) = md.modified() {
        let st = crate::platform::system_time_to_stamp(m);
        let ym = (st.year as i32, st.month);
        if st.year > 1980 {
            s.lo = Some(s.lo.map_or(ym, |l| l.min(ym)));
            s.hi = Some(s.hi.map_or(ym, |h| h.max(ym)));
        }
    }
}

/// 제안의 세 조각 (압축 창을 열 때 한 번 훑고, 이름은 그때그때 만든다)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parts {
    pub core: Option<String>,
    pub kind: Option<String>,
    pub period: Option<String>,
}

impl Parts {
    /// `hide_time` = 「정보 지우기」에서 시각을 지움 → 시기 조각을 넣지 않음. 조각이 둘 미만이면 None
    pub fn name(&self, hide_time: bool) -> Option<String> {
        let period = if hide_time { None } else { self.period.clone() };
        let parts: Vec<String> = [self.core.clone(), self.kind.clone(), period].into_iter().flatten().collect();
        if parts.len() < 2 {
            return None;
        }
        safe_name(&parts.join("_"))
    }
}

/// 제안 이름 (확장자 없이)
pub fn suggest(inputs: &[PathBuf], hide_time: bool) -> Option<String> {
    parts(inputs)?.name(hide_time)
}

/// 제안 조각 (제안할 상황이 아니면 None)
pub fn parts(inputs: &[PathBuf]) -> Option<Parts> {
    let name_of = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // 언제: 여러 개를 골랐거나, 폴더 하나인데 이름이 의미 없을 때만
    match inputs {
        [] => return None,
        [one] if !one.is_dir() || !meaningless(&name_of(one)) => return None,
        _ => {}
    }
    // 핵심말: 공통 부모 폴더 이름(의미 있을 때) → 고른 것(폴더 하나면 그 안) 이름의 공통 앞부분
    let parent = inputs[0].parent().map(name_of).filter(|n| !n.is_empty());
    let same_parent = inputs.iter().all(|p| p.parent() == inputs[0].parent());
    let mut core = if inputs.len() > 1 && same_parent { parent.filter(|n| !meaningless(n)) } else { None };
    if core.is_none() {
        let names: Vec<String> = if inputs.len() == 1 {
            std::fs::read_dir(&inputs[0]).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).take(1000).collect()).unwrap_or_default()
        } else {
            inputs.iter().map(|p| name_of(p)).collect()
        };
        let stems: Vec<String> = names.iter().filter(|n| !crate::extract::is_mac_junk(n)).map(|n| n.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or_else(|| n.clone())).collect();
        if stems.len() >= 2 {
            core = common_prefix(&stems);
        }
    }
    let mut seen = Seen { kinds: Default::default(), files: 0, lo: None, hi: None };
    let start = Instant::now();
    for p in inputs {
        visit(p, &mut seen, start);
    }
    if seen.files == 0 {
        return None;
    }
    // 종류: 80% 이상이 한 종류일 때만
    let kind = seen.kinds.iter().max_by_key(|(_, n)| **n).filter(|(_, n)| **n * 10 >= seen.files * 8).and_then(|(k, _)| kind_word(*k));
    // 시기: 같은 달 2019-03, 같은 해 2019, 여러 해면 없음 (날짜 모양은 언어와 상관없이 연-월)
    let period = match (seen.lo, seen.hi) {
        (Some(a), Some(b)) if a == b => Some(format!("{:04}-{:02}", a.0, a.1)),
        (Some(a), Some(b)) if a.0 == b.0 => Some(format!("{:04}", a.0)),
        _ => None,
    };
    Some(Parts { core, kind: kind.map(str::to_string), period })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn base(tag: &str) -> PathBuf {
        let b = std::env::temp_dir().join(format!("hz-name-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&b);
        fs::create_dir_all(&b).unwrap();
        b
    }

    fn at(y: i32, m: u32) -> std::time::SystemTime {
        // 그달 15일 정오 (시간대 차이로 달이 바뀌지 않게)
        let days = {
            let (y, m) = (y as i64, m as i64);
            let a = (14 - m) / 12;
            let yy = y + 4800 - a;
            let mm = m + 12 * a - 3;
            15 + (153 * mm + 2) / 5 + 365 * yy + yy / 4 - yy / 100 + yy / 400 - 32045 - 2440588
        };
        std::time::UNIX_EPOCH + Duration::from_secs((days * 86400 + 43200) as u64)
    }

    fn photos(dir: &Path, n: usize, y: i32, m: u32) {
        fs::create_dir_all(dir).unwrap();
        for i in 0..n {
            let p = dir.join(format!("IMG_{i:04}.jpg"));
            fs::write(&p, b"x").unwrap();
            fs::File::options().write(true).open(&p).unwrap().set_modified(at(y, m)).unwrap();
        }
    }

    /// 시험 #11: 「새 폴더」에 2019년 3월 사진 340장 → …_사진_2019-03 (핵심말은 IMG 공통 앞부분)
    #[test]
    fn suggests_kind_and_month() {
        let b = base("s11");
        let d = b.join("새 폴더");
        photos(&d, 340, 2019, 3);
        let s = suggest(std::slice::from_ref(&d), false).unwrap();
        assert_eq!(s, "IMG_사진_2019-03");
        // 여러 파일을 골랐고 부모 폴더 이름이 의미 있으면 그 이름
        let trip = b.join("제주여행");
        photos(&trip, 3, 2019, 3);
        let picks: Vec<PathBuf> = (0..3).map(|i| trip.join(format!("IMG_{i:04}.jpg"))).collect();
        assert_eq!(suggest(&picks, false).unwrap(), "제주여행_사진_2019-03");
        // 시각 통일을 켜면 시기 조각 없음
        assert_eq!(suggest(&picks, true).unwrap(), "제주여행_사진");
        let _ = fs::remove_dir_all(&b);
    }

    /// 시험 #12: 의미 있는 폴더 이름·조각 하나뿐 → 제안 없음
    #[test]
    fn no_suggestion_when_name_is_fine_or_one_piece() {
        let b = base("s12");
        let d = b.join("제주여행");
        photos(&d, 5, 2019, 3);
        assert_eq!(suggest(std::slice::from_ref(&d), false), None, "의미 있는 폴더 하나");
        // 새 폴더 안에 종류가 섞이고 여러 해 · 공통 앞부분 없음 → 조각 0~1개
        let n = b.join("New folder");
        fs::create_dir_all(&n).unwrap();
        for (i, (name, y)) in [("a.txt", 2018), ("b.jpg", 2020), ("c.mp4", 2022)].iter().enumerate() {
            let p = n.join(name);
            fs::write(&p, [i as u8]).unwrap();
            fs::File::options().write(true).open(&p).unwrap().set_modified(at(*y, 1)).unwrap();
        }
        assert_eq!(suggest(std::slice::from_ref(&n), false), None);
        assert_eq!(suggest(&[b.join("없음.txt")], false), None);
        assert!(meaningless("새 폴더 (2)") && meaningless("20240101") && meaningless("Downloads") && !meaningless("견적서"));
        let _ = fs::remove_dir_all(&b);
    }

    /// 시험 #13: 못 쓰는 글자·예약 이름·긴 이름 → 안전한 이름, 60자 이하
    #[test]
    fn safe_names() {
        assert_eq!(safe_name("a:b*c?").as_deref(), Some("a_b_c_"));
        assert_eq!(safe_name("CON").as_deref(), Some("_CON"));
        assert_eq!(safe_name("com1.사진").as_deref(), Some("_com1.사진"));
        assert_eq!(safe_name("이름. . ").as_deref(), Some("이름"));
        assert_eq!(safe_name("\u{202E}abc").as_deref(), Some("_abc"));
        assert_eq!(safe_name(":::"), None);
        let long = "가".repeat(100);
        assert_eq!(safe_name(&long).unwrap().chars().count(), MAX_LEN);
    }
}
