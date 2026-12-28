//! 압축 파일 내부를 탐색기처럼 보기 위한 UI 비의존 로직: 폴더 이동 / 검색 / 정렬.
//! 결과(Vec<Row>)는 폴더·검색어·정렬이 바뀔 때만 다시 만들고, 화면은 보이는 행만 그린다.

use crate::t;
use std::collections::HashMap;

use crate::model::{EntryInfo, EntryKind, Stamp};

#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    /// 압축 파일 안의 전체 경로 ('/' 구분)
    pub full_path: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub compressed: Option<u64>,
    pub modified: Option<Stamp>,
    /// 소문자 확장자 ("" 가능)
    pub ext: String,
}

impl Row {
    /// 탐색기식 종류 이름
    pub fn type_label(&self) -> String {
        if self.is_dir {
            t!("파일 폴더").to_string()
        } else if self.ext.is_empty() {
            t!("파일").to_string()
        } else {
            t!("{a0} 파일", a0 = self.ext.to_uppercase())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Date,
    Type,
}

pub fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// 현재 폴더(`cwd`, "" = 루트)의 내용. `query` 가 비어 있지 않으면 압축 파일 전체에서 이름 검색.
/// 이름 검색 결과에 내용 검색으로 찾은 경로를 합친다. 이미 있는 줄은 넣지 않는다.
pub fn add_search_paths(entries: &[EntryInfo], rows: &mut Vec<Row>, extra: &std::collections::BTreeSet<String>) {
    let have: std::collections::HashSet<String> = rows.iter().map(|r| r.full_path.clone()).collect();
    for e in entries {
        if e.kind == EntryKind::Dir || !extra.contains(&e.path) || have.contains(&e.path) {
            continue;
        }
        let name = e.path.rsplit('/').next().unwrap_or(&e.path);
        let mut r = file_row(name, e);
        r.name = e.path.clone();
        rows.push(r);
    }
}

pub fn list_rows(entries: &[EntryInfo], cwd: &str, query: &str, key: SortKey, ascending: bool) -> Vec<Row> {
    let mut rows = if query.trim().is_empty() {
        list_dir(entries, cwd)
    } else {
        search(entries, query.trim())
    };
    sort_rows(&mut rows, key, ascending);
    rows
}

fn list_dir(entries: &[EntryInfo], cwd: &str) -> Vec<Row> {
    let prefix = if cwd.is_empty() { String::new() } else { format!("{cwd}/") };
    let mut dirs: HashMap<String, Row> = HashMap::new();
    let mut files: Vec<Row> = Vec::new();
    for e in entries {
        let Some(rest) = e.path.strip_prefix(prefix.as_str()) else { continue };
        if rest.is_empty() {
            continue;
        }
        match rest.split_once('/') {
            Some((first, _)) => {
                // 하위 폴더 (명시적 폴더 항목이 없어도 경로로부터 만들어 냄)
                let r = dirs.entry(first.to_string()).or_insert_with(|| Row {
                    name: first.to_string(),
                    full_path: format!("{prefix}{first}"),
                    is_dir: true,
                    size: None,
                    compressed: None,
                    modified: None,
                    ext: String::new(),
                });
                if rest.len() == first.len() + 1 {
                    r.modified = r.modified.or(e.modified);
                }
            }
            None => {
                if e.kind == EntryKind::Dir {
                    let r = dirs.entry(rest.to_string()).or_insert_with(|| Row {
                        name: rest.to_string(),
                        full_path: e.path.clone(),
                        is_dir: true,
                        size: None,
                        compressed: None,
                        modified: None,
                        ext: String::new(),
                    });
                    r.modified = r.modified.or(e.modified);
                } else {
                    files.push(file_row(rest, e));
                }
            }
        }
    }
    let mut rows: Vec<Row> = dirs.into_values().collect();
    rows.extend(files);
    rows
}

fn file_row(name: &str, e: &EntryInfo) -> Row {
    Row {
        name: name.to_string(),
        full_path: e.path.clone(),
        is_dir: false,
        size: Some(e.size),
        compressed: if e.compressed > 0 { Some(e.compressed) } else { None },
        modified: e.modified,
        ext: ext_of(name),
    }
}

fn search(entries: &[EntryInfo], q: &str) -> Vec<Row> {
    let q = crate::casefold::fold(q);
    // 글자를 칠 때마다 다시 돌므로 항목마다 새 문자열을 잡지 않고 버퍼 하나를 다시 쓴다
    let mut folded = String::new();
    entries
        .iter()
        .filter_map(|e| {
            // 경로 전체(폴더 이름 포함)에서 찾음
            folded.clear();
            crate::casefold::fold_into(&e.path, &mut folded);
            if !folded.contains(q.as_str()) {
                return None;
            }
            let name = e.path.rsplit('/').next().unwrap_or(&e.path);
            Some(if e.kind == EntryKind::Dir {
                Row {
                    name: e.path.clone(), // 검색 결과에서는 경로 전체를 이름으로 보여줌
                    full_path: e.path.clone(),
                    is_dir: true,
                    size: None,
                    compressed: None,
                    modified: e.modified,
                    ext: String::new(),
                }
            } else {
                let mut r = file_row(name, e);
                r.name = e.path.clone();
                r
            })
        })
        .collect()
}

pub fn sort_rows(rows: &mut [Row], key: SortKey, ascending: bool) {
    if key == SortKey::Type {
        return sort_rows_by_type(rows, ascending);
    }
    rows.sort_by(|a, b| {
        // 폴더는 항상 위 (탐색기와 동일)
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            let ord = match key {
                SortKey::Name => natural_cmp(&a.name, &b.name),
                SortKey::Size => a.size.cmp(&b.size).then_with(|| natural_cmp(&a.name, &b.name)),
                SortKey::Date => a.modified.cmp(&b.modified).then_with(|| natural_cmp(&a.name, &b.name)),
                SortKey::Type => crate::casefold::fold(&a.type_label())
                    .cmp(&crate::casefold::fold(&b.type_label()))
                    .then_with(|| natural_cmp(&a.name, &b.name)),
            };
            if ascending { ord } else { ord.reverse() }
        })
    });
}

/// 종류 정렬: 종류 이름(번역·접기)을 줄마다 한 번만 만들어 두고 비교한다.
/// 예전엔 비교할 때마다 두 줄의 종류 이름을 새로 만들어 줄이 많으면 눈에 띄게 멈췄음. 순서는 같음(안정 정렬).
fn sort_rows_by_type(rows: &mut [Row], ascending: bool) {
    let mut keyed: Vec<(String, Row)> = rows
        .iter_mut()
        .map(|r| {
            let k = crate::casefold::fold(&r.type_label());
            let row = std::mem::replace(r, Row { name: String::new(), full_path: String::new(), is_dir: false, size: None, compressed: None, modified: None, ext: String::new() });
            (k, row)
        })
        .collect();
    keyed.sort_by(|(ka, a), (kb, b)| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            let ord = ka.cmp(kb).then_with(|| natural_cmp(&a.name, &b.name));
            if ascending { ord } else { ord.reverse() }
        })
    });
    for (slot, (_, row)) in rows.iter_mut().zip(keyed) {
        *slot = row;
    }
}

/// 대소문자 무시 + 숫자 덩어리는 크기로 비교 (file2 < file10)
/// 정렬에서 아주 많이 불리므로 새 문자열을 만들지 않는다. ASCII 글자는 바로 비교하고, 그 밖의 글자만 접기 규칙을 쓴다.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0usize, 0usize);
    loop {
        let (x, y) = match (ab.get(i), bb.get(j)) {
            (None, None) => return Equal,
            (None, _) => return Less,
            (_, None) => return Greater,
            (Some(&x), Some(&y)) => (x, y),
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let si = i;
            while ab.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            let sj = j;
            while bb.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            let ta = trim_zeros(&ab[si..i]);
            let tb = trim_zeros(&bb[sj..j]);
            let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
            if o != Equal {
                return o;
            }
            continue;
        }
        if x.is_ascii() && y.is_ascii() {
            // ASCII 는 접기 결과가 소문자 한 글자 (I·i → i 포함)
            let o = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
            if o != Equal {
                return o;
            }
            i += 1;
            j += 1;
            continue;
        }
        // i·j 는 항상 글자 경계 (숫자·ASCII 는 한 바이트씩만 건넘)
        let (Some(cx), Some(cy)) = (a[i..].chars().next(), b[j..].chars().next()) else { return Equal };
        let o = crate::casefold::fold_char(cx).cmp(crate::casefold::fold_char(cy));
        if o != Equal {
            return o;
        }
        i += cx.len_utf8();
        j += cy.len_utf8();
    }
}

fn trim_zeros(d: &[u8]) -> &[u8] {
    let k = d.iter().take_while(|&&c| c == b'0').count();
    &d[k..]
}

/// 예전 자연 정렬 (새 비교와 결과가 같은지 시험할 때만 씀)
#[cfg(test)]
fn natural_cmp_reference(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Equal,
            (None, _) => return Less,
            (_, None) => return Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = ai.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    ai.next();
                }
                let mut nb = String::new();
                while let Some(c) = bi.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(c);
                    bi.next();
                }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                // 로캘 없는 접기 (터키어 İ/ı 포함). to_lowercase 는 İ 를 i+점 두 글자로 풀어 순서가 흔들림
                let o = crate::casefold::fold_char(x).cmp(crate::casefold::fold_char(y));
                if o != Equal {
                    return o;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

/// 목록에 오른쪽-왼쪽 글자(아랍·히브리) 이름이 나와도, 앞뒤에 LRM 을 넣어 확장자가 오른쪽에 머물게 함.
/// 화면에만 쓰고, 저장·풀기 이름은 그대로 둔다. 화면 배치(UI) 자체는 왼쪽-오른쪽 그대로.
pub fn display_name(name: &str) -> std::borrow::Cow<'_, str> {
    if name.chars().any(is_rtl_char) {
        std::borrow::Cow::Owned(format!("\u{200E}{name}\u{200E}"))
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}

fn is_rtl_char(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

/// 오른쪽-왼쪽 이름이 있으면 마지막 확장자를 떼어, 목록에서 따로(왼쪽-오른쪽) 그리게 한다.
pub fn filename_parts(name: &str) -> (&str, &str) {
    if !name.chars().any(is_rtl_char) {
        return (name, "");
    }
    match name.rfind('.') {
        Some(i) if i > 0 && !name[i + 1..].contains(['/', '\\']) => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// "a/b/c" → "a/b", "a" → ""
pub fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SalvageHealth;

    fn e(path: &str, kind: EntryKind, size: u64) -> EntryInfo {
        EntryInfo { path: path.into(), kind, size, compressed: size / 2, modified: None, encrypted: false, weak_crypto: false, attrs: 0, crc32: None, salvage: SalvageHealth::Unchecked }
    }

    fn sample() -> Vec<EntryInfo> {
        vec![
            e("readme.txt", EntryKind::File, 10),
            e("docs", EntryKind::Dir, 0),
            e("docs/a.md", EntryKind::File, 5),
            e("docs/img/x.png", EntryKind::File, 500), // 'docs/img' 폴더 항목 없음 → 경로에서 만들어 냄
            e("file10.txt", EntryKind::File, 1),
            e("file2.txt", EntryKind::File, 2),
        ]
    }

    #[test]
    fn root_listing_folders_first_natural_sort() {
        let rows = list_rows(&sample(), "", "", SortKey::Name, true);
        let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["docs", "file2.txt", "file10.txt", "readme.txt"]);
        assert!(rows[0].is_dir);
    }

    #[test]
    fn navigate_into_implicit_folder() {
        let rows = list_rows(&sample(), "docs", "", SortKey::Name, true);
        let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["img", "a.md"]);
        assert_eq!(rows[0].full_path, "docs/img");
        let rows = list_rows(&sample(), "docs/img", "", SortKey::Name, true);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].type_label(), "PNG 파일");
        assert_eq!(parent_of("docs/img"), "docs");
        assert_eq!(parent_of("docs"), "");
    }

    #[test]
    fn sort_by_size_desc_keeps_folders_on_top() {
        let rows = list_rows(&sample(), "", "", SortKey::Size, false);
        assert!(rows[0].is_dir);
        assert_eq!(rows[1].name, "readme.txt"); // 10바이트가 가장 큼
    }

    #[test]
    fn search_is_recursive_and_case_insensitive() {
        let rows = list_rows(&sample(), "", "PNG", SortKey::Name, true);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].full_path, "docs/img/x.png");
        assert!(list_rows(&sample(), "", "zzz", SortKey::Name, true).is_empty());
        // 폴더 경로로도 찾음
        let by_folder = list_rows(&sample(), "", "docs", SortKey::Name, true);
        let paths: Vec<_> = by_folder.iter().map(|r| r.full_path.as_str()).collect();
        assert!(paths.contains(&"docs"), "{paths:?}");
        assert!(paths.contains(&"docs/a.md"), "{paths:?}");
        assert!(paths.contains(&"docs/img/x.png"), "{paths:?}");
        assert!(!paths.contains(&"readme.txt"), "{paths:?}");
        let by_img = list_rows(&sample(), "", "img", SortKey::Name, true);
        assert!(by_img.iter().any(|r| r.full_path == "docs/img/x.png"), "{:?}", by_img.iter().map(|r| r.full_path.as_str()).collect::<Vec<_>>());
    }

    #[test]
    fn content_hits_are_merged_with_name_search() {
        let mut rows = list_rows(&sample(), "", "zzz", SortKey::Name, true);
        assert!(rows.is_empty());
        let mut extra = std::collections::BTreeSet::new();
        extra.insert("docs/a.md".into());
        extra.insert("없는파일.bin".into());
        add_search_paths(&sample(), &mut rows, &extra);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].full_path, "docs/a.md");
        add_search_paths(&sample(), &mut rows, &extra);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn search_and_sort_treat_turkish_i_as_the_same() {
        let entries = vec![
            e("İstanbul.txt", EntryKind::File, 10),
            e("ia.txt", EntryKind::File, 3),
            e("ıstanbul.md", EntryKind::File, 4),
            e("docs/Fotoğraf.png", EntryKind::File, 8),
        ];
        let rows = list_rows(&entries, "", "ISTANBUL", SortKey::Name, true);
        let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
        assert!(names.contains(&"İstanbul.txt"), "{names:?}");
        assert!(names.contains(&"ıstanbul.md"), "{names:?}");
        assert!(!names.contains(&"ia.txt"), "{names:?}");
        // 로캘 없는 자연 정렬: İ 와 i 는 같은 자리, 숫자 덩어리는 크기 순
        assert_eq!(natural_cmp("İstanbul", "istanbul"), std::cmp::Ordering::Equal);
        assert_eq!(natural_cmp("ıstanbul", "Istanbul"), std::cmp::Ordering::Equal);
        assert_eq!(natural_cmp("file2.txt", "file10.txt"), std::cmp::Ordering::Less);
        assert_eq!(natural_cmp("Ä.txt", "ä.txt"), std::cmp::Ordering::Equal);
    }

    /// 빨라진 자연 정렬이 예전 비교와 모든 경우에 같은 순서를 내는지 (숫자 덩어리·앞자리 0·터키어 i·결합 점·한글·ß)
    #[test]
    fn natural_cmp_matches_the_old_comparison() {
        let alphabet: Vec<char> = "aAbZz0019 ._-İıIiÄäß가나힣\u{0307}éÉ😀".chars().collect();
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut words: Vec<String> = vec!["".into(), "0".into(), "00".into(), "file2".into(), "file10".into(), "file010".into(), "File2.TXT".into()];
        for _ in 0..3000 {
            let n = (next() % 9) as usize;
            words.push((0..n).map(|_| alphabet[(next() % alphabet.len() as u64) as usize]).collect());
        }
        for a in &words {
            for b in words.iter().step_by(7) {
                assert_eq!(natural_cmp(a, b), natural_cmp_reference(a, b), "{a:?} vs {b:?}");
            }
        }
    }

    /// 종류 정렬은 줄마다 종류 이름을 한 번만 만들어도 예전(비교마다 만들기)과 같은 순서
    #[test]
    fn type_sort_keeps_the_old_order() {
        let mut entries = Vec::new();
        for (i, n) in ["b.TXT", "a.txt", "c.Png", "noext", "Z.zip", "y.ZIP", "dir/x", "dir2/y", "k.7z", "file10.txt", "file2.txt", "İ.txt"].iter().enumerate() {
            entries.push(e(n, EntryKind::File, i as u64));
        }
        entries.push(e("dir3", EntryKind::Dir, 0));
        for asc in [true, false] {
            let mut rows = list_rows(&entries, "", "", SortKey::Name, true);
            let mut old = rows.clone();
            sort_rows(&mut rows, SortKey::Type, asc);
            old.sort_by(|a, b| {
                b.is_dir.cmp(&a.is_dir).then_with(|| {
                    let ord = crate::casefold::fold(&a.type_label()).cmp(&crate::casefold::fold(&b.type_label())).then_with(|| natural_cmp_reference(&a.name, &b.name));
                    if asc { ord } else { ord.reverse() }
                })
            });
            let got: Vec<_> = rows.iter().map(|r| r.full_path.as_str()).collect();
            let want: Vec<_> = old.iter().map(|r| r.full_path.as_str()).collect();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn rtl_filename_gets_bidi_isolation_for_display_only() {
        let n = "ملف.txt";
        let d = display_name(n);
        assert!(d.starts_with('\u{200E}') && d.ends_with('\u{200E}'), "{d:?}");
        assert!(d.contains(n));
        assert_eq!(display_name("사진.jpg").as_ref(), "사진.jpg");
        assert_eq!(display_name("report.txt").as_ref(), "report.txt");
        assert_eq!(filename_parts("ملف.txt"), ("ملف", ".txt"));
        assert_eq!(filename_parts("דוח.pdf"), ("דוח", ".pdf"));
        assert_eq!(filename_parts("사진.jpg"), ("사진.jpg", ""));
        assert_eq!(filename_parts("Café résumé.txt"), ("Café résumé.txt", ""));
    }
}
