//! plan2 1: 정리 창의 「압축 파일 속 파일 이름으로 찾기」. 찾기를 끝낸 압축 파일들의 목록을 다시 읽어 이름만 맞춰 본다
//! (내용은 읽지 않음, 아무것도 저장하지 않음). 압축 안의 압축은 열지 않고, 이름까지 암호인 것·클라우드 전용은 건너뛴다.
use super::{read_listing, Note};
use crate::model::{Control, EntryKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::Instant;
use unicode_normalization::UnicodeNormalization;

/// 보여 줄 최대 결과
pub const MAX_HITS: usize = 1_000;
/// 입력이 멈추고 이만큼 지나면 찾기 시작
pub const DEBOUNCE_MS: u64 = 400;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Word {
    /// 경로 어디든 들어 있으면 (소문자·NFC)
    Sub(String),
    /// `*.pdf` 처럼 * ? 가 있으면 파일 이름 전체와 맞춰 봄
    Glob(Vec<char>),
}

/// 찾을 낱말들 (모두 맞아야 함)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    words: Vec<Word>,
}

fn fold(s: &str) -> String {
    crate::casefold::fold(&s.nfc().collect::<String>())
}

impl Query {
    /// 빈칸으로 나눈 낱말들. 빈 질문이면 None
    pub fn parse(s: &str) -> Option<Query> {
        let words: Vec<Word> = s
            .split_whitespace()
            .map(|w| {
                let f = fold(&w.replace('\\', "/"));
                if f.contains(['*', '?']) {
                    Word::Glob(f.chars().collect())
                } else {
                    Word::Sub(f)
                }
            })
            .filter(|w| !matches!(w, Word::Sub(s) if s.is_empty()) && !matches!(w, Word::Glob(g) if g.iter().all(|c| *c == '*')))
            .collect();
        (!words.is_empty()).then_some(Query { words })
    }

    /// 맞으면 굵게 보일 범위들 (원래 `path` 의 바이트 범위)
    pub fn matches(&self, path: &str) -> Option<Vec<(usize, usize)>> {
        // 글자마다 소문자로 바꾸면서 원래 바이트 위치를 기억
        let nfc: String = path.nfc().collect();
        let src: &str = &nfc;
        let mut low = String::with_capacity(src.len());
        let mut map: Vec<usize> = Vec::with_capacity(src.len() + 1); // low 바이트 → src 바이트
        let mut chars = src.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c == 'i' && chars.peek().is_some_and(|(_, n)| *n == '\u{0307}') {
                chars.next();
            }
            for l in crate::casefold::fold_char(c) {
                let before = low.len();
                low.push(l);
                map.extend(std::iter::repeat_n(i, low.len() - before));
            }
        }
        map.push(src.len());
        let name_start = low.rfind('/').map_or(0, |i| i + 1);
        let mut marks = Vec::new();
        for w in &self.words {
            match w {
                Word::Sub(s) => {
                    let at = low.find(s.as_str())?;
                    marks.push((map[at], map[at + s.len()]));
                }
                Word::Glob(g) => {
                    let name: Vec<char> = low[name_start..].chars().collect();
                    if !glob(g, &name) {
                        return None;
                    }
                    marks.push((map[name_start], src.len()));
                }
            }
        }
        // NFC 로 바뀌었으면 범위가 원래 문자열과 다를 수 있음 → 원래 문자열 길이에 맞춤
        if nfc != path {
            return Some(Vec::new());
        }
        marks.sort();
        Some(marks)
    }
}

fn glob(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

/// 찾을 압축 파일 하나
#[derive(Clone, Debug)]
pub struct Target {
    /// 정리 창 줄 번호
    pub row: usize,
    pub path: PathBuf,
    /// 클라우드 전용 (건너뜀)
    pub cloud: bool,
}

/// 어디서 맞았는지. 이름·폴더를 먼저 보여 주고, 안 항목은 이어서 채운다
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HitKind {
    Name,
    Folder,
    Entry,
}

/// 압축 파일을 살펴본 뒤 줄에 붙는 표시 (암호를 묻지 않음)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchNote {
    /// 내용은 암호, 이름은 볼 수 있음
    Encrypted,
    /// 깨져서 안은 못 봄
    Broken,
    /// 이름까지 잠김 (머리글이 암호인 7z·RAR 등)
    NamesLocked,
}

impl SearchNote {
    pub fn stronger(self, other: SearchNote) -> SearchNote {
        self.max(other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub row: usize,
    pub entry: String,
    pub marks: Vec<(usize, usize)>,
    /// 읽을 수 있는 목차에서 찾은 결과 (화면에 「목차 있음」)
    pub indexed: bool,
    pub kind: HitKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// 이름까지 암호라 못 본 압축 파일
    pub locked: usize,
    /// 그중 목차 비공개(잠긴 목차)
    pub index_locked: usize,
    /// 안에 압축 파일이 있었음 (열지 않음)
    pub nested: usize,
    pub cloud: usize,
    pub failed: usize,
    /// 목차 없이 파일 목록으로 읽은 압축 파일(줄 번호). 「목차 넣기」를 권할 후보 (이름이 하나라도 있는 것)
    pub plain_rows: Vec<usize>,
    /// 1,000개를 넘어서 멈춤
    pub too_many: bool,
    pub hits: usize,
    pub ms: u64,
}

pub enum Ev {
    Progress { done: usize, total: usize },
    Hits(Vec<Hit>),
    /// 이 압축 파일에 대한 표시 (암호 있음·이름 잠김·깨짐)
    Note { row: usize, note: SearchNote },
    Done(Stats),
}

/// 찾기 대상 폴더부터 압축 파일 바로 위까지의 폴더 경로 (`/` 로 이음)
fn folder_match_path(path: &Path, root: &Path) -> String {
    let Some(parent) = path.parent() else { return String::new() };
    if !root.as_os_str().is_empty() {
        let mut parts: Vec<String> = Vec::new();
        if let Some(n) = root.file_name() {
            let s = n.to_string_lossy();
            if !s.is_empty() && s != "/" && !s.ends_with(':') {
                parts.push(s.into_owned());
            }
        }
        if let Ok(rel) = parent.strip_prefix(root) {
            for c in rel.components() {
                let s = c.as_os_str().to_string_lossy();
                if !s.is_empty() && s != "." {
                    parts.push(s.into_owned());
                }
            }
        } else if let Some(n) = parent.file_name() {
            parts.push(n.to_string_lossy().into_owned());
        }
        return parts.join("/");
    }
    parent.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// 압축 파일 이름·들어 있는 폴더 이름이 낱말과 맞으면 줄. 목록은 읽지 않음
pub fn name_folder_hits(path: &Path, root: &Path, row: usize, q: &Query) -> Vec<Hit> {
    let mut out = Vec::new();
    if let Some(name) = path.file_name() {
        let s = name.to_string_lossy();
        if let Some(marks) = q.matches(&s) {
            out.push(Hit { row, entry: s.into_owned(), marks, indexed: false, kind: HitKind::Name });
        }
    }
    let folder = folder_match_path(path, root);
    if !folder.is_empty() {
        if let Some(marks) = q.matches(&folder) {
            out.push(Hit { row, entry: folder, marks, indexed: false, kind: HitKind::Folder });
        }
    }
    out
}

/// 찾기 (취소되면 Done 없이 끝남). 낮은 우선순위 일꾼 몇 개가 나눠 읽는다
pub fn search(targets: &[Target], q: &Query, ctl: &Control, tx: &Sender<Ev>) {
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let hits = AtomicUsize::new(0);
    let stats = std::sync::Mutex::new(Stats::default());
    // 네트워크 폴더가 섞여 있으면 하나씩만 (서버를 여러 일꾼이 한꺼번에 두드리지 않게)
    let net = targets.iter().any(|t| crate::platform::is_network_path(&t.path));
    let workers = if net { 1 } else { std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4) };
    let total = targets.len();
    std::thread::scope(|s| {
        for _ in 0..workers {
            let tx = tx.clone();
            s.spawn(|| {
                let tx = tx;
                crate::platform::lower_current_thread_priority();
                loop {
                    if ctl.is_cancelled() || hits.load(Ordering::Relaxed) >= MAX_HITS {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(t) = targets.get(i) else { return };
                    let mut found = Vec::new();
                    if t.cloud {
                        stats.lock().unwrap_or_else(|e| e.into_inner()).cloud += 1;
                    } else {
                        match crate::compress::read_front_index(&t.path) {
                            crate::compress::FrontIndex::Locked => {
                                let mut st = stats.lock().unwrap_or_else(|e| e.into_inner());
                                st.locked += 1;
                                st.index_locked += 1;
                                let _ = tx.send(Ev::Note { row: t.row, note: SearchNote::NamesLocked });
                            }
                            crate::compress::FrontIndex::Names(names) => {
                                collect_hits(&names.iter().map(|s| s.as_str()).collect::<Vec<_>>(), true, t.row, q, &mut found, &stats);
                            }
                            crate::compress::FrontIndex::None => match read_listing(&t.path) {
                                Ok(l) => {
                                    if l.entries.iter().any(|e| e.encrypted) {
                                        let _ = tx.send(Ev::Note { row: t.row, note: SearchNote::Encrypted });
                                    }
                                    let paths: Vec<&str> = l.entries.iter().filter(|e| e.kind == EntryKind::File).map(|e| e.path.as_str()).collect();
                                    collect_hits(&paths, false, t.row, q, &mut found, &stats);
                                    // 목차 넣기를 권할 후보: 목차를 넣을 수 있는 형식(ZIP·7Z·RAR)만
                                    if !paths.is_empty() && crate::indexold::OldKind::of(&t.path).is_some() {
                                        stats.lock().unwrap_or_else(|e| e.into_inner()).plain_rows.push(t.row);
                                    }
                                }
                                Err(Note::NamesHidden) => {
                                    stats.lock().unwrap_or_else(|e| e.into_inner()).locked += 1;
                                    let _ = tx.send(Ev::Note { row: t.row, note: SearchNote::NamesLocked });
                                }
                                Err(_) => {
                                    stats.lock().unwrap_or_else(|e| e.into_inner()).failed += 1;
                                    let _ = tx.send(Ev::Note { row: t.row, note: SearchNote::Broken });
                                }
                            },
                        }
                    }
                    if !found.is_empty() {
                        let before = hits.fetch_add(found.len(), Ordering::Relaxed);
                        if before >= MAX_HITS {
                            stats.lock().unwrap_or_else(|e| e.into_inner()).too_many = true;
                            return;
                        }
                        if before + found.len() > MAX_HITS {
                            found.truncate(MAX_HITS - before);
                            stats.lock().unwrap_or_else(|e| e.into_inner()).too_many = true;
                        }
                        let _ = tx.send(Ev::Hits(found));
                    }
                    let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                    let _ = tx.send(Ev::Progress { done: d, total });
                }
            });
        }
    });
    if ctl.is_cancelled() {
        return;
    }
    let mut st = stats.into_inner().unwrap_or_else(|e| e.into_inner());
    st.plain_rows.sort_unstable();
    st.hits = hits.load(Ordering::Relaxed).min(MAX_HITS);
    st.ms = start.elapsed().as_millis() as u64;
    let _ = tx.send(Ev::Done(st));
}


fn collect_hits(paths: &[&str], indexed: bool, row: usize, q: &Query, found: &mut Vec<Hit>, stats: &std::sync::Mutex<Stats>) {
    let mut nested = false;
    for path in paths {
        if crate::extract::is_mac_junk(path) || crate::compress::is_ai_index_name(path) {
            continue;
        }
        let lower = path.to_ascii_lowercase();
        if super::EXTS.iter().any(|x| lower.ends_with(&format!(".{x}"))) {
            nested = true;
        }
        if let Some(marks) = q.matches(path) {
            found.push(Hit { row, entry: (*path).to_string(), marks, indexed, kind: HitKind::Entry });
        }
    }
    if nested {
        stats.lock().unwrap_or_else(|e| e.into_inner()).nested += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_rules() {
        let q = Query::parse("  보고서  ").unwrap();
        assert_eq!(q.matches("문서/2024 보고서.hwp"), Some(vec![("문서/2024 ".len(), "문서/2024 보고서".len())]));
        assert!(q.matches("문서/계획.hwp").is_none());
        // 대소문자 무시·여러 낱말 모두
        let q = Query::parse("REPORT 2024").unwrap();
        assert!(q.matches("docs/Report-2024.PDF").is_some());
        assert!(q.matches("docs/Report-2023.PDF").is_none());
        // *.pdf 는 파일 이름 전체
        let q = Query::parse("*.pdf").unwrap();
        assert!(q.matches("a/b/c.PDF").is_some());
        assert!(q.matches("a.pdf/c.txt").is_none());
        // 경로도 찾음, \ 는 / 로
        let q = Query::parse("사진\\2019").unwrap();
        assert!(q.matches("여행/사진/2019/a.jpg").is_some());
        // NFD 로 저장된 이름(맥)도 NFC 로 찾음
        let nfd: String = "한글.txt".nfd().collect();
        assert!(Query::parse("한글").unwrap().matches(&nfd).is_some());
        assert!(Query::parse("   ").is_none() && Query::parse("*").is_none());
        // 소문자로 바꾸면 길이가 바뀌는 글자도 범위가 맞음
        let q = Query::parse("ss").unwrap();
        let p = "İİ/ss.txt";
        let m = q.matches(p).unwrap();
        assert_eq!(&p[m[0].0..m[0].1], "ss");
    }

    #[test]
    fn name_and_folder_and_empty_query() {
        assert!(Query::parse("").is_none() && Query::parse("   ").is_none());
        let q = Query::parse("해바라기").unwrap();
        let root = Path::new("/tmp/사진첩");
        // 원래 시험 입력 「해바라기씨.zip」 그대로 (귀여운 낱말은 tone.rs 상수로만 씀)
        let name = format!("{}.zip", crate::tone::SUNFLOWER_SEED);
        let path = root.join("여름").join(&name);
        let hits = name_folder_hits(&path, root, 3, &q);
        assert!(hits.iter().any(|h| h.kind == HitKind::Name && h.entry == name), "{hits:?}");
        let qf = Query::parse("여름").unwrap();
        let hits = name_folder_hits(&path, root, 3, &qf);
        assert!(hits.iter().any(|h| h.kind == HitKind::Folder && h.entry.contains("여름")), "{hits:?}");
        let qn = Query::parse("PHOTO").unwrap();
        let hits = name_folder_hits(&root.join("Photo.ZIP"), root, 0, &qn);
        assert!(hits.iter().any(|h| h.kind == HitKind::Name), "라틴 글자는 대소문자를 가리지 않음: {hits:?}");
    }
}
