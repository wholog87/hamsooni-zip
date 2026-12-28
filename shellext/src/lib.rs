//! 햄순이zip — 윈도우 11 새 오른쪽 클릭 메뉴 (첫 화면) 항목.
//!
//! 탐색기는 '꾸러미 신원'이 있는 앱의 IExplorerCommand 만 새 메뉴 첫 화면에 보여 준다. 이 DLL 은 dllhost(대리 프로세스)가
//! 불러 쓰고, 꾸러미 신원은 두 곳에서 온다: 설치한 햄순이zip 이 (사용자가 고를 때만) 등록하는 서명 없는 '외부 위치' 꾸러미,
//! 또는 Microsoft Store 꾸러미(매니페스트에 선언, 스토어가 서명).
//! - 하는 일: 메뉴 글자·아이콘을 돌려주고, 누르면 `hamsooni-zip.exe --ctx <동작> <경로…>` 를 실행할 뿐.
//! - 설치본: 글자·확장자 목록은 같은 폴더의 `shellext.txt` (앱이 지금 언어로 씀).
//!   Store 꾸러미: 폴더가 읽기 전용이라 12개 언어 파일 `shellext-<언어>.txt` 중 앱 설정 언어(없으면 윈도우 표시 언어)를 고르고,
//!   실행은 실행 별칭 `%LOCALAPPDATA%\Microsoft\WindowsApps\hamsooni-zip.exe` (안 되면 꾸러미 안 exe).
//! - 네트워크·레지스트리 쓰기 없음.
//! - 고전 메뉴(더 많은 옵션 표시)·파일 연결과는 따로라서 서로 영향 없음.
#![allow(non_snake_case)]

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
    use std::sync::OnceLock;

    use windows::core::{implement, Interface, Ref, BOOL, GUID, HRESULT, PWSTR};
    use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOTIMPL, E_POINTER, HINSTANCE, S_FALSE, S_OK};
    use windows::Win32::System::Com::{CoTaskMemAlloc, IBindCtx, IClassFactory, IClassFactory_Impl};
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows::Win32::UI::Shell::{IEnumExplorerCommand, IEnumExplorerCommand_Impl, IExplorerCommand, IExplorerCommand_Impl, IShellItemArray, SIGDN_FILESYSPATH};

    /// 꾸러미 매니페스트의 com:Class Id 와 같아야 함
    pub const CLSID: GUID = GUID::from_u128(0x5b1e7a3c_2d4f_4c8b_9a61_7e3d2f1c0a55);

    const ECF_DEFAULT: u32 = 0;
    const ECF_HASSUBCOMMANDS: u32 = 1;
    const ECF_SEPARATORBEFORE: u32 = 0x20;
    const ECS_ENABLED: u32 = 0;
    const ECS_HIDDEN: u32 = 2;

    static MODULE: AtomicIsize = AtomicIsize::new(0);
    static LOCKS: AtomicUsize = AtomicUsize::new(0);

    /// shellext.txt 내용
    struct Conf {
        exe: String,
        alias: Option<String>,
        title: String,
        labels: Vec<(String, String)>,
        exts: Vec<String>,
    }

    fn module_dir() -> Option<PathBuf> {
        let mut buf = [0u16; 1024];
        let n = unsafe { GetModuleFileNameW(Some(windows::Win32::Foundation::HMODULE(MODULE.load(Ordering::Relaxed) as *mut _)), &mut buf) } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        PathBuf::from(String::from_utf16_lossy(&buf[..n])).parent().map(|p| p.to_path_buf())
    }

    const LANGS: [&str; 12] = ["ko", "en", "de", "es", "fr", "id", "ja", "pt", "ru", "vi", "zh-Hans", "zh-Hant"];

    fn user_lang() -> &'static str {
        let saved = std::env::var_os("LOCALAPPDATA")
            .and_then(|d| std::fs::read(PathBuf::from(d).join("HamsooniZip").join("settings.txt")).ok())
            .and_then(|b| {
                let t = String::from_utf8_lossy(&b[..b.len().min(65_536)]).into_owned();
                t.lines().find_map(|l| l.strip_prefix("lang=").map(|v| v.trim().to_string()))
            });
        if let Some(l) = saved.and_then(|v| LANGS.iter().copied().find(|c| *c == v)) {
            return l;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let lid = unsafe { GetUserDefaultUILanguage() };
        match lid & 0x3ff {
            0x12 => "ko",
            0x04 => if matches!(lid, 0x0404 | 0x0c04 | 0x1404) { "zh-Hant" } else { "zh-Hans" },
            0x11 => "ja",
            0x0a => "es",
            0x07 => "de",
            0x0c => "fr",
            0x19 => "ru",
            0x16 => "pt",
            0x2a => "vi",
            0x21 => "id",
            _ => "en",
        }
    }

    fn conf() -> &'static Conf {
        static C: OnceLock<Conf> = OnceLock::new();
        C.get_or_init(|| {
            let dir = module_dir().unwrap_or_default();
            let mut text = std::fs::read_to_string(dir.join("shellext.txt")).unwrap_or_default();
            let mut alias = None;
            if text.is_empty() {
                text = std::fs::read_to_string(dir.join(format!("shellext-{}.txt", user_lang()))).or_else(|_| std::fs::read_to_string(dir.join("shellext-en.txt"))).unwrap_or_default();
                alias = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Microsoft").join("WindowsApps").join("hamsooni-zip.exe").to_string_lossy().into_owned());
            }
            let mut c = Conf { exe: dir.join("hamsooni-zip.exe").to_string_lossy().into_owned(), alias, title: "햄순이zip".into(), labels: vec![], exts: vec![] };
            for line in text.lines() {
                let Some((k, v)) = line.split_once('=') else { continue };
                match k {
                    "title" => c.title = v.to_string(),
                    "exts" => c.exts = v.split(',').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect(),
                    k if k.starts_with("v.") => c.labels.push((k[2..].to_string(), v.to_string())),
                    _ => {}
                }
            }
            c
        })
    }

    fn label(verb: &str) -> String {
        conf().labels.iter().find(|(k, _)| k == verb).map(|(_, v)| v.clone()).unwrap_or_else(|| verb.to_string())
    }

    /// 탐색기에 돌려줄 문자열 (탐색기가 CoTaskMemFree 로 해제)
    fn co_str(s: &str) -> windows::core::Result<PWSTR> {
        let w: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let p = CoTaskMemAlloc(w.len() * 2) as *mut u16;
            if p.is_null() {
                return Err(E_FAIL.into());
            }
            std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
            Ok(PWSTR(p))
        }
    }

    fn paths(items: Ref<IShellItemArray>) -> Vec<String> {
        let mut v = Vec::new();
        let Some(arr) = items.as_ref() else { return v };
        unsafe {
            let n = arr.GetCount().unwrap_or(0);
            for i in 0..n {
                if let Ok(it) = arr.GetItemAt(i) {
                    if let Ok(p) = it.GetDisplayName(SIGDN_FILESYSPATH) {
                        if let Ok(s) = p.to_string() {
                            v.push(s);
                        }
                        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
                    }
                }
            }
        }
        v
    }

    fn is_archive(p: &str, exts: &[String]) -> bool {
        let name = p.rsplit(['\\', '/']).next().unwrap_or(p).to_ascii_lowercase();
        exts.iter().any(|e| name.ends_with(&format!(".{e}")))
    }

    /// (동작 이름, 압축 파일만, 하나만, 위에 구분선, 폴더만)
    const VERBS: &[(&str, bool, bool, bool, bool)] = &[
        ("extract-folder", true, false, false, false),
        ("extract-here", true, false, false, false),
        ("extract-to", true, false, false, false),
        ("test", true, false, false, false),
        ("open", true, true, false, false),
        ("compress", false, false, true, false),
        ("quickzip", false, false, false, false),
        ("tidy-find", false, false, true, true),
    ];

    #[implement(IExplorerCommand)]
    struct Root;

    impl IExplorerCommand_Impl for Root_Impl {
        fn GetTitle(&self, _a: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
            co_str(&conf().title)
        }
        fn GetIcon(&self, _a: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
            co_str(&format!("{},0", conf().exe))
        }
        fn GetToolTip(&self, _a: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
            Err(E_NOTIMPL.into())
        }
        fn GetCanonicalName(&self) -> windows::core::Result<GUID> {
            Ok(CLSID)
        }
        fn GetState(&self, a: Ref<IShellItemArray>, _slow: BOOL) -> windows::core::Result<u32> {
            // 파일 시스템 경로가 하나도 없으면 (제어판 등) 숨김
            Ok(if paths(a).is_empty() { ECS_HIDDEN } else { ECS_ENABLED })
        }
        fn Invoke(&self, _a: Ref<IShellItemArray>, _b: Ref<IBindCtx>) -> windows::core::Result<()> {
            Ok(())
        }
        fn GetFlags(&self) -> windows::core::Result<u32> {
            Ok(ECF_HASSUBCOMMANDS)
        }
        fn EnumSubCommands(&self) -> windows::core::Result<IEnumExplorerCommand> {
            Ok(Enum { pos: AtomicUsize::new(0) }.into())
        }
    }

    #[implement(IExplorerCommand)]
    struct Sub {
        i: usize,
    }

    impl IExplorerCommand_Impl for Sub_Impl {
        fn GetTitle(&self, _a: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
            co_str(&label(VERBS[self.i].0))
        }
        fn GetIcon(&self, _a: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
            Err(E_NOTIMPL.into())
        }
        fn GetToolTip(&self, _a: Ref<IShellItemArray>) -> windows::core::Result<PWSTR> {
            Err(E_NOTIMPL.into())
        }
        fn GetCanonicalName(&self) -> windows::core::Result<GUID> {
            Ok(GUID::from_u128(CLSID.to_u128() + 1 + self.i as u128))
        }
        fn GetState(&self, a: Ref<IShellItemArray>, _slow: BOOL) -> windows::core::Result<u32> {
            let (_, arch_only, single, _, dir_only) = VERBS[self.i];
            let p = paths(a);
            let all_arch = !p.is_empty() && p.iter().all(|x| is_archive(x, &conf().exts));
            let all_dir = !p.is_empty() && p.iter().all(|x| std::path::Path::new(x).is_dir());
            let hide = p.is_empty() || (arch_only && !all_arch) || (dir_only && !all_dir) || (single && p.len() != 1);
            Ok(if hide { ECS_HIDDEN } else { ECS_ENABLED })
        }
        fn Invoke(&self, a: Ref<IShellItemArray>, _b: Ref<IBindCtx>) -> windows::core::Result<()> {
            let verb = VERBS[self.i].0;
            let p = paths(a);
            if p.is_empty() {
                return Ok(());
            }
            // 명령줄 길이 한도(32K) 안으로 나눠 실행 — 햄순이zip 이 우편함으로 하나로 모은다
            let mut chunk: Vec<&String> = Vec::new();
            let mut len = 0usize;
            let run = |c: &[&String]| -> windows::core::Result<()> {
                let spawn = |exe: &str| std::process::Command::new(exe).arg("--ctx").arg(verb).args(c).spawn();
                if conf().alias.as_deref().is_some_and(|a| spawn(a).is_ok()) {
                    return Ok(());
                }
                spawn(&conf().exe).map(|_| ()).map_err(|_| E_FAIL.into())
            };
            for x in &p {
                if !chunk.is_empty() && len + x.len() + 3 > 28_000 {
                    run(&chunk)?;
                    chunk.clear();
                    len = 0;
                }
                len += x.len() + 3;
                chunk.push(x);
            }
            run(&chunk)
        }
        fn GetFlags(&self) -> windows::core::Result<u32> {
            Ok(if VERBS[self.i].3 { ECF_SEPARATORBEFORE } else { ECF_DEFAULT })
        }
        fn EnumSubCommands(&self) -> windows::core::Result<IEnumExplorerCommand> {
            Err(E_NOTIMPL.into())
        }
    }

    #[implement(IEnumExplorerCommand)]
    struct Enum {
        pos: AtomicUsize,
    }

    impl IEnumExplorerCommand_Impl for Enum_Impl {
        fn Next(&self, celt: u32, out: *mut Option<IExplorerCommand>, fetched: *mut u32) -> HRESULT {
            let mut n = 0u32;
            while n < celt {
                let i = self.pos.load(Ordering::Relaxed);
                if i >= VERBS.len() {
                    break;
                }
                unsafe { out.add(n as usize).write(Some(Sub { i }.into())) };
                self.pos.store(i + 1, Ordering::Relaxed);
                n += 1;
            }
            if !fetched.is_null() {
                unsafe { fetched.write(n) };
            }
            if n == celt { S_OK } else { S_FALSE }
        }
        fn Skip(&self, celt: u32) -> windows::core::Result<()> {
            self.pos.fetch_add(celt as usize, Ordering::Relaxed);
            Ok(())
        }
        fn Reset(&self) -> windows::core::Result<()> {
            self.pos.store(0, Ordering::Relaxed);
            Ok(())
        }
        fn Clone(&self) -> windows::core::Result<IEnumExplorerCommand> {
            Ok(Enum { pos: AtomicUsize::new(self.pos.load(Ordering::Relaxed)) }.into())
        }
    }

    #[implement(IClassFactory)]
    struct Factory;

    impl IClassFactory_Impl for Factory_Impl {
        fn CreateInstance(&self, outer: Ref<windows::core::IUnknown>, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> windows::core::Result<()> {
            if ppv.is_null() || riid.is_null() {
                return Err(E_POINTER.into());
            }
            unsafe { *ppv = std::ptr::null_mut() };
            if outer.is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let cmd: IExplorerCommand = Root.into();
            unsafe { cmd.query(riid, ppv).ok() }
        }
        fn LockServer(&self, lock: BOOL) -> windows::core::Result<()> {
            if lock.as_bool() {
                LOCKS.fetch_add(1, Ordering::Relaxed);
            } else {
                LOCKS.fetch_sub(1, Ordering::Relaxed);
            }
            Ok(())
        }
    }

    #[no_mangle]
    extern "system" fn DllMain(inst: HINSTANCE, reason: u32, _r: *mut core::ffi::c_void) -> BOOL {
        if reason == 1 {
            MODULE.store(inst.0 as isize, Ordering::Relaxed);
        }
        BOOL(1)
    }

    #[no_mangle]
    extern "system" fn DllGetClassObject(clsid: *const GUID, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> HRESULT {
        if clsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        unsafe {
            *ppv = std::ptr::null_mut();
            if *clsid != CLSID {
                return CLASS_E_CLASSNOTAVAILABLE;
            }
            let f: IClassFactory = Factory.into();
            f.query(riid, ppv)
        }
    }

    #[no_mangle]
    extern "system" fn DllCanUnloadNow() -> HRESULT {
        if LOCKS.load(Ordering::Relaxed) == 0 { S_OK } else { S_FALSE }
    }
}
