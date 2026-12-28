//! 개발 폴더 똑똑하게 빼기 — node_modules·.git·target·__pycache__·.venv 처럼 다시 만들 수 있는(또는 기록용) 폴더를 찾는다.
//!

//! - 이름만으로 확실한 것만 (target 은 옆에 Cargo.toml, venv 는 안에 pyvenv.cfg, .next 는 옆에 package.json 이 있을 때만)
//! - 찾은 폴더 안으로는 들어가지 않는다 (node_modules 를 다 훑지 않음). 심볼릭 링크·연결 지점은 따라가지 않는다
//! - 폴더를 너무 많이 보면(또는 오래 걸리면) 거기서 멈추고 찾은 것만 알려 준다 — 확실하지 않으면 말하지 않기
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevDir {
    /// 압축 안에서 보일 이름 (입력 이름부터 '/' 구분)
    pub rel: String,
    pub abs: PathBuf,
    /// 폴더 이름 (node_modules, .git …)
    pub kind: &'static str,
}

const ALWAYS: &[&str] = &["node_modules", ".git", "__pycache__", ".mypy_cache", ".pytest_cache", ".ruff_cache", ".tox", ".gradle", ".svn", ".hg"];

/// 둘러볼 폴더 수·시간 한도 (UI 가 멈추지 않게)
pub const MAX_DIRS: usize = 20_000;
pub const MAX_TIME: Duration = Duration::from_millis(700);

fn is_link(md: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        md.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = false;
    md.file_type().is_symlink() || reparse
}

/// 이 폴더가 개발 폴더면 그 이름
pub fn classify(dir: &Path) -> Option<&'static str> {
    let name = dir.file_name()?.to_string_lossy();
    if let Some(k) = ALWAYS.iter().find(|k| **k == name) {
        return Some(k);
    }
    let parent = dir.parent()?;
    match name.as_ref() {
        "target" if parent.join("Cargo.toml").is_file() => Some("target"),
        ".venv" | "venv" | "env" if dir.join("pyvenv.cfg").is_file() => Some(if name == "env" { "env" } else if name == "venv" { "venv" } else { ".venv" }),
        ".next" if parent.join("package.json").is_file() => Some(".next"),
        _ => None,
    }
}

/// 입력들 안의 개발 폴더 찾기. 두 번째 값 = 한도에 걸려 끝까지 못 봤는지
pub fn find(inputs: &[PathBuf]) -> (Vec<DevDir>, bool) {
    let start = Instant::now();
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut stack: Vec<(PathBuf, String, bool)> = Vec::new();
    for inp in inputs {
        if let (Some(n), Ok(md)) = (inp.file_name(), std::fs::symlink_metadata(inp)) {
            if md.is_dir() && !is_link(&md) {
                stack.push((inp.clone(), n.to_string_lossy().into_owned(), true));
            }
        }
    }
    while let Some((dir, rel, root)) = stack.pop() {
        seen += 1;
        if seen > MAX_DIRS || start.elapsed() > MAX_TIME {
            out.sort_by(|a: &DevDir, b| a.rel.cmp(&b.rel));
            return (out, true);
        }
        // 사용자가 고른 폴더 자체(예: node_modules 를 직접 고름)는 빼지 않는다
        if let Some(kind) = classify(&dir).filter(|_| !root) {
            out.push(DevDir { rel, abs: dir, kind });
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(md) = std::fs::symlink_metadata(e.path()) else { continue };
            if md.is_dir() && !is_link(&md) {
                stack.push((e.path(), format!("{rel}/{}", e.file_name().to_string_lossy()), false));
            }
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    (out, false)
}

/// 종류별 개수 ("node_modules 2 · .git 1")
pub fn summary(v: &[DevDir]) -> String {
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for d in v {
        match kinds.iter_mut().find(|(k, _)| *k == d.kind) {
            Some(e) => e.1 += 1,
            None => kinds.push((d.kind, 1)),
        }
    }
    kinds.iter().map(|(k, n)| if *n == 1 { k.to_string() } else { format!("{k} ×{n}") }).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_only_sure_ones() {
        let b = std::env::temp_dir().join(format!("hz-devdirs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&b);
        let p = b.join("프로젝트");
        for d in ["node_modules/a/node_modules", ".git/objects", "src/__pycache__", "target/debug", "web/.next", "py/.venv", "docs/target", "notes/venv"] {
            fs::create_dir_all(p.join(d)).unwrap();
        }
        fs::write(p.join("Cargo.toml"), "").unwrap();
        fs::write(p.join("web/package.json"), "{}").unwrap();
        fs::write(p.join("py/.venv/pyvenv.cfg"), "").unwrap();
        let (v, cut) = find(std::slice::from_ref(&p));
        assert!(!cut);
        let rels: Vec<&str> = v.iter().map(|d| d.rel.as_str()).collect();
        assert_eq!(rels, ["프로젝트/.git", "프로젝트/node_modules", "프로젝트/py/.venv", "프로젝트/src/__pycache__", "프로젝트/target", "프로젝트/web/.next"]);
        // docs/target (Cargo.toml 없음), notes/venv (pyvenv.cfg 없음)은 말하지 않음, node_modules 안은 들어가지 않음
        assert_eq!(summary(&v), ".git · node_modules · .venv · __pycache__ · target · .next");
        // 파일 하나만 넣으면 없음
        assert!(find(&[p.join("Cargo.toml")]).0.is_empty());
        // 고른 폴더 자체가 node_modules 면 빼지 않음 (안의 node_modules 는 알려 줌)
        let (v, _) = find(&[p.join("node_modules")]);
        assert_eq!(v.iter().map(|d| d.rel.as_str()).collect::<Vec<_>>(), ["node_modules/a/node_modules"]);
        let _ = fs::remove_dir_all(&b);
    }
}
