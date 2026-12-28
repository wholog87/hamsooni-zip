// 콘솔 창 없는 GUI 프로그램 (윈도우). 로그·텔레메트리·네트워크 코드 없음.
#![windows_subsystem = "windows"]
// 설계상 그대로 두는 모양 lint: 반환 묶음 타입·인자 많은 내부 함수·큰 열거형·암호 루프의 인덱스 순회
#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::large_enum_variant, clippy::needless_range_loop)]

mod app;
mod capguard;
mod mascot;
mod renderpick;
mod sessionend;
mod sysicon;
mod taskbar;
mod theme;
mod widgets;

use hamsooni_zip::t;
use hamsooni_zip::tempdir::TempRoot;
use std::path::PathBuf;

fn main() -> eframe::Result {
    // 가장 먼저 — exe 옆 가짜 DLL 을 읽지 않게 (DLL 은 System32 에서만)
    hamsooni_zip::platform::harden_dll_search();
    // 화면 없는 명령줄 모드 (자동 검증용): GUI 도, 진단 훅도 켜지 않음
    let argv: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    // 설정 잠금: 잠긴 설정·예약·즐겨찾기의 도장이 안 맞으면(손으로 고침·잠금 기록 지움) 무효 처리 — 모든 길에서 먼저
    let invalid = hamsooni_zip::lock::enforce_startup();
    // 예약 압축: 작업 스케줄러가 부르는 실행 / 모두 지우기 (화면 없음)
    match argv.first().and_then(|a| a.to_str()) {
        Some("--run-schedule") => {
            if invalid.is_some() {
                // 예약이 무효 처리되어 작업도 지워짐 — 실행하지 않음
                std::process::exit(4);
            }
            // 예약 암호를 들고 도는 프로세스: 다른 프로그램이 메모리를 못 읽게, 낯선 DLL 을 읽지 않게
            let _ = hamsooni_zip::platform::harden_unattended_process();
            // 화면 없이 도는 예약 실행: 패닉하면 진단 보고서를 남겨 다음에 창을 열 때 알림으로 보이게 (안내 창은 띄우지 않음 — 화면 스레드로 표시하지 않음)
            hamsooni_zip::diag::init(env!("HZ_VERSION"));
            hamsooni_zip::diag::install_hooks();
            hamsooni_zip::diag::test_crash_from_env();
            TempRoot::locate().cleanup_stale();
            std::process::exit(hamsooni_zip::schedule::run_cli(argv.get(1).and_then(|a| a.to_str())));
        }
        Some("--preview-host") => {
            // 남이 만든 미리 보기 프로그램(오피스·PDF 등)을 불러오는 창이라 가장 먼저 죽을 수 있음 — 말없이 사라지지 않게 안내 훅을 켠다
            hamsooni_zip::diag::init(env!("HZ_VERSION"));
            hamsooni_zip::diag::install_hooks();
            hamsooni_zip::diag::mark_ui_thread();
            hamsooni_zip::diag::test_crash_from_env();
            let path = argv.get(1).map(PathBuf::from).unwrap_or_default();
            std::process::exit(hamsooni_zip::docpreview::run_host(&path));
        }
        Some("--remove-all-schedules") => {
            if hamsooni_zip::lock::scope_locked(hamsooni_zip::lock::Scope::Schedules) {
                eprintln!("{}", hamsooni_zip::lock::cli_refusal(hamsooni_zip::lock::Scope::Schedules));
                std::process::exit(3);
            }
            std::process::exit(hamsooni_zip::schedule::remove_all_cli())
        }
        _ => {}
    }
    if hamsooni_zip::cli::is_cli(&argv) {
        // 명령줄 실행도 강제 종료된 이전 실행의 임시 폴더를 치운다 (예전엔 창을 띄울 때만 치워서 남아 있었음)
        TempRoot::locate().cleanup_stale();
        std::process::exit(hamsooni_zip::cli::run(argv));
    }
    // 탐색기 오른쪽 클릭 메뉴(--ctx): 여러 파일을 골랐으면 대표 실행 하나로 모으고 나머지는 바로 끝냄
    let startup = if let Some((verb, paths)) = hamsooni_zip::ctxmenu::parse_args(&argv) {
        match hamsooni_zip::ctxmenu::gather(verb, paths) {
            Some(all) => app::Startup::Ctx(verb, all),
            None => return Ok(()),
        }
    } else if argv.first().and_then(|a| a.to_str()) == Some("--schedule-report") {
        app::Startup::Schedules
    } else if cfg!(not(feature = "store")) && argv.first().and_then(|a| a.to_str()) == Some("--uninstall-gui") {
        app::Startup::UninstallGui
    } else if argv.first().and_then(|a| a.to_str()) == Some("--open") {
        // 파일 연결로 두 번 눌러 열었을 때 (아이콘에 끌어다 놓은 것과 구별)
        app::Startup::Open(argv.iter().skip(1).map(Into::into).collect())
    } else if let (true, Some((exe, _, _))) = (argv.is_empty(), hamsooni_zip::sfx::self_payload()) {
        app::Startup::Sfx(exe)
    } else {
        app::Startup::Paths(argv.iter().map(Into::into).collect())
    };
    // 크래시 전용 진단: 훅만 설치하고 평소에는 아무것도 쓰지 않음
    hamsooni_zip::diag::init(env!("HZ_VERSION"));
    hamsooni_zip::diag::install_hooks();
    hamsooni_zip::diag::mark_ui_thread();
    hamsooni_zip::diag::test_crash_from_env();
    let prior_reports = hamsooni_zip::diag::crash_report_count();
    // 「실행 중」 표시: 말없이 끝난 지난 실행을 알아채고(배지 안내), 이번 실행을 표시한다. main 이 정상으로 끝나면 지워진다.
    // 화면 찍기 도구(HZ_UI_*)로 띄운 창은 표시하지 않는다.
    let ui_shot = ["HZ_UI_SHOW", "HZ_UI_AUDIT", "HZ_UI_MOUSE"].iter().any(|k| std::env::var_os(k).is_some());

    // 이전 실행이 비정상 종료(강제 종료/정전)로 남긴 임시 폴더만 정리 (살아 있는 다른 창의 것은 건드리지 않음)
    let tmp = TempRoot::locate();
    let dead_runs = tmp.cleanup_stale();
    // 지난번이 작업 도중 갑자기 끝났으면(훅이 못 잡는 끝남): 「실행 중」 표시 + 임시 폴더 흔적을 합쳐 알림 「!」 하나로 (따로 창을 띄우지 않음)
    let _run_mark = if ui_shot { None } else { hamsooni_zip::runmark::begin(dead_runs) };


    // 「바로 ZIP 압축」은 본 창 대신 작은 진행 창으로 연다
    let quick_window = matches!(&startup, app::Startup::Ctx(hamsooni_zip::ctxmenu::Verb::QuickZip, _));
    let forced = renderpick::from_env();
    let picks = renderpick::order(forced, cfg!(windows));
    let mut reasons: Vec<String> = Vec::new();
    let mut last_error = None;
    let mut blank_on_first = false;
    for (pick, first_only) in renderpick::attempts(&picks) {
        if pick == renderpick::Pick::Dx12 && !first_only && blank_on_first {
            // 첫 어댑터로 열렸지만 빈 화면이었음: 모든 어댑터로 다시 하지 않고 WARP 로
            continue;
        }
        set_first_adapter_only(first_only);
        renderpick::arm(forced.is_some());
        let options = native_options(pick, quick_window);
        let (tmp, startup) = (tmp.clone(), startup.clone());
        match eframe::run_native(
            "햄순이zip",
            options,
            Box::new(move |cc| Ok(Box::new(app::App::new(cc, tmp, startup, prior_reports)))),
        ) {
            Ok(()) => {
                if forced.is_none() && renderpick::blank_fallback_requested() {
                    let reason = format!("{}: blank first present", pick.as_str());
                    if !reasons.contains(&reason) {
                        reasons.push(reason);
                    }
                    blank_on_first |= first_only;
                    continue;
                }
                return Ok(());
            }
            Err(e) => {
                let reason = e.to_string();
                if !reasons.contains(&reason) {
                    reasons.push(reason);
                }
                last_error = Some(e);
            }
        }
    }
    let set = hamsooni_zip::settings::Settings::load();
    hamsooni_zip::i18n::set_lang(&hamsooni_zip::settings::effective_lang(&set.lang));
    hamsooni_zip::platform::alert(
        "햄순이zip",
        &t!("화면을 여는 데 실패했어요.\n\n이유:\n{a0}", a0 = reasons.join("\n")),
    );
    match last_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

// DX12 어댑터를 주 화면 것 하나만 열지 (윈도우만)
fn set_first_adapter_only(on: bool) {
    #[cfg(windows)]
    wgpu_hal::HZ_DXGI_FIRST_ONLY.store(on, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(windows))]
    let _ = on;
}

// 화면 그리기 순서
fn native_options(pick: renderpick::Pick, quick_window: bool) -> eframe::NativeOptions {
    let renderer = match pick {
        renderpick::Pick::Glow => eframe::Renderer::Glow,
        #[cfg(windows)]
        renderpick::Pick::Dx12 | renderpick::Pick::Warp => eframe::Renderer::Wgpu,
        #[cfg(not(windows))]
        renderpick::Pick::Dx12 | renderpick::Pick::Warp => eframe::Renderer::Glow,
    };
    let (rgba, w, h) = mascot::icon_rgba(2);
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_icon(eframe::egui::IconData { rgba, width: w, height: h })
        .with_title("햄순이zip")
        .with_inner_size(if quick_window { app::QUICK_WINDOW_SIZE } else { [1180.0, 700.0] })
        .with_min_inner_size(if quick_window { [300.0, 150.0] } else { [560.0, 400.0] })
        .with_drag_and_drop(!quick_window);
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, renderer, ..Default::default() };
    #[cfg(windows)]
    if matches!(pick, renderpick::Pick::Dx12 | renderpick::Pick::Warp) {
        options.wgpu_options = dx12_config(pick == renderpick::Pick::Warp);
    }
    options
}

// GPU 메모리 덩어리 크기
#[cfg(windows)]
fn gpu_memory_hints() -> wgpu::MemoryHints {
    const MB: u64 = 1024 * 1024;
    wgpu::MemoryHints::Manual { suballocated_device_memory_block_size: 4 * MB..8 * MB }
}

// GPU 그림 칸 수
#[cfg(windows)]
const GPU_VIEW_SLOTS: u32 = 1 << 16;

// DirectX 12 만 쓰고, 셰이더는 윈도우 기본 컴파일러(FXC)만 쓴다. 환경 변수·PATH 로 다른 DLL 을 끌어오지 않는다
#[cfg(windows)]
fn dx12_config(warp_only: bool) -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    use wgpu::{Backends, BackendOptions, DeviceType, Dx12BackendOptions, Dx12Compiler, InstanceDescriptor, PowerPreference};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor = InstanceDescriptor {
        backends: Backends::DX12,
        flags: wgpu::InstanceFlags::empty(),
        backend_options: BackendOptions {
            dx12: Dx12BackendOptions { shader_compiler: Dx12Compiler::Fxc, ..Default::default() },
            ..Default::default()
        },
        ..InstanceDescriptor::new_without_display_handle()
    };
    setup.power_preference = PowerPreference::LowPower;
    // 작은 메모리 덩어리로
    let base = setup.device_descriptor.clone();
    setup.device_descriptor = std::sync::Arc::new(move |a| {
        let d = base(a);
        let required_limits = wgpu::Limits { max_non_sampler_bindings: GPU_VIEW_SLOTS, ..d.required_limits.clone() };
        wgpu::DeviceDescriptor { memory_hints: gpu_memory_hints(), required_limits, ..d }
    });
    if warp_only {
        setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, _| {
            adapters
                .iter()
                .find(|a| a.get_info().device_type == DeviceType::Cpu)
                .cloned()
                .ok_or_else(|| "WARP (Windows software rendering) not found".to_string())
        }));
    }
    WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(setup), ..Default::default() }
}
