// 빌드한 소스의 git commit 을 exe 에 넣는다 (진단 보고서용). git 이 없으면 "unknown".
use std::process::Command;

fn main() {
    let run = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    // 공개 소스(git 기록 없음)·CI 에서 같은 exe 를 만들 수 있게, HZ_COMMIT 을 밖에서 줄 수 있음 (재현 빌드)
    println!("cargo:rerun-if-env-changed=HZ_COMMIT");
    let mut commit = match std::env::var("HZ_COMMIT") {
        Ok(c) if !c.trim().is_empty() => c.trim().to_string(),
        _ => run(&["rev-parse", "--short=10", "HEAD"]).unwrap_or_else(|| "unknown".into()),
    };
    if std::env::var("HZ_COMMIT").is_err() && run(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty()) && commit != "unknown" {
        commit.push_str("-dirty");
    }
    println!("cargo:rustc-env=HZ_COMMIT={commit}");
    // 빌드 번호 (커밋 수). 같은 1.00 안에서 새것·옛것을 가리는 데 씀. 공개 소스·CI 는 HZ_BUILD 로 줄 수 있음
    println!("cargo:rerun-if-env-changed=HZ_BUILD");
    let build = match std::env::var("HZ_BUILD") {
        Ok(b) if b.trim().parse::<u32>().is_ok() => b.trim().to_string(),
        _ => run(&["rev-list", "--count", "HEAD"]).filter(|b| b.parse::<u32>().is_ok()).unwrap_or_else(|| "0".into()),
    };
    println!("cargo:rustc-env=HZ_BUILD={build}");
    // 「새 집」 알림: 빌드 날짜 = 마지막 커밋 날짜 (재현 빌드에도 같음). HZ_BUILD_DATE=YYYY-MM-DD 로 줄 수 있음
    println!("cargo:rerun-if-env-changed=HZ_BUILD_DATE");
    let date = match std::env::var("HZ_BUILD_DATE") {
        Ok(d) if d.trim().len() == 10 => d.trim().to_string(),
        _ => run(&["log", "-1", "--format=%cs"]).filter(|d| d.len() == 10).unwrap_or_else(|| "2026-11-17".into()),
    };
    println!("cargo:rustc-env=HZ_BUILD_DATE={date}");
    let display = release_display_version(&std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".into()));
    println!("cargo:rustc-env=HZ_VERSION={display}");
    prepare_text_tables();
    embed_windows_resources();
    embed_shellext();
    build_7zip_engine();
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/index");
    println!("cargo:rerun-if-changed=build.rs");
}

/// Cargo SemVer 는 1.0.0→1.00, 1.0.1→1.0.1 (패치가 0이면 major.minor 두 자리, 0보다 크면 세 자리 그대로).
fn release_display_version(semver: &str) -> String {
    let mut p = semver.split('.');
    let major = p.next().unwrap_or("1");
    let minor: u32 = p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let patch: u32 = p.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    if patch > 0 {
        format!("{major}.{minor}.{patch}")
    } else {
        format!("{major}.{minor:02}")
    }
}

/// 윈도우 대상일 때 아이콘(햄순이)과 버전 정보를 exe 에 넣는다. llvm-mingw 의 windres 를 PATH 에서 찾음 (없으면 건너뜀).
fn embed_windows_resources() {
    println!("cargo:rerun-if-changed=assets/icons/app.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-zip.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-7z.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-rar.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-iso.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-tar.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-arc.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-split-zip.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-split-7z.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-split-rar.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-split-arc.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-gz.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-xz.ico");
    println!("cargo:rerun-if-changed=assets/icons/fmt-zst.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".into());
    let mut nums: Vec<u32> = ver.split('.').filter_map(|p| p.parse().ok()).collect();
    nums.resize(4, 0);
    let (a, b, c, d) = (nums[0], nums[1], nums[2], nums[3]);
    let ver = release_display_version(&ver);
    println!("cargo:rerun-if-changed=assets/hamsooni.manifest");
    let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/hamsooni.manifest").display().to_string().replace('\\', "/");
    let root = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/icons");
    let slash = |name: &str| root.join(name).display().to_string().replace('\\', "/");
    // 리소스 ID 1=프로그램, 2..=형식. DefaultIcon 인덱스는 0부터(exe,0 / exe,1 …) 이 순서와 같아야 함.
    let rc = format!(
        "#pragma code_page(65001)\n1 24 \"{manifest}\"\n1 ICON \"{app}\"\n2 ICON \"{zip}\"\n3 ICON \"{seven}\"\n4 ICON \"{rar}\"\n5 ICON \"{iso}\"\n6 ICON \"{tar}\"\n7 ICON \"{arc}\"\n8 ICON \"{szip}\"\n9 ICON \"{sseven}\"\n10 ICON \"{srar}\"\n11 ICON \"{sarc}\"\n12 ICON \"{gz}\"\n13 ICON \"{xz}\"\n14 ICON \"{zst}\"\n1 VERSIONINFO\nFILEVERSION {a},{b},{c},{d}\nPRODUCTVERSION {a},{b},{c},{d}\nFILEOS 0x40004\nFILETYPE 0x1\n{{\n BLOCK \"StringFileInfo\" {{\n  BLOCK \"041204b0\" {{\n   VALUE \"ProductName\", \"햄순이zip\"\n   VALUE \"FileDescription\", \"햄순이zip - 압축 도구\"\n   VALUE \"FileVersion\", \"{ver}\"\n   VALUE \"ProductVersion\", \"{ver}\"\n   VALUE \"InternalName\", \"hamsooni-zip\"\n   VALUE \"OriginalFilename\", \"hamsooni-zip.exe\"\n   VALUE \"CompanyName\", \"햄순이zip\"\n   VALUE \"LegalCopyright\", \"Copyright (C) 2026 햄순이zip\"\n  }}\n }}\n BLOCK \"VarFileInfo\" {{ VALUE \"Translation\", 0x412, 1200 }}\n}}\n",
        app = slash("app.ico"),
        zip = slash("fmt-zip.ico"),
        seven = slash("fmt-7z.ico"),
        rar = slash("fmt-rar.ico"),
        iso = slash("fmt-iso.ico"),
        tar = slash("fmt-tar.ico"),
        arc = slash("fmt-arc.ico"),
        szip = slash("fmt-split-zip.ico"),
        sseven = slash("fmt-split-7z.ico"),
        srar = slash("fmt-split-rar.ico"),
        sarc = slash("fmt-split-arc.ico"),
        gz = slash("fmt-gz.ico"),
        xz = slash("fmt-xz.ico"),
        zst = slash("fmt-zst.ico"),
    );
    let rc_path = out.join("hamsooni.rc");
    std::fs::write(&rc_path, rc).unwrap();
    let obj = out.join("hamsooni_res.o");
    let tool = std::env::var("HZ_WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".into());
    match Command::new(&tool).args(["-O", "coff", "-c", "65001", "-i"]).arg(&rc_path).arg("-o").arg(&obj).status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", obj.display()),
        _ => println!("cargo:warning=windres({tool})를 쓸 수 없어 아이콘/버전 정보를 넣지 못했어요"),
    }
}

/// 7-Zip 읽기 엔진(CAB/LZH/ARJ/WIM/UDF/CPIO/RPM/DEB/XAR/DMG/MSI/CHM/VHD…)을 정적 라이브러리로 묶는다.
/// 한 개의 exe 로 유지: 동적 라이브러리·네트워크 코드 없음. 형식 등록용 정적 초기화 때문에 whole-archive 로 링크한다.
fn build_7zip_engine() {
    let root = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("vendor/7zip");
    let list = std::fs::read_to_string(root.join("files.txt")).expect("vendor/7zip/files.txt");
    println!("cargo:rerun-if-changed=vendor/7zip");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    // 단일 스레드 모드(Z7_ST)로 빌드하므로 멀티스레드 보조 파일은 뺀다. DllExports2/FileStreams 는 쓰지 않는다.
    const SKIP: [&str; 11] = [
        "LzFindMt", "LzFindOpt", "MemBlocks", "OutMemStream", "ProgressMt", "StreamBinder", "Synchronization", "VirtThread", "DllExports2", "FileStreams", "Threads",
    ];
    let mut c_files = vec![];
    let mut cpp_files = vec![];
    for rel in list.lines().filter(|l| !l.is_empty()) {
        let stem = std::path::Path::new(rel).file_stem().unwrap().to_string_lossy().to_string();
        if SKIP.contains(&stem.as_str()) && !(windows && stem == "Threads") {
            continue;
        }
        if !windows && stem == "Threads" {
            continue;
        }
        if stem == "MyWindows" && windows {
            continue;
        }
        let p = root.join(rel);
        if rel.ends_with(".c") {
            c_files.push(p);
        } else {
            cpp_files.push(p);
        }
    }
    if !windows {
        cpp_files.push(root.join("CPP/Common/MyWindows.cpp"));
    }
    cpp_files.push(root.join("CPP/7zip/Hz/hz7.cpp"));
    cpp_files.sort();
    cpp_files.dedup();
    let mut b = cc::Build::new();
    b.cargo_metadata(false).warnings(false).extra_warnings(false).opt_level(2).debug(false).include(&root);
    for f in ["-DZ7_ST", "-DNDEBUG", "-D_REENTRANT", "-D_FILE_OFFSET_BITS=64", "-D_LARGEFILE_SOURCE"] {
        b.flag(f);
    }
    if windows {
        b.define("UNICODE", None).define("_UNICODE", None);
        // RtlGenRandom(→cryptbase.dll 전달) 정적 가져오기를 없앤다 — hz_rng.h 참고 (DLL 바꿔치기 막기)
        b.flag("-include").flag(root.join("CPP/7zip/Hz/hz_rng.h").to_str().unwrap());
    }
    let mut bc = b.clone();
    bc.files(&c_files);
    let mut bx = b;
    bx.cpp(true).std("c++14").files(&cpp_files);
    // 한 라이브러리로: C 와 C++ 를 각각 컴파일해 둘 다 whole-archive 로 링크
    bc.compile("hz7c");
    bx.compile("hz7cpp");
    let out = std::env::var("OUT_DIR").unwrap();
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static:+whole-archive=hz7c");
    println!("cargo:rustc-link-lib=static:+whole-archive=hz7cpp");
    if windows {
        println!("cargo:rustc-link-lib=oleaut32");
        println!("cargo:rustc-link-lib=ole32");
        println!("cargo:rustc-link-lib=uuid"); // IID_IUnknown 등 (정적 라이브러리라 DLL 의존 없음)
    } else {
        println!("cargo:rustc-link-lib=stdc++");
    }
}

/// 윈도우 11 새 메뉴 DLL: build-windows.sh 가 먼저 shellext/ 를 빌드해 HZ_SHELLEXT_DLL 로 경로를 준다.
/// 없거나 윈도우 대상이 아니면 빈 파일 → 그 기능은 '이 exe 에 없음'으로 보인다.
fn embed_shellext() {
    println!("cargo:rerun-if-env-changed=HZ_SHELLEXT_DLL");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("hz-shellext.dll");
    // 스토어판은 오른쪽 클릭 메뉴를 꾸러미 목록(manifest)으로만 받는다: DLL·서명 꾸러미를 exe 에 넣지 않음
    if std::env::var_os("CARGO_FEATURE_STORE").is_some() {
        std::fs::write(&out, b"").expect("write empty shellext");
        std::fs::write(out.with_file_name("hamsooni-ctx-signed.msix"), b"").expect("write empty signed msix");
        return;
    }
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let src = std::env::var_os("HZ_SHELLEXT_DLL").map(std::path::PathBuf::from).filter(|p| windows && p.is_file());
    match src {
        Some(p) => {
            println!("cargo:rerun-if-changed={}", p.display());
            std::fs::copy(&p, &out).expect("copy shellext dll");
        }
        None => std::fs::write(&out, b"").expect("write empty shellext"),
    }
    // 서명된 꾸러미 (코드 서명 인증서로 서명한 hamsooni-ctx.msix). 없으면 빈 파일 → 개발자 모드·서명 없음 길로
    println!("cargo:rerun-if-env-changed=HZ_SHELLEXT_MSIX_SIGNED");
    let sout = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("hamsooni-ctx-signed.msix");
    match std::env::var_os("HZ_SHELLEXT_MSIX_SIGNED").map(std::path::PathBuf::from).filter(|p| windows && p.is_file()) {
        Some(p) => {
            println!("cargo:rerun-if-changed={}", p.display());
            std::fs::copy(&p, &sout).expect("copy signed msix");
        }
        None => std::fs::write(&sout, b"").expect("write empty signed msix"),
    }
}

/// 언어 표(`lang/`)와 도움말(`help/`)을 OUT_DIR 로 옮겨 담는다. 스토어판(`store` 기능)은 포터블 전용 글을 뺀다
/// - 언어 표: `lang/_store_drop.txt` 에 적힌 원문과 그 번역 줄 (모든 파일이 같은 줄 순서라 같은 줄을 뺌)
/// - 도움말: `%portable ` 로 시작하는 줄을 빼고, 포터블판은 `%store ` 줄을 뺌
fn prepare_text_tables() {
    use std::collections::HashSet;
    let root = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let store = std::env::var_os("CARGO_FEATURE_STORE").is_some();
    println!("cargo:rerun-if-changed=lang");
    println!("cargo:rerun-if-changed=help");
    let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let drop: HashSet<String> = if store { read(&root.join("lang/_store_drop.txt")).lines().map(str::to_string).collect() } else { HashSet::new() };
    let keys_text = read(&root.join("lang/_keys.txt"));
    let keep: Vec<bool> = keys_text.lines().map(|k| !drop.contains(k)).collect();
    std::fs::create_dir_all(out.join("lang")).unwrap();
    std::fs::create_dir_all(out.join("help")).unwrap();
    let filter = |text: &str| -> String {
        let mut s = String::with_capacity(text.len());
        for (line, k) in text.lines().zip(&keep) {
            if *k {
                s.push_str(line);
                s.push('\n');
            }
        }
        s
    };
    std::fs::write(out.join("lang/_keys.txt"), filter(&keys_text)).unwrap();
    for code in ["en", "zh-Hans", "zh-Hant", "ja", "es", "de", "fr", "ru", "pt", "vi", "id"] {
        let t = read(&root.join(format!("lang/{code}.txt")));
        assert_eq!(t.lines().count(), keep.len(), "lang/{code}.txt 줄 수가 _keys.txt 와 달라요");
        std::fs::write(out.join(format!("lang/{code}.txt")), filter(&t)).unwrap();
    }
    for code in ["ko", "en", "zh-Hans", "zh-Hant", "ja", "es", "de", "fr", "ru", "pt", "vi", "id"] {
        let t = read(&root.join(format!("help/{code}.txt")));
        let mut s = String::with_capacity(t.len());
        for line in t.lines() {
            let hidden = if store { line.starts_with("%portable ") } else { line.starts_with("%store ") };
            if !hidden {
                s.push_str(line);
                s.push('\n');
            }
        }
        std::fs::write(out.join(format!("help/{code}.txt")), s).unwrap();
    }
}
