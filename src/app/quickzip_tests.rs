//! 「바로 ZIP 압축」 작은 진행 창 시험 (창 없이 App 을 만들어 흐름을 돌림)
use super::state_tests::env_lock;
use super::*;
use hamsooni_zip::ctxmenu::Verb;
use std::io::Write as _;
use std::time::Instant;

fn base(tag: &str) -> PathBuf {
    let b = std::env::temp_dir().join(format!("hz-quick-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    std::fs::create_dir_all(b.join("work")).unwrap();
    b
}

fn quick_app(b: &Path, inputs: Vec<PathBuf>) -> (App, egui::Context) {
    let cfg = b.with_file_name(format!("{}-cfg", b.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();
    std::env::set_var("HZ_CONFIG_DIR", &cfg);
    let ctx = egui::Context::default();
    let app = App::with_ctx(&ctx, TempRoot::at(b.join("tmp")), Startup::Ctx(Verb::QuickZip, inputs), 0);
    (app, ctx)
}

fn wait(app: &mut App, ctx: &egui::Context) {
    let t = Instant::now();
    while app.job.is_some() {
        app.poll_job(ctx);
        std::thread::sleep(Duration::from_millis(2));
        assert!(t.elapsed() < Duration::from_secs(120), "작업이 끝나지 않아요");
    }
}

fn temp_runs_left(b: &Path) -> usize {
    std::fs::read_dir(b.join("tmp")).map(|r| r.flatten().count()).unwrap_or(0)
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

fn zip_names(p: &Path) -> Vec<String> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).expect("만들어진 ZIP 이 열려야 해요");
    // 끝까지 읽어 깨지지 않았는지 확인
    let mut v = Vec::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        std::io::copy(&mut f, &mut std::io::sink()).unwrap();
        v.push(f.name().unwrap().to_string());
    }
    v.sort();
    v
}

fn write(p: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::File::create(p).unwrap().write_all(bytes).unwrap();
}

/// 압축이 오래 걸려 취소가 먹히는 입력 (섞인 바이트라 더 줄지 않음)
fn heavy_input(dir: &Path, mb: usize) -> PathBuf {
    let mut x = 0x9E3779B97F4A7C15u64;
    let mut buf = vec![0u8; 1 << 20];
    let p = dir.join("heavy");
    std::fs::create_dir_all(&p).unwrap();
    let mut f = std::fs::File::create(p.join("data.bin")).unwrap();
    for _ in 0..mb {
        for c in buf.chunks_mut(8) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            c.copy_from_slice(&x.to_le_bytes()[..c.len()]);
        }
        f.write_all(&buf).unwrap();
    }
    p
}

fn notice_kind(app: &App) -> Option<NoticeKind> {
    app.notice.as_ref().map(|n| n.kind)
}

#[test]
fn success_closes_the_window_and_leaves_nothing_behind() {
    let _env = env_lock();
    let b = base("ok");
    let src = b.join("work/폴더");
    write(&src.join("a.txt"), b"hello hello hello");
    write(&src.join("sub/b.txt"), &vec![b'x'; 5000]);
    let (mut app, ctx) = quick_app(&b, vec![src.clone()]);
    let q = app.quick.as_ref().expect("작은 진행 창 상태가 있어야 해요");
    assert!(q.from == "폴더" && q.to == "폴더.zip");
    assert_eq!(app.job.as_ref().map(|j| j.kind), Some("compress"));
    assert!(!app.quick_should_close(), "압축하는 중에는 닫지 않아요");
    wait(&mut app, &ctx);
    assert_eq!(notice_kind(&app), Some(NoticeKind::Ok));
    assert!(app.quick_should_close());
    assert_eq!(names(&b.join("work")), vec!["폴더", "폴더.zip"]);
    assert_eq!(zip_names(&b.join("work/폴더.zip")), vec!["폴더/", "폴더/a.txt", "폴더/sub/", "폴더/sub/b.txt"]);
    assert_eq!(temp_runs_left(&b), 0);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn with_close_turned_off_the_done_notice_stays_until_closed() {
    let _env = env_lock();
    let b = base("off");
    let f = b.join("work/메모.txt");
    write(&f, b"memo");
    let (mut app, ctx) = quick_app(&b, vec![f]);
    app.settings.quickzip_close = false;
    wait(&mut app, &ctx);
    assert_eq!(notice_kind(&app), Some(NoticeKind::Ok));
    assert!(!app.quick_should_close(), "끄면 잘 끝나도 창이 남아요");
    let n = app.notice.as_ref().unwrap();
    assert_eq!(n.reveal.as_deref(), Some(b.join("work/메모.zip").as_path()), "폴더에서 보기에 쓸 만든 파일");
    assert!(n.lines.iter().any(|l| l.contains("메모.zip")), "위치 줄이 있어야 해요: {:?}", n.lines);
    app.notice = None; // 닫기 단추
    assert!(app.quick_should_close());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn an_existing_name_gets_a_new_name_and_the_old_file_is_untouched() {
    let _env = env_lock();
    let b = base("clash");
    let f = b.join("work/data.txt");
    write(&f, b"data data data data");
    write(&b.join("work/data.zip"), b"OLD ONE");
    write(&b.join("work/data (2).zip"), b"OLD TWO");
    let (mut app, ctx) = quick_app(&b, vec![f]);
    assert_eq!(app.quick.as_ref().unwrap().to, "data (3).zip");
    wait(&mut app, &ctx);
    assert_eq!(std::fs::read(b.join("work/data.zip")).unwrap(), b"OLD ONE");
    assert_eq!(std::fs::read(b.join("work/data (2).zip")).unwrap(), b"OLD TWO");
    assert_eq!(zip_names(&b.join("work/data (3).zip")), vec!["data.txt"]);
    assert!(app.quick_should_close());
    assert_eq!(temp_runs_left(&b), 0);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn several_items_make_one_zip_named_after_the_folder() {
    let _env = env_lock();
    let b = base("many");
    let w = b.join("work");
    write(&w.join("a.txt"), b"aaa");
    write(&w.join("b.txt"), b"bbb");
    write(&w.join("dir/c.txt"), b"ccc");
    let (mut app, ctx) = quick_app(&b, vec![w.join("a.txt"), w.join("b.txt"), w.join("dir")]);
    let q = app.quick.as_ref().unwrap();
    assert!(q.from.contains("a.txt") && q.from.contains('2'), "{}", q.from);
    let out = w.join(&q.to);
    wait(&mut app, &ctx);
    assert_eq!(zip_names(&out), vec!["a.txt", "b.txt", "dir/", "dir/c.txt"]);
    assert!(app.quick_should_close());
    assert_eq!(names(&w).iter().filter(|n| n.ends_with(".zip")).count(), 1);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn an_empty_folder_never_ends_silently() {
    let _env = env_lock();
    let b = base("empty");
    let src = b.join("work/빈폴더");
    std::fs::create_dir_all(&src).unwrap();
    let (mut app, ctx) = quick_app(&b, vec![src]);
    wait(&mut app, &ctx);
    let zips: Vec<String> = names(&b.join("work")).into_iter().filter(|n| n.ends_with(".zip")).collect();
    match notice_kind(&app) {
        Some(NoticeKind::Ok) => {
            assert_eq!(zips, vec!["빈폴더.zip"]);
            assert_eq!(zip_names(&b.join("work/빈폴더.zip")), vec!["빈폴더/"]);
            assert!(app.quick_should_close());
        }
        other => {
            assert!(zips.is_empty(), "실패했는데 ZIP 이 남았어요: {zips:?}");
            assert!(other.is_some() && !app.quick_should_close(), "안내 없이 닫히면 안 돼요");
        }
    }
    assert_eq!(temp_runs_left(&b), 0);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_big_folder_runs_with_progress_and_ends_complete() {
    let _env = env_lock();
    let b = base("big");
    let src = b.join("work/큰폴더");
    for i in 0..1200 {
        write(&src.join(format!("d{}/f{i}.txt", i % 9)), format!("파일 {i} ").repeat(300).as_bytes());
    }
    let heavy = heavy_input(&src, 6);
    assert!(heavy.exists());
    let (mut app, ctx) = quick_app(&b, vec![src.clone()]);
    let t = Instant::now();
    let mut seen = 0.0f32;
    while app.job.is_some() {
        if let Some(j) = &app.job {
            seen = seen.max(j.ctl.fraction());
        }
        app.poll_job(&ctx);
        std::thread::sleep(Duration::from_millis(2));
        assert!(t.elapsed() < Duration::from_secs(120));
    }
    assert!(seen > 0.0, "진행률이 한 번은 올라야 해요");
    assert_eq!(notice_kind(&app), Some(NoticeKind::Ok));
    assert!(app.quick_should_close());
    let got = zip_names(&b.join("work/큰폴더.zip"));
    assert_eq!(got.iter().filter(|n| n.ends_with(".txt")).count(), 1200);
    assert!(got.contains(&"큰폴더/heavy/data.bin".to_string()));
    assert_eq!(temp_runs_left(&b), 0);
    let _ = std::fs::remove_dir_all(&b);
}

#[cfg(unix)]
#[test]
fn a_read_only_destination_fails_keeps_the_window_and_leaves_no_file() {
    use std::os::unix::fs::PermissionsExt;
    let _env = env_lock();
    let b = base("ro-dest");
    let w = b.join("work/잠긴곳");
    write(&w.join("a.txt"), b"abc");
    std::fs::set_permissions(&w, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::File::create(w.join(".probe")).is_ok() {
        // 관리자 권한이면 읽기 전용이 막지 못함
        std::fs::set_permissions(&w, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&b);
        return;
    }
    let (mut app, ctx) = quick_app(&b, vec![w.join("a.txt")]);
    wait(&mut app, &ctx);
    std::fs::set_permissions(&w, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(notice_kind(&app), Some(NoticeKind::Error));
    assert!(!app.quick_should_close(), "실패하면 창이 남고 이유를 보여 줘야 해요");
    assert!(!app.notice.as_ref().unwrap().lines.is_empty());
    assert_eq!(names(&w), vec!["a.txt"], "깨진 ZIP 이나 임시 파일이 남으면 안 돼요");
    assert_eq!(temp_runs_left(&b), 0);
    let _ = std::fs::remove_dir_all(&b);
}

#[cfg(unix)]
#[test]
fn a_read_only_source_folder_still_zips() {
    use std::os::unix::fs::PermissionsExt;
    let _env = env_lock();
    let b = base("ro-src");
    let src = b.join("work/읽기전용");
    write(&src.join("a.txt"), b"abc abc abc");
    std::fs::set_permissions(src.join("a.txt"), std::fs::Permissions::from_mode(0o444)).unwrap();
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o555)).unwrap();
    let (mut app, ctx) = quick_app(&b, vec![src.clone()]);
    wait(&mut app, &ctx);
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(notice_kind(&app), Some(NoticeKind::Ok));
    assert_eq!(zip_names(&b.join("work/읽기전용.zip")), vec!["읽기전용/", "읽기전용/a.txt"]);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_missing_path_shows_the_reason_and_keeps_the_window() {
    let _env = env_lock();
    let b = base("missing");
    let (mut app, _ctx) = quick_app(&b, vec![b.join("work/없는파일.txt")]);
    assert!(app.quick.is_some() && app.job.is_none());
    assert_eq!(notice_kind(&app), Some(NoticeKind::Error));
    assert!(!app.notice.as_ref().unwrap().lines.is_empty());
    assert!(!app.quick_should_close(), "이유를 보여 주지 않고 닫히면 안 돼요");
    assert_eq!(names(&b.join("work")), Vec::<String>::new());
    // 닫기 단추로 안내를 닫으면 그때 닫힘
    app.notice = None;
    assert!(app.quick_should_close());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_missing_path_among_real_ones_is_left_out_and_the_rest_is_zipped() {
    let _env = env_lock();
    let b = base("partial");
    let f = b.join("work/있는파일.txt");
    write(&f, b"here");
    let (mut app, ctx) = quick_app(&b, vec![f, b.join("work/없는파일.txt")]);
    wait(&mut app, &ctx);
    assert_eq!(zip_names(&b.join("work/있는파일.zip")), vec!["있는파일.txt"]);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn cancel_leaves_no_file_keeps_the_window_and_tells_why() {
    let _env = env_lock();
    let mut cancelled_runs = 0;
    for (i, delay) in [0u64, 1, 4, 15].into_iter().enumerate() {
        let b = base(&format!("cancel{i}"));
        let src = heavy_input(&b.join("work"), 40);
        let (mut app, ctx) = quick_app(&b, vec![src]);
        std::thread::sleep(Duration::from_millis(delay));
        app.job.as_ref().unwrap().ctl.cancel();
        wait(&mut app, &ctx);
        match notice_kind(&app) {
            Some(NoticeKind::Info) => {
                cancelled_runs += 1;
                assert!(!app.quick_should_close(), "취소하면 창이 남아 이유를 보여 줘야 해요");
                assert!(!app.notice.as_ref().unwrap().lines.is_empty(), "취소한 이유 줄이 있어야 해요");
                assert_eq!(names(&b.join("work")), vec!["heavy"], "취소했는데 {delay}ms 에서 파일이 남았어요");
            }
            Some(NoticeKind::Ok) => assert_eq!(zip_names(&b.join("work/heavy.zip")).len(), 2),
            other => panic!("취소 시험이 엉뚱한 결과: {other:?}"),
        }
        assert_eq!(temp_runs_left(&b), 0);
        let _ = std::fs::remove_dir_all(&b);
    }
    assert!(cancelled_runs >= 1, "취소가 한 번도 걸리지 않았어요");
}

#[test]
fn closing_the_window_midway_is_a_cancel_and_leaves_the_reason() {
    let _env = env_lock();
    let mut cancelled_runs = 0;
    for (i, delay) in [0u64, 2, 10].into_iter().enumerate() {
        let b = base(&format!("closing{i}"));
        let src = heavy_input(&b.join("work"), 40);
        let (mut app, ctx) = quick_app(&b, vec![src]);
        std::thread::sleep(Duration::from_millis(delay));
        assert!(app.quick_close_requested(), "압축 중 닫기는 막고 취소로 바꿔야 해요");
        assert!(!app.quick_close_requested(), "취소하는 중에 또 누르면 그대로 닫혀요");
        assert!(!app.quick_should_close(), "취소가 끝나기 전에는 닫지 않아요");
        wait(&mut app, &ctx);
        assert!(app.quick_should_close(), "취소가 끝나면 닫아요");
        match notice_kind(&app) {
            Some(NoticeKind::Info) => {
                cancelled_runs += 1;
                assert!(!app.notice.as_ref().unwrap().lines.is_empty(), "이유가 남아야 해요");
                assert_eq!(names(&b.join("work")), vec!["heavy"]);
            }
            Some(NoticeKind::Ok) => assert_eq!(zip_names(&b.join("work/heavy.zip")).len(), 2),
            other => panic!("{other:?}"),
        }
        assert_eq!(temp_runs_left(&b), 0);
        let _ = std::fs::remove_dir_all(&b);
    }
    assert!(cancelled_runs >= 1, "닫기로 취소가 한 번도 걸리지 않았어요");
}

#[test]
fn closing_when_nothing_is_running_passes_through() {
    let _env = env_lock();
    let b = base("idle-close");
    let f = b.join("work/a.txt");
    write(&f, b"a");
    let (mut app, ctx) = quick_app(&b, vec![f]);
    wait(&mut app, &ctx);
    assert!(!app.quick_close_requested());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn rapid_clicks_on_cancel_and_close_are_harmless() {
    let _env = env_lock();
    let b = base("rapid");
    let src = heavy_input(&b.join("work"), 40);
    let (mut app, ctx) = quick_app(&b, vec![src]);
    for _ in 0..200 {
        app.job.as_ref().unwrap().ctl.cancel();
        app.quick_close_requested();
        app.quick_should_close();
    }
    wait(&mut app, &ctx);
    assert!(app.job.is_none() && app.quick_should_close());
    assert!(matches!(notice_kind(&app), Some(NoticeKind::Info | NoticeKind::Ok)));
    let zips = names(&b.join("work")).into_iter().filter(|n| n.ends_with(".zip")).count();
    assert!(zips <= 1);
    assert_eq!(temp_runs_left(&b), 0);
    let _ = std::fs::remove_dir_all(&b);
}

#[cfg(unix)]
#[test]
fn a_skipped_link_keeps_the_window_so_the_note_is_read() {
    let _env = env_lock();
    let b = base("link");
    let src = b.join("work/링크폴더");
    write(&src.join("a.txt"), b"abc");
    std::os::unix::fs::symlink(src.join("a.txt"), src.join("바로가기")).unwrap();
    let (mut app, ctx) = quick_app(&b, vec![src]);
    wait(&mut app, &ctx);
    assert_eq!(notice_kind(&app), Some(NoticeKind::Ok));
    assert!(!app.quick.as_ref().unwrap().clean);
    assert!(!app.quick_should_close(), "건너뛴 것이 있으면 안내를 읽을 수 있게 창을 남겨요");
    assert!(app.notice.as_ref().unwrap().lines.iter().any(|l| l.contains('🔗')));
    let _ = std::fs::remove_dir_all(&b);
}

fn draw(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame) -> egui::FullOutput {
    let mut out = ctx.run_ui(Default::default(), |ui| eframe::App::ui(app, ui, fr));
    out.textures_delta.clear();
    out
}

/// 화면 그리기: 진행 중·끝난 뒤(끄기)·실패 모두 한 프레임씩 그려 보고, 닫을 때는 닫기 명령이 나감
#[test]
fn the_small_window_draws_every_state() {
    let _env = env_lock();
    let b = base("draw");
    let f = b.join("work/a.txt");
    write(&f, b"abc");
    let heavy = heavy_input(&b.join("work"), 30);
    let (mut app, ctx) = quick_app(&b, vec![heavy]);
    let mut fr = eframe::Frame::_new_kittest();
    draw(&mut app, &ctx, &mut fr);
    assert!(app.job.is_some() && app.quick.is_some());
    wait(&mut app, &ctx);
    app.settings.quickzip_close = false;
    draw(&mut app, &ctx, &mut fr);
    assert!(app.notice.is_some() && !app.close_ok, "끄면 완료 안내가 그려지고 창은 그대로");
    // 닫기 단추와 같은 효과
    app.notice = None;
    let out = draw(&mut app, &ctx, &mut fr);
    assert!(app.close_ok);
    assert!(
        out.viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::Close))),
        "창을 닫는 명령이 나가야 해요"
    );
    // 실패 화면
    let (mut bad, ctx2) = quick_app(&b, vec![b.join("work/없는것")]);
    draw(&mut bad, &ctx2, &mut fr);
    assert!(bad.notice.is_some() && !bad.close_ok);
    let _ = std::fs::remove_dir_all(&b);
}
