//! 명령줄의 설치·등록 명령 (`desktop …`, `--uninstall`). 포터블판에만 들어 있다 (스토어판은 `store` 기능으로 뺌).

use super::*;

pub(super) fn desktop_cmd(a: &Args, out: &mut String) -> i32 {
    use crate::desktop as d;
    let sub = a.pos.first().map(String::as_str).unwrap_or("status");
    let arg = a.pos.get(1).map(String::as_str).unwrap_or("");
    // 설정 잠금: 연결·오른쪽 클릭 바꾸기는 잠겨 있으면 거절
    if matches!(sub, "assoc" | "ctx") && matches!(arg, "on" | "off") && crate::lock::scope_locked(crate::lock::Scope::Assoc) {
        let _ = writeln!(out, "ERR {}", crate::lock::cli_refusal(crate::lock::Scope::Assoc));
        return 3;
    }
    match (sub, arg) {
        ("shortcut", "create") => match d::create_desktop_shortcut() {
            Ok(p) => {
                let _ = writeln!(out, "OK shortcut={}", p.display());
            }
            Err(e) => {
                let _ = writeln!(out, "ERR {e}");
                return 2;
            }
        },
        ("shortcut", "remove") => {
            let g = d::remove_shortcuts();
            let _ = writeln!(out, "OK removed={}", g.len());
        }
        ("startup", "on") | ("startup", "off") => match d::set_startup(arg == "on") {
            Ok(()) => {
                let _ = writeln!(out, "OK startup={}", d::startup_enabled());
            }
            Err(e) => {
                let _ = writeln!(out, "ERR {e}");
                return 2;
            }
        },
        ("assoc", "on") => match d::associate(d::EXTS) {
            Ok(r) => {
                let _ = writeln!(out, "OK associated={} default={} open-with-only={}", r.total(), r.set_default.join(","), r.open_with_only.join(","));
            }
            Err(e) => {
                let _ = writeln!(out, "ERR {e}");
                return 2;
            }
        },
        ("ctx", "on") => match d::enable_context_menu() {
            Ok(n) => {
                let _ = writeln!(out, "OK ctx-keys={n}");
            }
            Err(e) => {
                let _ = writeln!(out, "ERR {e}");
                return 2;
            }
        },
        ("win11menu", "on") => match crate::win11menu::enable() {
            Ok(()) => {
                let _ = writeln!(out, "OK win11menu=on");
            }
            Err(e) => {
                let _ = writeln!(out, "ERR {e}");
                return 2;
            }
        },
        ("win11menu", "off") => {
            let r = crate::win11menu::disable();
            let _ = writeln!(out, "OK win11menu-removed={r}");
        }
        ("ctx", "off") => {
            let n = d::disable_context_menu();
            let _ = writeln!(out, "OK ctx-removed={n}");
        }
        ("update", _) => match d::update(a.allow_downgrade) {
            Ok(r) => {
                let _ = writeln!(out, "OK updated={} build={}", r.exe.display(), d::my_build().1);
            }
            Err(e) => {
                let _ = writeln!(out, "ERR {e}");
                return 2;
            }
        },
        ("version", _) => {
            let inst = d::installed_build();
            let _ = writeln!(out, "OK me={} installed={} offer={:?}", d::build_label(&d::my_build()), inst.as_ref().map(d::build_label).unwrap_or_else(|| "-".into()), d::update_offer());
        }
        ("install", _) => match d::install() {
            Ok(r) => {
                let _ = writeln!(out, "OK installed={}", r.exe.display());
            }
            Err(e) => {
                let _ = writeln!(out, "ERR {e}");
                return 2;
            }
        },
        ("defaultapps", _) => {
            // 설정 › 기본 앱 › 햄순이zip 을 연다 (고르는 것은 사용자)
            d::open_default_apps();
            let _ = writeln!(out, "OK opened={}", d::DEFAULT_APPS_URI);
        }
        ("assoc", "off") => {
            let n = d::unassociate();
            let _ = writeln!(out, "OK restored={n}");
        }
        _ => {}
    }
    let st = d::status();
    let _ = writeln!(out, "STATUS shortcuts={} startup={} assoc={} ctx={} installed={}", st.shortcuts.len(), st.startup, st.assoc.join(","), st.context_menu, st.installed.as_ref().map(|p| p.display().to_string()).unwrap_or_default());
    0
}

pub(super) fn uninstall_cmd(a: &Args, out: &mut String) -> i32 {
    let rep = crate::desktop::complete_removal(a.delete_exe, a.keep_settings);
    for l in &rep.lines {
        let _ = writeln!(out, "{l}");
    }
    if let Some(m) = &rep.exe_delete {
        let _ = writeln!(out, "EXE {m}");
    }
    let _ = writeln!(out, "OK removal-done");
    0
}
