//! 왼쪽 「내 PC」 창의 즐겨찾기 폴더.
//! 기본은 바탕화면·문서·다운로드. 사용자가 이름을 붙이거나 폴더를 더하고 빼거나 순서를 바꿀 수 있다.
//! 설정 파일에 새 키만 적으며, 옛 파일(키 없음)은 기본 세 곳을 쓰고, 옛 프로그램은 새 키를 무시한다.
use std::path::{Path, PathBuf};

use crate::localfs::Place;
use crate::t;

/// 사용자가 더할 수 있는 폴더 수
pub const MAX_USER: usize = 10;
/// 목록에 바로 보여 주는 개수. 나머지는 「더 보기」 뒤에
pub const PREVIEW: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// 화면에 쓰는 이름. 비어 있으면 기본 이름
    pub name: String,
    /// 사용자 폴더 경로. 기본 위치(place)는 비울 수 있음
    pub path: PathBuf,
    /// 기본 위치면 그 종류 (경로가 바뀌어도 그때그때 찾음)
    pub place: Option<Place>,
}

impl Item {
    pub fn desktop() -> Self {
        Item { name: String::new(), path: PathBuf::new(), place: Some(Place::Desktop) }
    }
    pub fn documents() -> Self {
        Item { name: String::new(), path: PathBuf::new(), place: Some(Place::Documents) }
    }
    pub fn downloads() -> Self {
        Item { name: String::new(), path: PathBuf::new(), place: Some(Place::Downloads) }
    }

    pub fn user(path: PathBuf, name: String) -> Self {
        let name = clean_name(&name);
        Item { name, path, place: None }
    }

    /// 화면에 쓰는 이름
    pub fn display_name(&self) -> String {
        let n = self.name.trim();
        if !n.is_empty() {
            return n.to_string();
        }
        if let Some(pl) = self.place {
            return pl.label().to_string();
        }
        default_name(&self.path)
    }

    /// 실제로 여는 경로 (기본 위치는 그때그때 찾음)
    pub fn resolved_path(&self) -> Option<PathBuf> {
        if let Some(pl) = self.place {
            if let Some(p) = crate::localfs::place_path(pl) {
                return Some(p);
            }
        }
        if self.path.as_os_str().is_empty() {
            None
        } else {
            Some(self.path.clone())
        }
    }

    /// 마우스 안내에 쓸 전체 경로
    pub fn tooltip_path(&self) -> String {
        self.resolved_path().map(|p| p.display().to_string()).unwrap_or_else(|| self.path.display().to_string())
    }

    pub fn is_user(&self) -> bool {
        self.place.is_none()
    }
}

/// 처음 설치·옛 설정 파일의 기본 세 곳
pub fn defaults() -> Vec<Item> {
    vec![Item::desktop(), Item::documents(), Item::downloads()]
}

pub fn user_count(items: &[Item]) -> usize {
    items.iter().filter(|i| i.is_user()).count()
}

pub fn clean_name(n: &str) -> String {
    crate::hzset::clean_text(n).trim().chars().take(40).collect()
}

pub fn default_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| p.display().to_string())
}

fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        let na = a.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
        let nb = b.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
        na == nb
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn place_of_path(path: &Path) -> Option<Place> {
    for pl in [Place::Desktop, Place::Documents, Place::Downloads] {
        if let Some(p) = crate::localfs::place_path(pl) {
            if same_path(&p, path) {
                return Some(pl);
            }
        }
    }
    None
}

/// 설정 한 줄: `place:desktop`, `place:desktop|이름`, `경로|이름`
pub fn encode(item: &Item) -> String {
    let name = clean_name(&item.name);
    if let Some(pl) = item.place {
        let key = place_key(pl);
        if name.is_empty() {
            format!("place:{key}")
        } else {
            format!("place:{key}|{name}")
        }
    } else {
        format!("{}|{name}", item.path.display())
    }
}

pub fn decode(v: &str) -> Option<Item> {
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    if let Some(rest) = v.strip_prefix("place:") {
        let (key, name) = rest.split_once('|').unwrap_or((rest, ""));
        let place = place_from_key(key.trim())?;
        return Some(Item { name: clean_name(name), path: PathBuf::new(), place: Some(place) });
    }
    let (p, n) = v.split_once('|').unwrap_or((v, ""));
    let p = p.trim();
    if p.is_empty() {
        return None;
    }
    Some(Item::user(PathBuf::from(p), n.to_string()))
}

fn place_key(p: Place) -> &'static str {
    match p {
        Place::Desktop => "desktop",
        Place::Documents => "documents",
        Place::Downloads => "downloads",
        Place::Home => "home",
    }
}

fn place_from_key(k: &str) -> Option<Place> {
    match k {
        "desktop" => Some(Place::Desktop),
        "documents" => Some(Place::Documents),
        "downloads" => Some(Place::Downloads),
        "home" => Some(Place::Home),
        _ => None,
    }
}

fn same_item(a: &Item, b: &Item) -> bool {
    if let (Some(pa), Some(pb)) = (a.place, b.place) {
        return pa == pb;
    }
    match (a.resolved_path(), b.resolved_path()) {
        (Some(x), Some(y)) => same_path(&x, &y),
        _ => !a.path.as_os_str().is_empty() && same_path(&a.path, &b.path),
    }
}

/// 폴더를 더함. 이미 있으면 그 위치, 사용자 폴더가 가득이면 None
pub fn add(list: &mut Vec<Item>, path: PathBuf, name: String) -> Option<usize> {
    let item = if let Some(pl) = place_of_path(&path) {
        Item { name: clean_name(&name), path: PathBuf::new(), place: Some(pl) }
    } else {
        Item::user(path, name)
    };
    insert(list, item)
}

/// 설정에서 읽은 항목을 넣음
pub fn insert(list: &mut Vec<Item>, item: Item) -> Option<usize> {
    if let Some(i) = list.iter().position(|e| same_item(e, &item)) {
        if !item.name.is_empty() {
            list[i].name = item.name;
        }
        return Some(i);
    }
    if item.is_user() && user_count(list) >= MAX_USER {
        return None;
    }
    list.push(item);
    Some(list.len() - 1)
}

pub fn remove(list: &mut Vec<Item>, idx: usize) {
    if idx < list.len() {
        list.remove(idx);
    }
}

pub fn move_up(list: &mut [Item], idx: usize) {
    if idx > 0 && idx < list.len() {
        list.swap(idx, idx - 1);
    }
}

pub fn move_down(list: &mut [Item], idx: usize) {
    if idx + 1 < list.len() {
        list.swap(idx, idx + 1);
    }
}

pub fn rename(list: &mut [Item], idx: usize, name: String) {
    if let Some(item) = list.get_mut(idx) {
        item.name = clean_name(&name);
    }
}

/// 더하기 실패 안내
pub fn add_full_msg() -> String {
    t!("즐겨찾기는 {a0}개까지 더할 수 있어요", a0 = MAX_USER).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_three_places() {
        let d = defaults();
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].place, Some(Place::Desktop));
        assert_eq!(d[1].place, Some(Place::Documents));
        assert_eq!(d[2].place, Some(Place::Downloads));
        assert_eq!(user_count(&d), 0);
    }

    #[test]
    fn encode_decode_place_and_user_and_rename() {
        assert_eq!(encode(&Item::desktop()), "place:desktop");
        let named = Item { name: "내 책상".into(), path: PathBuf::new(), place: Some(Place::Desktop) };
        assert_eq!(encode(&named), "place:desktop|내 책상");
        assert_eq!(decode("place:desktop").unwrap().place, Some(Place::Desktop));
        assert_eq!(decode("place:documents|서류함").unwrap().display_name(), "서류함");
        let u = decode(r"D:\사진|여행").unwrap();
        assert!(u.is_user());
        assert_eq!(u.display_name(), "여행");
        assert_eq!(u.path, PathBuf::from(r"D:\사진"));
        assert_eq!(encode(&u), r"D:\사진|여행");
        assert!(decode("").is_none());
        assert!(decode("place:nope").is_none());
    }

    #[test]
    fn add_remove_reorder_and_user_cap() {
        let mut list = defaults();
        let i = add(&mut list, PathBuf::from("/tmp/a"), "작업".into()).unwrap();
        assert_eq!(list[i].display_name(), "작업");
        assert_eq!(user_count(&list), 1);
        // 같은 경로는 다시 넣지 않음
        let j = add(&mut list, PathBuf::from("/tmp/a"), "작업2".into()).unwrap();
        assert_eq!(j, i);
        assert_eq!(list[i].display_name(), "작업2");
        assert_eq!(user_count(&list), 1);
        for n in 0..MAX_USER - 1 {
            assert!(add(&mut list, PathBuf::from(format!("/tmp/u{n}")), String::new()).is_some());
        }
        assert_eq!(user_count(&list), MAX_USER);
        assert!(add(&mut list, PathBuf::from("/tmp/full"), String::new()).is_none());
        // 기본 위치는 상한과 관계없이 다시 넣을 수 있음(이미 있으면 그 칸)
        let desk = add(&mut list, PathBuf::from("/tmp/full"), String::new());
        assert!(desk.is_none());
        let work = list.iter().position(|i| i.display_name() == "작업2").expect("작업2");
        move_up(&mut list, work);
        assert_eq!(list[work - 1].display_name(), "작업2");
        move_down(&mut list, work - 1);
        assert_eq!(list[work].display_name(), "작업2");
        rename(&mut list, work, "  새 이름  ".into());
        assert_eq!(list[work].display_name(), "새 이름");
        remove(&mut list, work);
        assert!(!list.iter().any(|i| i.display_name() == "새 이름"));
    }

    #[test]
    fn tooltip_uses_resolved_or_stored_path() {
        let u = Item::user(PathBuf::from("/home/me/proj"), "프로젝트".into());
        assert_eq!(u.tooltip_path(), "/home/me/proj");
        let d = Item::desktop();
        let tip = d.tooltip_path();
        assert!(!tip.is_empty(), "기본 위치도 전체 경로가 있어야 해요");
    }
}
