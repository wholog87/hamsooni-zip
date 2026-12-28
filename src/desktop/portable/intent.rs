//! 사용자가 켜 둔 오른쪽 클릭 메뉴·파일 연결을 기억해, 윈도우가 지웠는지 알아본다.
use super::{associated_exts, context_menu_enabled};
use crate::t;
use std::path::{Path, PathBuf};

const FILE: &str = "desktop-intent.txt";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Intent {
    pub context_menu: bool,
    pub win11_menu: bool,
    pub assoc: Vec<String>,
}

/// 켜 두었는데 지금은 꺼져 있는 항목
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopDrift {
    pub context_menu: bool,
    pub win11_menu: bool,
    pub assoc_missing: Vec<String>,
    /// 연결·메뉴·시작 프로그램 명령이 다른 실행 파일을 가리킴
    pub assoc_wrong: bool,
}

impl DesktopDrift {
    pub fn any(&self) -> bool {
        self.context_menu || self.win11_menu || !self.assoc_missing.is_empty() || self.assoc_wrong
    }
}

pub fn parse_intent(text: &str) -> Intent {
    let mut i = Intent::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "context_menu" => i.context_menu = v.trim() == "1",
            "win11_menu" => i.win11_menu = v.trim() == "1",
            "assoc" => {
                let mut a: Vec<String> = v
                    .split(',')
                    .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect();
                a.sort();
                a.dedup();
                i.assoc = a;
            }
            _ => {}
        }
    }
    i
}

pub fn format_intent(i: &Intent) -> String {
    let mut assoc = i.assoc.clone();
    assoc.sort();
    assoc.dedup();
    format!(
        "context_menu={}\nwin11_menu={}\nassoc={}\n",
        u8::from(i.context_menu),
        u8::from(i.win11_menu),
        assoc.join(",")
    )
}

/// 기억한 값과 지금 등록 상태를 비교. 기본 앱(UserChoice)만 바뀐 것은 넣지 않음
pub fn diff(wanted: &Intent, current: &Intent) -> Option<DesktopDrift> {
    let mut d = DesktopDrift {
        context_menu: wanted.context_menu && !current.context_menu,
        win11_menu: wanted.win11_menu && !current.win11_menu,
        assoc_missing: wanted.assoc.iter().filter(|e| !current.assoc.iter().any(|c| c == *e)).cloned().collect(),
        assoc_wrong: false,
    };
    d.assoc_missing.sort();
    d.any().then_some(d)
}

/// 기록이 없으면 심기만 하고 알리지 않음
pub fn drift_from(wanted: Option<&Intent>, current: &Intent) -> Option<DesktopDrift> {
    wanted.and_then(|w| diff(w, current))
}

pub fn current_intent() -> Intent {
    let mut assoc = associated_exts();
    assoc.sort();
    assoc.dedup();
    Intent { context_menu: context_menu_enabled(), win11_menu: crate::win11menu::enabled(), assoc }
}

fn intent_path() -> PathBuf {
    if let Some(d) = std::env::var_os("HZ_INTENT_DIR") {
        return PathBuf::from(d).join(FILE);
    }
    crate::tempdir::app_dir().0.join(FILE)
}

pub fn load() -> Option<Intent> {
    load_from(&intent_path())
}

pub fn load_from(path: &Path) -> Option<Intent> {
    let t = std::fs::read_to_string(path).ok()?;
    Some(parse_intent(&t))
}

pub fn save(i: &Intent) {
    let p = intent_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, format_intent(i));
}

/// 방금 바꾼 등록 상태를 기억 (사용자가 끈 것은 꺼진 것으로 저장)
pub fn record_from_current() {
    save(&current_intent());
}

/// 「그대로 두기」: 지금 상태를 새 기억으로
pub fn accept_current() {
    record_from_current();
}

/// 켤 때 한 번: 기록이 없으면 지금 상태로 심고, 꺼진 항목이 있으면 알려 줌
pub fn drift_check() -> Option<DesktopDrift> {
    let current = current_intent();
    let mut d = match load() {
        None => {
            save(&current);
            DesktopDrift::default()
        }
        Some(wanted) => drift_from(Some(&wanted), &current).unwrap_or_default(),
    };
    d.assoc_wrong = super::assoc_command_wrong();
    d.any().then_some(d)
}

/// 꺼진 항목만 다시 켬. 기본 앱이 다른 프로그램이면 그대로 두고 우리 등록만 되돌림
pub fn fix_drift(d: &DesktopDrift) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    if d.context_menu {
        let _ = super::enable_context_menu()?;
        lines.push(t!("오른쪽 클릭 메뉴를 다시 켰어요").to_string());
    }
    if d.win11_menu {
        crate::win11menu::enable()?;
        lines.push(t!("윈도우 11 새 메뉴를 다시 켰어요").to_string());
    }
    if !d.assoc_missing.is_empty() {
        let v: Vec<&str> = d.assoc_missing.iter().map(String::as_str).collect();
        super::associate(&v)?;
        lines.push(t!("파일 연결 {a0}개를 다시 켰어요", a0 = d.assoc_missing.len()));
    }
    if d.assoc_wrong {
        let mut exts = super::associated_exts();
        for e in &d.assoc_missing {
            if !exts.iter().any(|x| x == e) {
                exts.push(e.clone());
            }
        }
        if exts.is_empty() {
            if let Some(w) = load() {
                exts = w.assoc;
            }
        }
        if !exts.is_empty() {
            let v: Vec<&str> = exts.iter().map(String::as_str).collect();
            super::associate(&v)?;
        }
        if super::context_menu_enabled() || d.context_menu {
            super::enable_context_menu()?;
        }
        if super::startup_enabled() {
            super::set_startup(true)?;
        }
        lines.push(t!("파일 연결을 고쳤어요").into());
    }
    record_from_current();
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_round_trip() {
        let t = "context_menu=1\nwin11_menu=0\nassoc=7z,.ZIP, zip,7z\nskip=x\n";
        let i = parse_intent(t);
        assert!(i.context_menu && !i.win11_menu);
        assert_eq!(i.assoc, vec!["7z", "zip"]);
        assert_eq!(parse_intent(&format_intent(&i)), i);
    }

    #[test]
    fn drift_from_none_is_silent_seed() {
        let cur = Intent { context_menu: true, win11_menu: false, assoc: vec!["zip".into()] };
        assert_eq!(drift_from(None, &cur), None);
    }

    #[test]
    fn drift_detects_wiped_menu_and_missing_exts_only() {
        let wanted = Intent { context_menu: true, win11_menu: true, assoc: vec!["7z".into(), "rar".into(), "zip".into()] };
        let current = Intent { context_menu: false, win11_menu: true, assoc: vec!["zip".into()] };
        let d = diff(&wanted, &current).unwrap();
        assert!(d.context_menu && !d.win11_menu);
        assert_eq!(d.assoc_missing, vec!["7z", "rar"]);
        // 기본 앱만 바뀌고 우리 등록(zip,7z,rar)이 남아 있으면 알리지 않음
        let still = Intent { context_menu: true, win11_menu: true, assoc: wanted.assoc.clone() };
        assert_eq!(diff(&wanted, &still), None);
        // 사용자가 끈 것을 기억한 뒤에는 알리지 않음
        let off = Intent { context_menu: false, win11_menu: false, assoc: vec![] };
        assert_eq!(diff(&off, &off), None);
    }

    #[test]
    fn load_from_missing_file_is_none() {
        let p = std::env::temp_dir().join(format!("hz-intent-missing-{}-{}", std::process::id(), "no.txt"));
        let _ = std::fs::remove_file(&p);
        assert_eq!(load_from(&p), None);
    }
}
