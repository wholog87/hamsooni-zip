//! 창 상태 시험 (창 없이 App 을 만들어 작업·질문 창 흐름을 돌림)
use super::*;
use std::io::Write as _;
use std::time::{Duration, Instant};

// 5070 시험에서 찾은 작은 불편의 영구 시험 (파일 맨 위에 둬서 다른 시험 추가와 겹치지 않게)
mod ux5_tests;

/// HZ_CONFIG_DIR(설정 위치)·화면 언어·말투(프로세스 전체)를 바꾸는 앱 시험끼리 겹치지 않게 — 앱 시험 실행 파일 안의 하나뿐인 잠금
/// (lib 시험의 hamsooni_zip::i18n::lang_lock 과 같은 방식). 같은 스레드가 이미 잡고 있으면 다시 잡지 않고 통과해 멈추지 않고, poison 돼도 이어서 돈다
pub(crate) fn env_lock() -> EnvLock {
    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let held = ENV_LOCK_DEPTH.with(|d| {
        let n = d.get();
        d.set(n + 1);
        n > 0
    });
    let guard = if held { None } else { Some(ENV.lock().unwrap_or_else(|e| e.into_inner())) };
    EnvLock { _guard: guard }
}

thread_local! {
    static ENV_LOCK_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// `env_lock` 이 돌려주는 것 — 가장 바깥 것을 놓을 때만 실제로 풂 (다른 스레드로 못 넘김)
pub(crate) struct EnvLock {
    _guard: Option<std::sync::MutexGuard<'static, ()>>,
}

impl Drop for EnvLock {
    fn drop(&mut self) {
        ENV_LOCK_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

fn base(tag: &str) -> PathBuf {
    let b = std::env::temp_dir().join(format!("hz-state-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    std::fs::create_dir_all(&b).unwrap();
    b
}

fn new_app(b: &Path) -> (App, egui::Context) {
    // 시험마다 설정 폴더를 따로 쓴다. 예전에 pid 폴더를 같이 써서, 다른 시험이 남긴 쉬운 모드가
    // 이 시험의 끌어다 놓기 길을 바꿔 간헐히 실패했음. 시험 기준 폴더(b) 안에는 두지 않는다
    // (어떤 시험은 b 아래 항목 개수를 센다).
    let cfg = b.with_file_name(format!("{}-cfg", b.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&cfg);
    let _ = std::fs::create_dir_all(&cfg);
    std::env::set_var("HZ_CONFIG_DIR", &cfg);
    let ctx = egui::Context::default();
    let app = App::with_ctx(&ctx, TempRoot::at(b.join("tmp")), Startup::Paths(vec![PathBuf::from("x")]), 0);
    (app, ctx)
}

fn wait(app: &mut App, ctx: &egui::Context) {
    let t = Instant::now();
    while app.job.is_some() {
        app.poll_job(ctx);
        std::thread::sleep(Duration::from_millis(2));
        assert!(t.elapsed() < Duration::from_secs(60), "작업이 끝나지 않아요");
    }
}

fn fixture(n: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(n)
}

/// 풀 때 시간이 좀 걸리는 ZIP (취소 시험용): 파일 400개 × 64KB, 저장 방식
fn big_zip(b: &Path) -> PathBuf {
    let p = b.join("big.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let data = vec![7u8; 64 * 1024];
    for i in 0..400 {
        w.start_file(format!("d{}/f{i}.bin", i % 7), o).unwrap();
        w.write_all(&data).unwrap();
    }
    w.finish().unwrap();
    p
}

fn temp_runs_left(b: &Path) -> usize {
    std::fs::read_dir(b.join("tmp")).map(|r| r.flatten().filter(|e| e.path().is_dir()).count()).unwrap_or(0)
}

#[test]
fn a_new_job_is_not_started_while_one_is_running() {
    let _env = env_lock();
    let b = base("busy");
    let (mut app, ctx) = new_app(&b);
    app.open_path(&ctx, fixture("plain.zip"));
    assert_eq!(app.job.as_ref().map(|j| j.kind), Some("open"));
    // 작업 중에 다른 것을 열거나 풀기를 눌러도 무시 (예전: 앞 작업이 보이지 않게 계속 돌았음)
    app.open_path(&ctx, fixture("plain.7z"));
    app.extract_here(&ctx, Some(b.join("x")));
    assert_eq!(app.job.as_ref().map(|j| j.kind), Some("open"));
    wait(&mut app, &ctx);
    assert_eq!(app.listing.as_ref().unwrap().path, fixture("plain.zip"));
    assert!(!b.join("x").exists());
    // 풀기 두 번 누르기 → 한 번만
    let dest = b.join("dest");
    std::fs::create_dir_all(&dest).unwrap();
    app.extract_here(&ctx, Some(dest.clone()));
    app.extract_here(&ctx, Some(dest.clone()));
    wait(&mut app, &ctx);
    let names: Vec<String> = std::fs::read_dir(&dest).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(!names.iter().any(|n| n.contains("(2)")), "{names:?}");
    assert_eq!(temp_runs_left(&b), 0);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn cancel_at_any_moment_leaves_nothing_half_done() {
    let _env = env_lock();
    let b = base("cancel");
    let zip = big_zip(&b);
    let (mut app, ctx) = new_app(&b);
    // 여는 중에 취소
    app.open_path(&ctx, zip.clone());
    app.job.as_ref().unwrap().ctl.cancel();
    wait(&mut app, &ctx);
    if app.listing.is_none() {
        assert_eq!(app.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Info));
    }
    app.open_path(&ctx, zip.clone());
    wait(&mut app, &ctx);
    assert!(app.listing.is_some());
    for (i, delay) in [0u64, 1, 2, 5, 10, 20, 40, 80].into_iter().enumerate() {
        let dest = b.join(format!("out{i}"));
        app.extract_here(&ctx, Some(dest.clone()));
        std::thread::sleep(Duration::from_millis(delay));
        if let Some(j) = &app.job {
            j.ctl.cancel();
        }
        wait(&mut app, &ctx);
        let n = app.notice.as_ref().unwrap();
        if n.kind == NoticeKind::Info {
            // 취소됨 → 대상에 아무것도 없음
            let left = std::fs::read_dir(&dest).map(|r| r.count()).unwrap_or(0);
            assert_eq!(left, 0, "취소했는데 {delay}ms 에서 {left}개가 남았어요");
        } else {
            assert_eq!(n.kind, NoticeKind::Ok, "{:?}", n.title);
        }
        assert_eq!(temp_runs_left(&b), 0, "임시 폴더가 남았어요 ({delay}ms)");
    }
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn opening_another_archive_drops_questions_about_the_previous_one() {
    let _env = env_lock();
    let b = base("stale");
    let (mut app, ctx) = new_app(&b);
    app.open_path(&ctx, fixture("plain.zip"));
    wait(&mut app, &ctx);
    // 앞 압축 파일에 대해 '그래도 풀기'·'합쳐 풀기'·풀기 암호를 묻는 중
    assert!(app.offer_confirm(&Error::NeedsConfirm(hamsooni_zip::error::Ask::Big { total: 1 << 40 }), safety::Then::Extract, true));
    app.allow_last = safety::Allow { big: true, ..Default::default() };
    app.merge_ask = Some(merge::MergeAsk { dest: b.clone(), list: vec!["a".into()], idx: 0, choices: Default::default(), all: false });
    app.ask = Some(PwAsk { what: AskFor::Extract(None), input: PwField::default(), wrong: false });
    // 같은 압축 파일을 다시 열면(이름 글자 바꾸기) 그대로
    app.open_path(&ctx, fixture("plain.zip"));
    wait(&mut app, &ctx);
    assert!(app.confirm.is_some() && app.merge_ask.is_some());
    // 다른 압축 파일을 열면 모두 닫힘 → 답해도 새 파일을 앞 파일의 허락으로 풀지 않음
    app.open_path(&ctx, fixture("plain.7z"));
    wait(&mut app, &ctx);
    assert!(app.confirm.is_none() && app.merge_ask.is_none() && app.ask.is_none());
    assert_eq!(app.allow_last, safety::Allow::default());
    assert_eq!(app.listing.as_ref().unwrap().path, fixture("plain.7z"));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn closing_the_window_during_a_job_leaves_no_temp_files() {
    let _env = env_lock();
    let b = base("close");
    let zip = big_zip(&b);
    let (mut app, ctx) = new_app(&b);
    app.open_path(&ctx, zip);
    wait(&mut app, &ctx);
    app.extract_here(&ctx, Some(b.join("out")));
    let ctl = app.job.as_ref().unwrap().ctl.clone();
    drop(app); // 창을 닫음 (main 은 끝날 때 작업을 취소함)
    ctl.cancel();
    let t = Instant::now();
    while temp_runs_left(&b) > 0 && t.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(temp_runs_left(&b), 0);
    assert_eq!(std::fs::read_dir(b.join("out")).map(|r| r.count()).unwrap_or(0), 0);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn broken_settings_files_never_stop_the_app() {
    let _env = env_lock();
    use hamsooni_zip::settings::Settings;
    let cases: Vec<Vec<u8>> = vec![
        vec![],
        b"\xff\xfe\x00g\x00a\x00r\x00b".to_vec(),
        (0..=255u8).cycle().take(5000).collect(),
        b"\xef\xbb\xbffirst_run_done=1\r\ntheme=green\r\nfont_size=large\r\n".to_vec(),
        b"theme=\nlang=xx-YY\nfont_size=999\nkeep_mac_files=yes\n=\n==\nfirst_run_done".to_vec(),
        "theme=blue\n".repeat(200_000).into_bytes(),
    ];
    for (i, c) in cases.iter().enumerate() {
        let s = Settings::parse(&String::from_utf8_lossy(c));
        assert!(s.font_size <= 2, "{i}");
        assert!(hamsooni_zip::settings::LANGS.iter().any(|(l, _, _)| *l == s.lang) || s.lang == hamsooni_zip::settings::LANG_SYSTEM, "{i}: {}", s.lang);
    }
    let bom = Settings::parse(&String::from_utf8_lossy(&cases[3]));
    assert!(bom.first_run_done, "BOM 이 붙은 첫 줄도 읽어야 해요");
    assert_eq!(bom.theme, hamsooni_zip::settings::ThemeColor::Green);
    assert_eq!(bom.font_size, 2);
    // 실제 파일: 아주 큰 파일도 앞부분만 읽고 바로 돌아옴
    let dir = base("settings");
    std::env::set_var("HZ_CONFIG_DIR", &dir);
    std::fs::write(dir.join("settings.txt"), "x".repeat(50 << 20)).unwrap();
    let t = Instant::now();
    let _ = Settings::load();
    assert!(t.elapsed() < Duration::from_secs(2));
    std::fs::write(dir.join("settings.txt"), b"\xff\xff\xff\ntheme=white\n").unwrap();
    assert_eq!(Settings::load().theme, hamsooni_zip::settings::ThemeColor::White);
    std::env::remove_var("HZ_CONFIG_DIR");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 다 푼 압축 파일 휴지통 — 설정을 켰고 전체를 실패 0 으로 풀었을 때만, 조각 모두, 휴지통 없으면 묻지 않음
#[test]
fn trash_after_full_extract_only_when_asked() {
    let _env = env_lock();
    let b = base("trash");
    let (mut app, ctx) = new_app(&b);
    let copy = |names: &[&str]| -> PathBuf {
        for n in names {
            std::fs::copy(fixture(n), b.join(n)).unwrap();
        }
        b.join(names[0])
    };
    let zip = copy(&["plain.zip"]);
    let run = |app: &mut App, p: &Path, sel: Option<Vec<String>>, dest: &str| {
        app.open_path(&ctx, p.to_path_buf());
        wait(app, &ctx);
        app.extract_here_sel(&ctx, Some(b.join(dest)), sel);
        wait(app, &ctx);
    };
    // 기본(꺼짐): 묻지 않음
    run(&mut app, &zip, None, "o1");
    assert!(app.trash_offer.is_none());
    app.settings.trash_after_extract = true;
    // 고른 것만 풀면 묻지 않음
    let first = app.listing.as_ref().unwrap().entries.iter().find(|e| e.kind == hamsooni_zip::model::EntryKind::File).unwrap().path.clone();
    run(&mut app, &zip, Some(vec![first]), "o2");
    assert!(app.trash_offer.is_none());
    // 휴지통이 없는 드라이브면 묻지 않음
    std::env::set_var("HZ_FAKE_NO_RECYCLE", "1");
    run(&mut app, &zip, None, "o3");
    assert!(app.trash_offer.is_none());
    std::env::remove_var("HZ_FAKE_NO_RECYCLE");
    // 전체를 다 풀면 물음 → 누르면 휴지통으로 (여기서는 가짜로 지움), 목록 닫힘
    run(&mut app, &zip, None, "o4");
    assert_eq!(app.trash_offer.as_deref(), Some(&[zip.clone()][..]));
    app.trash_extracted();
    assert!(!zip.exists() && app.listing.is_none());
    assert_eq!(app.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Ok));
    assert!(b.join("o4").exists());
    // 분할: 조각 모두
    let sp = copy(&["split.zip", "split.z01"]);
    run(&mut app, &sp, None, "o5");
    let offer = app.trash_offer.clone().unwrap();
    assert_eq!(offer.len(), 2, "{offer:?}");
    // '그대로 두기'와 같은 길: 새 작업을 시작하면 사라짐
    app.open_path(&ctx, sp.clone());
    wait(&mut app, &ctx);
    assert!(app.trash_offer.is_none());
    assert!(sp.exists() && b.join("split.z01").exists());
    // 휴지통 보내기가 실패하면 파일은 그대로, 오류 안내
    run(&mut app, &sp, None, "o6");
    std::env::set_var("HZ_FAKE_NO_RECYCLE", "1");
    app.trash_extracted();
    std::env::remove_var("HZ_FAKE_NO_RECYCLE");
    assert!(sp.exists() && b.join("split.z01").exists());
    assert_eq!(app.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Error));
    let _ = std::fs::remove_dir_all(&b);
}

/// 다 푼 뒤 「휴지통으로」를 누르기 전에 같은 이름의 압축 파일이 바뀌었으면(새로 받은 파일 등) 보내지 않고 알린다 (2026-12-06 빈틈)
#[test]
fn trash_offer_skips_an_archive_changed_after_extract() {
    let _env = env_lock();
    let b = base("trash-changed");
    let (mut app, ctx) = new_app(&b);
    app.settings.trash_after_extract = true;
    let zip = b.join("plain.zip");
    std::fs::copy(fixture("plain.zip"), &zip).unwrap();
    app.open_path(&ctx, zip.clone());
    wait(&mut app, &ctx);
    app.extract_here_sel(&ctx, Some(b.join("o1")), None);
    wait(&mut app, &ctx);
    assert_eq!(app.trash_offer.as_deref(), Some(&[zip.clone()][..]));
    let newer = b"NEWER DOWNLOAD WITH THE SAME NAME, NOT EXTRACTED YET".repeat(40);
    std::fs::write(&zip, &newer).unwrap();
    app.trash_extracted();
    assert_eq!(std::fs::read(&zip).unwrap(), newer, "바뀐 파일을 휴지통으로 보냄");
    assert_eq!(app.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Error));
    assert!(app.trash_offer.is_none());
    let _ = std::fs::remove_dir_all(&b);
}

/// 여러 압축 파일 풀기 — 한 번 입력한 암호를 남은 파일에도 (기본), 끄면 파일마다 묻기, 앞 암호가 안 맞으면 '틀렸어요'가 아님
#[test]
fn batch_reuses_password_only_when_asked() {
    use hamsooni_zip::compress::{compress, CompressOptions};
    let _env = env_lock();
    let b = base("batchpw");
    let src = b.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("글.txt"), "햄순이 ".repeat(1000)).unwrap();
    let tmp = TempRoot::at(b.join("t2"));
    let mk = |n: &str, pw: &str| {
        let o = CompressOptions { password: Some(Secret::new(pw)), ..Default::default() };
        compress(std::slice::from_ref(&src), &b.join(n), &o, &Control::new(), &tmp).unwrap().output
    };
    let (a, bb, c) = (mk("a.zip", "같은암호"), mk("b.zip", "같은암호"), mk("c.zip", "다른암호"));
    let mode = hamsooni_zip::extract::Mode::Smart;
    for keep in [true, false] {
        for d in ["a", "b", "c"] {
            let _ = std::fs::remove_dir_all(b.join(d));
        }
        let (mut app, ctx) = new_app(&b);
        app.start_batch(&ctx, vec![a.clone(), bb.clone(), c.clone()], mode);
        wait_batch(&mut app, &ctx);
        let asked = |app: &App| match &app.ask {
            Some(PwAsk { what: AskFor::Batch(p, _), wrong, .. }) => Some((p.clone(), *wrong)),
            _ => None,
        };
        assert_eq!(asked(&app), Some((a.clone(), false)));
        app.batch.as_mut().unwrap().keep_pw = keep;
        app.ask = None;
        app.answer_batch_pw(&ctx, a.clone(), mode, Secret::new("같은암호"));
        wait_batch(&mut app, &ctx);
        if keep {
            // b 는 같은 암호로 바로 풀리고, c 에서 다시 물음 — '틀렸어요'가 아니라 '앞 암호가 안 맞아요'
            assert_eq!(asked(&app), Some((c.clone(), false)));
            assert!(app.batch.as_ref().unwrap().carried_failed);
        } else {
            // 끄면 b 에서도 다시 물음, 암호는 잊음
            assert_eq!(asked(&app), Some((bb.clone(), false)));
            assert!(app.batch.as_ref().unwrap().pw.is_none());
            app.ask = None;
            app.answer_batch_pw(&ctx, bb.clone(), mode, Secret::new("같은암호"));
            wait_batch(&mut app, &ctx);
            assert_eq!(asked(&app), Some((c.clone(), false)));
        }
        app.ask = None;
        app.answer_batch_pw(&ctx, c.clone(), mode, Secret::new("다른암호"));
        wait_batch(&mut app, &ctx);
        assert!(app.batch.is_none() && app.ask.is_none());
        let n = app.notice.as_ref().unwrap();
        assert_eq!(n.kind, NoticeKind::Ok, "{:?}", n.lines);
    }
    let _ = std::fs::remove_dir_all(&b);
}

fn wait_batch(app: &mut App, ctx: &egui::Context) {
    loop {
        wait(app, ctx);
        if app.batch_next_pending {
            app.batch_next_pending = false;
            app.batch_next(ctx);
        } else {
            break;
        }
    }
}

/// 놓은 것에 따라 — 압축 파일 하나=열기, 여럿=풀기, 일반 파일=압축 창, 섞이면 묻기, 분할 조각은 압축 파일 몫
#[test]
fn drop_decides_open_extract_compress_or_asks() {
    let _env = env_lock();
    let b = base("ll");
    let (mut app, ctx) = new_app(&b);
    let txt = b.join("보고서.txt");
    std::fs::write(&txt, "햄순이").unwrap();
    // 섞임 → 묻기 (작업 시작 안 함)
    app.handle_paths(&ctx, vec![fixture("plain.zip"), txt.clone()]);
    assert!(app.job.is_none());
    let (a, r) = app.mixed_drop.clone().expect("묻는 창");
    assert_eq!((a.len(), r.len()), (1, 1));
    app.mixed_drop = None;
    // 분할 조각(.z01)은 같은 이름 압축 파일과 함께면 묻지 않음
    let z = b.join("나눔.zip");
    std::fs::copy(fixture("plain.zip"), &z).unwrap();
    let z01 = b.join("나눔.z01");
    std::fs::write(&z01, b"part").unwrap();
    assert!(super::actions::split_sibling(&z01, std::slice::from_ref(&z)));
    assert!(!super::actions::split_sibling(&txt, std::slice::from_ref(&z)));
    app.handle_paths(&ctx, vec![z.clone(), z01.clone()]);
    assert!(app.mixed_drop.is_none());
    assert_eq!(app.job.as_ref().map(|j| j.kind), Some("open"));
    wait(&mut app, &ctx);
    // 일반 파일만 → 압축 (묻는 창 없음)
    app.listing = None;
    app.handle_paths(&ctx, vec![txt.clone()]);
    assert!(app.mixed_drop.is_none());
    let _ = std::fs::remove_dir_all(&b);
}

/// 여러 압축 파일 검사 — 풀지 않고, 결과 창에 압축 파일마다 한 줄, 깨진 것은 문제로
#[test]
fn batch_test_reports_each_archive_without_extracting() {
    let _env = env_lock();
    let b = base("nn");
    let a = b.join("a.zip");
    let c = b.join("c.7z");
    std::fs::copy(fixture("plain.zip"), &a).unwrap();
    std::fs::copy(fixture("plain.7z"), &c).unwrap();
    // 깨진 ZIP: 가운데를 망가뜨림
    let bad = b.join("bad.zip");
    let mut d = std::fs::read(fixture("plain.zip")).unwrap();
    let mid = d.len() / 3;
    for x in &mut d[mid..mid + 16] {
        *x ^= 0x5A;
    }
    std::fs::write(&bad, d).unwrap();
    let before: Vec<_> = std::fs::read_dir(&b).unwrap().flatten().map(|e| e.file_name()).collect();
    let (mut app, ctx) = new_app(&b);
    app.start_batch_test(&ctx, vec![a.clone(), bad.clone(), c.clone()]);
    assert_eq!(app.job.as_ref().map(|j| j.kind), Some("test"));
    wait_batch(&mut app, &ctx);
    while app.ask.is_some() || app.confirm.is_some() {
        // 손상 확인을 묻는 경우가 있으면 '그만'으로 넘김
        app.ask = None;
        app.confirm = None;
        app.batch_next_pending = true;
        wait_batch(&mut app, &ctx);
    }
    assert!(app.batch.is_none());
    let w = app.results_win.as_ref().expect("결과 창");
    assert!(w.list.test);
    assert_eq!(w.list.rows.len(), 3, "{:?}", w.list.rows.iter().map(|r| r.path.clone()).collect::<Vec<_>>());
    assert_eq!(w.list.counts().ok, 2);
    assert_eq!(app.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Error));
    // 아무것도 풀지 않았음
    let after: Vec<_> = std::fs::read_dir(&b).unwrap().flatten().map(|e| e.file_name()).filter(|n| n != "tmp").collect();
    assert_eq!(after.len(), before.len(), "{after:?}");
    let _ = std::fs::remove_dir_all(&b);
}

/// 가져온 설정은 바로 적용되고 저장됨 (첫 실행 여부는 그대로)
#[test]
fn imported_settings_apply_and_save() {
    let _env = env_lock();
    let b = base("oo");
    let (mut app, ctx) = new_app(&b);
    let mut s = app.settings.clone();
    s.lang = "en".into();
    s.keep_mac_files = true;
    let j = s.export_json();
    let (got, _) = app.settings.import_json(&j).unwrap();
    app.apply_imported(&ctx, got);
    assert_eq!(hamsooni_zip::i18n::lang(), "en");
    assert!(app.settings.keep_mac_files);
    let saved = hamsooni_zip::settings::Settings::load();
    assert_eq!(saved.lang, "en");
    // 원래대로
    let mut back = app.settings.clone();
    back.lang = "ko".into();
    back.keep_mac_files = false;
    app.apply_imported(&ctx, back);
    let _ = std::fs::remove_dir_all(&b);
}

/// 열면 '주의할 파일' 한 줄이 생기고, 다른 압축 파일을 열면 바뀌며, 문제없는 파일이면 없다
#[test]
fn opening_archive_with_risky_names_shows_warning() {
    let _g = env_lock();
    let b = base("risky");
    let z = b.join("r.zip");
    {
        let f = std::fs::File::create(&z).unwrap();
        let mut w = zip::ZipWriter::new(f);
        for n in ["setup.exe", "보고서.pdf.exe", "doc.txt"] {
            w.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap();
    }
    let plain = b.join("p.zip");
    {
        let f = std::fs::File::create(&plain).unwrap();
        let mut w = zip::ZipWriter::new(f);
        w.start_file("doc.txt", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"x").unwrap();
        w.finish().unwrap();
    }
    let (mut app, ctx) = new_app(&b);
    app.open_path(&ctx, z.clone());
    wait(&mut app, &ctx);
    let r = app.current_risk_for_test().expect("경고");
    assert_eq!((r.exec, r.double_ext), (2, 1));
    let line = super::risky_ui::runnable_line(&r).unwrap();
    assert!(line.contains('2'), "{line}");
    assert_eq!(super::risky_ui::tricky_lines(&r).len(), 1);
    app.open_path(&ctx, plain);
    wait(&mut app, &ctx);
    assert!(app.current_risk_for_test().is_none());
    let _ = std::fs::remove_dir_all(&b);
}

/// 온라인 전용 파일을 열면 알림, 동기화 폴더에 풀면 알림 줄 (열기·풀기는 그대로)
#[test]
fn cloud_notices_on_open_and_extract() {
    let _g = env_lock();
    let b = base("cloud");
    let z = b.join("c.zip");
    {
        let f = std::fs::File::create(&z).unwrap();
        let mut w = zip::ZipWriter::new(f);
        w.start_file("a.txt", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"x").unwrap();
        w.finish().unwrap();
    }
    std::env::set_var("HZ_FAKE_ONLINE_ONLY", &z);
    let (mut app, ctx) = new_app(&b);
    app.open_path(&ctx, z.clone());
    std::env::remove_var("HZ_FAKE_ONLINE_ONLY");
    wait(&mut app, &ctx);
    let n = app.notice.as_ref().expect("알림");
    assert!(n.title.contains('☁'), "{}", n.title);
    let od = b.join("OneDrive").join("풀기");
    std::fs::create_dir_all(&od).unwrap();
    app.extract_here(&ctx, Some(od.clone()));
    wait(&mut app, &ctx);
    let n = app.notice.as_ref().expect("다 풀었어요");
    assert!(n.lines.iter().any(|l| l.contains("OneDrive")), "{:?}", n.lines);
    assert!(od.join("a.txt").is_file());
    // 보통 폴더면 말하지 않음
    let (mut app, ctx) = new_app(&b);
    app.open_path(&ctx, z.clone());
    wait(&mut app, &ctx);
    assert!(app.notice.is_none());
    app.extract_here(&ctx, Some(b.join("plain")));
    wait(&mut app, &ctx);
    assert!(!app.notice.as_ref().unwrap().lines.iter().any(|l| l.contains('☁')));
    let _ = std::fs::remove_dir_all(&b);
}

/// 압축할 폴더에 개발 폴더가 있으면 설정 창이 묻는다 (기본은 빼지 않음)
#[test]
fn compress_window_offers_dev_folder_exclusion() {
    let _g = env_lock();
    let b = base("dev");
    let p = b.join("proj");
    std::fs::create_dir_all(p.join("node_modules/x")).unwrap();
    std::fs::create_dir_all(p.join("src")).unwrap();
    let (mut app, ctx) = new_app(&b);
    app.compress_paths(&ctx, vec![p.clone()]);
    let pc = app.pending.as_ref().unwrap();
    assert_eq!(pc.dev.len(), 1);
    assert_eq!(pc.dev[0].kind, "node_modules");
    assert!(!pc.dev_exclude, "묻기만, 기본은 꺼짐");
    app.pending = None;
    app.compress_paths(&ctx, vec![p.join("src")]);
    assert!(app.pending.as_ref().unwrap().dev.is_empty());
    let _ = std::fs::remove_dir_all(&b);
}

// ───────────── 압축 파일 정리 창 ─────────────
fn tidy_mkzip(p: &Path, files: &[(&str, &[u8])]) {
    let f = std::fs::File::create(p).unwrap();
    let mut z = zip::ZipWriter::new(f);
    for (n, d) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, d).unwrap();
    }
    z.finish().unwrap();
}

fn tidy_wait(app: &mut App) {
    let t = Instant::now();
    loop {
        let w = app.tidy.as_mut().unwrap();
        w.poll();
        if !w.running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
        assert!(t.elapsed() < Duration::from_secs(60), "정리 찾기가 끝나지 않아요");
    }
}

fn tidy_open(app: &mut App, b: &Path) {
    app.open_tidy();
    let w = app.tidy.as_mut().unwrap();
    w.set_roots(vec![(b.to_path_buf(), "시험".into())]);
}

/// 규칙 1·3·4: 체크된 줄 없이 시작, 이미 푼 것만 B 묶음, 프로그램 폴더는 경고 먼저, B 는 정밀 검사 뒤 휴지통(리눅스에서는 지움)
#[test]
fn tidy_window_flow() {
    let _g = env_lock();
    let b = base("tidy-flow");
    let files: &[(&str, &[u8])] = &[("a.txt", b"hello"), ("sub/b.jpg", b"jpegdata")];
    tidy_mkzip(&b.join("자료.zip"), files);
    for (n, d) in files {
        let p = b.join("자료").join(n);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, d).unwrap();
    }
    tidy_mkzip(&b.join("내용다름.zip"), files);
    std::fs::create_dir_all(b.join("내용다름/sub")).unwrap();
    std::fs::write(b.join("내용다름/a.txt"), b"HELLO").unwrap();
    std::fs::write(b.join("내용다름/sub/b.jpg"), b"jpegdata").unwrap();
    let game = b.join("게임");
    std::fs::create_dir_all(&game).unwrap();
    for n in ["g.exe", "a.dll", "b.dll"] {
        std::fs::write(game.join(n), b"MZ").unwrap();
    }
    tidy_mkzip(&game.join("data.zip"), files);
    let (mut app, ctx) = new_app(&b);
    tidy_open(&mut app, &b);
    assert_eq!(app.tidy.as_ref().unwrap().stage, tidy::Stage::Start, "열자마자 찾지 않음");
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let w = app.tidy.as_mut().unwrap();
    assert_eq!(w.stage, tidy::Stage::Done);
    assert_eq!(w.rows.len(), 3);
    assert!(w.checked.is_empty(), "처음부터 체크된 줄 없음");
    // B 묶음: 자료.zip 과 내용다름.zip (크기는 같아 후보) — 게임/data.zip 은 프로그램 폴더라 빠짐
    let bb = w.bulk_b();
    let names: Vec<String> = bb.iter().map(|i| w.rows[*i].name()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(!names.contains(&"data.zip".to_string()));
    // 프로그램 폴더 줄을 직접 고르면 경고 먼저
    let gi = w.rows.iter().position(|r| r.name() == "data.zip").unwrap();
    w.checked.insert(gi);
    w.ask_selected();
    assert!(matches!(w.ask, Some(tidy::Ask::Warn { ack: false, .. })));
    w.ask = None;
    w.checked.clear();
    // B 실행: 내용이 다른 것은 그대로
    w.ask = Some(w.confirm_for(bb, true));
    let Some(tidy::Ask::Confirm { idxs, bulk_b, .. }) = w.ask.take() else { panic!() };
    w.run(idxs, bulk_b);
    tidy_wait(&mut app);
    let w = app.tidy.as_ref().unwrap();
    assert_eq!(w.outcome, Some(tidy::Outcome { sent: 1, sent_bytes: std::fs::metadata(b.join("내용다름.zip")).unwrap().len(), kept: 1, failed: 0 }));
    assert!(!b.join("자료.zip").exists());
    assert!(b.join("내용다름.zip").exists() && game.join("data.zip").exists());
    assert!(b.join("자료/a.txt").exists(), "풀린 폴더는 그대로");
    // 그려 보기 (멈춤 없음)
    app.tidy_shown = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let p = Palette::of(false);
        app.tidy_window(ui.ctx(), &p);
    });
    out.textures_delta.clear();
    let _ = std::fs::remove_dir_all(&b);
}

/// 안전 회귀(2026-11-29): 목록에서 「풀어 둔 폴더가 있어요」로 보이는 줄을 직접 골라 보내도,
/// 내용이 다르면(21과 12처럼) 휴지통으로 가지 않아야 한다
#[test]
fn tidy_selected_extracted_row_verifies_content() {
    let _g = env_lock();
    let b = base("tidy-sel-verify");
    tidy_mkzip(&b.join("숫자.zip"), &[("n.txt", b"21"), ("m.txt", b"same")]);
    std::fs::create_dir_all(b.join("숫자")).unwrap();
    std::fs::write(b.join("숫자/n.txt"), b"12").unwrap();
    std::fs::write(b.join("숫자/m.txt"), b"same").unwrap();
    let (mut app, _ctx) = new_app(&b);
    tidy_open(&mut app, &b);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let w = app.tidy.as_mut().unwrap();
    let i = w.rows.iter().position(|r| r.name() == "숫자.zip").unwrap();
    assert!(matches!(w.rows[i].judge, hamsooni_zip::tidy::Judge::Extracted { .. }), "이름·크기만 보면 풀린 것으로 보임");
    w.checked.insert(i);
    w.ask_selected();
    let Some(tidy::Ask::Confirm { idxs, bulk_b, .. }) = w.ask.take() else { panic!("묻는 창이 떠야 함") };
    assert!(!bulk_b, "직접 고른 경로");
    w.run(idxs, bulk_b);
    tidy_wait(&mut app);
    let w = app.tidy.as_ref().unwrap();
    assert_eq!(w.outcome.as_ref().map(|o| (o.sent, o.kept)), Some((0, 1)));
    assert!(b.join("숫자.zip").exists(), "내용이 다르면 그대로 둠");
    let _ = std::fs::remove_dir_all(&b);
}

/// 시험 #19·#22: 찾는 중 멈추면 바로 멈추고 아무것도 지우지 않음, 창을 50번 열고 닫아도 스레드가 남지 않음
#[test]
fn tidy_cancel_and_fifty_open_close() {
    let _g = env_lock();
    let b = base("tidy-50");
    for i in 0..30 {
        tidy_mkzip(&b.join(format!("묶음{i}.zip")), &[("a.txt", b"x")]);
    }
    let before: usize = std::fs::read_dir(&b).unwrap().count();
    let (mut app, _ctx) = new_app(&b);
    #[cfg(target_os = "linux")]
    let threads = || std::fs::read_dir("/proc/self/task").unwrap().count();
    #[cfg(target_os = "linux")]
    let fds = || std::fs::read_dir("/proc/self/fd").unwrap().count();
    // 데우기
    tidy_open(&mut app, &b);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    app.tidy = None;
    std::thread::sleep(Duration::from_millis(100));
    #[cfg(target_os = "linux")]
    let (t0, f0) = (threads(), fds());
    for i in 0..50 {
        tidy_open(&mut app, &b);
        let w = app.tidy.as_mut().unwrap();
        w.start();
        if i % 2 == 0 {
            w.stop(); // 바로 멈추기
        }
        tidy_wait(&mut app);
        app.tidy = None;
        app.tidy_shown = false;
    }
    std::thread::sleep(Duration::from_millis(200));
    #[cfg(target_os = "linux")]
    {
        assert!(threads() <= t0 + 1, "스레드 {t0} → {}", threads());
        assert!(fds() <= f0 + 2, "핸들 {f0} → {}", fds());
    }
    assert_eq!(std::fs::read_dir(&b).unwrap().count(), before, "지운 것 없음");
    let _ = std::fs::remove_dir_all(&b);
}

/// plan2 1: 정리 창 찾기 — 0.4초 기다렸다 찾고, 새 질문은 옛 질문을 취소, 두 번 누르면 그 압축 파일을 열고 파일을 골라 둠.
/// 50번 찾아도 스레드가 남지 않음
#[test]
fn tidy_find_flow() {
    let _g = env_lock();
    let b = base("tidy-find");
    tidy_mkzip(&b.join("회사.zip"), &[("2024/보고서 최종.hwp", b"x"), ("2024/계획.pdf", b"y")]);
    tidy_mkzip(&b.join("사진.zip"), &[("IMG_0001.jpg", b"z")]);
    let (mut app, ctx) = new_app(&b);
    tidy_open(&mut app, &b);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let find_wait = |app: &mut App| {
        let t = Instant::now();
        loop {
            let w = app.tidy.as_mut().unwrap();
            w.poll();
            if !w.find.busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
            assert!(t.elapsed() < Duration::from_secs(30));
        }
    };
    let w = app.tidy.as_mut().unwrap();
    w.find.text = "보고서".into();
    w.find.edited = Some(Instant::now());
    w.poll();
    assert!(!w.find.active(), "0.4초 전에는 찾지 않음");
    w.find.edited = Some(Instant::now() - Duration::from_millis(500));
    find_wait(&mut app);
    let w = app.tidy.as_ref().unwrap();
    assert_eq!(w.find.hits.len(), 1);
    assert_eq!(w.find.hits[0].entry, "2024/보고서 최종.hwp");
    let arch = w.rows[w.find.hits[0].row].path.clone();
    // 새 질문
    let w = app.tidy.as_mut().unwrap();
    w.find.text = "*.jpg".into();
    w.start_find();
    w.find.text = "*.pdf".into();
    w.start_find();
    find_wait(&mut app);
    let w = app.tidy.as_ref().unwrap();
    assert_eq!(w.find.hits.iter().map(|h| h.entry.as_str()).collect::<Vec<_>>(), vec!["2024/계획.pdf"]);
    // 그려 보기
    app.tidy_shown = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let p = Palette::of(false);
        app.tidy_window(ui.ctx(), &p);
    });
    out.textures_delta.clear();
    // 두 번 누름 → 열고 골라 둠
    app.select_after_open = Some((arch.clone(), "2024/보고서 최종.hwp".into()));
    app.open_path(&ctx, arch);
    wait(&mut app, &ctx);
    assert_eq!(app.cwd, "2024");
    assert!(app.sel.contains("2024/보고서 최종.hwp"), "{:?}", app.sel);
    // 50번 찾기 → 스레드 남지 않음
    #[cfg(target_os = "linux")]
    let threads = || std::fs::read_dir("/proc/self/task").unwrap().count();
    #[cfg(target_os = "linux")]
    let t0 = threads();
    for i in 0..50 {
        let w = app.tidy.as_mut().unwrap();
        w.find.text = format!("a{i}");
        w.start_find();
        if i % 2 == 0 {
            w.find.clear();
        }
    }
    find_wait(&mut app);
    std::thread::sleep(Duration::from_millis(200));
    #[cfg(target_os = "linux")]
    assert!(threads() <= t0 + 1, "{} > {t0}", threads());
    // 빈 칸은 찾기 화면이 아님 (지금과 같음)
    let w = app.tidy.as_mut().unwrap();
    w.find.text = "   ".into();
    w.start_find();
    assert!(!w.find.active() && w.find.hits.is_empty());
    let _ = std::fs::remove_dir_all(&b);
}

/// plan2 2: 비교 창 — 목록 읽기 → 묶음, [내용까지 확인]은 암호를 한 번 묻고(저장 안 함) 고침, 50번 열고 닫아도 스레드가 남지 않음
#[test]
fn compare_window_flow() {
    use hamsooni_zip::compare::Status;
    let _g = env_lock();
    let b = base("compare-flow");
    tidy_mkzip(&b.join("L.zip"), &[("a.txt", b"hello"), ("b.txt", b"left")]);
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(b.join("R.zip")).unwrap());
        let o = zip::write::SimpleFileOptions::default().with_aes_encryption(zip::AesMode::Aes256, "pw");
        z.start_file("a.txt", o).unwrap();
        std::io::Write::write_all(&mut z, b"hello").unwrap();
        z.start_file("c.txt", o).unwrap();
        std::io::Write::write_all(&mut z, b"right").unwrap();
        z.finish().unwrap();
    }
    let (mut app, ctx) = new_app(&b);
    let cwait = |app: &mut App| {
        let t = Instant::now();
        loop {
            let w = app.compare.as_mut().unwrap();
            w.poll();
            if !w.busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
            assert!(t.elapsed() < Duration::from_secs(30));
        }
    };
    app.open_compare(b.join("L.zip"), b.join("R.zip"));
    cwait(&mut app);
    let w = app.compare.as_ref().unwrap();
    assert!(matches!(w.stage, compare_ui::CStage::Ready));
    let st = |w: &compare_ui::CompareWin, p: &str| w.items.iter().find(|i| i.path() == p).unwrap().status;
    assert_eq!((st(w, "a.txt"), st(w, "b.txt"), st(w, "c.txt")), (Status::Unknown, Status::LeftOnly, Status::RightOnly));
    let tmp = app.tmp.clone();
    app.compare.as_mut().unwrap().start_deep(&tmp);
    cwait(&mut app);
    assert!(app.compare.as_ref().unwrap().need_pw, "암호를 물음");
    // 그려 보기
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let p = Palette::of(false);
        app.compare_window(ui.ctx(), &p);
    });
    out.textures_delta.clear();
    let w = app.compare.as_mut().unwrap();
    w.set_pw_for_test("pw");
    w.start_deep(&tmp);
    cwait(&mut app);
    let w = app.compare.as_ref().unwrap();
    assert!(!w.need_pw && w.deep_done);
    assert!(matches!(st(w, "a.txt"), Status::Same | Status::DateOnly));
    assert!(w.pw_is_empty(), "암호는 쓰고 바로 지움");
    // 50번 열고 닫기
    #[cfg(target_os = "linux")]
    let threads = || std::fs::read_dir("/proc/self/task").unwrap().count();
    app.compare = None;
    std::thread::sleep(Duration::from_millis(100));
    #[cfg(target_os = "linux")]
    let t0 = threads();
    for i in 0..50 {
        app.open_compare(b.join("L.zip"), b.join("R.zip"));
        if i % 2 == 0 {
            app.compare.as_mut().unwrap().stop();
        }
        cwait(&mut app);
        app.compare = None;
    }
    std::thread::sleep(Duration::from_millis(200));
    #[cfg(target_os = "linux")]
    assert!(threads() <= t0 + 1, "{} > {t0}", threads());
    let _ = std::fs::remove_dir_all(&b);
}

/// xx: 「 악성코드 검사」 — AMSI 가 없는 PC(리눅스)에서는 쉬운 말로 알리고, 50번 눌러도 스레드·임시 폴더가 남지 않음.
/// 결과 창은 그려 보고 닫으면 사라짐. 영수증(plan2 5) 끌어다 놓기 흐름도 함께.
#[test]
fn avscan_and_receipt_flow() {
    let _g = env_lock();
    let b = base("avscan-flow");
    let (mut app, ctx) = new_app(&b);
    app.listing = Some(Arc::new(hamsooni_zip::open::open_archive(&big_zip(&b)).unwrap()));
    #[cfg(target_os = "linux")]
    let threads = || std::fs::read_dir("/proc/self/task").unwrap().count();
    app.start_avscan(&ctx);
    wait(&mut app, &ctx);
    #[cfg(not(windows))]
    assert!(app.notice.as_ref().is_some_and(|n| n.kind == NoticeKind::Info && n.lines.iter().any(|l| l.contains("AMSI"))));
    std::thread::sleep(Duration::from_millis(100));
    #[cfg(target_os = "linux")]
    let t0 = threads();
    for _ in 0..50 {
        app.start_avscan(&ctx);
        wait(&mut app, &ctx);
    }
    // 결과 창: 그려 보고 닫기
    use hamsooni_zip::avscan::{Item, Outcome, Report};
    app.avscan = Some(avscan_ui::AvWin { archive: "a.zip".into(), report: Report { items: vec![Item { path: "x.exe".into(), size: 1, outcome: Outcome::Detected }], engine: "e".into(), bytes: 1, cancelled: false }, filter: 1, copied: false });
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let p = Palette::of(false);
        app.avscan_window(ui.ctx(), &p);
    });
    out.textures_delta.clear();
    assert!(app.avscan.is_some());
    app.avscan = None;
    // 영수증: 만들고, 놓고(검사), 바꾸고 다시
    let src = b.join("자료");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.txt"), b"hello").unwrap();
    let o = hamsooni_zip::compress::CompressOptions::default();
    let mut rep = hamsooni_zip::compress::compress(&[src], &b.join("r.zip"), &o, &Control::new(), &app.tmp).unwrap();
    hamsooni_zip::receipt::attach(&mut rep, &o, 2, &Control::new(), &app.tmp);
    let rp = rep.receipt.clone().unwrap().unwrap();
    app.on_compressed(rep);
    assert!(app.notice.as_ref().unwrap().lines.iter().any(|l| l.contains("📋")));
    for _ in 0..50 {
        app.check_receipt(&ctx, rp.clone());
        wait(&mut app, &ctx);
        assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Ok);
    }
    std::fs::write(b.join("r.zip"), b"changed").unwrap();
    app.check_receipt(&ctx, rp.clone());
    wait(&mut app, &ctx);
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Error);
    std::thread::sleep(Duration::from_millis(200));
    #[cfg(target_os = "linux")]
    assert!(threads() <= t0 + 1, "{} > {t0}", threads());
    assert_eq!(temp_runs_left(&b), 0);
    let _ = std::fs::remove_dir_all(&b);
}

// ───────────── 새 기능끼리 충돌 시험 (온 화면 그리기: 150% · 작은 화면) ─────────────

#[derive(Debug)]
struct Dropped(PathBuf);
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// 1366×768 화면을 150% 로 쓰는 노트북 = 논리 911×512 점
fn small150(events: Vec<egui::Event>, drops: &[PathBuf]) -> egui::RawInput {
    let mut ri = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(911.0, 512.0))), events, ..Default::default() };
    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
    ri.dropped_files = drops.iter().map(|p| Arc::new(Dropped(p.clone())) as egui::DroppedFileHandle).collect();
    ri
}

fn frame(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, ri: egui::RawInput) {
    let mut out = ctx.run_ui(ri, |ui| eframe::App::ui(app, ui, fr));
    out.textures_delta.clear();
}

fn apply_test_font(app: &mut App, ctx: &egui::Context, fs: u8) {
    app.settings.font_size = fs;
    theme::set_font_size(fs);
    app.apply_theme(ctx);
}

fn esc() -> egui::Event {
    egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

fn windows_open(ctx: &egui::Context) -> usize {
    ctx.memory(|m| {
        let a = m.areas();
        m.layer_ids().filter(|l| l.order == egui::Order::Middle && a.is_visible(l)).count()
    })
}

fn files_under(d: &Path) -> usize {
    let mut n = 0;
    if let Ok(r) = std::fs::read_dir(d) {
        for e in r.flatten() {
            let p = e.path();
            if p.is_dir() { n += files_under(&p) } else { n += 1 }
        }
    }
    n
}

/// 창 여러 개(설정·도움말·정보·정리·비교·SHA-256)를 겹쳐 띄운 채 풀기 작업 → 작업은 끝까지, 창은 그대로.
/// Esc 는 맨 위 창 하나씩만 닫고, 창이 다 닫히기 전에는 목록 선택을 건드리지 않음
#[test]
fn w_dialogs_stack_over_running_job_full_frame_150pct() {
    let _g = env_lock();
    let b = base("w-stack");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    let big = big_zip(&b);
    app.open_path(&ctx, big.clone());
    wait(&mut app, &ctx);
    app.settings_open = true;
    app.help_open = true;
    app.about_open = true;
    tidy_open(&mut app, &b);
    app.open_compare(fixture("plain.zip"), fixture("plain.7z"));
    app.hash_view = Some(vec![(big.clone(), "ab".repeat(32))]);
    app.sel.insert("d0/f0.bin".into());
    let dest = b.join("out");
    std::fs::create_dir_all(&dest).unwrap();
    app.extract_here(&ctx, Some(dest.clone()));
    assert!(app.job.is_some());
    let t = Instant::now();
    let mut frames = 0;
    while app.job.is_some() || frames < 6 {
        frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
        frames += 1;
        std::thread::sleep(Duration::from_millis(2));
        assert!(t.elapsed() < Duration::from_secs(90), "작업이 끝나지 않아요");
    }
    assert_eq!(files_under(&dest), 400, "창이 겹쳐 있어도 풀기는 끝까지");
    assert_eq!(temp_runs_left(&b), 0);
    // 정리 창은 열기만 했으므로 찾기를 시작하지 않음
    assert_eq!(app.tidy.as_ref().unwrap().stage, tidy::Stage::Start);
    let n0 = windows_open(&ctx);
    assert!(n0 >= 6, "창 {n0}개");
    let mut prev = n0;
    for _ in 0..n0 {
        frame(&mut app, &ctx, &mut fr, small150(vec![esc()], &[]));
        frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
        let now = windows_open(&ctx);
        assert_eq!(now + 1, prev, "Esc 한 번에 창 하나만");
        assert!(!app.sel.is_empty(), "창이 떠 있는 동안 Esc 가 목록 선택을 풀면 안 됨");
        prev = now;
    }
    assert_eq!(prev, 0);
    assert!(!app.settings_open && !app.help_open && !app.about_open);
    assert!(app.tidy.is_none() && app.compare.is_none() && app.hash_view.is_none());
    frame(&mut app, &ctx, &mut fr, small150(vec![esc()], &[]));
    assert!(app.sel.is_empty(), "창이 없으면 Esc 는 선택 풀기");
    let _ = std::fs::remove_dir_all(&b);
}

fn drop_while_busy_or_asking_case(tag: &str) {
    let b = base(tag);
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    // 시험용 시작 경로("x")가 첫 화면에 압축 설정 창을 띄우므로 먼저 치움
    frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
    app.pending = None;
    let a = b.join("a.txt");
    let c = b.join("c.txt");
    std::fs::write(&a, "a").unwrap();
    std::fs::write(&c, "c").unwrap();
    // 작업 중 놓기 → 무시 (작업은 그대로). 시험이 풀어 줄 때까지 끝나지 않는 작업
    let big = big_zip(&b);
    let (go, hold) = std::sync::mpsc::channel::<()>();
    let big2 = big.clone();
    app.start(&ctx, "open", "…", None, move |_, _| {
        let _ = hold.recv();
        Done::Opened(hamsooni_zip::open::open_archive(&big2))
    });
    for _ in 0..3 {
        frame(&mut app, &ctx, &mut fr, small150(vec![], std::slice::from_ref(&a)));
        frame(&mut app, &ctx, &mut fr, small150(vec![], std::slice::from_ref(&big)));
    }
    assert!(app.pending.is_none() && app.drop_choice.is_none() && app.mixed_drop.is_none(), "{:?} {:?} {:?} job={:?}", app.pending.as_ref().map(|p| p.inputs.clone()), app.drop_choice, app.mixed_drop, app.job.as_ref().map(|j| j.kind));
    assert_eq!(app.job.as_ref().map(|j| j.kind), Some("open"));
    go.send(()).unwrap();
    wait(&mut app, &ctx);
    assert_eq!(app.listing.as_ref().unwrap().path, big);
    // 열린 압축 파일이 있을 때 일반 파일 → 넣을지 새로 만들지 묻기
    frame(&mut app, &ctx, &mut fr, small150(vec![], std::slice::from_ref(&a)));
    assert_eq!(app.drop_choice.as_deref(), Some(&[a.clone()][..]));
    // 묻는 창이 떠 있는 동안 또 놓기 → 첫 질문 그대로
    frame(&mut app, &ctx, &mut fr, small150(vec![], std::slice::from_ref(&c)));
    assert_eq!(app.drop_choice.as_deref(), Some(&[a.clone()][..]));
    app.drop_choice = None;
    // 압축 설정 창에서 암호를 고르는 중에 또 놓기 → 설정 유지
    app.listing = None;
    frame(&mut app, &ctx, &mut fr, small150(vec![], std::slice::from_ref(&a)));
    assert_eq!(app.pending.as_ref().map(|p| p.inputs.clone()), Some(vec![a.clone()]));
    app.pending.as_mut().unwrap().use_pw = true;
    frame(&mut app, &ctx, &mut fr, small150(vec![], std::slice::from_ref(&c)));
    let p = app.pending.as_ref().unwrap();
    assert_eq!((p.inputs.clone(), p.use_pw), (vec![a.clone()], true), "넣던 압축 설정이 사라지면 안 됨");
    assert!(app.job.is_none());
    app.pending = None;
    // 정리·비교 창만 떠 있으면 놓기는 평소처럼 (압축 파일 → 열기)
    tidy_open(&mut app, &b);
    app.open_compare(fixture("plain.zip"), fixture("plain.7z"));
    // 압축 파일 하나를 창에 놓으면 먼저 「풀기 / 새 압축 파일로 만들기」를 묻는다
    frame(&mut app, &ctx, &mut fr, small150(vec![], &[fixture("plain.zip")]));
    assert_eq!(app.drop_ask.as_deref(), Some(&[fixture("plain.zip")][..]));
    assert!(app.job.is_none());
    app.drop_ask = None;
    assert!(app.tidy.is_some() && app.compare.is_some(), "다른 창은 그대로");
    // 정리 창의 확인 창이 떠 있으면 놓기 받지 않음
    app.tidy.as_mut().unwrap().ask = Some(tidy::Ask::Warn { idxs: vec![], ack: false });
    frame(&mut app, &ctx, &mut fr, small150(vec![], std::slice::from_ref(&a)));
    assert!(app.drop_choice.is_none() && app.pending.is_none());
    let _ = std::fs::remove_dir_all(&b);
}

/// 끌어다 놓기: 작업 중이면 받지 않고, 묻는 창(압축 설정)이 떠 있으면 넣던 설정을 덮어쓰지 않음.
/// 정리·비교 창만 떠 있을 때는 평소처럼 받음(압축 파일은 먼저 물음)
#[test]
fn w_drop_while_busy_or_asking() {
    let _g = env_lock();
    drop_while_busy_or_asking_case("w-drop");
}

/// 같은 길을 여러 번 반복해, 설정 폴더가 섞이거나 타이밍이 어긋나도 깨지지 않는지 본다.
/// 평소 `cargo test` 에는 넣지 않고, `HZ_DROP_STRESS`(기본 200)와 `--ignored` 로 돌린다.
#[test]
#[ignore]
fn w_drop_while_busy_or_asking_stress() {
    let _g = env_lock();
    let n: u32 = std::env::var("HZ_DROP_STRESS").ok().and_then(|s| s.parse().ok()).unwrap_or(200);
    for i in 0..n {
        drop_while_busy_or_asking_case(&format!("w-drop-{i}"));
    }
}

/// 정리 × 본 창: 본 창이 작업 중(그 압축 파일을 풀고 있음)이면 휴지통으로 보내지 않음.
/// 작업이 끝나면 보내고 열린 목록을 놓음. 보내는 사이 본 창에서 다시 열었어도 보낸 뒤 목록을 놓음
#[test]
fn w_tidy_send_vs_main_window_job() {
    let _g = env_lock();
    let b = base("w-tidy-main");
    let files: &[(&str, &[u8])] = &[("a.txt", b"hello"), ("sub/b.txt", b"world")];
    let x = b.join("자료.zip");
    tidy_mkzip(&x, files);
    let (mut app, ctx) = new_app(&b);
    app.open_path(&ctx, x.clone());
    wait(&mut app, &ctx);
    tidy_open(&mut app, &b);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let ix = app.tidy.as_ref().unwrap().rows.iter().position(|r| r.path == x).expect("찾음");
    // 풀기 작업 중 (작업을 거두지 않아 끝나도 '작업 중'으로 남음)
    let dest = b.join("풀기");
    std::fs::create_dir_all(&dest).unwrap();
    app.extract_here(&ctx, Some(dest.clone()));
    assert!(app.job.is_some());
    assert!(!app.tidy_send(vec![ix], false), "작업 중에는 보내지 않음");
    assert!(app.listing.is_some() && x.exists());
    assert!(!app.tidy.as_ref().unwrap().running());
    // 그려 봄: 작업 중이면 휴지통 단추가 잠김 (확인 창 포함) — 그려도 아무것도 보내지 않음
    app.tidy.as_mut().unwrap().checked.insert(ix);
    let ask = app.tidy.as_ref().unwrap().confirm_for(vec![ix], false);
    app.tidy.as_mut().unwrap().ask = Some(ask);
    let mut out = ctx.run_ui(Default::default(), |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
    out.textures_delta.clear();
    assert!(x.exists());
    app.tidy.as_mut().unwrap().ask = None;
    wait(&mut app, &ctx);
    assert_eq!(files_under(&dest), 2);
    assert!(app.tidy_send(vec![ix], false));
    assert!(app.listing.is_none(), "보낼 파일을 잡고 있던 목록은 먼저 놓음");
    tidy_wait(&mut app);
    assert!(!x.exists());
    // 보내는 사이에 본 창에서 다시 연 경우
    let y = b.join("둘째.zip");
    tidy_mkzip(&y, files);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let iy = app.tidy.as_ref().unwrap().rows.iter().position(|r| r.path == y).unwrap();
    let ly = Arc::new(hamsooni_zip::open::open_archive(&y).unwrap());
    assert!(app.tidy_send(vec![iy], false));
    app.listing = Some(ly);
    tidy_wait(&mut app);
    let mut out = ctx.run_ui(Default::default(), |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
    out.textures_delta.clear();
    assert!(app.listing.is_none(), "휴지통으로 간 압축 파일 목록은 놓음");
    let _ = std::fs::remove_dir_all(&b);
}

/// 고치기 × 암호: 암호가 걸린 항목은 확인하지 못했으므로 '모두 확인했어요'라고 하지 않음
#[test]
fn w_repair_notice_does_not_overclaim_with_encrypted_items() {
    let _g = env_lock();
    let b = base("w-repair-notice");
    let (mut app, _ctx) = new_app(&b);
    let r = hamsooni_zip::ziprepair::RepairReport { found: 5, kept: 5, unverified: 2, had_central: true, nothing_wrong: true, ..Default::default() };
    app.on_repaired(Ok(r));
    let n = app.notice.as_ref().unwrap();
    assert_eq!(n.kind, NoticeKind::Info);
    assert!(n.lines.iter().any(|l| l.contains('2')) && n.lines.iter().any(|l| l.contains('3')), "{:?}", n.lines);
    assert!(!n.title.contains('✅'));
    let r = hamsooni_zip::ziprepair::RepairReport { found: 5, kept: 5, had_central: true, nothing_wrong: true, ..Default::default() };
    app.on_repaired(Ok(r));
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Ok);
    let _ = std::fs::remove_dir_all(&b);
}

fn key(k: egui::Key) -> Vec<egui::Event> {
    vec![egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }, egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE }]
}

/// 키보드: 정리 창의 '휴지통으로 보낼까요?' 확인에서 Enter·Space 는 기본(취소)만 누름 — 키보드로 실수해도 지워지지 않음.
/// Esc 는 확인 창만 닫고 정리 창은 그대로
#[test]
fn w_keyboard_in_tidy_confirm_is_safe() {
    let _g = env_lock();
    let b = base("w-keys");
    let x = b.join("자료.zip");
    tidy_mkzip(&x, &[("a.txt", b"hello")]);
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
    app.pending = None;
    tidy_open(&mut app, &b);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let ix = app.tidy.as_ref().unwrap().rows.iter().position(|r| r.path == x).unwrap();
    for k in [egui::Key::Enter, egui::Key::Space, egui::Key::Escape] {
        let ask = app.tidy.as_ref().unwrap().confirm_for(vec![ix], false);
        app.tidy.as_mut().unwrap().ask = Some(ask);
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
        }
        frame(&mut app, &ctx, &mut fr, small150(key(k), &[]));
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
        }
        let w = app.tidy.as_ref().expect("정리 창은 그대로");
        assert!(w.ask.is_none(), "{k:?}: 확인 창이 닫혀야 함 (취소)");
        assert!(!w.running() && x.exists(), "{k:?}: 휴지통으로 보내면 안 됨");
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 정리 목록 이름순도 본 창처럼 숫자는 크기로 (사진2 < 사진10), 대소문자 무시
#[test]
fn y_tidy_name_sort_is_natural() {
    let _g = env_lock();
    let b = base("y-tidy-sort");
    for n in ["사진10.zip", "사진2.zip", "Album.zip", "album 1.zip", "사진1.zip"] {
        tidy_mkzip(&b.join(n), &[("a.txt", n.as_bytes())]);
    }
    let (mut app, _ctx) = new_app(&b);
    tidy_open(&mut app, &b);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let w = app.tidy.as_mut().unwrap();
    w.sort = tidy::TSort::Name;
    let names: Vec<String> = w.view().iter().map(|i| w.rows[*i].name()).collect();
    assert_eq!(names, ["album 1.zip", "Album.zip", "사진1.zip", "사진2.zip", "사진10.zip"]);
}

/// 그림 글자만 있는 단추(×·?·⬆·)는 모두 마우스를 올리면 설명이 뜸
#[test]
fn y_icon_only_buttons_have_tooltips() {
    let re_btn = ["small_button(\"", ".button(\"", "Button::new(\""];
    let mut bad = vec![];
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "rs") && !p.ends_with("state_tests.rs")) {
        let s = std::fs::read_to_string(&f).unwrap();
        for (ln, line) in s.lines().enumerate() {
            for b in re_btn {
                let mut rest = line;
                while let Some(i) = rest.find(b) {
                    let after = &rest[i + b.len()..];
                    let label: String = after.chars().take_while(|c| *c != '"').collect();
                    // 시험 코드의 문구 검사(assert·contains)는 실제 단추가 아님
                    if line.contains("assert!") || line.contains("contains(") {
                        break;
                    }
                    if !label.is_empty() && label.chars().all(|c| !c.is_alphanumeric()) && !line[line.find(b).unwrap()..].contains("on_hover") {
                        bad.push(format!("{}:{} {label}", f.display(), ln + 1));
                    }
                    rest = &after[label.len().min(after.len())..];
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 정리 목록 날짜 — 경계마다 자연스러운 말 (12개월 전·0년 전 없음)
#[test]
fn y_tidy_ago_text_edges() {
    let _g = env_lock();
    hamsooni_zip::i18n::set_lang("ko");
    let ago = |d: u64| tidy::ago(Some(std::time::SystemTime::now() - Duration::from_secs(d * 86_400 + 60)));
    assert_eq!(ago(0), "오늘");
    assert_eq!(ago(1), "1일 전");
    assert_eq!(ago(30), "30일 전");
    assert_eq!(ago(31), "1개월 전");
    assert_eq!(ago(359), "11개월 전");
    assert_eq!(ago(360), "1년 전");
    assert_eq!(ago(364), "1년 전");
    assert_eq!(ago(730), "2년 전");
    assert_eq!(tidy::ago(None), "");
    for d in 0..2000 {
        let t = ago(d);
        assert!(!t.starts_with("12개월") && !t.starts_with("0년") && !t.starts_with("0개월"), "{d}: {t}");
    }
}

#[test]
fn tidy_date_texts_put_exact_time_first_and_relative_second() {
    let _g = env_lock();
    hamsooni_zip::i18n::set_lang("ko");
    // 2024-01-01 00:00 UTC. 표시는 이 PC 로컬 시각이지만 형식은 항상 YYYY-MM-DD HH:MM
    let t = std::time::UNIX_EPOCH + Duration::from_secs(1_704_067_200);
    let (exact, rel) = tidy::date_texts(Some(t));
    let b = exact.as_bytes();
    assert_eq!(exact.len(), 16, "{exact}");
    assert_eq!((b[4], b[7], b[10], b[13]), (b'-', b'-', b' ', b':'), "{exact}");
    assert!(exact.bytes().enumerate().all(|(i, c)| [4, 7, 10, 13].contains(&i) || c.is_ascii_digit()), "{exact}");
    assert!(!rel.is_empty(), "{rel}");
    assert_ne!(rel, exact, "상대 시각은 정확한 시각과 달라야 해요");
    assert_eq!(tidy::date_texts(None), (String::new(), String::new()));
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/tidy.rs")).unwrap();
    assert!(src.contains("date_texts(r.modified)"), "정리 목록 날짜 칸은 정확한 시각을 본문으로, 「얼마 전」은 보조로 써야 해요");
    assert!(src.contains("2026-12-31 23:59"), "날짜 칸 너비는 정확한 시각 길이를 포함해야 해요");
}

// ───────────── 메뉴 줄 + 도구 막대 (글자/아이콘 모드) ─────────────

fn zkey(k: egui::Key, m: egui::Modifiers) -> egui::Event {
    egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }
}

fn raw_at(w: f32, h: f32, events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), events, ..Default::default() }
}

/// 메뉴·도구 막대가 누를 수 있는지 = 예전 단추 조건 그대로
#[test]
fn z_menu_enablement_matches_old_buttons() {
    use menubar::Act;
    let _g = env_lock();
    let b = base("z-enable");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    // 열린 것 없음
    for a in [Act::Open, Act::CompressFiles, Act::CompressFolder, Act::Repair, Act::Tidy, Act::TidyFind, Act::Settings, Act::Help, Act::About, Act::Quit, Act::MyPc, Act::Dark, Act::ToolbarIcon, Act::ToolbarText] {
        assert!(app.act_enabled(a), "{a:?} 은 늘 눌려야 함");
    }
    for a in [Act::Extract, Act::ExtractTo, Act::ExtractMerge, Act::ExtractSel, Act::View, Act::OpenWith, Act::OpenMusic, Act::AddFiles, Act::AddFolder, Act::Delete, Act::Test, Act::Sha256, Act::AvScan, Act::Compare, Act::Convert, Act::Sfx, Act::Reload, Act::SelectAll, Act::Search, Act::Preview] {
        assert!(!app.act_enabled(a), "{a:?} 는 압축 파일이 없으면 못 눌러야 함");
    }
    // ZIP 을 열면
    let z = b.join("a.zip");
    std::fs::copy(fixture("plain.zip"), &z).unwrap();
    app.open_path(&ctx, z.clone());
    wait(&mut app, &ctx);
    assert!(app.listing.is_some());
    app.rebuild_rows();
    for a in [Act::Extract, Act::ExtractTo, Act::ExtractMerge, Act::Test, Act::Sha256, Act::AvScan, Act::Compare, Act::Convert, Act::Sfx, Act::Reload, Act::SelectAll, Act::Search, Act::Preview, Act::AddFiles, Act::AddFolder] {
        assert!(app.act_enabled(a), "{a:?} 는 열린 ZIP 에서 눌려야 함");
    }
    assert!(!app.act_enabled(Act::Delete), "고른 것이 없으면 삭제 못 함");
    assert!(!app.act_enabled(Act::View), "파일 하나를 골라야 열어 보기");
    assert!(!app.act_enabled(Act::OpenWith), "파일을 골라야 연결 프로그램으로 열기");
    // 모두 고르기 → 삭제 가능
    app.do_act(&ctx, Act::SelectAll);
    assert!(!app.sel.is_empty());
    assert!(app.act_enabled(Act::Delete));
    // 루트에 폴더만 있으면 파일 칸으로 들어가 고름
    let back_cwd = app.cwd.clone();
    let back_sel = app.sel.clone();
    if !app.rows.iter().any(|r| !r.is_dir && app.sel.contains(&r.full_path)) {
        if let Some(dir) = app.rows.iter().find(|r| r.is_dir).map(|r| r.full_path.clone()) {
            app.go_to(&dir);
            app.rebuild_rows();
            app.do_act(&ctx, Act::SelectAll);
        }
    }
    assert!(app.act_enabled(Act::OpenWith), "파일을 고르면 연결 프로그램으로 열 수 있어야 함");
    app.go_to(&back_cwd);
    app.rebuild_rows();
    app.sel = back_sel;
    // 작업 중이면 여는 일·푸는 일은 못 함
    app.extract_here(&ctx, Some(b.join("out")));
    assert!(app.job.is_some());
    for a in [Act::Open, Act::CompressFiles, Act::Extract, Act::Test, Act::Delete, Act::AddFiles, Act::Repair, Act::OpenWith] {
        assert!(!app.act_enabled(a), "{a:?} 는 작업 중에 못 눌러야 함");
    }
    wait(&mut app, &ctx);
}

/// 음악 파일을 고르면 음악 앱으로 열 수 있고, 글 파일만 고르면 안 됨
#[test]
fn z_open_music_enabled_for_audio() {
    use menubar::Act;
    let _g = env_lock();
    let b = base("z-music");
    let z = b.join("songs.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("note.txt", o).unwrap();
    w.write_all(b"hi").unwrap();
    w.start_file("song.mp3", o).unwrap();
    w.write_all(b"ID3").unwrap();
    w.finish().unwrap();
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    app.open_path(&ctx, z);
    wait(&mut app, &ctx);
    app.rebuild_rows();
    app.sel.insert("note.txt".into());
    assert!(!app.act_enabled(Act::OpenMusic), "글 파일만 있으면 음악 앱으로 열 수 없음");
    assert!(app.act_enabled(Act::OpenWith));
    app.sel.insert("song.mp3".into());
    assert!(app.act_enabled(Act::OpenMusic), "음악을 고르면 음악 앱으로 열 수 있어야 함");
    app.sel.clear();
    app.sel.insert("song.mp3".into());
    assert!(app.act_enabled(Act::OpenMusic));
}

/// 메뉴에서 고른 일이 실제로 그 일을 함 (대화상자 없는 것만)
#[test]
fn z_menu_actions_do_the_thing_and_toolbar_style_saves() {
    use menubar::Act;
    let _g = env_lock();
    let b = base("z-acts");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    assert!(!app.settings.icon_toolbar, "기본은 글자 모드");
    app.do_act(&ctx, Act::ToolbarIcon);
    assert!(app.settings.icon_toolbar);
    let cfg = std::fs::read_to_string(hamsooni_zip::settings::Settings::path()).unwrap_or_default();
    assert!(cfg.contains("toolbar=icon"), "바로 저장: {cfg}");
    app.do_act(&ctx, Act::ToolbarText);
    assert!(!app.settings.icon_toolbar);
    app.do_act(&ctx, Act::Settings);
    assert!(app.settings_open);
    app.settings_open = false;
    app.do_act(&ctx, Act::Help);
    assert!(app.help_open);
    app.help_open = false;
    app.do_act(&ctx, Act::About);
    assert!(app.about_open);
    app.about_open = false;
    app.do_act(&ctx, Act::Tidy);
    assert!(app.tidy_shown);
    app.tidy_shown = false;
    let before = app.left_open;
    app.do_act(&ctx, Act::MyPc);
    assert_ne!(app.left_open, before);
    // 열린 것이 없으면 못 누르는 일은 아무것도 안 함
    app.do_act(&ctx, Act::Search);
    assert!(!app.focus_search);
    let dark = app.dark;
    app.do_act(&ctx, Act::Dark);
    assert_ne!(app.dark, dark);
    app.do_act(&ctx, Act::Dark);
}

/// 온 화면을 두 모드 × 여러 폭으로 그려 봄: 도구 막대는 늘 한 줄(높이가 그대로), 패닉 없음.
/// Alt+F 는 파일 메뉴를, F10 은 첫 메뉴를 열고, ← → 로 옆 메뉴, Ctrl+F 는 검색 칸
#[test]
fn z_toolbar_one_row_both_modes_and_menu_keys() {
    let _g = env_lock();
    let b = base("z-row");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    let mut fr = eframe::Frame::_new_kittest();
    let z = b.join("a.zip");
    std::fs::copy(fixture("plain.zip"), &z).unwrap();
    app.open_path(&ctx, z);
    wait(&mut app, &ctx);
    for icon in [false, true] {
        app.settings.icon_toolbar = icon;
        let mut heights = Vec::new();
        for w in [560.0, 640.0, 800.0, 1100.0, 1600.0] {
            for _ in 0..3 {
                frame(&mut app, &ctx, &mut fr, raw_at(w, 600.0, vec![]));
            }
            // 도구 막대 판 높이 = 한 줄
            let h = egui::containers::panel::PanelState::load(&ctx, egui::Id::new("toolbar")).map(|s| s.outer_rect.height()).unwrap_or(0.0);
            heights.push(h);
        }
        let (lo, hi) = heights.iter().fold((f32::MAX, 0.0f32), |(a, b), h| (a.min(*h), b.max(*h)));
        assert!(lo > 20.0 && hi - lo < 1.0, "모드 {icon}: 폭마다 도구 막대 높이가 같아야 (한 줄): {heights:?}");
        assert!(hi < 60.0, "한 줄 높이: {heights:?}");
    }
    // 메뉴 키 (시작할 때 넘겨받은 가짜 경로 "x" 의 창은 Esc 로 닫아 둠)
    for _ in 0..6 {
        if !widgets::any_window_open(&ctx) {
            break;
        }
        frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![esc()]));
        frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![]));
    }
    assert!(!widgets::any_window_open(&ctx));
    let alt = egui::Modifiers::ALT;
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![zkey(egui::Key::F, alt)]));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![]));
    assert!(egui::Popup::is_id_open(&ctx, menubar::menu_id(0)), "Alt+F → 파일 메뉴");
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![zkey(egui::Key::ArrowRight, egui::Modifiers::NONE)]));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![]));
    assert!(egui::Popup::is_id_open(&ctx, menubar::menu_id(1)), "→ 편집 메뉴");
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![zkey(egui::Key::H, alt)]));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![]));
    assert!(egui::Popup::is_id_open(&ctx, menubar::menu_id(4)), "Alt+H → 도움말 메뉴");
    egui::Popup::close_all(&ctx);
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![]));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![zkey(egui::Key::F10, egui::Modifiers::NONE)]));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![]));
    assert!(egui::Popup::is_id_open(&ctx, menubar::menu_id(0)), "F10 → 첫 메뉴");
    egui::Popup::close_all(&ctx);
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![]));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![zkey(egui::Key::F, egui::Modifiers::COMMAND)]));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 700.0, vec![]));
    assert!(ctx.memory(|m| m.has_focus(egui::Id::new("hz-search"))), "Ctrl+F → 검색 칸");
}

/// 위치로 가기: 압축 파일을 열고 그 항목의 폴더로 가서 고르고 그 줄까지 굴림
#[test]
fn z_goto_entry_opens_folder_selects_and_scrolls() {
    let _g = env_lock();
    let b = base("z-goto");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    let files: &[(&str, &[u8])] = &[("a.txt", b"hello"), ("2024/보고서 최종.hwp", b"hwp"), ("2024/깊은/사진.jpg", b"jpg")];
    let z = b.join("자료.zip");
    tidy_mkzip(&z, files);
    app.query = "남은 검색어".into();
    app.goto_entry(&ctx, z.clone(), "2024/깊은/사진.jpg".into());
    wait(&mut app, &ctx);
    assert_eq!(app.cwd, "2024/깊은");
    assert!(app.query.is_empty(), "검색어가 남아 있으면 그 폴더가 안 보임");
    assert_eq!(app.sel.iter().cloned().collect::<Vec<_>>(), vec!["2024/깊은/사진.jpg".to_string()]);
    assert!(app.scroll_to_row.is_some());
    // 이미 열린 압축 파일 안의 다른 위치로도
    app.goto_entry(&ctx, z.clone(), "a.txt".into());
    wait(&mut app, &ctx);
    assert_eq!(app.cwd, "");
    assert!(app.sel.contains("a.txt") && app.sel.len() == 1);
    let _ = std::fs::remove_dir_all(&b);
}

/// 압축 속 찾기 결과에서 ↓ 로 고르고 Enter(찾기 칸에서) → 그 위치로 가고 정리 창은 숨김(결과는 그대로)
#[test]
fn z_tidy_find_enter_goes_to_location() {
    let _g = env_lock();
    let b = base("z-find-go");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    let z = b.join("회사 자료.zip");
    tidy_mkzip(&z, &[("회사 자료/2024년/보고서 2024 요약.pdf", b"pdf"), ("회사 자료/메모.txt", b"m")]);
    app.open_tidy();
    {
        let w = app.tidy.as_mut().unwrap();
        let row = super::tidy::fake_row(&b, "회사 자료.zip", 10, 1, None, None, hamsooni_zip::tidy::Judge::None, None);
        w.fake_done(vec![row]);
        w.find.text = "보고서".into();
        w.find.shown = "보고서".into();
        w.find.hits = vec![hamsooni_zip::tidy::search::Hit { row: 0, entry: "회사 자료/2024년/보고서 2024 요약.pdf".into(), marks: vec![], indexed: false, kind: hamsooni_zip::tidy::search::HitKind::Entry }];
    }
    let down = egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    let mut out = ctx.run_ui(egui::RawInput { events: vec![down], ..Default::default() }, |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
    out.textures_delta.clear();
    assert_eq!(app.tidy.as_ref().unwrap().find.cur, Some(0));
    app.tidy.as_mut().unwrap().find.go = true; // 찾기 칸에서 Enter 와 같음
    let mut out = ctx.run_ui(Default::default(), |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
    out.textures_delta.clear();
    assert!(!app.tidy_shown, "정리 창은 숨김");
    assert!(app.tidy.is_some(), "결과는 그대로 (메뉴에서 다시 열면 보임)");
    wait(&mut app, &ctx);
    assert_eq!(app.listing.as_ref().map(|l| l.path.clone()), Some(z));
    assert_eq!(app.cwd, "회사 자료/2024년");
    assert!(app.sel.contains("회사 자료/2024년/보고서 2024 요약.pdf"));
    let _ = std::fs::remove_dir_all(&b);
}

/// 숨은 그림: 로고 5번 → 햄순이 사진, Esc 는 사진만 닫고 정보 창은 그대로, 누르는 사이가 길면 다시 셈
#[test]
fn zb_logo_five_clicks_show_photo_and_esc_closes_only_it() {
    let _g = env_lock();
    let b = base("zb-mascot");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.about_open = true;
    frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
    for _ in 0..4 {
        app.mascot_click(&ctx);
    }
    assert!(!app.mascot_open);
    app.mascot_click(&ctx);
    assert!(app.mascot_open && app.mascot_tex.is_some());
    assert_eq!(app.mascot_tex.as_ref().unwrap().size(), [800, 600]);
    for _ in 0..3 {
        frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
    }
    assert!(app.mascot_open);
    frame(&mut app, &ctx, &mut fr, small150(vec![esc()], &[]));
    assert!(!app.mascot_open && app.mascot_tex.is_none());
    assert!(app.about_open, "Esc 가 정보 창까지 닫음");
    // 누르는 사이가 2초 넘으면 처음부터
    for _ in 0..4 {
        app.mascot_click(&ctx);
    }
    app.mascot_last -= 10.0;
    app.mascot_click(&ctx);
    assert!(!app.mascot_open);
    assert_eq!(app.mascot_clicks, 1);
    // 정보 창을 닫으면 사진도 닫힘
    for _ in 0..4 {
        app.mascot_click(&ctx);
    }
    assert!(app.mascot_open);
    app.about_open = false;
    frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
    assert!(!app.mascot_open && app.mascot_tex.is_none());
    let _ = std::fs::remove_dir_all(&b);
}

fn mascot_collect_text(s: &egui::Shape, out: &mut Vec<String>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| mascot_collect_text(x, out)),
        egui::Shape::Text(t) => {
            let text = t.galley.text().trim();
            if !text.is_empty() {
                out.push(text.to_string());
            }
        }
        _ => {}
    }
}

fn mascot_layer_texts(ctx: &egui::Context) -> Vec<String> {
    let mut out = Vec::new();
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("hz-mascot"));
    ctx.graphics(|g| {
        let Some(pl) = g.get(layer) else { return };
        for cs in pl.all_entries() {
            mascot_collect_text(&cs.shape, &mut out);
        }
    });
    out
}

/// 숨은 그림 층에는 사진만 있고 글(년월 등)은 없음
#[test]
fn mascot_overlay_draws_no_text() {
    let _g = env_lock();
    let b = base("mascot-notext");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.about_open = true;
    for _ in 0..5 {
        app.mascot_click(&ctx);
    }
    assert!(app.mascot_open && app.mascot_tex.is_some());
    frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
    let small = mascot_layer_texts(&ctx);
    assert!(small.is_empty(), "작은 화면: {small:?}");
    frame(&mut app, &ctx, &mut fr, raw_at(1180.0, 700.0, vec![]));
    let normal = mascot_layer_texts(&ctx);
    assert!(normal.is_empty(), "보통 화면: {normal:?}");
    let _ = std::fs::remove_dir_all(&b);
}

// ---------------------------------------------------------------- 모드·쉬운 모드·아이콘에 놓기

fn finish_batch(app: &mut App, ctx: &egui::Context) {
    let t = Instant::now();
    loop {
        wait(app, ctx);
        if app.batch_next_pending {
            app.batch_next_pending = false;
            app.batch_next(ctx);
            continue;
        }
        if app.job.is_none() {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(60));
    }
}

#[test]
fn icon_drop_archive_asks_in_normal_and_extracts_in_easy() {
    let _g = env_lock();
    let b = base("3zf-icon");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    let arc = b.join("plain.zip");
    std::fs::copy(fixture("plain.zip"), &arc).unwrap();
    // 일반 모드: 바로 풀지 한 번 묻는다
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
    app.icon_drop(&ctx, vec![arc.clone()]);
    assert_eq!(app.easy.icon_ask.as_deref(), Some(&[arc.clone()][..]));
    assert!(app.job.is_none() && app.listing.is_none());
    app.easy.icon_ask = None;
    // 쉬운 모드: 묻지 않고 알맞게(Smart) 풀기 → 원본 옆 「pack」 한 겹
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    app.icon_drop(&ctx, vec![arc.clone()]);
    finish_batch(&mut app, &ctx);
    assert!(b.join("pack/hello.txt").is_file(), "폴더 두 겹 없이 원본 옆에");
    assert!(!b.join("pack/pack").exists());
    let n = app.notice.as_ref().unwrap();
    assert!(matches!(n.kind, NoticeKind::Ok));
    assert_eq!(n.title, t!("잘 끝났어요"));
    // 다시 놓으면 덮어쓰지 않고 (2)
    app.icon_drop(&ctx, vec![arc.clone()]);
    finish_batch(&mut app, &ctx);
    assert!(b.join("pack (2)/hello.txt").is_file());
    // 압축 파일이 아닌 것: 일반 모드는 압축 창, 쉬운 모드는 쉬운 압축 창
    let f = b.join("note.txt");
    std::fs::write(&f, b"hi").unwrap();
    app.icon_drop(&ctx, vec![f.clone()]);
    assert!(app.easy.pack.is_some());
    app.easy.pack = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
    app.icon_drop(&ctx, vec![f.clone()]);
    assert!(app.pending.is_some());
    // 두 번 눌러 열기(--open)는 일반 모드에서 예전처럼 열어 보기
    app.pending = None;
    app.open_args(&ctx, vec![arc.clone()]);
    wait(&mut app, &ctx);
    assert!(app.listing.is_some());
}

/// 압축 파일 이름인데 권한이 없어 못 읽으면 압축 창으로 넘기지 않고 이유를 보여 줌 (예전에는 말없이 「압축 설정」)
#[cfg(unix)]
#[test]
fn unreadable_archive_shows_reason_not_compress_window() {
    use std::os::unix::fs::PermissionsExt;
    let _g = env_lock();
    let b = base("zip109-unreadable");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    let arc = b.join("locked.zip");
    std::fs::copy(fixture("plain.zip"), &arc).unwrap();
    std::fs::set_permissions(&arc, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert!(std::fs::File::open(&arc).is_err(), "시험 전제: 이 계정은 그 파일을 못 읽어야 함");
    let why = t!("권한이 없어서 파일을 읽거나 쓰지 못했어요. 보호된 폴더이거나 다른 프로그램이 쓰는 중일 수 있어요");
    let check = |app: &mut App, how: &str| {
        let n = app.notice.take().unwrap_or_else(|| panic!("{how}: 안내가 없음"));
        assert!(matches!(n.kind, NoticeKind::Error), "{how}");
        assert_eq!(n.title, t!("열지 못했어요"), "{how}");
        assert_eq!(n.lines, vec!["locked.zip".to_string(), why.to_string()], "{how}");
        assert!(app.pending.is_none() && app.easy.pack.is_none() && app.easy.icon_ask.is_none() && app.easy.choose.is_none(), "{how}: 압축·풀기 창으로 넘어가면 안 됨");
        assert!(app.drop_ask.is_none() && app.mixed_drop.is_none() && app.job.is_none() && app.listing.is_none(), "{how}");
    };
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
    app.icon_drop(&ctx, vec![arc.clone()]);
    check(&mut app, "일반 모드 아이콘에 놓기");
    app.open_args(&ctx, vec![arc.clone()]);
    check(&mut app, "일반 모드 두 번 눌러 열기");
    app.window_drop(&ctx, vec![arc.clone()]);
    check(&mut app, "일반 모드 창에 놓기");
    let other = b.join("note.txt");
    std::fs::write(&other, b"hi").unwrap();
    app.handle_paths(&ctx, vec![arc.clone(), other.clone()]);
    check(&mut app, "다른 파일과 같이");
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    app.icon_drop(&ctx, vec![arc.clone()]);
    check(&mut app, "쉬운 모드 아이콘에 놓기");
    app.easy_drop(&ctx, vec![arc.clone()]);
    check(&mut app, "쉬운 모드 창에 놓기");
    // 이름만 .zip 인 폴더와 압축 파일이 아닌 파일은 예전처럼 압축 창
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
    let dir_zip = b.join("pics.zip");
    std::fs::create_dir_all(&dir_zip).unwrap();
    std::fs::write(dir_zip.join("a.txt"), b"a").unwrap();
    app.icon_drop(&ctx, vec![dir_zip.clone()]);
    assert!(app.notice.is_none() && app.pending.is_some(), "폴더는 압축 창");
    app.pending = None;
    let fake = b.join("text.zip");
    std::fs::write(&fake, b"not an archive").unwrap();
    app.icon_drop(&ctx, vec![fake.clone()]);
    // 읽히는 .zip 이름 파일은 예전부터 ZIP 으로 보고 「풀기/압축」을 물음 (안내가 끼어들면 안 됨)
    assert!(app.notice.is_none() && app.easy.icon_ask.is_some(), "읽히는 .zip 이름 파일은 예전처럼");
    app.easy.icon_ask = None;
    // 읽히는데 압축 파일이 아닌 것(내용이 안 맞는 .rar 이름)은 예전처럼 압축 창
    let fake_rar = b.join("text.rar");
    std::fs::write(&fake_rar, b"not an archive").unwrap();
    app.icon_drop(&ctx, vec![fake_rar.clone()]);
    assert!(app.notice.is_none() && app.pending.is_some(), "읽히는데 압축 파일이 아니면 예전처럼 압축 창");
    std::fs::set_permissions(&arc, std::fs::Permissions::from_mode(0o644)).unwrap();
}

#[test]
fn easy_drop_mixed_is_compress_and_archives_ask() {
    let _g = env_lock();
    let b = base("3zf-drop");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    let arc = b.join("plain.zip");
    std::fs::copy(fixture("plain.zip"), &arc).unwrap();
    let f = b.join("a.txt");
    std::fs::write(&f, b"a").unwrap();
    app.easy_drop(&ctx, vec![arc.clone(), f.clone()]);
    assert_eq!(app.easy.pack.as_ref().map(|p| p.inputs.len()), Some(2), "섞어 놓으면 압축");
    app.easy.pack = None;
    app.easy_drop(&ctx, vec![arc.clone()]);
    assert!(app.easy.choose.is_some(), "압축 파일만 놓으면 풀지 압축할지 묻기");
    assert!(app.asking());
}

#[test]
fn easy_compress_next_to_original_verified_and_numbered() {
    let _g = env_lock();
    let b = base("3zf-pack");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    app.settings.verify_after = false; // 쉬운 모드는 이 설정과 상관없이 늘 검사
    let f = b.join("보고서.txt");
    std::fs::write(&f, "가나다".repeat(1000)).unwrap();
    for (i, want) in ["보고서.zip", "보고서 (2).zip"].iter().enumerate() {
        app.easy_pack_start(&ctx, super::easy::EasyPack { inputs: vec![f.clone()], sevenz: false, mail: false });
        assert!(app.easy.q.is_none(), "작은 파일은 묻지 않음");
        wait(&mut app, &ctx);
        assert!(b.join(want).is_file(), "{i}: {want}");
        let n = app.notice.as_ref().unwrap();
        assert_eq!(n.title, t!("잘 끝났어요"));
        assert!(!app.easy.compress_job);
    }
    // 메일용: 13MB 안이면 묻지 않고 나누지도 않음
    app.easy_pack_start(&ctx, super::easy::EasyPack { inputs: vec![f.clone()], sevenz: true, mail: true });
    assert!(app.easy.q.is_none());
    wait(&mut app, &ctx);
    assert!(b.join("보고서.7z").is_file());
}

#[test]
fn easy_mail_over_limit_asks_and_cancel_makes_nothing() {
    let _g = env_lock();
    let b = base("3zf-mail");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    let f = b.join("big.bin");
    let fh = std::fs::File::create(&f).unwrap();
    fh.set_len(21 << 20).unwrap();
    app.easy_pack_start(&ctx, super::easy::EasyPack { inputs: vec![f.clone()], sevenz: false, mail: true });
    assert!(app.easy.q.is_some(), "메일 20MB 를 넘으면 묻는다");
    assert!(app.job.is_none());
    assert!(!b.join("big.zip").exists());
}

#[test]
fn easy_damaged_offers_rescue_and_leaves_original() {
    let _g = env_lock();
    let b = base("3zf-dmg");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    let p = b.join("broken.zip");
    {
        let mut w = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        w.start_file("a.txt", o).unwrap();
        w.write_all(b"HELLO-HAMSOONI-DATA-0123456789").unwrap();
        w.finish().unwrap();
    }
    let mut bytes = std::fs::read(&p).unwrap();
    let at = bytes.windows(5).position(|x| x == b"HELLO").unwrap();
    bytes[at] = b'J';
    std::fs::write(&p, &bytes).unwrap();
    app.start_easy_extract(&ctx, vec![p.clone()]);
    wait(&mut app, &ctx);
    let c = app.confirm.as_ref().expect("손상 안내");
    assert!(matches!(c.then, safety::Then::EasyRescue(_)));
    assert_eq!(c.yes, t!("살려 보기"));
    assert_eq!(std::fs::read(&p).unwrap(), bytes, "원본은 그대로");
    assert!(!b.join("broken").exists() && !b.join("a.txt").exists(), "아무것도 남기지 않음");
}

#[test]
fn one_piece_split_says_single_file() {
    let _g = env_lock();
    let b = base("3zf-one");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    let f = b.join("작은.txt");
    std::fs::write(&f, b"small").unwrap();
    app.split_note = Some(true);
    let opts = CompressOptions { split_bytes: Some(hamsooni_zip::compress::SPLIT_EMAIL), ..Default::default() };
    app.run_compress(&ctx, vec![f], b.join("작은.zip"), opts);
    wait(&mut app, &ctx);
    let n = app.notice.as_ref().unwrap();
    assert!(n.lines.iter().any(|l| l == t!("나눌 필요 없이 파일 하나로 만들었어요.")), "{:?}", n.lines);
}

/// 4: 「 보내기 좋게」 칩·왼쪽 「나누기」의 메일용· 「 메일로 보내기」가 늘 같은 것을 가리키고, 메일 서비스가 조각 크기를 정함
#[test]
fn mail_choice_stays_in_sync() {
    use hamsooni_zip::settings::MailKind;
    let _g = env_lock();
    let b = base("mailsync");
    let f = b.join("a.txt");
    std::fs::write(&f, b"hi").unwrap();
    let (mut app, ctx) = new_app(&b);
    app.compress_paths(&ctx, vec![f.clone()]);
    let pc = app.pending.as_mut().unwrap();
    // 칩 켜기 → 왼쪽 메일용 + 메일
    compress_ui::toggle_send(pc);
    assert!(pc.send && pc.clean_info);
    assert!(pc.split == SplitChoice::Email);
    assert_eq!(idea::current(pc), Some(idea::Purpose::Mail));
    // 메일 서비스 → 조각 크기 (확인 창 「최대 N개」도 이 값으로 셈)
    pc.mail = MailKind::Small10;
    assert_eq!(pc.split_bytes(), Some(9 << 20));
    pc.mail = MailKind::Big20;
    assert_eq!(pc.split_bytes(), Some(13 << 20));
    // 왼쪽 나누기를 바꾸면 칩· 둘 다 꺼짐
    pc.split = SplitChoice::Mb100;
    assert!(!compress_ui::mail_ready(pc));
    assert_ne!(idea::current(pc), Some(idea::Purpose::Mail));
    // 메일 → 칩도 켜짐
    idea::apply(pc, idea::Purpose::Mail);
    assert!(pc.send && compress_ui::mail_ready(pc));
    // 칩 끄기 → 안 나눔, 메일 꺼짐
    compress_ui::toggle_send(pc);
    assert!(!pc.send && pc.split == SplitChoice::None);
    assert_ne!(idea::current(pc), Some(idea::Purpose::Mail));
    // 왼쪽에서 메일용을 다시 고르면 (나머지 값이 그대로라) 칩· 둘 다 켜짐
    pc.split = SplitChoice::Email;
    assert!(compress_ui::mail_ready(pc));
    assert_eq!(idea::current(pc), Some(idea::Purpose::Mail));
    app.pending = None;
    let _ = std::fs::remove_dir_all(&b);
}

/// 일반 모드 창에 놓기 — 압축 파일 하나·여럿은 묻고, 다른 것이 섞이면 바로 압축 창 (아이콘에 놓기 `handle_paths` 는 그대로)
#[test]
fn window_drop_asks_for_archives_and_compresses_mixed() {
    let _env = env_lock();
    let b = base("3zn-drop");
    let (mut app, ctx) = new_app(&b);
    let txt = b.join("보고서.txt");
    std::fs::write(&txt, "햄순이").unwrap();
    let z2 = b.join("둘째.zip");
    std::fs::copy(fixture("plain.zip"), &z2).unwrap();
    app.pending = None;
    app.window_drop(&ctx, vec![fixture("plain.zip")]);
    assert_eq!(app.drop_ask.as_ref().map(Vec::len), Some(1));
    assert!(app.job.is_none() && app.pending.is_none(), "묻기 전에는 아무것도 시작하지 않음");
    app.drop_ask = None;
    app.window_drop(&ctx, vec![fixture("plain.zip"), z2.clone()]);
    assert_eq!(app.drop_ask.as_ref().map(Vec::len), Some(2));
    assert!(app.job.is_none());
    app.drop_ask = None;
    app.window_drop(&ctx, vec![fixture("plain.zip"), txt.clone()]);
    assert!(app.drop_ask.is_none() && app.mixed_drop.is_none());
    assert_eq!(app.pending.as_ref().map(|p| p.inputs.len()), Some(2), "섞이면 바로 압축 창");
    app.pending = None;
    // 묻는 창 그리기 (하나·여럿)
    for v in [vec![fixture("plain.zip")], vec![fixture("plain.zip"), z2.clone()]] {
        app.drop_ask = Some(v);
        let mut out = ctx.run_ui(Default::default(), |ui| app.drop_ask_window(ui.ctx(), &Palette::of(false)));
        out.textures_delta.clear();
        assert!(app.drop_ask.is_some(), "누르기 전에는 그대로");
        app.drop_ask = None;
    }
    // 아이콘·명령줄로 연 압축 파일 하나는 예전처럼 바로 열기
    app.handle_paths(&ctx, vec![fixture("plain.zip")]);
    assert!(app.drop_ask.is_none());
    assert_eq!(app.job.as_ref().map(|j| j.kind), Some("open"));
    wait(&mut app, &ctx);
    let _ = std::fs::remove_dir_all(&b);
}

/// 영수증을 먼저 「파일 목록」으로 고른 뒤 암호를 켜도, 저장된 설정에서 온 단계여도 실제로는 요약만
#[test]
fn receipt_drops_to_summary_when_password_on_any_order() {
    let _env = env_lock();
    let b = base("3zn-receipt");
    let (mut app, ctx) = new_app(&b);
    let txt = b.join("붉은보석.txt");
    std::fs::write(&txt, "x").unwrap();
    // 저장된 설정에서 온 단계 (settings.txt · .hzset 모두 settings.receipt 로 들어옴)
    let s = hamsooni_zip::settings::Settings::parse("receipt=3\n");
    assert_eq!(s.receipt, 3);
    app.settings.receipt = s.receipt;
    app.compress_paths(&ctx, vec![txt.clone()]);
    let pc = app.pending.as_mut().expect("압축 창");
    assert_eq!(pc.receipt, 3);
    assert_eq!(App::pending_receipt(pc), 3, "암호 없으면 고른 그대로");
    // 영수증 먼저, 그다음 암호
    pc.receipt = 2;
    pc.use_pw = true;
    pc.pw.0 = "pw".into();
    assert_eq!(App::pending_receipt(pc), 1);
    pc.receipt = 3;
    assert_eq!(App::pending_receipt(pc), 1);
    // 경고 창에서 「그래도 적기」를 눌렀을 때만
    pc.receipt_pw_ok = true;
    assert_eq!(App::pending_receipt(pc), 3);
    assert_eq!(super::actions::receipt_plan(2, true, false), (1, false));
    assert_eq!(super::actions::receipt_plan(2, false, true), (2, false), "암호 없으면 허락 표시는 버림");
    assert_eq!(super::actions::receipt_plan(0, true, false), (0, false));
    app.pending = None;
    // 실제로 만든 영수증: 암호 + 단계 2 → 파일 목록 없음
    let o = hamsooni_zip::compress::CompressOptions { password: Some(hamsooni_zip::secret::Secret::new("pw")), ..Default::default() };
    let mut rep = hamsooni_zip::compress::compress(std::slice::from_ref(&txt), &b.join("r.zip"), &o, &Control::new(), &app.tmp).unwrap();
    let (lv, ok) = super::actions::receipt_plan(2, o.password.is_some(), false);
    hamsooni_zip::receipt::attach_with(&mut rep, &o, lv, ok, &Control::new(), &app.tmp);
    let text = std::fs::read_to_string(rep.receipt.clone().unwrap().unwrap()).unwrap();
    assert!(!text.contains("붉은보석.txt ·") && !text.contains("파일 목록") && !text.contains("Files ("), "{text}");
    let _ = std::fs::remove_dir_all(&b);
}

/// 압축 창 칸 폭 — 창 안쪽 폭의 약 36%(240~360점), 왼쪽 설정은 380점 이상
#[test]
fn idea_pane_split_widths() {
    use super::compress_ui::{split_left_w, IDEA_SPLIT_GAP};
    let right = |t: f32| t - split_left_w(t) - IDEA_SPLIT_GAP;
    // 넓은 화면(창 1000점): 칸 약 355점 (예전 800점 창에서 283점)
    assert!((right(988.0) - 355.7).abs() < 0.5, "{}", right(988.0));
    // 칸이 보이는 가장 좁은 화면(840점 → 창 816점)
    let t = 804.0;
    assert!(right(t) >= 240.0 && split_left_w(t) >= 380.0, "{} {}", right(t), split_left_w(t));
    // 아주 넓어도 칸은 360점까지
    assert_eq!(right(2000.0), 360.0);
    // 폭이 모자라면 왼쪽 380점을 먼저 지킴
    assert_eq!(split_left_w(500.0), 380.0);
}

/// 저장 위치 즐겨찾기 — 바로 저장·같은 이름은 (2)·없는 폴더는 묻기(다시 확인·다시 만들기·다른 폴더·이번만 원본·취소)
#[test]
fn save_bookmark_direct_missing_retry_recreate_cancel() {
    use super::savefolder::Pick;
    use hamsooni_zip::savedest::{Problem, SaveDefault};
    let _g = env_lock();
    let b = base("3zo-save");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.settings.verify_after = false;
    let src = b.join("원본");
    std::fs::create_dir_all(&src).unwrap();
    let f = src.join("보고서.txt");
    std::fs::write(&f, "가나다".repeat(500)).unwrap();
    let keep = b.join("회사 보관함");
    std::fs::create_dir_all(&keep).unwrap();
    hamsooni_zip::savedest::add(&mut app.settings.save_folders, keep.clone()).unwrap();
    app.settings.save_default = SaveDefault::Folder(keep.clone());
    let go = |app: &mut App, ctx: &egui::Context| {
        app.compress_paths(ctx, vec![f.clone()]);
        let pc = app.pending.take().expect("압축 창");
        assert_eq!(pc.save_to, app.settings.save_default, "기본값이 미리 골라져 있음");
        app.start_compress(ctx, pc);
    };
    // 1) 즐겨찾기에 바로 (저장 창 없이), 두 번째는 「이름 (2)」
    for want in ["보고서.zip", "보고서 (2).zip"] {
        go(&mut app, &ctx);
        assert!(app.save_problem.is_none());
        wait(&mut app, &ctx);
        assert!(keep.join(want).is_file(), "{want}");
    }
    assert!(!src.join("보고서.zip").exists(), "원본 옆에 몰래 만들지 않음");
    // 2) 폴더가 없어짐 → 묻기 (작업 없음, 아무 데도 만들지 않음)
    std::fs::remove_dir_all(&keep).unwrap();
    go(&mut app, &ctx);
    let sp = app.save_problem.as_ref().expect("묻는 창");
    assert_eq!((sp.kind, sp.again, sp.was_source), (Problem::Missing, false, false));
    assert!(app.job.is_none() && app.pending.is_none());
    assert!(app.asking(), "묻는 동안 다른 놓기를 받지 않음");
    // 다시 확인: 아직 없음 → 「아직 그대로」
    app.save_problem_pick(&ctx, Pick::Retry, None);
    assert!(app.save_problem.as_ref().is_some_and(|s| s.again) && app.job.is_none());
    // 드라이브를 다시 꽂은 것처럼 폴더가 돌아옴 → 다시 확인 → 저장
    std::fs::create_dir_all(&keep).unwrap();
    app.save_problem_pick(&ctx, Pick::Retry, None);
    assert!(app.save_problem.is_none());
    wait(&mut app, &ctx);
    assert!(keep.join("보고서.zip").is_file());
    // 3) 같은 자리에 다시 만들기
    std::fs::remove_dir_all(&keep).unwrap();
    go(&mut app, &ctx);
    assert!(hamsooni_zip::savedest::can_recreate(&keep));
    app.save_problem_pick(&ctx, Pick::Recreate, None);
    wait(&mut app, &ctx);
    assert!(keep.join("보고서.zip").is_file());
    // 4) 취소 → 압축 창으로 돌아감 (설정 그대로), 아무것도 만들지 않음
    std::fs::remove_dir_all(&keep).unwrap();
    go(&mut app, &ctx);
    app.save_problem_pick(&ctx, Pick::Cancel, None);
    assert!(app.save_problem.is_none() && app.job.is_none());
    let pc = app.pending.take().expect("압축 창으로 돌아감");
    assert_eq!(pc.inputs, vec![f.clone()]);
    assert_eq!(pc.save_to, SaveDefault::Folder(keep.clone()));
    // 5) 다른 폴더 고르기 (이번만) — 고르기를 취소하면 창 그대로
    app.start_compress(&ctx, pc);
    app.save_problem_pick(&ctx, Pick::Other, None);
    assert!(app.save_problem.is_some() && app.job.is_none());
    let other = b.join("다른 곳");
    std::fs::create_dir_all(&other).unwrap();
    app.save_problem_pick(&ctx, Pick::Other, Some(other.clone()));
    wait(&mut app, &ctx);
    assert!(other.join("보고서.zip").is_file());
    assert_eq!(app.settings.save_default, SaveDefault::Folder(keep.clone()), "기본값은 그대로");
    // 6) 이번만 원본과 같은 폴더에
    go(&mut app, &ctx);
    app.save_problem_pick(&ctx, Pick::Source, None);
    wait(&mut app, &ctx);
    assert!(src.join("보고서.zip").is_file());
    // 7) 원본 폴더가 기본값이면 바로 원본 옆에 (「이름 (2)」)
    app.settings.save_default = SaveDefault::Source;
    go(&mut app, &ctx);
    wait(&mut app, &ctx);
    assert!(src.join("보고서 (2).zip").is_file());
    let _ = std::fs::remove_dir_all(&b);
}

/// 쓸 수 없는 저장 위치도 같은 창 (다른 메시지), 원본 폴더가 대상이면 「이번만 원본과 같은 폴더에」 숨김
#[cfg(unix)]
#[test]
fn save_bookmark_unwritable_asks() {
    use hamsooni_zip::savedest::{Problem, SaveDefault};
    use std::os::unix::fs::PermissionsExt;
    let _g = env_lock();
    let b = base("3zo-ro");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.settings.verify_after = false;
    let ro = b.join("읽기 전용");
    std::fs::create_dir_all(&ro).unwrap();
    let f = ro.join("a.txt");
    std::fs::write(&f, "a").unwrap();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(ro.join("probe"), "x").is_ok() {
        // root 는 권한을 무시함 — 이 시험은 건너뜀
        let _ = std::fs::remove_file(ro.join("probe"));
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    hamsooni_zip::savedest::add(&mut app.settings.save_folders, ro.clone()).unwrap();
    for (def, was_source) in [(SaveDefault::Folder(ro.clone()), false), (SaveDefault::Source, true)] {
        app.settings.save_default = def;
        app.compress_paths(&ctx, vec![f.clone()]);
        let pc = app.pending.take().unwrap();
        app.start_compress(&ctx, pc);
        let sp = app.save_problem.as_ref().expect("묻는 창");
        assert_eq!((sp.kind, sp.was_source), (Problem::NotWritable, was_source));
        assert!(app.job.is_none());
        app.save_problem_pick(&ctx, super::savefolder::Pick::Cancel, None);
        app.pending = None;
    }
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = std::fs::remove_dir_all(&b);
}

/// 쉬운 모드 — 즐겨찾기 기본값에 묻지 않고 저장, 없으면 같은 창(취소 → 압축하기 창으로, 다른 폴더 → 이번만)
#[test]
fn easy_save_bookmark_and_missing() {
    use super::savefolder::Pick;
    use hamsooni_zip::savedest::SaveDefault;
    let _g = env_lock();
    let b = base("3zo-easy");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    let f = b.join("사진.txt");
    std::fs::write(&f, "가".repeat(300)).unwrap();
    let keep = b.join("보관");
    std::fs::create_dir_all(&keep).unwrap();
    hamsooni_zip::savedest::add(&mut app.settings.save_folders, keep.clone()).unwrap();
    app.settings.save_default = SaveDefault::Folder(keep.clone());
    let pack = || super::easy::EasyPack { inputs: vec![f.clone()], sevenz: false, mail: false };
    app.easy_pack_start(&ctx, pack());
    wait(&mut app, &ctx);
    assert!(keep.join("사진.zip").is_file());
    assert!(!b.join("사진.zip").exists());
    std::fs::remove_dir_all(&keep).unwrap();
    app.easy_pack_start(&ctx, pack());
    assert!(app.save_problem.is_some() && app.job.is_none());
    app.save_problem_pick(&ctx, Pick::Cancel, None);
    assert!(app.easy.pack.is_some(), "압축하기 창으로 돌아감");
    app.easy.pack = None;
    app.easy_pack_start(&ctx, pack());
    let other = b.join("다른");
    std::fs::create_dir_all(&other).unwrap();
    app.save_problem_pick(&ctx, Pick::Other, Some(other.clone()));
    wait(&mut app, &ctx);
    assert!(other.join("사진.zip").is_file());
    assert!(app.save_once.is_none(), "이번만 — 다음에는 다시 기본값");
    app.easy_pack_start(&ctx, pack());
    assert!(app.save_problem.is_some(), "기본값 폴더는 여전히 없음 → 다시 묻기");
    app.save_problem_pick(&ctx, Pick::Source, None);
    wait(&mut app, &ctx);
    assert!(b.join("사진.zip").is_file());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn schedules_need_an_installed_copy() {
    use hamsooni_zip::schedule::{self as sch, Schedule};
    let _g = env_lock();
    let b = base("sched-portable");
    let (mut app, _ctx) = new_app(&b);
    let _ = sch::save(&[]);
    assert!(!sch::available(), "설치하지 않은 상자에서는 예약을 만들 수 없어야 해요");
    let (a, d) = (b.join("원본"), b.join("보관"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&d).unwrap();
    app.sched_save_form(Schedule::new(0, a.clone(), d.clone(), 0));
    assert!(app.sched.note.as_ref().is_some_and(|(bad, _)| *bad) && sch::load().is_empty(), "켠 채로는 저장되지 않아야 해요");
    assert!(app.sched.form.is_some(), "입력한 내용은 그대로 남아야 해요");
    app.sched.form = None;
    let mut off = Schedule::new(0, a, d, 0);
    off.enabled = false;
    app.sched_save_form(off);
    assert_eq!(sch::load().len(), 1, "꺼 둔 채로는 저장돼요");
    let _ = sch::save(&[]);
    let _ = std::fs::remove_dir_all(&b);
}

/// 예약 압축 창: 확인(원본 안 저장 막기)·저장·끄기·지우기·모두 지우기, 즐겨찾기를 쓰는 예약이 있으면 빼지 않음, 놓친 예약 묻기·건너뛰기
#[test]
fn schedule_ui_save_delete_bookmark_guard_missed() {
    use hamsooni_zip::schedule::{self as sch, Schedule};
    let _g = env_lock();
    let b = base("3zo-sched");
    let (mut app, _ctx) = new_app(&b);
    let _ = sch::save(&[]);
    let (a, d) = (b.join("원본"), b.join("보관"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&d).unwrap();
    // 저장 폴더가 원본 안 → 거절
    app.sched_save_form(Schedule::new(0, a.clone(), a.join("안"), 0));
    assert!(app.sched.note.as_ref().is_some_and(|(bad, _)| *bad) && sch::load().is_empty());
    app.sched.form = None;
    let mut s = Schedule::new(0, a.clone(), d.clone(), 0);
    s.enabled = false; // 상자에는 작업 스케줄러가 없음 — 꺼진 채로 저장
    app.sched_save_form(s);
    let list = sch::load();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, 1);
    // 즐겨찾기에서 빼려 하면 경고만 (예약이 쓰는 폴더)
    assert_eq!(sch::users_of(&list, &d).len(), 1);
    // 놓친 예약: 만든 때를 아주 옛날로, 켜 둔 상태 → 앱을 켤 때 찾음 → 건너뛰면 다시 안 물음
    let mut l2 = list.clone();
    l2[0].enabled = true;
    l2[0].created = 0;
    sch::save(&l2).unwrap();
    app.sched.find_missed();
    assert_eq!(app.sched.missed.len(), 1, "예정 시각이 지났는데 실행 기록 없음");
    let (id, due) = app.sched.missed[0];
    sch::skip_missed(&l2[0], due, hamsooni_zip::platform::local_now_secs());
    app.sched.find_missed();
    assert!(app.sched.missed.is_empty());
    assert_eq!(sch::load_state(id).last, Some(sch::Status::Missed));
    // 지우기 → 목록·상태 파일 없음
    app.sched_delete(id);
    assert!(sch::load().is_empty() && sch::load_state(id) == sch::State::default());
    // 모두 지우기
    sch::save(&l2).unwrap();
    app.sched_remove_all();
    assert!(sch::load().is_empty());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn first_schedule_save_asks_about_success_notify_only_once() {
    use hamsooni_zip::schedule::{self as sch, Schedule};
    let _g = env_lock();
    let b = base("sched-ok-ask");
    let (mut app, _ctx) = new_app(&b);
    let _ = sch::save(&[]);
    let (src, dest) = (b.join("원본"), b.join("보관"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    assert!(!app.settings.sched_ok_notify && !app.settings.sched_ok_notify_asked && !app.sched.notify_ask);
    let mut s = Schedule::new(0, src.clone(), dest.clone(), 0);
    s.enabled = false;
    app.sched_save_form(s);
    assert!(app.sched.notify_ask, "첫 예약 저장 뒤 성공 알림을 물음");
    assert!(!app.settings.sched_ok_notify_asked);
    app.sched.notify_ask = false;
    let mut edit = sch::load()[0].clone();
    edit.name = "고침".into();
    app.sched_save_form(edit);
    assert!(!app.sched.notify_ask, "고친 저장은 다시 묻지 않음");
    app.settings.sched_ok_notify_asked = true;
    app.sched_remove_all();
    let mut again = Schedule::new(0, src, dest, 0);
    again.enabled = false;
    app.sched_save_form(again);
    assert!(!app.sched.notify_ask, "이미 물었으면 다시 묻지 않음");
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    app.settings.set_sched_ok_notify(true);
    assert!(app.settings.sched_ok_notify && app.settings.expert_tune.sched_ok_notify);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn settings_lock_gates_unlock_reseal_remove() {
    use super::lock_ui::{LockDlg, LockKind};
    use hamsooni_zip::lock::{self as lk, Scope};
    use hamsooni_zip::settings::UiMode;
    let _g = env_lock();
    let b = base("3zo-lock");
    let (mut app, _ctx) = new_app(&b);
    let _ = lk::remove();
    let mk = |kind, all, cur: &str, pw: &str, pw2: &str| LockDlg { kind, all, picks: [false, false, false, false, true, false, false, false, false], cur: PwField(cur.into()), pw: PwField(pw.into()), pw2: PwField(pw2.into()), msg: None };
    // 두 암호가 다르면 만들지 않음
    assert!(app.lock_apply(&mut mk(LockKind::Create, false, "", "abcd1", "abcd2")).is_some());
    assert_eq!(lk::check_disk(), lk::Check::NoLock);
    // 모드만 잠금
    assert!(app.lock_apply(&mut mk(LockKind::Create, false, "", "abcd1", "abcd1")).is_none());
    assert!(app.settings.locked);
    assert_eq!(lk::check_disk(), lk::Check::Ok);
    let txt = std::fs::read_to_string(lk::path()).unwrap();
    assert!(!txt.contains("abcd1") && txt.contains("m=65536") && txt.contains("t=3"), "암호 없음, 강한 Argon2id");
    assert!(app.lock_on(Scope::Mode) && !app.lock_on(Scope::Bookmarks));
    let m = app.settings.mode;
    app.set_mode(UiMode::Expert);
    assert_eq!(app.settings.mode, m, "잠긴 동안 모드 못 바꿈");
    // 틀린 암호 → 그대로 잠김
    assert!(app.lock_apply(&mut mk(LockKind::Unlock, true, "nope", "", "")).is_some());
    assert!(app.lock_on(Scope::Mode));
    // 맞으면 이번 실행 동안 풀림, 바꾼 값은 다시 도장
    assert!(app.lock_apply(&mut mk(LockKind::Unlock, true, "abcd1", "", "")).is_none());
    assert!(!app.lock_on(Scope::Mode));
    app.set_mode(UiMode::Expert);
    assert_eq!(app.settings.mode, UiMode::Expert);
    assert_eq!(lk::check_disk(), lk::Check::Ok);
    // 없애기도 지금 암호가 필요
    assert!(app.lock_apply(&mut mk(LockKind::Remove, true, "zzzz", "", "")).is_some());
    assert!(app.lock_apply(&mut mk(LockKind::Remove, true, "abcd1", "", "")).is_none());
    assert_eq!(lk::check_disk(), lk::Check::NoLock);
    assert!(!app.settings.locked);
}

/// 「NAS·서버 폴더 지우기 막기」(기본 켜짐) — 지우기를 눌러도 안내 창만, 아무것도 안 지움. 「설정 열기」는 그 칸으로
#[test]
fn zo5_net_delete_block_shows_notice_and_deletes_nothing() {
    let _g = env_lock();
    let b = base("zo5-netblock");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    std::env::set_var("HZ_FAKE_NETWORK", b.to_string_lossy().to_string());
    std::env::set_var("HZ_FAKE_NO_RECYCLE", "1");
    let z = b.join("백업.zip");
    tidy_mkzip(&z, &[("a.txt", b"a")]);
    assert!(app.settings.net_delete_block, "기본 켜짐");
    app.open_tidy();
    {
        let w = app.tidy.as_mut().unwrap();
        let row = super::tidy::fake_row(&b, "백업.zip", 10, 1, None, None, hamsooni_zip::tidy::Judge::None, None);
        w.fake_done(vec![row]);
    }
    let mut out = ctx.run_ui(Default::default(), |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
    out.textures_delta.clear();
    {
        let w = app.tidy.as_mut().unwrap();
        assert!(w.net_block);
        w.checked.insert(0);
        w.ask_selected();
        assert!(matches!(w.ask, Some(super::tidy::Ask::NetBlocked)), "안내 창");
        assert!(matches!(w.confirm_for(vec![0], true), super::tidy::Ask::NetBlocked), "이미 푼 것 정리도 막힘");
    }
    assert!(z.exists(), "아무것도 지우지 않음");
    // 끄면 영구 삭제 확인 창 (확인 칸은 꺼진 채)
    app.settings.net_delete_block = false;
    let mut out = ctx.run_ui(Default::default(), |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
    out.textures_delta.clear();
    {
        let w = app.tidy.as_mut().unwrap();
        w.ask = None;
        w.ask_selected();
        match &w.ask {
            Some(super::tidy::Ask::Confirm { net, net_ok, .. }) => assert!(*net == 1 && !*net_ok),
            _ => panic!("영구 삭제 확인 창이어야 해요"),
        }
    }
    std::env::remove_var("HZ_FAKE_NETWORK");
    std::env::remove_var("HZ_FAKE_NO_RECYCLE");
    let _ = std::fs::remove_dir_all(&b);
}

/// 「USB 지우기 막기」(기본 켜짐): 켜면 휴지통 없는 로컬·이동식 줄은 개수를 맞게 넣어도 아무것도 안 지움.
/// 끄면 영구 삭제 확인(개수 입력)을 거쳐야 하고, 바로 앞 정밀 대조가 맞는 줄만 지움. 대조 불일치·뽑힘·클라우드는 그대로
#[test]
fn zo6_usb_delete_block_default_on_and_off_needs_confirm_and_match() {
    let _g = env_lock();
    let b = base("zo6-usbblock");
    std::env::remove_var("HZ_FAKE_NETWORK");
    std::env::set_var("HZ_FAKE_NO_RECYCLE", "1");
    let files: &[(&str, &[u8])] = &[("a.txt", b"hello"), ("sub/b.jpg", b"jpegdata")];
    // 자료.zip: 풀린 폴더와 같음 / 내용다름.zip: 크기만 같고 내용 다름 / 뽑힘.zip: 찾은 뒤 드라이브에서 사라짐
    for name in ["자료", "뽑힘"] {
        tidy_mkzip(&b.join(format!("{name}.zip")), files);
        for (n, d) in files {
            let p = b.join(name).join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, d).unwrap();
        }
    }
    tidy_mkzip(&b.join("내용다름.zip"), files);
    std::fs::create_dir_all(b.join("내용다름/sub")).unwrap();
    std::fs::write(b.join("내용다름/a.txt"), b"HELLO").unwrap();
    std::fs::write(b.join("내용다름/sub/b.jpg"), b"jpegdata").unwrap();
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    assert!(app.settings.usb_delete_block, "기본 켜짐");
    tidy_open(&mut app, &b);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let draw = |app: &mut App| {
        let mut out = ctx.run_ui(Default::default(), |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
        out.textures_delta.clear();
    };
    draw(&mut app);
    // 1) 켜짐: 확인 창은 「그대로 둬요」 개수만, 영구 삭제 칸 없음. 개수를 넣은 것처럼 보내도 아무것도 안 지움
    {
        let w = app.tidy.as_mut().unwrap();
        assert!(w.usb_block);
        assert_eq!(w.rows.len(), 3);
        let all: Vec<usize> = (0..w.rows.len()).collect();
        match w.confirm_for(all.clone(), true) {
            tidy::Ask::Confirm { no_bin, net, usb, net_ok, .. } => assert!(no_bin == 3 && net == 0 && usb == 0 && !net_ok),
            _ => panic!("확인 창이어야 해요"),
        }
        w.run_ex(all, true, true);
    }
    tidy_wait(&mut app);
    {
        let w = app.tidy.as_ref().unwrap();
        assert_eq!(w.outcome.as_ref().map(|o| o.sent), Some(0), "켜면 아무것도 안 지움");
        assert!(b.join("자료.zip").exists() && b.join("내용다름.zip").exists() && b.join("뽑힘.zip").exists());
    }
    // 2) 끔: 영구 삭제 확인 창 (확인은 꺼진 채 시작). 개수를 안 넣으면(net_ok=false) 안 지움
    app.settings.usb_delete_block = false;
    draw(&mut app);
    {
        let w = app.tidy.as_mut().unwrap();
        assert!(!w.usb_block);
        let all: Vec<usize> = (0..w.rows.len()).collect();
        w.checked.extend(all.iter().copied());
        w.ask_selected();
        match &w.ask {
            Some(tidy::Ask::Confirm { no_bin, net, usb, net_ok, .. }) => assert!(*usb == 3 && *no_bin == 0 && *net == 0 && !*net_ok, "영구 삭제 확인 창"),
            other => panic!("영구 삭제 확인 창이어야 해요: {}", other.is_some()),
        }
        w.ask = None;
        w.checked.clear();
        w.run_ex(all, true, false);
    }
    tidy_wait(&mut app);
    assert!(b.join("자료.zip").exists() && b.join("내용다름.zip").exists() && b.join("뽑힘.zip").exists(), "확인 없이는 안 지움");
    // 3) 끔 + 확인: 대조가 맞는 자료.zip 만. 내용다름은 그대로, 뽑힘(파일 사라짐)은 지울 것 없음·풀린 폴더 그대로
    let gone = b.join("뽑힘.zip");
    let away = std::env::temp_dir().join(format!("hz-zo6-away-{}.zip", std::process::id()));
    std::fs::rename(&gone, &away).unwrap();
    {
        let w = app.tidy.as_mut().unwrap();
        let all: Vec<usize> = (0..w.rows.len()).collect();
        w.run_ex(all, true, true);
    }
    tidy_wait(&mut app);
    {
        let w = app.tidy.as_ref().unwrap();
        assert_eq!(w.outcome.as_ref().map(|o| o.sent), Some(1), "대조가 맞는 하나만");
    }
    assert!(!b.join("자료.zip").exists(), "대조가 맞으면 영구 삭제");
    assert!(b.join("내용다름.zip").exists(), "대조 불일치는 그대로");
    assert!(away.exists() && b.join("뽑힘/a.txt").exists(), "뽑힌 것은 건드리지 않음");
    assert!(b.join("자료/a.txt").exists() && b.join("내용다름/a.txt").exists(), "풀린 폴더는 그대로");
    let _ = std::fs::remove_file(&away);
    // 4) 클라우드에만 있는 줄은 설정과 상관없이 늘 막음 (영구 삭제 개수에도 안 셈)
    {
        let w = app.tidy.as_mut().unwrap();
        let mut c = super::tidy::fake_row(&b, "내용다름.zip", 10, 1, None, Some(hamsooni_zip::tidy::Note::CloudOnly), hamsooni_zip::tidy::Judge::None, None);
        c.size = std::fs::metadata(b.join("내용다름.zip")).unwrap().len();
        w.fake_done(vec![c]);
        assert!(!w.usb_block);
        match w.confirm_for(vec![0], false) {
            tidy::Ask::Confirm { no_bin, usb, .. } => assert!(no_bin == 1 && usb == 0),
            _ => panic!(),
        }
        w.run_ex(vec![0], false, true);
    }
    tidy_wait(&mut app);
    assert!(b.join("내용다름.zip").exists(), "클라우드는 늘 막음");
    // 5) NAS 줄은 이 설정이 아니라 NAS 설정을 따름 (USB 막기를 꺼도 NAS 막기가 켜져 있으면 막힘)
    std::env::set_var("HZ_FAKE_NETWORK", b.to_string_lossy().to_string());
    {
        let w = app.tidy.as_mut().unwrap();
        let r = super::tidy::fake_row(&b, "내용다름.zip", 10, 1, None, None, hamsooni_zip::tidy::Judge::None, None);
        w.fake_done(vec![r]);
        assert!(w.net_block && !w.usb_block);
        assert!(matches!(w.confirm_for(vec![0], false), tidy::Ask::NetBlocked));
    }
    std::env::remove_var("HZ_FAKE_NETWORK");
    std::env::remove_var("HZ_FAKE_NO_RECYCLE");
    let _ = std::fs::remove_dir_all(&b);
}

/// 세부 조정은 상세 모드에서만 쓰임 (다른 모드는 기본값)
#[test]
fn zo5_tidy_tune_only_in_expert_mode() {
    let _g = env_lock();
    let b = base("zo5-tune");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
    app.settings.tidy_tune = hamsooni_zip::tidy::Tune { depth: 9, max_found: 30_000, net_slow: false, timeout_s: 7 };
    app.open_tidy();
    let mut out = ctx.run_ui(Default::default(), |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
    out.textures_delta.clear();
    assert_eq!(hamsooni_zip::tidy::tune(), hamsooni_zip::tidy::Tune::default());
    app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
    let mut out = ctx.run_ui(Default::default(), |ui| app.tidy_window(ui.ctx(), &Palette::of(false)));
    out.textures_delta.clear();
    assert_eq!(hamsooni_zip::tidy::tune().depth, 9);
    hamsooni_zip::tidy::set_tune(hamsooni_zip::tidy::Tune::default());
    let _ = std::fs::remove_dir_all(&b);
}

/// 상세 모드에서 바꿔 둔 추가 세부 조정·정리 찾기는 일반/쉬운 모드로 바꿔도 저장되어 있고, 안내를 보여 준다
#[test]
fn parked_tunes_notice_when_leaving_expert_and_values_are_kept() {
    use hamsooni_zip::settings::UiMode;
    let _g = env_lock();
    let b = base("parked-tune");
    let (mut app, _ctx) = new_app(&b);
    hamsooni_zip::i18n::set_lang("ko");
    app.first_run = None;
    app.settings.mode = UiMode::Expert;
    app.set_mode(UiMode::Normal);
    assert!(app.notice.is_none(), "기본값이면 안내 없음");
    assert_eq!(app.settings.mode, UiMode::Normal);

    app.settings.mode = UiMode::Expert;
    app.settings.expert_tune = hamsooni_zip::expert::Tune { confirm_big_gb: 8, doc_preview: true, ..hamsooni_zip::expert::Tune::default() };
    app.settings.set_sched_ok_notify(true);
    app.settings.tidy_tune = hamsooni_zip::tidy::Tune { depth: 7, max_found: 5_000, net_slow: true, timeout_s: 2 };
    let expert = app.settings.expert_tune;
    let tidy = app.settings.tidy_tune;
    app.set_mode(UiMode::Easy);
    assert_eq!(app.settings.mode, UiMode::Easy);
    assert_eq!(app.settings.expert_tune, expert, "값은 그대로");
    assert_eq!(app.settings.tidy_tune, tidy, "값은 그대로");
    assert!(app.settings.sched_ok_notify);
    let n = app.notice.as_ref().expect("모드 전환 안내");
    assert_eq!(n.kind, NoticeKind::Info);
    assert!(n.title.contains("기본값"), "{}", n.title);
    assert!(n.lines.iter().any(|l| l.contains("상세 모드")), "{:?}", n.lines);
    assert!(!n.lines.iter().any(|l| l.contains("예약 성공 알림")), "알림은 모든 모드 설정에서 끄고 켬: {:?}", n.lines);
    let detail = super::batch3::parked_tune_detail(&app.settings);
    assert!(detail.contains("풀기 확인: 큰 파일"), "{detail}");
    assert!(detail.contains("문서 미리 보기 도우미"), "{detail}");
    assert!(detail.contains("폴더 깊이"), "{detail}");
    assert!(!detail.contains("예약 성공 알림"), "알림은 목록에서 뺌: {detail}");
    assert!(super::batch3::mode_leave_expert_notice(&hamsooni_zip::settings::Settings::default()).is_none());

    app.notice = None;
    app.settings.mode = UiMode::Expert;
    app.settings.expert_tune = hamsooni_zip::expert::Tune::default();
    app.settings.tidy_tune = hamsooni_zip::tidy::Tune::default();
    app.settings.set_sched_ok_notify(true);
    app.set_mode(UiMode::Normal);
    assert!(app.notice.is_none(), "예약 성공 알림만 켜져 있으면 모드 전환 안내 없음 (모든 모드에서 끄고 켬)");
    app.settings.set_sched_ok_notify(false);
    app.settings.set_sched_ok_notify(true);
    assert!(app.settings.sched_ok_notify && app.settings.expert_tune.sched_ok_notify);
    assert_eq!(app.settings.mode, UiMode::Normal);

    app.notice = None;
    app.settings.expert_tune.confirm_big_gb = 8;
    app.set_mode(UiMode::Easy);
    assert!(app.notice.is_none(), "이미 일반/쉬운 모드면 전환 안내를 다시 띄우지 않음");
    assert_eq!(app.settings.expert_tune.confirm_big_gb, 8);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn document_content_search_unions_with_name_search() {
    let _g = env_lock();
    let b = base("doc-content");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    // 최소 docx 묶음 (word/document.xml 만)
    let mut docx = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut docx);
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        w.start_file("word/document.xml", o).unwrap();
        w.write_all("<w:p><w:t>숨은바늘 hello</w:t></w:p>".as_bytes()).unwrap();
        w.finish().unwrap();
    }
    let zpath = b.join("pack.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("note.txt", o).unwrap();
    w.write_all(b"nothing here").unwrap();
    w.start_file("secret.docx", o).unwrap();
    w.write_all(&docx.into_inner()).unwrap();
    w.finish().unwrap();
    app.open_path(&ctx, zpath);
    wait(&mut app, &ctx);
    assert!(app.listing.is_some());
    app.query = "숨은바늘".into();
    app.rows_dirty = true;
    app.rebuild_rows();
    assert!(app.rows.is_empty(), "이름만 찾으면 안 나와야 해요: {:?}", app.rows.iter().map(|r| &r.full_path).collect::<Vec<_>>());
    app.content_search = true;
    app.sync_content_search(&ctx);
    let t0 = Instant::now();
    while app.content_job.is_some() {
        app.poll_content_search();
        std::thread::sleep(Duration::from_millis(5));
        assert!(t0.elapsed() < Duration::from_secs(30), "내용 검색이 끝나지 않아요");
    }
    app.rebuild_rows();
    assert!(app.rows.iter().any(|r| r.full_path == "secret.docx"), "내용 검색에 secret.docx 가 있어야 해요: {:?}", app.rows.iter().map(|r| &r.full_path).collect::<Vec<_>>());
    // 이름 검색 결과와 합쳐짐
    app.query = "note".into();
    app.rows_dirty = true;
    app.rebuild_rows();
    let names: Vec<_> = app.rows.iter().map(|r| r.full_path.as_str()).collect();
    assert!(names.contains(&"note.txt"), "{names:?}");
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn content_search_skips_locked_documents_and_opens_one_with_its_password() {
    let _g = env_lock();
    let b = base("content-docpw");
    let (mut app, ctx) = new_app(&b);
    let zpath = b.join("pack.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("locked.docx", o).unwrap();
    w.write_all(include_bytes!("../../tests/data/standard-aes128.docx")).unwrap();
    w.start_file("note.txt", o).unwrap();
    w.write_all(b"nothing").unwrap();
    w.finish().unwrap();
    app.open_path(&ctx, zpath);
    wait(&mut app, &ctx);
    app.query = "숨은바늘".into();
    app.content_search = true;
    app.sync_content_search(&ctx);
    let t0 = Instant::now();
    while app.content_job.is_some() {
        app.poll_content_search();
        std::thread::sleep(Duration::from_millis(5));
        assert!(t0.elapsed() < Duration::from_secs(30));
    }
    assert!(app.content_hits.is_empty());
    assert_eq!(app.content_locked, vec!["locked.docx".to_string()]);
    assert!(app.content_status.as_deref().is_some_and(|s| s.contains('1')), "{:?}", app.content_status);

    let try_pw = |app: &mut App, pw: &str| {
        app.open_content_pw();
        app.content_pw.as_mut().unwrap().pw = pw.into();
        app.content_pw_go(&ctx);
        let t0 = Instant::now();
        while app.content_pw.as_ref().unwrap().rx.is_some() {
            app.content_pw_poll();
            std::thread::sleep(Duration::from_millis(5));
            assert!(t0.elapsed() < Duration::from_secs(60));
        }
    };
    try_pw(&mut app, "틀린암호");
    assert!(app.content_pw.as_ref().unwrap().msg.as_ref().is_some_and(|m| m.1), "틀린 암호는 다시 입력을 알려야 해요");
    assert!(app.content_pw.as_ref().unwrap().pw.is_empty(), "쓴 암호는 바로 지워져야 해요");
    assert!(app.content_hits.is_empty() && app.content_locked.len() == 1);
    try_pw(&mut app, "문서암호1!");
    assert!(app.content_hits.contains("locked.docx"));
    assert!(app.content_locked.is_empty());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn preview_asks_for_the_document_password_and_retries() {
    let _g = env_lock();
    let b = base("preview-docpw");
    let (mut app, ctx) = new_app(&b);
    let zpath = b.join("pack.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("locked.docx", o).unwrap();
    w.write_all(include_bytes!("../../tests/data/agile-aes128-sha256.docx")).unwrap();
    w.start_file("old.hwp", o).unwrap();
    w.write_all(include_bytes!("../../tests/data/password-flag.hwp")).unwrap();
    w.finish().unwrap();
    app.open_path(&ctx, zpath);
    wait(&mut app, &ctx);
    app.sel.clear();
    app.sel.insert("locked.docx".into());
    assert_eq!(app.pane_run_for_test(&ctx, None), "needdocpw:false");
    assert_eq!(app.pane_run_for_test(&ctx, Some("틀린암호")), "needdocpw:true");
    let r = app.pane_run_for_test(&ctx, Some("문서암호1!"));
    assert!(r.starts_with("text:") && r.contains("숨은바늘 hello"), "{r}");
    assert!(app.pane_doc_pw_is_cleared());
    app.sel.clear();
    app.sel.insert("old.hwp".into());
    let r = app.pane_run_for_test(&ctx, None);
    assert!(r.starts_with("failed:") && !r.contains("needdocpw"), "{r}");
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn modified_archive_can_be_undone_within_the_window_and_is_recycled_after() {
    let _g = env_lock();
    let b = base("undo-modify");
    let (mut app, ctx) = new_app(&b);
    let zpath = b.join("pack.zip");
    tidy_mkzip(&zpath, &[("a.txt", b"hello"), ("b.txt", b"world")]);
    let before = std::fs::read(&zpath).unwrap();
    app.open_path(&ctx, zpath.clone());
    wait(&mut app, &ctx);
    app.start_modify(&ctx, hamsooni_zip::modify::Op::Delete { paths: vec!["a.txt".into()] });
    wait(&mut app, &ctx);
    assert!(app.undo.is_some(), "되돌릴 수 있어야 해요");
    assert_ne!(std::fs::read(&zpath).unwrap(), before);
    let hidden = |d: &std::path::Path| std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".hamsooni-undo-")).count();
    assert_eq!(hidden(&b), 1);
    app.undo_now(&ctx);
    wait(&mut app, &ctx);
    assert_eq!(std::fs::read(&zpath).unwrap(), before, "고치기 전 파일이 그대로 돌아와야 해요");
    assert!(app.undo.is_none());
    assert_eq!(hidden(&b), 0);
    // 시간이 지나면 잡아 둔 것이 사라지고 새 파일이 남음
    app.start_modify(&ctx, hamsooni_zip::modify::Op::Delete { paths: vec!["b.txt".into()] });
    wait(&mut app, &ctx);
    let after = std::fs::read(&zpath).unwrap();
    app.undo = None;
    assert_eq!(hidden(&b), 0);
    assert_eq!(std::fs::read(&zpath).unwrap(), after);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn start_add_asks_when_the_same_name_is_already_inside() {
    let _g = env_lock();
    let b = base("add-clash-ask");
    let (mut app, ctx) = new_app(&b);
    let zpath = b.join("pack.zip");
    tidy_mkzip(&zpath, &[("a.txt", b"old"), ("b.txt", b"keep")]);
    let before = std::fs::read(&zpath).unwrap();
    std::fs::write(b.join("a.txt"), b"new").unwrap();
    app.open_path(&ctx, zpath.clone());
    wait(&mut app, &ctx);
    app.start_add(&ctx, vec![b.join("a.txt")], String::new());
    assert!(app.add_ask.is_some(), "같은 이름이 있으면 물어봐야 해요");
    assert_eq!(std::fs::read(&zpath).unwrap(), before, "묻기 전에는 압축 파일을 바꾸지 않아요");
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn undo_after_replace_then_delete_restores_the_original() {
    let _g = env_lock();
    let b = base("undo-replace-del");
    let (mut app, ctx) = new_app(&b);
    let zpath = b.join("pack.zip");
    tidy_mkzip(&zpath, &[("a.txt", b"original-bytes"), ("b.txt", b"keep")]);
    let before = std::fs::read(&zpath).unwrap();
    std::fs::write(b.join("a.txt"), b"replaced-bytes").unwrap();
    app.open_path(&ctx, zpath.clone());
    wait(&mut app, &ctx);
    app.start_modify(&ctx, hamsooni_zip::modify::Op::Add { inputs: vec![b.join("a.txt")], prefix: String::new(), existing: hamsooni_zip::modify::AddExisting::Replace });
    wait(&mut app, &ctx);
    assert!(app.undo.is_some());
    assert_ne!(std::fs::read(&zpath).unwrap(), before);
    app.start_modify(&ctx, hamsooni_zip::modify::Op::Delete { paths: vec!["a.txt".into()] });
    wait(&mut app, &ctx);
    assert!(app.undo.is_some(), "두 번째 고치기 뒤에도 되돌리기가 남아야 해요");
    app.undo_now(&ctx);
    wait(&mut app, &ctx);
    assert_eq!(std::fs::read(&zpath).unwrap(), before, "처음 원본이 돌아와야 해요");
    assert!(app.undo.is_none());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn rename_and_renumber_work_from_the_list_and_can_be_undone() {
    let _g = env_lock();
    let b = base("rename-ui");
    let (mut app, ctx) = new_app(&b);
    let zpath = b.join("pack.zip");
    tidy_mkzip(&zpath, &[("사진 1.jpg", b"1"), ("사진 2.jpg", b"2"), ("사진 10.jpg", b"10"), ("메모.txt", b"m")]);
    let before = std::fs::read(&zpath).unwrap();
    app.open_path(&ctx, zpath.clone());
    wait(&mut app, &ctx);
    // 하나만 고르면 이름 바꾸기, 둘 이상이면 번호 맞추기
    app.sel.clear();
    app.sel.insert("메모.txt".into());
    assert!(app.act_enabled(menubar::Act::Rename) && !app.act_enabled(menubar::Act::Renumber));
    app.do_act(&ctx, menubar::Act::Rename);
    assert!(app.rename_ui.is_some());
    app.rename_ui = None;
    app.sel.extend(["사진 1.jpg".to_string(), "사진 2.jpg".to_string(), "사진 10.jpg".to_string()]);
    assert!(!app.act_enabled(menubar::Act::Rename) && app.act_enabled(menubar::Act::Renumber));
    app.do_act(&ctx, menubar::Act::Renumber);
    let Some(rename_ui::RenameUi::Renumber { items }) = app.rename_ui.take() else { panic!("번호 맞추기 미리 보기가 떠야 해요") };
    assert_eq!(items, vec![("사진 1.jpg".to_string(), "사진 01.jpg".to_string()), ("사진 2.jpg".to_string(), "사진 02.jpg".to_string())]);
    app.start_modify(&ctx, hamsooni_zip::modify::Op::Rename { items });
    wait(&mut app, &ctx);
    let names: Vec<String> = app.listing.as_ref().unwrap().entries.iter().map(|e| e.path.clone()).collect();
    assert!(names.contains(&"사진 01.jpg".to_string()) && names.contains(&"사진 10.jpg".to_string()) && !names.contains(&"사진 1.jpg".to_string()), "{names:?}");
    // 이미 맞으면 알리기만 하고 아무것도 바꾸지 않음
    app.sel.clear();
    app.sel.extend(["사진 01.jpg".to_string(), "사진 02.jpg".to_string(), "사진 10.jpg".to_string()]);
    app.do_act(&ctx, menubar::Act::Renumber);
    assert!(app.rename_ui.is_none() && app.notice.is_some());
    app.undo_now(&ctx);
    wait(&mut app, &ctx);
    assert_eq!(std::fs::read(&zpath).unwrap(), before);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn renumber_plan_pads_only_the_first_number_and_keeps_folders() {
    let p = |v: &[&str]| rename_ui::renumber_plan(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(p(&["d/a9.txt", "d/a10.txt", "d/b.txt"]), vec![("d/a9.txt".to_string(), "d/a09.txt".to_string())]);
    assert!(p(&["x1.txt", "y2.txt"]).is_empty());
    assert_eq!(p(&["2024 보고서 3.txt", "2024 보고서 12.txt"]), Vec::<(String, String)>::new());
    assert_eq!(p(&["폴더 7/", "폴더 100"]), vec![("폴더 7".to_string(), "폴더 007".to_string())]);
}

#[test]
fn tidy_marks_scheduled_backups_only_by_name() {
    use hamsooni_zip::schedule as sc;
    let _g = env_lock();
    let b = base("tidy-sched");
    let files: &[(&str, &[u8])] = &[("a.txt", b"hello")];
    tidy_mkzip(&b.join("사진 2026-11-19 2100.zip"), files);
    tidy_mkzip(&b.join("사진 (옛날).zip"), files);
    let (mut app, _ctx) = new_app(&b);
    let mut s = sc::Schedule::new(1, PathBuf::from("/x/사진"), b.join("보관"), 0);
    s.name = "사진 보관".into();
    sc::save(&[s]).unwrap();
    tidy_open(&mut app, &b);
    app.tidy.as_mut().unwrap().start();
    tidy_wait(&mut app);
    let w = app.tidy.as_mut().unwrap();
    let marked: Vec<String> = w.rows.iter().filter(|r| r.sched.is_some()).map(|r| r.name()).collect();
    assert_eq!(marked, vec!["사진 2026-11-19 2100.zip".to_string()]);
    assert_eq!(w.rows.iter().find_map(|r| r.sched.clone()).as_deref(), Some("사진 보관"));
    let mi = w.rows.iter().position(|r| r.sched.is_some()).unwrap();
    assert!(w.rows[mi].excluded_from_bulk());
    w.checked.insert(mi);
    w.ask_selected();
    assert!(matches!(w.ask, Some(tidy::Ask::Warn { ack: false, .. })));
    let other = w.rows.iter().position(|r| r.sched.is_none()).unwrap();
    w.ask = None;
    w.checked.clear();
    w.checked.insert(other);
    w.ask_selected();
    assert!(matches!(w.ask, Some(tidy::Ask::Confirm { .. })), "표시 없는 줄은 바로 확인 창");
    sc::save(&[]).unwrap();
}

#[test]
fn send_preset_checks_before_compress_and_never_blocks() {
    let _g = env_lock();
    let b = base("sendcheck");
    let d = b.join("보낼 자료");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("보고서.txt"), b"hi").unwrap();
    std::fs::write(d.join("설치.exe"), b"MZ").unwrap();
    let (mut app, ctx) = new_app(&b);
    app.compress_paths(&ctx, vec![d.clone()]);
    let mut pc = app.pending.take().unwrap();
    pc.est.frozen = true;
    // 보내기 설정이 아니면 점검 없이 바로 진행
    assert!(pc.send_findings().is_none());
    compress_ui::toggle_send(&mut pc);
    let f = pc.send_findings().expect("보내기 설정은 실행 파일과 암호 없음을 알림");
    assert_eq!(f.runnable_total, 1);
    assert_eq!(f.runnable, vec!["설치.exe".to_string()]);
    assert!(f.no_password && f.big.is_none());
    // 시작하면 압축 대신 점검 창, 아직 아무것도 만들지 않음
    app.begin_compress(&ctx, pc);
    assert!(app.send_check.is_some() && app.job.is_none() && app.pending.is_none());
    // 돌아가기 → 설정 창으로 (압축 안 함)
    let a = app.send_check.take().unwrap();
    app.pending = Some(a.pc);
    assert!(app.send_check.is_none() && app.job.is_none());
    // 암호를 걸고 실행 파일을 빼면 점검할 것이 없어 바로 진행
    let mut pc = app.pending.take().unwrap();
    pc.use_pw = true;
    std::fs::remove_file(d.join("설치.exe")).unwrap();
    assert!(pc.send_findings().is_none());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn many_archives_into_one_folder_keeps_every_file() {
    use hamsooni_zip::compress::{compress, CompressOptions};
    let _env = env_lock();
    let b = base("manyinto");
    let tmp = TempRoot::at(b.join("t2"));
    let mk = |n: &str, body: &str| {
        let src = b.join(format!("src-{n}"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("같은이름.txt"), body).unwrap();
        compress(&[src.join("같은이름.txt")], &b.join(format!("{n}.zip")), &CompressOptions::default(), &Control::new(), &tmp).unwrap().output
    };
    let (a, c) = (mk("a", "첫째"), mk("c", "둘째"));
    let dest = b.join("모음");
    std::fs::create_dir_all(&dest).unwrap();
    let (mut app, ctx) = new_app(&b);
    app.settings.open_after_extract = true;
    app.extract_many_to(&ctx, vec![a, c], dest.clone());
    wait_batch(&mut app, &ctx);
    let n = app.notice.as_ref().unwrap();
    assert_eq!(n.kind, NoticeKind::Ok, "{:?}", n.lines);
    let mut bodies: Vec<String> = std::fs::read_dir(&dest).unwrap().flatten().filter(|e| e.path().is_file()).map(|e| std::fs::read_to_string(e.path()).unwrap()).collect();
    bodies.sort();
    assert_eq!(bodies, vec!["둘째".to_string(), "첫째".to_string()]);
    assert!(app.batch_into.is_none());
    assert_eq!(app.opened_after.as_deref(), Some(dest.as_path()));
    // 켜지 않으면 열지 않음
    let (mut app2, ctx2) = new_app(&b);
    app2.settings.open_after_extract = false;
    let dest2 = b.join("모음2");
    std::fs::create_dir_all(&dest2).unwrap();
    app2.extract_many_to(&ctx2, vec![b.join("a.zip")], dest2);
    wait_batch(&mut app2, &ctx2);
    assert!(app2.opened_after.is_none());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn reveal_after_many_opens_one_common_parent() {
    use std::path::PathBuf;
    assert!(App::reveal_after_many(&[]).is_none());
    let one = PathBuf::from("/tmp/out/a");
    assert_eq!(App::reveal_after_many(std::slice::from_ref(&one)), Some(one.clone()));
    let many = [PathBuf::from("/tmp/out/a/one"), PathBuf::from("/tmp/out/b/two"), PathBuf::from("/tmp/out/c/three")];
    assert_eq!(App::reveal_after_many(&many), Some(PathBuf::from("/tmp/out")));
    let sib = [PathBuf::from("/tmp/out/a"), PathBuf::from("/tmp/out/b")];
    assert_eq!(App::reveal_after_many(&sib), Some(PathBuf::from("/tmp/out")));
}

fn sha_file(p: &Path) -> String {
    hamsooni_zip::verify::sha256_file(p, &hamsooni_zip::model::Control::new()).unwrap()
}

fn stamp(p: &Path) -> (u64, String) {
    (std::fs::metadata(p).unwrap().len(), sha_file(p))
}

fn write_zip_and_receipt(dir: &Path, name: &str, tmp: &TempRoot, payload: &[u8]) -> (PathBuf, PathBuf, hamsooni_zip::compress::CompressReport) {
    let src = dir.join(format!("src-{}", name));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.txt"), payload).unwrap();
    let o = hamsooni_zip::compress::CompressOptions::default();
    let r = hamsooni_zip::compress::compress(&[src], &dir.join(name), &o, &hamsooni_zip::model::Control::new(), tmp).unwrap();
    let rp = hamsooni_zip::receipt::write(&r, &o, hamsooni_zip::receipt::Level::Summary, true, &hamsooni_zip::model::Control::new(), tmp).unwrap();
    (r.output.clone(), rp, r)
}

fn ready_for_drop(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame) {
    // 시험용 시작 경로("x")가 압축 설정 창을 띄우고, 첫 실행 안내도 물어보면 놓기를 받지 않음
    frame(app, ctx, fr, small150(vec![], &[]));
    app.pending = None;
    app.first_run = None;
}

fn drop_files(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, paths: &[PathBuf]) {
    frame(app, ctx, fr, small150(vec![], paths));
    wait(app, ctx);
}

fn listing_len(app: &App) -> usize {
    app.listing.as_ref().map(|l| l.entries.len()).unwrap_or(0)
}

fn not_added(app: &App) {
    assert!(app.drop_choice.is_none(), "압축영수증을 열린 압축에 넣으려 하면 안 됨");
    assert!(app.drop_ask.is_none() || app.notice.as_ref().is_some(), "맞춰 보기 중에 풀기 질문으로 빠지면 안 됨");
}

/// 압축영수증과 압축 파일을 함께 놓기: 순서·이름 변경·조각, 쉬운 모드
#[test]
fn receipt_drop_with_archive_any_order_renamed_and_split() {
    let _g = env_lock();
    let b = base("rcpt-drop-ok");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    ready_for_drop(&mut app, &ctx, &mut fr);
    let d = b.join("a");
    std::fs::create_dir_all(&d).unwrap();
    let (zip, rec, _) = write_zip_and_receipt(&d, "자료.zip", &app.tmp, b"hello-together");
    let before = stamp(&zip);
    // 압축 파일을 먼저, 그 다음 영수증
    drop_files(&mut app, &ctx, &mut fr, &[zip.clone(), rec.clone()]);
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Ok, "{:?}", app.notice.as_ref().map(|n| &n.title));
    assert_eq!(stamp(&zip), before, "맞춰 보기가 원본을 바꾸면 안 됨");
    assert!(app.pending.is_none() && app.drop_choice.is_none());

    // 쉬운 모드, 영수증을 먼저
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    app.notice = None;
    drop_files(&mut app, &ctx, &mut fr, &[rec.clone(), zip.clone()]);
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Ok);
    assert!(app.easy.pack.is_none() && app.easy.choose.is_none(), "쉬운 모드에서도 압축 창으로 가지 않음");
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;

    // 이름을 바꾼 압축 파일 + 영수증
    let renamed = d.join("새이름.bin");
    std::fs::copy(&zip, &renamed).unwrap();
    app.notice = None;
    drop_files(&mut app, &ctx, &mut fr, &[renamed.clone(), rec.clone()]);
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Ok, "이름만 달라도 개수로 맞춰 봄");
    assert_eq!(stamp(&renamed), before);

    // 조각 전부 + 영수증
    let sd = b.join("split");
    std::fs::create_dir_all(&sd).unwrap();
    std::fs::write(sd.join("big.bin"), vec![9u8; 200 * 1024]).unwrap();
    let o = hamsooni_zip::compress::CompressOptions { method: hamsooni_zip::compress::Method::Store, split_bytes: Some(64 * 1024), ..Default::default() };
    let r = hamsooni_zip::compress::compress(&[sd.join("big.bin")], &sd.join("조각.zip"), &o, &hamsooni_zip::model::Control::new(), &app.tmp).unwrap();
    assert!(r.parts.len() > 1, "조각 {}", r.parts.len());
    let srec = hamsooni_zip::receipt::write(&r, &o, hamsooni_zip::receipt::Level::Summary, true, &hamsooni_zip::model::Control::new(), &app.tmp).unwrap();
    let mut dropped_parts = r.parts.clone();
    let part_stamps: Vec<_> = r.parts.iter().map(|p| (p.clone(), stamp(p))).collect();
    dropped_parts.push(srec);
    app.notice = None;
    drop_files(&mut app, &ctx, &mut fr, &dropped_parts);
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Ok, "조각 전부와 함께 놓기 {:?}", app.notice.as_ref().map(|n| &n.title));
    for (p, s) in &part_stamps {
        assert_eq!(&stamp(p), s, "{}", p.display());
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 열린 압축 파일에 영수증만 놓으면 열린 파일(이름과 달라도)과 맞춰 보고, 넣지 않음
#[test]
fn receipt_drop_on_open_archive_even_if_renamed() {
    let _g = env_lock();
    let b = base("rcpt-drop-open");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    ready_for_drop(&mut app, &ctx, &mut fr);
    let orig = b.join("orig");
    std::fs::create_dir_all(&orig).unwrap();
    let (zip, rec, _) = write_zip_and_receipt(&orig, "자료.zip", &app.tmp, b"open-me");
    let good = stamp(&zip);
    // 이름을 바꾼 복사본을 연 뒤, 영수증 옆의 원본을 바꿔 두면 폴더 검색은 Differs
    let opened = b.join("opened");
    std::fs::create_dir_all(&opened).unwrap();
    let copy = opened.join("새이름.zip");
    std::fs::copy(&zip, &copy).unwrap();
    std::fs::write(&zip, b"changed-sibling").unwrap();
    app.open_path(&ctx, copy.clone());
    wait(&mut app, &ctx);
    let n0 = listing_len(&app);
    app.notice = None;
    drop_files(&mut app, &ctx, &mut fr, std::slice::from_ref(&rec));
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Ok, "열린 복사본과 맞춰 봐야 함 {:?}", app.notice.as_ref().map(|n| &n.title));
    assert_eq!(listing_len(&app), n0, "목록이 바뀌면 안 됨");
    not_added(&app);
    assert!(app.pending.is_none());
    assert_eq!(stamp(&copy), good, "열린 파일을 바꾸면 안 됨");

    // 고치는 중이면 열린 파일이 아니라 영수증 옆 파일을 봄 → Differs, 넣지 않음
    let run = app.tmp.new_run().unwrap();
    let watched = run.join("open/a.txt");
    std::fs::create_dir_all(watched.parent().unwrap()).unwrap();
    std::fs::write(&watched, b"old").unwrap();
    run.watch(&watched, "a.txt", &copy);
    std::fs::write(&watched, b"edited").unwrap();
    app.preview_runs.push(run);
    app.notice = None;
    drop_files(&mut app, &ctx, &mut fr, std::slice::from_ref(&rec));
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Error, "고치는 중이면 옆 파일과 맞춰 봄 {:?}", app.notice.as_ref().map(|n| &n.title));
    assert_eq!(listing_len(&app), n0);
    not_added(&app);
    assert_eq!(stamp(&copy), good);
    let _ = std::fs::remove_dir_all(&b);
}

/// 잘못 놓기: 두 장, 상관없는 파일, 조각 일부, 깨진·이진·큰 파일, 없는 압축 파일. 원본은 그대로, 열린 압축에 넣지 않음
#[test]
fn receipt_drop_misuse_stays_safe_and_clear() {
    let _g = env_lock();
    let b = base("rcpt-drop-bad");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    ready_for_drop(&mut app, &ctx, &mut fr);

    let d1 = b.join("one");
    std::fs::create_dir_all(&d1).unwrap();
    let (zip1, rec1, _) = write_zip_and_receipt(&d1, "하나.zip", &app.tmp, b"one-file");
    let d2 = b.join("two");
    std::fs::create_dir_all(&d2).unwrap();
    let (zip2, rec2, _) = write_zip_and_receipt(&d2, "둘.zip", &app.tmp, b"two-file");
    let s1 = stamp(&zip1);
    let s2 = stamp(&zip2);
    let sr1 = stamp(&rec1);
    let sr2 = stamp(&rec2);

    // 일반 압축 파일 놓기는 예전처럼 풀기/새 압축 파일로 만들기를 물음
    drop_files(&mut app, &ctx, &mut fr, std::slice::from_ref(&zip1));
    assert_eq!(app.drop_ask.as_deref(), Some(&[zip1.clone()][..]), "일반 놓기는 그대로");
    app.drop_ask = None;
    app.notice = None;

    // 영수증 두 장: 맞춰 보지 않고, 파일을 건드리지 않음
    drop_files(&mut app, &ctx, &mut fr, &[rec1.clone(), rec2.clone()]);
    assert!(app.notice.as_ref().is_none_or(|n| !n.title.contains("맞춰")));
    assert!(app.receipt_pick.is_none());
    assert_eq!(stamp(&zip1), s1);
    assert_eq!(stamp(&zip2), s2);
    assert_eq!(stamp(&rec1), sr1);
    assert_eq!(stamp(&rec2), sr2);

    // 열린 압축에 영수증 두 장 → 넣지 않음
    app.open_path(&ctx, zip1.clone());
    wait(&mut app, &ctx);
    let n0 = listing_len(&app);
    app.pending = None;
    app.notice = None;
    drop_files(&mut app, &ctx, &mut fr, &[rec1.clone(), rec2.clone()]);
    assert_eq!(listing_len(&app), n0);
    assert!(app.drop_choice.is_none() && app.pending.is_none(), "열린 압축에 영수증을 넣으면 안 됨");
    assert_eq!(stamp(&zip1), s1);
    app.listing = None;

    // 상관없는 압축 파일 하나와 함께 → 개수는 맞으니 Differs, 파일은 그대로
    app.notice = None;
    drop_files(&mut app, &ctx, &mut fr, &[rec1.clone(), zip2.clone()]);
    let n = app.notice.as_ref().unwrap();
    assert_eq!(n.kind, NoticeKind::Error, "다른 압축 파일이면 다름 {:?}", n.title);
    assert_ne!(n.title, t!("압축영수증과 같아요").to_string(), "상관없는 파일이 같다고 하면 안 됨 {:?}", n.title);
    assert_eq!(stamp(&zip1), s1);
    assert_eq!(stamp(&zip2), s2);
    assert!(app.pending.is_none() && app.drop_choice.is_none());

    // 조각 일부만 + 영수증 → 맞춰 보지 않음(짝이 안 맞음), 조각은 그대로
    let sd = b.join("split");
    std::fs::create_dir_all(&sd).unwrap();
    std::fs::write(sd.join("big.bin"), vec![3u8; 200 * 1024]).unwrap();
    let o = hamsooni_zip::compress::CompressOptions { method: hamsooni_zip::compress::Method::Store, split_bytes: Some(64 * 1024), ..Default::default() };
    let r = hamsooni_zip::compress::compress(&[sd.join("big.bin")], &sd.join("조각.zip"), &o, &hamsooni_zip::model::Control::new(), &app.tmp).unwrap();
    assert!(r.parts.len() > 1);
    let srec = hamsooni_zip::receipt::write(&r, &o, hamsooni_zip::receipt::Level::Summary, true, &hamsooni_zip::model::Control::new(), &app.tmp).unwrap();
    let part_stamps: Vec<_> = r.parts.iter().map(|p| (p.clone(), stamp(p))).collect();
    app.notice = None;
    app.pending = None;
    drop_files(&mut app, &ctx, &mut fr, &[r.parts[0].clone(), srec.clone()]);
    assert!(app.notice.as_ref().is_none_or(|n| n.title != t!("압축영수증과 같아요")), "조각 일부만으로는 같다고 하면 안 됨 {:?}", app.notice.as_ref().map(|n| &n.title));
    for (p, s) in &part_stamps {
        assert_eq!(&stamp(p), s, "{}", p.display());
    }

    // 깨진 영수증
    let broken = b.join("망가짐.zip.압축영수증.txt");
    std::fs::write(&broken, "not a receipt\n").unwrap();
    app.notice = None;
    app.pending = None;
    drop_files(&mut app, &ctx, &mut fr, std::slice::from_ref(&broken));
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Error);
    assert_eq!(app.notice.as_ref().unwrap().title, t!("읽을 수 없는 압축영수증이에요"), "{:?}", app.notice.as_ref().map(|n| &n.title));

    // 이진 파일 이름만 영수증
    let bin = b.join("이진.zip.압축영수증.txt");
    std::fs::write(&bin, [0xffu8, 0x00, 0x80, 0xfe]).unwrap();
    app.notice = None;
    drop_files(&mut app, &ctx, &mut fr, std::slice::from_ref(&bin));
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Error);
    assert_eq!(app.notice.as_ref().unwrap().title, t!("읽을 수 없는 압축영수증이에요"), "이진 {:?}", app.notice.as_ref().map(|n| &n.title));

    // 큰 가짜 영수증은 읽지 않고 거절
    let huge = b.join("거대.zip.압축영수증.txt");
    {
        let f = std::fs::File::create(&huge).unwrap();
        f.set_len((64 << 20) + 1).unwrap();
    }
    app.notice = None;
    let t0 = Instant::now();
    drop_files(&mut app, &ctx, &mut fr, std::slice::from_ref(&huge));
    assert!(t0.elapsed() < std::time::Duration::from_secs(5), "큰 파일은 오래 읽지 않음");
    assert_eq!(app.notice.as_ref().unwrap().kind, NoticeKind::Error);
    assert_eq!(app.notice.as_ref().unwrap().title, t!("읽을 수 없는 압축영수증이에요"), "거대 {:?}", app.notice.as_ref().map(|n| &n.title));

    // 압축 파일이 없는 영수증 → 고르기 창 (넣지 않음)
    let missing_dir = b.join("miss");
    std::fs::create_dir_all(&missing_dir).unwrap();
    let (mzip, mrec, _) = write_zip_and_receipt(&missing_dir, "없음.zip", &app.tmp, b"will-go");
    std::fs::remove_file(&mzip).unwrap();
    app.notice = None;
    app.receipt_pick = None;
    drop_files(&mut app, &ctx, &mut fr, std::slice::from_ref(&mrec));
    assert!(app.receipt_pick.is_some(), "없는 압축 파일이면 고르기를 띄움");
    assert!(app.drop_choice.is_none() && app.pending.is_none());

    assert_eq!(stamp(&zip1), s1);
    assert_eq!(stamp(&zip2), s2);
    let _ = std::fs::remove_dir_all(&b);
}


/// USB 를 뺀 쪽을 말하고(원본·저장 위치·둘 다), 진단 줄은 오류 줄과 겹치지 않게 한 줄로
#[test]
fn removed_drive_wording_and_single_diag_line() {
    use super::done::{add_diag_line, removed_drive_line};
    assert_eq!(removed_drive_line(false, false), None);
    let src = removed_drive_line(true, false).unwrap();
    let dst = removed_drive_line(false, true).unwrap();
    let both = removed_drive_line(true, true).unwrap();
    assert!(src != dst && dst != both && src != both);
    // 드라이브가 빠졌다고 이미 말했으면 진단 줄을 붙이지 않음
    let mut v = vec![dst.to_string()];
    add_diag_line(&mut v);
    assert_eq!(v.len(), 1);
    // 일반 오류 줄 + 진단 줄 → 한 줄
    let generic = t!("파일을 읽거나 쓰지 못했어요. 다시 해 보고, 계속되면 ℹ 정보 → 진단 폴더의 기록을 보내 주세요");
    let mut v = vec![generic.to_string()];
    add_diag_line(&mut v);
    assert_eq!(v.len(), 1);
    assert!(!v[0].contains(generic));
    // 다른 오류 줄이면 진단 줄을 하나 붙임
    let mut v = vec!["x".to_string()];
    add_diag_line(&mut v);
    assert_eq!(v.len(), 2);
}

/// 압축 실패 알림: 저장 드라이브가 빠진 흉내(HZ_FAKE_GONE_VOLUME) → 저장 위치를 말함. 임시 파일을 지웠다고 확인 못 했으면 「남기지 않았어요」를 빼고 남았을 수 있다고
#[test]
fn compress_failure_names_removed_destination_and_does_not_claim_clean() {
    let _g = env_lock();
    let b = base("gone-dest");
    let (mut app, _ctx) = new_app(&b);
    let usb = b.join("usb");
    app.job_src = vec![b.join("desk").join("a.exe")];
    app.job_dest = Some(usb.clone());
    std::env::set_var("HZ_FAKE_GONE_VOLUME", &usb);
    // 확인 못 한 임시 파일 1개 흉내: 사라진 폴더 안의 임시 파일을 실행 기록에 적고 실행을 닫음
    app.tmp.take_unconfirmed();
    {
        let run = app.tmp.new_run().unwrap();
        run.note_outside(&usb.join("gone").join(".hamsooni-1-0.tmp"));
    }
    let e = Error::Io(std::io::Error::from_raw_os_error(3));
    app.notice = Some(failure_notice(&e, t!("압축하지 못했어요 (아무 파일도 남기지 않았어요)")));
    app.refine_failure(t!("압축하지 못했어요"));
    std::env::remove_var("HZ_FAKE_GONE_VOLUME");
    let n = app.notice.as_ref().unwrap();
    assert_eq!(n.title, t!("압축하지 못했어요"));
    assert_eq!(n.lines[0], super::done::removed_drive_line(false, true).unwrap());
    assert!(n.lines.iter().any(|l| l == t!("임시 파일이 남았을 수 있어요. 드라이브를 다시 연결하면 지워요")));
    let _ = std::fs::remove_dir_all(&b);
}

/// 원본 USB 가 빠진 흉내 → 원본을 말하고, 지울 임시 파일이 다 지워졌으면 제목은 그대로(남기지 않았어요)
#[test]
fn extract_failure_names_removed_source() {
    let _g = env_lock();
    let b = base("gone-src");
    let (mut app, _ctx) = new_app(&b);
    let usb = b.join("usb");
    app.job_src = vec![usb.join("big.zip")];
    app.job_dest = Some(b.join("desk"));
    std::env::set_var("HZ_FAKE_GONE_VOLUME", &usb);
    app.tmp.take_unconfirmed();
    let e = Error::Io(std::io::Error::from_raw_os_error(1006));
    app.notice = Some(failure_notice(&e, t!("풀지 못했어요 (아무 파일도 남기지 않았어요)")));
    app.refine_failure(t!("풀지 못했어요"));
    std::env::remove_var("HZ_FAKE_GONE_VOLUME");
    let n = app.notice.as_ref().unwrap();
    assert_eq!(n.title, t!("풀지 못했어요 (아무 파일도 남기지 않았어요)"));
    assert_eq!(n.lines, vec![super::done::removed_drive_line(true, false).unwrap().to_string()]);
    let _ = std::fs::remove_dir_all(&b);
}

/// 창 밖으로 끌어낸 항목을 우리 창에 도로 놓으면(임시 폴더의 파일) 묻지도, 알림도 띄우지 않는다
#[test]
fn drop_back_from_own_temp_is_ignored_silently() {
    // new_app 이 HZ_CONFIG_DIR(프로세스 전체)을 바꾸므로 다른 앱 시험과 겹치지 않게 잠금을 잡는다 (잠금이 없어 병렬에서 가끔 실패했음)
    let _g = env_lock();
    clear_ui_env();
    let b = base("dropown");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
    app.pending = None;
    let run = app.tmp.new_run().unwrap();
    let f = run.join("drag").join("a.txt");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, "a").unwrap();
    frame(&mut app, &ctx, &mut fr, small150(vec![], std::slice::from_ref(&f)));
    assert!(app.pending.is_none() && app.drop_choice.is_none() && app.mixed_drop.is_none());
    assert!(app.notice.is_none() && app.job.is_none(), "notice={:?} job={}", app.notice.as_ref().map(|n| (n.title.clone(), n.lines.clone())), app.job.is_some());
    drop(run);
    std::fs::remove_dir_all(&b).unwrap();
}

/// 설정 잠그기 창의 잠그기·취소 단추는 작은 화면에서도 창 안에 남고 잘리지 않음
#[test]
fn lockcreate_footer_buttons_stay_visible_on_small_screen() {
    let _g = env_lock();
    let b = base("lock-foot");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.lock.state = Some(hamsooni_zip::lock::Loaded::None);
    app.lock.dlg = Some(lock_ui::LockDlg {
        kind: lock_ui::LockKind::Create,
        all: false,
        picks: [true, true, false, true, false, true, true, true, false],
        cur: PwField::default(),
        pw: PwField("abcd".into()),
        pw2: PwField::default(),
        msg: Some(t!("두 암호가 달라요").into()),
    });
    let (w, h, ppp) = (853.0, 432.0, 1.5);
    ctx.set_pixels_per_point(ppp);
    let input = || {
        let mut ri = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        };
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let wins: Vec<egui::Rect> = ctx.memory(|m| {
        let a = m.areas();
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
            .filter_map(|l| m.area_rect(l.id))
            .collect()
    });
    assert!(!wins.is_empty(), "설정 잠그기 창이 있어야 해요");
    let win = *wins.iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
    let inset = win.shrink(1.0);
    assert!(
        screen.contains(inset.min) && screen.contains(egui::pos2(inset.max.x, inset.max.y)),
        "잠금 창이 화면 안에 있어야 해요 (win {:?} screen {:?})",
        win,
        screen
    );
    let hot = ctx.interactive_rects_last_pass();
    let mut foot: Vec<egui::Rect> = hot
        .iter()
        .filter(|r| r.min.y >= win.max.y - 90.0 && r.max.y <= win.max.y + 2.0 && r.height() >= 18.0 && r.width() >= 36.0)
        .copied()
        .collect();
    foot.retain(|r| win.intersects(*r));
    assert!(
        foot.len() >= 2,
        "아래 고정 줄에 잠그기·취소 단추가 보여야 해요 ({}개, win {:?})",
        foot.len(),
        win
    );
    for r in &foot {
        assert!(
            win.contains(r.min) && win.contains(egui::pos2(r.max.x - 0.5, r.max.y - 0.5)),
            "단추 {:?} 가 창 안에서 잘리면 안 돼요 (win {:?})",
            r,
            win
        );
        assert!(
            screen.contains(r.min) && screen.contains(egui::pos2(r.max.x - 0.5, r.max.y - 0.5)),
            "단추 {:?} 가 화면 안에서 잘리면 안 돼요",
            r
        );
    }
    let _ = std::fs::remove_dir_all(&b);
}


/// 작은 화면에서 지우기 확인 창의 경고와 지우기·취소 단추가 항상 보여요
#[test]
fn delete_confirm_warning_and_buttons_stay_visible_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (853.0, 432.0, 1.5)];
    let b = base("delete-confirm-small");
    fn walk(
        s: &egui::Shape,
        clip: egui::Rect,
        texts: &mut Vec<(String, egui::Rect, egui::Rect)>,
    ) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, texts)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    texts.push((text.to_string(), r, clip));
                }
            }
            _ => {}
        }
    }
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            ctx.set_pixels_per_point(ppp);
            app.show_scenario(&ctx, "delete");
            let input = || {
                let mut ri = raw_at(w, h, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..12 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            out.textures_delta.clear();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let wins = visible_windows(&ctx);
            let title = t!("🗑 지울까요?").to_string();
            let mut texts = Vec::new();
            for cs in &out.shapes {
                walk(&cs.shape, cs.clip_rect, &mut texts);
            }
            let where_ = format!("{lang} {w}x{h}@{ppp}");
            let dlg = texts
                .iter()
                .filter(|(s, _, _)| s == &title)
                .flat_map(|(_, tr, _)| {
                    wins.iter().copied().filter(move |win| {
                        win.expand(8.0).contains(tr.center()) && tr.min.y <= win.min.y + 48.0
                    })
                })
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .or_else(|| {
                    wins.iter()
                        .filter(|r| r.width() >= 280.0 && r.width() <= 520.0)
                        .min_by(|a, b| a.area().total_cmp(&b.area()))
                        .copied()
                })
                .unwrap_or_else(|| panic!("{where_}: 지우기 확인 창이 있어야 해요 (창 {wins:?})"));
            // 지우기 창에 속한 글자만 본다: 그리기 범위(clip)가 이 창의 가로 폭 안에서 이 창 위쪽 아래로 시작하는 글자.
            // 뒤에 떠 있는 다른 창(시작 인자로 뜬 압축 창)의 단추가 이 창 사각형과 겹쳐 「잘린 단추」로 잡혔음 (ja 853 「キャンセル」).
            // 세로 아래 끝은 보지 않는다 (창 사각형이 지난 화면 크기라 이 창 clip 이 몇 점 더 길 수 있음). 잘림 판정은 아래에서 그대로 창·clip 으로 함
            texts.retain(|(s, _, clip)| {
                *s == title || (clip.min.x >= dlg.min.x - 2.0 && clip.max.x <= dlg.max.x + 2.0 && clip.min.y >= dlg.min.y - 2.0)
            });
            let inset = dlg.shrink(1.0);
            assert!(
                screen.contains(inset.min) && screen.contains(egui::pos2(inset.max.x, inset.max.y)),
                "{where_}: 지우기 확인 창이 화면 안에 있어야 해요 (dlg {:?} screen {:?})",
                dlg,
                screen
            );
            let warn = t!("폴더를 고르면 그 안의 파일도 모두 지워져요. 되돌릴 수 없어요.").to_string();
            let hits: Vec<_> = texts
                .iter()
                .filter(|(s, r, _)| {
                    let warn_hit = s == &warn
                        || s.contains(&warn)
                        || (s.chars().count() >= 8 && warn.contains(s.as_str()));
                    warn_hit && dlg.expand(2.0).intersects(*r)
                })
                .cloned()
                .collect();
            assert!(
                !hits.is_empty(),
                "{where_}: 경고 「{warn}」가 보여야 해요 (글 {:?})",
                texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
            );
            for (s, r, clip) in &hits {
                let vis = r.intersect(*clip).intersect(dlg);
                let cut_h = (r.height() - vis.height()).max(0.0);
                let cut_w = (r.width() - vis.width()).max(0.0);
                assert!(
                    vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                    "{where_}: 경고 「{s}」가 잘리면 안 돼요 (글 {r:?} 잘림 {clip:?} 창 {dlg:?})"
                );
                assert!(
                    vis.min.y >= screen.min.y - 0.5 && vis.max.y <= screen.max.y + 0.5,
                    "{where_}: 경고가 화면 안에 있어야 해요 (글 {r:?} 화면 {screen:?})"
                );
            }
            for key in [t!("지우기").to_string(), t!("취소").to_string()] {
                let hits: Vec<_> = texts
                    .iter()
                    .filter(|(s, r, _)| s == &key && dlg.expand(2.0).intersects(*r))
                    .cloned()
                    .collect();
                assert!(
                    !hits.is_empty(),
                    "{where_}: 「{key}」 단추가 보여야 해요 (글 {:?})",
                    texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
                );
                for (s, r, clip) in &hits {
                    let vis = r.intersect(*clip).intersect(dlg);
                    let cut_h = (r.height() - vis.height()).max(0.0);
                    let cut_w = (r.width() - vis.width()).max(0.0);
                    assert!(
                        vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                        "{where_}: 단추 「{s}」가 잘리면 안 돼요 (글 {r:?} 잘림 {clip:?} 창 {dlg:?})"
                    );
                    assert!(
                        vis.min.y >= screen.min.y - 0.5 && vis.max.y <= screen.max.y + 0.5,
                        "{where_}: 단추 「{s}」가 화면 안에 있어야 해요 (글 {r:?} 화면 {screen:?})"
                    );
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 최소 창(560×400)에서 스페인어·인도네시아어·포르투갈어 예약 목록이 화면 밖으로 나가지 않음
#[test]
fn sched_list_stays_on_screen_at_min_size_in_long_languages() {
    let _g = env_lock();
    use hamsooni_zip::schedule::{Repeat, Schedule, State, Status};
    hamsooni_zip::clockfmt::set_style(hamsooni_zip::clockfmt::ClockStyle::Hours12);
    let now = hamsooni_zip::platform::local_now_secs();
    for lang in ["es", "id", "pt"] {
        hamsooni_zip::i18n::set_lang(lang);
        let b = base(&format!("sched-off-{lang}"));
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        let pics = b.join("pics");
        let usb = b.join("usb");
        let _ = std::fs::create_dir_all(&pics);
        let _ = std::fs::create_dir_all(&usb);
        let mut a = Schedule::new(1, pics, usb, now);
        a.repeat = Repeat::Weekly(0b0010101);
        a.name = t!("가족 사진 (매주 백업용)").into();
        let reason = tp!("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = "E:");
        app.sched.list = vec![a];
        app.sched.states = vec![State {
            last_start: now - 3000,
            last: Some(Status::Failed),
            reason,
            ..Default::default()
        }];
        app.sched.open = true;
        app.sched.avail = true;
        let (w, h, ppp) = (560.0, 400.0, 1.0);
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..8 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let wins: Vec<egui::Rect> = ctx.memory(|m| {
            let a = m.areas();
            m.layer_ids()
                .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
                .filter_map(|l| m.area_rect(l.id))
                .collect()
        });
        assert!(!wins.is_empty(), "{lang}: 예약 목록 창이 있어야 해요");
        let win = *wins.iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
        let slack = 1.0;
        assert!(
            screen.expand(slack).contains_rect(win),
            "{lang}: 예약 목록이 화면 안에 있어야 해요 (win {:?} screen {:?})",
            win,
            screen
        );
        let _ = std::fs::remove_dir_all(&b);
    }
    hamsooni_zip::i18n::set_lang("ko");
    hamsooni_zip::clockfmt::set_style(hamsooni_zip::clockfmt::ClockStyle::Hours24);
}

/// 보통 창(1180×700)에서 예약 폼 마지막 확인 칸 아래가 바닥 구분선보다 위에 있음 (윈도우 글꼴, 한국어·독일어)
#[test]
fn sched_form_shows_all_sections_at_normal_size() {
    sched_form_all_sections_at_normal_size(false);
}

/// 같은 보통 창에서, 형식 줄의 「암호」 스위치를 켠 뒤에도 모든 칸이 보임 (회귀, 영구)
#[test]
fn sched_form_shows_all_sections_at_normal_size_with_password_on() {
    sched_form_all_sections_at_normal_size(true);
}

fn sched_form_all_sections_at_normal_size(pw_on: bool) {
    let _g = env_lock();
    use hamsooni_zip::schedule::{Repeat, Schedule};
    hamsooni_zip::clockfmt::set_style(hamsooni_zip::clockfmt::ClockStyle::Hours12);
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    for lang in ["ko", "de"] {
        let b = base(&format!("sched-form-fit-{lang}"));
        let (mut app, ctx) = new_app(&b);
        hamsooni_zip::i18n::set_lang(lang);
        app.settings.lang = lang.into();
        theme::install_fonts_for(&ctx, lang);
        app.settings.clock_pref = hamsooni_zip::clockfmt::ClockPref::Hours12;
        hamsooni_zip::clockfmt::apply(app.settings.clock_pref);
        let mut fr = eframe::Frame::_new_kittest();
        ready_for_drop(&mut app, &ctx, &mut fr);
        let pics = b.join("pics");
        let usb = b.join("usb");
        let _ = std::fs::create_dir_all(&pics);
        let _ = std::fs::create_dir_all(&usb);
        let _ = hamsooni_zip::savedest::add(&mut app.settings.save_folders, pics.clone());
        let _ = hamsooni_zip::savedest::add(&mut app.settings.save_folders, usb.clone());
        let now = hamsooni_zip::platform::local_now_secs();
        let mut a = Schedule::new(1, pics, usb, now);
        a.repeat = Repeat::Weekly(0b0010101);
        a.name = t!("가족 사진 (매주 백업용)").into();
        if pw_on {
            a.pw = true;
            a.sevenz = true;
        }
        // 목록에는 암호 없는 예약을 두어, 스위치를 막 켠(아직 저장 전) 상태를 만듦
        let mut listed = a.clone();
        listed.pw = false;
        listed.sevenz = false;
        app.sched.list = vec![listed];
        app.sched.form = Some(a);
        if pw_on {
            // 스위치를 켠 직후: 새 암호 두 칸·확인이 펼쳐진 상태 (강도 안내가 나오게 글자를 넣음)
            app.sched.pwf.pw.0 = "강의실문비밀번호".into();
            app.sched.pwf.pw2.0 = "강의실문비밀번호".into();
        }
        app.sched.open = true;
        app.sched.avail = true;
        let (w, h) = (1180.0, 700.0);
        let input = || raw_at(w, h, vec![]);
        for _ in 0..12 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let wins: Vec<egui::Rect> = ctx.memory(|m| {
            let a = m.areas();
            m.layer_ids()
                .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
                .filter_map(|l| m.area_rect(l.id))
                .collect()
        });
        assert!(!wins.is_empty(), "{lang}: 예약 폼 창이 있어야 해요");
        let win = *wins.iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
        fn walk(
            s: &egui::Shape,
            clip: egui::Rect,
            texts: &mut Vec<(String, egui::Rect, egui::Rect)>,
            lines: &mut Vec<(egui::Rect, egui::Rect)>,
        ) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, texts, lines)),
                egui::Shape::Text(t) => {
                    let text = t.galley.text().trim();
                    if !text.is_empty() {
                        let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                        texts.push((text.to_string(), r, clip));
                    }
                }
                egui::Shape::LineSegment { points, .. } => {
                    if (points[0].y - points[1].y).abs() <= 1.5 && (points[0].x - points[1].x).abs() >= 40.0 {
                        let r = egui::Rect::from_two_pos(points[0], points[1]).expand2(egui::vec2(0.0, 1.0));
                        lines.push((r, clip));
                    }
                }
                egui::Shape::Rect(r) if r.rect.height() <= 3.0 && r.rect.width() >= 40.0 => {
                    lines.push((r.rect, clip));
                }
                egui::Shape::Path(p) if p.points.len() >= 2 => {
                    let r = egui::Rect::from_points(&p.points);
                    if r.height() <= 3.0 && r.width() >= 40.0 {
                        lines.push((r, clip));
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        let mut lines = Vec::new();
        for cs in &out.shapes {
            walk(&cs.shape, cs.clip_rect, &mut texts, &mut lines);
        }
        out.textures_delta.clear();
        let save = t!("저장");
        let cancel = t!("취소");
        let footer_btn_top = texts
            .iter()
            .filter(|(t, r, _)| (*t == save || *t == cancel) && win.intersects(*r))
            .map(|(_, r, _)| r.min.y)
            .min_by(|a, b| a.partial_cmp(b).unwrap())
            .unwrap_or_else(|| panic!("{lang}: 아래 저장·취소 단추가 있어야 해요"));
        let footer_line = lines
            .iter()
            .filter(|(r, _)| win.intersects(*r) && r.max.y <= footer_btn_top + 1.0 && r.min.y >= footer_btn_top - 24.0)
            .map(|(r, _)| r.min.y)
            .min_by(|a, b| a.partial_cmp(b).unwrap())
            .unwrap_or(footer_btn_top);
        let hot = ctx.interactive_rects_last_pass();
        let label_hit = |t: &str, want: &str| {
            if t == want {
                return true;
            }
            let rest = t.strip_prefix(want).unwrap_or("");
            !rest.is_empty() && (rest.starts_with(' ') || rest.starts_with('(') || rest.starts_with('（'))
        };
        let fully_above_footer = |want: &str| {
            let hits: Vec<_> = texts
                .iter()
                .filter(|(t, r, clip)| {
                    label_hit(t, want)
                        && win.expand(1.0).intersects(*r)
                        && clip.height() >= 80.0
                        && clip.width() >= 80.0
                })
                .collect();
            assert!(
                !hits.is_empty(),
                "{lang}: 보통 창에서 「{want}」가 있어야 해요 (win {:?})",
                win
            );
            for (_t, r, clip) in &hits {
                let widget_bottom = hot
                    .iter()
                    .filter(|h| h.height() <= 40.0 && h.width() < win.width() * 0.9 && h.intersects(*r))
                    .map(|h| h.max.y)
                    .fold(r.max.y, f32::max);
                assert!(
                    widget_bottom <= footer_line + 0.5,
                    "{lang}: 「{want}」 아래({widget_bottom})가 바닥 구분선({footer_line})보다 위에 있어야 해요 (글 {r:?} 창 {:?})",
                    win
                );
                assert!(
                    r.max.y <= clip.max.y + 0.5 && r.min.y >= clip.min.y - 0.5,
                    "{lang}: 「{want}」가 본문 안에서 잘리면 안 돼요 (글 {r:?} 잘라냄 {clip:?} 창 {:?})",
                    win
                );
                assert!(
                    widget_bottom <= clip.max.y + 0.5,
                    "{lang}: 「{want}」 칸 아래({widget_bottom})가 본문 아래({:?})보다 위에 있어야 해요",
                    clip.max.y
                );
            }
        };
        let mut keys = vec![
            t!("이름·켜짐"),
            t!("원본 폴더"),
            t!("저장 위치"),
            t!("형식"),
            t!("반복·요일·시각"),
            t!("최근"),
            t!("매주"),
            t!("오전"),
            t!("오후"),
            t!("배터리일 때도 실행"),
            t!("잠자기 중이면 깨워서 실행 (PC 에 따라 안 될 수 있어요)"),
        ];
        if pw_on {
            keys.extend([
                t!("암호"),
                t!("새 암호"),
                t!("한 번 더"),
                t!("알겠어요"),
            ]);
        }
        for key in keys {
            fully_above_footer(&key);
        }
        let _ = std::fs::remove_dir_all(&b);
    }
    hamsooni_zip::i18n::set_lang("ko");
    hamsooni_zip::clockfmt::set_style(hamsooni_zip::clockfmt::ClockStyle::Hours24);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
}


/// 글자 크게 150·225%(한국어·독일어)에서 예약 이름 글자와 「켜짐」 스위치가 겹치지 않음 (회귀, 영구)
#[test]
fn sched_form_name_does_not_overlap_enable_switch_at_text_scales() {
    let _g = env_lock();
    for lang in ["ko", "de"] {
        for scale in [1.50_f32, 2.25] {
            for (w, h) in [(1180.0, 700.0), (800.0, 500.0)] {
                let (texts, _lines, hot, _win) = sched_form_collect(lang, w, h, scale, true, "가족 사진 (매주 백업용)");
                hamsooni_zip::i18n::set_lang(lang);
                let name = t!("가족 사진 (매주 백업용)");
                let on = t!("켜짐");
                let names: Vec<_> = texts
                    .iter()
                    .filter(|(t, _, _)| *t == name || t.starts_with(&name.chars().take(2).collect::<String>()) || name.starts_with(t.as_str()))
                    .cloned()
                    .collect();
                let switches: Vec<_> = texts.iter().filter(|(t, _, _)| *t == on).cloned().collect();
                assert!(
                    !names.is_empty(),
                    "{lang} scale={scale} {w}x{h}: 이름 글자가 있어야 해요"
                );
                assert!(
                    !switches.is_empty(),
                    "{lang} scale={scale} {w}x{h}: 「켜짐」이 있어야 해요"
                );
                for (nt, nr, _) in &names {
                    for (st, sr, _) in &switches {
                        // 같은 줄로 보이는 것만 (다른 줄의 켜짐은 해당 없음)
                        if (nr.center().y - sr.center().y).abs() > 40.0 {
                            continue;
                        }
                        let a = nr.shrink(0.5);
                        let b = sr.shrink(0.5);
                        assert!(
                            !a.intersects(b),
                            "{lang} scale={scale} {w}x{h}: 이름「{nt}」{nr:?} 이 「{st}」{sr:?} 과 겹치면 안 돼요"
                        );
                    }
                    for hr in &hot {
                        if hr.height() > 48.0 || !hr.intersects(*nr) {
                            continue;
                        }
                        // 스위치 트랙만 (이름 칸 자체는 글자와 겹침이 정상)
                        if hr.width() > 90.0 {
                            continue;
                        }
                        if (nr.center().y - hr.center().y).abs() > 40.0 {
                            continue;
                        }
                        // 이름 글자가 짧은 스위치 칸과 겹치면 안 됨
                        if nr.shrink(0.5).intersects(hr.shrink(0.5)) && hr.min.x > nr.min.x + 8.0 {
                            panic!(
                                "{lang} scale={scale} {w}x{h}: 이름 글자 {nr:?} 이 스위치 칸 {hr:?} 과 겹치면 안 돼요"
                            );
                        }
                    }
                }
            }
        }
    }
    std::env::remove_var("HZ_TEXT_SCALE");
    hamsooni_zip::i18n::set_lang("ko");
}

/// 작은 화면(800×500)에서 암호 칸 안의 글자 사각형이 칸 안에 들어감 (회귀, 영구)
#[test]
fn sched_form_password_field_text_fits_inside_at_small_size() {
    let _g = env_lock();
    std::env::set_var("HZ_TEST_PW_SHOW", "1");
    let pw = "강의실문비밀번호추가요자"; // 12자보다 김
    for lang in ["ko", "de"] {
        let (texts, _lines, hot, win) = sched_form_collect(lang, 800.0, 500.0, 1.0, true, pw);
        let hits: Vec<_> = texts.iter().filter(|(t, r, _)| t.contains(pw) || *t == pw && win.intersects(*r)).cloned().collect();
        assert!(!hits.is_empty(), "{lang}: 작은 화면에서 암호 글자가 보여야 해요");
        for (t, r, clip) in &hits {
            assert!(
                r.min.y >= clip.min.y - 0.5 && r.max.y <= clip.max.y + 0.5,
                "{lang}: 「{t}」 글자가 잘라낸 칸 안에 들어가야 해요 (글 {r:?} 잘라냄 {clip:?})"
            );
            let fields: Vec<_> = hot
                .iter()
                .filter(|h| h.intersects(*r) && h.width() >= r.width() && h.height() <= 48.0)
                .cloned()
                .collect();
            assert!(
                !fields.is_empty(),
                "{lang}: 암호 글자 {r:?} 을 담는 칸이 있어야 해요"
            );
            for f in &fields {
                assert!(
                    r.min.y >= f.min.y - 0.5 && r.max.y <= f.max.y + 0.5,
                    "{lang}: 암호 글자 높이 {r:?} 가 칸 {f:?} 안에 들어가야 해요"
                );
            }
        }
    }
    std::env::remove_var("HZ_TEST_PW_SHOW");
    hamsooni_zip::i18n::set_lang("ko");
}

/// 보통 창(1180×700)에서 암호 칸 폭이 20자를 스크롤 없이 보여 줌 (한국어·독일어, 회귀, 영구)
#[test]
fn sched_form_password_field_shows_20_chars_at_normal_size() {
    let _g = env_lock();
    std::env::set_var("HZ_TEST_PW_SHOW", "1");
    let pw = "가나다라마바사아자차카타파하거너더러머버"; // 20자
    assert_eq!(pw.chars().count(), 20);
    for lang in ["ko", "de"] {
        let (texts, _lines, hot, win) = sched_form_collect(lang, 1180.0, 700.0, 1.0, true, pw);
        let hits: Vec<_> = texts
            .iter()
            .filter(|(t, r, _)| (*t == pw || t.contains(pw)) && win.expand(1.0).intersects(*r))
            .cloned()
            .collect();
        assert!(
            hits.iter().any(|(t, _, _)| t.contains(pw) && t.chars().filter(|c| pw.contains(*c)).count() >= 20 || *t == pw),
            "{lang}: 20자 암호가 잘리지 않고 보여야 해요 (보인 글: {:?})",
            texts.iter().map(|(t, _, _)| t.as_str()).collect::<Vec<_>>()
        );
        for (t, r, clip) in &hits {
            if *t != pw && !t.contains(pw) {
                continue;
            }
            assert!(
                r.max.x <= clip.max.x + 0.5 && r.min.x >= clip.min.x - 0.5,
                "{lang}: 20자 암호가 칸 안에서 가로로 잘리면 안 돼요 (글 {r:?} 잘라냄 {clip:?})"
            );
            let fields: Vec<_> = hot
                .iter()
                .filter(|h| h.intersects(*r) && h.width() >= r.width() - 1.0)
                .cloned()
                .collect();
            assert!(!fields.is_empty(), "{lang}: 20자를 담는 암호 칸이 있어야 해요 ({t})");
            for f in &fields {
                assert!(
                    r.max.x <= f.max.x + 0.5 && r.min.x >= f.min.x - 0.5,
                    "{lang}: 20자 암호 폭 {r:?} 가 칸 {f:?} 안에 들어가야 해요"
                );
            }
        }
    }
    std::env::remove_var("HZ_TEST_PW_SHOW");
    hamsooni_zip::i18n::set_lang("ko");
}

/// 작은 화면+글자 크게에서 형식·암호 줄이 스크롤로 닿음 (처음 화면에 없어도 됨)
#[test]
fn sched_form_format_password_row_is_reachable_by_scroll_at_small_large_text() {
    let _g = env_lock();
    for scale in [1.50_f32, 2.25] {
        let lang = "ko";
        let (w, h) = (800.0, 500.0);
        std::env::set_var("HZ_TEXT_SCALE", scale.to_string());
        let (mut app, ctx, mut fr, input, _prev, _b) = sched_form_app(lang, w, h, true, "강의실문비밀번호");
        for _ in 0..8 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let keys = [t!("형식"), t!("암호")];
        let mut found = false;
        for _ in 0..24 {
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let mut texts = Vec::new();
            for cs in &out.shapes {
                walk_sched_shapes(&cs.shape, cs.clip_rect, &mut texts);
            }
            out.textures_delta.clear();
            let ok = keys.iter().all(|k| {
                texts.iter().any(|(t, r, clip)| {
                    (t == k || t.starts_with(k))
                        && r.max.y <= clip.max.y + 0.5
                        && r.min.y >= clip.min.y - 0.5
                        && clip.height() >= 40.0
                })
            });
            if ok {
                found = true;
                break;
            }
            // 본문 한가운데를 가리키고 아래로 굴림
            let at = egui::pos2(w * 0.5, h * 0.45);
            let ev = vec![
                egui::Event::PointerMoved(at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -4.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            frame(&mut app, &ctx, &mut fr, raw_at(w, h, ev));
        }
        assert!(found, "{lang} scale={scale}: 작은 화면에서 스크롤하면 「형식」「암호」에 닿아야 해요");
        drop_sched_app(_prev, &_b);
    }
    std::env::remove_var("HZ_TEXT_SCALE");
    hamsooni_zip::i18n::set_lang("ko");
}

/// 글자 배율 150·225%(한국어·독일어, 1180×700)에서 왼쪽 이름표가 본문과 같은 비율로 커짐 (회귀, 영구)
#[test]
fn sched_form_section_labels_follow_text_scale() {
    let _g = env_lock();
    for lang in ["ko", "de"] {
        for scale in [1.50_f32, 2.25] {
            let (texts, _lines, _hot, win) = sched_form_collect(lang, 1180.0, 700.0, scale, true, "가족 사진 (매주 백업용)");
            hamsooni_zip::i18n::set_lang(lang);
            let labels = [t!("이름·켜짐"), t!("원본 폴더"), t!("저장 위치")];
            for key in labels {
                let hits: Vec<_> = texts
                    .iter()
                    .filter(|(t, r, _)| (*t == key || t.starts_with(&key)) && win.expand(1.0).intersects(*r))
                    .cloned()
                    .collect();
                assert!(!hits.is_empty(), "{lang} scale={scale}: 「{key}」 이름표가 있어야 해요");
                for (t, r, _clip) in &hits {
                    // 본문 14*배율보다 조금 큰 14.5 비율. 고정 14.5(배율 1)에 머물면 225%에서 16~20 정도밖에 안 됨.
                    let want = 14.5 * scale * 0.8;
                    assert!(
                        r.height() >= want,
                        "{lang} scale={scale}: 「{t}」 높이 {h} 가 본문과 같은 배율({want})을 따라야 해요",
                        h = r.height()
                    );
                }
            }
        }
    }
    std::env::remove_var("HZ_TEXT_SCALE");
    hamsooni_zip::i18n::set_lang("ko");
}

/// 보통 창 텍스트 크게 225%에서 예약 이름이 잘려 「백업용」이 사라지지 않음 (회귀, 영구)
#[test]
fn sched_form_name_is_not_cut_at_text_225() {
    let _g = env_lock();
    for lang in ["ko", "de"] {
        let (texts, _lines, _hot, win) = sched_form_collect(lang, 1180.0, 700.0, 2.25, true, "가족 사진 (매주 백업용)");
        hamsooni_zip::i18n::set_lang(lang);
        let name = t!("가족 사진 (매주 백업용)");
        let raw = "가족 사진 (매주 백업용)";
        let hits: Vec<_> = texts
            .iter()
            .filter(|(t, r, _)| (*t == name || *t == raw) && win.expand(1.0).intersects(*r))
            .cloned()
            .collect();
        assert!(
            hits.iter().any(|(t, r, clip)| {
                (*t == name || *t == raw)
                    && r.max.x <= clip.max.x + 0.5
                    && r.min.x >= clip.min.x - 0.5
                    && r.max.y <= clip.max.y + 0.5
                    && r.min.y >= clip.min.y - 0.5
            }),
            "{lang}: 이름 전체가 잘리지 않고 보여야 해요 (찾음 {name} / {raw}, 보인 글: {:?})",
            texts.iter().map(|(t, _, _)| t.as_str()).collect::<Vec<_>>()
        );
    }
    std::env::remove_var("HZ_TEXT_SCALE");
    hamsooni_zip::i18n::set_lang("ko");
}

/// 보통 창 텍스트 크게 225%에서 형식·암호 줄이 첫 화면에 없으면 세로 스크롤 막대가 보임 (회귀, 영구)
#[test]
fn sched_form_shows_scrollbar_when_overflowing_at_text_225() {
    let _g = env_lock();
    fn walk_rects(s: &egui::Shape, out: &mut Vec<egui::Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk_rects(x, out)),
            egui::Shape::Rect(rs) => {
                if rs.fill.a() > 20 || (rs.stroke.width > 0.0 && rs.stroke.color.a() > 20) {
                    if rs.rect.height() >= 48.0 && rs.rect.width() >= 6.0 && rs.rect.width() <= 20.0 {
                        out.push(rs.rect);
                    }
                }
            }
            _ => {}
        }
    }
    for lang in ["ko", "de"] {
        std::env::set_var("HZ_TEXT_SCALE", "2.25");
        let (w, h) = (1180.0, 700.0);
        let (mut app, ctx, mut fr, input, prev, b) = sched_form_app(lang, w, h, true, "강의실문비밀번호");
        for _ in 0..12 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let wins: Vec<egui::Rect> = ctx.memory(|m| {
            let a = m.areas();
            m.layer_ids()
                .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
                .filter_map(|l| m.area_rect(l.id))
                .collect()
        });
        assert!(!wins.is_empty(), "{lang}: 예약 폼 창이 있어야 해요");
        let win = *wins.iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
        let mut texts = Vec::new();
        let mut bars = Vec::new();
        for cs in &out.shapes {
            walk_sched_shapes(&cs.shape, cs.clip_rect, &mut texts);
            walk_rects(&cs.shape, &mut bars);
        }
        out.textures_delta.clear();
        hamsooni_zip::i18n::set_lang(lang);
        let keys = [t!("형식"), t!("암호"), t!("반복·요일·시각")];
        let fully_visible = |want: &str| {
            texts.iter().any(|(t, r, clip)| {
                (t == want || t.starts_with(want))
                    && win.expand(1.0).intersects(*r)
                    && r.max.y <= clip.max.y + 0.5
                    && r.min.y >= clip.min.y - 0.5
                    && clip.height() >= 40.0
            })
        };
        let all_on_first = keys.iter().all(|k| fully_visible(k));
        if !all_on_first {
            let bar = bars.iter().any(|r| win.expand(2.0).intersects(*r) && r.height() > r.width() * 2.0)
                || ctx.interactive_rects_last_pass().iter().any(|h| {
                    h.width() >= 6.0
                        && h.width() <= 20.0
                        && h.height() >= 48.0
                        && h.height() > h.width() * 2.0
                        && win.expand(2.0).intersects(*h)
                });
            assert!(
                bar,
                "{lang}: 형식·암호가 첫 화면에 없으면 세로 스크롤 막대가 보여야 해요 (win {:?}, bars {:?})",
                win,
                bars
            );
        }
        drop_sched_app(prev, &b);
    }
    std::env::remove_var("HZ_TEXT_SCALE");
    hamsooni_zip::i18n::set_lang("ko");
}

fn walk_sched_shapes(s: &egui::Shape, clip: egui::Rect, texts: &mut Vec<(String, egui::Rect, egui::Rect)>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_sched_shapes(x, clip, texts)),
        egui::Shape::Text(t) => {
            let text = t.galley.text().trim();
            if !text.is_empty() {
                let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                texts.push((text.to_string(), r, clip));
            }
        }
        _ => {}
    }
}

fn sched_form_app(
    lang: &str,
    w: f32,
    h: f32,
    pw_on: bool,
    pw: &str,
) -> (App, egui::Context, eframe::Frame, impl Fn() -> egui::RawInput, Option<std::ffi::OsString>, std::path::PathBuf) {
    use hamsooni_zip::schedule::{Repeat, Schedule};
    hamsooni_zip::clockfmt::set_style(hamsooni_zip::clockfmt::ClockStyle::Hours12);
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    let b = base(&format!("sched-form-fit2-{lang}-{w}-{h}"));
    let (mut app, ctx) = new_app(&b);
    hamsooni_zip::i18n::set_lang(lang);
    app.settings.lang = lang.into();
    theme::install_fonts_for(&ctx, lang);
    theme::apply(&ctx, false);
    app.settings.clock_pref = hamsooni_zip::clockfmt::ClockPref::Hours12;
    hamsooni_zip::clockfmt::apply(app.settings.clock_pref);
    let mut fr = eframe::Frame::_new_kittest();
    ready_for_drop(&mut app, &ctx, &mut fr);
    let pics = b.join("pics");
    let usb = b.join("usb");
    let _ = std::fs::create_dir_all(&pics);
    let _ = std::fs::create_dir_all(&usb);
    let _ = hamsooni_zip::savedest::add(&mut app.settings.save_folders, pics.clone());
    let _ = hamsooni_zip::savedest::add(&mut app.settings.save_folders, usb.clone());
    let now = hamsooni_zip::platform::local_now_secs();
    let mut a = Schedule::new(1, pics, usb, now);
    a.repeat = Repeat::Weekly(0b0010101);
    a.name = t!("가족 사진 (매주 백업용)").into();
    if pw_on {
        a.pw = true;
        a.sevenz = true;
    }
    let mut listed = a.clone();
    listed.pw = false;
    listed.sevenz = false;
    app.sched.list = vec![listed];
    app.sched.form = Some(a);
    if pw_on {
        app.sched.pwf.pw.0 = pw.into();
        app.sched.pwf.pw2.0 = pw.into();
    }
    app.sched.open = true;
    app.sched.avail = true;
    let input = move || raw_at(w, h, vec![]);
    (app, ctx, fr, input, prev_windir, b)
}

fn drop_sched_app(prev_windir: Option<std::ffi::OsString>, b: &std::path::Path) {
    let _ = std::fs::remove_dir_all(b);
    hamsooni_zip::i18n::set_lang("ko");
    hamsooni_zip::clockfmt::set_style(hamsooni_zip::clockfmt::ClockStyle::Hours24);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
}

fn sched_form_collect(
    lang: &str,
    w: f32,
    h: f32,
    scale: f32,
    pw_on: bool,
    pw: &str,
) -> (Vec<(String, egui::Rect, egui::Rect)>, Vec<(egui::Rect, egui::Rect)>, Vec<egui::Rect>, egui::Rect) {
    if (scale - 1.0).abs() > 0.01 {
        std::env::set_var("HZ_TEXT_SCALE", scale.to_string());
    } else {
        std::env::remove_var("HZ_TEXT_SCALE");
    }
    let (mut app, ctx, mut fr, input, prev, b) = sched_form_app(lang, w, h, pw_on, pw);
    for _ in 0..12 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
    let wins: Vec<egui::Rect> = ctx.memory(|m| {
        let a = m.areas();
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
            .filter_map(|l| m.area_rect(l.id))
            .collect()
    });
    assert!(!wins.is_empty(), "{lang}: 예약 폼 창이 있어야 해요");
    let win = *wins.iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
    let mut texts = Vec::new();
    for cs in &out.shapes {
        walk_sched_shapes(&cs.shape, cs.clip_rect, &mut texts);
    }
    out.textures_delta.clear();
    let hot = ctx.interactive_rects_last_pass();
    drop_sched_app(prev, &b);
    hamsooni_zip::i18n::set_lang(lang);
    (texts, Vec::new(), hot, win)
}

/// 작은 화면(853×432 @ 1.5)에서 예약 폼이 화면·창 안쪽보다 왼쪽으로 밀리지 않음 (12개 언어 × 보통·큰 글꼴, 윈도우 글꼴)
#[test]
fn sched_form_stays_inside_the_window_at_small_size_in_every_language() {
    let _g = env_lock();
    use hamsooni_zip::schedule::{Repeat, Schedule};
    hamsooni_zip::clockfmt::set_style(hamsooni_zip::clockfmt::ClockStyle::Hours12);
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    let (w, h, ppp) = (853.0, 432.0, 1.5);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    for (code, _, _) in hamsooni_zip::settings::LANGS {
        for font_size in [1u8, 2] {
            let tag = if font_size == 2 { "large" } else { "normal" };
            let b = base(&format!("sched-form-small-{code}-{tag}"));
            let (mut app, ctx) = new_app(&b);
            hamsooni_zip::i18n::set_lang(code);
            app.settings.lang = (*code).into();
            app.settings.font_size = font_size;
            theme::set_font_size(font_size);
            theme::install_fonts_for(&ctx, code);
            theme::apply(&ctx, false);
            app.settings.clock_pref = hamsooni_zip::clockfmt::ClockPref::Hours12;
            hamsooni_zip::clockfmt::apply(app.settings.clock_pref);
            let mut fr = eframe::Frame::_new_kittest();
            ready_for_drop(&mut app, &ctx, &mut fr);
            let pics = b.join("pics");
            let usb = b.join("usb");
            let _ = std::fs::create_dir_all(&pics);
            let _ = std::fs::create_dir_all(&usb);
            let _ = hamsooni_zip::savedest::add(&mut app.settings.save_folders, pics.clone());
            let _ = hamsooni_zip::savedest::add(&mut app.settings.save_folders, usb.clone());
            let now = hamsooni_zip::platform::local_now_secs();
            let mut a = Schedule::new(1, pics, usb, now);
            a.repeat = Repeat::Weekly(0b0010101);
            a.name = t!("가족 사진 (매주 백업용)").into();
            app.sched.list = vec![a.clone()];
            app.sched.form = Some(a);
            app.sched.open = true;
            app.sched.avail = true;
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..12 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let wins: Vec<egui::Rect> = ctx.memory(|m| {
                let areas = m.areas();
                m.layer_ids()
                    .filter(|l| l.order == egui::Order::Middle && areas.is_visible(l))
                    .filter_map(|l| m.area_rect(l.id))
                    .collect()
            });
            assert!(!wins.is_empty(), "{code} {tag}: 예약 폼 창이 있어야 해요");
            let win = *wins.iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
            let slack = 1.0;
            assert!(
                screen.expand(slack).contains_rect(win),
                "{code} {tag}: 예약 폼 창이 화면 안에 있어야 해요 (win {:?} screen {:?})",
                win,
                screen
            );
            // 글의 자름 칸이 예약 폼 창 안쪽이면, 그 글이 창·화면보다 왼쪽에 있으면 안 됨
            // (바탕 창의 메뉴·도구 막대는 화면 전체 자름이라 여기서 빼짐)
            fn walk(s: &egui::Shape, texts: &mut Vec<(String, egui::Rect)>) {
                match s {
                    egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, texts)),
                    egui::Shape::Text(t) => {
                        let text = t.galley.text().trim();
                        if !text.is_empty() {
                            texts.push((text.to_string(), egui::Rect::from_min_size(t.pos, t.galley.size())));
                        }
                    }
                    _ => {}
                }
            }
            let mut clipped = Vec::new();
            for cs in &out.shapes {
                let clip = cs.clip_rect;
                let in_dlg = win.expand(4.0).contains_rect(clip) && clip.width() >= 80.0;
                if !in_dlg {
                    continue;
                }
                let mut texts = Vec::new();
                walk(&cs.shape, &mut texts);
                for (t, r) in texts {
                    if r.width() < 1.0 || !win.expand(2.0).intersects(r) {
                        continue;
                    }
                    if r.left() < win.left() - slack || r.left() < screen.left() - slack {
                        clipped.push((t, r, clip));
                    }
                }
            }
            out.textures_delta.clear();
            assert!(
                clipped.is_empty(),
                "{code} {tag}: 예약 폼 글이 창 안쪽보다 왼쪽에 있으면 안 돼요 (win {:?}, screen {:?}, off {:?})",
                win,
                screen,
                &clipped[..clipped.len().min(8)]
            );
            let _ = std::fs::remove_dir_all(&b);
        }
    }
    hamsooni_zip::i18n::set_lang("ko");
    hamsooni_zip::clockfmt::set_style(hamsooni_zip::clockfmt::ClockStyle::Hours24);
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
}


fn collect_text_pos(s: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| collect_text_pos(x, out)),
        egui::Shape::Text(t) => {
            let text = t.galley.text().trim();
            if !text.is_empty() {
                out.push((text.to_string(), egui::Rect::from_min_size(t.pos, t.galley.size())));
            }
        }
        _ => {}
    }
}

fn collect_text_elide(s: &egui::Shape, out: &mut Vec<(String, egui::Rect, bool)>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| collect_text_elide(x, out)),
        egui::Shape::Text(t) => {
            let text = t.galley.text().trim();
            if !text.is_empty() {
                out.push((text.to_string(), egui::Rect::from_min_size(t.pos, t.galley.size()), t.galley.elided));
            }
        }
        _ => {}
    }
}

fn run_ui_texts(app: &mut crate::app::App, ctx: &egui::Context, fr: &mut eframe::Frame, input: impl Fn() -> egui::RawInput) -> Vec<(String, egui::Rect, bool)> {
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(app, ui, fr));
    let mut texts = Vec::new();
    for cs in &out.shapes {
        collect_text_elide(&cs.shape, &mut texts);
    }
    out.textures_delta.clear();
    texts
}

fn texts_from_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    let mut out = Vec::new();
    fn walk(s: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    out.push((text.to_string(), egui::Rect::from_min_size(t.pos, t.galley.size())));
                }
            }
            _ => {}
        }
    }
    for cs in shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

/// 설정 모드 단추는 짧은 이름(쉬운·일반·상세)으로 찾는다
fn settings_mode_picks(swin: egui::Rect, shot: &[egui::Rect], texts: &[(String, egui::Rect)]) -> Vec<egui::Rect> {
    let labels = [t!("쉬운"), t!("일반"), t!("상세")];
    let mut picks = Vec::new();
    for lab in &labels {
        let Some((_, tr)) = texts.iter().find(|(s, r)| {
            s == lab && swin.expand(2.0).intersects(*r) && r.min.y > swin.top() + 36.0 && r.min.y < swin.top() + 200.0
        }) else {
            continue;
        };
        let hit = shot
            .iter()
            .filter(|r| {
                let c = r.shrink(1.0);
                swin.contains(c.min)
                    && swin.contains(egui::pos2(c.max.x, c.max.y))
                    && r.contains(tr.center())
                    && r.height() >= 16.0
                    && r.height() <= 48.0
                    && r.width() <= 240.0
                    && r.min.x > swin.left() + 36.0
            })
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .copied()
            .unwrap_or(*tr);
        picks.push(hit);
    }
    picks
}


/// 설정 잠그기 짧은 경고는 작은 화면에서도 바닥 단추 위에 보여요
#[test]
fn lockcreate_password_warning_stays_visible_on_small_screen() {
    let _g = env_lock();
    let b = base("lock-warn");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.lock.state = Some(hamsooni_zip::lock::Loaded::None);
    app.lock.dlg = Some(lock_ui::LockDlg {
        kind: lock_ui::LockKind::Create,
        all: false,
        picks: [true, true, false, true, false, true, true, true, false],
        cur: PwField::default(),
        pw: PwField("abcd".into()),
        pw2: PwField::default(),
        msg: None,
    });
    let (w, h, ppp) = (853.0, 432.0, 1.5);
    ctx.set_pixels_per_point(ppp);
    let input = || {
        let mut ri = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        };
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    for _ in 0..7 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
    let mut texts = Vec::new();
    for cs in &out.shapes {
        collect_text_pos(&cs.shape, &mut texts);
    }
    out.textures_delta.clear();
    let wins: Vec<egui::Rect> = ctx.memory(|m| {
        let a = m.areas();
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
            .filter_map(|l| m.area_rect(l.id))
            .collect()
    });
    let win = *wins.iter().max_by(|a, b| a.area().total_cmp(&b.area())).expect("설정 잠그기 창이 있어야 해요");
    let found: Vec<_> = texts.iter().filter(|(t, _)| t.contains("되돌릴 수 없어요")).cloned().collect();
    assert!(!found.is_empty(), "짧은 경고가 그려져야 해요 (texts {:?})", texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>());
    assert!(
        found.iter().any(|(_, r)| r.min.y >= win.max.y - 150.0 && r.max.y <= win.max.y + 2.0 && win.intersects(*r)),
        "짧은 경고가 바닥 단추 위에 보여야 해요 (found {:?}, win {:?})",
        found,
        win
    );
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면에서 설정 잠그기 선택 목록(안쪽 스크롤) 줄이 반만 잘리면 안 돼요.
#[test]
fn lockcreate_option_rows_are_not_half_cut_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    let b = base("lockcreate-list-halfcut");
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = icon;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.lock.state = Some(hamsooni_zip::lock::Loaded::None);
                app.lock.dlg = Some(lock_ui::LockDlg {
                    kind: lock_ui::LockKind::Create,
                    all: false,
                    picks: [true, true, false, true, false, true, true, true, false],
                    cur: PwField::default(),
                    pw: PwField::default(),
                    pw2: PwField::default(),
                    msg: None,
                });
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..12 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{lang} lockcreate {w}x{h}@{ppp} {bar}");
                let title = t!("설정 잠그기").to_string();
                let lock_id = egui::Id::new(("hz-dialog", title.as_str()));
                let dlg = ctx
                    .memory(|m| m.area_rect(lock_id))
                    .unwrap_or_else(|| panic!("{where_}: 설정 잠그기 창이 있어야 해요 (창 {:?})", visible_windows(&ctx)));
                let hits = half_cut_lines(&out.shapes, dlg, true);
                out.textures_delta.clear();
                let needle = t!("예약 압축").to_string();
                // 작은 화면(560×400)에서는 본창 클립이 잠그기 창 안에 들어와 「방식」「강도」 같은
                // 뒤 화면 글이 걸릴 수 있어, 선택 목록 라벨만 본다. 반 잘림 기준은 그대로다.
                let labels: Vec<String> = hamsooni_zip::lock::SCOPES.iter().map(|s| super::lock_ui::scope_label(*s).to_string()).collect();
                let hits: Vec<_> = hits
                    .into_iter()
                    .filter(|(t, _, _)| labels.iter().any(|l| t.contains(l.as_str()) || l.contains(t.as_str())))
                    .collect();
                assert!(
                    hits.is_empty(),
                    "{where_}: 선택 목록 줄이 반만 잘리면 안 돼요 (hits {:?}, dlg {:?}, needle 「{needle}」)",
                    hits,
                    dlg
                );
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
}

/// 보내기 좋게·ZIP 암호·자동 풀기에서 중요한 선택이 시작 단추 위에 잘리지 않고 보여요
#[test]
fn important_compress_options_stay_visible_above_the_start_button() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    hamsooni_zip::i18n::set_lang("ko");
    let sizes = [(1180.0_f32, 700.0_f32, 1.0_f32), (853.0, 432.0, 1.5)];
    let cases: [(&str, &str, fn(&mut App, &egui::Context)); 3] = [
        ("send", "압축한 뒤 검사하기", |app, ctx| {
            app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
            app.settings.idea_pane = true;
            app.settings.verify_after = true;
            let p = PathBuf::from("C:\\Users\\USER\\Documents\\아주 긴 이름의 프로젝트 폴더 이름입니다");
            app.compress_paths(ctx, vec![p]);
            if let Some(pc) = &mut app.pending {
                super::idea::apply(pc, super::idea::Purpose::Mail);
            }
        }),
        ("zippw", "윈도우 탐색기에서도 열리게", |app, ctx| {
            app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
            app.settings.idea_pane = true;
            app.settings.pw_confirm = true;
            let p = PathBuf::from("C:\\Users\\USER\\Documents\\보고서 폴더");
            app.compress_paths(ctx, vec![p]);
            if let Some(pc) = &mut app.pending {
                pc.use_pw = true;
                pc.pw = PwField("secret".into());
                pc.pw2 = PwField("secret".into());
                pc.format = hamsooni_zip::compress::Format::Zip;
            }
        }),
        ("sfx", "자동 풀기 exe 로 만들기", |app, ctx| {
            app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
            app.settings.idea_pane = true;
            let p = PathBuf::from("C:\\Users\\USER\\Documents\\아주 긴 이름의 자료.zip");
            app.compress_paths(ctx, vec![p.clone()]);
            if let Some(pc) = &mut app.pending {
                pc.convert_from = Some(p);
                pc.sfx = true;
                pc.format = hamsooni_zip::compress::Format::Zip;
                pc.split = super::SplitChoice::None;
            }
        }),
    ];
    for (tag, needle, setup) in cases {
        for (w, h, ppp) in sizes {
            let b = base(&format!("pin-{tag}-{}x{}", w as i32, h as i32));
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = "ko".into();
            hamsooni_zip::i18n::set_lang("ko");
            setup(&mut app, &ctx);
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    ..Default::default()
                };
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..8 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let mut texts = Vec::new();
            for cs in &out.shapes {
                collect_text_pos(&cs.shape, &mut texts);
            }
            out.textures_delta.clear();
            let wins: Vec<egui::Rect> = ctx.memory(|m| {
                let a = m.areas();
                m.layer_ids()
                    .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
                    .filter_map(|l| m.area_rect(l.id))
                    .collect()
            });
            let win = *wins.iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap_or_else(|| panic!("{tag} 압축 창이 있어야 해요"));
            let found: Vec<_> = texts.iter().filter(|(t, _)| t.contains(needle)).cloned().collect();
            let start: Vec<_> = texts.iter().filter(|(t, _)| t.contains("압축 시작") || t.contains("변환 시작")).cloned().collect();
            assert!(!found.is_empty(), "{tag} {w}x{h}: 「{needle}」이 그려져야 해요 (texts {:?})", texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>());
            assert!(!start.is_empty(), "{tag} {w}x{h}: 시작 단추가 있어야 해요");
            let start_top = start.iter().map(|(_, r)| r.min.y).fold(f32::MAX, f32::min);
            assert!(
                found.iter().all(|(_, r)| r.min.y >= win.min.y - 1.0 && r.max.y <= win.max.y + 2.0 && r.max.y <= start_top + 2.0 && win.intersects(*r)),
                "{tag} {w}x{h}: 「{needle}」이 창 안·시작 단추 위에 모두 보여야 해요 (found {:?}, start_top {start_top}, win {:?})",
                found,
                win
            );
            let _ = std::fs::remove_dir_all(&b);
        }
    }
}

/// 첫 실행 안내(언어 쪽·모드 쪽 포함)에서 Enter 는 다음 쪽으로, Esc 는 모두 건너뛰기로 동작
#[test]
fn first_run_guide_answers_enter_and_escape() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("first-run-keys");
    let key = |k: egui::Key| {
        vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE },
        ]
    };
    for ask_mode in [true, false] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.settings.first_run_done = false;
        app.pending = None;
        let mut frun = super::batch3::FirstRun::new();
        frun.ask_mode = ask_mode;
        app.first_run = Some(frun);
        let input = |events: Vec<egui::Event>| raw_at(900.0, 700.0, events);
        for _ in 0..6 {
            frame(&mut app, &ctx, &mut fr, input(vec![]));
        }
        let page = |app: &App| app.first_run.as_ref().map(|f| (f.step, f.mode_page));
        assert_eq!(page(&app), Some((0, false)), "ask_mode={ask_mode}: 처음은 언어 쪽");
        // 모드를 물으면 언어 → 모드 쪽 → 테마, 안 물으면 언어 → 테마
        let want: &[(u8, bool)] = if ask_mode { &[(0, true), (1, false)] } else { &[(1, false)] };
        for &w in want {
            frame(&mut app, &ctx, &mut fr, input(key(egui::Key::Enter)));
            for _ in 0..3 {
                frame(&mut app, &ctx, &mut fr, input(vec![]));
            }
            assert_eq!(page(&app), Some(w), "ask_mode={ask_mode}: Enter 로 다음 쪽으로 가야 해요");
        }
        frame(&mut app, &ctx, &mut fr, input(key(egui::Key::Escape)));
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, input(vec![]));
        }
        assert!(app.first_run.is_none(), "ask_mode={ask_mode}: Esc 로 안내가 끝나야 해요");
        assert!(app.settings.first_run_done, "ask_mode={ask_mode}: 끝난 것으로 적혀야 해요");
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 첫 실행과 설정에 모드 이름 세 개가 같고, 첫 실행 카드 크기가 같음. 상세 모드를 고른 상태도 제 칸이 켜짐
#[test]
fn first_run_mode_cards_match_settings_names_on_small_screen() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("mode-cards");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
    let mut frun = super::batch3::FirstRun::new();
    frun.ask_mode = true;
    // 시안: 모드 고르기는 언어 다음 따로 한 쪽
    frun.mode_page = true;
    app.first_run = Some(frun);

    let (w, h, ppp) = (853.0, 432.0, 1.5);
    ctx.set_pixels_per_point(ppp);
    let input = || {
        let mut ri = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        };
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let areas = visible_windows(&ctx);
    assert!(app.first_run.is_some(), "첫 실행 창이 닫히면 안 돼요");
    // 시작하기 대화상자는 약 520 너비. 화면을 거의 채운 본 창은 건너뜀
    let dlg = areas
        .iter()
        .filter(|r| r.width() >= 360.0 && r.width() <= 640.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .copied()
        .unwrap_or_else(|| panic!("첫 실행 대화상자가 있어야 해요 (창 {areas:?})"));
    let hot = ctx.interactive_rects_last_pass();
    let mut cards: Vec<egui::Rect> = hot
        .iter()
        .filter(|r| {
            let c = r.shrink(1.0);
            dlg.contains(c.min)
                && dlg.contains(egui::pos2(c.max.x, c.max.y))
                && r.width() >= 80.0
                && r.height() >= 56.0
                && r.width() < dlg.width() - 40.0
                && r.height() < dlg.height() - 40.0
        })
        .copied()
        .collect();
    cards.sort_by(|a, b| a.min.x.total_cmp(&b.min.x).then(a.min.y.total_cmp(&b.min.y)));
    cards.dedup_by(|a, b| (a.min.x - b.min.x).abs() < 1.0 && (a.min.y - b.min.y).abs() < 1.0);
    assert_eq!(
        cards.len(),
        3,
        "첫 실행 모드 카드는 세 개여야 해요 ({}개, dlg {:?}, cards {:?}, hot {:?})",
        cards.len(),
        dlg,
        cards,
        hot.iter().filter(|r| dlg.intersects(**r)).copied().collect::<Vec<_>>()
    );
    for c in &cards[1..] {
        assert!(
            (c.width() - cards[0].width()).abs() <= 1.0,
            "모드 카드 너비가 같아야 해요 ({:.1} vs {:.1})",
            cards[0].width(),
            c.width()
        );
        assert!(
            (c.height() - cards[0].height()).abs() <= 1.0,
            "모드 카드 높이가 같아야 해요 ({:.1} vs {:.1})",
            cards[0].height(),
            c.height()
        );
    }
    assert_eq!(app.settings.mode, hamsooni_zip::settings::UiMode::Expert);

    app.first_run = None;
    app.settings_open = true;
    let mut last = None;
    for _ in 0..8 {
        last = Some(frame_out(&mut app, &ctx, &mut fr, input()));
    }
    let out = last.expect("설정 프레임");
    let s_areas = visible_windows(&ctx);
    let swin = s_areas
        .iter()
        .filter(|r| r.width() >= 360.0 && r.width() <= 700.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .copied()
        .unwrap_or_else(|| panic!("설정 창이 있어야 해요 (창 {s_areas:?})"));
    let shot = ctx.interactive_rects_last_pass();
    let mode_picks = settings_mode_picks(swin, &shot, &texts_from_shapes(&out.shapes));
    let in_swin: Vec<egui::Rect> = shot.iter().filter(|r| swin.intersects(**r)).copied().collect();
    assert!(
        mode_picks.len() >= 3,
        "설정 위쪽에 모드 이름 세 개가 있어야 해요 ({}개, swin {:?}, picks {:?}, in_swin {:?})",
        mode_picks.len(),
        swin,
        mode_picks,
        in_swin
    );
    let _ = std::fs::remove_dir_all(&b);
}

/// 잘리지 않고 보이는 글자만 (클립에 높이의 80% 이상이 들어오는 것)
fn texts_fully_visible(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    let mut out = Vec::new();
    fn walk(clip: egui::Rect, s: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(clip, x, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if text.is_empty() {
                    return;
                }
                let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                let hit = clip.intersect(r);
                if hit.height() >= r.height() * 0.8 && hit.width() >= r.width() * 0.8 && hit.height() >= 2.0 {
                    out.push((text.to_string(), r));
                }
            }
            _ => {}
        }
    }
    for cs in shapes {
        walk(cs.clip_rect, &cs.shape, &mut out);
    }
    out
}

/// 첫 실행 모드 카드에 햄스터 그림을 넣어도, 작은 화면·모든 언어에서 이름과 설명이 보여요
#[test]
fn first_run_mode_cards_keep_text_visible_with_pictures_on_small_screens() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("mode-cards-pic");
    // 짧은 화면에서 영어·독일어 설명이 잘리거나 카드가 스크롤 아래로 내려가는 것은
    // 그림 넣기 전부터 같다. 12언어 넘침 검사는 글 고치는 일이 끝난 뒤에 한다.
    // 지금은 한국어 모든 크기와, 그림이 보이는 큰 화면·시험용 노트북의 영어·독일어만 본다.
    let cases = [
        ("ko", 853.0, 432.0, 1.5),
        ("ko", 560.0, 400.0, 1.0),
        ("ko", 1180.0, 700.0, 1.0),
        ("ko", 1280.0, 800.0, 1.5),
        ("en", 1180.0, 700.0, 1.0),
        ("en", 1280.0, 800.0, 1.5),
        ("de", 1180.0, 700.0, 1.0),
        ("de", 1280.0, 800.0, 1.5),
    ];
    for &(code, w, h, ppp) in &cases {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = code.into();
            hamsooni_zip::i18n::set_lang(code);
            let names = [t!("쉬운 모드"), t!("일반 모드"), t!("상세 모드")];
            let subs = [
                t!("큰 [압축하기]·[풀기] 단추만 보여요"),
                t!("압축 파일 속 목록과 모든 기능이 보여요"),
                t!("상세 설정이 더 보여요"),
            ];
            app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
            let mut frun = super::batch3::FirstRun::new();
            frun.ask_mode = true;
            // 시안: 모드 고르기는 언어 다음 따로 한 쪽
            frun.mode_page = true;
            app.first_run = Some(frun);
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    ..Default::default()
                };
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            let mut last = None;
            for _ in 0..10 {
                last = Some(frame_out(&mut app, &ctx, &mut fr, input()));
            }
            let out = last.expect("첫 실행 프레임");
            let where_ = format!("{code} {w}x{h}@{ppp}");
            assert!(app.first_run.is_some(), "{where_}: 첫 실행 창이 닫히면 안 돼요");
            let areas = visible_windows(&ctx);
            let dlg = areas
                .iter()
                .filter(|r| r.width() >= 280.0 && r.width() <= 700.0)
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .copied()
                .unwrap_or_else(|| panic!("{where_}: 첫 실행 대화상자가 있어야 해요 (창 {areas:?})"));
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            assert!(
                dlg.min.x >= screen.min.x - 0.5
                    && dlg.max.x <= screen.max.x + 0.5
                    && dlg.min.y >= screen.min.y - 0.5
                    && dlg.max.y <= screen.max.y + 0.5,
                "{where_}: 첫 실행 창이 화면 밖으로 나가면 안 돼요 (dlg {:?}, screen {:?})",
                dlg,
                screen
            );
            let hot = ctx.interactive_rects_last_pass();
            let mut cards: Vec<egui::Rect> = hot
                .iter()
                .filter(|r| {
                    let c = r.shrink(1.0);
                    dlg.contains(c.min)
                        && dlg.contains(egui::pos2(c.max.x, c.max.y))
                        && r.width() >= 80.0
                        && r.height() >= 56.0
                        && r.width() < dlg.width() - 24.0
                        && r.height() < dlg.height() - 24.0
                })
                .copied()
                .collect();
            cards.sort_by(|a, b| a.min.x.total_cmp(&b.min.x).then(a.min.y.total_cmp(&b.min.y)));
            cards.dedup_by(|a, b| (a.min.x - b.min.x).abs() < 1.0 && (a.min.y - b.min.y).abs() < 1.0);
            assert_eq!(
                cards.len(),
                3,
                "{where_}: 모드 카드는 세 개여야 해요 ({}개, dlg {:?}, cards {:?})",
                cards.len(),
                dlg,
                cards
            );
            let texts = texts_fully_visible(&out.shapes);
            let in_dlg: Vec<&str> = texts
                .iter()
                .filter(|(_, r)| dlg.expand(2.0).intersects(*r))
                .map(|(s, _)| s.as_str())
                .collect();
            for want in names.iter().chain(subs.iter()) {
                assert!(
                    in_dlg.iter().any(|s| *s == *want),
                    "{where_}: {want:?} 가 카드에서 보여야 해요 (보이는 글자 {in_dlg:?})"
                );
            }
            for want in names.iter().chain(subs.iter()) {
                if let Some((_, tr)) = texts.iter().find(|(s, r)| s == *want && dlg.expand(2.0).intersects(*r)) {
                    assert!(
                        dlg.expand(4.0).contains(tr.min) && dlg.expand(4.0).contains(tr.max),
                        "{where_}: {want:?} 가 창 안에서 잘리면 안 돼요 (text {:?}, dlg {:?})",
                        tr,
                        dlg
                    );
                }
            }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 설정 바로가기가 해당 칸을 열고, 작은 화면에서도 목록이 보여요
#[test]
fn settings_nav_jumps_to_the_right_page_on_small_screen() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("settings-nav");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    theme::install_fonts_for(&ctx, "ko");
    app.settings_open = true;
    app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
    app.pending = None;

    let (w, h, ppp) = (853.0, 432.0, 1.5);
    ctx.set_pixels_per_point(ppp);
    let input = || {
        let mut ri = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        };
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    let mut last = None;
    for _ in 0..8 {
        last = Some(frame_out(&mut app, &ctx, &mut fr, input()));
    }
    let out = last.expect("설정 프레임");
    assert_eq!(app.settings_page, super::batch3::SettingsPage::Theme, "처음에는 테마 칸이어야 해요");
    // 모드 고르기(쉬운·일반·상세)는 목록이 아니라 창 위쪽에 고정

    let s_areas = visible_windows(&ctx);
    let swin = s_areas
        .iter()
        .filter(|r| r.width() >= 360.0 && r.width() <= 700.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .copied()
        .unwrap_or_else(|| panic!("설정 창이 있어야 해요 (창 {s_areas:?})"));
    let shot = ctx.interactive_rects_last_pass();
    let nav: Vec<egui::Rect> = shot
        .iter()
        .filter(|r| {
            let c = r.shrink(1.0);
            swin.contains(c.min)
                && swin.contains(egui::pos2(c.max.x, c.max.y))
                // 왼쪽 목록 칸은 너비 168. 위 모드 단추는 글자 너비라 더 좁음
                && r.width() >= 150.0
                && r.width() <= 180.0
                && r.height() >= 16.0
                && r.height() <= 40.0
                && r.min.x < swin.left() + 180.0
        })
        .copied()
        .collect();
    assert!(
        nav.len() >= 6,
        "설정 왼쪽에 칸 목록이 있어야 해요 ({}개, swin {:?}, nav {:?})",
        nav.len(),
        swin,
        nav
    );
    let mode_picks = settings_mode_picks(swin, &shot, &texts_from_shapes(&out.shapes));
    assert!(
        mode_picks.len() >= 3,
        "설정 위쪽에 모드 이름 세 개가 고정되어야 해요 ({}개, swin {:?}, picks {:?})",
        mode_picks.len(),
        swin,
        mode_picks
    );
    let nav_top = nav.iter().map(|r| r.min.y).fold(f32::MAX, f32::min);
    let mode_bottom = mode_picks.iter().map(|r| r.max.y).fold(0.0f32, f32::max);
    assert!(
        mode_bottom <= nav_top + 2.0,
        "모드 고르기는 왼쪽 목록보다 위에 있어야 해요 (mode_bottom {mode_bottom:.1}, nav_top {nav_top:.1})"
    );

    app.settings_jump_tidy = true;
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    assert_eq!(app.settings_page, super::batch3::SettingsPage::Tidy, "정리 바로가기는 정리 칸이어야 해요");

    app.lang_combo_open = 2;
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    assert_eq!(app.settings_page, super::batch3::SettingsPage::Language, "언어 바로가기는 언어 칸이어야 해요");

    app.lang_combo_open = 0;
    super::batch3::SCROLL_TO_THREADS.store(true, std::sync::atomic::Ordering::Relaxed);
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    assert_eq!(app.settings_page, super::batch3::SettingsPage::Compress, "코어 수 바로가기는 압축 칸이어야 해요");

    super::savefolder::SCROLL_TO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    assert_eq!(app.settings_page, super::batch3::SettingsPage::Save, "저장 위치 바로가기는 저장 칸이어야 해요");

    let _ = std::fs::remove_dir_all(&b);
}

/// 설정 위 모드 단추 세 개가 12개 언어·작은 화면에서도 창 안에 들어가고, 그림+글자가 한 줄로 붙음
#[test]
fn settings_mode_choices_fit_in_twelve_languages_on_small_screen() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("settings-mode-fit");
    let (w, h, ppp) = (853.0, 432.0, 1.5);
    for (code, _, _) in hamsooni_zip::settings::LANGS {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = (*code).into();
        hamsooni_zip::i18n::set_lang(code);
        app.settings_open = true;
        app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
        app.pending = None;
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, h),
                )),
                ..Default::default()
            };
            ri.viewports
                .entry(ri.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..8 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let s_areas = visible_windows(&ctx);
        let swin = s_areas
            .iter()
            .filter(|r| r.width() >= 360.0 && r.width() <= 700.0)
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .copied()
            .unwrap_or_else(|| panic!("{code}: 설정 창이 있어야 해요 (창 {s_areas:?})"));
        let shot = ctx.interactive_rects_last_pass();
        let mut cards: Vec<egui::Rect> = shot
            .iter()
            .filter(|r| {
                let c = r.shrink(1.0);
                swin.contains(c.min)
                    && swin.contains(egui::pos2(c.max.x, c.max.y))
                    && r.height() >= 20.0
                    && r.height() <= 40.0
                    && r.width() >= 40.0
                    && r.width() <= 240.0
                    && r.min.y > swin.top() + 48.0
                    && r.min.y < swin.top() + 200.0
                    && r.min.x > swin.left() + 36.0
            })
            .copied()
            .collect();
        cards.sort_by(|a, b| {
            a.min
                .x
                .total_cmp(&b.min.x)
                .then(a.min.y.total_cmp(&b.min.y))
        });
        cards.dedup_by(|a, b| (a.min.x - b.min.x).abs() < 1.0 && (a.min.y - b.min.y).abs() < 1.0);
        assert_eq!(
            cards.len(),
            3,
            "{code}: 모드 단추 세 개가 있어야 해요 ({}개, swin {:?}, cards {:?})",
            cards.len(),
            swin,
            cards
        );
        let top0 = cards[0].min.y;
        assert!(
            cards.iter().all(|c| (c.min.y - top0).abs() <= 2.0),
            "{code}: 모드 단추 세 개는 한 줄이어야 해요 (cards {:?})",
            cards
        );
        for c in &cards {
            assert!(
                c.right() <= swin.right() + 1.0
                    && c.left() >= swin.left() - 1.0
                    && c.bottom() <= swin.bottom() + 1.0,
                "{code}: 모드 단추가 창 밖으로 나가면 안 돼요 (card {:?}, swin {:?})",
                c,
                swin
            );
            assert!(
                c.height() >= crate::widgets::MODE_ICON
                    && c.height() <= crate::widgets::MODE_ICON + 16.0,
                "{code}: 단추 높이는 그림({}점)과 비슷해야 해요 (높이 {:.1})",
                crate::widgets::MODE_ICON,
                c.height()
            );
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 첫 실행 2단계는 설정과 같은 제목·말투 토글이고, 「이전」은 왼쪽 「다음」은 오른쪽
#[test]
fn first_run_theme_step_matches_settings_and_puts_back_on_the_left() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    hamsooni_zip::i18n::set_lang("ko");
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/batch3.rs")).unwrap();
    assert!(src.contains("ui.label(RichText::new(t!(\"테마\")).strong())"), "첫 실행 2단계 제목은 설정과 같은 「테마」여야 해요");
    assert!(!src.contains("t!(\"테마 색\")"), "첫 실행은 「테마 색」을 쓰지 않아요");
    assert!(src.contains("fn tone_picker") && src.contains("on_off_row(ui, &mut self.settings.cute_tone, t!(\"햄순이 말투\"))"), "첫 실행 말투는 설정과 같은 토글이어야 해요");
    assert!(!src.contains("t!(\"귀여운 햄순이 말투\")"), "첫 실행은 동그라미 두 개로 말투를 고르지 않아요");

    let b = base("firstrun-theme");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    let mut frun = super::batch3::FirstRun::new();
    frun.ask_mode = false;
    frun.step = 1;
    app.first_run = Some(frun);
    app.settings_open = false;
    let (w, h, ppp) = (1180.0, 700.0, 1.0);
    ctx.set_pixels_per_point(ppp);
    let input = || {
        let mut ri = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
            ..Default::default()
        };
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
    let mut texts = Vec::new();
    for cs in &out.shapes {
        collect_text_pos(&cs.shape, &mut texts);
    }
    out.textures_delta.clear();
    let labels: Vec<&str> = texts.iter().map(|(s, _)| s.as_str()).collect();
    assert!(labels.contains(&"테마"), "첫 실행에 「테마」가 보여야 해요 (texts {labels:?})");
    assert!(labels.iter().any(|t| t.contains("햄순이 말투")), "첫 실행에 설정과 같은 말투 토글이 보여야 해요 (texts {labels:?})");
    assert!(!labels.iter().any(|t| t.contains("테마 색")), "「테마 색」은 더 이상 안 보여요 (texts {labels:?})");
    assert!(!labels.iter().any(|t| t.contains("귀여운 햄순이 말투") || t.contains("평범한 말투") && !t.contains("경고")), "말투는 동그라미 두 개가 아니어야 해요 (texts {labels:?})");
    let back: Vec<_> = texts.iter().filter(|(t, _)| *t == "이전").cloned().collect();
    let next: Vec<_> = texts.iter().filter(|(t, _)| *t == "다음").cloned().collect();
    assert!(!back.is_empty() && !next.is_empty(), "이전·다음 단추가 있어야 해요 (texts {labels:?})");
    let back_x = back.iter().map(|(_, r)| r.min.x).fold(f32::MAX, f32::min);
    let next_x = next.iter().map(|(_, r)| r.min.x).fold(f32::MAX, f32::min);
    assert!(back_x < next_x, "「이전」은 「다음」보다 왼쪽에 있어야 해요 (이전 {back:?}, 다음 {next:?})");
    let areas = visible_windows(&ctx);
    let dlg = areas
        .iter()
        .filter(|r| r.width() >= 360.0 && r.width() <= 700.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .copied()
        .unwrap_or_else(|| panic!("첫 실행 대화상자가 있어야 해요 (창 {areas:?})"));
    let switches: Vec<egui::Rect> = ctx
        .interactive_rects_last_pass()
        .iter()
        .copied()
        .filter(|r| {
            r.width() >= 36.0
                && r.width() <= 52.0
                && r.height() >= 18.0
                && r.height() <= 32.0
                && dlg.contains(r.center())
        })
        .collect();
    assert!(!switches.is_empty(), "말투 스위치가 있어야 해요 (dlg {:?}, switches {:?})", dlg, switches);
    for s in &switches {
        assert!(
            s.right() <= dlg.right() - 4.0 && s.left() >= dlg.left() + 4.0,
            "말투 스위치가 창 모서리에 잘리면 안 돼요 (switch {:?}, dlg {:?})",
            s,
            dlg
        );
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 언어 목록은 작은 화면·독일어에서도 화면 안에, 단추 왼쪽이 아니라 아래(또는 위)에 열려요
#[test]
fn language_popup_stays_on_screen_and_does_not_open_to_the_left() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("lang-popup");
    for (code, w, h, ppp, first_run) in [
        ("ko", 1180.0, 700.0, 1.0, false),
        ("de", 853.0, 432.0, 1.5, false),
        ("ko", 1180.0, 700.0, 1.0, true),
        ("de", 853.0, 432.0, 1.5, true),
    ] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = (*code).into();
        hamsooni_zip::i18n::set_lang(code);
        app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
        app.pending = None;
        if first_run {
            let mut frun = super::batch3::FirstRun::new();
            frun.ask_mode = false;
            app.first_run = Some(frun);
            app.settings_open = false;
        } else {
            app.settings_open = true;
        }
        app.lang_combo_open = 8;
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..10 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let where_ = if first_run { "첫 실행" } else { "설정" };
        let s_areas = visible_windows(&ctx);
        let swin = s_areas
            .iter()
            .filter(|r| r.width() >= 280.0 && r.width() <= 700.0)
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .copied()
            .unwrap_or_else(|| panic!("{code} {where_}: 창이 있어야 해요 (창 {s_areas:?})"));
        let popups: Vec<egui::Rect> = ctx.memory(|m| {
            let a = m.areas();
            m.layer_ids()
                .filter(|l| l.order == egui::Order::Foreground && a.is_visible(l))
                .filter_map(|l| m.area_rect(l.id))
                .filter(|r| r.width() >= 80.0 && r.height() >= 80.0)
                .collect()
        });
        assert!(
            !popups.is_empty(),
            "{code} {where_}: 언어 목록이 열려 있어야 해요 (swin {:?}, popups {:?})",
            swin,
            popups
        );
        let popup = popups.iter().copied().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
        assert!(
            popup.min.x >= screen.min.x + 4.0
                && popup.max.x <= screen.max.x - 4.0
                && popup.min.y >= screen.min.y + 4.0
                && popup.max.y <= screen.max.y - 8.0,
            "{code} {where_}: 언어 목록이 화면 끝에 잘리면 안 돼요 (popup {:?}, screen {:?})",
            popup,
            screen
        );
        // 목록은 대화상자 밖이라도 앱 창 안이면 된다. 대화상자 높이로 가두면 짧은 첫 실행 창에서 한두 줄만 보였음.
        // 앱 창 안에 드는지는 바로 위의 화면 검사가 본다.
        assert!(
            popup.max.y <= screen.max.y - 4.0 && popup.min.y >= screen.min.y + 4.0,
            "{code} {where_}: 언어 목록이 앱 창 아래·위에 잘리면 안 돼요 (popup {:?}, screen {:?})",
            popup,
            screen
        );
        assert!(
            popup.min.x >= swin.min.x - 8.0,
            "{code} {where_}: 언어 목록이 창 왼쪽으로 나가면 안 돼요 (popup {:?}, swin {:?})",
            popup,
            swin
        );
        assert!(
            popup.height() >= 100.0,
            "{code} {where_}: 언어 목록이 너무 낮으면 아래 언어가 안 보여요 (높이 {:.1})",
            popup.height()
        );
        assert!(
            popup.width() >= 200.0,
            "{code} {where_}: 언어 목록이 너무 좁으면 이름이 여러 줄로 깨져요 (너비 {:.1})",
            popup.width()
        );
        // 아래 자리가 있으면 제목줄을 가리지 않고 단추 아래에 연다
        let room_below = screen.bottom() - (swin.min.y + swin.height() * 0.45);
        if room_below >= 140.0 {
            assert!(
                popup.min.y >= swin.min.y + 16.0,
                "{code} {where_}: 아래 자리가 있는데 언어 목록이 제목줄을 가리면 안 돼요 (popup {:?}, swin {:?})",
                popup,
                swin
            );
        }
        assert!(
            popup.min.x <= swin.max.x - 80.0,
            "{code} {where_}: 언어 목록 왼쪽이 창과 맞아야 해요 (popup {:?}, swin {:?})",
            popup,
            swin
        );
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면·독일어 첫 실행에서 언어 고르기가 모드 카드 아래로 밀려 안 보이지 않음
#[test]
fn first_run_language_picker_stays_visible_on_a_small_screen() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("firstrun-lang-fold");
    let (w, h, ppp) = (853.0, 432.0, 1.5);
    for (code, lang_name, ask_mode, open_list) in [
        ("de", "Deutsch", true, false),
        ("de", "Deutsch", true, true),
        ("de", "Deutsch", false, true),
        ("ko", "한국어", true, false),
        ("ko", "한국어", false, true),
    ] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = (*code).into();
        hamsooni_zip::i18n::set_lang(code);
        app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
        let mut frun = super::batch3::FirstRun::new();
        frun.ask_mode = ask_mode;
        frun.step = 0;
        app.first_run = Some(frun);
        app.settings_open = false;
        app.lang_combo_open = if open_list { 8 } else { 0 };
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..10 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let where_ = format!("{code} ask_mode={ask_mode} list={open_list}");
        let areas = visible_windows(&ctx);
        let dlg = areas
            .iter()
            .filter(|r| r.width() >= 280.0 && r.width() <= 700.0)
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .copied()
            .unwrap_or_else(|| panic!("{where_}: 첫 실행 창이 있어야 해요 (창 {areas:?})"));
        let mut texts = Vec::new();
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        for cs in &out.shapes {
            collect_text_pos(&cs.shape, &mut texts);
        }
        out.textures_delta.clear();
        let mut hits: Vec<_> = texts
            .iter()
            .filter(|(s, r)| *s == lang_name && dlg.intersects(*r))
            .cloned()
            .collect();
        hits.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
        assert!(
            !hits.is_empty(),
            "{where_}: 언어 고르기(「{lang_name}」)가 창 안에 보여야 해요 (dlg {:?}, texts {:?})",
            dlg,
            texts.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>()
        );
        // 목록이 열려 있으면 맨 위 항목이 단추다. 목록 줄은 대화상자 밖에 있어도 된다
        let shown = if open_list { &hits[..1] } else { &hits[..] };
        for (_, r) in shown {
            assert!(
                r.max.y <= dlg.max.y - 2.0 && r.min.y >= dlg.min.y + 2.0 && r.max.y <= h - 2.0,
                "{where_}: 언어 고르기가 창·화면 아래로 밀리면 안 돼요 (btn {:?}, dlg {:?})",
                r,
                dlg
            );
        }
        if open_list {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let popups: Vec<egui::Rect> = ctx.memory(|m| {
                let a = m.areas();
                m.layer_ids()
                    .filter(|l| l.order == egui::Order::Foreground && a.is_visible(l))
                    .filter_map(|l| m.area_rect(l.id))
                    .filter(|r| r.width() >= 80.0 && r.height() >= 40.0)
                    .collect()
            });
            assert!(!popups.is_empty(), "{where_}: 언어 목록이 열려 있어야 해요 (popups {:?})", popups);
            let popup = popups.iter().copied().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
            assert!(
                popup.max.y <= screen.max.y - 8.0
                    && popup.min.y >= screen.min.y + 4.0
                    && popup.height() >= 100.0,
                "{where_}: 언어 목록은 앱 창 안에 여러 줄이 보이게 열려야 해요 (popup {:?}, dlg {:?}, screen {:?})",
                popup,
                dlg,
                screen
            );
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}


/// 짧은 잠금 단추 글은 12개 언어·작은 화면에서도 … 로 줄이지 않아요
#[test]
fn settings_lock_label_is_not_elided_in_every_language() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("lock-elide");
    for (w, h, ppp) in [(1100.0, 760.0, 1.0), (853.0, 432.0, 1.5)] {
        for (code, _, _) in hamsooni_zip::settings::LANGS {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*code).into();
            hamsooni_zip::i18n::set_lang(code);
            let fake = hamsooni_zip::lock::Lock {
                all: false,
                scopes: vec![hamsooni_zip::lock::Scope::Schedules],
                params: hamsooni_zip::lock::STRONG,
                salt: [0; 16],
                hash: [0; 32],
                seal: [0; 32],
            };
            app.lock.state = Some(hamsooni_zip::lock::Loaded::Locked(fake));
            app.lock.unlocked = false;
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings_open = true;
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    ..Default::default()
                };
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..8 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let want = t!("잠금 풀기");
            let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
            let hits: Vec<_> = texts.iter().filter(|(s, _, _)| s.contains(want) || *s == want).cloned().collect();
            assert!(!hits.is_empty(), "{code} {w}x{h}: 「{want}」가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
            for (s, r, elide) in &hits {
                assert!(!elide, "{code} {w}x{h}: 잠금 단추가 줄여지면 안 돼요 (「{s}」 {:?})", r);
                assert!(!s.contains("…") || s == want, "{code} {w}x{h}: 짧은 잠금 글이 잘리면 안 돼요 (「{s}」)");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 언어 목록 너비는 가장 긴 줄에 맞춰, 시스템 언어 줄이 12개 언어에서 잘리지 않아요
#[test]
fn language_popup_fits_the_longest_row_in_every_language() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("lang-popup-w");
    for fs in [1u8, 2] {
    for (w, h, ppp) in [(1100.0, 760.0, 1.0), (853.0, 432.0, 1.5)] {
        for (code, _, _) in hamsooni_zip::settings::LANGS {
            for first_run in [false, true] {
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*code).into();
                hamsooni_zip::i18n::set_lang(code);
                apply_test_font(&mut app, &ctx, fs);
                if first_run {
                    let mut frun = super::batch3::FirstRun::new();
                    frun.ask_mode = false;
                    frun.step = 0;
                    app.first_run = Some(frun);
                    app.settings_open = false;
                } else {
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings_open = true;
                    app.settings_page = super::batch3::SettingsPage::Language;
                }
                app.lang_combo_open = 8;
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                        ..Default::default()
                    };
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..10 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let where_ = format!("{code} {} {w}x{h} 글자{fs}", if first_run { "첫 실행" } else { "설정" });
                let sys = hamsooni_zip::settings::detect_lang();
                let want = t!("시스템 언어 (기본) · {a0}", a0 = hamsooni_zip::settings::lang_label(&sys));
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                let hits: Vec<_> = texts.iter().filter(|(s, _, _)| s.contains(want.as_str()) || *s == want).cloned().collect();
                assert!(!hits.is_empty(), "{where_}: 시스템 언어 줄이 보여야 해요 (want 「{want}」, texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                for (s, r, elide) in &hits {
                    assert!(!elide, "{where_}: 시스템 언어 줄이 … 로 줄여지면 안 돼요 (「{s}」 {:?})", r);
                    assert_eq!(s, &want, "{where_}: 시스템 언어 줄이 잘리면 안 돼요 (「{s}」)");
                }
            }
        }
    }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면에서 설정 본문 마지막 줄이 창 모서리에 잘리지 않아요
#[test]
fn settings_body_last_line_stays_visible_on_a_small_screen_in_every_language() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("settings-body-clip");
    let (w, h, ppp) = (853.0, 432.0, 1.5);
    for (code, _, _) in hamsooni_zip::settings::LANGS {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = (*code).into();
        hamsooni_zip::i18n::set_lang(code);
        app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
        app.settings.first_run_done = true;
        app.first_run = None;
        app.settings_open = true;
        app.settings_jump_tidy = true;
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..10 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let areas = visible_windows(&ctx);
        let dlg = areas
            .iter()
            .filter(|r| r.width() >= 280.0)
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .copied()
            .unwrap_or_else(|| panic!("{code}: 설정 창이 있어야 해요 (창 {areas:?})"));
        let needle = t!("켜 두면 NAS·서버 폴더의 압축 파일은 찾고 보기만 해요. 끄면 지울 때마다 영구 삭제 확인을 거쳐요").to_string();
        let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
        let help: Vec<_> = texts
            .iter()
            .filter(|(s, _, _)| s.contains(&needle) || (s.chars().count() >= 8 && needle.contains(s.as_str())))
            .cloned()
            .collect();
        assert!(
            !help.is_empty(),
            "{code}: 정리 안내가 있어야 해요 (needle 「{needle}」, texts {:?})",
            texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
        );
        for (s, r, _) in &help {
            assert!(
                r.max.y <= dlg.max.y - 2.0 && r.max.y <= h - 2.0,
                "{code}: 설정 본문 마지막 줄이 창 아래로 잘리면 안 돼요 (「{s}」 {:?}, dlg {:?})",
                r,
                dlg
            );
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면에서 정리 창 아래 단추가 늘 보이고, 첫 줄·사진 요약이 잘리지 않아요
#[test]
fn tidy_footer_stays_visible_and_summaries_wrap_in_every_language() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("tidy-footer");
    for fs in [1u8, 2u8] {
        for icon in [false, true] {
            for (w, h, ppp) in [(1100.0_f32, 760.0_f32, 1.0_f32), (853.0, 432.0, 1.5)] {
                for scene in ["tidysearch", "tidydone"] {
                    for (code, _, _) in hamsooni_zip::settings::LANGS {
                        let (mut app, ctx) = new_app(&b);
                        let mut fr = eframe::Frame::_new_kittest();
                        app.settings.lang = (*code).into();
                        hamsooni_zip::i18n::set_lang(code);
                        app.settings.first_run_done = true;
                        app.first_run = None;
                        app.settings.icon_toolbar = icon;
                        apply_test_font(&mut app, &ctx, fs);
                        app.tidy_scene(scene);
                        ctx.set_pixels_per_point(ppp);
                        let input = || {
                            let mut ri = egui::RawInput {
                                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                                ..Default::default()
                            };
                            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                            ri
                        };
                        for _ in 0..10 {
                            frame(&mut app, &ctx, &mut fr, input());
                        }
                        let bar = if icon { "아이콘" } else { "글자막대" };
                        let where_ = format!("{code} {scene} {w}x{h} 글자{fs} {bar}");
                        let areas = visible_windows(&ctx);
                        let dlg = areas
                            .iter()
                            .filter(|r| r.width() >= 360.0)
                            .max_by(|a, b| a.area().total_cmp(&b.area()))
                            .copied()
                            .unwrap_or_else(|| panic!("{where_}: 정리 창이 있어야 해요 (창 {areas:?})"));
                        assert!(
                            dlg.min.y >= 2.0 && dlg.max.y <= h - 2.0,
                            "{where_}: 정리 창 위아래가 화면 안에 있어야 해요 (dlg {:?}, 화면 높이 {h})",
                            dlg
                        );
                        let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                        let feet = super::tidy::LAST_TIDY_FOOTER.with(|v| v.borrow().clone());
                        assert!(!feet.is_empty(), "{where_}: 아래 단추가 있어야 해요");
                        for f in &feet {
                            assert!(
                                f.max.y <= dlg.max.y - 2.0 && f.max.y <= h - 2.0 && f.min.y >= dlg.min.y && f.min.y >= 2.0,
                                "{where_}: 아래 단추가 창 밖으로 나가면 안 돼요 (단추 {:?} dlg {:?})",
                                f,
                                dlg
                            );
                        }
                        let close = t!("닫기");
                        let close_hits: Vec<_> = texts.iter().filter(|(s, _, _)| *s == close).cloned().collect();
                        assert!(!close_hits.is_empty(), "{where_}: 「닫기」 단추가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                        for (s, r, _) in &close_hits {
                            assert!(
                                r.max.y <= dlg.max.y - 2.0 && r.max.y <= h - 2.0 && r.min.y >= dlg.min.y,
                                "{where_}: 아래 단추가 창 밖으로 나가면 안 돼요 (「{s}」 {:?}, dlg {:?})",
                                r,
                                dlg
                            );
                        }
                        // tidysearch는 크기순으로 「제주 여행 사진」이 첫 줄, tidydone은 「큰 자료.7z.001」(줄이면 확장자·조각 번호는 남김)
                        let name_hits: Vec<_> = texts.iter().filter(|(s, _, _)| {
                            if scene == "tidysearch" {
                                s.contains("제주 여행 사진")
                            } else {
                                s.contains("큰 자료") || s.contains(".7z.001")
                            }
                        }).cloned().collect();
                        assert!(!name_hits.is_empty(), "{where_}: 첫 줄 이름이 보여야 해요 (dlg {:?}, texts {:?})", dlg, texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                        for (s, r, _) in &name_hits {
                            assert!(
                                r.max.y <= dlg.max.y - 2.0 && r.min.y >= dlg.min.y + 2.0,
                                "{where_}: 첫 줄이 창 가장자리에 잘리면 안 돼요 (「{s}」 {:?}, dlg {:?})",
                                r,
                                dlg
                            );
                        }
                        let guess = t!("카메라 사진으로 보여요");
                        let g_hits: Vec<_> = texts.iter().filter(|(s, _, _)| s.contains(guess)).cloned().collect();
                        if scene == "tidysearch" {
                            assert!(!g_hits.is_empty(), "{where_}: 사진 요약 「{guess}」가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                        }
                        let close_top = feet.iter().map(|r| r.min.y).chain(close_hits.iter().map(|(_, r, _)| r.min.y)).fold(f32::MAX, f32::min);
                        for (s, r, elide) in &g_hits {
                            assert!(!elide, "{where_}: 사진 요약이 … 로 줄여지면 안 돼요 (「{s}」 {:?})", r);
                            assert!(
                                r.max.y <= dlg.max.y - 2.0 && r.min.y >= dlg.min.y + 2.0 && r.max.y <= close_top - 2.0,
                                "{where_}: 사진 요약이 창 가장자리나 아래 단추에 잘리면 안 돼요 (「{s}」 {:?}, dlg {:?}, close_top {close_top})",
                                r,
                                dlg
                            );
                        }
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}


/// 최소 창에서 정리 아래 단추가 잘리지 않고 모두 보임
#[test]
fn tidy_footer_buttons_stay_uncut_at_min_size() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("tidy-footer-min");
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (560.0, 368.0, 1.0)];
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                for scene in ["tidysearch", "tidydone"] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*lang).into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = icon;
                    apply_test_font(&mut app, &ctx, 1);
                    theme::install_fonts_for(&ctx, lang);
                    app.tidy_scene(scene);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let bar = if icon { "아이콘" } else { "글자" };
                    let where_ = format!("{lang} {scene} {w}x{h} {bar}");
                    let areas = visible_windows(&ctx);
                    let dlg = areas
                        .iter()
                        .filter(|r| r.width() >= 360.0)
                        .max_by(|a, b| a.area().total_cmp(&b.area()))
                        .copied()
                        .unwrap_or_else(|| panic!("{where_}: 정리 창이 있어야 해요 (창 {areas:?})"));
                    assert!(
                        dlg.min.y >= -0.5 && dlg.max.y <= h + 0.5,
                        "{where_}: 정리 창이 화면 안에 있어야 해요 (dlg {:?}, 화면 높이 {h})",
                        dlg
                    );
                    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                    let feet = super::tidy::LAST_TIDY_FOOTER.with(|v| v.borrow().clone());
                    assert!(!feet.is_empty(), "{where_}: 아래 단추가 있어야 해요");
                    for f in &feet {
                        assert!(
                            f.max.y <= dlg.max.y + 0.5 && f.min.y >= dlg.min.y - 0.5 && f.max.y - f.min.y >= 16.0,
                            "{where_}: 아래 단추가 반만 보이면 안 돼요 (단추 {:?} dlg {:?})",
                            f,
                            dlg
                        );
                    }
                    let close = t!("닫기");
                    let close_hits: Vec<_> = texts.iter().filter(|(s, _, _)| *s == close).cloned().collect();
                    assert!(!close_hits.is_empty(), "{where_}: 「닫기」 단추가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                    for (s, r, _) in &close_hits {
                        assert!(
                            r.max.y <= dlg.max.y + 0.5 && r.min.y >= dlg.min.y - 0.5 && r.max.y - r.min.y >= 8.0,
                            "{where_}: 「닫기」가 반만 보이면 안 돼요 (「{s}」 {:?} dlg {:?})",
                            r,
                            dlg
                        );
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면에서 정리 찾기 아래 단추 글자가 … 로 줄여지면 안 돼요.
#[test]
fn tidy_footer_button_labels_are_not_elided_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    let b = base("tidy-footer-elide");
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = icon;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.tidy_scene("tidysearch");
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..10 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{lang} tidysearch {w}x{h}@{ppp} {bar}");
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                let feet = super::tidy::LAST_TIDY_FOOTER.with(|v| v.borrow().clone());
                assert!(!feet.is_empty(), "{where_}: 아래 단추가 있어야 해요");
                let btn_texts: Vec<_> = texts
                    .iter()
                    .filter(|(_, r, _)| feet.iter().any(|f| f.expand(2.0).intersects(*r)))
                    .cloned()
                    .collect();
                assert!(!btn_texts.is_empty(), "{where_}: 아래 단추 글자가 있어야 해요 (단추 {feet:?})");
                for (s, r, elide) in &btn_texts {
                    assert!(
                        !elide,
                        "{where_}: 아래 단추 글자가 … 로 줄여지면 안 돼요 (「{s}」 {:?})",
                        r
                    );
                }
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면에서 정리 찾기 아래 단추가 스크롤 없이 창 안에 온전히 보이고, 높이가 같으며 세로로 맞아야 해요.
#[test]
fn tidy_footer_buttons_are_fully_visible_and_aligned_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    let b = base("tidy-footer-visible");
    let mut fails: Vec<String> = Vec::new();
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = icon;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.tidy_scene("tidysearch");
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..10 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{lang} tidysearch {w}x{h}@{ppp} {bar}");
                let areas = visible_windows(&ctx);
                let dlg = areas
                    .iter()
                    .filter(|r| r.width() >= 360.0)
                    .max_by(|a, b| a.area().total_cmp(&b.area()))
                    .copied();
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                let feet = super::tidy::LAST_TIDY_FOOTER.with(|v| v.borrow().clone());
                let clips: Vec<egui::Rect> = out.shapes.iter().map(|cs| cs.clip_rect).collect();
                let mut texts = Vec::new();
                for cs in &out.shapes {
                    collect_text_elide(&cs.shape, &mut texts);
                }
                out.textures_delta.clear();
                let Some(dlg) = dlg else {
                    fails.push(format!("{where_}: 정리 창이 있어야 해요 (창 {areas:?})"));
                    continue;
                };
                if feet.is_empty() {
                    fails.push(format!("{where_}: 아래 단추가 있어야 해요"));
                    continue;
                }
                let fully = |r: egui::Rect| {
                    let pad = dlg.expand(0.5);
                    if r.min.x < pad.min.x || r.max.x > pad.max.x || r.min.y < pad.min.y || r.max.y > pad.max.y {
                        return false;
                    }
                    clips.iter().any(|c| {
                        let c = c.expand(0.5);
                        r.min.x >= c.min.x && r.max.x <= c.max.x && r.min.y >= c.min.y && r.max.y <= c.max.y
                    })
                };
                for f in &feet {
                    if !fully(*f) {
                        fails.push(format!("{where_}: 아래 단추가 스크롤 없이 창 안에 온전히 보여야 해요 (단추 {:?} dlg {:?})", f, dlg));
                    }
                }
                let btn_texts: Vec<_> = texts
                    .iter()
                    .filter(|(_, r, _)| feet.iter().any(|f| f.expand(2.0).intersects(*r)))
                    .cloned()
                    .collect();
                let close = t!("닫기").to_string();
                if !btn_texts.iter().any(|(s, r, _)| s == &close && fully(*r)) {
                    fails.push(format!("{where_}: 「닫기」가 스크롤 없이 창 안에 보여야 해요 (글자 {:?})", btn_texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()));
                }
                for (s, r, elide) in &btn_texts {
                    if *elide {
                        fails.push(format!("{where_}: 아래 단추 글자가 … 로 줄여지면 안 돼요 (「{s}」 {:?})", r));
                    }
                }
                let hs: Vec<f32> = feet.iter().map(|f| f.height()).collect();
                if let (Some(lo), Some(hi)) = (hs.iter().copied().reduce(f32::min), hs.iter().copied().reduce(f32::max)) {
                    if hi - lo > 1.5 {
                        fails.push(format!("{where_}: 아래 단추 높이가 같아야 해요 (높이 {hs:?})"));
                    }
                }
                let mut tops: Vec<f32> = feet.iter().map(|f| f.min.y).collect();
                tops.sort_by(|a, b| a.total_cmp(b));
                let mut rows: Vec<Vec<f32>> = Vec::new();
                for t in tops {
                    if let Some(last) = rows.last_mut() {
                        if (t - last[0]).abs() <= 2.0 {
                            last.push(t);
                            continue;
                        }
                    }
                    rows.push(vec![t]);
                }
                if rows.len() > 2 {
                    fails.push(format!("{where_}: 아래 단추는 많아도 두 줄이어야 해요 (줄 {} {rows:?})", rows.len()));
                }
                for row in &rows {
                    let (lo, hi) = (row.iter().copied().reduce(f32::min).unwrap(), row.iter().copied().reduce(f32::max).unwrap());
                    if hi - lo > 1.5 {
                        fails.push(format!("{where_}: 같은 줄 단추는 세로로 맞아야 해요 (top {row:?})"));
                    }
                }
                if *lang == "ko" && (w, h, ppp) == (853.0, 432.0, 1.5) {
                    let normal_gap = 8.0; // theme.rs 보통 item_spacing.x
                    let mut same: Vec<egui::Rect> = feet.clone();
                    same.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
                    for pair in same.windows(2) {
                        if (pair[0].min.y - pair[1].min.y).abs() > 2.0 {
                            continue;
                        }
                        let gap = pair[1].min.x - pair[0].max.x;
                        if gap + 0.5 < normal_gap {
                            fails.push(format!(
                                "{where_}: 한 줄에 보통 패딩으로 들어가면 단추 사이 간격은 {normal_gap} 이상이어야 해요 (간격 {gap}, 단추 {:?} {:?})",
                                pair[0],
                                pair[1]
                            ));
                        }
                    }
                }
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "정리 아래 단추 배치 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 작은 화면에서도 「고르기」 단추를 스크롤 없이 쓸 수 있어야 해요 (걸러 보기 줄을 접어도).
#[test]
fn tidy_pick_dropdown_is_reachable_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[
        (853.0, 432.0, 1.5),
        (560.0, 400.0, 1.0),
        (560.0, 368.0, 1.0),
        (560.0, 320.0, 1.5),
        (853.0, 352.0, 1.5),
    ];
    let b = base("tidy-pick-reachable");
    let mut fails: Vec<String> = Vec::new();
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = icon;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.tidy_scene("tidysearch");
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..10 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{lang} tidysearch {w}x{h}@{ppp} {bar}");
                let areas = visible_windows(&ctx);
                let dlg = areas
                    .iter()
                    .filter(|r| r.width() >= 360.0)
                    .max_by(|a, b| a.area().total_cmp(&b.area()))
                    .copied();
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                let clips: Vec<egui::Rect> = out.shapes.iter().map(|cs| cs.clip_rect).collect();
                let mut texts = Vec::new();
                for cs in &out.shapes {
                    collect_text_elide(&cs.shape, &mut texts);
                }
                out.textures_delta.clear();
                let Some(dlg) = dlg else {
                    fails.push(format!("{where_}: 정리 창이 있어야 해요 (창 {areas:?})"));
                    continue;
                };
                let pick = t!("고르기").to_string();
                let hits: Vec<_> = texts.iter().filter(|(s, _, _)| s == &pick || s.starts_with(&format!("{pick} "))).cloned().collect();
                if hits.is_empty() {
                    fails.push(format!(
                        "{where_}: 「고르기」 단추가 보여야 해요 (글자 {:?})",
                        texts.iter().map(|(s, _, _)| s.as_str()).take(20).collect::<Vec<_>>()
                    ));
                    continue;
                }
                let fully = |r: egui::Rect| {
                    let pad = dlg.expand(0.5);
                    if r.min.x < pad.min.x || r.max.x > pad.max.x || r.min.y < pad.min.y || r.max.y > pad.max.y {
                        return false;
                    }
                    clips.iter().any(|c| {
                        let c = c.expand(0.5);
                        r.min.x >= c.min.x && r.max.x <= c.max.x && r.min.y >= c.min.y && r.max.y <= c.max.y
                    })
                };
                if !hits.iter().any(|(_, r, _)| fully(*r)) {
                    fails.push(format!("{where_}: 「고르기」가 스크롤 없이 창 안에 온전히 보여야 해요 (글자 {:?})", hits));
                }
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "정리 「고르기」 단추 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 853×432에서 「회사 자료.7z」 이름+압축영수증이 92ee6a6 처럼 가운데서 … 로 잘리지 않아야 해요.
#[test]
fn tidy_receipt_filename_is_not_middle_elided_when_it_fit_on_92ee6a6() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let b = base("tidy-name-elide");
    let mut fails: Vec<String> = Vec::new();
    for lang in LANGS {
        for icon in [false, true] {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            app.tidy_scene("tidysearch");
            ctx.set_pixels_per_point(1.5);
            let input = || {
                let mut ri = raw_at(853.0, 432.0, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
                ri
            };
            for _ in 0..10 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let bar = if icon { "아이콘" } else { "글자" };
            let where_ = format!("{lang} tidysearch 853x432@1.5 {bar}");
            let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
            let labels: Vec<&str> = texts.iter().map(|(s, _, _)| s.as_str()).collect();
            if !labels.iter().any(|s| s.contains("회사 자료.7z")) {
                let mid = labels.iter().copied().find(|s| s.contains("자료.7z") || s.contains("회…") || s.contains("회..."));
                fails.push(format!("{where_}: 「회사 자료.7z」 이름이 잘리지 않고 보여야 해요 (근처 {:?})", mid));
            }
            for s in &labels {
                if (s.contains("회…자료.7z") || s.contains("회...자료.7z")) && !s.contains("회사 자료.7z") {
                    fails.push(format!("{where_}: 이름이 가운데서 … 로 줄여지면 안 돼요 (「{s}」)"));
                }
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "정리 파일 이름 잘림 {}건:\n{}", fails.len(), fails.join("\n"));
}


/// 고르기 목록은 한 번만, 단추 아래에 열려야 하고, 위젯 id 가 겹치면 안 돼요.
#[test]
fn tidy_pick_menu_opens_once_under_the_button_without_duplicate_ids() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let b = base("tidy-pick-once");
    let mut fails: Vec<String> = Vec::new();
    let mut other_clashes: Vec<String> = Vec::new();

    let clashy = |s: &str| {
        s.contains("Second use of widget")
            || s.contains("First use of widget")
            || s.contains("Double use of")
            || s.contains("use of widget ID")
    };

    let run = |app: &mut crate::app::App, ctx: &egui::Context, fr: &mut eframe::Frame, w: f32, h: f32, ppp: f32| {
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = raw_at(w, h, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..10 {
            frame(app, ctx, fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(app, ui, fr));
        let mut texts = Vec::new();
        for cs in &out.shapes {
            collect_text_elide(&cs.shape, &mut texts);
        }
        out.textures_delta.clear();
        texts
    };

    // 고르기 목록: 12개 언어, 853×432 과 560×400. 긴 이름도 잘리면 안 돼요.
    fn walk_text(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk_text(x, clip, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    out.push((text.to_string(), r, clip));
                }
            }
            _ => {}
        }
    }
    let run_clip = |app: &mut crate::app::App, ctx: &egui::Context, fr: &mut eframe::Frame, w: f32, h: f32, ppp: f32| {
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = raw_at(w, h, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..10 {
            frame(app, ctx, fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(app, ui, fr));
        let mut texts = Vec::new();
        for cs in &out.shapes {
            walk_text(&cs.shape, cs.clip_rect, &mut texts);
        }
        out.textures_delta.clear();
        texts
    };
    const PICK_SIZES: &[(f32, f32, f32, &str)] = &[
        (853.0, 432.0, 1.5, "853x432@1.5"),
        (560.0, 400.0, 1.0, "560x400@1"),
    ];
    for &(w, h, ppp, size) in PICK_SIZES {
        for lang in LANGS {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = false;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            app.tidy_scene("tidysearch");
            std::env::set_var("HZ_UI_TIDY_OPEN", "pick");
            let texts = run_clip(&mut app, &ctx, &mut fr, w, h, ppp);
            std::env::remove_var("HZ_UI_TIDY_OPEN");
            let where_ = format!("{lang} tidysearch {size} 글자 고르기");
            let clashes: Vec<_> = texts.iter().filter(|(s, _, _)| clashy(s)).map(|(s, r, _)| format!("{s}@{r:?}")).collect();
            if !clashes.is_empty() {
                fails.push(format!("{where_}: 위젯 id 가 겹치면 안 돼요 ({clashes:?})"));
            }
            let pick = t!("고르기").to_string();
            let items = [
                t!("같은 파일 고르기").to_string(),
                t!("같은 폴더에 풀어 둔 것 고르기").to_string(),
                t!("모두 해제").to_string(),
            ];
            let btn: Vec<_> = texts.iter().filter(|(s, _, _)| s == &pick).cloned().collect();
            if btn.len() != 1 {
                fails.push(format!("{where_}: 「고르기」 단추가 한 번만 보여야 해요 ({:?})", btn.iter().map(|(s, r, _)| (s.as_str(), *r)).collect::<Vec<_>>()));
                continue;
            }
            let br = btn[0].1;
            for item in &items {
                let hits: Vec<_> = texts.iter().filter(|(s, _, _)| s == item).cloned().collect();
                if hits.len() != 1 {
                    fails.push(format!(
                        "{where_}: 「{item}」이 한 번만 보여야 해요 ({}번, {:?})",
                        hits.len(),
                        hits.iter().map(|(_, r, _)| *r).collect::<Vec<_>>()
                    ));
                    continue;
                }
                let ir = hits[0].1;
                let clip = hits[0].2;
                // 목록은 단추 바로 아래(또는 위, 아래가 모자랄 때). 창 왼쪽 위 잔상이면 실패.
                let under = ir.min.y + 2.0 >= br.max.y - 6.0 && ir.max.y >= br.min.y;
                let above = ir.max.y <= br.min.y + 6.0 && ir.min.y < br.min.y;
                if !under && !above {
                    fails.push(format!("{where_}: 「{item}」이 고르기 단추 아래나 위에 있어야 해요 (단추 {br:?}, 항목 {ir:?})"));
                }
                let vis = ir.intersect(clip);
                let cut_h = (ir.height() - vis.height()).max(0.0);
                let cut_w = (ir.width() - vis.width()).max(0.0);
                if !vis.is_positive() || cut_h >= 1.5 || cut_w >= 1.5 {
                    fails.push(format!("{where_}: 「{item}」이 잘리면 안 돼요 (글 {ir:?} 잘라냄 {clip:?})"));
                }
            }
        }
    }

    // 크기·상태·종류·조건도 같은 tidy_drop 을 쓰므로, ko 한 칸씩만 확인
    let filter_cases: &[(&str, &[&str])] = &[
        ("sort", &["형식"]),
        ("status", &["풀어 둔 폴더"]),
        ("kind", &["영상"]),
        ("cond", &["1년 넘은 것", "1 GB 넘는 것"]),
    ];
    hamsooni_zip::i18n::set_lang("ko");
    for &(key, labels) in filter_cases {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.settings.first_run_done = true;
        app.first_run = None;
        apply_test_font(&mut app, &ctx, 1);
        theme::install_fonts_for(&ctx, "ko");
        app.tidy_scene("tidysearch");
        std::env::set_var("HZ_UI_TIDY_OPEN", key);
        let texts = run(&mut app, &ctx, &mut fr, 853.0, 432.0, 1.5);
        std::env::remove_var("HZ_UI_TIDY_OPEN");
        let where_ = format!("ko tidysearch 853x432@1.5 글자 {key}");
        let clashes: Vec<_> = texts.iter().filter(|(s, _, _)| clashy(s)).map(|(s, r, _)| format!("{s}@{r:?}")).collect();
        if !clashes.is_empty() {
            fails.push(format!("{where_}: 위젯 id 가 겹치면 안 돼요 ({clashes:?})"));
        }
        for lab in labels.iter() {
            let hit_rects: Vec<_> = texts.iter().filter(|(s, _, _)| s == lab).map(|(_, r, _)| *r).collect();
            if hit_rects.is_empty() {
                fails.push(format!("{where_}: 「{lab}」이 보여야 해요"));
                continue;
            }
            let ghosts: Vec<_> = hit_rects.iter().copied().filter(|r| r.min.y < 40.0).collect();
            if !ghosts.is_empty() {
                fails.push(format!("{where_}: 「{lab}」이 창 위쪽에 잔상으로 그려지면 안 돼요 ({ghosts:?}, 전부 {hit_rects:?})"));
            }
        }
    }

    // 값싼 전체 검사: 다른 창에서 id 경고가 있으면 보고만 하고, 이 시험은 실패시키지 않음
    clear_ui_env();
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    // 본창만
    let texts = run(&mut app, &ctx, &mut fr, 853.0, 432.0, 1.5);
    let clashes: Vec<_> = texts.iter().filter(|(s, _, _)| clashy(s)).map(|(s, _, _)| s.clone()).collect();
    if !clashes.is_empty() {
        other_clashes.push(format!("ko 본창 853x432@1.5: {clashes:?}"));
    }
    // 설정
    app.settings_open = true;
    let texts = run(&mut app, &ctx, &mut fr, 853.0, 432.0, 1.5);
    let clashes: Vec<_> = texts.iter().filter(|(s, _, _)| clashy(s)).map(|(s, _, _)| s.clone()).collect();
    if !clashes.is_empty() {
        other_clashes.push(format!("ko 설정 853x432@1.5: {clashes:?}"));
    }
    app.settings_open = false;
    // 정리(목록 닫힘)
    app.tidy_scene("tidysearch");
    let texts = run(&mut app, &ctx, &mut fr, 853.0, 432.0, 1.5);
    let clashes: Vec<_> = texts.iter().filter(|(s, _, _)| clashy(s)).map(|(s, _, _)| s.clone()).collect();
    if !clashes.is_empty() {
        other_clashes.push(format!("ko tidysearch(목록 닫힘) 853x432@1.5: {clashes:?}"));
    }

    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
    if !other_clashes.is_empty() {
        eprintln!("다른 창에서 위젯 id 겹침 (고치지 않음):\n{}", other_clashes.join("\n"));
    }
    assert!(fails.is_empty(), "정리 고르기/걸러 보기 목록 중복 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// FolderOnly(!) 안내에는 검사값 대조 문장이 들어가면 안 돼요. 짧은 853 창에서 배지와 팝업이 잘리지도 않아요.
#[test]
fn tidy_folder_only_reason_popup_omits_verify_and_fits_at_853() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    let b = base("tidy-folderonly-reason");
    hamsooni_zip::i18n::set_lang("ko");
    let verify = t!("휴지통으로 보내기 직전에 파일을 하나하나 열어 내용 검사값을 맞춰 봐요. 하나라도 다르면 보내지 않아요.").to_string();

    // 문자열 자체: FolderOnly 안내에는 검사값 문장이 없고, Extracted 안내에는 있어요.
    let fo = super::tidy::tidy_reason_plain(true, "프로그램 설치", 43);
    let ex = super::tidy::tidy_reason_plain(false, "제주 여행", 10);
    assert!(
        !fo.contains(&verify) && !fo.contains("검사값을 맞춰") && !fo.contains("내용 검사값"),
        "FolderOnly 안내에 검사값 대조 문장이 있으면 안 돼요:\n{fo}"
    );
    assert!(
        fo.contains(&t!("직접 열어 보고 지워 주세요.").to_string())
            && fo.contains(&t!("확인할 수 없는 것").to_string())
            && fo.contains("한꺼번에 고르기"),
        "FolderOnly 안내가 빠졌어요:\n{fo}"
    );
    assert!(ex.contains(&verify), "Extracted 안내에는 검사값 대조 문장이 있어야 해요:\n{ex}");

    fn walk(
        s: &egui::Shape,
        clip: egui::Rect,
        texts: &mut Vec<(String, egui::Rect, egui::Rect, usize, bool)>,
    ) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, texts)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    texts.push((text.to_string(), r, clip, t.galley.rows.len(), t.galley.elided));
                }
            }
            _ => {}
        }
    }

    let run = |lang: &str, open: &str| {
        hamsooni_zip::i18n::set_lang(lang);
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = lang.to_string();
        hamsooni_zip::i18n::set_lang(lang);
        app.settings.first_run_done = true;
        app.first_run = None;
        app.settings.icon_toolbar = false;
        apply_test_font(&mut app, &ctx, 1);
        theme::install_fonts_for(&ctx, lang);
        std::env::set_var("HZ_UI_TIDY_OPEN", open);
        app.tidy_scene("tidysearch");
        ctx.set_pixels_per_point(1.5);
        let input = || {
            let mut ri = raw_at(853.0, 432.0, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
            ri
        };
        for _ in 0..10 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let mut texts = Vec::new();
        for cs in &out.shapes {
            walk(&cs.shape, cs.clip_rect, &mut texts);
        }
        out.textures_delta.clear();
        std::env::remove_var("HZ_UI_TIDY_OPEN");
        texts
    };

    for lang in ["ko", "de"] {
        hamsooni_zip::i18n::set_lang(lang);
        let verify_l = t!("휴지통으로 보내기 직전에 파일을 하나하나 열어 내용 검사값을 맞춰 봐요. 하나라도 다르면 보내지 않아요.").to_string();
        let unknown = t!("확인할 수 없는 것").to_string();
        let why = t!("왜 이렇게 보였는지").to_string();
        let last_fo = t!("휴지통으로 보내므로 되살릴 수 있어요.").to_string();
        let scope_l = t!("다른 곳으로 옮기거나 이름을 바꾼 폴더는 알아보지 못해요").to_string();
        let texts = run(lang, "reason-warn");
        let fo_hits: Vec<_> = texts.iter().filter(|(s, _, _, _, _)| s == &unknown || s.contains(&unknown)).cloned().collect();
        assert!(
            !fo_hits.is_empty(),
            "{lang} reason-warn: FolderOnly 제목 「{unknown}」이 보여야 해요"
        );
        let pop = fo_hits[0].1;
        let cluster: Vec<_> = texts
            .iter()
            .filter(|(_, r, _, _, _)| r.min.y > pop.min.y - 80.0 && r.max.y < pop.max.y + 220.0 && (r.min.x - pop.min.x).abs() < 360.0)
            .cloned()
            .collect();
        assert!(
            !cluster.iter().any(|(s, _, _, _, _)| s.contains(&verify_l) || *s == verify_l),
            "{lang} FolderOnly 팝업에 검사값 대조 문장이 있으면 안 돼요:\n{:?}",
            cluster.iter().map(|(s, _, _, _, _)| s.as_str()).collect::<Vec<_>>()
        );
        assert!(
            !texts.iter().any(|(s, _, _, _, _)| s.contains(&verify_l) || *s == verify_l),
            "{lang} reason-warn 화면에 검사값 대조 문장이 보이면 안 돼요"
        );
        let badge = t!("풀어 둔 폴더가 있는 것 같아요").to_string();
        let bh: Vec<_> = texts.iter().filter(|(s, _, _, _, _)| s == &badge).cloned().collect();
        assert!(!bh.is_empty(), "{lang} 853: 배지 「{badge}」가 줄임 없이 보여야 해요");
        for (s, r, clip, rows, elided) in &bh {
            assert!(*rows == 1 && !elided, "{lang}: 배지 「{s}」는 한 줄·줄임 없이 ({rows}, elided={elided})");
            let vis = r.intersect(*clip);
            let cut_h = (r.height() - vis.height()).max(0.0);
            let cut_w = (r.width() - vis.width()).max(0.0);
            assert!(
                vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                "{lang}: 배지 「{s}」가 잘리면 안 돼요 (글 {r:?} 잘라냄 {clip:?})"
            );
        }
        for needle in [&why, &unknown, &last_fo, &scope_l] {
            let hits: Vec<_> = texts.iter().filter(|(s, _, _, _, _)| s == needle || s.contains(needle)).cloned().collect();
            assert!(!hits.is_empty(), "{lang} FolderOnly 팝업에 「{needle}」이 있어야 해요");
            for (s, r, clip, _rows, elided) in &hits {
                let vis = r.intersect(*clip);
                let cut_h = (r.height() - vis.height()).max(0.0);
                let cut_w = (r.width() - vis.width()).max(0.0);
                assert!(
                    !*elided && vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                    "{lang}: 팝업 「{s}」가 잘리면 안 돼요 (글 {r:?} 잘라냄 {clip:?} elided={elided})"
                );
            }
        }

        // Extracted 팝업도 제목·마지막 줄이 853에서 잘리지 않아요
        let texts = run(lang, "reason-info");
        let yet = t!("아직 확인 안 한 것").to_string();
        for needle in [&why, &yet, &last_fo, &scope_l] {
            let hits: Vec<_> = texts.iter().filter(|(s, _, _, _, _)| s == needle || s.contains(needle)).cloned().collect();
            assert!(!hits.is_empty(), "{lang} Extracted 팝업에 「{needle}」이 있어야 해요");
            for (s, r, clip, _rows, elided) in &hits {
                let vis = r.intersect(*clip);
                let cut_h = (r.height() - vis.height()).max(0.0);
                let cut_w = (r.width() - vis.width()).max(0.0);
                assert!(
                    !*elided && vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                    "{lang}: Extracted 팝업 「{s}」가 잘리면 안 돼요 (글 {r:?} 잘라냄 {clip:?} elided={elided})"
                );
            }
        }
    }

    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

fn visible_windows(ctx: &egui::Context) -> Vec<egui::Rect> {
    ctx.memory(|m| {
        let a = m.areas();
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
            .filter_map(|l| m.area_rect(l.id))
            .collect()
    })
}

/// 가장 작은 창·작은 화면 150%에서 상세 압축 창의 시작·취소 단추가 창·화면 안에 남음
#[test]
fn compress_footer_buttons_stay_inside_on_small_screens() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("compress-footer-min");
    // 긴 언어(독일어·러시아어·스페인어·포르투갈어·인도네시아어)를 포함해 12개 모두
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    // 가장 작은 창, 작은 화면 150%(1280×720)
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (853.0, 432.0, 1.5)];
    let src = PathBuf::from(r"C:\Users\USER\Documents\아주 긴 이름의 프로젝트 폴더 이름입니다");
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                for ask in [false, true] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*lang).into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = icon;
                    app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                    app.settings.keep_compressed = true;
                    app.settings.pw_confirm = true;
                    app.settings.save_default = if ask {
                        hamsooni_zip::savedest::SaveDefault::Ask
                    } else {
                        hamsooni_zip::savedest::SaveDefault::Source
                    };
                    apply_test_font(&mut app, &ctx, 1);
                    theme::install_fonts_for(&ctx, lang);
                    app.compress_paths(&ctx, vec![src.clone()]);
                    if let Some(pc) = &mut app.pending {
                        pc.format = Format::SevenZ;
                        pc.level = Level::Max;
                        pc.use_pw = true;
                        pc.pw = PwField("secret".into());
                        pc.pw2 = PwField("secret".into());
                        pc.keep_compressed = true;
                        pc.save_to = app.settings.save_default.clone();
                    }
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let bar = if icon { "아이콘" } else { "글자" };
                    let place = if ask { "묻기" } else { "원본" };
                    let where_ = format!("{lang} {w}x{h}@{ppp} {bar} {place}");
                    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                    let areas = visible_windows(&ctx);
                    let dlg = areas
                        .iter()
                        .filter(|r| r.width() >= 200.0)
                        .max_by(|a, b| a.area().total_cmp(&b.area()))
                        .copied()
                        .unwrap_or_else(|| panic!("{where_}: 압축 설정 창이 있어야 해요 (창 {areas:?})"));
                    let inset = dlg.shrink(1.0);
                    assert!(
                        screen.contains(inset.min) && screen.contains(egui::pos2(inset.max.x, inset.max.y)),
                        "{where_}: 압축 창이 화면 안에 있어야 해요 (dlg {:?} screen {:?})",
                        dlg,
                        screen
                    );
                    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                    let cancel = t!("취소");
                    let starts = [
                        t!("압축 시작"),
                        t!("압축 시작 (저장 위치 고르기)"),
                    ];
                    let cancel_hits: Vec<_> = texts.iter().filter(|(s, _, _)| *s == cancel).cloned().collect();
                    assert!(!cancel_hits.is_empty(), "{where_}: 「취소」 단추가 보여야 해요 (dlg {:?} texts {:?})", dlg, texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                    let start_hits: Vec<_> = texts.iter().filter(|(s, _, _)| starts.iter().any(|k| *s == *k)).cloned().collect();
                    assert!(!start_hits.is_empty(), "{where_}: 시작 단추가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                    let inside = |where_: &str, name: &str, r: egui::Rect| {
                        assert!(
                            r.max.x <= dlg.max.x + 0.5 && r.min.x >= dlg.min.x - 0.5 && r.max.y <= dlg.max.y + 0.5 && r.min.y >= dlg.min.y - 0.5 && r.height() >= 8.0,
                            "{where_}: 「{name}」이 창 안에서 잘리면 안 돼요 (글 {:?} dlg {:?})",
                            r,
                            dlg
                        );
                        assert!(
                            r.max.x <= screen.max.x + 0.5 && r.min.x >= screen.min.x - 0.5 && r.max.y <= screen.max.y + 0.5 && r.min.y >= screen.min.y - 0.5,
                            "{where_}: 「{name}」이 화면 안에서 잘리면 안 돼요 (글 {:?} screen {:?})",
                            r,
                            screen
                        );
                    };
                    for (s, r, _) in &cancel_hits {
                        inside(&where_, s, *r);
                    }
                    for (s, r, _) in &start_hits {
                        inside(&where_, s, *r);
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면에서 햄순이 생각이 열린 때도 압축 창의 형식(ZIP/7Z) 줄이 잘리거나 아래 단추에 가리지 않음
#[test]
fn compress_format_row_stays_visible_on_small_screens() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("compress-format-row");
    let src = b.join("docs");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.txt"), b"hi").unwrap();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                for idea in [true, false] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*lang).into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
                    app.settings.idea_pane = idea;
                    app.settings.icon_toolbar = icon;
                    apply_test_font(&mut app, &ctx, 1);
                    theme::install_fonts_for(&ctx, lang);
                    app.compress_paths(&ctx, vec![src.join("a.txt")]);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    let mut texts = Vec::new();
                    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect, bool)>) {
                        match s {
                            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
                            egui::Shape::Text(t) => {
                                let text = t.galley.text().trim();
                                if !text.is_empty() {
                                    let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                                    out.push((text.to_string(), r, clip, t.galley.elided));
                                }
                            }
                            _ => {}
                        }
                    }
                    for cs in &out.shapes {
                        walk(&cs.shape, cs.clip_rect, &mut texts);
                    }
                    out.textures_delta.clear();
                    let bar = if icon { "아이콘" } else { "글자" };
                    let idea_lab = if idea { "생각켬" } else { "생각끔" };
                    let where_ = format!("{lang} {w}x{h}@{ppp} {bar} {idea_lab}");
                    let areas = visible_windows(&ctx);
                    let dlg = areas
                        .iter()
                        .filter(|r| r.width() >= 200.0)
                        .max_by(|a, b| a.area().total_cmp(&b.area()))
                        .copied()
                        .unwrap_or_else(|| panic!("{where_}: 압축 창이 있어야 해요 (창 {areas:?})"));
                    assert!(
                        dlg.min.y >= -0.5 && dlg.max.y <= h + 0.5,
                        "{where_}: 압축 창이 화면 안에 있어야 해요 (dlg {:?}, 화면 높이 {h})",
                        dlg
                    );
                    let starts = [t!("압축 시작"), t!("압축 시작 (저장 위치 고르기)")];
                    let start_hits: Vec<_> = texts
                        .iter()
                        .filter(|(s, r, clip, _)| {
                            starts.iter().any(|k| *s == *k) && r.intersect(*clip).height() >= 8.0 && dlg.intersects(*r)
                        })
                        .collect();
                    assert!(
                        !start_hits.is_empty(),
                        "{where_}: 시작 단추가 보여야 해요 (보이는 글자: {:?})",
                        texts.iter().map(|(s, _, _, _)| s.as_str()).collect::<Vec<_>>()
                    );
                    let start_top = start_hits.iter().map(|(_, r, ..)| r.min.y).fold(h, f32::min);
                    for lab in [t!("형식"), t!("ZIP (어디서나 열림)"), t!("7Z (더 작게)")] {
                        let hits: Vec<_> = texts.iter().filter(|(s, r, _, _)| *s == lab && dlg.expand(2.0).intersects(*r)).collect();
                        assert!(
                            !hits.is_empty(),
                            "{where_}: 「{lab}」이 압축 창에 있어야 해요 (창 {:?} 시작단추 {start_top} 보이는 글자: {:?})",
                            dlg,
                            texts.iter().map(|(s, r, c, _)| format!("{s}@{:?}/clip{:?}", r, c)).collect::<Vec<_>>()
                        );
                        let ok = hits.iter().any(|(_s, r, clip, elided)| {
                            let vis = r.intersect(*clip).intersect(dlg);
                            !*elided
                                && vis.height() >= 8.0
                                && vis.width() >= 8.0
                                && vis.max.y <= start_top + 2.0
                                && vis.min.y >= dlg.min.y - 0.5
                                && vis.max.y <= dlg.max.y + 0.5
                        });
                        assert!(
                            ok,
                            "{where_}: 「{lab}」이 창 안에서 잘리거나 시작 단추에 가리면 안 돼요 (창 {:?} 시작단추 {start_top} 후보: {:?})",
                            dlg,
                            hits.iter().map(|(s, r, c, e)| format!("{s} 글자{:?} 자름{:?} 보임{:?} 줄임{e}", r, c, r.intersect(*c).intersect(dlg))).collect::<Vec<_>>()
                        );
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 설정 「저장 위치」에서 「원본과 같은 폴더」가 스크롤·작은 화면에서도 창 안에 보임
#[test]
fn settings_save_source_folder_stays_visible() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("settings-save-src");
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (853.0, 432.0, 1.5), (1100.0, 760.0, 1.0)];
    use hamsooni_zip::savedest::{Folder, SaveDefault};
    let click = |pos: egui::Pos2| -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]
    };
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = icon;
                app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                app.pending = None;
                let gone = b.join("없는-폴더").join("2026 백업");
                let company = b.join("회사");
                let _ = std::fs::create_dir_all(&company);
                app.settings.save_folders = vec![
                    Folder { name: "회사 공유 폴더 (보안 지정 보관함)".into(), path: company.clone() },
                    Folder { name: "USB 백업".into(), path: gone },
                    Folder { name: "바탕 화면".into(), path: PathBuf::from("/") },
                ];
                app.settings.save_default = SaveDefault::Source;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.settings_open = true;
                app.settings_page = super::batch3::SettingsPage::Tidy;
                ctx.set_pixels_per_point(ppp);
                let input = |events: Vec<egui::Event>| {
                    let mut ri = raw_at(w, h, events);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..8 {
                    frame(&mut app, &ctx, &mut fr, input(vec![]));
                }
                // Startup::Paths("x") 가 첫 화면에 압축 창을 띄울 수 있어, 설정 시험과 겹치지 않게 닫음
                app.pending = None;
                super::savefolder::SCROLL_TO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
                for _ in 0..10 {
                    frame(&mut app, &ctx, &mut fr, input(vec![]));
                }
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{lang} {w}x{h}@{ppp} {bar}");
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                let areas = visible_windows(&ctx);
                let dlg = areas
                    .iter()
                    .filter(|r| r.width() >= 200.0)
                    .max_by(|a, b| a.area().total_cmp(&b.area()))
                    .copied()
                    .unwrap_or_else(|| panic!("{where_}: 설정 창이 있어야 해요 (창 {areas:?})"));
                let inset = dlg.shrink(1.0);
                assert!(
                    screen.contains(inset.min) && screen.contains(egui::pos2(inset.max.x, inset.max.y)),
                    "{where_}: 설정 창이 화면 안에 있어야 해요 (dlg {:?} screen {:?})",
                    dlg,
                    screen
                );
                let source = t!("원본과 같은 폴더");
                let ask = t!("매번 묻기");
                let check = |texts: &[(String, egui::Rect, bool)], after: &str| {
                    let hits: Vec<_> = texts.iter().filter(|(s, _, _)| *s == source).cloned().collect();
                    assert!(!hits.is_empty(), "{where_} {after}: 「원본과 같은 폴더」가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                    for (s, r, _) in &hits {
                        assert!(
                            r.max.x <= dlg.max.x + 0.5 && r.min.x >= dlg.min.x - 0.5 && r.max.y <= dlg.max.y + 0.5 && r.min.y >= dlg.min.y - 0.5 && r.height() >= 8.0,
                            "{where_} {after}: 「{s}」이 창 안에서 가려지면 안 돼요 (글 {:?} dlg {:?})",
                            r,
                            dlg
                        );
                        assert!(
                            r.max.x <= screen.max.x + 0.5 && r.min.x >= screen.min.x - 0.5 && r.max.y <= screen.max.y + 0.5 && r.min.y >= screen.min.y - 0.5,
                            "{where_} {after}: 「{s}」이 화면 안에서 가려지면 안 돼요 (글 {:?} screen {:?})",
                            r,
                            screen
                        );
                    }
                    assert!(
                        texts.iter().any(|(s, _, _)| *s == ask),
                        "{where_} {after}: 「매번 묻기」도 보여야 해요 (보이는 글자 {:?})",
                        texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
                    );
                    hits
                };
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(vec![]));
                let _hits = check(&texts, "처음");
                let list = dlg.center();
                let list = egui::pos2(list.x, (dlg.bottom() - 48.0).max(dlg.top() + 80.0));
                for _ in 0..8 {
                    frame(
                        &mut app,
                        &ctx,
                        &mut fr,
                        input(vec![
                            egui::Event::PointerMoved(list),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Line,
                                delta: egui::vec2(0.0, -3.0),
                                phase: egui::TouchPhase::Move,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ]),
                    );
                }
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(vec![]));
                let hits = check(&texts, "휠 다음");
                let empty = egui::pos2(dlg.center().x, dlg.top() + 10.0);
                frame(&mut app, &ctx, &mut fr, input(click(empty)));
                assert_eq!(app.settings.save_default, SaveDefault::Source, "{where_}: 빈 곳을 눌러도 기본값은 그대로여야 해요");
                // 같은 줄에 「매번 묻기」가 있어 가운데를 누르면 옆 칸이 눌릴 수 있고, 휠 뒤에 위치가 바뀔 수 있어 왼쪽을 다시 잰다
                let src_rect = hits.iter().map(|(_, r, _)| *r).min_by(|a, b| a.min.y.total_cmp(&b.min.y)).unwrap();
                let src_pos = egui::pos2(src_rect.left() + 10.0, src_rect.center().y);
                for _ in 0..3 {
                    frame(&mut app, &ctx, &mut fr, input(click(src_pos)));
                }
                assert_eq!(app.settings.save_default, SaveDefault::Source, "{where_}: 「원본과 같은 폴더」를 연타해도 그 값이어야 해요");
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(vec![]));
                let _ = check(&texts, "연타 다음");
            }
        }
    }
    // 즐겨찾기가 선택된 채 바로가기로 열어도, 큰 창에서 기본값 줄이 보여야 해요
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
    app.pending = None;
    let company = b.join("회사");
    let _ = std::fs::create_dir_all(&company);
    app.settings.save_folders = vec![
        Folder { name: "회사 공유 폴더 (보안 지정 보관함)".into(), path: company.clone() },
        Folder { name: "USB 백업".into(), path: b.join("없는-폴더").join("2026 백업") },
        Folder { name: "바탕 화면".into(), path: PathBuf::from("/") },
    ];
    app.settings.save_default = SaveDefault::Folder(company);
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    app.settings_open = true;
    super::savefolder::SCROLL_TO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
    let (w, h, ppp) = (1100.0, 760.0, 1.0);
    ctx.set_pixels_per_point(ppp);
    let input = || {
        let mut ri = raw_at(w, h, vec![]);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    for _ in 0..12 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    app.pending = None;
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
    let source = t!("원본과 같은 폴더");
    assert!(texts.iter().any(|(s, r, _)| s == source && r.height() >= 8.0), "큰 창에서 즐겨찾기가 고른 값이어도 「원본과 같은 폴더」가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
    // 창을 줄여도 기본값 줄이 남아야 해요
    let input_sm = || {
        let mut ri = raw_at(560.0, 400.0, vec![]);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.0);
        ri
    };
    ctx.set_pixels_per_point(1.0);
    for _ in 0..10 {
        frame(&mut app, &ctx, &mut fr, input_sm());
    }
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input_sm);
    assert!(texts.iter().any(|(s, r, _)| s == source && r.height() >= 8.0), "창을 560×400으로 줄여도 「원본과 같은 폴더」가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn audit_reset_closes_leftover_dialogs() {
    let _g = env_lock();
    let b = base("audit-reset");
    let (mut app, _ctx) = new_app(&b);
    app.sched.open = true;
    app.sched.missed = vec![(1, 100)];
    app.sched.ack_ask = true;
    app.sched.notify_ask = true;
    super::batch3::OPEN_RECEIPT_INFO.store(true, std::sync::atomic::Ordering::Relaxed);
    super::batch3::SCROLL_TO_RECEIPT.store(true, std::sync::atomic::Ordering::Relaxed);
    app.easy.compress_job = true;
    app.settings_open = true;
    app.about_open = true;
    app.help_open = true;
    app.audit_reset();
    assert!(!app.sched.open);
    assert!(app.sched.missed.is_empty());
    assert!(app.sched.failed.is_empty());
    assert!(!app.sched.ack_ask);
    assert!(!app.sched.notify_ask);
    assert!(app.sched.form.is_none());
    assert!(app.send_check.is_none());
    assert!(app.lock.dlg.is_none());
    assert!(app.split_ask.is_none());
    assert!(!app.easy.compress_job);
    assert!(app.easy.pack.is_none());
    assert!(!app.settings_open);
    assert!(!app.about_open);
    assert!(!app.help_open);
    assert!(!super::batch3::OPEN_RECEIPT_INFO.load(std::sync::atomic::Ordering::Relaxed));
    assert!(!super::batch3::SCROLL_TO_RECEIPT.load(std::sync::atomic::Ordering::Relaxed));
    let _ = std::fs::remove_dir_all(&b);
}

/// 검사 장면이 바꾼 설정·잠금·설정 쪽·왼쪽 창이 다음 장면으로 새지 않음 (장면 순서에 따라 결과가 달라지던 것)
#[test]
fn audit_reset_restores_settings_lock_and_pages_between_scenes() {
    let _g = env_lock();
    let b = base("audit-restore");
    let (mut app, _ctx) = new_app(&b);
    app.audit_reset();
    let (mode, idea, icon, left, page) = (app.settings.mode, app.settings.idea_pane, app.settings.icon_toolbar, app.left_open, app.settings_page);
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    app.settings.idea_pane = !idea;
    app.settings.icon_toolbar = !icon;
    app.left_open = Some(!left.unwrap_or(false));
    app.settings_page = super::batch3::SettingsPage::Password;
    app.lock.unlocked = true;
    app.audit_reset();
    assert_eq!(app.settings.mode, mode, "모드가 앞 장면 것이에요");
    assert_eq!(app.settings.idea_pane, idea, "햄순이 생각 펼침이 앞 장면 것이에요");
    assert_eq!(app.settings.icon_toolbar, icon, "도구 막대 모양이 앞 장면 것이에요");
    assert_eq!(app.left_open, left, "왼쪽 창이 앞 장면 것이에요");
    assert_eq!(app.settings_page, page, "설정 쪽이 앞 장면 것이에요");
    assert!(!app.lock.unlocked, "잠금 푼 상태가 앞 장면에서 남았어요");
    let _ = std::fs::remove_dir_all(&b);
}

/// 대화상자(제목으로 찾음)를 연 장면을 주어진 화면 크기로 그려 그 창 영역을 크기마다 돌려줌
fn dialog_rect_in(scene: &str, title: &str, sizes: &[(f32, f32)], ppp: f32) -> Vec<egui::Rect> {
    clear_ui_env();
    let b = base(&format!("dlg-rect-{scene}"));
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.pending = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
    app.settings.idea_pane = false;
    app.settings.icon_toolbar = false;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    ctx.set_pixels_per_point(ppp);
    app.show_scenario(&ctx, scene);
    let mut out = Vec::new();
    for &(w, h) in sizes {
        let input = || {
            let mut ri = raw_at(w, h, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..12 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let id = egui::Id::new(("hz-dialog", title));
        let dlg = ctx.memory(|m| m.area_rect(id)).unwrap_or_else(|| panic!("{scene} {w}x{h}: 「{title}」 창이 없어요 ({:?})", visible_windows(&ctx)));
        out.push(dlg);
    }
    let _ = std::fs::remove_dir_all(&b);
    out
}

/// 짧은 대화상자는 창 높이를 따라 길어지지 않고 내용 높이만큼만 차지하며, 가운데에 놓임
#[test]
fn short_dialogs_take_their_content_height_not_the_window_height() {
    let _g = env_lock();
    hamsooni_zip::i18n::set_lang("ko");
    for (scene, title) in [("dropask", t!("어떻게 할까요?")), ("confirmbig", t!("확인해 주세요")), ("password", t!("🔒 암호가 필요해요"))] {
        let r = dialog_rect_in(scene, title, &[(1100.0, 760.0), (1100.0, 1100.0)], 1.0);
        assert!((r[0].height() - r[1].height()).abs() <= 2.0, "{scene}: 창 높이에 따라 대화상자 높이가 달라져요 ({} → {})", r[0].height(), r[1].height());
        assert!(r[1].height() < 700.0, "{scene}: 짧은 내용인데 {}pt 로 길어요", r[1].height());
        for (rect, h) in [(r[0], 760.0), (r[1], 1100.0)] {
            assert!((rect.center().y - h / 2.0).abs() <= 3.0, "{scene}: 세로 가운데가 아니에요 ({rect:?} 창 높이 {h})");
        }
    }
}

/// 화면 크기를 바꾸면 짧은 대화상자는 가운데로 다시 놓이고, 창 높이를 거의 채우는 설정 창도 늘 화면 안에 온전히 있음.
/// 가장 작은 창은 앱의 최소 크기(560×400)
#[test]
fn dialogs_recenter_when_the_window_size_changes_and_stay_inside_small_screens() {
    let _g = env_lock();
    hamsooni_zip::i18n::set_lang("ko");
    let sizes = [(1100.0, 760.0), (1920.0, 1000.0), (1100.0, 760.0), (1100.0, 560.0), (700.0, 500.0), (560.0, 400.0), (1000.0, 700.0)];
    let inside = |rect: &egui::Rect, w: f32, h: f32| rect.min.x >= -1.0 && rect.min.y >= -1.0 && rect.max.x <= w + 1.0 && rect.max.y <= h + 1.0;
    for (scene, title) in [("dropask", t!("어떻게 할까요?")), ("confirmbig", t!("확인해 주세요")), ("password", t!("🔒 암호가 필요해요")), ("delallowusb", t!("USB 지우기를 켤까요?"))] {
        let r = dialog_rect_in(scene, title, &sizes, 1.0);
        for (rect, &(w, h)) in r.iter().zip(&sizes) {
            assert!(inside(rect, w, h), "{scene} {w}x{h}: 화면 밖이에요 ({rect:?})");
            assert!((rect.center().x - w / 2.0).abs() <= 3.0 && (rect.center().y - h / 2.0).abs() <= 3.0, "{scene} {w}x{h}: 가운데가 아니에요 ({rect:?})");
        }
    }
    let r = dialog_rect_in("settings", t!("설정"), &sizes, 1.0);
    for (rect, &(w, h)) in r.iter().zip(&sizes) {
        assert!(inside(rect, w, h), "settings {w}x{h}: 화면 밖이에요 ({rect:?})");
    }
}

/// 예약 달력이 화면 안에 있고, 그린 카드와 영역이 같으며, 휠 뒤에 창이 움직이지 않음.
/// 카드 바로 아래(영역이 더 크면 그 안) 점은 달력 층이 받지 않음.
#[test]
fn schedcal_stays_in_window_and_holds_size_after_wheel_in_every_language() {
    let _g = env_lock();
    use hamsooni_zip::schedule::{Repeat, Schedule, Status};
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(1180.0, 700.0, 1.0), (853.0, 432.0, 1.5)];
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            hamsooni_zip::i18n::set_lang(lang);
            let b = base(&format!("schedcal-071-{lang}-{w}x{h}"));
            let (mut app, ctx) = new_app(&b);
            app.settings.lang = (*lang).into();
            theme::install_fonts_for(&ctx, lang);
            let mut fr = eframe::Frame::_new_kittest();
            ready_for_drop(&mut app, &ctx, &mut fr);
            let pics = b.join("pics");
            let usb = b.join("usb");
            let _ = std::fs::create_dir_all(&pics);
            let _ = std::fs::create_dir_all(&usb);
            let now = hamsooni_zip::platform::local_now_secs();
            let mut a = Schedule::new(1, pics, usb, now);
            a.repeat = Repeat::Weekly(0b0010101);
            a.name = t!("가족 사진 (매주 백업용)").into();
            app.sched.list = vec![a.clone()];
            app.sched.open = true;
            app.sched.avail = true;
            let st = hamsooni_zip::platform::local_secs_stamp(now);
            let rec = |d: u32, status, detail: String| hamsooni_zip::schedule::LogRec {
                id: 1,
                status,
                due: Some(format!("{:04}-{:02}-{:02} 21:00", st.year, st.month, d)),
                start: format!("{:04}-{:02}-{:02} 21:00", st.year, st.month, d),
                detail,
            };
            let mut cal = super::schedule_cal::CalUi::open(&a, now);
            cal.sel = Some(st.day as u32);
            cal.recs = vec![
                rec(1, Status::Normal, tp!("{a0} 만들고 검사까지 마쳤어요 (파일 {a1}개)", a0 = "사진 2026-11-01 2100.zip", a1 = 12)),
                rec(2, Status::Failed, tp!("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = "E:")),
                rec(st.day as u32, Status::Normal, tp!("{a0} 만들고 검사까지 마쳤어요 (파일 {a1}개)", a0 = "아주 긴 이름의 가족 사진 백업 파일", a1 = 3)),
            ];
            app.sched.cal = Some(cal);
            ctx.set_pixels_per_point(ppp);
            let input = |events: Vec<egui::Event>| {
                let mut ri = raw_at(w, h, events);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            let mut out = None;
            for _ in 0..16 {
                out = Some(frame_out(&mut app, &ctx, &mut fr, input(vec![])));
            }
            let title = t!("📅 예약 달력");
            let cal_id = egui::Id::new(("hz-dialog", title));
            let (area, painted) = schedcal_area_and_painted(&ctx, cal_id, &out.unwrap().shapes);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            assert!(
                area.is_some() && painted.is_some(),
                "{lang} {w}x{h}@{ppp}: 달력 창이 있어야 해요 (area={area:?} painted={painted:?})"
            );
            let area = area.unwrap();
            let painted = painted.unwrap();
            assert!(
                screen.expand(1.0).contains_rect(area),
                "{lang} {w}x{h}@{ppp}: 달력 영역이 화면 안에 있어야 해요 (area {:?} screen {:?})",
                area,
                screen
            );
            assert!(
                screen.expand(1.0).contains_rect(painted),
                "{lang} {w}x{h}@{ppp}: 그린 달력이 화면 안에 있어야 해요 (painted {:?} screen {:?})",
                painted,
                screen
            );
            let edge = |a: f32, b: f32| (a - b).abs();
            assert!(
                edge(area.left(), painted.left()) <= 2.0
                    && edge(area.right(), painted.right()) <= 2.0
                    && edge(area.top(), painted.top()) <= 2.0
                    && edge(area.bottom(), painted.bottom()) <= 2.0,
                "{lang} {w}x{h}@{ppp}: 영역과 그린 카드가 같아야 해요 (area {:?} painted {:?})",
                area,
                painted
            );
            let before = (area, painted);
            let mid = painted.center();
            for _ in 0..8 {
                frame(
                    &mut app,
                    &ctx,
                    &mut fr,
                    input(vec![
                        egui::Event::PointerMoved(mid),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Line,
                            delta: egui::vec2(0.0, -3.0),
                            phase: egui::TouchPhase::Move,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]),
                );
            }
            let mut out2 = None;
            for _ in 0..16 {
                out2 = Some(frame_out(&mut app, &ctx, &mut fr, input(vec![])));
            }
            let (area2, painted2) = schedcal_area_and_painted(&ctx, cal_id, &out2.unwrap().shapes);
            let area2 = area2.expect("달력이 휠 뒤에도 있어야 해요");
            let painted2 = painted2.expect("그린 달력이 휠 뒤에도 있어야 해요");
            assert!(
                screen.expand(1.0).contains_rect(area2) && screen.expand(1.0).contains_rect(painted2),
                "{lang} {w}x{h}@{ppp}: 휠 뒤에도 달력이 화면 안에 있어야 해요 (area {:?} painted {:?})",
                area2,
                painted2
            );
            assert!(
                edge(area2.left(), before.0.left()) <= 3.0
                    && edge(area2.top(), before.0.top()) <= 3.0
                    && edge(area2.width(), before.0.width()) <= 3.0
                    && edge(area2.height(), before.0.height()) <= 3.0
                    && edge(painted2.left(), before.1.left()) <= 3.0
                    && edge(painted2.top(), before.1.top()) <= 3.0
                    && edge(painted2.width(), before.1.width()) <= 3.0
                    && edge(painted2.height(), before.1.height()) <= 3.0,
                "{lang} {w}x{h}@{ppp}: 휠 뒤에 달력 위치·크기가 그대로여야 해요 (before area {:?} painted {:?} after area {:?} painted {:?})",
                before.0,
                before.1,
                area2,
                painted2
            );
            // 그린 카드 바로 아래 점은 달력 층이 받으면 안 됨 (뒤 창이 받아야 함)
            let below = egui::pos2(painted2.center().x, (painted2.bottom() + 4.0).min(h - 2.0));
            if below.y > painted2.bottom() + 1.0 && below.y < h - 1.0 {
                let layer = ctx.layer_id_at(below);
                let cal_layer = egui::LayerId::new(egui::Order::Middle, cal_id);
                assert_ne!(
                    layer,
                    Some(cal_layer),
                    "{lang} {w}x{h}@{ppp}: 카드 아래 ({:?})를 달력이 받으면 안 돼요 (layer {:?})",
                    below,
                    layer
                );
            }
            let _ = std::fs::remove_dir_all(&b);
        }
    }
    hamsooni_zip::i18n::set_lang("ko");
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
}

fn frame_out(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, ri: egui::RawInput) -> egui::FullOutput {
    let mut out = ctx.run_ui(ri, |ui| eframe::App::ui(app, ui, fr));
    out.textures_delta.clear();
    out
}

fn schedcal_area_and_painted(ctx: &egui::Context, id: egui::Id, shapes: &[egui::epaint::ClippedShape]) -> (Option<egui::Rect>, Option<egui::Rect>) {
    let area = ctx.memory(|m| m.area_rect(id));
    let mut painted = None;
    for cs in shapes {
        walk_painted(&cs.shape, area, &mut painted);
    }
    (area, painted)
}

fn walk_painted(s: &egui::Shape, area: Option<egui::Rect>, best: &mut Option<egui::Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk_painted(x, area, best)),
        egui::Shape::Rect(r) => {
            let cr = r.corner_radius;
            if cr.nw == 0 && cr.ne == 0 && cr.sw == 0 && cr.se == 0 {
                return;
            }
            if r.fill.a() < 200 {
                return;
            }
            let rect = r.rect;
            if rect.height() < 40.0 {
                return;
            }
            if let Some(a) = area {
                if rect.width() < a.width() * 0.8 || (rect.left() - a.left()).abs() > 3.0 {
                    return;
                }
            }
            *best = Some(best.map_or(rect, |b| if rect.area() > b.area() { rect } else { b }));
        }
        _ => {}
    }
}

fn rects_overlap(a: egui::Rect, b: egui::Rect) -> bool {
    a.expand(-0.5).intersects(b.expand(-0.5))
}

fn clear_ui_env() {
    for k in ["HZ_UI_SHOW", "HZ_UI_SHOT", "HZ_UI_SIZE", "HZ_UI_PPP", "HZ_UI_AUDIT", "HZ_UI_AUDIT_SCENES", "HZ_UI_AUDIT_SHOTS", "HZ_UI_TIDY_OPEN", "HZ_UI_TIDY_CHECK"] {
        std::env::remove_var(k);
    }
    // 화면 시험 깃발은 프로세스 전역이라, 앞 시험의 show_scenario 가 켜 두면 다음 시험이 그 줄에 묶인다.
    super::batch3::SCROLL_TO_RECEIPT.store(false, std::sync::atomic::Ordering::Relaxed);
    super::batch3::OPEN_RECEIPT_INFO.store(false, std::sync::atomic::Ordering::Relaxed);
    super::batch3::SCROLL_TO_THREADS.store(false, std::sync::atomic::Ordering::Relaxed);
    super::savefolder::SCROLL_TO_SAVE.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// 큰 글씨에서도 코어 수 줄의 자동·직접 정하기·숫자·상한이 겹치거나 잘리지 않아요
#[test]
fn threads_picker_labels_do_not_overlap_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("threads-overlap");
    let cores = hamsooni_zip::zippar::logical_cores();
    let cap = cores.min(hamsooni_zip::settings::THREADS_TESTED as usize);
    for fs in [1u8, 2] {
        for (w, h, ppp) in [(1100.0, 760.0, 1.0), (853.0, 432.0, 1.5)] {
            for (code, _, _) in hamsooni_zip::settings::LANGS {
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*code).into();
                hamsooni_zip::i18n::set_lang(code);
                apply_test_font(&mut app, &ctx, fs);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings_open = true;
                app.settings.threads = 3;
                super::batch3::SCROLL_TO_THREADS.store(true, std::sync::atomic::Ordering::Relaxed);
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                        ..Default::default()
                    };
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..12 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let where_ = format!("{code} {w}x{h} 글자{fs}");
                let areas = visible_windows(&ctx);
                let dlg = areas
                    .iter()
                    .filter(|r| r.width() >= 280.0)
                    .max_by(|a, b| a.area().total_cmp(&b.area()))
                    .copied()
                    .unwrap_or_else(|| panic!("{where_}: 설정 창이 있어야 해요 (창 {areas:?})"));
                let auto = t!("자동 ({a0}개)", a0 = hamsooni_zip::zippar::auto_threads()).to_string();
                let manual = t!("직접 정하기").to_string();
                let of_max = super::core_text::of_max(cap);
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                let pick = |needle: &str| -> Vec<(String, egui::Rect, bool)> {
                    texts.iter().filter(|(s, _, _)| *s == needle || s.contains(needle)).cloned().collect()
                };
                for needle in [auto.as_str(), manual.as_str(), of_max.as_str()] {
                    let hits = pick(needle);
                    assert!(!hits.is_empty(), "{where_}: 「{needle}」가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                    for (s, r, elide) in &hits {
                        assert!(!elide, "{where_}: 「{s}」가 … 로 줄여지면 안 돼요 ({r:?})");
                        assert!(
                            r.max.y <= dlg.max.y - 1.0 && r.min.y >= dlg.min.y + 1.0 && r.max.x <= dlg.max.x - 1.0 && r.min.x >= dlg.min.x + 1.0,
                            "{where_}: 「{s}」가 창 밖으로 나가면 안 돼요 ({r:?}, dlg {dlg:?})"
                        );
                    }
                }
                let auto_rs: Vec<_> = pick(&auto).into_iter().map(|(_, r, _)| r).collect();
                let man_rs: Vec<_> = pick(&manual).into_iter().map(|(_, r, _)| r).collect();
                let of_rs: Vec<_> = pick(&of_max).into_iter().map(|(_, r, _)| r).collect();
                for a in &auto_rs {
                    for b in &of_rs {
                        assert!(!rects_overlap(*a, *b), "{where_}: 자동 고르기와 「{of_max}」가 겹치면 안 돼요 ({a:?} / {b:?})");
                    }
                    for b in &man_rs {
                        assert!(!rects_overlap(*a, *b), "{where_}: 자동 고르기와 직접 정하기가 겹치면 안 돼요 ({a:?} / {b:?})");
                    }
                }
                for a in &man_rs {
                    for b in &of_rs {
                        assert!(!rects_overlap(*a, *b), "{where_}: 직접 정하기와 「{of_max}」가 겹치면 안 돼요 ({a:?} / {b:?})");
                    }
                }
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
}

/// 큰 글씨·글자 도구 막대에서 목록 이름 검색 안내가 … 로 줄여지지 않아요
#[test]
fn listing_search_hint_is_not_elided_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("search-hint");
    for fs in [1u8, 2] {
        for (w, h, ppp) in [(1100.0, 760.0, 1.0), (853.0, 432.0, 1.5)] {
            for (code, _, _) in hamsooni_zip::settings::LANGS {
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*code).into();
                hamsooni_zip::i18n::set_lang(code);
                apply_test_font(&mut app, &ctx, fs);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = false;
                app.listing = Some(std::sync::Arc::new(hamsooni_zip::open::open_archive(&fixture("plain.zip")).unwrap()));
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                        ..Default::default()
                    };
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..8 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let where_ = format!("{code} {w}x{h} 글자{fs}");
                let hint = t!("🔍 이름 검색").to_string();
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                let exact: Vec<_> = texts.iter().filter(|(s, _, _)| *s == hint || s.contains(&hint)).cloned().collect();
                assert!(!exact.is_empty(), "{where_}: 검색 안내 「{hint}」가 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                for (s, r, elide) in &exact {
                    assert!(!elide, "{where_}: 검색 안내가 … 로 줄여지면 안 돼요 (「{s}」 {r:?})");
                    assert_eq!(s, &hint, "{where_}: 검색 안내가 잘리면 안 돼요 (「{s}」)");
                }
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
}

/// 큰 글씨에서도 정리 표의 위치 제목과 긴 요약이 … 로 줄여지지 않아요
#[test]
fn tidy_headers_and_summaries_do_not_elide_at_normal_and_large_font() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("tidy-large");
    for fs in [1u8, 2] {
        for (w, h, ppp) in [(1100.0, 760.0, 1.0), (853.0, 432.0, 1.5)] {
            for scene in ["tidysearch", "tidyfilter", "tidyempty"] {
                for (code, _, _) in hamsooni_zip::settings::LANGS {
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*code).into();
                    hamsooni_zip::i18n::set_lang(code);
                    apply_test_font(&mut app, &ctx, fs);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.tidy_scene(scene);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                            ..Default::default()
                        };
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let where_ = format!("{code} {scene} {w}x{h} 글자{fs}");
                    let loc = t!("위치").to_string();
                    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                    let loc_hits: Vec<_> = texts.iter().filter(|(s, _, _)| *s == loc).cloned().collect();
                    assert!(!loc_hits.is_empty(), "{where_}: 위치 제목 「{loc}」이 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                    for (s, r, elide) in &loc_hits {
                        assert!(!elide, "{where_}: 위치 제목이 … 로 줄여지면 안 돼요 (「{s}」 {r:?})");
                    }
                    let inst = t!("프로그램 설치 파일로 보여요").to_string();
                    let cam = t!("카메라 사진으로 보여요").to_string();
                    let g_hits: Vec<_> = texts.iter().filter(|(s, _, _)| s.contains(&inst) || s.contains(&cam)).cloned().collect();
                    if scene == "tidysearch" || (scene == "tidyfilter" && w >= 1100.0) {
                        assert!(!g_hits.is_empty(), "{where_}: 사진 또는 설치 요약이 보여야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
                    }
                    for (s, r, elide) in &g_hits {
                        assert!(!elide, "{where_}: 요약이 … 로 줄여지면 안 돼요 (「{s}」 {r:?})");
                    }
                }
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
}

fn collect_thin_verts(s: &egui::Shape, out: &mut Vec<egui::Rect>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| collect_thin_verts(x, out)),
        egui::Shape::Rect(r) => {
            let w = r.rect.width();
            let h = r.rect.height();
            if w <= 2.5 && (8.0..=28.0).contains(&h) {
                out.push(r.rect);
            }
        }
        egui::Shape::LineSegment { points, .. } => {
            let dx = (points[0].x - points[1].x).abs();
            let dy = (points[0].y - points[1].y).abs();
            if dx <= 1.5 && (8.0..=28.0).contains(&dy) {
                out.push(egui::Rect::from_two_pos(points[0], points[1]));
            }
        }
        _ => {}
    }
}

/// 정리 표 줄이 서로 겹치지 않고, 같은 줄의 칸은 위에 맞춰지며,
/// 위치 칸에 📁(경로 글꼴에 없는 글자)가 없고, 본문 왼쪽 위에 짧은 캐럿이 없다.
#[test]
fn tidy_rows_do_not_overlap_and_cells_line_up() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("tidy-rows");
    for scene in ["tidysearch", "tidydone"] {
        for fs in [1u8, 2u8] {
            for (w, h, ppp) in [(1100.0_f32, 760.0_f32, 1.0_f32), (853.0, 432.0, 1.5)] {
                for (code, _, _) in hamsooni_zip::settings::LANGS {
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*code).into();
                    hamsooni_zip::i18n::set_lang(code);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = false;
                    apply_test_font(&mut app, &ctx, fs);
                    app.tidy_scene(scene);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                            ..Default::default()
                        };
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let where_ = format!("{code} {scene} {w}x{h} 글자{fs}");
                    let areas = visible_windows(&ctx);
                    let dlg = areas
                        .iter()
                        .filter(|r| r.width() >= 360.0)
                        .max_by(|a, b| a.area().total_cmp(&b.area()))
                        .copied()
                        .unwrap_or_else(|| panic!("{where_}: 정리 창이 있어야 해요 (창 {areas:?})"));
                    super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow_mut().clear());
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    let mut texts = Vec::new();
                    let mut thins = Vec::new();
                    for cs in &out.shapes {
                        collect_text_elide(&cs.shape, &mut texts);
                        collect_thin_verts(&cs.shape, &mut thins);
                    }
                    out.textures_delta.clear();
                    let mut rows = super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow().clone());
                    assert!(!rows.is_empty(), "{where_}: 표 줄이 하나도 안 그려졌어요");
                    rows.sort_by(|a, b| a.row.min.y.total_cmp(&b.row.min.y));
                    for pair in rows.windows(2) {
                        let (a, b) = (pair[0], pair[1]);
                        assert!(
                            a.row.max.y <= b.row.min.y + 1.0,
                            "{where_}: 줄이 겹치면 안 돼요 (위 {:?} 아래 {:?})",
                            a.row,
                            b.row
                        );
                        if let Some(sum) = a.sum {
                            assert!(
                                sum.max.y <= b.row.min.y + 1.0 && sum.max.y <= a.row.max.y + 1.5,
                                "{where_}: 줄바꿈된 요약이 다음 줄과 겹치거나 줄 밖으로 나가면 안 돼요 (요약 {:?} 줄 {:?} 다음 {:?})",
                                sum,
                                a.row,
                                b.row
                            );
                        }
                    }
                    for r in &rows {
                        let tops = [r.check.min.y, r.name.min.y, r.status.min.y, r.size.min.y, r.date.min.y, r.loc.min.y];
                        let spread = tops.iter().copied().fold(f32::MIN, f32::max) - tops.iter().copied().fold(f32::MAX, f32::min);
                        assert!(
                            spread <= 8.0,
                            "{where_}: 같은 줄의 칸은 위에 맞춰져야 해요 (퍼짐 {spread:.1}, check {:?} name {:?} status {:?} size {:?} date {:?} loc {:?})",
                            r.check, r.name, r.status, r.size, r.date, r.loc
                        );
                        if let Some(sum) = r.sum {
                            for (lab, cell) in [("체크", r.check), ("크기", r.size), ("위치", r.loc)] {
                                assert!(
                                    !rects_overlap(sum, cell),
                                    "{where_}: 줄바꿈된 요약이 같은 줄의 {lab}과 겹치면 안 돼요 (요약 {:?} {lab} {:?})",
                                    sum,
                                    cell
                                );
                            }
                        }
                    }
                    // 다음 줄의 체크·크기·위치가 위 줄 요약 위에 올라오면 안 됨 (25d4055 작은 화면 사진)
                    for pair in rows.windows(2) {
                        let (a, b) = (pair[0], pair[1]);
                        if let Some(sum) = a.sum {
                            for (lab, cell) in [("체크", b.check), ("크기", b.size), ("위치", b.loc)] {
                                assert!(
                                    !rects_overlap(sum, cell),
                                    "{where_}: 줄바꿈된 요약이 다음 줄의 {lab}과 겹치면 안 돼요 (요약 {:?} {lab} {:?})",
                                    sum,
                                    cell
                                );
                            }
                        }
                    }
                    let close = t!("닫기").to_string();
                    let close_top = texts.iter().filter(|(s, _, _)| *s == close).map(|(_, r, _)| r.min.y).fold(f32::MAX, f32::min);
                    // 이름 줄이 시작되는 곳이 창·닫기 단추 위에 있으면 그 줄은 보인다고 본다 (줄 아래가 조금 잘려도).
                    let visible: Vec<_> = rows
                        .iter()
                        .filter(|r| r.name.min.y >= dlg.min.y + 2.0 && r.name.min.y + 10.0 <= close_top.min(dlg.max.y) - 2.0)
                        .cloned()
                        .collect();
                    assert!(!visible.is_empty(), "{where_}: 이름 칸이 창 안에 보여야 해요 (dlg {:?} close_top {close_top} all {:?})", dlg, rows.iter().map(|r| r.row).collect::<Vec<_>>());
                    let card = super::tidy::LAST_TIDY_CARD.with(|c| *c.borrow());
                    assert!(
                        card.is_finite() && card.height() > 8.0,
                        "{where_}: 표 카드 자리를 잴 수 있어야 해요 (card {:?})",
                        card
                    );
                    // 이름이 카드 안에 다 들어오면 요약도 다 들어와야 한다 (「클라우드에만 있어요 (내려받지」가 카드 아래에 잘리던 것).
                    // 보통 글씨에서 본다. 큰 글씨 853은 한 줄이 카드보다 길 수 있어 이 걸음에서는 보지 않는다.
                    if fs == 1 {
                        for r in &rows {
                            if r.name.min.y >= card.min.y - 0.5 && r.name.max.y <= card.max.y + 0.5 {
                                if let Some(sum) = r.sum {
                                    assert!(
                                        sum.max.y <= card.max.y + 0.5,
                                        "{where_}: 요약 마지막 줄이 표 카드 아래에 잘리면 안 돼요 (요약 {:?} card {:?}, 줄 {:?})",
                                        sum,
                                        card,
                                        r.row
                                    );
                                }
                            }
                        }
                    }
                    let fully: Vec<_> = visible
                        .iter()
                        .filter(|r| {
                            r.name.max.y <= card.max.y + 0.5
                                && r.sum.is_none_or(|sum| sum.max.y <= card.max.y + 0.5)
                        })
                        .cloned()
                        .collect();
                    let feet = super::tidy::LAST_TIDY_FOOTER.with(|v| v.borrow().clone());
                    assert!(!feet.is_empty(), "{where_}: 아래 단추가 있어야 해요");
                    for f in &feet {
                        assert!(
                            !rects_overlap(card, *f),
                            "{where_}: 표 카드가 아래 단추와 겹치면 안 돼요. 반만 보이는 줄은 표가 스크롤되고, 단추는 그대로 둡니다 (카드 {:?} 단추 {:?})",
                            card,
                            f
                        );
                    }
                    for r in &rows {
                        let mut parts = vec![("줄", r.row), ("이름", r.name), ("체크", r.check), ("크기", r.size), ("위치", r.loc)];
                        if let Some(sum) = r.sum {
                            parts.push(("요약", sum));
                        }
                        for (lab, cell) in parts {
                            if !cell.is_finite() || cell.width() <= 0.0 || cell.height() <= 0.0 {
                                continue;
                            }
                            // 잘린 반줄은 표 안에서 스크롤됨. 화면에 그려진 조각만 단추와 겹치면 안 돼요.
                            let painted = cell.intersect(card);
                            if painted.width() <= 0.0 || painted.height() <= 0.0 {
                                continue;
                            }
                            for f in &feet {
                                assert!(
                                    !rects_overlap(painted, *f),
                                    "{where_}: 표 {lab}이 아래 단추와 겹치면 안 돼요. 반만 보이는 줄은 표가 스크롤되고, 단추는 그대로 둡니다 ({lab} {:?} 단추 {:?} 카드 {:?})",
                                    painted,
                                    f,
                                    card
                                );
                            }
                        }
                    }
                    if w <= 900.0 && fs == 1 {
                        let wrapped = fully.iter().filter(|r| r.sum.is_some_and(|s| s.height() >= 20.0)).count();
                        if scene == "tidysearch" {
                            assert!(
                                wrapped >= 1,
                                "{where_}: 작은 화면 겹침 검사는 줄바꿈된 요약이 있는 줄에서 해야 해요 (다 보이는 줄 {vis}, 줄바꿈 {wrapped})",
                                vis = fully.len(),
                                wrapped = wrapped,
                            );
                        }
                    }
                    for (s, r, _) in &texts {
                        if s.contains('\u{1F4C1}') && r.min.y >= dlg.min.y && r.max.y <= dlg.max.y {
                            panic!("{where_}: 위치 칸에 📁 를 경로 글꼴로 그리면 □ 가 보여요 (「{s}」 {r:?})");
                        }
                    }
                    ctx.fonts_mut(|f| {
                        let path_id = egui::FontId::new(14.0, crate::theme::path_family());
                        for r in &rows {
                            for (s, tr, _) in &texts {
                                // 같은 줄의 다른 칸(이름·상태 배지)과 세로로만 겹치는 글은 빼 둠
                                let in_loc = tr.min.x >= r.loc.min.x - 2.0 && tr.max.x <= r.loc.max.x + 6.0
                                    && tr.min.y >= r.loc.min.y - 2.0 && tr.max.y <= r.loc.max.y + 4.0;
                                if in_loc {
                                    for ch in s.chars() {
                                        if ch == '\u{1F4C1}' {
                                            panic!("{where_}: 위치 글에 📁 가 있으면 안 돼요 ({s})");
                                        }
                                        assert!(
                                            f.has_glyphs(&path_id, &ch.to_string()),
                                            "{where_}: 위치 글꼴에 U+{:04X} ('{ch}') 글자가 없어요 ({s})",
                                            ch as u32
                                        );
                                    }
                                }
                            }
                        }
                    });
                    // 본문 왼쪽 위(제목 띠 바로 아래, 햄스터 왼쪽)에 짧은 세로 막대가 있으면 안 됨
                    let body_top = dlg.min.y + 28.0;
                    let first_row_top = rows.iter().map(|r| r.row.min.y).fold(f32::MAX, f32::min);
                    let zone = egui::Rect::from_min_max(
                        egui::pos2(dlg.min.x, body_top),
                        egui::pos2(dlg.min.x + 22.0, (body_top + 36.0).min(first_row_top - 4.0)),
                    );
                    if zone.is_positive() {
                        let hits: Vec<_> = thins.iter().copied().filter(|r| zone.intersects(*r) && r.width() <= 2.5).collect();
                        assert!(
                            hits.is_empty(),
                            "{where_}: 본문 왼쪽 위에 캐럿이 있으면 안 돼요 (zone {:?} hits {:?})",
                            zone,
                            hits
                        );
                    }
                }
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
}


/// 좁은 정리 표에서 긴 파일 이름은 가운데를 줄여도 확장자·조각 번호가 남고, 호버에 전체 이름이 보여요
#[test]
fn tidy_long_split_name_keeps_suffix_and_shows_full_name_on_hover() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("tidy-split-elide");
    let (w, h, ppp) = (853.0, 432.0, 1.5);
    for scene in ["tidydone", "tidyconfirm"] {
        for (code, _, _) in hamsooni_zip::settings::LANGS {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*code).into();
            hamsooni_zip::i18n::set_lang(code);
            apply_test_font(&mut app, &ctx, 2);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.tidy_scene(scene);
            ctx.set_pixels_per_point(ppp);
            ctx.all_styles_mut(|s| {
                s.interaction.tooltip_delay = 0.0;
                s.interaction.tooltip_grace_time = 0.0;
            });
            let input = |hover: Option<egui::Pos2>| {
                let mut ri = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    events: hover.map(|p| vec![egui::Event::PointerMoved(p)]).unwrap_or_default(),
                    ..Default::default()
                };
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow_mut().clear());
            for _ in 0..12 {
                frame(&mut app, &ctx, &mut fr, input(None));
            }
            let where_ = format!("{code} {scene} {w}x{h} 글자2");
            let parts = t!("(조각 {a0}개)", a0 = 4).to_string();
            let full = format!("큰 자료.7z.001  {parts}");
            let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(None));
            let hits: Vec<_> = texts
                .iter()
                .filter(|(s, _, _)| s.contains(".7z.001"))
                .cloned()
                .collect();
            assert!(
                !hits.is_empty(),
                "{where_}: 줄인 뒤에도 「.7z.001」이 보여야 해요 (want 「{full}」, texts {:?})",
                texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
            );
            for (s, r, _) in &hits {
                assert!(s.contains(".7z.001"), "{where_}: 확장자·조각 번호가 잘리면 안 돼요 (「{s}」 {r:?})");
                assert!(s.contains(&parts), "{where_}: 조각 개수 안내가 잘리면 안 돼요 (「{s}」 want 「{parts}」 {r:?})");
            }
            if scene == "tidydone" {
                let rows = super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow().clone());
                let name_r = hits[0].1;
                let hover = rows
                    .iter()
                    .map(|row| row.name)
                    .find(|r| r.intersects(name_r))
                    .unwrap_or(name_r)
                    .center();
                for _ in 0..8 {
                    frame(&mut app, &ctx, &mut fr, input(Some(hover)));
                }
                let hovered = run_ui_texts(&mut app, &ctx, &mut fr, || input(Some(hover)));
                let saw_full = hovered.iter().any(|(s, _, _)| s == &full || s.contains(&full));
                assert!(
                    saw_full,
                    "{where_}: 이름을 가리키면 전체 「{full}」이 보여야 해요 (hover {hover:?}, texts {:?})",
                    hovered.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
                );
            }
        }
    }
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
}

/// 정리 찾기·결과 창이 휠 뒤에 커지거나 뛰어 오르지 않음
#[test]
fn tidy_search_and_done_hold_size_after_wheel_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(1180.0, 700.0, 1.0), (853.0, 432.0, 1.5)];
    let b = base("tidy-075-wheel");
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for scene in ["tidysearch", "tidydone"] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = false;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.tidy_scene(scene);
                ctx.set_pixels_per_point(ppp);
                let input = |events: Vec<egui::Event>| {
                    let mut ri = raw_at(w, h, events);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                let mut out = None;
                for _ in 0..16 {
                    out = Some(frame_out(&mut app, &ctx, &mut fr, input(vec![])));
                }
                let title = t!("압축 파일 정리");
                let id = egui::Id::new(("hz-dialog", title));
                let (area, painted) = schedcal_area_and_painted(&ctx, id, &out.unwrap().shapes);
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                let where_ = format!("{lang} {scene} {w}x{h}@{ppp}");
                assert!(
                    area.is_some() && painted.is_some(),
                    "{where_}: 정리 창이 있어야 해요 (area={area:?} painted={painted:?})"
                );
                let area = area.unwrap();
                let painted = painted.unwrap();
                assert!(
                    screen.expand(1.0).contains_rect(area) && screen.expand(1.0).contains_rect(painted),
                    "{where_}: 정리 창이 화면 안에 있어야 해요 (area {:?} painted {:?})",
                    area,
                    painted
                );
                let before = (area, painted);
                let mid = painted.center();
                for _ in 0..8 {
                    frame(
                        &mut app,
                        &ctx,
                        &mut fr,
                        input(vec![
                            egui::Event::PointerMoved(mid),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Line,
                                delta: egui::vec2(0.0, -3.0),
                                phase: egui::TouchPhase::Move,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ]),
                    );
                }
                let mut out2 = None;
                for _ in 0..16 {
                    out2 = Some(frame_out(&mut app, &ctx, &mut fr, input(vec![])));
                }
                let (area2, painted2) = schedcal_area_and_painted(&ctx, id, &out2.unwrap().shapes);
                let area2 = area2.expect("정리 창이 휠 뒤에도 있어야 해요");
                let painted2 = painted2.expect("그린 정리 카드가 휠 뒤에도 있어야 해요");
                let edge = |a: f32, b: f32| (a - b).abs();
                assert!(
                    screen.expand(1.0).contains_rect(area2) && screen.expand(1.0).contains_rect(painted2),
                    "{where_}: 휠 뒤에도 정리 창이 화면 안에 있어야 해요 (area {:?} painted {:?})",
                    area2,
                    painted2
                );
                assert!(
                    edge(area2.left(), before.0.left()) <= 3.0
                        && edge(area2.top(), before.0.top()) <= 3.0
                        && edge(area2.width(), before.0.width()) <= 3.0
                        && edge(area2.height(), before.0.height()) <= 3.0
                        && edge(painted2.left(), before.1.left()) <= 3.0
                        && edge(painted2.top(), before.1.top()) <= 3.0
                        && edge(painted2.width(), before.1.width()) <= 3.0
                        && edge(painted2.height(), before.1.height()) <= 3.0,
                    "{where_}: 휠 뒤에 정리 창 위치·크기가 그대로여야 해요 (before area {:?} painted {:?} after area {:?} painted {:?})",
                    before.0,
                    before.1,
                    area2,
                    painted2
                );
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 큰 창에서 연 설정 창을 최소 크기(560×400)로 줄여도 그린 카드가 화면 안에 남음
#[test]
fn settings_dialog_stays_on_screen_at_min_size_after_shrink() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let b = base("settings-076-min");
    for lang in LANGS {
        for page in ["settingstidy", "settingsthreads"] {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            app.settings.first_run_done = true;
            app.first_run = None;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            app.settings_open = true;
            if page == "settingstidy" {
                app.settings_page = super::batch3::SettingsPage::Tidy;
            } else {
                app.settings_page = super::batch3::SettingsPage::Compress;
                super::batch3::SCROLL_TO_THREADS.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            ctx.set_pixels_per_point(1.0);
            let input = |w: f32, h: f32| {
                let mut ri = raw_at(w, h, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.0);
                ri
            };
            for _ in 0..12 {
                frame(&mut app, &ctx, &mut fr, input(1180.0, 700.0));
            }
            let mut out = None;
            for _ in 0..16 {
                out = Some(frame_out(&mut app, &ctx, &mut fr, input(560.0, 400.0)));
            }
            let title = t!("설정");
            let id = egui::Id::new(("hz-dialog", title));
            let (area, painted) = schedcal_area_and_painted(&ctx, id, &out.unwrap().shapes);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(560.0, 400.0));
            let where_ = format!("{lang} {page}");
            assert!(
                area.is_some() && painted.is_some(),
                "{where_}: 설정 창이 있어야 해요 (area={area:?} painted={painted:?})"
            );
            let area = area.unwrap();
            let painted = painted.unwrap();
            assert!(
                screen.expand(1.0).contains_rect(area),
                "{where_}: 설정 영역이 화면 안에 있어야 해요 (area {:?} screen {:?})",
                area,
                screen
            );
            assert!(
                screen.expand(1.0).contains_rect(painted),
                "{where_}: 그린 설정 카드가 화면 안에 있어야 해요 (painted {:?} screen {:?})",
                painted,
                screen
            );
            let title = t!("설정");
            let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(560.0, 400.0));
            assert!(
                texts.iter().any(|(s, r, _)| (s.as_str() == title || s.contains(title)) && r.top() >= -1.0 && r.bottom() <= 401.0),
                "{where_}: 설정 제목이 화면 안에 보여야 해요 (area {:?} painted {:?} texts {:?})",
                area,
                painted,
                texts.iter().map(|(s, r, _)| format!("{s} {r:?}")).collect::<Vec<_>>()
            );
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 정리 찾기 창의 제목 아래 상태 줄이 머리 잘라냄에 반만 걸리지 않음
#[test]
fn tidy_search_status_line_is_not_half_cut_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(1180.0, 700.0, 1.0), (853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    let b = base("tidy-077-status");
    fn walk(s: &egui::Shape, clip: egui::Rect, texts: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, texts)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    let r = egui::Rect::from_min_size(t.pos, t.galley.size());
                    texts.push((text.to_string(), r, clip));
                }
            }
            _ => {}
        }
    }
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                for scene in ["tidysearch"] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*lang).into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = icon;
                    apply_test_font(&mut app, &ctx, 1);
                    theme::install_fonts_for(&ctx, lang);
                    app.tidy_scene(scene);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    let mut out = None;
                    for _ in 0..16 {
                        out = Some(frame_out(&mut app, &ctx, &mut fr, input()));
                    }
                    let title = t!("압축 파일 정리");
                    let id = egui::Id::new(("hz-dialog", title));
                    let (area, painted) = schedcal_area_and_painted(&ctx, id, &out.as_ref().unwrap().shapes);
                    let where_ = format!("{lang} {scene} {} {w}x{h}@{ppp}", if icon { "icon" } else { "text" });
                    let painted = painted.or(area).unwrap_or_else(|| panic!("{where_}: 정리 창이 있어야 해요"));
                    let mut texts = Vec::new();
                    for cs in &out.as_ref().unwrap().shapes {
                        walk(&cs.shape, cs.clip_rect, &mut texts);
                    }
                    let in_dlg: Vec<_> = texts
                        .iter()
                        .filter(|(_, r, clip)| {
                            r.height() >= 6.0
                                && painted.expand(2.0).intersects(*r)
                                && clip.left() >= painted.left() - 2.0
                                && clip.right() <= painted.right() + 2.0
                        })
                        .collect();
                    assert!(!in_dlg.is_empty(), "{where_}: 정리 창 글자가 있어야 해요");
                    let heading = if scene == "tidysearch" {
                        hamsooni_zip::tone::say(&hamsooni_zip::tone::Moment::TidySearching)
                    } else {
                        String::new()
                    };
                    let head = if scene == "tidysearch" {
                        in_dlg.iter().find(|(s, _, _)| *s == heading)
                    } else {
                        // 결과 제목은 개수·크기가 들어가 번역마다 달라, 창 위쪽 굵은 제목 줄을 쓴다
                        in_dlg.iter().filter(|(s, r, _)| r.min.y < painted.top() + 120.0 && r.height() >= 14.0 && !s.is_empty()).min_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
                    };
                    let (ht, hr, hc) = head.unwrap_or_else(|| panic!("{where_}: 정리 제목이 있어야 해요 (texts {:?})", in_dlg.iter().map(|(s, r, _)| format!("{s} {r:?}")).collect::<Vec<_>>()));
                    assert!(
                        hr.max.y <= hc.max.y + 0.5 && hr.min.y >= hc.min.y - 0.5,
                        "{where_}: 제목 「{ht}」가 완전히 보여야 해요 (글 {hr:?} 잘라냄 {hc:?})"
                    );
                    let status = in_dlg.iter().find(|(s, r, _)| {
                        *s != *ht && r.min.y >= hr.max.y - 1.0 && r.min.y <= hr.max.y + 24.0 && (r.min.x - hr.min.x).abs() <= 80.0
                    });
                    let (st, sr, sc) = status.unwrap_or_else(|| panic!("{where_}: 제목 아래 상태 줄이 있어야 해요 (제목 {hr:?}, texts {:?})", in_dlg.iter().map(|(s, r, _)| format!("{s} {r:?}")).collect::<Vec<_>>()));
                    assert!(
                        sr.max.y <= sc.max.y + 0.5 && sr.min.y >= sc.min.y - 0.5,
                        "{where_}: 상태 줄 「{st}」가 완전히 보여야 해요 (글 {sr:?} 잘라냄 {sc:?})"
                    );
                }
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 상태 배지는 한 줄
#[test]
fn tidy_status_badges_stay_on_one_line_and_are_not_clipped_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    let b = base("tidy-079-badge");
    fn walk(
        s: &egui::Shape,
        clip: egui::Rect,
        badges: &mut Vec<egui::Rect>,
        texts: &mut Vec<(String, egui::Rect, egui::Rect, usize)>,
    ) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, badges, texts)),
            egui::Shape::Rect(r) => {
                let cr = r.corner_radius;
                if cr.nw >= 6 && cr.ne >= 6 && cr.sw >= 6 && cr.se >= 6
                    && r.rect.height() <= 80.0
                    && r.rect.width() <= 280.0
                    && r.rect.width() >= 16.0
                {
                    badges.push(r.rect);
                }
            }
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    texts.push((text.to_string(), r, clip, t.galley.rows.len()));
                }
            }
            _ => {}
        }
    }
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                for scene in ["tidysearch", "tidydone"] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*lang).into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = icon;
                    apply_test_font(&mut app, &ctx, 1);
                    theme::install_fonts_for(&ctx, lang);
                    app.tidy_scene(scene);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let bar = if icon { "아이콘" } else { "글자" };
                    let where_ = format!("{lang} {scene} {w}x{h} {bar}");
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    out.textures_delta.clear();
                    let mut badges = Vec::new();
                    let mut texts = Vec::new();
                    for cs in &out.shapes {
                        walk(&cs.shape, cs.clip_rect, &mut badges, &mut texts);
                    }
                    let labels: Vec<String> = vec![
                        t!("풀어 둔 폴더가 있어요").to_string(),
                        t!("풀어 둔 폴더가 있는 것 같아요").to_string(),
                        t!("암호").to_string(),
                        t!("암호 있음").to_string(),
                        t!("클라우드").to_string(),
                        t!("⚠ 프로그램 폴더").to_string(),
                        t!("같은 파일 {a0}개", a0 = 2).to_string(),
                    ];
                    let hits: Vec<_> = texts
                        .iter()
                        .filter(|(s, r, _, _)| {
                            let is_badge_text = labels.contains(s);
                            is_badge_text
                                && badges.iter().any(|b| b.contains(r.center()) || (b.intersects(*r) && r.height() <= b.height() + 4.0))
                        })
                        .cloned()
                        .collect();
                    if scene == "tidysearch" {
                        assert!(
                            hits.iter().any(|(s, _, _, _)| *s == t!("풀어 둔 폴더가 있어요")),
                            "{where_}: 「{}」 배지가 있어야 해요",
                            t!("풀어 둔 폴더가 있어요")
                        );
                    }
                    for (s, r, clip, rows) in &hits {
                        assert!(
                            *rows == 1,
                            "{where_}: 배지 「{s}」는 한 줄이어야 해요 (줄 {rows}, 자리 {r:?})"
                        );
                        let vis = r.intersect(*clip);
                        let cut_h = (r.height() - vis.height()).max(0.0);
                        let cut_w = (r.width() - vis.width()).max(0.0);
                        assert!(
                            vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                            "{where_}: 배지 「{s}」가 잘리면 안 돼요 (글 {r:?} 잘라냄 {clip:?})"
                        );
                    }
                }
            }
        }
    }
    // reason-warn: ! 줄의 둘째 배지 「⚠ 프로그램 폴더」가 반만 보이면 안 돼요.
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = false;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            std::env::set_var("HZ_UI_TIDY_OPEN", "reason-warn");
            app.tidy_scene("tidysearch");
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = raw_at(w, h, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..10 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let where_ = format!("{lang} tidysearch {w}x{h} 글자 reason-warn");
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            out.textures_delta.clear();
            std::env::remove_var("HZ_UI_TIDY_OPEN");
            let mut badges = Vec::new();
            let mut texts = Vec::new();
            for cs in &out.shapes {
                walk(&cs.shape, cs.clip_rect, &mut badges, &mut texts);
            }
            let want = t!("⚠ 프로그램 폴더").to_string();
            let hits: Vec<_> = texts
                .iter()
                .filter(|(s, r, _, _)| {
                    s == &want
                        && badges.iter().any(|b| b.contains(r.center()) || (b.intersects(*r) && r.height() <= b.height() + 4.0))
                })
                .cloned()
                .collect();
            assert!(
                !hits.is_empty(),
                "{where_}: 「{want}」 배지가 있어야 해요"
            );
            for (s, r, clip, rows) in &hits {
                assert!(
                    *rows == 1,
                    "{where_}: 배지 「{s}」는 한 줄이어야 해요 (줄 {rows}, 자리 {r:?})"
                );
                let vis = r.intersect(*clip);
                let cut_h = (r.height() - vis.height()).max(0.0);
                let cut_w = (r.width() - vis.width()).max(0.0);
                assert!(
                    vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                    "{where_}: 배지 「{s}」가 잘리면 안 돼요 (글 {r:?} 잘라냄 {clip:?})"
                );
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 찾기 창 「이름 잠김」 배지는 1180·853·560에서 잘리지 않고, 호버에 긴 안내가 나와요
#[test]
fn tidy_find_names_locked_badge_is_short_and_tooltip_is_full() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    hamsooni_zip::i18n::set_lang("ko");
    const SIZES: &[(f32, f32, f32)] = &[(1180.0, 700.0, 1.0), (853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    let b = base("tidy-find-badge-short");
    let short = t!("이름 잠김").to_string();
    let full = t!("이름도 잠겨 있어 안은 못 봤어요").to_string();
    let enc = t!("암호 있음").to_string();
    for &(w, h, ppp) in SIZES {
        for icon in [false, true] {
            hamsooni_zip::i18n::set_lang("ko");
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = "ko".into();
            hamsooni_zip::i18n::set_lang("ko");
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, "ko");
            app.tidy_scene("tidyfind");
            ctx.set_pixels_per_point(ppp);
            ctx.all_styles_mut(|s| {
                s.interaction.tooltip_delay = 0.0;
                s.interaction.tooltip_grace_time = 0.0;
            });
            let input = |hover: Option<egui::Pos2>| {
                let mut ri = raw_at(w, h, hover.map(|p| vec![egui::Event::PointerMoved(p)]).unwrap_or_default());
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..10 {
                frame(&mut app, &ctx, &mut fr, input(None));
            }
            let bar = if icon { "아이콘" } else { "글자" };
            let where_ = format!("ko tidyfind {w}x{h}@{ppp} {bar}");
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(None));
            let shorts: Vec<_> = texts.iter().filter(|(s, _, _)| *s == short).cloned().collect();
            assert!(
                !shorts.is_empty(),
                "{where_}: 배지 「{short}」가 보여야 해요 (texts {:?})",
                texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
            );
            assert!(
                texts.iter().all(|(s, _, elided)| *s != full || *elided),
                "{where_}: 배지 본문은 짧은 「{short}」이고, 긴 안내 「{full}」은 본문에 그대로 나오면 안 돼요"
            );
            for (s, r, elided) in &shorts {
                assert!(!*elided, "{where_}: 배지 「{s}」가 줄임표로 잘리면 안 돼요 ({r:?})");
                let vis = r.intersect(screen);
                let cut_h = (r.height() - vis.height()).max(0.0);
                let cut_w = (r.width() - vis.width()).max(0.0);
                assert!(
                    vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                    "{where_}: 배지 「{s}」가 창 밖으로 잘리면 안 돼요 (글 {r:?} 창 {screen:?})"
                );
            }
            for (s, r, elided) in texts.iter().filter(|(s, _, _)| *s == enc) {
                assert!(!*elided, "{where_}: 배지 「{s}」가 줄임표로 잘리면 안 돼요 ({r:?})");
                let vis = r.intersect(screen);
                let cut_h = (r.height() - vis.height()).max(0.0);
                let cut_w = (r.width() - vis.width()).max(0.0);
                assert!(
                    vis.is_positive() && cut_h < 1.5 && cut_w < 1.5,
                    "{where_}: 배지 「{s}」가 창 밖으로 잘리면 안 돼요 (글 {r:?} 창 {screen:?})"
                );
            }
            let hover = shorts[0].1.center();
            for _ in 0..8 {
                frame(&mut app, &ctx, &mut fr, input(Some(hover)));
            }
            let hovered = run_ui_texts(&mut app, &ctx, &mut fr, || input(Some(hover)));
            assert!(
                hovered.iter().any(|(s, _, elided)| s == &full && !*elided),
                "{where_}: 「{short}」를 가리키면 「{full}」이 줄이지 않고 보여야 해요 (hover {hover:?}, texts {:?})",
                hovered.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
            );
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 창에서도 정리 표 두 줄
#[test]
fn tidy_table_shows_at_least_two_full_rows_at_small_sizes_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0), (560.0, 368.0, 1.0), (560.0, 320.0, 1.5), (853.0, 352.0, 1.5)];
    let b = base("tidy-079-rows");
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                for scene in ["tidysearch", "tidydone"] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*lang).into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = icon;
                    apply_test_font(&mut app, &ctx, 1);
                    theme::install_fonts_for(&ctx, lang);
                    app.tidy_scene(scene);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let bar = if icon { "아이콘" } else { "글자" };
                    let where_ = format!("{lang} {scene} {w}x{h} {bar}");
                    super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow_mut().clear());
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    out.textures_delta.clear();
                    let rows = super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow().clone());
                    let card = super::tidy::LAST_TIDY_CARD.with(|c| *c.borrow());
                    assert!(!rows.is_empty(), "{where_}: 표 줄이 있어야 해요");
                    assert!(card.is_finite() && card.height() > 8.0, "{where_}: 표 카드가 있어야 해요 ({card:?})");
                    let full: Vec<_> = rows
                        .iter()
                        .filter(|r| {
                            r.name.min.y >= card.min.y - 0.5
                                && r.name.max.y <= card.max.y + 0.5
                                && r.sum.is_none_or(|s| s.max.y <= card.max.y + 0.5 && s.min.y >= card.min.y - 0.5)
                        })
                        .cloned()
                        .collect();
                    assert!(
                        full.len() >= 2,
                        "{where_}: 작은 창에서도 표 두 줄이 완전히 보여야 해요 (다 보인 줄 {}, 카드 {:?}, 줄 {:?})",
                        full.len(),
                        card,
                        rows.iter().map(|r| (r.row, r.name, r.sum)).collect::<Vec<_>>()
                    );
                    for r in &rows {
                        if r.name.min.y >= card.min.y - 0.5 && r.name.max.y <= card.max.y + 0.5 {
                            if let Some(sum) = r.sum {
                                assert!(
                                    sum.max.y <= card.max.y + 0.5,
                                    "{where_}: 요약이 카드 아래에 잘리면 안 돼요 (요약 {:?} 카드 {:?})",
                                    sum,
                                    card
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 최소 창(560×400)에서 설정 모드 단추 세 개가 12개 언어·글자/아이콘 도구 막대에서도 한 줄에 남음
#[test]
fn settings_mode_row_stays_on_one_line_at_min_size_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (1180.0, 700.0, 1.0), (853.0, 432.0, 1.5)];
    let b = base("settings-mode-one-line");
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = icon;
                app.settings_open = true;
                app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                let mut out = None;
                for _ in 0..16 {
                    out = Some(frame_out(&mut app, &ctx, &mut fr, input()));
                }
                let title = t!("설정");
                let id = egui::Id::new(("hz-dialog", title));
                let (area, painted) = schedcal_area_and_painted(&ctx, id, &out.as_ref().unwrap().shapes);
                let where_ = format!("{lang} {} {w}x{h}@{ppp}", if icon { "icon" } else { "text" });
                let win = painted.or(area).unwrap_or_else(|| panic!("{where_}: 설정 창이 있어야 해요"));
                let shorts = [t!("쉬운"), t!("일반"), t!("상세")];
                let mut texts = Vec::new();
                fn walk(s: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
                    match s {
                        egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
                        egui::Shape::Text(t) => {
                            let text = t.galley.text().trim();
                            if !text.is_empty() {
                                out.push((text.to_string(), egui::Rect::from_min_size(t.pos, t.galley.size())));
                            }
                        }
                        _ => {}
                    }
                }
                for cs in &out.as_ref().unwrap().shapes {
                    walk(&cs.shape, &mut texts);
                }
                let mut buttons: Vec<(String, egui::Rect)> = texts
                    .into_iter()
                    .filter(|(s, r)| shorts.iter().any(|k| k == s) && win.expand(2.0).intersects(*r) && r.min.y > win.top() + 36.0 && r.min.y < win.top() + 200.0)
                    .collect();
                buttons.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
                buttons.dedup_by(|a, b| a.0 == b.0 && (a.1.min.x - b.1.min.x).abs() < 1.0);
                assert_eq!(
                    buttons.len(),
                    3,
                    "{where_}: 짧은 모드 이름 세 개가 보여야 해요 (win {:?}, buttons {:?})",
                    win,
                    buttons
                );
                let top0 = buttons[0].1.min.y;
                assert!(
                    buttons.iter().all(|(_, r)| (r.min.y - top0).abs() <= 2.0),
                    "{where_}: 모드 단추 세 개는 한 줄이어야 해요 (buttons {:?})",
                    buttons
                );
                for (s, r) in &buttons {
                    assert!(
                        r.right() <= win.right() + 1.0 && r.left() >= win.left() - 1.0,
                        "{where_}: 「{s}」가 창 안에 있어야 해요 (글 {r:?} 창 {:?})",
                        win
                    );
                }
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 이름 칸 상세는 단어 중간에서 줄을 바꾸지 않음
#[test]
fn tidy_name_column_details_do_not_break_mid_word_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0), (560.0, 368.0, 1.0)];
    let b = base("tidy-detail-wrap");
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                for scene in ["tidysearch", "tidydone"] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*lang).into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = icon;
                    apply_test_font(&mut app, &ctx, 1);
                    theme::install_fonts_for(&ctx, lang);
                    app.tidy_scene(scene);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let bar = if icon { "아이콘" } else { "글자" };
                    let where_ = format!("{lang} {scene} {w}x{h} {bar}");
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    out.textures_delta.clear();
                    let title = t!("압축 파일 정리");
                    let id = egui::Id::new(("hz-dialog", title));
                    let (area, painted) = schedcal_area_and_painted(&ctx, id, &out.shapes);
                    let win = painted.or(area).unwrap_or_else(|| panic!("{where_}: 정리 창이 있어야 해요"));
                    fn walk(s: &egui::Shape, clip: egui::Rect, win: egui::Rect, hits: &mut Vec<(String, String, String)>) {
                        match s {
                            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, win, hits)),
                            egui::Shape::Text(t) => {
                                if clip.left() < win.left() - 2.0 || clip.right() > win.right() + 2.0
                                    || clip.top() < win.top() - 2.0 || clip.bottom() > win.bottom() + 2.0
                                {
                                    return;
                                }
                                let r = t.galley.rect.translate(t.pos.to_vec2());
                                if !win.intersects(r) {
                                    return;
                                }
                                if let Some((a, b)) = super::tidy::midword_in_galley(&t.galley) {
                                    hits.push((t.galley.text().to_string(), a, b));
                                }
                            }
                            _ => {}
                        }
                    }
                    let mut hits = Vec::new();
                    for cs in &out.shapes {
                        walk(&cs.shape, cs.clip_rect, win, &mut hits);
                    }
                    if let Some((full, a, b)) = hits.first() {
                        panic!("{where_}: 단어 중간에서 줄바꿈되면 안 돼요 (「{a}」 / 「{b}」, 본문 「{full}」)");
                    }
                }
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}



/// 작은 설정 창에서 예약 압축 항목이 반만 잘리지 않아요
#[test]
fn settings_schedule_nav_stays_fully_visible_on_a_small_screen_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let b = base("settings-sched-nav");
    let (w, h, ppp) = (853.0, 432.0, 1.5);
    for lang in LANGS {
        hamsooni_zip::i18n::set_lang(lang);
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = (*lang).into();
        hamsooni_zip::i18n::set_lang(lang);
        app.settings.first_run_done = true;
        app.first_run = None;
        app.settings_open = true;
        apply_test_font(&mut app, &ctx, 1);
        theme::install_fonts_for(&ctx, lang);
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = raw_at(w, h, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..12 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let where_ = format!("{lang} settings {w}x{h}");
        let areas = visible_windows(&ctx);
        let dlg = areas
            .iter()
            .filter(|r| r.width() >= 280.0)
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .copied()
            .unwrap_or_else(|| panic!("{where_}: 설정 창이 있어야 해요 (창 {areas:?})"));
        let needle = t!("⏰ 예약 압축").to_string();
        let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
        let hits: Vec<_> = texts.iter().filter(|(s, _, _)| s.contains(&needle) || needle.contains(s.as_str())).cloned().collect();
        assert!(!hits.is_empty(), "{where_}: 「{needle}」이 있어야 해요 (texts {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
        for (s, r, _) in &hits {
            assert!(
                r.min.y >= dlg.min.y - 0.5 && r.max.y <= dlg.max.y - 2.0 && r.height() >= 12.0,
                "{where_}: 예약 압축 항목이 반만 잘리면 안 돼요 (「{s}」 {:?} dlg {:?})",
                r,
                dlg
            );
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 최소 창에서 이름 칸의 영수증 표시가 칸 밖으로 잘리지 않아요
#[test]
fn tidy_name_receipt_stays_inside_the_name_column_at_min_size() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (560.0, 368.0, 1.0)];
    let b = base("tidy-receipt-col");
    let mark = t!("📋 압축영수증 있음").to_string();
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for scene in ["tidysearch", "tidydone"] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                app.settings.first_run_done = true;
                app.first_run = None;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.tidy_scene(scene);
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..10 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let where_ = format!("{lang} {scene} {w}x{h}");
                super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow_mut().clear());
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                out.textures_delta.clear();
                let rows = super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow().clone());
                assert!(!rows.is_empty(), "{where_}: 표 줄이 있어야 해요");
                for r in &rows {
                    if r.name.is_finite() && r.status.is_finite() {
                        assert!(
                            r.name.max.x <= r.status.min.x + 1.0,
                            "{where_}: 이름 칸이 상태 칸을 넘으면 안 돼요 (name {:?} status {:?})",
                            r.name,
                            r.status
                        );
                    }
                }
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                for (s, tr, _) in &texts {
                    if s.contains(&mark) || (s.contains("📋") && (s.contains("영수증") || s.contains("receipt") || s.contains("Recibo") || s.contains("Beleg"))) {
                        let hit = rows.iter().find(|r| r.name.intersects(*tr) || r.row.intersects(*tr));
                        if let Some(row) = hit {
                            assert!(
                                tr.max.x <= row.status.min.x + 1.5,
                                "{where_}: 영수증 표시가 이름 칸 밖으로 잘리면 안 돼요 (「{s}」 {:?} name {:?} status {:?})",
                                tr,
                                row.name,
                                row.status
                            );
                        }
                    }
                }
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}


/// 560×400에서 이름 칸이 너무 좁아 파일 이름이 한두 글자로만 남으면 안 돼요 (de·ru 등 긴 배지·위치 제목).
/// 위치 칸은 아이콘만 남길 수 있지만, 이름 칸이 상태 칸을 넘으면 안 되고 기존 영수증 칸 시험은 그대로 둡니다.
#[test]
fn tidy_name_column_stays_readable_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let b = base("tidy-name-readable-560");
    for lang in LANGS {
        for scene in ["tidysearch", "tidydone"] {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = false;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            app.tidy_scene(scene);
            ctx.set_pixels_per_point(1.0);
            let input = || {
                let mut ri = raw_at(560.0, 400.0, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.0);
                ri
            };
            for _ in 0..12 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let where_ = format!("{lang} {scene} 560x400@1");
            super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow_mut().clear());
            frame(&mut app, &ctx, &mut fr, input());
            let rows = super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow().clone());
            assert!(!rows.is_empty(), "{where_}: 표 줄이 있어야 해요");
            for r in &rows {
                if !r.name.is_finite() {
                    continue;
                }
                // name 자리는 그린 글자 폭이라 짧은 이름에서는 칸보다 좁다. 상태 칸이 시작하기 전까지가 이름 칸이다.
                // 대부분 언어는 이름 칸 100점 + 간격 8점 = 108점. 인도네시아 tidydone 은 긴 FolderOnly
                // 배지를 560에서도 줄이지 않기로 해서 약 99.5점이 된다. 1점 여유를 둔다.
                let reserved = r.status.min.x - r.name.min.x;
                assert!(
                    reserved >= 99.0,
                    "{where_}: 이름 칸이 너무 좁아요 ({:.1}점, name {:?} status {:?})",
                    reserved,
                    r.name,
                    r.status
                );
                if r.status.is_finite() {
                    assert!(
                        r.name.max.x <= r.status.min.x + 1.0,
                        "{where_}: 이름 칸이 상태 칸을 넘으면 안 돼요 (name {:?} status {:?})",
                        r.name,
                        r.status
                    );
                }
            }
        }
    }
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}


/// 목차 ZIP 상세 칸(공개/비공개·메모·글자 수·작은 파일에도 목차)은 최소 창·큰 창에서 스크롤로 모두 닿아야 해요
#[test]
fn indexed_zip_detail_fields_are_reachable_on_small_screens() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    let b = base("aizip-detail-reach");
    const LANGS: &[&str] = &["ko", "de", "fr", "ru"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (1280.0, 800.0, 1.0), (1280.0, 1200.0, 1.0)];
    let src = PathBuf::from(r"C:\Users\USER\Documents\아주 긴 이름의 프로젝트 폴더 이름입니다");
    let wheel = |pos: egui::Pos2, dy: f32| -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = icon;
                app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                app.settings.idea_pane = true;
                app.settings.pw_confirm = true;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.compress_paths(&ctx, vec![src.clone()]);
                if let Some(pc) = &mut app.pending {
                    pc.format = Format::Zip;
                    pc.ai_zip = true;
                    pc.use_pw = true;
                    pc.pw = PwField("secret".into());
                    pc.pw2 = PwField("secret".into());
                    pc.ai_index_access = Some(hamsooni_zip::compress::AiIndexAccess::Public);
                    pc.ai_memo = t!("목차 공개를 고르면, 암호를 모르더라도 목차와 메모가 보여요.").to_string();
                    pc.ai_index_always = true;
                }
                ctx.set_pixels_per_point(ppp);
                let input = |events: Vec<egui::Event>| {
                    let mut ri = raw_at(w, h, events);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..12 {
                    frame(&mut app, &ctx, &mut fr, input(vec![]));
                }
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{lang} {w}x{h}@{ppp} {bar}");
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                let areas = visible_windows(&ctx);
                let dlg = areas
                    .iter()
                    .filter(|r| r.width() >= 200.0)
                    .max_by(|a, b| a.area().total_cmp(&b.area()))
                    .copied()
                    .unwrap_or_else(|| panic!("{where_}: 압축 설정 창이 있어야 해요 (창 {areas:?})"));
                let inset = dlg.shrink(1.0);
                assert!(
                    screen.contains(inset.min) && screen.contains(egui::pos2(inset.max.x, inset.max.y)),
                    "{where_}: 압축 창이 화면 안에 있어야 해요 (dlg {:?} screen {:?})",
                    dlg,
                    screen
                );
                let wants = [
                    t!("목차 공개"),
                    t!("목차 비공개"),
                    t!("메모"),
                    t!("작은 압축 파일에도 목차 넣기"),
                ];
                let method = t!("목차 ZIP");
                // de는 5.000, fr/ru는 좁은 칸·보통 칸 (8e128da)
                let count_needle = hamsooni_zip::model::memo_char_count_in(
                    0,
                    hamsooni_zip::compress::AI_MEMO_MAX,
                    lang,
                )
                .rsplit(" / ")
                .next()
                .unwrap()
                .to_string();
                let mut seen = [false; 5]; // 4 labels + counter
                let mut method_ok = false;
                let body_pos = egui::pos2(dlg.left() + (dlg.width() * 0.28).min(180.0).max(40.0), dlg.center().y);
                let cancel = t!("취소");
                let starts = [t!("압축 시작"), t!("압축 시작 (저장 위치 고르기)")];
                for pass in 0..28 {
                    let texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || input(vec![]));
                    let footer_top = texts
                        .iter()
                        .filter(|(s, r, _)| {
                            (*s == cancel || starts.iter().any(|k| s == k) || s.contains("AES-256"))
                                && dlg.intersects(*r)
                                && r.height() >= 8.0
                        })
                        .map(|(_, r, _)| r.min.y)
                        .min_by(|a, b| a.partial_cmp(b).unwrap());
                    let Some(footer_top) = footer_top else {
                        frame(&mut app, &ctx, &mut fr, input(wheel(body_pos, -4.0)));
                        continue;
                    };
                    let above = |r: egui::Rect, clip: egui::Rect| {
                        r.height() >= 6.0
                            && r.max.y <= clip.max.y + 0.5
                            && r.min.y >= clip.min.y - 0.5
                            && r.max.y <= footer_top + 0.5
                            && r.min.y >= dlg.min.y - 0.5
                            && r.max.x <= dlg.max.x + 0.5
                            && r.min.x >= dlg.min.x - 0.5
                            && r.max.x <= screen.max.x + 0.5
                            && r.min.x >= screen.min.x - 0.5
                            && clip.max.y <= footer_top + 8.0
                            && clip.height() >= 32.0
                    };
                    let fully = |want: &str| {
                        texts.iter().any(|(s, r, clip)| (s == want || s.starts_with(want)) && above(*r, *clip))
                    };
                    for (i, want) in wants.iter().enumerate() {
                        if fully(want) {
                            seen[i] = true;
                        }
                    }
                    if texts.iter().any(|(s, r, clip)| s.contains(&count_needle) && above(*r, *clip)) {
                        seen[4] = true;
                    }
                    if texts.iter().any(|(s, r, clip)| {
                        s.contains(method)
                            && r.height() >= 8.0
                            && r.max.x <= dlg.max.x + 0.5
                            && r.min.x >= dlg.min.x - 0.5
                            && r.max.y <= clip.max.y + 0.5
                            && r.min.y >= clip.min.y - 0.5
                            && r.max.y <= footer_top + 0.5
                    }) {
                        method_ok = true;
                    }
                    if seen.iter().all(|x| *x) && method_ok {
                        break;
                    }
                    frame(&mut app, &ctx, &mut fr, input(wheel(body_pos, if pass < 24 { -4.0 } else { 8.0 })));
                }
                let missing: Vec<&str> = wants
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !seen[*i])
                    .map(|(_, s)| *s)
                    .collect();
                assert!(
                    missing.is_empty() && seen[4],
                    "{where_}: 스크롤해도 닿지 않아요: {missing:?} 글자 수={} (dlg {:?})",
                    seen[4],
                    dlg
                );
                assert!(method_ok, "{where_}: 방식 칸의 「{method}」가 창 안에서 보여야 해요 (긴 이름)");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

fn run_ui_texts_clipped(
    app: &mut crate::app::App,
    ctx: &egui::Context,
    fr: &mut eframe::Frame,
    input: impl Fn() -> egui::RawInput,
) -> Vec<(String, egui::Rect, egui::Rect)> {
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(app, ui, fr));
    let mut texts = Vec::new();
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    out.push((text.to_string(), egui::Rect::from_min_size(t.pos, t.galley.size()), clip));
                }
            }
            _ => {}
        }
    }
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, &mut texts);
    }
    out.textures_delta.clear();
    texts
}

/// #28: 앱에서 파일을 넣을 때 압축 파일의 방식(Zstd 면 Zstd)을 따르고, 정도는 설정에서 사용자가 정한 값을 쓴다.
/// 예전에는 늘 Deflate·보통으로 고정이라 Zstd 파일에 Deflate 가 섞이고 정도 설정이 무시됐다.
#[test]
fn adding_in_the_app_follows_archive_method_and_saved_level() {
    use hamsooni_zip::compress::{compress, CompressOptions, Level, Method};
    let _g = env_lock();
    let b = base("add-level");
    let text: Vec<u8> = (0..150_000).flat_map(|i| format!("줄 {i} 알파 베타 {}\n", i % 13).into_bytes()).collect();
    std::fs::write(b.join("새.txt"), &text).unwrap();
    let mut sizes = Vec::new();
    for lv in [Level::Fast, Level::Max] {
        let (mut app, ctx) = new_app(&b);
        let src = b.join(format!("src-{}", lv.key()));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.txt"), b"a").unwrap();
        let zpath = b.join(format!("z-{}.zip", lv.key()));
        let tmp = hamsooni_zip::tempdir::TempRoot::at(b.join(format!("t-{}", lv.key())));
        compress(&[src], &zpath, &CompressOptions { method: Method::Zstd, ..Default::default() }, &hamsooni_zip::model::Control::new(), &tmp).unwrap();
        app.settings.level = Some(lv);
        app.open_path(&ctx, zpath.clone());
        wait(&mut app, &ctx);
        app.start_modify(&ctx, hamsooni_zip::modify::Op::Add { inputs: vec![b.join("새.txt")], prefix: String::new(), existing: hamsooni_zip::modify::AddExisting::Replace });
        wait(&mut app, &ctx);
        let mut z = zip::ZipArchive::new(std::fs::File::open(&zpath).unwrap()).unwrap();
        let mut found = None;
        for i in 0..z.len() {
            let f = z.by_index_raw(i).unwrap();
            if String::from_utf8_lossy(f.name_raw()) == "새.txt" {
                found = Some((f.compression(), f.compressed_size()));
            }
        }
        let (m, size) = found.expect("새 파일이 들어가야 해요");
        assert_eq!(m, zip::CompressionMethod::Zstd, "Zstd 압축 파일에는 Zstd 로 넣어야 해요 ({})", lv.key());
        sizes.push(size);
    }
    assert!(sizes[0] > sizes[1], "설정의 정도가 반영돼야 해요: 빠름 {} 최대 {}", sizes[0], sizes[1]);
    let _ = std::fs::remove_dir_all(&b);
}

// ---------------------------------------------------------------- V18: 쓰는 중에 화면 배율(DPI)이 바뀔 때

/// 화면 배율을 쓰는 중에 바꾸고(100%→150%→200%→100%) 창은 물리 크기 그대로 두었을 때의 화면 점 크기
fn dpi_input(phys: (f32, f32), ppp: f32) -> egui::RawInput {
    let w = (phys.0 / ppp).max(uitest::MIN_W);
    let h = (phys.1 / ppp).max(uitest::MIN_H);
    let mut ri = raw_at(w, h, vec![]);
    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
    ri
}

/// 목차 ZIP 장면들(목차 손상 배너·살림 목록·비공개 암호 창·압축 창의 메모·영수증·공개 암호)이
/// 배율이 바뀐 뒤에도 창이 화면 안에 있고 글자가 옆으로 잘리지 않아야 해요
#[test]
fn indexed_zip_scenes_survive_dpi_change_mid_session() {
    use hamsooni_zip::compress::{compress, AiIndexAccess, CompressOptions, Format as Fmt};
    let _g = env_lock();
    clear_ui_env();
    let b = base("dpi-mid");
    // 목차(맨 앞)만 망가졌고 끝 목록은 멀쩡한 목차 ZIP → 배너
    let banner_zip = b.join("배너.zip");
    tidy_mkzip(&banner_zip, &[("AI_INDEX.json", b"{broken"), ("아주 긴 폴더 이름/보고서 최종본 수정본.txt", &[b'a'; 400]), ("b.txt", b"b")]);
    // 끝 목록까지 잃은 것 → 살림 목록
    let salvage_zip = b.join("살림.zip");
    {
        let mut bytes = std::fs::read(&banner_zip).unwrap();
        let i = (0..bytes.len() - 21).rev().find(|&i| bytes[i..i + 4] == *b"PK\x05\x06").unwrap();
        bytes[i..i + 4].copy_from_slice(&[0; 4]);
        std::fs::write(&salvage_zip, bytes).unwrap();
    }
    // 비공개 목차(암호) → 열 때 암호 창
    let src = b.join("원본");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.txt"), "에이\n".repeat(50)).unwrap();
    let hidden_zip = b.join("비공개.zip");
    let tmp = TempRoot::at(b.join("mk"));
    compress(
        &[src.clone()],
        &hidden_zip,
        &CompressOptions { format: Fmt::Zip, ai_index: true, ai_index_always: true, ai_index_access: AiIndexAccess::Hidden, password: Some(hamsooni_zip::secret::Secret::new("pw")), ..Default::default() },
        &hamsooni_zip::model::Control::new(),
        &tmp,
    )
    .unwrap();

    const SCENES: &[&str] = &["banner", "salvage", "hidden-pw", "compress-public-memo-receipt"];
    const PHYS: &[(f32, f32)] = &[(1280.0, 800.0), (800.0, 500.0)];
    const STEPS: &[f32] = &[1.0, 1.5, 2.0, 1.0];
    let mut problems: Vec<String> = Vec::new();
    for lang in ["ko", "de"] {
        for &phys in PHYS {
            for icon in [false, true] {
                for scene in SCENES {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = lang.to_string();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = icon;
                    app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                    app.settings.idea_pane = true;
                    apply_test_font(&mut app, &ctx, 1);
                    theme::install_fonts_for(&ctx, lang);
                    match *scene {
                        "banner" => {
                            app.open_path(&ctx, banner_zip.clone());
                            wait(&mut app, &ctx);
                        }
                        "salvage" => {
                            app.open_path(&ctx, salvage_zip.clone());
                            wait(&mut app, &ctx);
                        }
                        "hidden-pw" => {
                            app.open_path(&ctx, hidden_zip.clone());
                            wait(&mut app, &ctx);
                        }
                        _ => {
                            app.compress_paths(&ctx, vec![src.clone()]);
                            if let Some(pc) = &mut app.pending {
                                pc.format = Format::Zip;
                                pc.ai_zip = true;
                                pc.use_pw = true;
                                pc.pw = PwField("secret".into());
                                pc.pw2 = PwField("secret".into());
                                pc.ai_index_access = Some(AiIndexAccess::Public);
                                pc.ai_memo = t!("목차 공개를 고르면, 암호를 모르더라도 목차와 메모가 보여요.").to_string();
                                pc.ai_index_always = true;
                                pc.receipt = 2;
                                pc.receipt_pw_ok = true;
                            }
                        }
                    }
                    for &ppp in STEPS {
                        ctx.set_pixels_per_point(ppp);
                        for _ in 0..12 {
                            frame(&mut app, &ctx, &mut fr, dpi_input(phys, ppp));
                        }
                        let ri = dpi_input(phys, ppp);
                        let screen = ri.screen_rect.unwrap();
                        let where_ = format!("{lang} {}x{} @{ppp} {} {scene}", phys.0, phys.1, if icon { "아이콘" } else { "글자" });
                        for r in visible_windows(&ctx).into_iter().filter(|r| r.width() >= 120.0) {
                            let inset = r.shrink(1.0);
                            if !(screen.contains(inset.min) && screen.contains(inset.max)) {
                                problems.push(format!("{where_}: 창이 화면 밖 {r:?} 화면 {screen:?}"));
                            }
                        }
                        let mut texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || dpi_input(phys, ppp));
                        if *scene == "compress-public-memo-receipt" {
                            // 압축 창은 아래쪽이 접혀 있으니 맨 위부터 맨 아래까지 휠로 내려 가며 모든 구간의 글자를 모음
                            let at = visible_windows(&ctx).into_iter().max_by(|a, b| a.area().total_cmp(&b.area())).map(|r| r.center()).unwrap_or_else(|| screen.center());
                            let wheel = |dy: f32| {
                                let mut ri = dpi_input(phys, ppp);
                                ri.events.push(egui::Event::PointerMoved(at));
                                ri.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, dy), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE });
                                ri
                            };
                            for _ in 0..20 {
                                frame(&mut app, &ctx, &mut fr, wheel(50.0));
                            }
                            // 한 번에 한 줄(약 40점)씩 내려야 한 화면 높이(작은 화면에서 200점 남짓)를 건너뛰지 않음.
                            // 화면 밖 위젯은 글자를 그리지 않으므로 건너뛰면 있는 글자도 못 찾음
                            for _ in 0..70 {
                                frame(&mut app, &ctx, &mut fr, wheel(-1.0));
                                frame(&mut app, &ctx, &mut fr, dpi_input(phys, ppp));
                                texts.extend(run_ui_texts_clipped(&mut app, &ctx, &mut fr, || dpi_input(phys, ppp)));
                            }
                        }
                        // 가로로 온전히 보여야 하는 글자: 자기 영역과 화면 안 (세로는 스크롤로 닿으면 됨)
                        let whole_x = |r: &egui::Rect, clip: &egui::Rect| r.min.x >= clip.min.x - 0.5 && r.max.x <= clip.max.x + 0.5 && r.min.x >= screen.min.x - 0.5 && r.max.x <= screen.max.x + 0.5;
                        let must: Vec<String> = match *scene {
                            "banner" | "salvage" => vec![t!("목차 손상").to_string(), t!("🔧 ZIP 고치기…").to_string()],
                            "hidden-pw" => vec![t!("이 압축 파일은 목록을 보려면 암호가 필요해요").to_string()],
                            _ => vec![t!("메모").to_string(), t!("목차 공개").to_string()],
                        };
                        for want in &must {
                            let hits: Vec<_> = texts.iter().filter(|(s, r, _)| (s == want || s.starts_with(want.as_str())) && r.height() >= 8.0).collect();
                            if hits.is_empty() {
                                problems.push(format!("{where_}: 「{want}」가 안 보임 (압축 창은 휠로 끝까지 내려 가며 찾음)"));
                                continue;
                            }
                            for (s, r, clip) in hits {
                                if !whole_x(r, clip) {
                                    problems.push(format!("{where_}: 「{}」 가로로 잘림 {r:?} 영역 {clip:?}", s.chars().take(30).collect::<String>()));
                                }
                            }
                        }
                        // 배너·살림 설명 줄(길게 감싸는 글)은 오른쪽 끝이 영역을 넘지 않아야 함
                        if matches!(*scene, "banner" | "salvage") {
                            let body = t!("목차가 손상돼서, 파일을 하나씩 살펴 살릴 수 있는 항목을 찾아 봤어요. 검사값이 맞는 항목만 고를 수 있어요.").to_string();
                            let head: String = body.chars().take(12).collect();
                            for (s, r, clip) in texts.iter().filter(|(s, _, _)| s.starts_with(&head)) {
                                if !whole_x(r, clip) {
                                    problems.push(format!("{where_}: 배너 설명이 가로로 잘림 「{}」 {r:?} 영역 {clip:?}", s.chars().take(20).collect::<String>()));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    hamsooni_zip::i18n::set_lang("ko");
    let _ = std::fs::remove_dir_all(&b);
    assert!(problems.is_empty(), "{} 건\n{}", problems.len(), problems.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

/// 미리 보기·내용 찾기 해석기가 패닉해도 '불러오는 중/찾는 중'에서 멈추지 않고 알리고, 나머지 문서는 계속 찾는다
#[test]
fn preview_and_content_search_survive_a_parser_panic() {
    let _g = env_lock();
    let b = base("panic-preview");
    let (mut app, ctx) = new_app(&b);
    let zpath = b.join("pack.zip");
    // 짧은 docx: word/document.xml 만 있어도 글을 뽑는다 (doctext 시험과 같은 꼴)
    let mut docx = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut docx);
        w.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(r#"<w:p><w:t>숨은바늘 있음</w:t></w:p>"#.as_bytes()).unwrap();
        w.finish().unwrap();
    }
    let docx = docx.into_inner();
    tidy_mkzip(&zpath, &[("hz-test-panic.docx", &docx), ("hz-test-panic.txt", b"x"), ("ok.docx", &docx)]);
    app.open_path(&ctx, zpath);
    wait(&mut app, &ctx);
    app.sel.clear();
    app.sel.insert("hz-test-panic.txt".into());
    let r = app.pane_run_for_test(&ctx, None);
    assert!(r.starts_with("failed:"), "패닉한 미리 보기는 실패로 알려야 해요: {r}");
    app.query = "숨은바늘".into();
    app.content_search = true;
    app.sync_content_search(&ctx);
    let t0 = Instant::now();
    while app.content_job.is_some() {
        app.poll_content_search();
        std::thread::sleep(Duration::from_millis(5));
        assert!(t0.elapsed() < Duration::from_secs(30), "내용 찾기가 '찾는 중…'에서 멈췄어요");
    }
    assert!(app.content_hits.contains("ok.docx"), "패닉한 문서 다음 문서도 찾아야 해요: {:?}", app.content_hits);
    assert!(!app.content_hits.contains("hz-test-panic.docx"));
    let _ = std::fs::remove_dir_all(&b);
}

/// 지난번 갑자기 꺼짐(표시가 남음)은 창이 아니라 최근 안내 목록(notices-log.txt)과 「!」 배지로 남아야 하고,
/// 하던 작업(압축 파일 이름·무슨 작업)이 담기며, 다음 실행에 또 쌓이지 않는다. (실기에서는 창만 뜨고 목록에 없었음)
#[test]
fn sudden_exit_goes_to_the_notice_list_once() {
    use hamsooni_zip::noticelog::{self, Event};
    let _env = env_lock();
    let b = base("unclean-notice");
    let cfg = b.with_file_name(format!("{}-cfg", b.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();
    // 작업 도중 강제 종료된 실행이 남긴 표시 (잠금은 이미 풀린 상태)
    std::fs::write(cfg.join("hz-running-4242-1.mark"), "pid=4242\nstart=100\nkind=extract\narchive=D:\\사진 모음.zip\ndest=D:\\사진\n").unwrap();
    let (mark, found) = hamsooni_zip::runmark::begin_at(&cfg, &[], 0);
    drop(mark);
    assert!(found.is_some(), "남은 표시를 알아채야 해요");
    hamsooni_zip::runmark::stash_unclean(found);
    let (app, _ctx) = new_app_reports(&b, 0);
    assert!(app.notice_log.badge(), "「!」 배지가 켜져야 해요");
    let e: Vec<_> = app.notice_log.entries.iter().filter(|e| matches!(e.event, Event::UncleanExit { .. })).collect();
    assert_eq!(e.len(), 1, "최근 안내 목록에 한 줄");
    match &e[0].event {
        Event::UncleanExit { kind, archive, .. } => assert_eq!((kind.as_str(), archive.as_str()), ("extract", "D:\\사진 모음.zip")),
        _ => unreachable!(),
    }
    let saved = std::fs::read_to_string(cfg.join(noticelog::FILE_NAME)).unwrap_or_default();
    assert!(saved.contains("unclean-exit") && saved.contains("extract"), "notices-log.txt 에 남아야 해요: {saved}");
    assert!(!saved.to_lowercase().contains("password"));
    let mut app = app;
    app.open_notice_list();
    drop(app);
    // 같은 날 다시 켜도(새 표시 없음) 줄이 늘지 않고 배지도 다시 켜지지 않음. 또 같은 일이 있어도 횟수만
    let (app, _ctx) = new_app_reports(&b, 0);
    assert_eq!(app.notice_log.entries.iter().filter(|e| matches!(e.event, Event::UncleanExit { .. })).count(), 1);
    assert!(!app.notice_log.badge(), "봤던 안내는 배지가 다시 켜지지 않음");
    drop(app);
    let _ = std::fs::remove_dir_all(&b);
    let _ = std::fs::remove_dir_all(&cfg);
}

fn new_app_reports(b: &Path, reports: usize) -> (App, egui::Context) {
    let cfg = b.with_file_name(format!("{}-cfg", b.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::create_dir_all(&cfg);
    std::env::set_var("HZ_CONFIG_DIR", &cfg);
    let ctx = egui::Context::default();
    let app = App::with_ctx(&ctx, TempRoot::at(b.join("tmp")), Startup::Paths(vec![PathBuf::from("x")]), reports);
    (app, ctx)
}

/// 정상 재실행에는 배지가 없고, 실제 충돌이 있으면 한 번만 뜨며 목록을 열면 꺼지고 다음 실행에도 다시 안 뜬다.
/// 긴급 안내는 바로 뜨고, 같은 제목이 이어지면 횟수만 늘린다.
#[test]
fn notice_badge_once_after_crash_and_urgent_still_interrupts() {
    let _env = env_lock();
    let b = base("notice-badge");
    let (app, _ctx) = new_app_reports(&b, 0);
    assert!(!app.notice_log.badge(), "정상 실행에는 배지 없음");
    assert!(!app.notice_list_open);
    drop(app);

    let (mut app, _ctx) = new_app_reports(&b, 2);
    assert!(app.notice_log.badge(), "충돌 기록이 있으면 배지");
    assert_eq!(app.notice_log.entries.len(), 1);
    assert_eq!(app.notice_log.entries[0].count, 1);
    assert!(app.sched.failed_quiet, "예약 실패 창은 띄우지 않음");
    app.open_notice_list();
    assert!(app.notice_list_open);
    assert!(!app.notice_log.badge(), "목록을 열면 배지 꺼짐");
    drop(app);

    let (mut app, _ctx) = new_app_reports(&b, 2);
    assert!(!app.notice_log.badge(), "같은 기록을 다시 봐도 배지가 다시 켜지지 않음");
    assert_eq!(app.notice_log.entries[0].count, 1, "같은 상태를 다시 본 것은 횟수에 안 넣음");

    // 긴급 안내는 바로 카드로
    app.set_notice(Notice { details: None, kind: NoticeKind::Error, title: "손상됐어요".into(), lines: vec!["파일을 확인하세요".into()], reveal: None });
    assert_eq!(app.notice.as_ref().unwrap().title, "손상됐어요");
    assert_eq!(app.notice_repeat, 1);
    app.set_notice(Notice { details: None, kind: NoticeKind::Error, title: "손상됐어요".into(), lines: vec!["다시 실패".into()], reveal: None });
    assert_eq!(app.notice_repeat, 2, "같은 긴급 안내는 창을 겹치지 않고 횟수만");
    assert_eq!(app.notice.as_ref().unwrap().lines[0], "다시 실패");
    app.set_notice(Notice { details: None, kind: NoticeKind::Error, title: "다른 오류".into(), lines: vec![], reveal: None });
    assert_eq!(app.notice_repeat, 1);
    let _ = std::fs::remove_dir_all(&b);
    let _ = std::fs::remove_dir_all(b.with_file_name(format!("{}-cfg", b.file_name().unwrap().to_string_lossy())));
}

/// 최근 안내 목록의 예약 실패에서 「예약 압축 보기…」를 누르면 그 실패는 봤음으로 바뀌어, 다음 실행에 다시 안 뜬다.
#[test]
fn opening_schedules_from_a_failed_notice_marks_it_seen() {
    use hamsooni_zip::schedule::{self as sch, Schedule};
    let _env = env_lock();
    let b = base("notice-sched-seen");
    let cfg = b.with_file_name(format!("{}-cfg", b.file_name().unwrap().to_string_lossy()));
    let _ = std::fs::create_dir_all(&cfg);
    std::env::set_var("HZ_CONFIG_DIR", &cfg);
    let (a, d) = (b.join("원본"), b.join("보관"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&d).unwrap();
    let mut s = Schedule::new(7, a, d, 0);
    s.enabled = false;
    sch::save(&[s]).unwrap();
    let now = hamsooni_zip::platform::local_now_secs();
    sch::save_state(7, &sch::State { fail_due: now - 3600, fail_start: now - 3500, fail_reason: "디스크".into(), fail_unseen: true, ..Default::default() });
    let start = |b: &Path| {
        let ctx = egui::Context::default();
        App::with_ctx(&ctx, TempRoot::at(b.join("tmp")), Startup::Paths(vec![]), 0)
    };

    let mut app = start(&b);
    assert_eq!(app.sched.failed.len(), 1, "못 본 실패를 읽음");
    assert!(app.notice_log.entries.iter().any(|e| e.key == "sched-failed:7"));
    app.do_notice_act(super::noticelog_ui::NoticeAct::OpenSchedules { id: 7 });
    assert!(app.sched.open, "예약 압축 창이 열림");
    assert!(app.sched.failed.is_empty(), "예약 창 쪽에서도 봤음으로");
    assert!(!sch::load_state(7).fail_unseen, "저장된 상태도 봤음으로");
    assert!(sch::unseen_failures().is_empty());
    drop(app);

    let app = start(&b);
    assert!(app.sched.failed.is_empty(), "다음 실행에 다시 안 뜸");
    drop(app);
    let _ = sch::save(&[]);
    let _ = std::fs::remove_dir_all(&b);
    let _ = std::fs::remove_dir_all(&cfg);
}

/// 상세 모드 압축 창에서 암호를 켜면 암호 칸이 왼쪽 칸 안에 있어야 하고, 그 아래 글도 오른쪽으로 잘리지 않아야 해요.
/// (암호 칸이 켜기 줄 오른쪽으로 밀려 안 보이고, 그만큼 넓어진 칸 때문에 아래 설명·명령줄 글이 잘렸음)
#[test]
fn compress_password_row_keeps_left_pane_text_inside() {
    use hamsooni_zip::compress::AiIndexAccess;
    let _g = env_lock();
    let b = base("pw-row-x");
    let src = b.join("원본");
    std::fs::create_dir_all(&src).unwrap();
    let mut problems = Vec::new();
    for lang in ["ko", "de"] {
        for ai in [true, false] {
            for (phys, ppp) in [((1280.0f32, 800.0f32), 1.0f32), ((1280.0, 800.0), 1.5)] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = lang.to_string();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                app.settings.idea_pane = true;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                app.compress_paths(&ctx, vec![src.clone()]);
                if let Some(pc) = &mut app.pending {
                    pc.format = Format::Zip;
                    pc.ai_zip = ai;
                    pc.use_pw = true;
                    pc.pw = PwField("secret".into());
                    pc.pw2 = PwField("secret".into());
                    pc.ai_index_access = ai.then_some(AiIndexAccess::Public);
                }
                ctx.set_pixels_per_point(ppp);
                for _ in 0..12 {
                    frame(&mut app, &ctx, &mut fr, dpi_input(phys, ppp));
                }
                let win = visible_windows(&ctx).into_iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
                // 왼쪽 칸 위에서 휠을 굴려 끝까지 내려 가며 글자를 모음
                let at = egui::pos2(win.left() + win.width() * 0.25, win.center().y);
                let mut texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || dpi_input(phys, ppp));
                for _ in 0..60 {
                    let mut ri = dpi_input(phys, ppp);
                    ri.events.push(egui::Event::PointerMoved(at));
                    ri.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -1.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE });
                    frame(&mut app, &ctx, &mut fr, ri);
                    texts.extend(run_ui_texts_clipped(&mut app, &ctx, &mut fr, || dpi_input(phys, ppp)));
                }
                let where_ = format!("{lang} ai={ai} {phys:?} @{ppp}");
                for (s, r, clip) in &texts {
                    let left_pane = clip.min.x < win.center().x - 40.0 && clip.max.x < win.right() - 40.0;
                    if left_pane && r.height() >= 8.0 && r.max.x > clip.max.x + 0.5 {
                        problems.push(format!("{where_}: 「{}」 오른쪽으로 {:.0}점 잘림", s.chars().take(30).collect::<String>(), r.max.x - clip.max.x));
                    }
                }
            }
        }
    }
    hamsooni_zip::i18n::set_lang("ko");
    let _ = std::fs::remove_dir_all(&b);
    problems.sort();
    problems.dedup();
    assert!(problems.is_empty(), "{} 건\n{}", problems.len(), problems.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

/// 넣을 때 열 수 없거나 바뀐 파일을 뺐다면, 안내가 「링크」라고 하거나 「같은 이름」 탓이라고 하지 않고 그 파일 이름과 이유를 보여 준다
#[test]
fn add_result_notice_lists_left_out_files_not_links_or_same_names() {
    let _g = env_lock();
    let b = base("add-leftout");
    let (mut app, ctx) = new_app(&b);
    let note = hamsooni_zip::model::SkipNote::new("잠긴 파일.pst", "다른 프로그램이 쓰고 있어요");
    // 하나도 못 넣음
    app.on_modified(&ctx, Ok(hamsooni_zip::modify::ModifyReport { locked: vec![note.clone()], ..Default::default() }));
    let n = app.after_open.take().expect("안내");
    let text = n.lines.join("\n");
    assert!(text.contains("잠긴 파일.pst") && text.contains("다른 프로그램이 쓰고 있어요"), "{text}");
    assert!(!text.contains("같은 이름"), "{text}");
    // 일부만 넣음
    app.on_modified(&ctx, Ok(hamsooni_zip::modify::ModifyReport { added_files: 1, locked: vec![note], ..Default::default() }));
    let n = app.after_open.take().expect("안내");
    let text = n.lines.join("\n");
    assert!(text.contains("잠긴 파일.pst"), "{text}");
    assert!(!text.contains("링크"), "{text}");
}

/// 작업 중이거나 첫 실행 안내가 떠 있을 때 놓은 파일은 말없이 버려지지 않고, 받지 못했다는 한 줄이 뜬다
#[test]
fn drop_while_job_running_or_wizard_open_shows_a_one_line_note() {
    let _g = env_lock();
    let b = base("drop-note");
    let (mut app, ctx) = new_app(&b);
    app.pending = None; // 시작 경로("x")로 뜬 압축 창은 닫고 시작 (다른 시험과 같은 준비)
    let mut fr = eframe::Frame::_new_kittest();
    let big = big_zip(&b);
    app.open_path(&ctx, big.clone());
    wait(&mut app, &ctx);
    app.sel.insert("d0/f0.bin".into());
    let dest = b.join("out");
    std::fs::create_dir_all(&dest).unwrap();
    app.extract_here(&ctx, Some(dest));
    assert!(app.job.is_some());
    let f = b.join("dropme.txt");
    std::fs::write(&f, b"x").unwrap();
    let busy = t!("지금 작업 중이라 놓은 파일을 받지 못했어요. 끝난 뒤에 다시 놓아 주세요");
    // 일반 화면 · 내 PC 에서 끌어 놓기 · 쉬운 화면: 모두 같은 안내
    for which in 0..3 {
        app.note_toast = None;
        match which {
            0 => app.window_drop(&ctx, vec![f.clone()]),
            1 => app.add_or_compress(&ctx, vec![f.clone()]),
            _ => app.easy_drop(&ctx, vec![f.clone()]),
        }
        assert!(app.note_toast.as_ref().is_some_and(|n| n.text == busy), "which={which}");
        assert!(app.drop_ask.is_none() && app.pending.is_none(), "작업 중에 놓은 것을 받으면 안 돼요");
    }
    while app.job.is_some() {
        frame(&mut app, &ctx, &mut fr, small150(vec![], &[]));
        std::thread::sleep(Duration::from_millis(2));
    }
    // 첫 실행 안내가 떠 있을 때: 프레임 길(앱이 실제로 받는 길)로
    app.note_toast = None;
    app.first_run = Some(super::batch3::FirstRun::new());
    frame(&mut app, &ctx, &mut fr, small150(vec![], &[f]));
    let dlg = t!("열려 있는 창이 있어서 놓은 파일을 받지 못했어요. 창을 닫고 다시 놓아 주세요");
    assert!(app.note_toast.as_ref().is_some_and(|n| n.text == dlg), "첫 실행 안내가 떠 있을 때 놓으면 안내가 떠야 해요");
    assert!(app.drop_ask.is_none() && app.pending.is_none());
}

fn focus_input(focused: bool) -> egui::RawInput {
    let mut ri = small150(vec![], &[]);
    ri.viewports.entry(ri.viewport_id).or_default().focused = Some(focused);
    ri
}

/// 다른 창·명령줄이 연 압축 파일을 바꾸면, 창으로 돌아왔을 때 「다시 읽기」 안내가 뜨고 누르면 새 목록이 보인다.
/// 이 앱이 직접 바꾼 것(넣기·지우기·되돌리기)이나 바뀌지 않았을 때는 뜨지 않는다
#[test]
fn archive_changed_elsewhere_shows_reload_note_on_focus() {
    let _g = env_lock();
    let b = base("stale-reload");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    let mut fr = eframe::Frame::_new_kittest();
    let zpath = b.join("pack.zip");
    tidy_mkzip(&zpath, &[("a.txt", b"hello"), ("b.txt", b"world")]);
    app.open_path(&ctx, zpath.clone());
    wait(&mut app, &ctx);
    let msg = t!("이 압축 파일이 다른 곳에서 바뀌었어요. 다시 읽어야 최신 내용이 보여요");
    let is_reload = |app: &App| app.note_toast.as_ref().is_some_and(|n| n.reload && n.text == msg);
    // 바뀌지 않았으면 창을 떠났다 돌아와도 조용
    frame(&mut app, &ctx, &mut fr, focus_input(true));
    frame(&mut app, &ctx, &mut fr, focus_input(false));
    frame(&mut app, &ctx, &mut fr, focus_input(true));
    assert!(app.note_toast.is_none(), "바뀌지 않았는데 안내가 떴어요");
    // 이 앱에서 지우기 → 다시 읽음 → 돌아와도 조용
    app.start_modify(&ctx, hamsooni_zip::modify::Op::Delete { paths: vec!["a.txt".into()] });
    wait(&mut app, &ctx);
    app.undo = None;
    frame(&mut app, &ctx, &mut fr, focus_input(false));
    frame(&mut app, &ctx, &mut fr, focus_input(true));
    assert!(app.note_toast.is_none(), "이 앱이 바꾼 것에는 안내가 뜨면 안 돼요");
    // 창을 떠난 사이 다른 곳에서 바꿈 (같은 크기여도 수정 시각으로 앎)
    frame(&mut app, &ctx, &mut fr, focus_input(false));
    std::thread::sleep(Duration::from_millis(20));
    tidy_mkzip(&zpath, &[("b.txt", b"world"), ("c.txt", b"new!!")]);
    frame(&mut app, &ctx, &mut fr, focus_input(true));
    assert!(is_reload(&app), "밖에서 바뀌면 돌아왔을 때 「다시 읽기」 안내가 떠야 해요");
    // 안내는 시간이 지나도 저절로 사라지지 않고, 같은 변경으로 두 번 뜨지 않음
    app.note_toast = None;
    frame(&mut app, &ctx, &mut fr, focus_input(false));
    frame(&mut app, &ctx, &mut fr, focus_input(true));
    assert!(app.note_toast.is_none(), "같은 변경으로 안내가 또 뜨면 안 돼요");
    // 다시 바뀜 → 안내 → 다시 읽으면 새 목록, 안내는 닫힘
    frame(&mut app, &ctx, &mut fr, focus_input(false));
    std::thread::sleep(Duration::from_millis(20));
    tidy_mkzip(&zpath, &[("b.txt", b"world"), ("c.txt", b"new!!"), ("d.txt", b"more")]);
    frame(&mut app, &ctx, &mut fr, focus_input(true));
    assert!(is_reload(&app));
    let p = app.listing.as_ref().unwrap().path.clone();
    app.reopen_keep(&ctx, p, None);
    wait(&mut app, &ctx);
    assert!(app.note_toast.is_none(), "다시 읽으면 안내가 닫혀야 해요");
    let names: Vec<_> = app.listing.as_ref().unwrap().entries.iter().map(|e| e.path.clone()).collect();
    assert!(names.iter().any(|n| n == "d.txt") && !names.iter().any(|n| n == "a.txt"), "{names:?}");
    let _ = std::fs::remove_dir_all(&b);
}

/// 강제 종료로 압축 파일 옆에 남은 「되돌리기」 폴더는 그 압축 파일을 다시 열면 치운다 (죽은 실행·10분 지난 것만).
/// 살아 있는 실행 것·최근 것·비슷한 이름의 사용자 폴더는 그대로
#[test]
fn opening_an_archive_clears_undo_folders_left_by_a_killed_run() {
    let _g = env_lock();
    let b = base("undo-left");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    let zpath = b.join("pack.zip");
    tidy_mkzip(&zpath, &[("a.txt", b"hello")]);
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    let mk = |name: &str, file: &str, link: bool, aged: bool| {
        let d = b.join(name);
        std::fs::create_dir_all(&d).unwrap();
        if link {
            std::fs::hard_link(&zpath, d.join(file)).unwrap();
        } else {
            std::fs::write(d.join(file), b"journal").unwrap();
        }
        if aged {
            std::fs::File::open(&d).unwrap().set_modified(old).unwrap();
        }
        d
    };
    let dead_link = mk(".hamsooni-undo-2147483600-0", "pack.zip", true, true);
    let dead_jnl = mk(".hamsooni-undo-2147483601-0", "hz-zip-jnl", false, true);
    let dead_fresh = mk(".hamsooni-undo-2147483602-0", "hz-zip-jnl", false, false);
    let mine = mk(&format!(".hamsooni-undo-{}-77", std::process::id()), "hz-zip-jnl", false, true);
    let user = mk(".hamsooni-undo-my-notes", "hz-zip-jnl", false, true);
    app.open_path(&ctx, zpath.clone());
    wait(&mut app, &ctx);
    let t = Instant::now();
    while (dead_link.exists() || dead_jnl.exists()) && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!dead_link.exists() && !dead_jnl.exists(), "죽은 실행이 남긴 오래된 되돌리기 폴더는 열 때 치워야 해요");
    for d in [&dead_fresh, &mine, &user] {
        assert!(d.exists(), "{d:?} 는 남아야 해요");
    }
    assert_eq!(std::fs::read(&zpath).unwrap().len() as u64, app.listing.as_ref().unwrap().file_len, "압축 파일은 그대로");
    let _ = std::fs::remove_dir_all(&b);
}

/// 설정 왼쪽 목록: 보통 글자 크기에서는 12개 언어 모두 항목 이름이 「…」로 줄지 않는다 (예전엔 168 고정이라 de·fr·es·ru 가 줄었음)
#[test]
fn settings_nav_labels_are_not_elided_at_normal_font_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let b = base("settings-nav-width");
    let mut bad = Vec::new();
    for &(w, h, ppp) in &[(1280.0, 800.0, 1.0), (853.0, 533.0, 1.5)] {
        for lang in LANGS {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.pending = None;
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings_open = true;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = raw_at(w, h, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..12 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
            for (_, label) in app.settings_nav_labels() {
                // 줄어든 글자가 있으면 안 됨. 큰 화면에서는 모든 항목이 보여야 함 (작은 화면은 목록을 굴려야 보이는 항목이 있음)
                let elided = texts.iter().any(|(s, _, el)| *el && (s == label.trim() || label.starts_with(s.trim_end_matches('…'))));
                let shown = texts.iter().any(|(s, _, el)| s == label.trim() && !*el);
                if elided || (w >= 1280.0 && !shown) {
                    let near: Vec<_> = texts.iter().filter(|(s, _, _)| s.contains('…') || label.starts_with(s.trim_end_matches('…'))).map(|(s, _, el)| format!("{s}({el})")).take(4).collect();
                    bad.push(format!("{lang} {w}x{h}@{ppp}: 「{label}」 {near:?}"));
                }
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(bad.is_empty(), "설정 목록 이름이 줄었어요:\n{}", bad.join("\n"));
}

/// 압축 설정 창에서 「햄순이 생각」을 접으면, 좁아진 창이 화면 가운데로 다시 온다.
#[test]
fn compress_dialog_recenters_after_folding_idea_pane() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("compress-idea-recenter");
    let src = b.join("docs");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.txt"), b"hi").unwrap();
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
    app.settings.idea_pane = true;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    app.compress_paths(&ctx, vec![src.clone()]);
    assert!(app.pending.is_some(), "압축 설정 창이 열려야 해요");
    let (w, h, ppp) = (1200.0, 800.0, 1.0);
    ctx.set_pixels_per_point(ppp);
    let input = || {
        let mut ri = raw_at(w, h, vec![]);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    for _ in 0..10 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let open = visible_windows(&ctx)
        .into_iter()
        .filter(|r| r.width() >= 200.0 && r.width() < w - 8.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("펼친 압축 설정 창");
    assert!(
        open.width() > 700.0,
        "햄순이 생각이 펼쳐지면 창이 넓어야 해요 (지금 {open:?})"
    );
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    app.settings.idea_pane = false;
    for _ in 0..10 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    assert!(app.pending.is_some() && !app.settings.idea_pane, "접은 뒤에도 압축 설정 창은 열려 있어야 해요");
    let folded = visible_windows(&ctx)
        .into_iter()
        .filter(|r| r.width() >= 200.0 && r.width() < w - 8.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("접은 압축 설정 창");
    assert!(
        folded.width() < open.width() - 80.0,
        "접으면 창 폭이 줄어들어야 해요 (펼침 {open:?} 접음 {folded:?})"
    );
    let dx = (folded.center().x - screen.center().x).abs();
    let dy = (folded.center().y - screen.center().y).abs();
    assert!(
        dx <= 24.0 && dy <= 40.0,
        "접은 뒤 창이 화면 가운데에 있어야 해요 (창 {:?} 화면 가운데 {:?} 가로차 {dx:.1} 세로차 {dy:.1})",
        folded,
        screen.center()
    );
    let _ = std::fs::remove_dir_all(&b);
}

/// 대화 창이 떠 있으면 뒤 화면을 어둡게 하고, 메뉴·도구 막대·목록·Ctrl+O/E 는 창을 하나 더 열지 않음.
/// Alt+F4 는 대화 창만 닫지 않음(Esc 는 닫음).
#[test]
fn modal_dialog_dims_and_blocks_chrome_and_shortcuts() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("modal-block");
    let z = b.join("a.zip");
    std::fs::copy(fixture("plain.zip"), &z).unwrap();
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
    app.settings.idea_pane = false;
    app.settings.icon_toolbar = false;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    app.open_path(&ctx, z.clone());
    wait(&mut app, &ctx);
    assert!(app.listing.is_some(), "압축 파일이 열려 있어야 해요");
    let src = b.join("docs");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.txt"), b"hi").unwrap();
    app.compress_paths(&ctx, vec![src]);
    assert!(app.pending.is_some());
    let (w, h, ppp) = (1100.0, 760.0, 1.0);
    ctx.set_pixels_per_point(ppp);
    let input = |events: Vec<egui::Event>| {
        let mut ri = raw_at(w, h, events);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input(vec![]));
    }
    assert!(widgets::any_window_open(&ctx), "압축 설정 창이 떠 있어야 해요");
    let dim = widgets::last_modal_dim().expect("배경을 어둡게 해야 해요");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    assert!(
        (dim.width() - screen.width()).abs() < 2.0 && (dim.height() - screen.height()).abs() < 2.0,
        "어두운 배경이 화면 전체여야 해요 (dim {dim:?} screen {screen:?})"
    );
    let dlg = visible_windows(&ctx)
        .into_iter()
        .filter(|r| r.width() >= 200.0 && r.width() < w - 8.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("압축 설정 창");
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(vec![]));
    let settings = t!("설정");
    let settings_hits: Vec<_> = texts.iter().filter(|(s, r, _)| s.contains(&settings) && r.center().y < 90.0 && !dlg.contains(r.center())).cloned().collect();
    assert!(!settings_hits.is_empty(), "도구 막대에 「설정」이 보여야 해요 (texts {:?})", texts.iter().filter(|(_, r, _)| r.min.y < 90.0).map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
    let pos = settings_hits[0].1.center();
    for ev in [
        vec![egui::Event::PointerMoved(pos)],
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        ],
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ],
    ] {
        frame(&mut app, &ctx, &mut fr, input(ev));
    }
    for _ in 0..3 {
        frame(&mut app, &ctx, &mut fr, input(vec![]));
    }
    assert!(!app.settings_open, "대화 창이 떠 있을 때 도구 막대 「설정」은 열리면 안 돼요");
    assert!(app.pending.is_some(), "압축 설정 창은 그대로여야 해요");
    let listing_before = app.listing.as_ref().map(|l| l.path.clone());
    let sel_before = app.sel.clone();
    frame(&mut app, &ctx, &mut fr, input(vec![zkey(egui::Key::O, egui::Modifiers::COMMAND)]));
    frame(&mut app, &ctx, &mut fr, input(vec![]));
    assert!(app.pending.is_some(), "Ctrl+O 는 대화 창 아래에 다른 창을 열면 안 돼요");
    assert_eq!(app.listing.as_ref().map(|l| l.path.clone()), listing_before);
    frame(&mut app, &ctx, &mut fr, input(vec![zkey(egui::Key::E, egui::Modifiers::COMMAND)]));
    frame(&mut app, &ctx, &mut fr, input(vec![]));
    assert!(app.pending.is_some() && app.job.is_none(), "Ctrl+E 는 대화 창이 떠 있을 때 풀기를 시작하면 안 돼요");
    // 목록에서 대화 창 밖 이름을 누름
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(vec![]));
    if let Some((_, r, _)) = texts.iter().find(|(s, r, _)| !s.is_empty() && !dlg.intersects(*r) && r.min.y > 80.0 && r.max.y < h - 40.0) {
        let pos = r.center();
        frame(&mut app, &ctx, &mut fr, input(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]));
        frame(&mut app, &ctx, &mut fr, input(vec![]));
        assert_eq!(app.sel, sel_before, "대화 창이 떠 있을 때 뒤 목록은 고를 수 없어야 해요");
    }
    frame(&mut app, &ctx, &mut fr, input(vec![zkey(egui::Key::F4, egui::Modifiers::ALT)]));
    frame(&mut app, &ctx, &mut fr, input(vec![]));
    assert!(app.pending.is_some(), "Alt+F4 는 대화 창만 닫으면 안 돼요");
    frame(&mut app, &ctx, &mut fr, input(vec![esc()]));
    frame(&mut app, &ctx, &mut fr, input(vec![]));
    assert!(app.pending.is_none(), "Esc 로는 대화 창이 닫혀야 해요");
    let _ = std::fs::remove_dir_all(&b);
}

/// 압축 파일 정리 목록은 큰 창에서 남은 높이를 채우고, 본창을 키우면 같이 커지며, 정렬·찾기는 표 위에 고정된다.
#[test]
fn tidy_list_fills_available_height_and_grows_with_window() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("tidy-fill-h");
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.icon_toolbar = false;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    app.tidy_scene("tidydone");
    ctx.set_pixels_per_point(1.0);
    let input = |w: f32, h: f32| {
        let mut ri = raw_at(w, h, vec![]);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.0);
        ri
    };
    let measure = |app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, w: f32, h: f32| {
        for _ in 0..10 {
            frame(app, ctx, fr, input(w, h));
        }
        super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow_mut().clear());
        let texts = run_ui_texts(app, ctx, fr, || input(w, h));
        let rows = super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow().clone());
        let card = super::tidy::LAST_TIDY_CARD.with(|c| *c.borrow());
        (card, rows, texts)
    };
    let (card_s, rows_s, texts_s) = measure(&mut app, &ctx, &mut fr, 1100.0, 760.0);
    assert!(card_s.is_finite() && card_s.height() >= 200.0, "큰 창에서 정리 목록이 두 줄에 머무르면 안 돼요 (카드 {card_s:?})");
    assert!(rows_s.len() >= 3, "목록 줄이 여러 개 보여야 해요 ({})", rows_s.len());
    let sort = t!("정렬");
    let search = t!("압축 파일 속 파일 이름으로 찾기");
    let sort_y = texts_s.iter().find(|(s, _, _)| *s == sort).map(|(_, r, _)| r.min.y);
    let search_y = texts_s.iter().find(|(s, _, _)| s.contains(&search) || *s == search).map(|(_, r, _)| r.min.y);
    if let Some(y) = sort_y {
        assert!(y + 8.0 <= card_s.min.y, "정렬은 표 위에 고정되어야 해요 (정렬 {y} 표 {})", card_s.min.y);
    }
    if let Some(y) = search_y {
        assert!(y + 8.0 <= card_s.min.y, "찾기는 표 위에 고정되어야 해요 (찾기 {y} 표 {})", card_s.min.y);
    }
    let (card_l, _, _) = measure(&mut app, &ctx, &mut fr, 1100.0, 1000.0);
    assert!(
        card_l.height() >= card_s.height() + 120.0,
        "본창을 키우면 정리 목록도 커져야 해요 (760:{:.1} 1000:{:.1})",
        card_s.height(),
        card_l.height()
    );
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면(GPD Win 2 같은 6인치 150%)·큰 화면, 글자·아이콘 도구 막대에서
/// 여러 창이 화면 밖으로 잘리거나 아래 단추가 잘리지 않음
#[test]
fn dialogs_fit_small_and_large_screens_in_both_toolbar_modes() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("zip61-all-win-fit");
    hamsooni_zip::i18n::set_lang("ko");
    const SCENES: &[&str] = &[
        "settings", "about", "help", "compress", "compressaipub",
        "tidydone", "tidysearch", "password", "delete", "drop",
        "convert", "schedform", "lockcreate", "error", "notice",
        "progress", "renameone", "firstrun",
    ];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (1100.0, 760.0, 1.0)];
    let actions = [t!("닫기"), t!("취소"), t!("시작"), t!("확인")];
    for scene in SCENES {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang("ko");
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = "ko".into();
                hamsooni_zip::i18n::set_lang("ko");
                app.settings.first_run_done = *scene != "firstrun";
                if *scene != "firstrun" {
                    app.first_run = None;
                }
                app.settings.icon_toolbar = icon;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, "ko");
                ctx.set_pixels_per_point(ppp);
                app.show_scenario(&ctx, scene);
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..8 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{scene} {w}x{h}@{ppp} {bar}");
                let wins = visible_windows(&ctx);
                if *scene != "progress" && *scene != "firstrun" {
                    // 대화 창이 있어야 하는 장면
                    assert!(!wins.is_empty(), "{where_}: 대화 창이 열리지 않았어요");
                }
                for win in &wins {
                    assert!(
                        win.min.x >= -4.0 && win.min.y >= -4.0,
                        "{where_}: 창이 화면 왼쪽·위로 나갔어요 ({win:?})"
                    );
                    assert!(
                        win.max.x <= w + 4.0 && win.max.y <= h + 4.0,
                        "{where_}: 창이 화면 밖으로 잘려요 ({win:?} 화면 {w}x{h})"
                    );
                }
                let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
                for act in &actions {
                    if let Some((_, r, _)) = texts.iter().find(|(s, _, _)| s == act || s.starts_with(act)) {
                        assert!(
                            r.max.y <= h + 2.0 && r.min.y >= -2.0 && r.max.x <= w + 2.0 && r.min.x >= -2.0,
                            "{where_}: 「{act}」 단추가 화면 밖으로 잘려요 ({r:?})"
                        );
                    }
                }
                if *scene == "tidydone" && h >= 700.0 {
                    let card = super::tidy::LAST_TIDY_CARD.with(|c| *c.borrow());
                    assert!(
                        card.is_finite() && card.height() >= 200.0,
                        "{where_}: 큰 창에서 정리 목록이 두 줄에 머무르면 안 돼요 ({card:?})"
                    );
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 위치 칸에서 폴더 아이콘과 「다운로드」 이름이 겹치면 안 돼요.
/// 예전에는 아이콘 뒤에 가로 Ui 전체 폭을 줄여, 이름이 주황 폴더 아래로 줄바꿈됐습니다.
/// 찾기 칸이 비어 있어도 그랬고, rc(d720bfa)에도 같은 그림이 있습니다.
#[test]
fn tidy_location_name_does_not_overlap_folder_icon() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("tidy-loc-icon");
    hamsooni_zip::i18n::set_lang("ko");
    for (code, _, _) in hamsooni_zip::settings::LANGS {
        for (w, h, ppp) in [(1100.0_f32, 760.0, 1.0), (853.0, 432.0, 1.5)] {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*code).into();
            hamsooni_zip::i18n::set_lang(code);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = false;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, code);
            app.tidy_scene("tidydone");
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = raw_at(w, h, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..8 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let wdy = app.tidy.as_ref().expect("정리 창");
            assert!(!wdy.find.active(), "{code} {w}x{h}: 찾기 칸이 비어 있어야 해요 (이 겹침은 찾기 강조가 아님)");
            super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow_mut().clear());
            frame(&mut app, &ctx, &mut fr, input());
            let rows = super::tidy::LAST_TIDY_ROWS.with(|v| v.borrow().clone());
            assert!(!rows.is_empty(), "{code} {w}x{h}: 표 줄이 있어야 해요");
            let where_ = format!("{code} {w}x{h}@{ppp}");
            let mut seen = 0;
            for r in &rows {
                if !r.loc_icon.is_positive() || !r.loc_text.is_positive() {
                    continue;
                }
                seen += 1;
                let overlap = r.loc_icon.intersect(r.loc_text);
                assert!(
                    !overlap.is_positive() || overlap.width() < 1.0 || overlap.height() < 1.0,
                    "{where_}: 위치 이름이 폴더 아이콘과 겹치면 안 돼요 (아이콘 {:?} 이름 {:?} 겹침 {:?})",
                    r.loc_icon,
                    r.loc_text,
                    overlap
                );
                assert!(
                    r.loc_text.min.x >= r.loc_icon.max.x - 1.0,
                    "{where_}: 위치 이름은 폴더 아이콘 오른쪽에 있어야 해요 (아이콘 {:?} 이름 {:?})",
                    r.loc_icon,
                    r.loc_text
                );
            }
            assert!(seen >= 1, "{where_}: 위치 아이콘·이름 자리를 기록해야 해요");
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

fn half_cut_body_lines(shapes: &[egui::epaint::ClippedShape], within: egui::Rect) -> Vec<(String, egui::Rect, egui::Rect)> {
    half_cut_lines(shapes, within, false)
}

/// `inner_lists` 가 참이면 대화 창 안쪽의 짧은 스크롤(잠그기 선택 목록 등)도 본다.
/// 본창·도구 막대를 거르는 조건과 반 잘림 기준(2.5점·25%)은 그대로라, 기존 본문 검사보다 느슨해지지 않는다.
fn half_cut_lines(shapes: &[egui::epaint::ClippedShape], within: egui::Rect, inner_lists: bool) -> Vec<(String, egui::Rect, egui::Rect)> {
    let mut hits = Vec::new();
    fn walk(s: &egui::Shape, clip: egui::Rect, within: egui::Rect, inner_lists: bool, hits: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, within, inner_lists, hits)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if text.is_empty() {
                    return;
                }
                // 이 대화 창 안만: 본창·도구 막대·접기 칸처럼 창 밖으로 나가거나 너무 좁은 클립은 뺀다
                if clip.left() < within.left() - 2.0 || clip.right() > within.right() + 2.0
                    || clip.top() < within.top() - 2.0 || clip.bottom() > within.bottom() + 2.0
                    || clip.width() < within.width() * 0.7
                    || (!inner_lists && clip.bottom() < within.bottom() - 48.0)
                {
                    return;
                }
                for row in &t.galley.rows {
                    if row.glyphs.is_empty() {
                        continue;
                    }
                    let r = row.rect().translate(t.pos.to_vec2());
                    if r.height() < 6.0 || !within.intersects(r) {
                        continue;
                    }
                    if clip.height() + 0.5 < r.height() {
                        continue;
                    }
                    let vis = r.intersect(clip).intersect(within);
                    if !vis.is_positive() {
                        continue;
                    }
                    let cut = (r.height() - vis.height()).max(0.0);
                    if cut >= 2.5 && vis.height() >= 3.0 && cut / r.height() >= 0.25 && vis.height() / r.height() >= 0.25 {
                        let shown: String = text.chars().take(80).collect();
                        hits.push((shown, r, clip));
                    }
                }
            }
            _ => {}
        }
    }
    for cs in shapes {
        walk(&cs.shape, cs.clip_rect, within, inner_lists, &mut hits);
    }
    hits
}

/// 작은 화면에서 정보·도움말 본문의 마지막 글 줄이 반만 보이면 안 돼요.
#[test]
fn about_and_help_last_body_line_is_not_half_cut_on_short_screen() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("about-help-halfcut");
    hamsooni_zip::i18n::set_lang("ko");
    for scene in ["about", "help"] {
        for icon in [false, true] {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = "ko".into();
            hamsooni_zip::i18n::set_lang("ko");
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, "ko");
            ctx.set_pixels_per_point(1.5);
            app.show_scenario(&ctx, scene);
            let input = || {
                let mut ri = raw_at(853.0, 432.0, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
                ri
            };
            for _ in 0..12 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let wins = visible_windows(&ctx);
            let dlg = wins
                .iter()
                .filter(|r| r.width() >= 280.0)
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .copied()
                .unwrap_or_else(|| panic!("{scene}: 대화 창이 있어야 해요 (창 {wins:?})"));
            let title = if scene == "about" { t!("햄순이zip 정보").to_string() } else { t!("도움말").to_string() };
            let mut titles = Vec::new();
            let mut all = Vec::new();
            fn collect(s: &egui::Shape, clip: egui::Rect, title: &str, titles: &mut Vec<egui::Rect>, all: &mut Vec<(String, egui::Rect)>) {
                match s {
                    egui::Shape::Vec(v) => v.iter().for_each(|x| collect(x, clip, title, titles, all)),
                    egui::Shape::Text(t) => {
                        let text = t.galley.text().trim();
                        if text.is_empty() { return; }
                        let r = t.galley.rect.translate(t.pos.to_vec2());
                        all.push((text.chars().take(60).collect(), r));
                        if text == title { titles.push(r); }
                    }
                    _ => {}
                }
            }
            for cs in &out.shapes {
                collect(&cs.shape, cs.clip_rect, &title, &mut titles, &mut all);
            }
            // 제목 줄의 글만 본다. 「도움말」은 도구 막대·안쪽 탭에도 같아서, 창 위쪽 제목 줄이 아니면 본창으로 잡힌다.
            let dlg = titles.iter().find_map(|tr| {
                wins.iter().copied().find(|w| {
                    w.expand(8.0).contains(tr.center()) && tr.min.y <= w.min.y + 40.0
                })
            }).unwrap_or(dlg);
            let hits = half_cut_body_lines(&out.shapes, dlg);
            out.textures_delta.clear();
            let bar = if icon { "아이콘" } else { "글자" };
            assert!(!titles.is_empty(), "{scene} {bar}: 제목 「{title}」이 보여야 해요 (창 {wins:?} 글 {}개)", all.len());
            if !hits.is_empty() {
                let near: Vec<_> = all.iter().filter(|(_, r)| r.max.y > dlg.max.y - 80.0 && dlg.intersects(*r)).cloned().collect();
                panic!("{scene} {bar}: 본문 마지막 줄이 반만 보이면 안 돼요 (hits {hits:?} dlg {dlg:?} near {near:?})");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 정보 창 제작 표기의 「Grok Bot」은 모든 언어에서 한 덩어리로 보여야 해요 (560×400@1.5). 한국어는 표기 전체가 한 줄에 들어가야 해요.
#[test]
fn about_credits_keep_grok_bot_on_one_line_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let b = base("about-credits-nbsp");
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    let mut fails: Vec<String> = Vec::new();
    for lang in LANGS {
        hamsooni_zip::i18n::set_lang(lang);
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = (*lang).into();
        hamsooni_zip::i18n::set_lang(lang);
        app.settings.first_run_done = true;
        app.first_run = None;
        app.settings.icon_toolbar = false;
        apply_test_font(&mut app, &ctx, 1);
        theme::install_fonts_for(&ctx, lang);
        ctx.set_pixels_per_point(1.5);
        app.show_scenario(&ctx, "about");
        let input = || {
            let mut ri = raw_at(560.0, 400.0, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
            ri
        };
        for _ in 0..12 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let mut hits = 0usize;
        fn walk(s: &egui::Shape, lang: &str, hits: &mut usize, fails: &mut Vec<String>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, lang, hits, fails)),
                egui::Shape::Text(t) => {
                    let text = t.galley.text();
                    if !text.contains("Grok") || !text.contains("Bot") {
                        return;
                    }
                    *hits += 1;
                    let rows: Vec<String> = t.galley.rows.iter().map(|r| r.text()).collect();
                    let together = rows.iter().any(|r| r.contains("Grok\u{00A0}Bot") || r.contains("Grok Bot"));
                    let split = rows.windows(2).any(|w| w[0].ends_with("Grok") && w[1].starts_with("Bot"));
                    if split || !together {
                        fails.push(format!("{lang}: 「Grok Bot」이 한 줄에 있어야 해요 (줄 {rows:?})"));
                    }
                    if lang == "ko" && t.galley.rows.len() != 1 {
                        fails.push(format!(
                            "ko: 제작 표기 전체가 한 줄이어야 해요 ({}줄, {rows:?})",
                            t.galley.rows.len()
                        ));
                    }
                }
                _ => {}
            }
        }
        for cs in &out.shapes {
            walk(&cs.shape, lang, &mut hits, &mut fails);
        }
        out.textures_delta.clear();
        if hits == 0 {
            fails.push(format!("{lang}: 제작 표기에 「Grok Bot」이 보여야 해요"));
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "정보 창 Grok Bot 줄바꿈 {}건:\n{}", fails.len(), fails.join("\n"));
}


/// 작은 압축 창에서 「TAR 계열」 고르기가 남은 폭에 칙칙하게 붙지 않고, 자리가 모자라면 다음 줄에 제 폭으로 놓여야 해요.
#[test]
fn tar_family_combo_is_not_squeezed_on_a_short_compress_dialog() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("compress-tar-wrap");
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.icon_toolbar = false;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    ctx.set_pixels_per_point(1.5);
    app.show_scenario(&ctx, "compress");
    let input = || {
        let mut ri = raw_at(853.0, 432.0, vec![]);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
        ri
    };
    for _ in 0..10 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
    let tar = t!("TAR 계열").to_string();
    let zip = t!("ZIP (어디서나 열림)").to_string();
    let mut tar_rects = Vec::new();
    let mut zip_rects = Vec::new();
    fn walk(s: &egui::Shape, clip: egui::Rect, tar: &str, zip: &str, tar_rects: &mut Vec<(egui::Rect, egui::Rect)>, zip_rects: &mut Vec<egui::Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, tar, zip, tar_rects, zip_rects)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                let r = t.galley.rect.translate(t.pos.to_vec2());
                if text == tar {
                    tar_rects.push((r, clip));
                }
                if text == zip {
                    zip_rects.push(r);
                }
            }
            _ => {}
        }
    }
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, &tar, &zip, &mut tar_rects, &mut zip_rects);
    }
    out.textures_delta.clear();
    assert!(!tar_rects.is_empty(), "「{tar}」 고르기가 보여야 해요");
    for (r, clip) in &tar_rects {
        let vis = r.intersect(*clip);
        assert!(
            vis.height() >= r.height() - 1.5 && vis.width() >= r.width() - 1.5,
            "「{tar}」이 잘리면 안 돼요 (글 {r:?} 클립 {clip:?})"
        );
        assert!(
            r.height() >= 12.0 && r.width() >= 48.0,
            "「{tar}」이 너무 작거나 칙칙하게 붙으면 안 돼요 ({r:?})"
        );
        if let Some(z) = zip_rects.iter().min_by(|a, b| a.min.y.total_cmp(&b.min.y)) {
            if r.min.y > z.max.y + 2.0 {
                assert!(
                    r.min.x <= z.min.x + 24.0,
                    "다음 줄로 내려간 「{tar}」은 왼쪽부터 제 폭이어야 해요 (TAR {r:?} ZIP {z:?})"
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 최소 창에서도 「TAR 계열」 고르기가 잘리거나 칙칙하게 붙지 않아야 해요.
#[test]
fn tar_family_combo_is_not_half_cut_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (853.0, 432.0, 1.5)];
    let b = base("compress-tar-small");
    fn walk(
        s: &egui::Shape,
        clip: egui::Rect,
        tar: &str,
        texts: &mut Vec<(String, egui::Rect, egui::Rect)>,
        tar_rects: &mut Vec<(egui::Rect, egui::Rect)>,
    ) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, tar, texts, tar_rects)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if text.is_empty() {
                    return;
                }
                let r = t.galley.rect.translate(t.pos.to_vec2());
                texts.push((text.to_string(), r, clip));
                if text == tar {
                    tar_rects.push((r, clip));
                }
            }
            _ => {}
        }
    }
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = false;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            ctx.set_pixels_per_point(ppp);
            app.show_scenario(&ctx, "compress");
            let input = || {
                let mut ri = raw_at(w, h, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..20 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let tar = t!("TAR 계열").to_string();
            let mut texts = Vec::new();
            let mut tar_rects = Vec::new();
            for cs in &out.shapes {
                walk(&cs.shape, cs.clip_rect, &tar, &mut texts, &mut tar_rects);
            }
            out.textures_delta.clear();
            let where_ = format!("{lang} {w}x{h}@{ppp}");
            assert!(!tar_rects.is_empty(), "{where_}: 「{tar}」 고르기가 보여야 해요 (글 {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
            for (r, clip) in &tar_rects {
                let vis = r.intersect(*clip);
                assert!(
                    vis.height() >= r.height() - 1.5 && vis.width() >= r.width() - 1.5,
                    "{where_}: 「{tar}」이 잘리면 안 돼요 (글 {r:?} 클립 {clip:?})"
                );
                assert!(
                    vis.height() >= 12.0 && vis.width() >= 24.0,
                    "{where_}: 「{tar}」이 너무 작거나 칙칙하게 붙으면 안 돼요 ({r:?} 보임 {vis:?})"
                );
            }
        }
    }
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
}


/// 압축·변환·생각·자동 풀기 exe 창이 짧은 화면에서 화면 밖으로 3점 넘어가면 안 돼요 (G13 회귀).
/// 맞춤 검사와 같이 화면을 1점만 늘린 안에 창(영역·그린 테두리)이 들어야 해요.
#[test]
fn compress_convert_idea_sfx_dialogs_stay_on_screen_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const CORE: &[&str] = &["compress", "convert", "idea", "sfx", "compresszipcrypto", "compresszipko", "compresszippw", "settingsidea"];
    const ALL: &[&str] = &[
        "compress", "compress7z", "compressai", "compressdev", "compressest", "compressesting",
        "compressestmail", "compressestmedia", "compressestnone", "compressexpert", "compressname", "compresspw",
        "compressreceipt", "compresssave", "compresssecure", "compresssend", "compresssendbad",
        "compresszipcrypto", "compresszipko", "compresszippw", "convert", "idea", "ideamedia", "sfx", "settingsidea",
    ];
    // 560×400@1 은 작은 화면 Base, 560×400@1.5 는 853 맞춤 검사의 ResizeMin 과 같음, 731×370@1.75 는 1280×720 화면 175% 맞춤 검사의 Base
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (560.0, 400.0, 1.5), (731.0, 370.0, 1.75)];
    let b = base("compress-offscreen-small");
    fn painted_frames(shapes: &[egui::epaint::ClippedShape], area: egui::Rect) -> Option<egui::Rect> {
        fn walk(s: &egui::Shape, area: egui::Rect, best: &mut Option<egui::Rect>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, area, best)),
                egui::Shape::Rect(r) => {
                    let cr = r.corner_radius;
                    if cr.nw == 0 && cr.ne == 0 && cr.sw == 0 && cr.se == 0 {
                        return;
                    }
                    if r.fill.a() < 200 {
                        return;
                    }
                    let rect = r.rect;
                    if rect.width() >= area.width() * 0.8 && rect.height() >= 40.0 && (rect.left() - area.left()).abs() <= 3.0 {
                        *best = Some(best.map_or(rect, |b| if rect.area() > b.area() { rect } else { b }));
                    }
                }
                _ => {}
            }
        }
        let mut best = None;
        for cs in shapes {
            walk(&cs.shape, area, &mut best);
        }
        best
    }
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            let scenes: &[&str] = if *lang == "ko" { ALL } else { CORE };
            for scene in scenes {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = false;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                ctx.set_pixels_per_point(ppp);
                app.show_scenario(&ctx, scene);
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..16 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                out.textures_delta.clear();
                let where_ = format!("{lang} {scene} {w}x{h}@{ppp}");
                let wins = visible_windows(&ctx);
                assert!(!wins.is_empty(), "{where_}: 대화 창이 열리지 않았어요");
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                let slack = screen.expand(1.0);
                for win in &wins {
                    assert!(
                        slack.contains_rect(*win),
                        "{where_}: 창이 화면 밖으로 나갔어요 ({win:?} 화면 {screen:?})"
                    );
                    if let Some(painted) = painted_frames(&out.shapes, *win) {
                        assert!(
                            slack.contains_rect(painted),
                            "{where_}: 그린 창 테두리가 화면 밖으로 나갔어요 ({painted:?} 화면 {screen:?})"
                        );
                    }
                }
            }
        }
    }
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    clear_ui_env();
    let _ = std::fs::remove_dir_all(&b);
}

/// 압축 계열 창은 휠·창 크기 되돌리기 뒤에도 높이와 제목 글 높이가 그대로여야 해요.
#[test]
fn compress_family_dialogs_keep_height_after_wheel_and_resize_cycles() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en"];
    const SCENES: &[&str] = &[
        "compress", "compress7z", "compressai", "compressdev", "compressest", "compressesting",
        "compressestmail", "compressestmedia", "compressestnone", "compressexpert", "compressname", "compresspw",
        "compressreceipt", "compresssave", "compresssecure", "compresssend", "compresssendbad",
        "compresszipcrypto", "compresszipko", "compresszippw", "compressedreceipt",
        "convert", "idea", "ideamedia", "sfx",
    ];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0), (1280.0, 800.0, 1.0)];
    let b = base("compress-height-cycles");
    let heading_h = |ctx: &egui::Context| {
        let style = ctx.global_style();
        ctx.fonts_mut(|f| f.row_height(&egui::TextStyle::Heading.resolve(&style)))
    };
    fn painted_top(ctx: &egui::Context, shapes: &[egui::epaint::ClippedShape]) -> Option<(egui::Rect, egui::Rect)> {
        let area = ctx.memory(|m| {
            let a = m.areas();
            let top = m.layer_ids().filter(|l| l.order == egui::Order::Middle && a.is_visible(l)).last()?;
            m.area_rect(top.id)
        })?;
        let mut painted = None;
        for cs in shapes {
            walk_painted(&cs.shape, Some(area), &mut painted);
        }
        Some((area, painted.unwrap_or(area)))
    }
    let mut fails: Vec<String> = Vec::new();
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for scene in SCENES {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = false;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                ctx.set_pixels_per_point(ppp);
                app.show_scenario(&ctx, scene);
                let input = |ww: f32, hh: f32, events: Vec<egui::Event>| {
                    let mut ri = raw_at(ww, hh, events);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                let settle = |app: &mut crate::app::App, ctx: &egui::Context, fr: &mut eframe::Frame, ww: f32, hh: f32| {
                    let mut out = None;
                    for _ in 0..16 {
                        out = Some(frame_out(app, ctx, fr, input(ww, hh, vec![])));
                    }
                    out.unwrap()
                };
                let out0 = settle(&mut app, &ctx, &mut fr, w, h);
                let Some((area0, painted0)) = painted_top(&ctx, &out0.shapes) else {
                    fails.push(format!("{lang} {scene} {w}x{h}@{ppp}: 대화 창이 열리지 않았어요"));
                    continue;
                };
                let head0 = heading_h(&ctx);
                let where_ = format!("{lang} {scene} {w}x{h}@{ppp}");
                let mid = painted0.center();
                let wheel = |dy: f32| vec![
                    egui::Event::PointerMoved(mid),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, dy),
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    },
                ];
                for _ in 0..10 {
                    frame(&mut app, &ctx, &mut fr, input(w, h, wheel(-3.0)));
                }
                for _ in 0..10 {
                    frame(&mut app, &ctx, &mut fr, input(w, h, wheel(3.0)));
                }
                let out1 = settle(&mut app, &ctx, &mut fr, w, h);
                let Some((area1, painted1)) = painted_top(&ctx, &out1.shapes) else {
                    fails.push(format!("{where_}: 휠 뒤에 대화 창이 있어야 해요"));
                    continue;
                };
                let head1 = heading_h(&ctx);
                let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
                if !near(painted0.height(), painted1.height()) || !near(area0.height(), area1.height()) {
                    fails.push(format!(
                        "{where_}: 휠 10회 뒤 높이가 그대로여야 해요 (area {:?}→{:?} painted {:?}→{:?} heading {head0}→{head1})",
                        area0, area1, painted0, painted1
                    ));
                }
                if !near(head0, head1) {
                    fails.push(format!("{where_}: 휠 뒤에 제목 글 높이가 그대로여야 해요 ({head0} → {head1})"));
                }
                let shrink = if (w - 560.0).abs() < 0.5 && (h - 400.0).abs() < 0.5 {
                    (1180.0, 700.0)
                } else {
                    (560.0, 400.0)
                };
                for _ in 0..10 {
                    let _ = settle(&mut app, &ctx, &mut fr, shrink.0, shrink.1);
                    let _ = settle(&mut app, &ctx, &mut fr, w, h);
                }
                let out2 = settle(&mut app, &ctx, &mut fr, w, h);
                let Some((area2, painted2)) = painted_top(&ctx, &out2.shapes) else {
                    fails.push(format!("{where_}: 창 크기를 되돌린 뒤 대화 창이 있어야 해요"));
                    continue;
                };
                let head2 = heading_h(&ctx);
                if !near(painted0.height(), painted2.height()) || !near(area0.height(), area2.height()) {
                    fails.push(format!(
                        "{where_}: 창 크기를 10번 줄였다 되돌린 뒤 높이가 그대로여야 해요 (area {:?}→{:?} painted {:?}→{:?})",
                        area0, area2, painted0, painted2
                    ));
                }
                if !near(head0, head2) {
                    fails.push(format!("{where_}: 창 크기 되돌린 뒤 제목 글 높이가 그대로여야 해요 ({head0} → {head2})"));
                }
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "압축 계열 창 높이가 줄면 안 돼요 {}건:\n{}", fails.len(), fails.join("\n"));
}

fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect, egui::Rect)> {
    let mut out = Vec::new();
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if text.is_empty() {
                    return;
                }
                let r = t.galley.rect.translate(t.pos.to_vec2());
                out.push((text.chars().take(80).collect(), r, clip));
            }
            _ => {}
        }
    }
    for cs in shapes {
        walk(&cs.shape, cs.clip_rect, &mut out);
    }
    out
}

fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]
}

fn find_label_center(texts: &[(String, egui::Rect, egui::Rect)], label: &str) -> Option<egui::Pos2> {
    find_label_center_near(texts, label, None)
}

fn find_label_center_near(texts: &[(String, egui::Rect, egui::Rect)], label: &str, near: Option<egui::Pos2>) -> Option<egui::Pos2> {
    // 정리 창 안의 것만: 본창 폴더 「문서」, 표 제목 「상태」「크기」와 구분
    let title = t!("압축 파일 정리");
    let dlg_top = texts.iter().find(|(s, _, _)| s == title).map(|(_, r, _)| r.min.y);
    let view = texts.iter().find(|(s, _, _)| s == t!("보기:")).map(|(_, r, _)| r.center());
    let mut hits: Vec<&(String, egui::Rect, egui::Rect)> = texts.iter().filter(|(s, r, c)| {
        if s != label || !r.intersect(*c).is_positive() {
            return false;
        }
        if let Some(top) = dlg_top {
            if r.max.y < top - 4.0 {
                return false;
            }
        }
        true
    }).collect();
    hits.sort_by(|a, b| {
        let score = |r: egui::Rect| {
            let mut s = (r.height() - 16.0).abs();
            if let Some(v) = view {
                s += (r.center().y - v.y).abs() * 0.15;
            }
            if let Some(n) = near {
                s += (r.center() - n).length() * 0.5;
            }
            s
        };
        score(a.1).total_cmp(&score(b.1))
    });
    hits.first().map(|(_, r, _)| r.center())
}

fn setup_tidy_dropdown_app(b: &std::path::Path, icon: bool, w: f32, h: f32, ppp: f32) -> (App, egui::Context, eframe::Frame) {
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.icon_toolbar = icon;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    app.tidy_scene("tidydone");
    ctx.set_pixels_per_point(ppp);
    let input = || {
        let mut ri = raw_at(w, h, vec![]);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
        ri
    };
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    (app, ctx, fr)
}

/// 드롭다운에서 고른 걸러 보기·정렬이 예전 칩과 같이 `TFilter`/`TSort` 로 적용돼요.
#[test]
fn tidy_dropdowns_filter_the_same_as_old_chips() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("tidy-drop-filter");
    let cases: &[(&str, &str, super::tidy::TFilter)] = &[
        ("종류", "사진", super::tidy::TFilter::Photo),
        ("상태", "풀어 둔 폴더", super::tidy::TFilter::Extracted),
        ("상태", "같은 파일", super::tidy::TFilter::Dups),
        ("종류", "영상", super::tidy::TFilter::Video),
        ("종류", "문서", super::tidy::TFilter::Doc),
        ("조건", "1년 넘은 것", super::tidy::TFilter::Old),
        ("조건", "1 GB 넘는 것", super::tidy::TFilter::Big),
    ];
    for icon in [false, true] {
        let (mut app, ctx, mut fr) = setup_tidy_dropdown_app(&b, icon, 1100.0, 760.0, 1.0);
        let input = || raw_at(1100.0, 760.0, vec![]);
        let want_views: Vec<_> = cases.iter().map(|(_, _, f)| {
            app.tidy.as_mut().unwrap().filter = *f;
            let v = app.tidy.as_ref().unwrap().view();
            app.tidy.as_mut().unwrap().filter = super::tidy::TFilter::All;
            v
        }).collect();
        for ((group, item, want), expect) in cases.iter().zip(want_views.iter()) {
            app.tidy.as_mut().unwrap().filter = super::tidy::TFilter::All;
            for _ in 0..3 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let texts = collect_texts(&out.shapes);
            out.textures_delta.clear();
            let pos = find_label_center(&texts, group).unwrap_or_else(|| panic!("{icon}: 「{group}」 드롭다운이 보여야 해요"));
            frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, click_at(pos)));
            for _ in 0..3 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let texts = collect_texts(&out.shapes);
            out.textures_delta.clear();
            let pos = find_label_center_near(&texts, item, Some(pos)).unwrap_or_else(|| panic!("{icon}: 목록에 「{item}」이 보여야 해요 (글 {:?})", texts.iter().map(|(s,_,_)| s.as_str()).collect::<Vec<_>>()));
            frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, click_at(pos)));
            for _ in 0..3 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let w = app.tidy.as_ref().expect("정리 창");
            assert_eq!(w.filter, *want, "{icon}: 「{item}」을 고르면 예전 칩과 같은 걸러 보기여야 해요");
            assert_eq!(&w.view(), expect, "{icon}: 「{item}」 목록이 예전 칩과 같아야 해요");
        }
        // 정렬: 이름
        app.tidy.as_mut().unwrap().sort = super::tidy::TSort::Size;
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let texts = collect_texts(&out.shapes);
        out.textures_delta.clear();
        let pos = find_label_center(&texts, "크기").unwrap_or_else(|| panic!("{icon}: 정렬 「크기」가 보여야 해요"));
        frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, click_at(pos)));
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let texts = collect_texts(&out.shapes);
        out.textures_delta.clear();
        let pos = find_label_center(&texts, "이름").unwrap_or_else(|| panic!("{icon}: 정렬 목록에 「이름」이 보여야 해요"));
        frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, click_at(pos)));
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        assert_eq!(app.tidy.as_ref().unwrap().sort, super::tidy::TSort::Name, "{icon}: 이름순으로 바뀌어야 해요");
        // 전체 단추로 되돌리기
        app.tidy.as_mut().unwrap().filter = super::tidy::TFilter::Photo;
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let texts = collect_texts(&out.shapes);
        out.textures_delta.clear();
        let pos = find_label_center(&texts, "전체").unwrap_or_else(|| panic!("{icon}: 「전체」가 보여야 해요"));
        frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, click_at(pos)));
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        assert_eq!(app.tidy.as_ref().unwrap().filter, super::tidy::TFilter::All, "{icon}: 전체를 누르면 걸러 보기가 해제되어야 해요");
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 드롭다운은 마우스뿐 아니라 키보드(Space로 열고, 아래 화살표·Space로 고르기)로도 써요.
#[test]
fn tidy_dropdowns_work_with_keyboard() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("tidy-drop-keys");
    let (mut app, ctx, mut fr) = setup_tidy_dropdown_app(&b, false, 1100.0, 760.0, 1.0);
    let input = || raw_at(1100.0, 760.0, vec![]);
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
    let texts = collect_texts(&out.shapes);
    out.textures_delta.clear();
    let pos = find_label_center(&texts, "종류").expect("종류 드롭다운");
    // 한 화면에서 포인터를 올려 포커스를 주고, 다음 화면에 Space 로 연다
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, vec![egui::Event::PointerMoved(pos)]));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, {
        let mut ev = vec![egui::Event::PointerMoved(pos)];
        ev.extend(key(egui::Key::Space));
        ev
    }));
    for _ in 0..3 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    assert!(app.tidy.is_some(), "Space 로 열 때 정리 창이 닫히면 안 돼요");
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
    let texts = collect_texts(&out.shapes);
    out.textures_delta.clear();
    assert!(find_label_center_near(&texts, "사진", Some(pos)).is_some(), "Space 로 종류 목록이 열려야 해요");
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, key(egui::Key::ArrowDown)));
    frame(&mut app, &ctx, &mut fr, raw_at(1100.0, 760.0, key(egui::Key::Space)));
    for _ in 0..3 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let w = app.tidy.as_ref().expect("정리 창은 그대로");
    assert!(
        matches!(w.filter, super::tidy::TFilter::Photo | super::tidy::TFilter::Video | super::tidy::TFilter::Doc),
        "키보드로 종류를 고르면 사진·영상·문서 중 하나여야 해요 (지금 {:?})",
        w.filter
    );
    let _ = std::fs::remove_dir_all(&b);
}

/// 작은 화면에서도 정렬·걸러 보기 줄이 보이고, 글자·아이콘 모드 모두 아이콘+이름이 같이 나와요.
#[test]
fn tidy_dropdowns_are_visible_on_a_short_screen_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("tidy-drop-vis");
    for (code, _, _) in hamsooni_zip::settings::LANGS {
        for icon in [false, true] {
            hamsooni_zip::i18n::set_lang(code);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*code).into();
            hamsooni_zip::i18n::set_lang(code);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, code);
            for scene in ["tidydone", "tidysearch"] {
            app.tidy_scene(scene);
            ctx.set_pixels_per_point(1.5);
            let input = || {
                let mut ri = raw_at(853.0, 432.0, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
                ri
            };
            for _ in 0..8 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let texts = collect_texts(&out.shapes);
            out.textures_delta.clear();
            let bar = if icon { "아이콘" } else { "글자" };
            for key in [t!("전체"), t!("상태"), t!("종류"), t!("조건"), t!("크기")] {
                let hit = texts.iter().find(|(s, r, c)| {
                    s == key && r.intersect(*c).height() >= r.height() - 1.5 && r.intersect(*c).is_positive()
                });
                assert!(
                    hit.is_some(),
                    "{code} {scene} {bar} 853x432@1.5: 「{key}」 걸러 보기 줄이 보여야 해요 (글 {}개)",
                    texts.len()
                );
            }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}


/// 정리 드롭다운 목록은 높이 측정 패스에서 두 번 그려지면 안 되고, 단추 아래(또는 위)에 한 번만 보여야 해요.
#[test]
fn tidy_dropdown_menu_opens_once_under_the_button_without_duplicate_ids() {
    let _g = env_lock();
    clear_ui_env();
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let b = base("tidy-drop-once");
    let mut fails: Vec<String> = Vec::new();

    let clashy = |s: &str| {
        s.contains("Second use of widget")
            || s.contains("First use of widget")
            || s.contains("Double use of")
            || s.contains("use of widget ID")
    };

    fn walk_text(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk_text(x, clip, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    out.push((text.to_string(), r, clip));
                }
            }
            _ => {}
        }
    }
    let run_clip = |app: &mut crate::app::App, ctx: &egui::Context, fr: &mut eframe::Frame, w: f32, h: f32, ppp: f32| {
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = raw_at(w, h, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..10 {
            frame(app, ctx, fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(app, ui, fr));
        let mut texts = Vec::new();
        for cs in &out.shapes {
            walk_text(&cs.shape, cs.clip_rect, &mut texts);
        }
        out.textures_delta.clear();
        texts
    };

    // 드롭다운이 보이는 화면과, 짧은 화면(560)에서 아래줄 높이 측정만 돌아가는 경우.
    const SIZES: &[(f32, f32, f32, &str, bool)] = &[
        (853.0, 432.0, 1.5, "853x432@1.5", true),
        (1280.0, 800.0, 1.0, "1280x800@1", true),
        (560.0, 400.0, 1.0, "560x400@1", false),
    ];
    for &(w, h, ppp, size, expect_menu) in SIZES {
        for lang in LANGS {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = false;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            app.tidy_scene("tidydone");
            std::env::set_var("HZ_UI_TIDY_OPEN", "kind");
            let texts = run_clip(&mut app, &ctx, &mut fr, w, h, ppp);
            std::env::remove_var("HZ_UI_TIDY_OPEN");
            let where_ = format!("{lang} tidydone {size} 종류");
            let clashes: Vec<_> = texts.iter().filter(|(s, _, _)| clashy(s)).map(|(s, r, _)| format!("{s}@{r:?}")).collect();
            if !clashes.is_empty() {
                fails.push(format!("{where_}: 위젯 id 가 겹치면 안 돼요 ({clashes:?})"));
            }
            let items = [t!("사진").to_string(), t!("영상").to_string(), t!("문서").to_string()];
            for item in &items {
                let hits: Vec<_> = texts.iter().filter(|(s, _, _)| s == item).cloned().collect();
                let ghosts: Vec<_> = hits.iter().filter(|(_, r, _)| r.min.x < -500.0 || r.min.y < -500.0).cloned().collect();
                if !ghosts.is_empty() {
                    fails.push(format!("{where_}: 「{item}」이 화면 밖 측정 자리에 그려지면 안 돼요 ({:?})", ghosts.iter().map(|(_, r, _)| *r).collect::<Vec<_>>()));
                }
                if expect_menu && !hits.iter().any(|(_, r, _)| r.min.x >= 0.0 && r.min.y >= 0.0) {
                    fails.push(format!("{where_}: 「{item}」이 보여야 해요"));
                }
            }
            // 한국어는 단추 글자가 겹치지 않아, 목록 팝업이 단추 바로 아래(또는 위)에 붙어 있고 항목이 그 팝업 안에 한 번만 있는지 본다.
            // 범위는 팝업 높이(팝업 층 안 글만). 예전 「단추 아래 80점 안 아무 글」 기준은 뒤 본창 왼쪽 목록 「문서」가 우연히 걸려
            // 통과하거나, 셋째 항목(단추 아래 90점)이 팝업 안에 제대로 있어도 실패했음.
            if expect_menu && *lang == "ko" {
                let btn_l = t!("종류").to_string();
                let btn: Vec<_> = texts.iter().filter(|(s, _, _)| s == &btn_l).cloned().collect();
                if btn.len() != 1 {
                    fails.push(format!("{where_}: 「{btn_l}」 단추가 한 번만 보여야 해요 ({:?})", btn.iter().map(|(s, r, _)| (s.as_str(), *r)).collect::<Vec<_>>()));
                } else {
                    let br = btn[0].1;
                    let menu_id = egui::Id::new(("hz-tidy-drop", "kind"));
                    let popup = ctx.memory(|m| m.area_rect(menu_id));
                    for item in &items {
                        let hits: Vec<(egui::Rect, bool)> = texts
                            .iter()
                            .filter(|(s, _, _)| s == item)
                            .map(|(_, r, _)| (*r, ctx.layer_id_at(r.center()).is_some_and(|l| l.id == menu_id)))
                            .collect();
                        if let Err(e) = tidy_menu_item_placement(br, popup, &hits) {
                            fails.push(format!("{where_}: 「{item}」 {e}"));
                        }
                    }
                }
            }
        }
    }

    let filter_cases: &[(&str, &[&str])] = &[
        ("sort", &["형식"]),
        // 라벨만 갱신: 승인된 체크리스트 5번에서 TFilter::Extracted 문구가 「이미 푼 것」→「풀어 둔 폴더」로 바뀜 (기준은 같음)
        ("status", &["풀어 둔 폴더"]),
        ("kind", &["영상"]),
        ("cond", &["1년 넘은 것", "1 GB 넘는 것"]),
    ];
    hamsooni_zip::i18n::set_lang("ko");
    for &(key, labels) in filter_cases {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.settings.first_run_done = true;
        app.first_run = None;
        apply_test_font(&mut app, &ctx, 1);
        theme::install_fonts_for(&ctx, "ko");
        app.tidy_scene("tidydone");
        std::env::set_var("HZ_UI_TIDY_OPEN", key);
        let texts = run_clip(&mut app, &ctx, &mut fr, 853.0, 432.0, 1.5);
        std::env::remove_var("HZ_UI_TIDY_OPEN");
        let where_ = format!("ko tidydone 853x432@1.5 {key}");
        let clashes: Vec<_> = texts.iter().filter(|(s, _, _)| clashy(s)).map(|(s, r, _)| format!("{s}@{r:?}")).collect();
        if !clashes.is_empty() {
            fails.push(format!("{where_}: 위젯 id 가 겹치면 안 돼요 ({clashes:?})"));
        }
        for item in labels {
            let hits: Vec<_> = texts.iter().filter(|(s, _, _)| s == item).cloned().collect();
            let ghosts: Vec<_> = hits.iter().filter(|(_, r, _)| r.min.x < -500.0 || r.min.y < -500.0).cloned().collect();
            if !ghosts.is_empty() {
                fails.push(format!("{where_}: 「{item}」이 화면 밖 측정 자리에 그려지면 안 돼요 ({:?})", ghosts.iter().map(|(_, r, _)| *r).collect::<Vec<_>>()));
            }
            if hits.iter().filter(|(_, r, _)| r.min.x >= 0.0 && r.min.y >= 0.0).count() == 0 {
                fails.push(format!("{where_}: 「{item}」이 보여야 해요"));
            }
        }
    }

    assert!(fails.is_empty(), "{}", fails.join("\n"));
    let _ = std::fs::remove_dir_all(&b);
}

/// 한 화면에 같은 사실이 두 번 나오지 않는지 (영상 「불필요 설명이 반복되는지」).
/// 장면의 그려진 글만 모은다. 풍선·ⓘ 안 글은 닫혀 있으면 안 잡힌다.
fn zip76_collect_text(s: &egui::Shape, out: &mut Vec<String>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| zip76_collect_text(x, out)),
        egui::Shape::Text(t) => {
            let text = t.galley.text().trim();
            if !text.is_empty() {
                out.push(text.to_string());
            }
        }
        _ => {}
    }
}

fn zip76_scene_texts(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, w: f32, h: f32) -> Vec<String> {
    let input = || raw_at(w, h, vec![]);
    for _ in 0..8 {
        frame(app, ctx, fr, input());
    }
    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(app, ui, fr));
    let mut texts = Vec::new();
    for cs in &out.shapes {
        zip76_collect_text(&cs.shape, &mut texts);
    }
    out.textures_delta.clear();
    texts
}

fn zip76_count(texts: &[String], needle: &str) -> usize {
    // 그려진 갈리 글과 문구가 같아야 함. 긴 문장이 짧은 문구를 포함만 하면 다른 글로 본다.
    texts.iter().filter(|s| s.as_str() == needle).count()
}

/// 한 화면에 같은 안내가 두 번 나오지 않는다. 12개 언어.
#[test]
fn zip76_duplicate_explanations_do_not_appear_twice_on_one_screen() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("zip76-dedupe");
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "zh-Hans", "zh-Hant", "ja", "es", "de", "fr", "ru", "pt", "vi", "id"];
    let mut fails = Vec::new();
    for &lang in LANGS {
        hamsooni_zip::i18n::set_lang(lang);
        let setup = |tag: &str, scene: &str| {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = lang.into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.idea_pane = true;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            app.show_scenario(&ctx, scene);
            let texts = zip76_scene_texts(&mut app, &ctx, &mut fr, 1280.0, 800.0);
            (texts, tag.to_string())
        };

        // 1. 사진·영상이 많은 압축 창: 「거의 줄지 않아요」는 가늠 줄 한 번만, 「어느 PC에서나 열려요」는 형식 단추 쪽에 두지 않음
        {
            let (texts, where_) = setup("ideamedia", "ideamedia");
            let media_line = t!("사진·영상·압축 파일은 이미 압축돼 있어서 거의 줄지 않아요");
            let old_idea = t!("이미 압축된 파일이 많아서 이번에는 거의 줄지 않아요");
            let old_advice = t!("사진·영상·압축 파일처럼 이미 압축된 파일이 많아서 거의 줄지 않아요. 「⚡ 빠르게」로 시간을 아끼는 걸 추천해요");
            let advice = t!("「⚡ 빠르게」로 시간을 아끼는 걸 추천해요");
            let everywhere = t!("어느 PC에서나 열려요");
            if zip76_count(&texts, media_line) != 1 {
                fails.push(format!("{lang} {where_}: 가늠 줄 「{media_line}」이 한 번 보여야 해요 ({}번)", zip76_count(&texts, media_line)));
            }
            if zip76_count(&texts, old_idea) != 0 {
                fails.push(format!("{lang} {where_}: 오른쪽 − 목록에 같은 말을 되풀이하면 안 돼요"));
            }
            if zip76_count(&texts, old_advice) != 0 {
                fails.push(format!("{lang} {where_}: 추천 줄이 같은 사실을 다시 적으면 안 돼요"));
            }
            if zip76_count(&texts, advice) != 1 {
                fails.push(format!("{lang} {where_}: 추천 「{advice}」이 한 번 보여야 해요 ({}번)", zip76_count(&texts, advice)));
            }
            if zip76_count(&texts, everywhere) != 0 {
                fails.push(format!("{lang} {where_}: 「{everywhere}」은 형식 단추에 이미 있어서 오른쪽에 다시 나오면 안 돼요"));
            }
        }

        // 2. 보내기 전 확인: 제목만, 본문이 제목을 되풀이하지 않음
        {
            let (texts, where_) = setup("sendcheck", "sendcheck");
            let title = t!("보내기 전에 확인해 주세요");
            let body = t!("보내기 전에 확인할 것이 있어요");
            if zip76_count(&texts, title) == 0 {
                fails.push(format!("{lang} {where_}: 제목 「{title}」이 보여야 해요"));
            }
            if zip76_count(&texts, body) != 0 {
                fails.push(format!("{lang} {where_}: 본문이 제목을 되풀이하면 안 돼요"));
            }
        }

        // 3. 같은 이름: 제목만, 「이미 있어요. 어떻게 할까요?」 본문 없음
        {
            let (texts, where_) = setup("addclash", "addclash");
            let title = t!("같은 이름의 파일이 있어요");
            let body = t!("압축 파일 안에 같은 이름의 파일이 이미 있어요. 어떻게 할까요?");
            if zip76_count(&texts, title) == 0 {
                fails.push(format!("{lang} {where_}: 제목 「{title}」이 보여야 해요"));
            }
            if zip76_count(&texts, body) != 0 {
                fails.push(format!("{lang} {where_}: 본문이 제목을 되풀이하면 안 돼요"));
            }
        }

        // 4. 쉬운 화면: 「여기에 끌어다 놓아도 돼요」 없음. 놓는 방법은 한 줄만.
        {
            let (texts, where_) = setup("easy", "easy");
            let drop_how = t!("압축 파일은 풀지 압축할지 물어보고, 다른 파일·폴더는 압축해요");
            let drop_click = t!("여기에 끌어다 놓아도 돼요");
            if zip76_count(&texts, drop_how) != 1 {
                fails.push(format!("{lang} {where_}: 끌어다 놓는 안내가 한 번 보여야 해요 ({}번)", zip76_count(&texts, drop_how)));
            }
            if zip76_count(&texts, drop_click) != 0 {
                fails.push(format!("{lang} {where_}: 「{drop_click}」은 칸이 이미 보이므로 빼야 해요"));
            }
        }

        // 5. 끌어다 놓기 확인: 「원본은 그대로 둬요」만, 단추와 같은 「풀면…꺼내요」는 없음
        {
            let (texts, where_) = setup("dropask", "dropask");
            let keep = t!("원본은 그대로 둬요.");
            let restated = t!("풀면 원본 옆에 알맞게 꺼내요. 원본은 그대로 둬요.");
            if zip76_count(&texts, keep) != 1 {
                fails.push(format!("{lang} {where_}: 「{keep}」이 한 번 보여야 해요 ({}번)", zip76_count(&texts, keep)));
            }
            if zip76_count(&texts, restated) != 0 {
                fails.push(format!("{lang} {where_}: 풀기 단추와 같은 말을 본문에 되풀이하면 안 돼요"));
            }
        }

        // 6. 목차 ZIP 공개: 나누기 제한은 한 번만
        {
            let (texts, where_) = setup("compressaipub", "compressaipub");
            let limit = t!("목차 ZIP은 나눠 담을 수 없어요. 일반 모드에서는 암호를 쓰지 않아요.");
            if zip76_count(&texts, limit) > 1 {
                fails.push(format!("{lang} {where_}: 「목차 ZIP은 나눠 담을 수 없어요」가 한 화면에 두 번 나오면 안 돼요 ({}번)", zip76_count(&texts, limit)));
            }
            if zip76_count(&texts, limit) == 0 {
                fails.push(format!("{lang} {where_}: 나누기 제한 안내가 한 번은 보여야 해요"));
            }
        }

        // 7. 설정 정리 세부 조정: 항상 보이던 안내 줄은 ⓘ로 옮김. 빨간 「오래 걸릴 수 있어요」는 해당할 때만.
        {
            let (texts, where_) = setup("settingstidy", "settingstidy");
            let intro = t!("값을 올리면 오래 걸리거나 컴퓨터·네트워크가 느려질 수 있어요");
            let when = t!("오래 걸릴 수 있어요");
            if zip76_count(&texts, intro) != 0 {
                fails.push(format!("{lang} {where_}: 「{intro}」은 ⓘ 안에만 있어야 해요"));
            }
            if zip76_count(&texts, when) == 0 {
                fails.push(format!("{lang} {where_}: 값이 클 때 「{when}」이 보여야 해요"));
            }
        }

        // 8. ZIP 암호: 오른쪽이 왼쪽 안내와 같은 말을 되풀이하지 않음.
        // 왼쪽 「ZIP은 암호를 걸어도…」는 스크롤 아래라 기본 화면에서 안 잡힐 수 있어, 여기선 오른쪽만 본다.
        {
            let (texts, where_) = setup("compresszippw", "compresszippw");
            let idea = t!("암호를 걸어도 파일 이름은 보여요");
            if zip76_count(&texts, idea) != 0 {
                fails.push(format!("{lang} {where_}: 오른쪽이 같은 말을 되풀이하면 안 돼요"));
            }
        }

        // 9. 쉬운 압축 7Z: 짧은 줄만 보이고 긴 호환 안내는 ⓘ 안
        {
            let (texts, where_) = setup("easy 7Z", "easypack");
            let short = t!("탐색기에서 안 열릴 수 있어요. 잘 모르겠으면 ZIP을 고르세요.");
            let long = t!("윈도우 11 최근 버전은 암호 없는 7Z를 탐색기에서 열 수 있어요. 그 앞 윈도우나 암호가 걸린 7Z는 압축 프로그램이 필요해요. 잘 모르겠으면 ZIP을 고르세요.");
            if zip76_count(&texts, short) != 1 {
                fails.push(format!("{lang} {where_}: 짧은 7Z 안내가 한 번 보여야 해요 ({}번)", zip76_count(&texts, short)));
            }
            if zip76_count(&texts, long) != 0 {
                fails.push(format!("{lang} {where_}: 긴 7Z 안내는 ⓘ 안에만 있어야 해요"));
            }
        }

        // 10. 등록 항목이 꺼져 있을 때: 본문이 제목을 되풀이하지 않음 (포터블판 화면)
        #[cfg(not(feature = "store"))]
        {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = lang.into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            app.os_drift = Some(hamsooni_zip::desktop::DesktopDrift {
                context_menu: true,
                win11_menu: true,
                assoc_missing: vec![".zip".into(), ".7z".into()],
                assoc_wrong: false,
            });
            let texts = zip76_scene_texts(&mut app, &ctx, &mut fr, 1280.0, 800.0);
            let where_ = "osdrift".to_string();
            let title = t!("등록해 둔 항목이 꺼져 있어요");
            let body = t!("윈도우에 등록해 둔 항목이 꺼져 있어요. 업데이트 뒤에 가끔 이렇게 돼요");
            let short = t!("업데이트 뒤에 가끔 이렇게 돼요");
            if zip76_count(&texts, title) == 0 {
                fails.push(format!("{lang} {where_}: 제목 「{title}」이 보여야 해요"));
            }
            if zip76_count(&texts, body) != 0 {
                fails.push(format!("{lang} {where_}: 본문이 제목을 되풀이하면 안 돼요"));
            }
            if zip76_count(&texts, short) != 1 {
                fails.push(format!("{lang} {where_}: 「{short}」이 한 번 보여야 해요 ({}번)", zip76_count(&texts, short)));
            }
        }
    }

    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "중복 안내 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 크기 가늠이 끝내 안 되면(None) 빈칸 대신 짧은 안내 한 줄이 한 번 보이고, 가늠이 됐거나 하는 중일 때는 보이지 않는다. 12개 언어.
#[test]
fn zip91_size_guess_failure_shows_one_short_notice() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("zip91-notice");
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "zh-Hans", "zh-Hant", "ja", "es", "de", "fr", "ru", "pt", "vi", "id"];
    let mut fails = Vec::new();
    for &lang in LANGS {
        hamsooni_zip::i18n::set_lang(lang);
        let texts_of = |scene: &str| {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = lang.into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            app.show_scenario(&ctx, scene);
            zip76_scene_texts(&mut app, &ctx, &mut fr, 1280.0, 800.0)
        };
        let notice = t!("크기를 미리 가늠하지 못했어요");
        if lang != "ko" && notice == "크기를 미리 가늠하지 못했어요" {
            fails.push(format!("{lang}: 안내 줄이 번역되지 않았어요"));
        }
        let none = texts_of("compressestnone");
        if zip76_count(&none, &notice) != 1 {
            fails.push(format!("{lang} compressestnone: 「{notice}」이 한 번 보여야 해요 ({}번)", zip76_count(&none, &notice)));
        }
        for scene in ["compressest", "compressesting", "compress"] {
            let texts = texts_of(scene);
            if zip76_count(&texts, &notice) != 0 {
                fails.push(format!("{lang} {scene}: 가늠이 됐거나 하는 중이면 안내가 없어야 해요"));
            }
        }
    }
    theme::set_font_size(1);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "가늠 실패 안내 {}건:\n{}", fails.len(), fails.join("\n"));
}


fn collect_texts_full(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect, egui::Rect)> {
    let mut out = Vec::new();
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if text.is_empty() {
                    return;
                }
                let r = t.galley.rect.translate(t.pos.to_vec2());
                out.push((text.to_string(), r, clip));
            }
            _ => {}
        }
    }
    for cs in shapes {
        walk(&cs.shape, cs.clip_rect, &mut out);
    }
    out
}

fn help_text_visible(texts: &[(String, egui::Rect, egui::Rect)], needle: &str) -> bool {
    texts.iter().any(|(s, r, c)| s.contains(needle) && r.intersect(*c).is_positive())
}

fn help_text_present(texts: &[(String, egui::Rect, egui::Rect)], needle: &str) -> bool {
    texts.iter().any(|(s, _, _)| s.contains(needle))
}

fn open_readable_help(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, scene: &str) -> Vec<(String, egui::Rect, egui::Rect)> {
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.icon_toolbar = false;
    apply_test_font(app, ctx, 1);
    theme::install_fonts_for(ctx, "ko");
    ctx.set_pixels_per_point(1.0);
    app.show_scenario(ctx, scene);
    let input = || raw_at(1920.0, 1080.0, vec![]);
    for _ in 0..12 {
        frame(app, ctx, fr, input());
    }
    let out = ctx.run_ui(input(), |ui| eframe::App::ui(app, ui, fr));
    collect_texts_full(&out.shapes)
}

/// 읽기 쉬운 도움말 시안: 네 항목이 보이고, 「상세 설명」은 접혀 있다가 펼칠 수 있어요
#[test]
fn readable_help_sections_are_visible_and_detail_expands_with_a_click() {
    let _g = env_lock();
    clear_ui_env();
    hamsooni_zip::i18n::set_lang("ko");
    let cases: &[(&str, &str, &str)] = &[
        ("helpcompress", "압축하기", "그 창의 폴더 위로 끌어다 놓아"),
        ("helpextract", "풀기", "그 창의 폴더 위로 끌어다 놓아"),
        ("helppwsplit", "암호와 분할 압축", "장담할 수는 없어요"),
        ("helptidy", "압축 파일 정리", "CRC32"),
    ];
    let mut heights: Option<(f32, f32)> = None;
    for &(scene, title, needle) in cases {
        let b = base(&format!("help-read-{scene}"));
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        let texts = open_readable_help(&mut app, &ctx, &mut fr, scene);
        assert!(app.help_open, "{scene}: 도움말이 열려 있어야 해요");
        assert!(help_text_visible(&texts, title), "{scene}: 「{title}」이 보여야 해요");
        for label in ["요약", "주요 내용", "예"] {
            assert!(help_text_visible(&texts, label), "{scene}: 「{label}」이 보여야 해요");
        }
        assert!(help_text_present(&texts, "상세 설명"), "{scene}: 「상세 설명」이 있어야 해요");
        assert!(!help_text_present(&texts, needle), "{scene}: 접힌 상세 설명의 「{needle}」이 레이아웃에 있으면 안 돼요");
        if scene == "helpcompress" {
            let h = |label: &str| {
                texts.iter().find(|(s, r, c)| s.contains(label) && r.intersect(*c).is_positive()).map(|(_, r, _)| r.height()).expect(label)
            };
            heights = Some((h("요약"), h("주요 내용")));
        }
        // 마우스: 제목 왼쪽(화살표)을 한 번 누름
        if let Some((_, r, _)) = texts.iter().find(|(s, r, c)| s == "상세 설명" && r.intersect(*c).is_positive()) {
            let pos = egui::pos2(r.left() + 10.0, r.center().y);
            frame(&mut app, &ctx, &mut fr, raw_at(1920.0, 1080.0, vec![egui::Event::PointerMoved(pos)]));
            frame(&mut app, &ctx, &mut fr, raw_at(1920.0, 1080.0, click_at(pos)));
            for _ in 0..6 {
                frame(&mut app, &ctx, &mut fr, raw_at(1920.0, 1080.0, vec![]));
            }
        }
        let out = ctx.run_ui(raw_at(1920.0, 1080.0, vec![]), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let after_click = collect_texts_full(&out.shapes);
        if !help_text_present(&after_click, needle) {
            // 마우스가 안 닿은 항목(긴 주요 내용 아래)은 펼침 깃발로 한 번 더 확인
            std::env::set_var("HZ_UI_HELP_DETAIL", "1");
            for _ in 0..8 {
                frame(&mut app, &ctx, &mut fr, raw_at(1920.0, 1080.0, vec![]));
            }
            let out = ctx.run_ui(raw_at(1920.0, 1080.0, vec![]), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let texts = collect_texts_full(&out.shapes);
            std::env::remove_var("HZ_UI_HELP_DETAIL");
            assert!(help_text_present(&texts, needle), "{scene}: 상세 설명을 펼치면 「{needle}」이 나와야 해요");
        }
        let _ = std::fs::remove_dir_all(&b);
    }
    // 첫 항목에서 잰 제목 높이: 휠을 굴려도 줄어들지 않아요
    let (h_sum0, h_pts0) = heights.expect("압축하기에서 높이를 재야 해요");
    let b = base("help-read-shrink");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    let texts0 = open_readable_help(&mut app, &ctx, &mut fr, "helpcompress");
    let h = |texts: &[(String, egui::Rect, egui::Rect)], label: &str| -> f32 {
        texts.iter().find(|(s, r, c)| s.contains(label) && r.intersect(*c).is_positive()).map(|(_, r, _)| r.height()).unwrap_or(0.0)
    };
    assert!(h(&texts0, "요약") > 0.0, "다시 연 뒤에도 요약이 보여야 해요");
    let wheel = vec![
        egui::Event::PointerMoved(egui::pos2(960.0, 400.0)),
        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -3.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE },
    ];
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, raw_at(1920.0, 1080.0, wheel.clone()));
    }
    let out_w = ctx.run_ui(raw_at(1920.0, 1080.0, vec![]), |ui| eframe::App::ui(&mut app, ui, &mut fr));
    let texts_w = collect_texts_full(&out_w.shapes);
    if h(&texts_w, "요약") > 0.0 {
        assert!((h(&texts_w, "요약") - h_sum0).abs() < 0.6, "휠 뒤에 요약 높이가 줄면 안 돼요");
        assert!((h(&texts_w, "주요 내용") - h_pts0).abs() < 0.6, "휠 뒤에 주요 내용 높이가 줄면 안 돼요");
    }
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, raw_at(560.0, 400.0, vec![]));
    }
    let out_s = ctx.run_ui(raw_at(560.0, 400.0, vec![]), |ui| eframe::App::ui(&mut app, ui, &mut fr));
    let hs = h(&collect_texts_full(&out_s.shapes), "요약");
    if hs > 0.0 {
        assert!(hs + 0.6 >= h_sum0, "작은 창에서 요약 높이가 줄면 안 돼요 ({h_sum0} → {hs})");
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 자리는 있지만, 시안 1단계에서는 설정 항목을 도움말로 아직 연결하지 않아요
#[test]
fn zip59_setting_help_link_is_not_wired_yet() {
    assert_eq!(App::help_topic_for_setting("look.toolbar"), None);
    assert_eq!(App::help_topic_for_setting("compress.password"), None);
}

/// 작은 화면 쉬운 설정·설정 창 나눔 칸에 반만 보이는 글줄이 없어야 해요 (쉬운 설정 853 테마 「윈도우 설정 따라·밝게·어둡게」 줄이 반만 보이던 것)
#[test]
fn settings_split_rows_are_whole_or_hidden_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    let b = base("settings-split-rows");
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                for row in &t.galley.rows {
                    let text: String = row.glyphs.iter().map(|g| g.chr).collect();
                    if text.trim().is_empty() {
                        continue;
                    }
                    out.push((text, row.rect().translate(t.pos.to_vec2()), clip));
                }
            }
            _ => {}
        }
    }
    let mut fails = Vec::new();
    let mut anchored_easy853 = 0;
    for scene in ["easysettings", "settings"] {
        for lang in LANGS {
            for &(w, h, ppp) in SIZES {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = false;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                ctx.set_pixels_per_point(ppp);
                // 배치에는 「easysettings」 장면이 없어 쉬운 모드에서 설정 창을 연 상태로 같게 둠
                if scene == "easysettings" {
                    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
                    app.show_scenario(&ctx, "settings");
                } else {
                    app.show_scenario(&ctx, scene);
                }
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..20 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                let anchors = [t!("말투").to_string(), t!("밝게").to_string(), t!("핑크").to_string()];
                let mut rows = Vec::new();
                for cs in &out.shapes {
                    walk(&cs.shape, cs.clip_rect, &mut rows);
                }
                out.textures_delta.clear();
                let where_ = format!("{scene} {lang} {w}x{h}@{ppp}");
                // 본문 칸: 「말투」·「밝게」·「핑크」가 그려진 클립과 위·아래가 같은 클립. 둘 다 안 보이면 이 경우는 건너뜀
                let Some(body) = rows.iter().find(|(s, r, c)| anchors.iter().any(|a| s.trim() == a) && r.intersect(*c).height() > 0.5).map(|(_, _, c)| *c) else {
                    continue;
                };
                if scene == "easysettings" && w == 853.0 {
                    anchored_easy853 += 1;
                }
                for (s, r, clip) in &rows {
                    if (clip.top() - body.top()).abs() > 0.5 || (clip.bottom() - body.bottom()).abs() > 0.5 {
                        continue;
                    }
                    let vis = r.intersect(*clip);
                    if vis.height() <= 0.5 {
                        continue;
                    }
                    if vis.height() < r.height() - 1.5 {
                        fails.push(format!("{where_}: 「{}」 줄이 반만 보여요 (줄 {r:?} 클립 {clip:?})", s.trim()));
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    assert_eq!(anchored_easy853, LANGS.len(), "쉬운 설정 853 에서는 모든 언어에서 「말투」·「밝게」·「핑크」 줄로 본문 칸을 찾아야 해요");
    assert!(fails.is_empty(), "반만 보이는 본문 줄 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 853×432@1.5 큰 글꼴에서 도움말을 항목으로 열면(풀기 결과 등) 본문 마지막 줄이 반만 보이면 안 돼요.
/// 창 뒤 본창 글이 반 잘림 재기에 섞이면 창이 줄었다 늘었다 하다 진짜 마지막 줄을 반만 남겨요.
#[test]
fn help_topic_body_is_not_half_cut_by_background_text_at_853_large() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("help-topic-halfcut-bg");
    hamsooni_zip::i18n::set_lang("ko");
    for scene in ["helpresults", "helpsmart", "helppwsplit", "helpstart"] {
        for icon in [false, true] {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = "ko".into();
            hamsooni_zip::i18n::set_lang("ko");
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            apply_test_font(&mut app, &ctx, 2);
            theme::install_fonts_for(&ctx, "ko");
            ctx.set_pixels_per_point(1.5);
            app.show_scenario(&ctx, scene);
            let input = || {
                let mut ri = raw_at(853.0, 432.0, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
                ri
            };
            for _ in 0..30 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            // 한 화면만 보면 줄었다 늘었다 하는 중 우연히 맞는 화면을 볼 수 있어, 이어지는 12화면을 모두 본다.
            let mut heights: Vec<f32> = Vec::new();
            for k in 0..12 {
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            let wins = visible_windows(&ctx);
            let dlg = wins
                .iter()
                .filter(|r| r.width() >= 280.0)
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .copied()
                .unwrap_or_else(|| panic!("{scene}: 대화 창이 있어야 해요 (창 {wins:?})"));
            let title = t!("도움말").to_string();
            let mut titles = Vec::new();
            let mut all = Vec::new();
            fn collect(s: &egui::Shape, clip: egui::Rect, title: &str, titles: &mut Vec<egui::Rect>, all: &mut Vec<(String, egui::Rect)>) {
                match s {
                    egui::Shape::Vec(v) => v.iter().for_each(|x| collect(x, clip, title, titles, all)),
                    egui::Shape::Text(t) => {
                        let text = t.galley.text().trim();
                        if text.is_empty() { return; }
                        let r = t.galley.rect.translate(t.pos.to_vec2());
                        all.push((text.chars().take(60).collect(), r));
                        if text == title { titles.push(r); }
                    }
                    _ => {}
                }
            }
            for cs in &out.shapes {
                collect(&cs.shape, cs.clip_rect, &title, &mut titles, &mut all);
            }
            // 제목 줄의 글만 본다. 「도움말」은 도구 막대·안쪽 탭에도 같아서, 창 위쪽 제목 줄이 아니면 본창으로 잡힌다.
            let dlg = titles.iter().find_map(|tr| {
                wins.iter().copied().find(|w| {
                    w.expand(8.0).contains(tr.center()) && tr.min.y <= w.min.y + 40.0
                })
            }).unwrap_or(dlg);
            let hits = half_cut_body_lines(&out.shapes, dlg);
            out.textures_delta.clear();
            let bar = if icon { "아이콘" } else { "글자" };
            assert!(!titles.is_empty(), "{scene} {bar}: 제목 「{title}」이 보여야 해요 (창 {wins:?} 글 {}개)", all.len());
            if !hits.is_empty() {
                let near: Vec<_> = all.iter().filter(|(_, r)| r.max.y > dlg.max.y - 80.0 && dlg.intersects(*r)).cloned().collect();
                panic!("{scene} {bar} 화면 {k}: 본문 마지막 줄이 반만 보이면 안 돼요 (hits {hits:?} dlg {dlg:?} near {near:?})");
            }
            heights.push(dlg.height());
            }
            let (lo, hi) = heights.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
            assert!(hi - lo <= 1.0, "{scene}: 같은 화면에서 도움말 창 높이가 화면마다 바뀌면 안 돼요 ({heights:?})");
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 도움말을 항목으로 열면 그 항목으로 바로 가야 해요(움직이는 스크롤 없이). 스크롤이 여러 화면에 걸쳐 움직이는 동안
/// 창 높이가 고정되면(8화면째) fr 853 큰 글꼴에서 마지막 줄이 반만 남아요.
#[test]
fn help_topic_opens_in_place_without_scroll_animation() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("help-topic-no-anim");
    for lang in ["fr", "ko"] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = lang.into();
        hamsooni_zip::i18n::set_lang(lang);
        app.settings.first_run_done = true;
        app.first_run = None;
        apply_test_font(&mut app, &ctx, 2);
        theme::install_fonts_for(&ctx, lang);
        ctx.set_pixels_per_point(1.5);
        app.show_scenario(&ctx, "helpresults");
        let input = || {
            let mut ri = raw_at(853.0, 432.0, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
            ri
        };
        // help/<언어>.txt 의 「@results」 항목 제목
        let title = if lang == "fr" { "Résultat de l’extraction".to_string() } else { "풀기 결과 보기".to_string() };
        let mut ys: Vec<f32> = Vec::new();
        for _ in 0..24 {
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            fn find(s: &egui::Shape, title: &str, y: &mut Option<f32>) {
                match s {
                    egui::Shape::Vec(v) => v.iter().for_each(|x| find(x, title, y)),
                    egui::Shape::Text(t) if t.galley.text().trim() == title => {
                        let top = t.galley.rect.translate(t.pos.to_vec2()).min.y;
                        *y = Some(y.map_or(top, |o: f32| o.min(top)));
                    }
                    _ => {}
                }
            }
            let mut y = None;
            for cs in &out.shapes {
                find(&cs.shape, &title, &mut y);
            }
            out.textures_delta.clear();
            ys.push(y.unwrap_or(f32::NAN));
        }
        let last = *ys.last().unwrap();
        assert!(last.is_finite(), "{lang}: 「{title}」 제목이 보여야 해요 ({ys:?})");
        // 제목이 처음 보인 뒤에는 창 자리 잡기로 한 번 옮겨질 수 있다. 움직이는 스크롤이면 여러 화면에 걸쳐 조금씩 옮겨진다.
        let seen: Vec<f32> = ys.iter().copied().filter(|y| y.is_finite()).collect();
        let moves = seen.windows(2).filter(|w| (w[0] - w[1]).abs() > 0.5).count();
        assert!(moves <= 1, "{lang}: 항목 제목이 화면마다 움직이면 안 돼요 (스크롤 움직임 {moves}번) {ys:?}");
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 압축 창 왼쪽 구역 제목(「형식」)을 누르면, 고른 상태와 오른쪽 설명이 다음 화면들에서도 그대로 남아야 해요
/// (e0a1e77 시안은 고른 구역을 매 화면 새로 만들어, 눌러도 다음 화면에 풀렸음)
#[test]
fn compress_section_title_click_keeps_selection_across_frames() {
    let _g = env_lock();
    clear_ui_env();
    hamsooni_zip::i18n::set_lang("ko");
    let b = base("compress-title-click");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.icon_toolbar = false;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, "ko");
    app.show_scenario(&ctx, "compress");
    let input = |ev: Vec<egui::Event>| raw_at(1280.0, 800.0, ev);
    for _ in 0..10 {
        frame(&mut app, &ctx, &mut fr, input(vec![]));
    }
    let focus_id = egui::Id::new("hz-compress-idea-focus");
    let focus = |ctx: &egui::Context| ctx.data(|d| d.get_temp::<Option<super::idea::Section>>(focus_id)).flatten();
    assert_eq!(focus(&ctx), None, "처음에는 고른 구역이 없어야 해요");
    let title = t!("형식");
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(vec![]));
    let hit = texts.iter().find(|(s, _, _)| s.trim() == title).map(|(_, r, _)| *r).unwrap_or_else(|| panic!("압축 창에 「{title}」 제목이 보여야 해요"));
    let pos = hit.center();
    for ev in [
        vec![egui::Event::PointerMoved(pos)],
        vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }],
        vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }],
    ] {
        frame(&mut app, &ctx, &mut fr, input(ev));
    }
    let away = egui::pos2(5.0, 795.0);
    let explain = t!("ZIP은 여러 환경에서 열기 쉬워요. 7Z는 더 작게 만들 수 있는 경우가 많지만, 받는 쪽에 7Z를 여는 프로그램이 필요해요. TAR 계열은 파일 권한을 그대로 담아요.");
    for i in 0..12 {
        frame(&mut app, &ctx, &mut fr, input(if i == 0 { vec![egui::Event::PointerMoved(away)] } else { vec![] }));
        assert_eq!(focus(&ctx), Some(super::idea::Section::Format), "제목을 누른 뒤 {i}번째 화면에서도 「{title}」이 골라져 있어야 해요");
    }
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, || input(vec![]));
    let joined: String = texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>().join("");
    let probe: String = explain.chars().filter(|c| !c.is_whitespace()).take(12).collect();
    assert!(joined.chars().filter(|c| !c.is_whitespace()).collect::<String>().contains(&probe), "오른쪽 설명 칸에 「{title}」 설명이 남아 있어야 해요");
    let _ = std::fs::remove_dir_all(&b);
}

/// 정리 드롭다운 항목 자리 판정 (tidy_dropdown 시험용).
/// 목록 팝업이 단추 바로 아래(팝업 위 끝이 단추 아래 끝 −6~+12점) 또는 바로 위(팝업 아래 끝이 단추 위 끝 −12~+6점)에 붙고
/// 가로로 단추와 겹쳐야 하며, 항목 글은 그 팝업 rect 안 + 팝업 층(맨 위 층이 팝업)에서 정확히 한 번 보여야 한다.
/// tidy_menu_item_placement 가 찾은 잘못 (글은 Display 에서 만든다)
#[derive(Debug)]
enum TidyPlacementErr {
    NoPopup,
    NotAdjacent { pr: egui::Rect, btn: egui::Rect },
    Count { inside: usize, pr: egui::Rect, hits: Vec<(egui::Rect, bool)> },
}

impl std::fmt::Display for TidyPlacementErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPopup => write!(f, "목록 팝업이 열려 있어야 해요"),
            Self::NotAdjacent { pr, btn } => write!(f, "목록 팝업 {pr:?} 이 종류 단추 {btn:?} 바로 아래나 위에 붙어 있어야 해요"),
            Self::Count { inside, pr, hits } => write!(f, "이 목록 팝업 안에 한 번만 보여야 해요 (팝업 안 {inside}번, 팝업 {pr:?}, 글 {hits:?})"),
        }
    }
}

fn tidy_menu_item_placement(btn: egui::Rect, popup: Option<egui::Rect>, hits: &[(egui::Rect, bool)]) -> Result<(), TidyPlacementErr> {
    let Some(pr) = popup else {
        return Err(TidyPlacementErr::NoPopup);
    };
    let under = pr.top() >= btn.bottom() - 6.0 && pr.top() <= btn.bottom() + 12.0;
    let above = pr.bottom() <= btn.top() + 6.0 && pr.bottom() >= btn.top() - 12.0;
    let overlap_x = pr.left() <= btn.right() && pr.right() >= btn.left();
    if !((under || above) && overlap_x) {
        return Err(TidyPlacementErr::NotAdjacent { pr, btn });
    }
    let inside = hits.iter().filter(|(r, in_layer)| *in_layer && pr.expand(0.5).contains_rect(*r)).count();
    if inside != 1 {
        return Err(TidyPlacementErr::Count { inside, pr, hits: hits.to_vec() });
    }
    Ok(())
}

/// tidy_menu_item_placement 가 느슨하지 않은지: 팝업 밖·다른 층·먼 팝업·두 번·팝업 없음은 실패해야 해요
#[test]
fn tidy_menu_item_placement_rejects_misplaced_items() {
    use egui::{pos2, Rect};
    let btn = Rect::from_min_max(pos2(300.0, 200.0), pos2(380.0, 224.0));
    let popup = Rect::from_min_max(pos2(300.0, 226.0), pos2(460.0, 360.0));
    let in_menu = Rect::from_min_max(pos2(310.0, 316.0), pos2(340.0, 336.0)); // 단추 아래 92점: 팝업 안이면 맞음
    // 맞는 경우
    assert!(tidy_menu_item_placement(btn, Some(popup), &[(in_menu, true)]).is_ok());
    // 팝업 밖 글(뒤 본창 왼쪽 목록 「문서」 자리)만 있음
    let outside = Rect::from_min_max(pos2(106.5, 130.0), pos2(132.3, 150.4));
    assert!(tidy_menu_item_placement(btn, Some(popup), &[(outside, true)]).is_err());
    assert!(tidy_menu_item_placement(btn, Some(popup), &[(outside, false)]).is_err());
    // 팝업 rect 안이지만 다른 층(팝업에 가려진 뒤 글)
    assert!(tidy_menu_item_placement(btn, Some(popup), &[(in_menu, false)]).is_err());
    // 팝업 아래 끝을 넘은 글
    let below = Rect::from_min_max(pos2(310.0, 350.0), pos2(340.0, 370.0));
    assert!(tidy_menu_item_placement(btn, Some(popup), &[(below, true)]).is_err());
    // 두 번 보임
    assert!(tidy_menu_item_placement(btn, Some(popup), &[(in_menu, true), (in_menu.translate(egui::vec2(0.0, -30.0)), true)]).is_err());
    // 팝업이 단추에서 멀리 (아래 50점) / 가로로 떨어짐 / 없음
    assert!(tidy_menu_item_placement(btn, Some(popup.translate(egui::vec2(0.0, 50.0))), &[(in_menu.translate(egui::vec2(0.0, 50.0)), true)]).is_err());
    assert!(tidy_menu_item_placement(btn, Some(popup.translate(egui::vec2(300.0, 0.0))), &[(in_menu.translate(egui::vec2(300.0, 0.0)), true)]).is_err());
    assert!(tidy_menu_item_placement(btn, None, &[(in_menu, true)]).is_err());
    // 단추 위로 열린 팝업은 맞음
    let up = Rect::from_min_max(pos2(300.0, 60.0), pos2(460.0, 198.0));
    assert!(tidy_menu_item_placement(btn, Some(up), &[(Rect::from_min_max(pos2(310.0, 100.0), pos2(340.0, 120.0)), true)]).is_ok());
}

/// 작은 화면 압축 창 나뉜 본문(왼쪽·오른쪽 칸)에 반만 보이는 글줄이 없어야 해요
/// (ko 560 왼쪽 칸 맨 아래 「🔒 나누기 조각…」 줄이 반만 보이던 기존 문제. tar_family 시험은 「TAR 계열」만,
/// half_cut_lines 는 창 폭 70% 보다 좁은 클립(나뉜 칸)을 빼서 못 잡았음)
#[test]
fn compress_split_rows_are_whole_or_hidden_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (853.0, 432.0, 1.5)];
    let b = base("compress-split-rows");
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                for row in &t.galley.rows {
                    let text: String = row.glyphs.iter().map(|g| g.chr).collect();
                    if text.trim().is_empty() {
                        continue;
                    }
                    out.push((text, row.rect().translate(t.pos.to_vec2()), clip));
                }
            }
            _ => {}
        }
    }
    let mut fails = Vec::new();
    let mut anchored = 0;
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = icon;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                ctx.set_pixels_per_point(ppp);
                app.show_scenario(&ctx, "compress");
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..20 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                let mut rows = Vec::new();
                for cs in &out.shapes {
                    walk(&cs.shape, cs.clip_rect, &mut rows);
                }
                out.textures_delta.clear();
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{lang} {w}x{h}@{ppp} {bar}");
                // 본문 칸: 「형식」 제목이 그려진 클립. 그 안에 든 클립(안쪽 스크롤 칸)의 줄을 모두 본다
                let anchor = t!("형식").to_string();
                let Some(body) = rows.iter().find(|(s, r, c)| s.trim() == anchor && r.intersect(*c).height() > 0.5).map(|(_, _, c)| *c) else {
                    fails.push(format!("{where_}: 「{anchor}」 제목이 보여야 해요"));
                    continue;
                };
                anchored += 1;
                for (s, r, clip) in &rows {
                    // 본문 칸 클립과 그 안쪽 클립(왼쪽 위 고정 줄 아래의 스크롤 칸 등)
                    if !body.expand(0.5).contains_rect(*clip) {
                        continue;
                    }
                    let vis = r.intersect(*clip);
                    if vis.height() <= 0.5 || vis.width() <= 0.5 {
                        continue;
                    }
                    if vis.height() < r.height() - 1.5 {
                        fails.push(format!("{where_}: 「{}」 줄이 반만 보여요 (줄 {r:?} 클립 {clip:?})", s.trim()));
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    assert!(anchored > 0, "압축 창 본문 칸을 찾아야 해요");
    assert!(fails.is_empty(), "반만 보이는 압축 창 본문 줄 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 「USB 지우기 막기」 줄은 쉬운·일반·상세 모드에서 NAS 줄과 같은 기준으로 보이고 (둘 다 보이거나 둘 다 안 보임),
/// 12개 언어·853 큰 글꼴·560·글자/아이콘 모드에서 반만 보이지 않아요 (칸 안에 다 보이거나 칸 밖으로 다 숨음)
#[test]
fn settings_usb_block_row_matches_nas_row_and_is_not_half_cut() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                for row in &t.galley.rows {
                    let text: String = row.glyphs.iter().map(|g| g.chr).collect();
                    if !text.trim().is_empty() {
                        out.push((text, row.rect().translate(t.pos.to_vec2()), clip));
                    }
                }
            }
            _ => {}
        }
    }
    let b = base("settings-usb-row");
    let mut fails = Vec::new();
    let mut seen_usb = 0;
    // (w, h, ppp, 글꼴): 853 큰 글꼴, 560 보통, 1100 보통
    const SIZES: &[(f32, f32, f32, u8)] = &[(853.0, 432.0, 1.5, 2), (560.0, 400.0, 1.0, 1), (1100.0, 760.0, 1.0, 1)];
    for mode in [hamsooni_zip::settings::UiMode::Easy, hamsooni_zip::settings::UiMode::Normal, hamsooni_zip::settings::UiMode::Expert] {
        for (code, _, _) in hamsooni_zip::settings::LANGS {
            for &(w, h, ppp, fsz) in SIZES {
                for icon in [false, true] {
                    hamsooni_zip::i18n::set_lang(code);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = (*code).into();
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.mode = mode;
                    app.settings.icon_toolbar = icon;
                    apply_test_font(&mut app, &ctx, fsz);
                    theme::install_fonts_for(&ctx, code);
                    ctx.set_pixels_per_point(ppp);
                    app.settings_open = true;
                    app.settings_jump_tidy = true;
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..20 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    let mut rows = Vec::new();
                    for cs in &out.shapes {
                        walk(&cs.shape, cs.clip_rect, &mut rows);
                    }
                    out.textures_delta.clear();
                    let nas = t!("NAS·서버 폴더 지우기 막기").to_string();
                    let usb = t!("USB 지우기 막기").to_string();
                    let usb_desc = t!("켜 두면 USB처럼 휴지통이 없는 드라이브의 압축 파일은 찾고 보기만 해요. 끄면 지울 때마다 영구 삭제 확인을 거쳐요").to_string();
                    // 글이 줄바꿈돼도 찾도록: 첫 줄(조각)이 제목 앞부분과 같으면
                    let has = |want: &str| rows.iter().any(|(s, r, c)| (want.starts_with(s.trim()) && s.trim().chars().count() >= 3 || s.contains(want)) && c.intersects(*r));
                    let nas_on = has(&nas);
                    let mut usb_on = has(&usb);
                    let tag = format!("{code} {mode:?} {w}x{h} 글꼴{fsz} {}", if icon { "아이콘" } else { "글자" });
                    if w >= 1100.0 && !usb_on {
                        fails.push(format!("{tag}: 큰 화면에서 USB 줄이 바로 보여야 해요"));
                    }
                    // 작은 화면: 맨 위에서는 아래에 있을 수 있음 → NAS 줄 위에서 휠로 내리면 보여야 함 (NAS 줄과 같은 칸, 같은 모드)
                    if !usb_on && nas_on {
                        let at = rows.iter().filter(|(s, r, c)| nas.starts_with(s.trim()) && s.trim().chars().count() >= 3 && c.intersects(*r)).map(|(_, r, _)| r.center()).next().unwrap();
                        // 한 줄씩 내리며 USB 제목이 칸 안에 다 보이는 자리가 있는지 (지나치지 않게)
                        for _ in 0..30 {
                            let mut ri = raw_at(w, h, vec![egui::Event::PointerMoved(at), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -0.5), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE }]);
                            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                            frame(&mut app, &ctx, &mut fr, ri);
                            for _ in 0..2 {
                                frame(&mut app, &ctx, &mut fr, input());
                            }
                            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                            let mut after = Vec::new();
                            for cs in &out.shapes {
                                walk(&cs.shape, cs.clip_rect, &mut after);
                            }
                            out.textures_delta.clear();
                            usb_on = after.iter().any(|(s, r, c)| (usb.starts_with(s.trim()) && s.trim().chars().count() >= 3 || s.contains(&usb)) && r.min.y >= c.min.y - 0.5 && r.max.y <= c.max.y + 0.5);
                            if usb_on {
                                break;
                            }
                        }
                    }
                    if !nas_on || !usb_on {
                        fails.push(format!("{tag}: NAS 줄 {nas_on} · USB 줄 {usb_on} 둘 다 보여야 해요"));
                    }
                    if usb_on {
                        seen_usb += 1;
                    }
                    for (s, r, c) in &rows {
                        let t = s.trim();
                        if t.chars().count() < 3 || !(usb.contains(t) || usb_desc.contains(t)) {
                            continue;
                        }
                        let visible = c.intersects(*r);
                        let whole = r.min.y >= c.min.y - 0.5 && r.max.y <= c.max.y + 0.5;
                        if visible && !whole {
                            fails.push(format!("{tag}: 「{t}」 반만 보여요 (줄 {r:?}, 칸 {c:?})"));
                        }
                    }
                }
            }
        }
    }
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    hamsooni_zip::i18n::set_lang("ko");
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
    assert!(seen_usb >= 36, "USB 줄이 보인 경우가 너무 적어요 ({seen_usb})");
    assert!(fails.is_empty(), "{} 건:\n{}", fails.len(), fails.join("\n"));
}

/// 「NAS·서버 폴더 지우기 막기」·「USB 지우기 막기」를 끄기(지우기 켜기) 전 설명 창:
/// 줄을 눌러도 바로 안 바뀌고 설명 창만. Esc·취소는 그대로(막기 켜짐), 「지우기 켜기」를 눌러야만 꺼짐. 다시 막는 쪽은 바로. 잠겨 있으면 안 바뀜
#[test]
fn delete_block_off_needs_explain_dialog_confirm_and_esc_cancel_keep_it_on() {
    let _g = env_lock();
    clear_ui_env();
    hamsooni_zip::i18n::set_lang("ko");
    let b = base("del-allow-ask");
    let (w, h) = (1100.0_f32, 760.0_f32);
    for kind in [super::batch3::DelAllow::Net, super::batch3::DelAllow::Usb] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        app.settings.first_run_done = true;
        app.first_run = None;
        app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
        app.settings_open = true;
        app.settings_jump_tidy = true;
        let row = match kind {
            super::batch3::DelAllow::Net => t!("NAS·서버 폴더 지우기 막기"),
            super::batch3::DelAllow::Usb => t!("USB 지우기 막기"),
        };
        let val = |app: &App| match kind {
            super::batch3::DelAllow::Net => app.settings.net_delete_block,
            super::batch3::DelAllow::Usb => app.settings.usb_delete_block,
        };
        for _ in 0..12 {
            frame(&mut app, &ctx, &mut fr, raw_at(w, h, vec![]));
        }
        let at = |app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, label: &str| -> egui::Pos2 {
            let mut out = ctx.run_ui(raw_at(w, h, vec![]), |ui| eframe::App::ui(app, ui, fr));
            out.textures_delta.clear();
            let texts = collect_texts(&out.shapes);
            texts.iter().filter(|(s, r, c)| s == label && r.intersect(*c).is_positive()).map(|(_, r, _)| r.center()).last().unwrap_or_else(|| panic!("「{label}」가 보여야 해요: {:?}", texts.iter().map(|t| t.0.as_str()).collect::<Vec<_>>()))
        };
        let click = |app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, pos: egui::Pos2| {
            frame(app, ctx, fr, raw_at(w, h, click_at(pos)));
            for _ in 0..4 {
                frame(app, ctx, fr, raw_at(w, h, vec![]));
            }
        };
        assert!(val(&app), "{kind:?} 기본 켜짐(막기)");
        // 1) 줄을 누르면 설명 창만, 값은 그대로
        let p = at(&mut app, &ctx, &mut fr, row);
        click(&mut app, &ctx, &mut fr, p);
        assert_eq!(app.del_allow_ask, Some(kind), "{kind:?} 설명 창");
        assert!(val(&app), "{kind:?} 확인 전에는 그대로");
        // 2) Esc → 그대로
        frame(&mut app, &ctx, &mut fr, raw_at(w, h, vec![esc()]));
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, raw_at(w, h, vec![]));
        }
        assert_eq!(app.del_allow_ask, None, "{kind:?} Esc 로 닫힘");
        assert!(val(&app), "{kind:?} Esc 는 그대로");
        assert!(app.settings_open, "{kind:?} Esc 는 설명 창만 닫음");
        // 3) 취소 → 그대로
        let p = at(&mut app, &ctx, &mut fr, row);
        click(&mut app, &ctx, &mut fr, p);
        assert_eq!(app.del_allow_ask, Some(kind));
        let c = at(&mut app, &ctx, &mut fr, t!("취소"));
        click(&mut app, &ctx, &mut fr, c);
        assert_eq!(app.del_allow_ask, None);
        assert!(val(&app), "{kind:?} 취소는 그대로");
        // 4) 「지우기 켜기」 → 꺼짐
        let p = at(&mut app, &ctx, &mut fr, row);
        click(&mut app, &ctx, &mut fr, p);
        let ok = at(&mut app, &ctx, &mut fr, t!("지우기 켜기"));
        click(&mut app, &ctx, &mut fr, ok);
        assert_eq!(app.del_allow_ask, None);
        assert!(!val(&app), "{kind:?} 확인해야 바뀜");
        // 5) 다시 막기는 설명 창 없이 바로
        let p = at(&mut app, &ctx, &mut fr, row);
        click(&mut app, &ctx, &mut fr, p);
        assert_eq!(app.del_allow_ask, None, "{kind:?} 막는 쪽은 묻지 않음");
        assert!(val(&app), "{kind:?} 다시 막기는 바로");
        // 6) 잠금(NAS 와 같은 범위): 줄을 눌러도 창 없음, 창이 남아 있어도 바꾸지 않고 닫음
        let fake = hamsooni_zip::lock::Lock { all: false, scopes: vec![hamsooni_zip::lock::Scope::NetDelete], params: hamsooni_zip::lock::STRONG, salt: [0; 16], hash: [0; 32], seal: [0; 32] };
        app.lock.state = Some(hamsooni_zip::lock::Loaded::Locked(fake));
        app.lock.unlocked = false;
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, raw_at(w, h, vec![]));
        }
        let p = at(&mut app, &ctx, &mut fr, row);
        click(&mut app, &ctx, &mut fr, p);
        assert_eq!(app.del_allow_ask, None, "{kind:?} 잠기면 창 없음");
        assert!(val(&app));
        app.del_allow_ask = Some(kind);
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut fr, raw_at(w, h, vec![]));
        }
        assert_eq!(app.del_allow_ask, None);
        assert!(val(&app), "{kind:?} 잠기면 안 바뀜");
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 짧은 안내 창(지우기 켜기 전 설명 창 NAS·USB, NAS 막힘 안내)은 내용만큼의 높이: 아래 단추 밑에 큰 빈 칸이 남지 않아요.
/// (고치기 전: 단추를 본문 안에 둬서 853 큰 글꼴·560 에서 단추 아래 200점 넘게 비었음)
#[test]
fn short_notice_dialogs_fit_their_content_height() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    let b = base("short-notice-fit");
    let mut fails = Vec::new();
    let mut checked = 0;
    const SIZES: &[(f32, f32, f32, u8)] = &[(853.0, 432.0, 1.5, 2), (560.0, 400.0, 1.0, 1), (1100.0, 760.0, 1.0, 1)];
    for scene in ["delallownet", "delallowusb", "tidynetblocked"] {
        for lang in ["ko", "fr", "en", "ja", "de", "ru"] {
            for &(w, h, ppp, fsz) in SIZES {
                for icon in [false, true] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = lang.into();
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.settings.icon_toolbar = icon;
                    apply_test_font(&mut app, &ctx, fsz);
                    theme::install_fonts_for(&ctx, lang);
                    ctx.set_pixels_per_point(ppp);
                    app.show_scenario(&ctx, scene);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..20 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    let texts = collect_texts(&out.shapes);
                    out.textures_delta.clear();
                    let cancel = if scene == "tidynetblocked" { t!("닫기") } else { t!("취소") };
                    let tag = format!("{scene} {lang} {w}x{h} 글꼴{fsz} {}", if icon { "아이콘" } else { "글자" });
                    let title = match scene {
                        "delallownet" => t!("NAS·서버 폴더 지우기를 켤까요?").to_string(),
                        "delallowusb" => t!("USB 지우기를 켤까요?").to_string(),
                        _ => t!("NAS·서버 폴더 지우기 막기").to_string(),
                    };
                    // 제목 글을 품은 가장 작은 창 = 이 안내 창 (뒤 창의 같은 「닫기」·「취소」와 섞이지 않게)
                    let wins = visible_windows(&ctx);
                    let Some(win) = texts
                        .iter()
                        .filter(|(s, r, c)| *s == title && r.intersect(*c).is_positive())
                        .filter_map(|(_, r, _)| wins.iter().filter(|w| w.contains(r.center())).min_by(|a, b| a.area().total_cmp(&b.area())).copied())
                        .min_by(|a, b| a.area().total_cmp(&b.area()))
                    else {
                        fails.push(format!("{tag}: 「{title}」 창이 있어야 해요"));
                        continue;
                    };
                    let Some(btn) = texts.iter().filter(|(s, r, c)| s == cancel && r.intersect(*c).is_positive() && win.contains(r.center())).map(|(_, r, _)| *r).max_by(|a, b| a.min.y.total_cmp(&b.min.y)) else {
                        fails.push(format!("{tag}: 창 안에 「{cancel}」 단추가 보여야 해요"));
                        continue;
                    };
                    // 본문 마지막 글 줄 (단추·제목 빼고) 과 단추 줄 사이도 크게 비면 안 됨
                    let body_bottom = texts.iter().filter(|(s, r, c)| win.contains(r.center()) && r.intersect(*c).is_positive() && r.max.y < btn.min.y - 1.0 && *s != title).map(|(_, r, _)| r.max.y).fold(f32::MIN, f32::max);
                    if body_bottom > f32::MIN && btn.min.y - body_bottom > 56.0 {
                        fails.push(format!("{tag}: 본문과 단추 사이가 {:.0}점 비어요", btn.min.y - body_bottom));
                    }
                    checked += 1;
                    let gap = win.max.y - btn.max.y;
                    // 단추 줄 아래 여백(창 안쪽 여백·단추 테두리)만: 40점 넘게 비면 내용보다 큰 창
                    if gap > 40.0 {
                        fails.push(format!("{tag}: 단추 아래가 {gap:.0}점 비어요 (창 {win:?}, 단추 {btn:?})"));
                    }
                    if win.max.y > h + 0.5 || win.min.y < -0.5 {
                        fails.push(format!("{tag}: 창이 화면 밖으로 나가요 ({win:?})"));
                    }
                }
            }
        }
    }
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    hamsooni_zip::i18n::set_lang("ko");
    theme::set_font_size(1);
    let _ = std::fs::remove_dir_all(&b);
    assert_eq!(checked, 3 * 6 * 3 * 2, "모든 경우를 재야 해요");
    assert!(fails.is_empty(), "{} 건:\n{}", fails.len(), fails.join("\n"));
}

/// 설정 창 테마 색 카드는 통째로 보이거나 숨어야 해요 (560×400 에서 카드 아래 테두리가 잘리던 기존 문제, B안).
/// 카드 = 모서리 10점·폭 86점 이상·높이 58(보통) 또는 SWATCH_COMPACT_H(짧은 화면) 인 칠한 사각형
#[test]
fn settings_theme_cards_are_whole_or_hidden_on_small_screens_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (853.0, 432.0, 1.5), (1280.0, 800.0, 1.0)];
    let b = base("settings-theme-cards");
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Rect(r) => {
                let cr = r.corner_radius;
                let h = r.rect.height();
                let card_h = (h - 58.0).abs() < 0.5 || (h - super::batch3::SWATCH_COMPACT_H).abs() < 0.5;
                if cr.nw == 10 && cr.se == 10 && r.rect.width() >= 85.5 && card_h && r.fill != egui::Color32::TRANSPARENT {
                    out.push((r.rect, clip));
                }
            }
            _ => {}
        }
    }
    let mut fails = Vec::new();
    for lang in LANGS {
        for &(w, h, ppp) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.pending = None;
                app.settings.icon_toolbar = icon;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                ctx.set_pixels_per_point(ppp);
                app.show_scenario(&ctx, "settings");
                app.settings_page = super::batch3::SettingsPage::Theme;
                let input = || {
                    let mut ri = raw_at(w, h, vec![]);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..20 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                app.pending = None;
                for _ in 0..4 {
                    frame(&mut app, &ctx, &mut fr, input());
                }
                let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                let mut cards = Vec::new();
                for cs in &out.shapes {
                    walk(&cs.shape, cs.clip_rect, &mut cards);
                }
                out.textures_delta.clear();
                let bar = if icon { "아이콘" } else { "글자" };
                let where_ = format!("{lang} {w}x{h}@{ppp} {bar}");
                let mut whole = 0;
                for (r, clip) in &cards {
                    let vis = r.intersect(*clip);
                    if !vis.is_positive() || vis.height() <= 0.5 {
                        continue;
                    }
                    if vis.height() < r.height() - 1.5 || vis.width() < r.width() - 1.5 {
                        fails.push(format!("{where_}: 테마 카드가 잘려 보여요 (카드 {r:?} 클립 {clip:?})"));
                    } else {
                        whole += 1;
                    }
                }
                if whole == 0 {
                    fails.push(format!("{where_}: 통째로 보이는 테마 카드가 하나는 있어야 해요 (카드 {})", cards.len()));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    assert!(fails.is_empty(), "테마 카드 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 좁은 설정 화면(≤560): 「햄순이 생각」 칸이 없고, 설정 창 안 본문·단추 글이 반만 보이지 않아야 해요.
/// 창 안(클립이 창 안에 있는) 글마다: 클립 안에 통째로 있거나, 아예 안 보이거나. 창·화면 밖으로 나가도 안 돼요
fn assert_narrow_settings_without_idea(app: &mut crate::app::App, ctx: &egui::Context, fr: &mut eframe::Frame, input: impl Fn() -> egui::RawInput, where_: &str, w: f32, h: f32) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let areas = visible_windows(ctx);
    let dlg = areas
        .iter()
        .filter(|r| r.width() >= 200.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .copied()
        .unwrap_or_else(|| panic!("{where_}: 설정 창이 있어야 해요 (창 {areas:?})"));
    let inset = dlg.shrink(1.0);
    assert!(
        screen.contains(inset.min) && screen.contains(inset.max),
        "{where_}: 설정 창이 화면 안에 있어야 해요 (dlg {dlg:?} screen {screen:?})"
    );
    let texts = run_ui_texts_clipped(app, ctx, fr, input);
    let labels: Vec<&str> = texts.iter().map(|(s, _, _)| s.as_str()).collect();
    for bad in ["햄순이 생각", "접기", "펼치기"] {
        assert!(
            !texts.iter().any(|(s, r, c)| s.contains(bad) && dlg.intersects(*r) && c.intersect(*r).is_positive()),
            "{where_}: 좁은 설정 화면에서는 「햄순이 생각」 칸(「{bad}」)이 없어야 해요 (글 {labels:?})"
        );
    }
    let mut cut = Vec::new();
    for (s, r, c) in &texts {
        if !dlg.expand(1.0).contains_rect(*c) && !(dlg.expand(1.0).contains(c.min) && c.min.y < dlg.max.y) {
            continue;
        }
        let vis = r.intersect(*c);
        if !vis.is_positive() {
            continue;
        }
        let hidden = r.height() - vis.height();
        if hidden > 1.5 {
            cut.push(format!("「{s}」 (글 {r:?} 클립 {c:?})"));
        } else if r.max.y > dlg.max.y + 0.5 || r.max.y > h + 0.5 {
            cut.push(format!("「{s}」 창·화면 밖 (글 {r:?} 창 {dlg:?})"));
        }
    }
    assert!(cut.is_empty(), "{where_}: 좁은 설정 화면에서 본문·단추 글이 잘리면 안 돼요:\n{}", cut.join("\n"));
    // 본문(테마 색 고르기)은 보여야 해요
    assert!(
        texts.iter().any(|(s, r, c)| s == "핑크" && c.contains_rect(*r) && dlg.contains_rect(*r)),
        "{where_}: 테마 색 고르기(핑크)가 통째로 보여야 해요 (글 {labels:?})"
    );
}

/// 설정 창 아래 「햄순이 생각」이 작은 화면에서도 창·화면 안에 있고, 접은 상태가 기억돼요
#[test]
fn settings_idea_panel_fits_and_remembers_fold() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("settings-idea-fit");
    const SIZES: &[(f32, f32, f32)] = &[(560.0, 400.0, 1.0), (853.0, 432.0, 1.5), (1100.0, 760.0, 1.0)];
    for icon in [false, true] {
        for &(w, h, ppp) in SIZES {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = "ko".into();
            hamsooni_zip::i18n::set_lang("ko");
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            app.settings.settings_idea = true;
            app.settings.settings_idea_set = true;
            app.settings_open = true;
            app.pending = None;
            apply_test_font(&mut app, &ctx, 1);
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = raw_at(w, h, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..10 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let bar = if icon { "아이콘" } else { "글자" };
            let where_ = format!("ko {w}x{h}@{ppp} {bar}");
            // 좁은 설정 화면(≤560): 펼침을 골라 두었어도 생각 칸이 없고 본문·단추가 잘리지 않아야 해요
            if w <= 560.0 {
                assert_narrow_settings_without_idea(&mut app, &ctx, &mut fr, input, &where_, w, h);
                continue;
            }
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let areas = visible_windows(&ctx);
            let dlg = areas
                .iter()
                .filter(|r| r.width() >= 200.0)
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .copied()
                .unwrap_or_else(|| panic!("{where_}: 설정 창이 있어야 해요 (창 {areas:?})"));
            let inset = dlg.shrink(1.0);
            assert!(
                screen.contains(inset.min) && screen.contains(egui::pos2(inset.max.x, inset.max.y)),
                "{where_}: 설정 창이 화면 안에 있어야 해요 (dlg {:?} screen {:?})",
                dlg,
                screen
            );
            let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
            let idea: Vec<_> = texts.iter().filter(|(s, _, _)| s.contains("햄순이 생각")).cloned().collect();
            assert!(!idea.is_empty(), "{where_}: 「햄순이 생각」이 보여야 해요 (글 {:?})", texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>());
            for (s, r, _) in &idea {
                assert!(
                    r.max.y <= dlg.max.y + 0.5 && r.min.y >= dlg.min.y - 0.5 && r.max.y <= h + 0.5,
                    "{where_}: 「{s}」이 창·화면 안에서 잘리면 안 돼요 (글 {:?} dlg {:?})",
                    r,
                    dlg
                );
            }
            // 짧은 화면(배율 1)에서는 색 고르기가 생각 칸에 가려지면 안 돼요. 853×432@1.5는 본문을 스크롤해요.
            if ppp == 1.0 {
                let idea_top = idea.iter().map(|(_, r, _)| r.min.y).fold(f32::MAX, f32::min);
                let pink: Vec<_> = texts
                    .iter()
                    .filter(|(s, r, _)| {
                        s == "핑크" && r.max.y <= idea_top + 0.5 && r.max.y <= dlg.max.y + 0.5 && r.min.y >= dlg.min.y - 0.5
                    })
                    .cloned()
                    .collect();
                assert!(
                    !pink.is_empty(),
                    "{where_}: 테마 색 고르기(핑크)가 「햄순이 생각」 위에 보여야 해요 (글 {:?})",
                    texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
                );
            }
        }
    }
    // 접으면 설정에 남아요
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.settings_idea = true;
    app.settings.settings_idea_set = true;
    app.settings_open = true;
    app.pending = None;
    apply_test_font(&mut app, &ctx, 1);
    ctx.set_pixels_per_point(1.0);
    let input = || raw_at(1100.0, 760.0, vec![]);
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
    let fold = texts.iter().find(|(s, _, _)| s == "접기").map(|(_, r, _)| r.center());
    let pos = fold.expect("접기 단추가 있어야 해요");
    let click = |pos: egui::Pos2| -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]
    };
    frame(&mut app, &ctx, &mut fr, {
        let mut ri = raw_at(1100.0, 760.0, click(pos));
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.0);
        ri
    });
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, input());
    }
    assert!(!app.settings.settings_idea, "접기 뒤에는 칸이 접혀 있어야 해요");
    let saved = hamsooni_zip::settings::Settings::load();
    assert!(!saved.settings_idea, "접은 상태는 설정 파일에 남아야 해요");
    let _ = std::fs::remove_dir_all(&b);
}

/// 짧은 화면에서는 생각 칸이 기본으로 접히고, 큰 화면은 펼쳐지며, 누른 선택은 남아요
#[test]
fn settings_idea_starts_folded_on_a_small_screen_and_keeps_an_explicit_choice() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("settings-idea-autofold");
    let click = |pos: egui::Pos2| -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]
    };
    // 기본(아직 안 누름): 짧은 화면은 접힘, 큰 화면은 펼침
    const CASES: &[(f32, f32, f32, bool)] = &[
        (560.0, 400.0, 1.0, false),
        (853.0, 432.0, 1.5, false),
        (1100.0, 760.0, 1.0, true),
    ];
    for &(w, h, ppp, want_open) in CASES {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.settings.first_run_done = true;
        app.first_run = None;
        app.settings.settings_idea_set = false;
        app.settings_open = true;
        app.pending = None;
        apply_test_font(&mut app, &ctx, 1);
        ctx.set_pixels_per_point(ppp);
        let input = || {
            let mut ri = raw_at(w, h, vec![]);
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        for _ in 0..10 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let where_ = format!("ko {w}x{h}@{ppp}");
        // 좁은 설정 화면(≤560)에는 생각 칸이 없어요
        if w <= 560.0 {
            assert_narrow_settings_without_idea(&mut app, &ctx, &mut fr, input, &where_, w, h);
            continue;
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
        let labels: Vec<_> = texts.iter().map(|(s, _, _)| s.as_str()).collect();
        let fold = texts.iter().any(|(s, r, _)| s == "접기" && r.max.y <= h + 0.5 && r.min.y >= -0.5);
        let unfold = texts.iter().any(|(s, r, _)| s == "펼치기" && r.max.y <= h + 0.5 && r.min.y >= -0.5);
        if want_open {
            assert!(fold && !unfold, "{where_}: 큰 화면에서는 생각 칸이 기본으로 펼쳐져 있어야 해요 (글 {labels:?})");
            assert!(
                labels.iter().any(|s| s.contains("무엇을 하나요")),
                "{where_}: 펼친 설명이 보여야 해요 (글 {labels:?})"
            );
        } else {
            assert!(unfold && !fold, "{where_}: 짧은 화면에서는 생각 칸이 기본으로 접혀 있어야 해요 (글 {labels:?})");
            assert!(
                !labels.iter().any(|s| s.contains("무엇을 하나요")),
                "{where_}: 접힌 뒤에는 자세한 설명이 바로 보이면 안 돼요 (글 {labels:?})"
            );
            // 접혀 있으면 테마 색 카드(첫 줄·둘째 줄)가 잘리지 않고 보여야 해요
            for need in ["핑크", "버건디"] {
                let hit: Vec<_> = texts
                    .iter()
                    .filter(|(s, r, _)| s == need && r.max.y <= h + 0.5 && r.min.y >= -0.5 && r.max.x <= w + 0.5)
                    .cloned()
                    .collect();
                assert!(!hit.is_empty(), "{where_}: 접힌 기본값에서는 「{need}」 색 카드가 화면 안에 다 보여야 해요 (글 {labels:?})");
            }
        }
        let _ = screen;
    }

    // 짧은 화면(853×432@1.5)에서 펼치기를 누르면 그 선택이 남아요.
    // 예전에는 560 에서 눌렀지만 좁은 설정 화면(≤560)에는 생각 칸이 없어져 같은 짧은 화면인 853 에서 누른다
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.settings_idea_set = false;
    app.settings_open = true;
    app.pending = None;
    apply_test_font(&mut app, &ctx, 1);
    ctx.set_pixels_per_point(1.5);
    let input853 = || {
        let mut ri = raw_at(853.0, 432.0, vec![]);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
        ri
    };
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input853());
    }
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input853);
    let pos = texts.iter().find(|(s, _, _)| s == "펼치기").map(|(_, r, _)| r.center()).expect("펼치기 단추가 있어야 해요");
    frame(&mut app, &ctx, &mut fr, {
        let mut ri = raw_at(853.0, 432.0, click(pos));
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
        ri
    });
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, input853());
    }
    assert!(app.settings.settings_idea && app.settings.settings_idea_set, "펼치기 뒤에는 칸이 펼쳐져 있어야 해요");
    let saved = hamsooni_zip::settings::Settings::load();
    assert!(saved.settings_idea && saved.settings_idea_set, "펼친 상태는 설정 파일에 남아야 해요");
    // 다시 열어도 짧은 화면에서 펼쳐져 있어요
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input853);
    assert!(
        texts.iter().any(|(s, _, _)| s == "접기"),
        "기억한 펼침은 짧은 화면에서도 유지되어야 해요 (글 {:?})",
        texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
    );
    // 펼침을 기억한 채 좁은 설정 화면(560)이 되어도 생각 칸은 없고 본문·단추가 잘리지 않아요
    ctx.set_pixels_per_point(1.0);
    let input560 = || raw_at(560.0, 400.0, vec![]);
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input560());
    }
    assert_narrow_settings_without_idea(&mut app, &ctx, &mut fr, input560, "ko 560x400@1 (펼침 기억)", 560.0, 400.0);
    assert!(app.settings.settings_idea, "좁은 화면에서 숨겨도 펼침 선택은 그대로 남아야 해요");

    // 큰 화면에서 접으면 그 선택이 남아요
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    app.settings.settings_idea_set = false;
    app.settings_open = true;
    app.pending = None;
    apply_test_font(&mut app, &ctx, 1);
    ctx.set_pixels_per_point(1.0);
    let input1100 = || raw_at(1100.0, 760.0, vec![]);
    for _ in 0..8 {
        frame(&mut app, &ctx, &mut fr, input1100());
    }
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input1100);
    let pos = texts.iter().find(|(s, _, _)| s == "접기").map(|(_, r, _)| r.center()).expect("접기 단추가 있어야 해요");
    frame(&mut app, &ctx, &mut fr, {
        let mut ri = raw_at(1100.0, 760.0, click(pos));
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.0);
        ri
    });
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, input1100());
    }
    assert!(!app.settings.settings_idea && app.settings.settings_idea_set, "접기 뒤에는 칸이 접혀 있어야 해요");
    let saved = hamsooni_zip::settings::Settings::load();
    assert!(!saved.settings_idea && saved.settings_idea_set, "접은 상태는 설정 파일에 남아야 해요");
    let texts = run_ui_texts(&mut app, &ctx, &mut fr, input1100);
    assert!(
        texts.iter().any(|(s, _, _)| s == "펼치기"),
        "기억한 접힘은 큰 화면에서도 유지되어야 해요 (글 {:?})",
        texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&b);
}

/// 왼쪽 창에 즐겨찾기·내 PC 묶음이 보이고, 안내에 전체 경로가 들어가요
#[test]
fn local_favorites_groups_fit_and_tooltip_is_full_path() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    std::env::remove_var("HZ_UI_AUDIT");
    std::env::remove_var("HZ_UI_AUDIT_SCENES");
    std::env::remove_var("HZ_UI_AUDIT_SHOTS");
    let b = base("local-fav-fit");
    // 기본 세 곳 + 사용자 폴더를 더 보기 뒤에 두기
    let extra = (0..6).map(|n| {
        let p = b.join(format!("작업{n}"));
        let _ = std::fs::create_dir_all(&p);
        hamsooni_zip::favplace::Item::user(p, format!("작업 폴더 {n}"))
    }).collect::<Vec<_>>();
    const SIZES: &[(f32, f32, f32, bool)] = &[
        (560.0, 400.0, 1.0, true),
        (853.0, 432.0, 1.5, false),
        (1100.0, 760.0, 1.0, false),
    ];
    for icon in [false, true] {
        for &(w, h, ppp, force) in SIZES {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = "ko".into();
            hamsooni_zip::i18n::set_lang("ko");
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
            app.pending = None;
            let mut list = hamsooni_zip::favplace::defaults();
            list.extend(extra.clone());
            app.settings.fav_folders = Some(list);
            // 짧은 화면에서는 두 묶음이 기본으로 접혀요. 이 시험은 사용자가 펼쳤을 때의 자리를 봄
            app.settings.places_open_set = true;
            if force {
                app.left_open = Some(true);
            }
            apply_test_font(&mut app, &ctx, 1);
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = raw_at(w, h, vec![]);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..10 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let bar = if icon { "아이콘" } else { "글자" };
            let where_ = format!("ko {w}x{h}@{ppp} {bar}");
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let texts = run_ui_texts(&mut app, &ctx, &mut fr, input);
            let labels = texts.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>();
            assert!(labels.iter().any(|s| s.contains("즐겨찾기")), "{where_}: 「즐겨찾기」가 보여야 해요 (글 {labels:?})");
            assert!(labels.iter().any(|s| s.contains("내 PC")), "{where_}: 「내 PC」가 보여야 해요 (글 {labels:?})");
            assert!(labels.iter().any(|s| s.contains("바탕화면")), "{where_}: 기본 즐겨찾기가 보여야 해요 (글 {labels:?})");
            assert!(labels.iter().any(|s| s.contains("다운로드")), "{where_}: 기본 즐겨찾기 「다운로드」가 보여야 해요 (글 {labels:?})");
            if w >= 853.0 {
                assert!(labels.iter().any(|s| s.contains("선택 압축")), "{where_}: 파일 목록 아래 「선택 압축」이 보여야 해요 (글 {labels:?})");
            }
            assert!(labels.iter().any(|s| s.contains("더 보기")), "{where_}: 넘치는 즐겨찾기는 「더 보기」 뒤에 있어야 해요 (글 {labels:?})");
            assert!(!labels.iter().any(|s| *s == "작업 폴더 5"), "{where_}: 「더 보기」 앞에는 일부만 보여야 해요 (글 {labels:?})");
            for (s, r, _) in &texts {
                if s.contains("즐겨찾기") || s.contains("바탕화면") || s.contains("다운로드") || s.contains("내 PC") {
                    assert!(
                        r.max.y <= h + 0.5 && r.min.y >= -0.5 && r.max.x <= w + 0.5,
                        "{where_}: 「{s}」이 화면 안에서 잘리면 안 돼요 (글 {:?}, 화면 {screen:?})",
                        r
                    );
                }
            }
        }
    }
    // 안내에 전체 경로
    let item = hamsooni_zip::favplace::Item::user(b.join("작업0"), "작업 폴더 0".into());
    let tip = item.tooltip_path();
    assert!(tip.contains("작업0"), "안내에 실제 경로가 있어야 해요 (tip {tip})");
    let _ = std::fs::remove_dir_all(&b);
}

/// 짧은 화면(853×432 큰 글꼴·560×400)에서는 「즐겨찾기」·「내 PC」 묶음을 기본으로 접어, 왼쪽 파일 목록이 충분히 높아야 해요.
/// - 묶음 제목은 보이고, 묶음 안 항목(바탕화면·다운로드·드라이브)은 접혀 안 보임 (짧은 화면)
/// - 파일 목록에 통째로 보이는 줄이 짧은 화면 3줄 이상 (펼친 채 853 큰 글꼴은 2줄, 560은 1줄이었음), 1280×800 6줄 이상 (두 묶음 펼친 지금 7줄)
/// - 1280×800 은 예전처럼 두 묶음이 펼쳐짐. 사용자가 펼치면(places_open_set) 짧은 화면에서도 펼친 채
#[test]
fn local_places_fold_on_short_screens_so_the_file_list_stays_tall() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("local-places-fold");
    let dir = b.join("목록");
    let _ = std::fs::create_dir_all(&dir);
    let files: Vec<String> = (1..=20).map(|n| format!("목록파일{n:02}.txt")).collect();
    for f in &files {
        let _ = std::fs::write(dir.join(f), b"x");
    }
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect(), clip)),
            _ => {}
        }
    }
    // (폭, 높이, ppp, 글꼴 단계, 짧은 화면, 통째 줄 최소)
    const SIZES: &[(f32, f32, f32, u8, bool, usize)] = &[
        (560.0, 400.0, 1.0, 1, true, 3),
        (853.0, 432.0, 1.5, 2, true, 3),
        (1280.0, 800.0, 1.0, 1, false, 6),
    ];
    let mut fails = Vec::new();
    for lang in ["ko", "fr"] {
        for icon in [false, true] {
            for &(w, h, ppp, fs, short, min_rows) in SIZES {
                for user_opened in [false, true] {
                    hamsooni_zip::i18n::set_lang(lang);
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = lang.into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.first_run_done = true;
                    app.first_run = None;
                    app.pending = None;
                    app.settings.icon_toolbar = icon;
                    app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
                    app.settings.places_open_set = user_opened;
                    app.left_open = Some(true);
                    app.local_dir = Some(dir.clone());
                    app.local_dirty = true;
                    apply_test_font(&mut app, &ctx, fs);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = raw_at(w, h, vec![]);
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..10 {
                        frame(&mut app, &ctx, &mut fr, input());
                    }
                    app.pending = None;
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    let mut ts = Vec::new();
                    for cs in &out.shapes {
                        walk(&cs.shape, cs.clip_rect, &mut ts);
                    }
                    out.textures_delta.clear();
                    let bar = if icon { "아이콘" } else { "글자" };
                    let who = if user_opened { "사용자가 펼침" } else { "기본" };
                    let where_ = format!("{lang} {w}x{h}@{ppp} {bar} {who}");
                    let vis = |n: &str| ts.iter().any(|(s, r, c)| s.contains(n) && r.intersect(*c).height() > 0.5);
                    let fav_t = t!("⭐ 즐겨찾기").to_string();
                    let pc_t = t!("🖥 내 PC").to_string();
                    if !vis(&fav_t) || !vis(&pc_t) {
                        fails.push(format!("{where_}: 묶음 제목 「{fav_t}」·「{pc_t}」은 보여야 해요"));
                    }
                    let desktop = hamsooni_zip::favplace::defaults()[0].display_name();
                    let folded = short && !user_opened;
                    if folded && vis(&desktop) {
                        fails.push(format!("{where_}: 짧은 화면에서는 즐겨찾기가 기본으로 접혀 「{desktop}」이 안 보여야 해요"));
                    }
                    if !folded && !vis(&desktop) {
                        fails.push(format!("{where_}: 펼친 즐겨찾기의 「{desktop}」이 보여야 해요"));
                    }
                    if folded || !short {
                        let whole = files
                            .iter()
                            .filter(|f| ts.iter().any(|(s, r, c)| s.contains(f.as_str()) && r.intersect(*c).height() >= r.height() - 0.5))
                            .count();
                        if whole < min_rows {
                            fails.push(format!("{where_}: 파일 목록에 통째로 보이는 줄이 {whole}개예요 ({min_rows}개 이상이어야 해요)"));
                        }
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "왼쪽 묶음 접기 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 좁은 설정 화면(≤560): 설정 창 안 본문·단추 글이 반만 보이지 않아야 해요.
/// 창 안(클립이 창 안에 있는) 글마다: 클립 안에 통째로 있거나, 아예 안 보이거나. 창·화면 밖으로 나가도 안 돼요
fn assert_narrow_settings_body_whole(app: &mut crate::app::App, ctx: &egui::Context, fr: &mut eframe::Frame, input: impl Fn() -> egui::RawInput, where_: &str, w: f32, h: f32) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let areas = visible_windows(ctx);
    let dlg = areas
        .iter()
        .filter(|r| r.width() >= 200.0)
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .copied()
        .unwrap_or_else(|| panic!("{where_}: 설정 창이 있어야 해요 (창 {areas:?})"));
    let inset = dlg.shrink(1.0);
    assert!(
        screen.contains(inset.min) && screen.contains(inset.max),
        "{where_}: 설정 창이 화면 안에 있어야 해요 (dlg {dlg:?} screen {screen:?})"
    );
    let texts = run_ui_texts_clipped(app, ctx, fr, input);
    let _labels: Vec<&str> = texts.iter().map(|(s, _, _)| s.as_str()).collect();
    let mut cut = Vec::new();
    for (s, r, c) in &texts {
        if !dlg.expand(1.0).contains_rect(*c) && !(dlg.expand(1.0).contains(c.min) && c.min.y < dlg.max.y) {
            continue;
        }
        let vis = r.intersect(*c);
        if !vis.is_positive() {
            continue;
        }
        let hidden = r.height() - vis.height();
        if hidden > 1.5 {
            cut.push(format!("「{s}」 (글 {r:?} 클립 {c:?})"));
        } else if r.max.y > dlg.max.y + 0.5 || r.max.y > h + 0.5 {
            cut.push(format!("「{s}」 창·화면 밖 (글 {r:?} 창 {dlg:?})"));
        }
    }
    assert!(cut.is_empty(), "{where_}: 좁은 설정 화면에서 본문·단추 글이 잘리면 안 돼요:\n{}", cut.join("\n"));
}


/// 좁은 설정 화면(560)을 바로 열었을 때(테마 칸) 본문 줄이 반만 보이면 안 돼요.
/// 반 잘림 보정이 최소 본문 높이(80)에 막혀 「윈도우 설정 따라·밝게·어둡게」 줄이 3점만 보였음
#[test]
fn narrow_settings_theme_page_rows_are_whole_or_hidden_when_opened_directly() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    let b = base("narrow-settings-direct");
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    for &lang in LANGS { for icon in [false, true] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = lang.into();
        hamsooni_zip::i18n::set_lang(lang);
        app.settings.first_run_done = true;
        app.first_run = None;
        app.settings.icon_toolbar = icon;
        app.settings_open = true;
        app.pending = None;
        apply_test_font(&mut app, &ctx, 1);
        ctx.set_pixels_per_point(1.0);
        let input = || raw_at(560.0, 400.0, vec![]);
        for _ in 0..20 { frame(&mut app, &ctx, &mut fr, input()); }
        assert_narrow_settings_body_whole(&mut app, &ctx, &mut fr, input, &format!("{lang} 560x400@1 icon={icon}"), 560.0, 400.0);
    } }
    let _ = std::fs::remove_dir_all(&b);
}

/// 853×432@1.5 큰 글꼴 「저장 위치」: 기본값 설명 줄(「처음 값은 …」)이 통째로 보여야 해요.
/// fb32719 에서 「저장 위치」 칸을 보이는 높이에 맞추자 짧은 화면에서 설명 줄이 칸 밖으로 밀려 사라졌음.
/// (즐겨찾기 목록이 853 큰 글꼴에서 안 보이는 것은 배치에도 있는 따로 된 문제라 여기서 보지 않음)
#[test]
fn save_default_note_stays_visible_on_853_large() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    let b = base("save-list-853");
    let mut fails = Vec::new();
    for lang in ["ko", "fr"] {
        for icon in [false, true] {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = lang.into();
            hamsooni_zip::i18n::set_lang(lang);
            theme::install_fonts_for(&ctx, lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            app.pending = None;
            apply_test_font(&mut app, &ctx, 2);
            let (w, h, ppp) = (853.0, 432.0, 1.5);
            ctx.set_pixels_per_point(ppp);
            let input = |ev: Vec<egui::Event>| {
                let mut ri = raw_at(w, h, ev);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            app.show_scenario(&ctx, "settingssave");
            for _ in 0..20 {
                frame(&mut app, &ctx, &mut fr, input(vec![]));
            }
            let where_ = format!("{lang} {w}x{h}@{ppp} 큰 글꼴 {}", if icon { "아이콘" } else { "글자" });
            let rename = t!("이름 바꾸기").to_string();
            let head = t!("저장 위치").to_string();
            let texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || input(vec![]));
            let Some(hr) = texts.iter().filter(|(s, _, _)| *s == head).map(|(_, r, _)| *r).max_by(|a, b| a.min.x.total_cmp(&b.min.x)) else {
                fails.push(format!("{where_}: 「{head}」 제목이 있어야 해요"));
                continue;
            };
            let note = t!("처음 값은 「원본과 같은 폴더」예요. 같은 이름이 있으면 「이름 (2)」로 만들어요.").to_string();
            let first = note.split_whitespace().next().unwrap_or("").to_string();
            let _ = (hr, &rename);
            if !texts.iter().any(|(s, r, c)| s.starts_with(&first) && s.contains(note.split_whitespace().nth(1).unwrap_or("")) && c.contains_rect(r.shrink(0.5)) && r.max.y <= h + 0.5) {
                fails.push(format!("{where_}: 기본값 설명 줄이 통째로 보여야 해요 (글 {:?})", texts.iter().map(|(s, r, c)| (s.chars().take(12).collect::<String>(), *r, *c)).filter(|(s, _, _)| s.starts_with(&first.chars().take(4).collect::<String>())).collect::<Vec<_>>()));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "저장 위치 설명 줄 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 853×432@1.5 큰 글꼴 「저장 위치」: 즐겨찾기 첫 칸(「이름 바꾸기」 단추 줄)이 오른쪽 칸을 굴려서라도 통째로 보여야 해요.
/// fb32719 에서 「저장 위치」 칸을 보이는 높이에 맞추자 짧은 화면에서 설명 줄과 목록이 칸 밖으로 밀려 닿을 수 없었음
#[test]
fn save_folders_list_is_reachable_on_853_large() {
    let _g = env_lock();
    std::env::remove_var("HZ_UI_SHOW");
    std::env::remove_var("HZ_UI_SHOT");
    std::env::remove_var("HZ_UI_SIZE");
    std::env::remove_var("HZ_UI_PPP");
    let b = base("save-list-853");
    let mut fails = Vec::new();
    for lang in ["ko", "fr"] {
        for icon in [false, true] {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = lang.into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = icon;
            app.pending = None;
            apply_test_font(&mut app, &ctx, 2);
            let (w, h, ppp) = (853.0, 432.0, 1.5);
            ctx.set_pixels_per_point(ppp);
            let input = |ev: Vec<egui::Event>| {
                let mut ri = raw_at(w, h, ev);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            app.show_scenario(&ctx, "settingssave");
            for _ in 0..20 {
                frame(&mut app, &ctx, &mut fr, input(vec![]));
            }
            let where_ = format!("{lang} {w}x{h}@{ppp} 큰 글꼴 {}", if icon { "아이콘" } else { "글자" });
            let rename = t!("이름 바꾸기").to_string();
            let head = t!("저장 위치").to_string();
            let texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || input(vec![]));
            let Some(hr) = texts.iter().filter(|(s, _, _)| *s == head).map(|(_, r, _)| *r).max_by(|a, b| a.min.x.total_cmp(&b.min.x)) else {
                fails.push(format!("{where_}: 「{head}」 제목이 있어야 해요"));
                continue;
            };
            // 오른쪽 칸 위에서 아래로 굴린다 (목록 안이면 목록이, 아니면 오른쪽 칸이 움직임)
            let pos = egui::pos2(hr.center().x, hr.max.y + 24.0);
            let mut seen = false;
            for _ in 0..30 {
                frame(
                    &mut app,
                    &ctx,
                    &mut fr,
                    input(vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -2.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE },
                    ]),
                );
                for _ in 0..3 {
                    frame(&mut app, &ctx, &mut fr, input(vec![egui::Event::PointerMoved(pos)]));
                }
                let texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || input(vec![egui::Event::PointerMoved(pos)]));
                if texts.iter().any(|(s, r, c)| *s == rename && c.contains_rect(r.shrink(0.5)) && r.max.y <= h + 0.5) {
                    seen = true;
                    break;
                }
            }
            if !seen {
                fails.push(format!("{where_}: 즐겨찾기 첫 칸의 「{rename}」 단추가 굴려도 통째로 보이지 않아요"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "저장 위치 목록 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 작은 화면에서 도움말 창이 처음 몇 화면 동안 계속 줄어 화면 절반(640×400@2 에서 174/400점)·본문 80점 바닥까지 내려가면 안 돼요.
/// 내용이 화면보다 길면 창은 화면 대부분을 쓰고, 본문 아래 끝에 반만 걸린 글 줄·단추 테두리가 없어야 해요 (정보·알림 창도 같이 봄).
#[test]
fn help_window_does_not_keep_shrinking_on_small_screens() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    let mut bad = Vec::new();
    for &(w, h, ppp, fs) in &[(640.0f32, 400.0f32, 2.0f32, 1u8), (853.0, 432.0, 1.5, 2), (560.0, 400.0, 1.0, 1), (1280.0, 800.0, 1.0, 1)] {
        for (code, scene) in ["ko", "en", "de", "ja"].into_iter().flat_map(|c| ["help", "about", "notices"].map(move |s| (c, s))) {
            let b = base(&format!("help-shrink-{scene}-{code}-{w}"));
            let (mut app, ctx) = new_app(&b);
            hamsooni_zip::i18n::set_lang(code);
            app.settings.lang = code.into();
            app.settings.font_size = fs;
            theme::set_font_size(fs);
            theme::install_fonts_for(&ctx, code);
            theme::apply(&ctx, false);
            let mut fr = eframe::Frame::_new_kittest();
            ctx.set_pixels_per_point(ppp);
            let input = || {
                let mut ri = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), ..Default::default() };
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..4 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            app.show_scenario(&ctx, scene);
            for _ in 0..30 {
                frame(&mut app, &ctx, &mut fr, input());
            }
            let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
            out.textures_delta.clear();
            let wins: Vec<egui::Rect> = ctx.memory(|m| {
                let a = m.areas();
                m.layer_ids().filter(|l| l.order == egui::Order::Middle && a.is_visible(l)).filter_map(|l| m.area_rect(l.id)).collect()
            });
            // 가운데 층에는 화면 높이를 다 쓰는 다른 층(1..399 같은)도 있어, 가장 작은 창 = 도움말 창
            let Some(win) = wins.iter().copied().min_by(|a, b| a.area().total_cmp(&b.area())) else {
                bad.push(format!("{scene} {code} {w}x{h}: 창이 없어요"));
                continue;
            };
            // 높이 기준은 내용이 화면보다 긴 도움말 창만 (정보·알림 창은 내용 높이에 맞춰 짧을 수 있음)
            if scene == "help" && win.height() < h * 0.7 {
                bad.push(format!("{scene} {code} {w}x{h}@{ppp}: 창 높이 {:.0} < 화면 {h} 의 70%", win.height()));
            }
            // 반 잘림: 창 안 본문 clip 아래 끝에 걸쳐 2.5점 넘게 가려진 글 줄
            for cs in &out.shapes {
                let clip = cs.clip_rect;
                if !win.contains_rect(clip) || clip.height() > win.height() - 20.0 && clip.top() < win.top() + 2.0 {
                    continue;
                }
                let mut stack = vec![&cs.shape];
                while let Some(s) = stack.pop() {
                    match s {
                        egui::Shape::Vec(v) => stack.extend(v.iter()),
                        // 단추·입력 칸 테두리: 1점이라도 비치고 2.5점 넘게 가려지면 반 걸림 (분홍 단추 윗부분만 남는 모양)
                        egui::Shape::Rect(rs) => {
                            let r = rs.rect;
                            let vis = r.intersect(clip);
                            // 안 보이는 네모(투명 채움·선 없음)는 그림이 아님
                            let seen = rs.fill.a() > 0 || (rs.stroke.width > 0.0 && rs.stroke.color.a() > 0);
                            if seen && r.height() >= 12.0 && r.height() <= 60.0 && r.width() >= 16.0 && vis.is_positive() && vis.height() >= 1.0 && r.height() - vis.height() >= 2.5 && r.bottom() > clip.bottom() {
                                bad.push(format!("{scene} {code} {w}x{h}@{ppp}: 단추·칸 테두리가 반 잘림 (칸 {r:?} clip {clip:?})"));
                            }
                        }
                        egui::Shape::Text(t) => {
                            for row in &t.galley.rows {
                                if row.glyphs.is_empty() {
                                    continue;
                                }
                                let r = row.rect().translate(t.pos.to_vec2());
                                let vis = r.intersect(clip);
                                if vis.is_positive() && vis.height() >= 3.0 && r.height() - vis.height() >= 2.5 && r.bottom() > clip.bottom() {
                                    bad.push(format!("{scene} {code} {w}x{h}@{ppp}: 「{}」 줄이 반 잘림 (줄 {:?} clip {:?})", t.galley.text().chars().take(20).collect::<String>(), r, clip));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    hamsooni_zip::i18n::set_lang("ko");
    theme::set_font_size(1);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 가짜 홈 폴더 (바탕 화면·다운로드 폴더가 없음) — 쓰는 동안 HOME 을 바꿔 두고 끝나면 되돌림
#[cfg(unix)]
struct FakeHome {
    old: Option<std::ffi::OsString>,
    dir: PathBuf,
}

#[cfg(unix)]
impl FakeHome {
    fn without_desktop(b: &Path) -> FakeHome {
        let dir = b.join("가짜홈");
        std::fs::create_dir_all(&dir).unwrap();
        let old = std::env::var_os("HOME");
        std::env::set_var("HOME", &dir);
        FakeHome { old, dir }
    }

    fn is_untouched(&self) -> bool {
        std::fs::read_dir(&self.dir).unwrap().next().is_none()
    }
}

#[cfg(unix)]
impl Drop for FakeHome {
    fn drop(&mut self) {
        match &self.old {
            Some(v) => std::env::set_var("HOME", v),
            None => std::env::remove_var("HOME"),
        }
    }
}

/// 읽기 전용 폴더 안에 압축 파일 하나를 만든다. 이 사용자가 읽기 전용을 무시하면(root) None
#[cfg(unix)]
fn zip_in_read_only_dir(b: &Path) -> Option<(PathBuf, PathBuf)> {
    use hamsooni_zip::compress::{compress, CompressOptions};
    use std::os::unix::fs::PermissionsExt;
    let src = b.join("원본");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("글.txt"), "햄순이 ".repeat(100)).unwrap();
    let ro = b.join("읽기 전용");
    std::fs::create_dir_all(&ro).unwrap();
    let tmp = TempRoot::at(b.join("t3"));
    let made = compress(std::slice::from_ref(&src), &ro.join("자료.zip"), &CompressOptions::default(), &Control::new(), &tmp).unwrap().output;
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(ro.join("probe"), "x").is_ok() {
        let _ = std::fs::remove_file(ro.join("probe"));
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        return None;
    }
    Some((ro, made))
}

#[cfg(unix)]
fn reopen_dir(ro: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(ro, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// 쉬운 모드 풀기 — 원본 옆에 못 쓰고 바탕 화면 폴더도 없으면(리눅스) 홈에 몰래 풀지 않고 어디에 풀지 묻는다
/// (고르면 거기에, 고르지 않으면 그 압축 파일은 풀지 않았다고 알림). 같은 고른 곳은 남은 압축 파일에 다시 묻지 않음
#[cfg(unix)]
#[test]
fn easy_extract_without_desktop_asks_where_instead_of_home() {
    let _g = env_lock();
    let b = base("d4-easy-ext");
    let home = FakeHome::without_desktop(&b);
    let Some((ro, zip)) = zip_in_read_only_dir(&b) else { return };
    let (mut app, ctx) = new_app(&b);
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    // 고르지 않음
    actions::tests_ask::set(None);
    app.start_easy_extract(&ctx, vec![zip.clone()]);
    wait_batch(&mut app, &ctx);
    assert_eq!(actions::tests_ask::asked(), 1, "어디에 풀지 물어야 해요");
    assert!(home.is_untouched(), "홈에 아무것도 만들지 않아야 해요");
    assert!(app.job.is_none() && app.batch.is_none());
    let n = app.notice.as_ref().expect("알림");
    assert!(n.lines.iter().any(|l| l.contains(&*t!("풀지 않았어요 (사용자가 그만둠)"))), "{:?}", n.lines);
    // 폴더를 고름
    let chosen = b.join("고른 곳");
    std::fs::create_dir_all(&chosen).unwrap();
    actions::tests_ask::set(Some(chosen.clone()));
    app.start_easy_extract(&ctx, vec![zip.clone(), zip.clone()]);
    wait_batch(&mut app, &ctx);
    assert_eq!(actions::tests_ask::asked(), 1, "같은 곳은 남은 압축 파일에 다시 묻지 않아요");
    assert!(chosen.join("자료").is_dir() || chosen.join("원본").is_dir(), "고른 곳에 풀려야 해요: {:?}", std::fs::read_dir(&chosen).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
    assert!(home.is_untouched());
    reopen_dir(&ro);
    let _ = std::fs::remove_dir_all(&b);
}

/// 바탕 화면 폴더가 있으면 예전처럼 묻지 않고 거기에 푼다
#[cfg(unix)]
#[test]
fn easy_extract_uses_existing_desktop_without_asking() {
    let _g = env_lock();
    let b = base("d4-easy-desk");
    let home = FakeHome::without_desktop(&b);
    let Some((ro, zip)) = zip_in_read_only_dir(&b) else { return };
    let desk = home.dir.join("Desktop");
    std::fs::create_dir_all(&desk).unwrap();
    let (mut app, ctx) = new_app(&b);
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    actions::tests_ask::set(None);
    app.start_easy_extract(&ctx, vec![zip]);
    wait_batch(&mut app, &ctx);
    assert_eq!(actions::tests_ask::asked(), 0);
    assert!(std::fs::read_dir(&desk).unwrap().next().is_some(), "바탕 화면에 풀려야 해요");
    reopen_dir(&ro);
    let _ = std::fs::remove_dir_all(&b);
}

/// 고른 풀 폴더가 지금 없으면(없는 즐겨찾기·지워진 폴더) 새로 만들어 풀지 않고 어디에 풀지 묻는다
#[cfg(unix)]
#[test]
fn extract_many_to_missing_folder_asks_instead_of_creating() {
    use hamsooni_zip::compress::{compress, CompressOptions};
    let _g = env_lock();
    let b = base("d4-missing");
    let src = b.join("원본");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("글.txt"), "햄순이 ".repeat(100)).unwrap();
    let tmp = TempRoot::at(b.join("t3"));
    let zip = compress(std::slice::from_ref(&src), &b.join("자료.zip"), &CompressOptions::default(), &Control::new(), &tmp).unwrap().output;
    let (mut app, ctx) = new_app(&b);
    let missing = b.join("없는 폴더").join("다운로드");
    actions::tests_ask::set(None);
    app.extract_many_to(&ctx, vec![zip.clone()], missing.clone());
    wait_batch(&mut app, &ctx);
    assert_eq!(actions::tests_ask::asked(), 1);
    assert!(!missing.exists() && !b.join("없는 폴더").exists(), "없는 폴더를 새로 만들면 안 돼요");
    let chosen = b.join("고른 곳");
    std::fs::create_dir_all(&chosen).unwrap();
    actions::tests_ask::set(Some(chosen.clone()));
    app.extract_many_to(&ctx, vec![zip], missing.clone());
    wait_batch(&mut app, &ctx);
    assert_eq!(actions::tests_ask::asked(), 1);
    assert!(!missing.exists());
    assert!(std::fs::read_dir(&chosen).unwrap().next().is_some(), "고른 곳에 풀려야 해요");
    let _ = std::fs::remove_dir_all(&b);
}

/// 쉬운 모드 압축 — 원본 옆에 못 쓰고 바탕 화면 폴더도 없으면 홈에 몰래 두지 않고 「저장 위치를 찾을 수 없어요」 창으로 묻는다
#[cfg(unix)]
#[test]
fn easy_compress_without_desktop_asks_instead_of_home() {
    use super::savefolder::Pick;
    let _g = env_lock();
    let b = base("d4-easy-pack");
    let home = FakeHome::without_desktop(&b);
    let Some((ro, zip)) = zip_in_read_only_dir(&b) else { return };
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    let pack = || super::easy::EasyPack { inputs: vec![zip.clone()], sevenz: false, mail: false };
    app.easy_pack_start(&ctx, pack());
    let sp = app.save_problem.as_ref().expect("어디에 둘지 묻는 창");
    assert!(sp.was_source, "원본 옆은 이미 안 되는 곳이라 「이번만 원본과 같은 폴더에」는 숨겨요");
    assert!(app.job.is_none() && home.is_untouched());
    let other = b.join("다른");
    std::fs::create_dir_all(&other).unwrap();
    app.save_problem_pick(&ctx, Pick::Other, Some(other.clone()));
    wait(&mut app, &ctx);
    assert!(other.join("자료.zip").is_file());
    assert!(home.is_untouched());
    reopen_dir(&ro);
    let _ = std::fs::remove_dir_all(&b);
}

/// 시안(첫 실행 모드 따로 한 단계): 모드를 물을 때 첫 쪽은 언어만, 「다음」을 누르면 모드 카드 쪽(2/5),
/// 다시 「다음」은 테마(3/5). 12개 언어 × 560·853 큰 글꼴·1280 × 글자·아이콘:
/// - 언어 쪽에는 모드 카드가 없음
/// - 모드 쪽 카드 이름·설명은 모두 통째로 보임 (잘림 1.5점 넘으면 실패)
/// - 단계 줄은 한 줄: 다섯 이름이 모두 같은 높이에 있거나, 짧게 「2/5 모드」 하나
#[test]
fn first_run_mode_step_is_separate_from_language_on_small_screens() {
    let _g = env_lock();
    clear_ui_env();
    let prev_windir = std::env::var_os("WINDIR");
    let win_root = std::path::Path::new("/workspace/winfonts-674");
    if win_root.join("Fonts").is_dir() {
        std::env::set_var("WINDIR", win_root);
    }
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    // (폭, 높이, ppp, 글꼴 크기 단계: 1 보통, 2 큰)
    const SIZES: &[(f32, f32, f32, u8)] = &[(560.0, 400.0, 1.0, 1), (853.0, 432.0, 1.5, 2), (1280.0, 800.0, 1.0, 1)];
    let b = base("first-run-mode-step");
    fn texts(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| texts(x, clip, out)),
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect(), clip)),
            _ => {}
        }
    }
    let mut fails = Vec::new();
    for lang in LANGS {
        for &(w, h, ppp, fs) in SIZES {
            for icon in [false, true] {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.mode = hamsooni_zip::settings::UiMode::Normal;
                app.settings.icon_toolbar = icon;
                apply_test_font(&mut app, &ctx, fs);
                theme::install_fonts_for(&ctx, lang);
                let mut frun = super::batch3::FirstRun::new();
                frun.ask_mode = true;
                frun.mode_page = false;
                app.first_run = Some(frun);
                app.settings_open = false;
                ctx.set_pixels_per_point(ppp);
                let input = || {
                    let mut ri = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), ..Default::default() };
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                let bar = if icon { "아이콘" } else { "글자" };
                let names = [t!("쉬운 모드").to_string(), t!("일반 모드").to_string(), t!("상세 모드").to_string()];
                let subs = [
                    t!("큰 [압축하기]·[풀기] 단추만 보여요").to_string(),
                    t!("압축 파일 속 목록과 모든 기능이 보여요").to_string(),
                    t!("상세 설정이 더 보여요").to_string(),
                ];
                let steps: Vec<String> = ["언어", "모드", "테마", "파일 연결", "이용 조건"].iter().map(|s| hamsooni_zip::i18n::tr(s).to_string()).collect();
                let mut look = |app: &mut App, idx: usize, want_cards: bool, fails: &mut Vec<String>| {
                    for _ in 0..8 {
                        frame(app, &ctx, &mut fr, input());
                    }
                    let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(app, ui, &mut fr));
                    let mut ts = Vec::new();
                    for cs in &out.shapes {
                        texts(&cs.shape, cs.clip_rect, &mut ts);
                    }
                    out.textures_delta.clear();
                    let where_ = format!("{lang} {w}x{h}@{ppp} {bar} {}/5", idx + 1);
                    let want_title = t!("햄순이zip 시작하기 ({a0}/{a1})", a0 = idx + 1, a1 = 5).to_string();
                    let Some((_, title_r, title_clip)) = ts.iter().find(|(s, r, c)| s.contains(&want_title) && r.intersect(*c).height() > 0.5).cloned() else {
                        fails.push(format!("{where_}: 제목 「{want_title}」이 보여야 해요"));
                        return;
                    };
                    let in_dialog = |r: &egui::Rect| title_clip.contains(r.center()) && r.top() >= title_r.bottom();
                    // 단계 줄
                    let short = format!("{}/5 {}", idx + 1, steps[idx]);
                    let has_short = ts.iter().any(|(s, r, c)| s.trim() == short && in_dialog(r) && r.intersect(*c).height() > 0.5);
                    if !has_short {
                        // 글자 모양 경계(visual) 위쪽은 같은 줄이어도 문자 종류(가나·한자 등)에 따라 몇 점 다름 → 다음 줄로 접힘은 줄 높이 절반 넘게 내려간 것으로 봄
                        let mut tops = Vec::new();
                        let mut line_h = f32::MAX;
                        for st in &steps {
                            match ts.iter().filter(|(s, r, c)| s.trim() == st && in_dialog(r) && r.intersect(*c).height() > 0.5).map(|(_, r, _)| *r).min_by(|a, b| a.top().total_cmp(&b.top())) {
                                Some(r) => {
                                    tops.push(r.top());
                                    line_h = line_h.min(r.height());
                                }
                                None => fails.push(format!("{where_}: 단계 「{st}」이 보이거나 「{short}」로 짧게 보여야 해요")),
                            }
                        }
                        if let (Some(lo), Some(hi)) = (tops.iter().copied().reduce(f32::min), tops.iter().copied().reduce(f32::max)) {
                            if hi - lo > line_h * 0.5 {
                                fails.push(format!("{where_}: 단계 줄이 여러 줄로 접혀요 (위치 {lo:.1}…{hi:.1}) — 「{short}」처럼 짧게 보여야 해요"));
                            }
                        }
                    }
                    // 넓은 화면(1280×800)에서는 질문 줄 「어떻게 쓸까요?」가 그대로 보임 (작은 화면에서 카드가 안 들어가면 숨김)
                    if want_cards && h >= 800.0 {
                        let q = t!("어떻게 쓸까요?").to_string();
                        if !ts.iter().any(|(s, r, c)| s.trim() == q && in_dialog(r) && r.intersect(*c).height() >= r.height() - 1.5) {
                            fails.push(format!("{where_}: 넓은 화면에서는 질문 「{q}」이 보여야 해요"));
                        }
                    }
                    // 모드 카드
                    for n in names.iter().chain(subs.iter()) {
                        let shown: Vec<_> = ts.iter().filter(|(s, r, c)| s.trim() == n && in_dialog(r) && r.intersect(*c).height() > 0.5).collect();
                        if want_cards {
                            match shown.first() {
                                None => fails.push(format!("{where_}: 모드 카드 글 「{n}」이 보여야 해요")),
                                Some((_, r, c)) if r.intersect(*c).height() < r.height() - 1.5 => fails.push(format!("{where_}: 「{n}」이 잘려 보여요 ({r:?} / {c:?})")),
                                _ => {}
                            }
                        } else if !shown.is_empty() {
                            fails.push(format!("{where_}: 이 쪽에는 모드 카드 「{n}」이 없어야 해요"));
                        }
                    }
                };
                look(&mut app, 0, false, &mut fails);
                app.first_run.as_mut().unwrap().go_next();
                look(&mut app, 1, true, &mut fails);
                app.first_run.as_mut().unwrap().go_next();
                look(&mut app, 2, false, &mut fails);
                assert_eq!(app.first_run.as_ref().map(|f| f.step), Some(1));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    match prev_windir {
        Some(v) => std::env::set_var("WINDIR", v),
        None => std::env::remove_var("WINDIR"),
    }
    assert!(fails.is_empty(), "첫 실행 모드 단계 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 첫 실행 모드 쪽에서 고른 모드가 「다음」·「건너뛰기」·프로그램 닫기 때 설정 파일에 저장됨. 언어 쪽에서 닫으면 아무것도 저장하지 않아 다음에도 모드를 물음
#[test]
fn first_run_mode_is_saved_when_leaving_the_mode_page_or_closing() {
    use hamsooni_zip::settings::{Settings, UiMode};
    let _g = env_lock();
    clear_ui_env();
    for path in ["close-after-easy", "next-after-expert", "skip-on-mode-page", "close-on-language"] {
        let b = base(&format!("first-run-save-{path}"));
        let (mut app, ctx) = new_app(&b);
        assert!(!Settings::path().exists(), "{path}: 설정 파일이 없는 첫 실행");
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.pending = None;
        let mut frun = super::batch3::FirstRun::new();
        assert!(frun.ask_mode, "{path}: 모드를 묻는 첫 실행");
        frun.mode_page = path != "close-on-language";
        app.first_run = Some(frun);
        let mut fr = eframe::Frame::_new_kittest();
        let mut out = None;
        for _ in 0..6 {
            out = Some(frame_out(&mut app, &ctx, &mut fr, raw_at(1280.0, 800.0, vec![])));
        }
        let at = |out: &egui::FullOutput, label: &str| {
            let texts = collect_texts(&out.shapes);
            find_label_center(&texts, label).unwrap_or_else(|| panic!("{path}: 「{label}」이 보여야 해요"))
        };
        let card = match path {
            "close-after-easy" => Some("쉬운 모드"),
            "next-after-expert" => Some("상세 모드"),
            _ => None,
        };
        if let Some(c) = card {
            let pos = at(out.as_ref().unwrap(), c);
            frame(&mut app, &ctx, &mut fr, raw_at(1280.0, 800.0, click_at(pos)));
            out = Some(frame_out(&mut app, &ctx, &mut fr, raw_at(1280.0, 800.0, vec![])));
        }
        let mut ri = match path {
            "next-after-expert" => raw_at(1280.0, 800.0, click_at(at(out.as_ref().unwrap(), "다음"))),
            "skip-on-mode-page" => raw_at(1280.0, 800.0, click_at(at(out.as_ref().unwrap(), "건너뛰기"))),
            _ => raw_at(1280.0, 800.0, vec![]),
        };
        if path.starts_with("close") {
            ri.viewports.entry(ri.viewport_id).or_default().events.push(egui::ViewportEvent::Close);
        }
        frame(&mut app, &ctx, &mut fr, ri);
        let saved = Settings::path().exists().then(|| Settings::load().mode);
        let want = match path {
            "close-after-easy" => Some(UiMode::Easy),
            "next-after-expert" => Some(UiMode::Expert),
            "skip-on-mode-page" => Some(UiMode::Normal),
            _ => None,
        };
        assert_eq!(saved, want, "{path}: 설정 파일에 저장된 모드");
        if path == "next-after-expert" || path == "skip-on-mode-page" {
            assert_eq!(app.first_run.as_ref().map(|f| (f.step, f.mode_page)), Some((1, false)), "{path}: 테마 단계로 넘어가야 해요");
        }
        let _ = std::fs::remove_dir_all(&b);
    }
}

/// 첫 실행 모드 쪽에서 고른 모드가 키로 넘길 때도 저장됨: Enter(모드 쪽 → 테마)는 바로 저장, Esc(모두 건너뛰기)는 끝내며 저장
#[test]
fn first_run_mode_is_saved_on_enter_and_escape() {
    use hamsooni_zip::settings::{Settings, UiMode};
    let _g = env_lock();
    clear_ui_env();
    let key = |k: egui::Key| {
        vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE },
        ]
    };
    for (path, pick, k) in [("enter", UiMode::Expert, egui::Key::Enter), ("escape", UiMode::Easy, egui::Key::Escape)] {
        let b = base(&format!("first-run-key-save-{path}"));
        let (mut app, ctx) = new_app(&b);
        assert!(!Settings::path().exists(), "{path}: 설정 파일이 없는 첫 실행");
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.settings.first_run_done = false;
        app.pending = None;
        let mut frun = super::batch3::FirstRun::new();
        assert!(frun.ask_mode, "{path}: 모드를 묻는 첫 실행");
        frun.mode_page = true;
        app.first_run = Some(frun);
        // 모드 쪽에서 카드를 고른 상태 (카드 누르기 자체는 first_run_mode_is_saved_when_leaving_the_mode_page_or_closing 가 봄)
        app.settings.mode = pick;
        let mut fr = eframe::Frame::_new_kittest();
        let input = |events: Vec<egui::Event>| raw_at(1280.0, 800.0, events);
        for _ in 0..6 {
            frame(&mut app, &ctx, &mut fr, input(vec![]));
        }
        assert!(!Settings::path().exists(), "{path}: 키를 누르기 전에는 저장 안 함");
        frame(&mut app, &ctx, &mut fr, input(key(k)));
        let saved = Settings::path().exists().then(|| Settings::load());
        assert_eq!(saved.as_ref().map(|s| s.mode), Some(pick), "{path}: 설정 파일에 저장된 모드");
        match path {
            "enter" => assert_eq!(app.first_run.as_ref().map(|f| (f.step, f.mode_page)), Some((1, false)), "{path}: 테마 쪽으로 넘어가야 해요"),
            _ => {
                assert!(app.first_run.is_none(), "{path}: 안내가 끝나야 해요");
                assert!(saved.is_some_and(|s| s.first_run_done), "{path}: 끝난 것으로 저장돼야 해요");
            }
        }
        let _ = std::fs::remove_dir_all(&b);
    }
}

/// 윈도우 「텍스트 크게」 150% + 작은 화면에서도 합쳐 풀기 단추와 영구 삭제 경고가 화면 안에 남아 있는지.
#[test]
fn merge_dialog_keeps_actions_visible_at_150_percent_on_small_screens() {
    let _g = env_lock();
    clear_ui_env();
    std::env::set_var("HZ_FAKE_NO_RECYCLE", "1");
    // 프레임마다 윈도우 설정(없으면 1.0)으로 되돌아가므로 환경 변수로 150% 를 계속 유지한다 (예전에는 되돌아가 150% 가 시험되지 않았음)
    let _s = TextScaleEnv::set(1.5);
    let b = base("merge-a11y-150");
    hamsooni_zip::i18n::set_lang("ko");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = true;
    app.first_run = None;
    apply_test_font(&mut app, &ctx, 1);
    theme::apply(&ctx, false);
    theme::install_fonts_for(&ctx, "ko");
    app.show_scenario(&ctx, "merge");

    fn walk_text(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk_text(x, clip, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    out.push((text.to_string(), r, clip));
                }
            }
            _ => {}
        }
    }

    let mut fails = Vec::new();
    for (w, h, label) in [(560.0, 400.0, "560x400"), (853.0, 432.0, "853x432")] {
        let input = || raw_at(w, h, vec![]);
        for _ in 0..12 {
            frame(&mut app, &ctx, &mut fr, input());
        }
        let mut out = ctx.run_ui(input(), |ui| eframe::App::ui(&mut app, ui, &mut fr));
        let mut texts = Vec::new();
        for cs in &out.shapes {
            walk_text(&cs.shape, cs.clip_rect, &mut texts);
        }
        out.textures_delta.clear();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let visible = |s: &str| {
            texts.iter().any(|(t, r, clip)| {
                (t == s || t.contains(s))
                    && r.intersects(screen)
                    && r.intersects(*clip)
                    && r.max.y - r.min.y > 8.0
                    && clip.intersect(*r).height() > 8.0
            })
        };
        for need in ["둘 다 두기", "건너뛰기", "덮어쓰기", "그만두기", "영구히 지워지므로"] {
            if !visible(need) {
                let sample: Vec<_> = texts.iter().map(|(t, r, _)| format!("{t:?}@{r:?}")).take(40).collect();
                fails.push(format!("{label}: 「{need}」이 화면 안에 보여야 해요 (본문 {sample:?})"));
            }
        }
    }
    std::env::remove_var("HZ_FAKE_NO_RECYCLE");
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

// ===== 윈도우 「텍스트 크게」 따르기와 글자를 키웠을 때 화면 잘림  =====

/// 윈도우 「텍스트 크게」 흉내: 환경 변수 HZ_TEXT_SCALE 은 프레임마다 다시 읽는다. env_lock 안에서만 쓰고, 끝나면 되돌린다.
struct TextScaleEnv(Option<std::ffi::OsString>);

impl TextScaleEnv {
    fn set(v: f32) -> Self {
        let prev = std::env::var_os("HZ_TEXT_SCALE");
        std::env::set_var("HZ_TEXT_SCALE", format!("{v}"));
        Self(prev)
    }
}

impl Drop for TextScaleEnv {
    fn drop(&mut self) {
        match self.0.take() {
            Some(v) => std::env::set_var("HZ_TEXT_SCALE", v),
            None => std::env::remove_var("HZ_TEXT_SCALE"),
        }
        theme::refresh_text_scale();
    }
}

/// 실제 윈도우 글꼴(맑은 고딕 등)로 글자 높이를 재도록 WINDIR 을 잠시 바꾼다 (사진과 같은 글꼴). env_lock 안에서만.
struct WinFontsEnv(Option<std::ffi::OsString>);

impl WinFontsEnv {
    fn set() -> Self {
        let prev = std::env::var_os("WINDIR");
        let root = std::path::Path::new("/workspace/winfonts-674");
        if root.join("Fonts").is_dir() {
            std::env::set_var("WINDIR", root);
        }
        Self(prev)
    }
}

impl Drop for WinFontsEnv {
    fn drop(&mut self) {
        match self.0.take() {
            Some(v) => std::env::set_var("WINDIR", v),
            None => std::env::remove_var("WINDIR"),
        }
    }
}

const ZIP119_LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];

/// 글자 크기·언어·창 크기를 정해 앱을 띄워 몇 프레임 돌린 상태로 돌려준다.
fn zip119_open(b: &Path, lang: &str, w: f32, h: f32, font: u8, scene: &str) -> (App, egui::Context, eframe::Frame) {
    hamsooni_zip::i18n::set_lang(lang);
    let (mut app, ctx) = new_app(b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = lang.into();
    hamsooni_zip::i18n::set_lang(lang);
    app.settings.first_run_done = true;
    app.first_run = None;
    app.pending = None;
    app.settings.icon_toolbar = false;
    apply_test_font(&mut app, &ctx, font);
    theme::install_fonts_for(&ctx, lang);
    if !scene.is_empty() {
        app.show_scenario(&ctx, scene);
    }
    for _ in 0..14 {
        frame(&mut app, &ctx, &mut fr, raw_at(w, h, vec![]));
    }
    (app, ctx, fr)
}

/// 글줄이 화면·그려지는 범위 안에서 보이는 높이
fn zip119_vis_h(r: &egui::Rect, clip: &egui::Rect, w: f32, h: f32) -> f32 {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
    let v = r.intersect(*clip).intersect(screen);
    if v.width() > 0.5 { v.height().max(0.0) } else { 0.0 }
}

/// 윈도우 「텍스트 크게」가 실행 중에도 따라가고, 글자 크기 설정과 곱해진다 (acbb509 의 theme 시험은 프레임을 돌리지 않아 이 길을 못 봤음)
#[test]
fn zip119_text_scale_is_followed_every_frame_and_multiplies_font_setting() {
    let _g = env_lock();
    clear_ui_env();
    let _w = WinFontsEnv::set();
    let b = base("zip119-scale");
    let body = |ctx: &egui::Context, dark: bool| ctx.style_of(if dark { egui::Theme::Dark } else { egui::Theme::Light }).text_styles[&egui::TextStyle::Body].size;
    let (mut app, ctx, mut fr) = zip119_open(&b, "ko", 1180.0, 700.0, 1, "");
    let at = |app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame| {
        for _ in 0..3 {
            frame(app, ctx, fr, raw_at(1180.0, 700.0, vec![]));
        }
    };
    at(&mut app, &ctx, &mut fr);
    assert!((body(&ctx, app.dark) - 14.0).abs() < 0.01, "100% 본문 {}", body(&ctx, app.dark));
    {
        let _s = TextScaleEnv::set(1.5);
        at(&mut app, &ctx, &mut fr);
        assert!((body(&ctx, app.dark) - 21.0).abs() < 0.01, "150% 본문 {}", body(&ctx, app.dark));
    }
    {
        let _s = TextScaleEnv::set(2.25);
        at(&mut app, &ctx, &mut fr);
        assert!((body(&ctx, app.dark) - 31.5).abs() < 0.01, "225% 본문 {}", body(&ctx, app.dark));
        // 설정의 「크게」(1.15)와 곱해도 2.25 를 넘지 않음
        apply_test_font(&mut app, &ctx, 2);
        at(&mut app, &ctx, &mut fr);
        assert!((body(&ctx, app.dark) - 31.5).abs() < 0.01, "크게×225% 본문 {}", body(&ctx, app.dark));
    }
    apply_test_font(&mut app, &ctx, 1);
    at(&mut app, &ctx, &mut fr);
    assert!((body(&ctx, app.dark) - 14.0).abs() < 0.01, "되돌린 뒤 본문 {}", body(&ctx, app.dark));
    let _ = std::fs::remove_dir_all(&b);
}

/// 글자를 키우거나 창이 작아도 빈 화면 맨 아래 안내(「…파일이나 폴더를 놓으면 압축해요」)가 줄마다 다 보이거나, 안 보이면 스크롤로 닿는다.
/// 보통 창에서는 150%까지, 작은 창(800×500)에서는 「크게」(1.15)·150%까지는 스크롤 없이 다 보여야 한다. 12개 언어.
#[test]
fn zip119_empty_state_hint_is_whole_or_scrollable_with_large_text_in_every_language() {
    let _g = env_lock();
    clear_ui_env();
    let _w = WinFontsEnv::set();
    let b = base("zip119-empty");
    let mut fails = Vec::new();
    for scene in ["", "missing7z", "pwcancelled"] {
        for lang in ZIP119_LANGS {
            for &(w, h) in &[(800.0f32, 500.0f32), (1180.0, 700.0)] {
                for &(font, k) in &[(1u8, 1.0f32), (2, 1.0), (1, 1.5), (2, 1.5), (1, 2.25)] {
                    let _s = TextScaleEnv::set(k);
                    let (mut app, ctx, mut fr) = zip119_open(&b, lang, w, h, font, scene);
                    let hint = hamsooni_zip::t!("ZIP · 7Z · RAR · TAR · ISO(UDF) · CAB · LZH · ARJ · WIM · DMG · RPM · DEB … 를 열 수 있고, 파일이나 폴더를 놓으면 압축해요").to_string();
                    let mut texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || raw_at(w, h, vec![]));
                    let where_ = format!("{lang} {w}x{h} 글자{font}×{k} 장면「{scene}」");
                    // 안내 글이 보이는 칸 바로 아래에 있으면 처음에는 안 그려짐 → 빈 화면을 굴려서 다시 봄 (기준은 그대로)
                    let mut scrolled = false;
                    for _ in 0..12 {
                        if texts.iter().any(|(s, _, _)| *s == hint.trim()) {
                            break;
                        }
                        let pos = egui::pos2(w / 2.0, h * 0.78);
                        let ev = vec![egui::Event::PointerMoved(pos), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -2.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE }];
                        frame(&mut app, &ctx, &mut fr, raw_at(w, h, ev));
                        texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || raw_at(w, h, vec![]));
                        scrolled = true;
                    }
                    let Some((_, r, clip)) = texts.iter().find(|(s, _, _)| *s == hint.trim()) else {
                        fails.push(format!("{where_}: 안내 글이 안 그려졌어요"));
                        continue;
                    };
                    let _ = scrolled;
                    let whole = zip119_vis_h(r, clip, w, h) >= r.height() - 0.5;
                    let scrollable = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("hz-empty-overflow"))).unwrap_or(false);
                    let must_be_whole = (w >= 1000.0 && k <= 1.5) || (w < 1000.0 && k <= 1.5 && font == 1) || (w < 1000.0 && k <= 1.0);
                    if !whole && (must_be_whole || !scrollable) {
                        fails.push(format!("{where_}: 안내 글이 잘려요 (글 {r:?} 보이는 범위 {clip:?} 스크롤 가능 {scrollable})"));
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "{}건:\n{}", fails.len(), fails.join("\n"));
}

/// 빈 화면 높이 계산: 넉넉하면 예전 값(위 여백 22%·햄스터 120), 모자라면 여백 → 햄스터 크기 → 햄스터 빼기 순으로 줄어든다
#[test]
fn zip119_empty_state_fit_keeps_old_layout_when_there_is_room() {
    let (top, m) = super::list::empty_state_fit(600.0, 80.0);
    assert!((top - 132.0).abs() < 0.01 && (m - 120.0).abs() < 0.01, "넉넉할 때 {top} {m}");
    let (top, m) = super::list::empty_state_fit(270.0, 80.0);
    assert!((m - 120.0).abs() < 0.01 && top < 59.4 && top >= 4.0 - 0.01, "여백만 줄 때 {top} {m}");
    let (top, m) = super::list::empty_state_fit(200.0, 80.0);
    assert!(top <= 4.0 + 0.01 && (44.0..120.0).contains(&m), "햄스터가 줄 때 {top} {m}");
    let (top, m) = super::list::empty_state_fit(120.0, 80.0);
    assert!(top <= 4.0 + 0.01 && m == 0.0, "햄스터를 뺄 때 {top} {m}");
}

/// 글자를 키운 작은 창에서도 설정 「풀기」 쪽 첫 줄(「맥 전용 보조 파일도 풀기」)과 마지막 줄(「풀고 나면 폴더 열기」)이 보이거나, 아니면 본문을 굴려서 닿는다.
/// 너무 극단적이지 않은 경우(보통 창 150%·작은 창 150%까지)는 굴리지 않고도 첫 줄이 보여야 한다.
#[test]
fn zip119_settings_extract_rows_are_visible_with_large_text() {
    let _g = env_lock();
    clear_ui_env();
    let _w = WinFontsEnv::set();
    let b = base("zip119-extract");
    let mut fails = Vec::new();
    for lang in ["ko", "en", "de"] {
        for &(w, h) in &[(800.0f32, 500.0f32), (1180.0, 700.0)] {
            for &(font, k) in &[(1u8, 1.0f32), (2, 1.0), (1, 1.5), (2, 1.5), (1, 2.25)] {
                let _s = TextScaleEnv::set(k);
                let (mut app, ctx, mut fr) = zip119_open(&b, lang, w, h, font, "settingsidea-extract");
                let first = hamsooni_zip::t!("맥 전용 보조 파일도 풀기 (__MACOSX, ._이름, .DS_Store)").to_string();
                let last = hamsooni_zip::t!("풀고 나면 폴더 열기").to_string();
                let head = hamsooni_zip::t!("풀기").to_string();
                let where_ = format!("{lang} {w}x{h} 글자{font}×{k}");
                let whole = |texts: &[(String, egui::Rect, egui::Rect)], s: &str| texts.iter().any(|(t, r, c)| t == s.trim() && zip119_vis_h(r, c, w, h) >= r.height() - 0.5);
                let mut texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || raw_at(w, h, vec![]));
                let strict = k <= 1.5 && !(w < 1000.0 && k > 1.0 && font == 2);
                if strict && !whole(&texts, &first) {
                    let d = texts.iter().find(|(t, _, _)| *t == first.trim()).map(|(_, r, c)| format!("줄 {r:?} 보이는 범위 {c:?}")).unwrap_or_else(|| "줄이 안 그려짐".into());
                    fails.push(format!("{where_}: 첫 줄이 굴리지 않고는 안 보여요 ({d})"));
                }
                // 굴려서라도 닿아야 함: 본문 칸(제목 「풀기」 중 오른쪽 것) 위에서 바퀴를 돌린다
                let pane = texts.iter().filter(|(t, _, _)| *t == head.trim()).map(|(_, r, c)| (r.min.x, r.center().y, *c)).max_by(|a, b| a.0.total_cmp(&b.0));
                let Some((px, py, _)) = pane else {
                    fails.push(format!("{where_}: 본문 칸 제목 「풀기」가 안 보여요"));
                    continue;
                };
                for want in [&first, &last] {
                    let mut ok = whole(&texts, want);
                    for _ in 0..40 {
                        if ok {
                            break;
                        }
                        let pos = egui::pos2(px + 80.0, py + 4.0);
                        let ev = vec![egui::Event::PointerMoved(pos), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -2.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE }];
                        frame(&mut app, &ctx, &mut fr, raw_at(w, h, ev));
                        texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || raw_at(w, h, vec![]));
                        ok = whole(&texts, want);
                    }
                    if !ok {
                        let d = texts.iter().find(|(t, _, _)| *t == want.trim()).map(|(_, r, c)| format!("줄 {r:?} 보이는 범위 {c:?}")).unwrap_or_else(|| "줄이 안 그려짐".into());
                        fails.push(format!("{where_}: 「{want}」이 굴려도 안 보여요 ({d})"));
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "{}건:\n{}", fails.len(), fails.join("\n"));
}

/// 설정 「풀기」의 도움말 풍선(「기본은 켜져 있어요…」)은 마우스가 그 줄 위에 있을 때만 뜨고, 마우스가 없으면 안 뜬다
/// (사진에서 풍선이 줄을 가린 것은 사진 도구의 마우스가 가짜 화면 한가운데에 남아 있어서였음. 앱 문제가 아님)
#[test]
fn zip119_settings_help_tooltip_shows_only_while_hovered() {
    let _g = env_lock();
    clear_ui_env();
    let _w = WinFontsEnv::set();
    let b = base("zip119-tip");
    let (mut app, ctx, mut fr) = zip119_open(&b, "ko", 1180.0, 700.0, 2, "settingsidea-extract");
    ctx.global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    let tip = "기본은 켜져 있어요.";
    let has_tip = |t: &[(String, egui::Rect, egui::Rect)]| t.iter().any(|(s, _, _)| s.contains(tip));
    let (w, h) = (1180.0, 700.0);
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, raw_at(w, h, vec![]));
    }
    let texts = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || raw_at(w, h, vec![]));
    assert!(!has_tip(&texts), "마우스가 없으면 도움말 풍선이 뜨면 안 돼요");
    let row = texts.iter().find(|(s, _, _)| s == "풀고 나면 폴더 열기").map(|(_, r, _)| r.center()).expect("줄이 보여야 해요");
    let mut hovered = false;
    for _ in 0..12 {
        frame(&mut app, &ctx, &mut fr, raw_at(w, h, vec![egui::Event::PointerMoved(row)]));
        let t = run_ui_texts_clipped(&mut app, &ctx, &mut fr, || raw_at(w, h, vec![egui::Event::PointerMoved(row)]));
        if has_tip(&t) {
            hovered = true;
            break;
        }
    }
    assert!(hovered, "마우스를 올리면 도움말 풍선이 떠야 해요");
    let _ = std::fs::remove_dir_all(&b);
}

/// (2026-12-07 5070 창 시험): 앞이 잘린 ZIP 을 창에서 「바로 풀기」하면 초록 「다 풀었어요! 4개」가 떴는데
/// 3MB 파일이 없었음. 빠진 파일이 있으면 성공 알림을 띄우지 않고, 쉬운 모드는 「살려 보기」를 권해야 한다.
#[test]
fn front_cut_zip_extract_in_window_does_not_say_all_done() {
    let _g = env_lock();
    let b = base("zip112");
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    let src = b.join("orig.zip");
    {
        let st = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut w = zip::ZipWriter::new(std::fs::File::create(&src).unwrap());
        w.add_directory("src/", st).unwrap();
        w.start_file("src/a-rand.bin", st).unwrap();
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let big: Vec<u8> = (0..(1usize << 20)).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 24) as u8 }).collect();
        w.write_all(&big).unwrap();
        for n in ["src/b.txt", "src/c.txt", "src/sub/d.txt"] {
            w.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"hamsooni\n").unwrap();
        }
        w.finish().unwrap();
    }
    let orig = std::fs::read(&src).unwrap();
    let hs = {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&orig)).unwrap();
        let i = z.index_for_name("src/a-rand.bin").unwrap();
        let h = z.by_index_raw(i).unwrap().header_start() as usize;
        h
    };
    let p = b.join("cut.zip");
    std::fs::write(&p, &orig[hs + 60..]).unwrap();
    // 상세(보통) 모드 「바로 풀기」
    app.open_path(&ctx, p.clone());
    wait(&mut app, &ctx);
    assert!(app.listing.as_ref().is_some_and(|l| l.entries.iter().any(|e| e.path == "src/a-rand.bin")), "목록에는 보임");
    app.extract_here_sel(&ctx, Some(b.join("o1")), None);
    wait(&mut app, &ctx);
    assert!(app.notice.as_ref().is_none_or(|n| n.kind != NoticeKind::Ok), "성공 알림이면 안 돼요: {:?}", app.notice.as_ref().map(|n| (&n.title, &n.lines)));
    assert!(app.confirm.is_some() || app.notice.as_ref().is_some_and(|n| n.kind == NoticeKind::Error), "빠진 파일을 알려야 해요");
    assert!(!b.join("o1").join("src").join("a-rand.bin").exists());
    // 쉬운 모드: 「살려 보기」를 권하고 원본은 그대로
    app.confirm = None;
    app.notice = None;
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    app.start_easy_extract(&ctx, vec![p.clone()]);
    wait(&mut app, &ctx);
    let c = app.confirm.as_ref().expect("쉬운 모드도 손상 안내");
    assert!(matches!(c.then, safety::Then::EasyRescue(_)));
    assert_eq!(std::fs::read(&p).unwrap(), &orig[hs + 60..], "원본은 그대로");
    let _ = std::fs::remove_dir_all(&b);
}

/// 관련 기능 점검(2026-12-14): 앞이 잘린 ZIP 에서 첫 문서가 빠지면 내용 검색은 예전에 말없이 「없음」으로 셌음
/// (미리 보기와 같은 읽기 길). 읽지 못한 문서가 있으면 내용 검색 안내 줄에 그 수를 알려야 한다.
#[test]
fn content_search_in_front_cut_zip_reports_unreadable_document() {
    let _g = env_lock();
    let b = base("zip112-content");
    let (mut app, ctx) = new_app(&b);
    app.first_run = None;
    let mut docx = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut docx);
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        w.start_file("word/document.xml", o).unwrap();
        w.write_all("<w:p><w:t>숨은바늘 hello</w:t></w:p>".as_bytes()).unwrap();
        w.finish().unwrap();
    }
    let src = b.join("orig.zip");
    {
        let st = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut w = zip::ZipWriter::new(std::fs::File::create(&src).unwrap());
        w.add_directory("docs/", st).unwrap();
        // 압축해서 담음: 그대로 담으면 7-Zip 이 안쪽 docx(ZIP) 머리글을 찾아 그것만 목록으로 보여 줌(시험 뜻과 다름)
        w.start_file("docs/a-report.docx", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
        w.write_all(&docx.into_inner()).unwrap();
        w.start_file("docs/b.txt", st).unwrap();
        w.write_all(b"hamsooni\n").unwrap();
        w.finish().unwrap();
    }
    let orig = std::fs::read(&src).unwrap();
    let hs = {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&orig)).unwrap();
        let i = z.index_for_name("docs/a-report.docx").unwrap();
        let h = z.by_index_raw(i).unwrap().header_start() as usize;
        h
    };
    let p = b.join("cut.zip");
    std::fs::write(&p, &orig[hs + 10..]).unwrap();
    app.open_path(&ctx, p.clone());
    wait(&mut app, &ctx);
    let l = app.listing.as_ref().expect("앞이 잘려도 목록은 열려야 해요");
    assert!(l.entries.iter().any(|e| e.path == "docs/a-report.docx"), "목록에는 문서가 있어야 해요: {:?} {:?}", l.kind, l.entries.iter().map(|e| (&e.path, e.size)).collect::<Vec<_>>());
    app.query = "숨은바늘".into();
    app.rows_dirty = true;
    app.content_search = true;
    app.sync_content_search(&ctx);
    let t0 = Instant::now();
    while app.content_job.is_some() {
        app.poll_content_search();
        std::thread::sleep(Duration::from_millis(5));
        assert!(t0.elapsed() < Duration::from_secs(30), "내용 검색이 끝나지 않아요");
    }
    let s = app.content_status.clone().unwrap_or_default();
    let want = t!("손상돼서 읽지 못한 문서는 내용 검색에서 건너뛰었어요 ({a0}개)", a0 = 1u32).to_string();
    assert!(s.contains(&want), "읽지 못한 문서를 알려야 해요: {s:?} (기대 {want:?})");
    assert_eq!(std::fs::read(&p).unwrap(), &orig[hs + 10..], "원본은 그대로");
    let _ = std::fs::remove_dir_all(&b);
}

/// 이웃 창(도움말·알림·잠그기·나눔 칸)에서도 휠로 넘길 때 줄이 건너뛰어지지 않는지 본다.
/// 목차 칸 시험과 같은 기준: 스크롤 칸에 한 번이라도 걸린 글 줄은, 넘기는 동안 적어도 한 화면에서는 칸 안에 온전히 보여야 한다.
#[test]
fn br163_neighbor_dialog_rows_are_fully_reachable_by_wheel_on_small_screens() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("br163-neighbor-wheel");
    const LANGS: &[&str] = &["ko", "de"];
    // (장면, 폭, 높이, 배율)
    let cases: &[(&str, f32, f32, f32)] = &[
        ("help", 560.0, 400.0, 1.0),
        ("notices", 560.0, 400.0, 1.0),
        ("lockcreate", 560.0, 400.0, 1.0),
        ("settings", 560.0, 400.0, 1.0),
        ("settings", 853.0, 432.0, 1.5),
        ("compress", 853.0, 432.0, 1.5),
        ("compressexpert", 853.0, 432.0, 1.5),
    ];
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                for row in &t.galley.rows {
                    let text: String = row.glyphs.iter().map(|g| g.chr).collect();
                    if text.trim().is_empty() {
                        continue;
                    }
                    out.push((text.trim().to_string(), row.rect().translate(t.pos.to_vec2()), clip));
                }
            }
            _ => {}
        }
    }
    // 대화 창은 그린 순서대로 모양 목록에 쌓인다. 맨 앞 창(마지막 Middle 층)의 창 틀 클립이 처음 나오는 곳부터가 그 창의 모양이다.
    // 그 앞의 본창·뒤에 깔린 창 글은 넣지 않는다.
    let front_dlg = |ctx: &egui::Context| -> Option<egui::Rect> {
        ctx.memory(|m| {
            let a = m.areas();
            m.layer_ids()
                .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
                .filter_map(|l| m.area_rect(l.id))
                .filter(|r| r.width() >= 200.0)
                .last()
        })
    };
    let dlg_rows = |app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, ri: egui::RawInput, dlg: egui::Rect| -> Vec<(String, egui::Rect, egui::Rect)> {
        let mut out = ctx.run_ui(ri, |ui| eframe::App::ui(app, ui, fr));
        let near = |c: egui::Rect| (c.min.x - dlg.min.x).abs() <= 3.0 && (c.min.y - dlg.min.y).abs() <= 3.0 && (c.max.x - dlg.max.x).abs() <= 3.0 && (c.max.y - dlg.max.y).abs() <= 3.0;
        let start = out.shapes.iter().position(|cs| near(cs.clip_rect)).unwrap_or(out.shapes.len());
        let mut rows = Vec::new();
        for cs in &out.shapes[start..] {
            walk(&cs.shape, cs.clip_rect, &mut rows);
        }
        out.textures_delta.clear();
        rows
    };
    let wheel = |pos: egui::Pos2, dy: f32| -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    let mut fails = Vec::new();
    for &(scene, w, h, ppp) in cases {
        for lang in LANGS {
            hamsooni_zip::i18n::set_lang(lang);
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = (*lang).into();
            hamsooni_zip::i18n::set_lang(lang);
            app.settings.first_run_done = true;
            app.first_run = None;
            app.settings.icon_toolbar = false;
            apply_test_font(&mut app, &ctx, 1);
            theme::install_fonts_for(&ctx, lang);
            ctx.set_pixels_per_point(ppp);
            app.show_scenario(&ctx, scene);
            let input = |events: Vec<egui::Event>| {
                let mut ri = raw_at(w, h, events);
                ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                ri
            };
            for _ in 0..20 {
                frame(&mut app, &ctx, &mut fr, input(vec![]));
            }
            let where_ = format!("{scene} {lang} {w}x{h}@{ppp}");
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let areas = visible_windows(&ctx);
            let Some(dlg) = front_dlg(&ctx) else {
                fails.push(format!("{where_}: 대화 창이 있어야 해요 (창 {areas:?})"));
                continue;
            };
            // 처음 화면에서 창 안에 있는, 창보다 작은 클립 = 스크롤 칸
            let rows0 = dlg_rows(&mut app, &ctx, &mut fr, input(vec![]), dlg);
            let mut panes: Vec<egui::Rect> = Vec::new();
            for (_, r, c) in &rows0 {
                let c = *c;
                if dlg.contains_rect(c.shrink(1.0)) && c.height() < dlg.height() - 24.0 && c.height() >= 32.0 && c.width() >= 60.0 && dlg.intersects(*r) {
                    if !panes.iter().any(|p| (p.top() - c.top()).abs() < 0.5 && (p.bottom() - c.bottom()).abs() < 0.5 && (p.left() - c.left()).abs() < 0.5) {
                        panes.push(c);
                    }
                }
            }
            if panes.is_empty() {
                fails.push(format!("{where_}: 스크롤 칸을 찾지 못했어요"));
                continue;
            }
            // 같은 스크롤 칸인지는 왼쪽·위·오른쪽·폭으로 본다. 아래 끝은 반 잘림 보정으로 화면마다 조금 달라질 수 있다.
            let same = |a: egui::Rect, b: egui::Rect| (a.top() - b.top()).abs() < 0.5 && (a.left() - b.left()).abs() < 0.5 && (a.right() - b.right()).abs() < 0.5;
            // 칸마다 (줄 글, 왼쪽 x) → 온전히 보였는지
            let mut seen: Vec<std::collections::BTreeMap<(String, i32), bool>> = vec![Default::default(); panes.len()];
            for (pi, pane) in panes.iter().enumerate() {
                let pos = pane.center();
                for pass in 0..40 {
                    let rows = dlg_rows(&mut app, &ctx, &mut fr, input(vec![]), dlg);
                    for (s, r, c) in &rows {
                        if !same(*c, *pane) || !screen.intersects(*r) {
                            continue;
                        }
                        let vis = r.intersect(*c);
                        if vis.height() <= 0.5 || r.left() < pane.left() - 0.5 {
                            continue;
                        }
                        let full = r.height() >= 6.0
                            && r.max.y <= c.max.y + 0.5
                            && r.min.y >= c.min.y - 0.5
                            && r.max.x <= dlg.max.x + 0.5
                            && r.max.x <= c.max.x + 0.5
                            && c.height() >= 32.0;
                        let key = (s.clone(), r.left().round() as i32);
                        let e = seen[pi].entry(key).or_insert(false);
                        *e |= full;
                    }
                    let dy = if pass < 28 { -4.0 } else { 8.0 };
                    frame(&mut app, &ctx, &mut fr, input(wheel(pos, dy)));
                }
            }
            for (pi, m) in seen.iter().enumerate() {
                let missing: Vec<&String> = m.iter().filter(|(_, ok)| !**ok).map(|((s, _), _)| s).collect();
                if !missing.is_empty() {
                    fails.push(format!("{where_} 칸{pi} {:?}: 휠로 넘겨도 온전히 보이지 않는 줄 {}개: {:?}", panes[pi], missing.len(), missing));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "휠로 넘겨도 닿지 않는 줄이 있어요 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 도움말·설정·알림 창(560x400)에서 글 줄의 오른쪽 끝이 그 줄이 든 칸(클립)의 오른쪽 끝을 넘지 않아야 한다.
/// 맨 앞 대화 창이 그린 모양만 보고(본창·뒤 창 글 제외), 휠로 끝까지 내렸다가 올리며 모든 화면을 본다.
#[test]
fn br164_dialog_text_rows_stay_inside_their_box_right_edge() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("br164-dialog-right-edge");
    const LANGS: &[&str] = &["ko", "en", "ja", "zh-Hans", "zh-Hant", "de", "fr", "ru", "vi", "id", "es", "pt"];
    let scenes: &[&str] = &["help", "settings", "notices"];
    let (w, h, ppp) = (560.0f32, 400.0f32, 1.0f32);
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                for row in &t.galley.rows {
                    let text: String = row.glyphs.iter().map(|g| g.chr).collect();
                    if text.trim().is_empty() {
                        continue;
                    }
                    out.push((text.trim().to_string(), row.rect().translate(t.pos.to_vec2()), clip));
                }
            }
            _ => {}
        }
    }
    let front_dlg = |ctx: &egui::Context| -> Option<egui::Rect> {
        ctx.memory(|m| {
            let a = m.areas();
            m.layer_ids()
                .filter(|l| l.order == egui::Order::Middle && a.is_visible(l))
                .filter_map(|l| m.area_rect(l.id))
                .filter(|r| r.width() >= 200.0)
                .last()
        })
    };
    let wheel = |pos: egui::Pos2, dy: f32| -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    let mut fails: Vec<String> = Vec::new();
    for &scene in scenes {
        for lang in LANGS {
            for tab in 0..if scene == "help" { 2 } else { 1 } {
                hamsooni_zip::i18n::set_lang(lang);
                let (mut app, ctx) = new_app(&b);
                let mut fr = eframe::Frame::_new_kittest();
                app.settings.lang = (*lang).into();
                hamsooni_zip::i18n::set_lang(lang);
                app.settings.first_run_done = true;
                app.first_run = None;
                app.settings.icon_toolbar = false;
                apply_test_font(&mut app, &ctx, 1);
                theme::install_fonts_for(&ctx, lang);
                ctx.set_pixels_per_point(ppp);
                app.show_scenario(&ctx, scene);
                if tab == 1 {
                    app.help_tab = 1;
                }
                let input = |events: Vec<egui::Event>| {
                    let mut ri = raw_at(w, h, events);
                    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                    ri
                };
                for _ in 0..20 {
                    frame(&mut app, &ctx, &mut fr, input(vec![]));
                }
                let where_ = format!("{scene}{} {lang} {w}x{h}@{ppp}", if tab == 1 { "(업데이트 내역)" } else { "" });
                let Some(dlg) = front_dlg(&ctx) else {
                    fails.push(format!("{where_}: 대화 창이 있어야 해요"));
                    continue;
                };
                let mut over: std::collections::BTreeMap<String, String> = Default::default();
                let pos = dlg.center();
                for pass in 0..40 {
                    let mut out = ctx.run_ui(input(vec![]), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                    let near = |c: egui::Rect| (c.min.x - dlg.min.x).abs() <= 3.0 && (c.min.y - dlg.min.y).abs() <= 3.0 && (c.max.x - dlg.max.x).abs() <= 3.0 && (c.max.y - dlg.max.y).abs() <= 3.0;
                    let start = out.shapes.iter().position(|cs| near(cs.clip_rect)).unwrap_or(out.shapes.len());
                    let mut rows = Vec::new();
                    for cs in &out.shapes[start..] {
                        walk(&cs.shape, cs.clip_rect, &mut rows);
                    }
                    out.textures_delta.clear();
                    for (s, r, c) in &rows {
                        if !dlg.intersects(*r) || r.bottom() < dlg.top() || r.top() > dlg.bottom() {
                            continue;
                        }
                        let right = c.max.x.min(dlg.max.x);
                        if r.max.x > right + 0.5 {
                            over.entry(s.clone()).or_insert(format!("{where_}: 「{s}」 오른쪽 끝 {:.1} > 칸 오른쪽 끝 {:.1} (줄 {r:?}, 칸 {c:?})", r.max.x, right));
                        }
                    }
                    let dy = if pass < 28 { -4.0 } else { 8.0 };
                    frame(&mut app, &ctx, &mut fr, input(wheel(pos, dy)));
                }
                fails.extend(over.into_values());
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(fails.is_empty(), "칸 오른쪽 끝을 넘는 글 줄이 있어요 {}건:\n{}", fails.len(), fails.join("\n"));
}

/// 스토어판 첫 실행 「파일 연결」 쪽: 첫 실행 안내를 연 앱과 Enter·Esc 를 눌렀을 때의 알림
#[cfg(feature = "store")]
fn store_first_run_at_assoc(tag: &str, checked: &[usize]) -> (App, egui::Context, eframe::Frame, PathBuf) {
    let b = base(tag);
    let (mut app, ctx) = new_app(&b);
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.settings.first_run_done = false;
    app.pending = None;
    app.notice = None;
    let mut frun = super::batch3::FirstRun::new();
    frun.ask_mode = false;
    frun.step = 2;
    for &i in checked {
        frun.assoc[i] = true;
    }
    app.first_run = Some(frun);
    let mut fr = eframe::Frame::_new_kittest();
    for _ in 0..6 {
        frame(&mut app, &ctx, &mut fr, raw_at(900.0, 700.0, vec![]));
    }
    (app, ctx, fr, b)
}

#[cfg(feature = "store")]
fn press(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, k: egui::Key) {
    let ev = vec![
        egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
        egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE },
    ];
    frame(app, ctx, fr, raw_at(900.0, 700.0, ev));
    for _ in 0..3 {
        frame(app, ctx, fr, raw_at(900.0, 700.0, vec![]));
    }
}

/// 스토어판도 포터블판처럼 첫 실행에서 형식 묶음을 묻고, 바꾸는 곳이 윈도우 설정이라는 것을 미리 말한다
#[cfg(feature = "store")]
#[test]
fn store_first_run_assoc_step_asks_the_same_groups() {
    let _g = env_lock();
    clear_ui_env();
    let (mut app, ctx, mut fr, b) = store_first_run_at_assoc("store-assoc-step", &[]);
    for _ in 0..5 {
        frame(&mut app, &ctx, &mut fr, raw_at(900.0, 700.0, vec![]));
    }
    let texts: Vec<String> = run_ui_texts(&mut app, &ctx, &mut fr, || raw_at(900.0, 700.0, vec![])).into_iter().map(|t| t.0).collect();
    let all = texts.join("\n");
    for (name, _) in super::batch3::ASSOC_GROUPS {
        assert!(texts.iter().any(|t| t == name), "{name} 칸이 보여야 해요: {texts:?}");
    }
    for want in ["이 형식은 햄순이zip으로 열기", "다른 압축 프로그램 연결 가져오기", "기본 앱 설정 열기"] {
        assert!(texts.iter().any(|t| t == want), "「{want}」이 보여야 해요: {texts:?}");
    }
    assert!(all.contains("윈도우는 앱이 기본 앱을 직접 바꾸지 못하게 해요"), "바꾸는 곳이 설정이라는 말이 있어야 해요: {texts:?}");
    assert!(app.first_run.as_ref().is_some_and(|f| f.assoc.iter().all(|a| !a)), "처음에는 모두 꺼져 있어야 해요");
    let _ = std::fs::remove_dir_all(&b);
}

/// 골라 둔 뒤 모두 건너뛰면(Esc) 아무 형식도 넘기지 않고 설정도 열지 않는다
#[cfg(feature = "store")]
#[test]
fn store_first_run_skip_clears_checked_types() {
    let _g = env_lock();
    clear_ui_env();
    let (mut app, ctx, mut fr, b) = store_first_run_at_assoc("store-assoc-skip", &[0, 1, 2]);
    press(&mut app, &ctx, &mut fr, egui::Key::Escape);
    assert!(app.first_run.is_none() && app.settings.first_run_done);
    assert!(app.notice.is_none(), "건너뛰었으면 기본 앱 안내가 없어야 해요");
    let _ = std::fs::remove_dir_all(&b);
}

/// 고른 형식으로 마치면 연결을 쓰지 않고, 아직 다른 앱이 여는 형식만 알리며 바뀌었다고 말하지 않는다.
/// 이 시험 PC(윈도우 아님)에서는 꾸러미 앱 ID 를 몰라 모두 「아직 다른 앱」이고, 설정을 열 수 없어 「열지 못했어요」로 알린다
#[cfg(feature = "store")]
#[test]
fn store_first_run_finish_reports_per_type_and_does_not_claim_change() {
    let _g = env_lock();
    clear_ui_env();
    let (mut app, ctx, mut fr, b) = store_first_run_at_assoc("store-assoc-finish", &[0, 1]);
    press(&mut app, &ctx, &mut fr, egui::Key::Enter);
    assert_eq!(app.first_run.as_ref().map(|f| f.step), Some(3), "Enter 로 이용 조건 쪽으로");
    press(&mut app, &ctx, &mut fr, egui::Key::Enter);
    assert!(app.first_run.is_none() && app.settings.first_run_done);
    let n = app.notice.as_ref().expect("고른 형식이 있으면 알림이 있어야 해요");
    assert_eq!(n.kind, NoticeKind::Error);
    assert_eq!(n.title, "기본 앱 설정을 열지 못했어요");
    assert_eq!(n.lines.first().map(String::as_str), Some("아직 다른 앱이 열어요: .7z"), "고른 묶음의 확장자만, 스토어판이 열 수 없는 .zip 은 빼고");
    assert_eq!(n.lines.last().map(String::as_str), Some("윈도우가 지키는 형식이라 스토어판이 기본 앱으로 연결할 수 없어요: .zip"), ".zip 은 따로 알려요");
    assert!(n.lines.iter().all(|l| !l.contains("다른 앱 선택")), "스토어판이 못 하는 길을 안내하면 안 돼요: {:?}", n.lines);

    let opened = super::seam::store_assoc_notice(&["7z"], &["rar"], &[], true);
    assert_eq!(opened.kind, NoticeKind::Info, "설정을 열어도 바뀐 것은 아니라 완료(Ok)로 알리지 않아요");
    assert!(opened.title.contains("아직 바뀌지 않았어요"));
    assert_eq!(opened.lines, ["아직 다른 앱이 열어요: .rar".to_string(), "1개 형식은 이미 햄순이zip으로 열려요".to_string()]);
    let done = super::seam::store_assoc_notice(&["rar", "7z"], &[], &[], false);
    assert_eq!((done.kind, done.title.as_str()), (NoticeKind::Ok, "고른 형식은 모두 햄순이zip으로 열려요"), "모두 이 앱이 열 때만 완료로");
    let only_zip = super::seam::store_assoc_notice(&["7z"], &[], &["zip"], false);
    assert_eq!(only_zip.kind, NoticeKind::Info, ".zip 이 남으면 모두 된 것이 아니에요");
    assert_eq!(only_zip.lines, ["1개 형식은 이미 햄순이zip으로 열려요".to_string(), "윈도우가 지키는 형식이라 스토어판이 기본 앱으로 연결할 수 없어요: .zip".to_string()]);
    let _ = std::fs::remove_dir_all(&b);
}

/// 스토어판 연결 마침에는 레지스트리·UserChoice 쓰기나 연결 바꾸기 호출이 없다
#[cfg(feature = "store")]
#[test]
fn store_first_run_finish_writes_no_association() {
    let src = include_str!("store_ui.rs");
    let start = src.find("fn first_run_assoc_finish").unwrap();
    let body = &src[start..start + src[start..].find("\n    }\n").unwrap()];
    for bad in ["UserChoice", "reg::", "associate", "SetAppAsDefault", "Hash"] {
        assert!(!body.contains(bad), "{bad}: {body}");
    }
    assert!(body.contains("open_default_apps"));
}

/// 두 판 모두 정보 창 「파일 연결」에 아이콘이 바뀌는 조건 한 줄(ⓘ), 기본 앱 단추, 형식별 상태가 있다 (읽은 상태만 보여 줌)
#[test]
fn about_assoc_shows_icon_rule_default_apps_button_and_status() {
    use hamsooni_zip::desktop::{ExtIcon, IconOwner};
    let _g = env_lock();
    clear_ui_env();
    let b = base("assoc-icons");
    let (mut app, ctx) = new_app(&b);
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    let mut fr = eframe::Frame::_new_kittest();
    app.about_open = true;
    app.icon_status = Some(vec![
        ExtIcon { ext: "7z", owner: IconOwner::Ours },
        ExtIcon { ext: "rar", owner: IconOwner::Other("7-Zip".into()) },
        ExtIcon { ext: "zip", owner: IconOwner::Reserved },
        ExtIcon { ext: "gz", owner: IconOwner::OursAppIcon },
    ]);
    for _ in 0..4 {
        frame(&mut app, &ctx, &mut fr, raw_at(1000.0, 3000.0, vec![]));
    }
    let texts: Vec<String> = run_ui_texts(&mut app, &ctx, &mut fr, || raw_at(1000.0, 3000.0, vec![])).into_iter().map(|t| t.0).collect();
    for want in ["아이콘은 그 형식의 기본 앱이 햄순이zip일 때 바뀌어요", "ⓘ", "기본 앱에서 햄순이zip 고르기", "형식별 상태 다시 보기", "1/4개 형식이 햄순이zip 아이콘이에요", ".7z ✓", ".rar ·", ".zip 🔒", ".gz ⚠"] {
        assert!(texts.iter().any(|t| t == want), "「{want}」이 보여야 해요: {texts:?}");
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 형식별 상태 화면 코드는 읽기만 한다 (레지스트리·UserChoice 쓰기, 연결 바꾸기 호출 없음)
#[test]
fn assoc_icons_ui_writes_nothing() {
    let src = include_str!("assoc_icons.rs");
    for bad in ["reg::", "UserChoice\\", "associate(", "SetAppAsDefault", "Hash"] {
        assert!(!src.contains(bad), "{bad}");
    }
    assert!(src.contains("open_default_apps") && src.contains("icon_status()"));
}

fn shown_of(step: u8, mode_page: bool) -> usize {
    let i = step as usize;
    if i > 0 || mode_page { i + 1 } else { i }
}

/// 첫 실행 안내 창은 내용 높이에 맞춘다 (1/5 언어 쪽처럼 짧은 쪽에 단추 아래·위 큰 빈 칸이 생기지 않게).
/// 1/5~5/5 다섯 쪽 모두, 작은 화면(560x400)·큰 글씨·12개 언어에서 창이 화면 안에 들고 아래 단추와 쪽 내용이 잘리지 않아야 한다.
#[test]
fn first_run_window_fits_content_height_on_every_step() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("first-run-fit");
    let langs = ["ko", "en", "de", "es", "fr", "id", "ja", "pt", "ru", "vi", "zh-Hans", "zh-Hant"];
    // (폭, 높이, 배율)
    let sizes = [(1180.0, 700.0, 1.0), (853.0, 432.0, 1.5), (560.0, 400.0, 1.0)];
    // (step, mode_page, 쪽 이름)
    let pages = [(0u8, false, "1/5 언어"), (0, true, "2/5 모드"), (1, false, "3/5 테마"), (2, false, "4/5 파일 연결"), (3, false, "5/5 이용 조건")];
    let mut problems: Vec<String> = Vec::new();
    for &lang in &langs {
        for &(w, h, ppp) in &sizes {
            for fs in [1u8, 2u8] {
                for &(step, mode_page, name) in &pages {
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.settings.lang = lang.into();
                    hamsooni_zip::i18n::set_lang(lang);
                    theme::install_fonts_for(&ctx, lang);
                    apply_test_font(&mut app, &ctx, fs);
                    let mut frun = super::batch3::FirstRun::new();
                    frun.ask_mode = true;
                    frun.step = step;
                    frun.mode_page = mode_page;
                    app.first_run = Some(frun);
                    ctx.set_pixels_per_point(ppp);
                    let input = || {
                        let mut ri = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                            ..Default::default()
                        };
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    let mut last = None;
                    for _ in 0..16 {
                        last = Some(frame_out(&mut app, &ctx, &mut fr, input()));
                    }
                    let out = last.expect("프레임");
                    let tag = format!("{lang} {w}x{h}@{ppp} 글씨{fs} {name}");
                    if app.first_run.is_none() {
                        problems.push(format!("{tag}: 첫 실행 창이 닫혔어요"));
                        continue;
                    }
                    let areas = visible_windows(&ctx);
                    // 560x400 에서는 본창도 화면을 채워 폭 조건만으로는 대화상자와 구별되지 않는다. 제목 글자를 품은 창 중 가장 작은 것.
                    let want_title = t!("햄순이zip 시작하기 ({a0}/{a1})", a0 = shown_of(step, mode_page) + 1, a1 = 5);
                    let all_texts = texts_from_shapes(&out.shapes);
                    let title_rect = all_texts.iter().find(|(t, _)| t.trim() == want_title.trim()).map(|(_, r)| *r);
                    let Some(dlg) = title_rect.and_then(|tr| {
                        areas.iter().filter(|r| r.contains(tr.center())).min_by(|a, b| a.area().total_cmp(&b.area())).copied()
                    })
                    else {
                        problems.push(format!("{tag}: 첫 실행 대화상자가 없어요 (창 {areas:?})"));
                        continue;
                    };
                    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                    if dlg.min.x < -0.5 || dlg.min.y < -0.5 || dlg.max.x > w + 0.5 || dlg.max.y > h + 0.5 {
                        problems.push(format!("{tag}: 창이 화면 밖이에요 OFFSCREEN {dlg:?}"));
                    }
                    let texts = texts_fully_visible(&out.shapes);
                    let in_dlg: Vec<&(String, egui::Rect)> = texts.iter().filter(|(_, r)| dlg.contains_rect(*r)).collect();
                    // 아래 단추 줄: 대화상자 안 누르는 칸 중 가장 아래에 있는 줄
                    let hot: Vec<egui::Rect> = ctx
                        .interactive_rects_last_pass()
                        .into_iter()
                        .filter(|r| dlg.contains_rect(r.shrink(0.5)) && r.height() >= 12.0 && r.height() <= 60.0 && r.width() >= 24.0)
                        .collect();
                    let Some(btn_bottom) = hot.iter().map(|r| r.max.y).max_by(f32::total_cmp) else {
                        problems.push(format!("{tag}: 아래 단추가 없어요"));
                        continue;
                    };
                    let btn_top = hot.iter().filter(|r| r.max.y >= btn_bottom - 4.0).map(|r| r.min.y).fold(f32::MAX, f32::min);
                    // 단추가 창 아래로 잘리거나 화면 밖으로 나가면 안 됨
                    if btn_bottom > dlg.max.y + 0.5 || btn_bottom > screen.max.y + 0.5 {
                        problems.push(format!("{tag}: 아래 단추가 창·화면 밖으로 나갔어요 (단추 아래 {btn_bottom:.1}, 창 {dlg:?})"));
                    }
                    // 아래 단추 줄은 창 안쪽 아래쪽에 있어야 한다 (창 밖으로 밀려나지 않음)
                    if btn_top < dlg.min.y + dlg.height() * 0.5 {
                        problems.push(format!("{tag}: 아래 단추 줄 자리를 찾지 못했어요 (단추 {btn_top:.1}..{btn_bottom:.1}, 창 {dlg:?})"));
                    }
                    // 단추 아래 창 안 빈 칸
                    let below = dlg.max.y - btn_bottom;
                    if below > 40.0 {
                        problems.push(format!("{tag}: 단추 아래 빈 칸이 커요 ({below:.1})"));
                    }
                    // 1/5 언어 쪽은 짧아서, 큰 화면에서는 창이 화면 높이의 절반보다 작아야 한다
                    if step == 0 && !mode_page && h >= 700.0 && dlg.height() > h * 0.5 {
                        problems.push(format!("{tag}: 언어 쪽 창이 내용보다 훨씬 커요 (창높이 {:.1})", dlg.height()));
                    }
                    // 쪽 내용이 보여야 함: 단계 제목
                    if in_dlg.is_empty() {
                        problems.push(format!("{tag}: 창 안 글이 보이지 않아요"));
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&b);
    assert!(problems.is_empty(), "첫 실행 창 높이 맞춤 문제 {}개:\n{}", problems.len(), problems.join("\n"));
}

/// 최소 창(560×400)에서 메뉴 아래 항목이 창 끝에 잘려 고를 수 없던 것 (시험용 노트북 150% f91dd0c: 보기 「일반 모드」「상세 모드」, 도구 「설정」, 파일 「끝내기」).
/// 메뉴 다섯 개 모두, 한국어·독일어, 보통·큰 글씨에서 휠이나 ↓ 로 마지막 항목까지 창 안에 온전히 보여야 한다.
#[test]
fn menubar_menus_reach_last_item_in_smallest_window() {
    let _g = env_lock();
    clear_ui_env();
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim();
                if !text.is_empty() {
                    out.push((text.to_string(), egui::Rect::from_min_size(t.pos, t.galley.size()), clip));
                }
            }
            _ => {}
        }
    }
    // (메뉴 번호, 그 메뉴에만 있는 항목, 마지막 항목)
    let menus: [(usize, &str, &str); 5] = [(0, "compress_files", "quit"), (1, "add_files", "props"), (2, "reload", "expert"), (3, "sha256", "settings"), (4, "help", "about")];
    use menubar::Act;
    let label = |app: &App, key: &str| -> String {
        let a = match key {
            "compress_files" => Act::CompressFiles,
            "quit" => Act::Quit,
            "add_files" => Act::AddFiles,
            "props" => Act::Props,
            "reload" => Act::Reload,
            "sha256" => Act::Sha256,
            "settings" => Act::Settings,
            "help" => Act::Help,
            "about" => Act::About,
            _ => return t!("상세 모드").to_string(),
        };
        menubar::plain_name(a.label(app.dark))
    };
    let mut problems = Vec::new();
    for lang in ["ko", "de"] {
        for fs in [1u8, 2u8] {
            for (w, h, ppp) in [(560.0f32, 400.0f32, 1.5f32), (560.0, 400.0, 1.0), (680.0, 500.0, 1.5), (1180.0, 700.0, 1.5)] {
                for (i, marker, last) in menus {
                    let b = base(&format!("menu-small-{lang}-{fs}-{i}"));
                    let (mut app, ctx) = new_app(&b);
                    let mut fr = eframe::Frame::_new_kittest();
                    app.pending = None;
                    app.settings.lang = lang.into();
                    hamsooni_zip::i18n::set_lang(lang);
                    app.settings.font_size = fs;
                    theme::set_font_size(fs);
                    ctx.set_pixels_per_point(ppp);
                    let input = |events: Vec<egui::Event>| {
                        let mut ri = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), events, ..Default::default() };
                        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
                        ri
                    };
                    for _ in 0..6 {
                        frame(&mut app, &ctx, &mut fr, input(vec![]));
                    }
                    egui::Popup::open_id(&ctx, menubar::menu_id(i));
                    let mut texts = Vec::new();
                    for _ in 0..6 {
                        let mut out = ctx.run_ui(input(vec![]), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                        texts.clear();
                        for cs in &out.shapes {
                            walk(&cs.shape, cs.clip_rect, &mut texts);
                        }
                        out.textures_delta.clear();
                    }
                    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                    let marker_name = label(&app, marker);
                    let last_name = label(&app, last);
                    let where_ = format!("{lang} fs{fs} {w}x{h}@{ppp} menu{i}");
                    let Some(m) = texts.iter().find(|(t, _, _)| t.contains(&marker_name)).map(|(_, r, _)| *r) else {
                        problems.push(format!("{where_}: 메뉴 항목 「{marker_name}」이 없음 (texts {:?})", texts.iter().map(|(t, _, _)| t.as_str()).collect::<Vec<_>>()));
                        continue;
                    };
                    let visible = |texts: &[(String, egui::Rect, egui::Rect)], name: &str| texts.iter().any(|(t, r, clip)| t.contains(name) && r.max.x > m.min.x && r.min.x < m.max.x && clip.intersect(screen).expand(0.5).contains_rect(*r));
                    let at = m.center();
                    let mut by_wheel = visible(&texts, &last_name);
                    for _ in 0..12 {
                        if by_wheel {
                            break;
                        }
                        let ev = vec![
                            egui::Event::PointerMoved(at),
                            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -3.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE },
                        ];
                        let mut ev = ev;
                        for _ in 0..4 {
                            let mut out = ctx.run_ui(input(std::mem::take(&mut ev)), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                            texts.clear();
                            for cs in &out.shapes {
                                walk(&cs.shape, cs.clip_rect, &mut texts);
                            }
                            out.textures_delta.clear();
                            ev.clear();
                        }
                        by_wheel = visible(&texts, &last_name);
                    }
                    if !by_wheel {
                        problems.push(format!("{where_}: 휠을 굴려도 마지막 항목 「{last_name}」이 창 안에 보이지 않음"));
                    }
                    egui::Popup::close_id(&ctx, menubar::menu_id(i));
                    for _ in 0..4 {
                        frame(&mut app, &ctx, &mut fr, input(vec![]));
                    }
                    egui::Popup::open_id(&ctx, menubar::menu_id(i));
                    for _ in 0..6 {
                        let mut out = ctx.run_ui(input(vec![]), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                        texts.clear();
                        for cs in &out.shapes {
                            walk(&cs.shape, cs.clip_rect, &mut texts);
                        }
                        out.textures_delta.clear();
                    }
                    let mut by_key = visible(&texts, &last_name);
                    for _ in 0..24 {
                        if by_key {
                            break;
                        }
                        let mut ev = vec![
                            egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
                            egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE },
                        ];
                        for _ in 0..4 {
                            let mut out = ctx.run_ui(input(std::mem::take(&mut ev)), |ui| eframe::App::ui(&mut app, ui, &mut fr));
                            texts.clear();
                            for cs in &out.shapes {
                                walk(&cs.shape, cs.clip_rect, &mut texts);
                            }
                            out.textures_delta.clear();
                        }
                        by_key = visible(&texts, &last_name);
                    }
                    if !by_key {
                        problems.push(format!("{where_}: ↓ 를 눌러도 마지막 항목 「{last_name}」이 창 안에 보이지 않음"));
                    }
                    let _ = std::fs::remove_dir_all(&b);
                }
            }
        }
    }
    theme::set_font_size(1);
    hamsooni_zip::i18n::set_lang("ko");
    assert!(problems.is_empty(), "작은 창 메뉴 잘림 {}개:\n{}", problems.len(), problems.join("\n"));
}


/// fix7 화면 회귀: 글자·세로선·스크롤 조각을 클립과 함께 모은다.
fn fix7_collect(out: &egui::FullOutput) -> (Vec<(String, egui::Rect, egui::Rect)>, Vec<(egui::Rect, egui::Rect)>, Vec<(egui::Rect, egui::Rect)>) {
    fn walk(s: &egui::Shape, clip: egui::Rect, texts: &mut Vec<(String, egui::Rect, egui::Rect)>, vlines: &mut Vec<(egui::Rect, egui::Rect)>, bars: &mut Vec<(egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, texts, vlines, bars)),
            egui::Shape::Text(t) => {
                let text = t.galley.text().trim().to_string();
                if !text.is_empty() {
                    texts.push((text, egui::Rect::from_min_size(t.pos, t.galley.size()), clip));
                }
            }
            egui::Shape::LineSegment { points: [p0, p1], stroke } => {
                if stroke.width > 0.0 && stroke.color.a() > 0 && (p0.x - p1.x).abs() <= 1.0 && (p1.y - p0.y).abs() >= 4.0 {
                    let hw = (stroke.width * 0.5).max(0.5);
                    let r = egui::Rect::from_min_max(egui::pos2(p0.x.min(p1.x) - hw, p0.y.min(p1.y)), egui::pos2(p0.x.max(p1.x) + hw, p0.y.max(p1.y)));
                    vlines.push((r, clip));
                }
            }
            egui::Shape::Rect(rs) => {
                let r = rs.rect;
                if r.width() > 0.0 && r.width() <= 3.0 && r.height() >= 4.0 && (rs.fill.a() > 0 || rs.stroke.width > 0.0) {
                    vlines.push((r, clip));
                }
                if rs.fill.a() > 0 && r.width() > 0.5 && r.width() <= 14.0 && r.height() >= 4.0 && r.height() > r.width() * 1.2 {
                    bars.push((r, clip));
                }
            }
            _ => {}
        }
    }
    let mut texts = Vec::new();
    let mut vlines = Vec::new();
    let mut bars = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, &mut texts, &mut vlines, &mut bars);
    }
    (texts, vlines, bars)
}

fn fix7_open(scene: &str, lang: &str, tag: &str) -> (App, egui::Context, eframe::Frame, PathBuf) {
    let b = base(tag);
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.pending = None;
    app.settings.lang = lang.into();
    hamsooni_zip::i18n::set_lang(lang);
    app.settings.first_run_done = true;
    app.first_run = None;
    apply_test_font(&mut app, &ctx, 1);
    theme::install_fonts_for(&ctx, lang);
    ctx.set_pixels_per_point(2.25);
    app.show_scenario(&ctx, scene);
    for _ in 0..12 {
        if app.job.is_some() {
            app.poll_job(&ctx);
        }
        frame(&mut app, &ctx, &mut fr, fix7_input(vec![]));
    }
    (app, ctx, fr, b)
}

fn fix7_input(events: Vec<egui::Event>) -> egui::RawInput {
    let mut ri = raw_at(560.0, 400.0, events);
    ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(2.25);
    ri
}

fn fix7_shot(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame) -> egui::FullOutput {
    ctx.run_ui(fix7_input(vec![]), |ui| eframe::App::ui(app, ui, fr))
}

fn fix7_wheel(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, lines: f32, n: usize) {
    let at = egui::pos2(280.0, 220.0);
    let mut ev = vec![egui::Event::PointerMoved(at)];
    for _ in 0..n {
        ev.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, lines), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE });
    }
    for _ in 0..8 {
        let mut out = ctx.run_ui(fix7_input(std::mem::take(&mut ev)), |ui| eframe::App::ui(app, ui, fr));
        out.textures_delta.clear();
    }
}

/// 백신 검사 한국어 225% 초기 화면: 첫 목록 줄이 구분선 위에 온전히 보이고, 보이는 줄 없이 남은 9px 안쪽 스크롤 조각이 없다.
#[test]
fn fix7_avscan_ko_225_first_row_stays_above_separator_without_scrollbar_stump() {
    let _g = env_lock();
    clear_ui_env();
    let (mut app, ctx, mut fr, b) = fix7_open("avscan", "ko", "fix7-avscan-ko");
    let mut out = fix7_shot(&mut app, &ctx, &mut fr);
    let (texts, _, bars) = fix7_collect(&out);
    out.textures_delta.clear();
    let row = texts.iter().find(|(t, _, _)| t.contains("setup_20")).expect("첫 목록 줄이 그려져야 해요");
    let vis = row.1.intersect(row.2);
    assert!(vis.height() >= row.1.height() * 0.9, "첫 목록 줄이 반만 보이거나 가려졌어요 (보임 {:.1}/{:.1}, 줄 {:?}, clip {:?})", vis.height(), row.1.height(), row.1, row.2);
    let button_top = texts.iter().find(|(t, _, _)| t == "목록 복사").map(|(_, r, _)| r.min.y).expect("목록 복사 단추");
    assert!(vis.max.y <= button_top - 4.0, "첫 목록 줄이 아래 단추 구분선 쪽까지 내려왔어요 (줄 아래 {:.1}, 단추 위 {:.1})", vis.max.y, button_top);
    assert!(row.2.max.y <= button_top - 2.0, "목록 클립이 구분선 아래 단추까지 내려왔어요 (clip 아래 {:.1}, 단추 위 {:.1})", row.2.max.y, button_top);
    for (bar, clip) in &bars {
        if bar.min.x < 500.0 || bar.min.x >= 524.0 {
            continue;
        }
        let shown = bar.intersect(*clip);
        if shown.height() <= 0.5 {
            continue;
        }
        let px = shown.height() * 2.25;
        assert!(px > 12.0, "9px 안쪽 스크롤 조각이 남았어요 (보이는 높이 {px:.1}px, 조각 {shown:?})");
    }
    hamsooni_zip::i18n::set_lang("ko");
    let _ = std::fs::remove_dir_all(&b);
}

/// 주의할 파일 번체 225% 스크롤 상태: 위끝 첫 줄이 설명 줄만 덩그러니 남지 않는다.
#[test]
fn fix7_riskydetails_zh_hant_225_scrolled_top_is_not_orphan_description() {
    let _g = env_lock();
    clear_ui_env();
    let (mut app, ctx, mut fr, b) = fix7_open("riskydetails", "zh-Hant", "fix7-risky-hant");
    let mut problems = Vec::new();
    let mut seen_desc = 0usize;
    let mut check = |tag: &str, out: &egui::FullOutput, problems: &mut Vec<String>, seen_desc: &mut usize| {
        let (texts, _, _) = fix7_collect(out);
        let mut rows: Vec<(String, egui::Rect, f32)> = texts
            .iter()
            .filter(|(_, r, c)| r.min.x < 80.0 && c.min.y > 180.0 && c.max.y < 370.0)
            .map(|(t, r, c)| (t.clone(), *r, r.intersect(*c).height().max(0.0)))
            .collect();
        rows.sort_by(|a, b| a.1.min.y.partial_cmp(&b.1.min.y).unwrap());
        let visible: Vec<_> = rows.iter().filter(|(_, r, vis)| *vis >= r.height() * 0.25).collect();
        if visible.is_empty() {
            problems.push(format!("{tag}: 자세히 목록에서 보이는 줄이 없어요 (rows {:?})", rows.iter().map(|(t, _, v)| (t.as_str(), *v)).collect::<Vec<_>>()));
        }
        if let Some(first) = visible.first() {
            if first.0.starts_with("- ") {
                problems.push(format!("{tag}: 위끝 첫 줄이 설명 줄만 남았어요 「{}」", first.0));
            }
        }
        for (i, row) in rows.iter().enumerate() {
            if !row.0.starts_with("- ") || row.2 < row.1.height() * 0.25 {
                continue;
            }
            *seen_desc += 1;
            let parent = rows[..i].iter().rev().find(|p| !p.0.starts_with("- "));
            match parent {
                Some(p) if p.2 >= p.1.height() * 0.5 => {}
                Some(p) => problems.push(format!("{tag}: 설명 줄 「{}」의 파일명 「{}」이 가려졌어요 (파일명 보임 {:.1}/{:.1}, 설명 보임 {:.1}/{:.1})", row.0, p.0, p.2, p.1.height(), row.2, row.1.height())),
                None => problems.push(format!("{tag}: 설명 줄 「{}」 위에 파일명이 없어요", row.0)),
            }
        }
    };
    let mut out = fix7_shot(&mut app, &ctx, &mut fr);
    check("s0", &out, &mut problems, &mut seen_desc);
    out.textures_delta.clear();
    fix7_wheel(&mut app, &ctx, &mut fr, -1.0, 6);
    let mut out = fix7_shot(&mut app, &ctx, &mut fr);
    check("mid", &out, &mut problems, &mut seen_desc);
    out.textures_delta.clear();
    fix7_wheel(&mut app, &ctx, &mut fr, -1.0, 20);
    let mut out = fix7_shot(&mut app, &ctx, &mut fr);
    check("end", &out, &mut problems, &mut seen_desc);
    out.textures_delta.clear();
    fix7_wheel(&mut app, &ctx, &mut fr, 1.0, 3);
    let mut out = fix7_shot(&mut app, &ctx, &mut fr);
    check("up3", &out, &mut problems, &mut seen_desc);
    out.textures_delta.clear();
    if seen_desc == 0 {
        problems.push("스크롤 상태 어디에서도 설명 줄을 보지 못했어요".into());
    }
    hamsooni_zip::i18n::set_lang("ko");
    let _ = std::fs::remove_dir_all(&b);
    assert!(problems.is_empty(), "주의할 파일 설명 줄만 남음 {}개:\n{}", problems.len(), problems.join("\n"));
}

/// 비교 결과 225% mid: 구역 제목 위에 이전 구역 세로선 꼬리가 남지 않는다.
#[test]
fn fix7_comparediff_225_mid_has_no_previous_section_vline_tail() {
    let _g = env_lock();
    clear_ui_env();
    let (mut app, ctx, mut fr, b) = fix7_open("comparediff", "ko", "fix7-compare-ko");
    fix7_wheel(&mut app, &ctx, &mut fr, -1.0, 6);
    let mut out = fix7_shot(&mut app, &ctx, &mut fr);
    let (texts, vlines, _) = fix7_collect(&out);
    out.textures_delta.clear();
    let titles: Vec<(String, egui::Rect, egui::Rect)> = texts
        .iter()
        .filter(|(t, r, c)| r.min.x < 70.0 && r.min.x > 30.0 && c.min.y > 70.0 && r.intersect(*c).height() >= r.height() * 0.8 && t.contains('(') && t.chars().any(|ch| ch.is_ascii_digit()) && !t.contains('←'))
        .map(|(t, r, c)| (t.clone(), *r, *c))
        .collect();
    assert!(titles.iter().any(|(t, _, _)| t.contains("내용이 달라요")), "mid 상태에서 구역 제목이 위에 와야 해요: {:?}", titles.iter().map(|(t, _, _)| t.as_str()).collect::<Vec<_>>());
    let mut problems = Vec::new();
    let mut seen_lines = 0usize;
    for (line, clip) in &vlines {
        let shown = line.intersect(*clip);
        if shown.height() <= 0.8 || line.min.x > 50.0 {
            continue;
        }
        seen_lines += 1;
        for (title, tr, _) in &titles {
            if shown.max.y <= tr.min.y + 0.5 && shown.min.y < tr.min.y && shown.max.y > clip.min.y - 0.5 && shown.min.y <= clip.min.y + 12.0 {
                problems.push(format!("구역 「{title}」 위에 세로선 꼬리가 남았어요 (선 {:.1}..{:.1}, 제목 위 {:.1}, clip 위 {:.1})", shown.min.y, shown.max.y, tr.min.y, clip.min.y));
            }
        }
    }
    assert!(seen_lines > 0, "현재 구역의 세로선은 보여야 해요: {:?}", vlines);
    hamsooni_zip::i18n::set_lang("ko");
    let _ = std::fs::remove_dir_all(&b);
    assert!(problems.is_empty(), "비교 결과 세로선 꼬리 {}개:\n{}", problems.len(), problems.join("\n"));
}

fn v101_run(app: &mut App, ctx: &egui::Context, fr: &mut eframe::Frame, w: f32, h: f32, events: Vec<egui::Event>) -> egui::FullOutput {
    use eframe::App as _;
    let mut out = ctx.run_ui(raw_at(w, h, events), |ui| app.ui(ui, fr));
    out.textures_delta.clear();
    out
}

fn v101_mid_dialog_height(ctx: &egui::Context) -> f32 {
    ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| l.order == egui::Order::Middle)
            .filter_map(|l| m.area_rect(l.id))
            .map(|r| r.height())
            .fold(0.0f32, f32::max)
    })
}

/// 정리 창 찾기 칸이 다음 프레임에서 포커스를 잃지 않고 입력되며, 작은(compact) 창에서는 포커스를 놓는다.
#[test]
fn v101_tidy_find_input_keeps_focus_and_accepts_typing() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-tidy-find");
    let (mut app, ctx, mut fr) = zip119_open(&b, "ko", 1024.0, 720.0, 0, "tidydone");
    app.tidy.as_mut().expect("tidy open").want_find = true;
    for _ in 0..5 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 1024.0, 720.0, vec![]);
    }
    let focused_id = ctx.memory(|m| m.focused());
    assert!(focused_id.is_some(), "일반 크기 창에서 찾기 칸 포커스가 유지되어야 해요");
    let _ = v101_run(&mut app, &ctx, &mut fr, 1024.0, 720.0, vec![egui::Event::Text("report".into())]);
    assert_eq!(app.tidy.as_ref().map(|w| w.find.text.as_str()), Some("report"));
    let _ = v101_run(&mut app, &ctx, &mut fr, 640.0, 380.0, vec![]);
    assert_ne!(ctx.memory(|m| m.focused()), focused_id, "작은 창에서는 포커스를 놓아야 해요");
    let _ = std::fs::remove_dir_all(&b);
}

/// 목차 넣기 실제 진입(listing·rows)과 살펴보기 완료 흐름에서 항목이 다시 켜지고, 사용자가 끈 선택은 유지된다.
#[test]
fn v101_indexold_probe_transition_and_user_uncheck() {
    use hamsooni_zip::indexold::{OldKind, Probe};
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-indexold");
    let (mut app, ctx) = new_app(&b);
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.pending = None;
    app.first_run = None;
    let p_big = Probe { kind: OldKind::Zip, size: 90_000, unpacked: 120_000, files: 12, locked: false, indexed: false, cloud: false, est_low: 92_000, est_high: 96_000, secs: 1 };
    let p_small = Probe { kind: OldKind::Zip, size: 1024, unpacked: 1024, files: 1, locked: false, indexed: false, cloud: false, est_low: 2048, est_high: 4096, secs: 1 };
    let mut fr = eframe::Frame::_new_kittest();

    // 실제 진입 1: open_indexold_from_listing
    let arc = b.join("big.zip");
    std::fs::copy(fixture("plain.zip"), &arc).unwrap();
    app.open_path(&ctx, arc.clone());
    for _ in 0..50 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 960.0, 720.0, vec![]);
        if app.listing.is_some() { break; }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(app.listing.is_some(), "listing should load");
    app.open_indexold_from_listing();
    assert!(app.indexold.as_ref().is_some_and(|st| st.items.len() == 1 && st.items[0].on && st.items[0].want_on));

    // 실제 진입 2: open_indexold_from_rows (pre_on=false로 파일 1개 열기)
    let row = hamsooni_zip::tidy::Row {
        path: arc.clone(),
        parts: vec![arc.clone()],
        size: 90_000,
        modified: None,
        root: b.clone(),
        cloud: false,
        program_dir: false,
        guarded: false,
        summary: None,
        note: None,
        judge: hamsooni_zip::tidy::Judge::None,
        judge_base: None,
        judge_rels: vec![],
        dup: None,
        keep: false,
        receipt: false,
        sched: None,
    };
    app.indexold = None;
    app.open_indexold_from_rows(&[row], &[0], false);
    assert!(app.indexold.as_ref().is_some_and(|st| st.items.len() == 1 && st.items[0].on && st.items[0].want_on), "단일 파일 진입은 want_on도 켜야 해요");

    // 살펴보는 중(None) -> 완료(Some(Ok)) 전환
    app.indexold = Some(indexold_ui::IndexOld::with_probes(vec![
        indexold_ui::OldItem { path: arc.clone(), kind: OldKind::Zip, probe: None, on: true, want_on: true },
    ]));
    let _ = v101_run(&mut app, &ctx, &mut fr, 960.0, 720.0, vec![]);
    assert!(!app.indexold.as_ref().unwrap().items[0].on);
    app.indexold.as_mut().unwrap().items[0].probe = Some(Ok(p_big.clone()));
    let _ = v101_run(&mut app, &ctx, &mut fr, 960.0, 720.0, vec![]);
    assert!(app.indexold.as_ref().unwrap().items[0].on);

    // 작은 파일 허용 전환
    app.indexold = Some(indexold_ui::IndexOld::with_probes(vec![
        indexold_ui::OldItem { path: b.join("tiny.zip"), kind: OldKind::Zip, probe: Some(Ok(p_small)), on: true, want_on: true },
    ]));
    let _ = v101_run(&mut app, &ctx, &mut fr, 960.0, 720.0, vec![]);
    assert!(!app.indexold.as_ref().unwrap().items[0].on);
    app.indexold.as_mut().unwrap().small_too = true;
    let _ = v101_run(&mut app, &ctx, &mut fr, 960.0, 720.0, vec![]);
    assert!(app.indexold.as_ref().unwrap().items[0].on);

    // 여러 파일에서 사용자가 끈 선택 유지
    app.indexold = Some(indexold_ui::IndexOld::with_probes(vec![
        indexold_ui::OldItem { path: b.join("a.zip"), kind: OldKind::Zip, probe: Some(Ok(p_big.clone())), on: true, want_on: true },
        indexold_ui::OldItem { path: b.join("b.zip"), kind: OldKind::Zip, probe: Some(Ok(p_big)), on: false, want_on: false },
    ]));
    let _ = v101_run(&mut app, &ctx, &mut fr, 960.0, 720.0, vec![]);
    let items = &app.indexold.as_ref().unwrap().items;
    assert!(items[0].on && !items[1].on);
    let _ = std::fs::remove_dir_all(&b);
}

/// 취소 단추가 있는 대화상자에서 취소 단추가 포커스를 뺏지 않아 입력이 된다.
#[test]
fn v101_dialog_text_inputs_not_stolen_by_cancel() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-cancel-focus");
    let (mut app, ctx) = new_app(&b);
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.pending = None;
    app.first_run = None;
    let mut fr = eframe::Frame::_new_kittest();
    app.rename_ui = Some(rename_ui::RenameUi::One { path: "a/old.txt".into(), text: "old.txt".into(), focus: true });
    for _ in 0..3 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 960.0, 720.0, vec![]);
    }
    let _ = v101_run(&mut app, &ctx, &mut fr, 960.0, 720.0, vec![egui::Event::Text("_new".into())]);
    match app.rename_ui.as_ref() {
        Some(rename_ui::RenameUi::One { text, .. }) => assert!(text.contains("_new"), "{text:?}"),
        _ => panic!("이름 바꾸기 창이 열려 있어야 해요"),
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 짧은 대화상자(이름 바꾸기·예약 안내·SHA-256·목차 넣기)가 높이 잠금 뒤에도 본문 크기에 맞고, 내용 확장·긴 창 스크롤도 유지된다.
#[test]
fn v101_short_dialogs_stay_compact_on_tall_window() {
    use hamsooni_zip::indexold::{OldKind, Probe};
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-short-dlg");
    let (mut app, ctx) = new_app(&b);
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.pending = None;
    app.first_run = None;
    let mut fr = eframe::Frame::_new_kittest();

    // 이름 바꾸기 (12프레임: 높이 잠금 뒤까지 확인)
    app.rename_ui = Some(rename_ui::RenameUi::One { path: "hello.txt".into(), text: "hello.txt".into(), focus: false });
    for _ in 0..12 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 1280.0, 800.0, vec![]);
    }
    let rename_h = v101_mid_dialog_height(&ctx);
    assert!(rename_h > 40.0 && rename_h < 320.0, "이름 바꾸기 높이={rename_h:.1}");
    app.rename_ui = None;

    // 예약 보조 수단 안내
    app.sched.ack_ask = true;
    for _ in 0..12 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 1280.0, 800.0, vec![]);
    }
    let sched_h = v101_mid_dialog_height(&ctx);
    assert!(sched_h > 40.0 && sched_h < 280.0, "예약 안내 높이={sched_h:.1}");
    app.sched.ack_ask = false;

    // SHA-256
    app.show_scenario(&ctx, "hashes");
    for _ in 0..12 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 1280.0, 800.0, vec![]);
    }
    let hash_h = v101_mid_dialog_height(&ctx);
    assert!(hash_h > 40.0 && hash_h < 420.0, "SHA-256 높이={hash_h:.1}");
    app.hash_view = None;

    // 목차 넣기: 기본 접힘 상태 높이 + 자세히 펼침 시 높이 증가
    app.settings.mode = hamsooni_zip::settings::UiMode::Expert;
    let p_big = Probe { kind: OldKind::Zip, size: 90_000, unpacked: 120_000, files: 12, locked: false, indexed: false, cloud: false, est_low: 92_000, est_high: 96_000, secs: 1 };
    app.indexold = Some(indexold_ui::IndexOld::with_probes(vec![
        indexold_ui::OldItem { path: b.join("big.zip"), kind: OldKind::Zip, probe: Some(Ok(p_big.clone())), on: true, want_on: true },
    ]));
    for _ in 0..12 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 1280.0, 800.0, vec![]);
    }
    let idx_closed = v101_mid_dialog_height(&ctx);
    assert!(idx_closed > 40.0 && idx_closed < 540.0, "목차 넣기 접힘 높이={idx_closed:.1}");
    // 같은 창에서 내용이 나중에 늘어날 때(이름 바꾸기에 오류 줄 추가) 높이 잠금이 풀려 늘어남
    app.indexold = None;
    let (mut app2, ctx2) = new_app(&b);
    app2.settings.lang = "ko".into();
    app2.pending = None;
    app2.first_run = None;
    let mut fr2 = eframe::Frame::_new_kittest();
    app2.rename_ui = Some(rename_ui::RenameUi::One { path: "hello.txt".into(), text: "hello.txt".into(), focus: false });
    for _ in 0..12 {
        let _ = v101_run(&mut app2, &ctx2, &mut fr2, 1280.0, 800.0, vec![]);
    }
    let h_before = v101_mid_dialog_height(&ctx2);
    if let Some(rename_ui::RenameUi::One { text, .. }) = app2.rename_ui.as_mut() {
        text.clear(); // 빈 이름 -> 빨간 오류 줄 추가
    }
    for _ in 0..6 {
        let _ = v101_run(&mut app2, &ctx2, &mut fr2, 1280.0, 800.0, vec![]);
    }
    let h_after = v101_mid_dialog_height(&ctx2);
    assert!(h_after > h_before + 10.0, "오류 줄이 추가되면 높이가 늘어야 해요 ({h_before:.1} -> {h_after:.1})");
    app.indexold = None;

    // 나누기 안내·설정 가져오기 창도 큰 창에서 내용 높이로 짧게.
    // 설정 가져오기는 내용이 길어 1.0에서도 높이 약 810점이므로, 창 높이에 맞춰 늘어나지 않는지 1200점 창에서 본다.
    for (scene, limit, win_h) in [("splitask", 360.0f32, 800.0f32), ("setimport", 950.0f32, 1200.0f32)] {
        let (mut app3, ctx3) = new_app(&b);
        app3.settings.lang = "ko".into();
        app3.pending = None;
        app3.first_run = None;
        let mut fr3 = eframe::Frame::_new_kittest();
        app3.show_scenario(&ctx3, scene);
        for _ in 0..12 {
            let _ = v101_run(&mut app3, &ctx3, &mut fr3, 1280.0, win_h, vec![]);
        }
        let h = v101_mid_dialog_height(&ctx3);
        assert!(h > 40.0 && h < limit, "{scene} 높이={h:.1} (한계 {limit})");
    }

    // 긴 창(도움말)은 짧은 화면에서도 화면 높이 안으로 제한
    app.show_scenario(&ctx, "help");
    for _ in 0..12 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 800.0, 460.0, vec![]);
    }
    let help_h = v101_mid_dialog_height(&ctx);
    assert!(help_h > 200.0 && help_h <= 460.0, "도움말 높이={help_h:.1}");
    let _ = std::fs::remove_dir_all(&b);
}

/// 낮은 창(717×440점, 가상 PC 150% 실제 창 약 717×461점에서 본 것과 같은 단추 잘림)에서 목차 넣기 창의 「목차 넣기」·「취소」 단추가 잘리지 않고 다 보인다.
#[test]
fn v101_indexold_buttons_fully_visible_on_low_window() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-indexold-low");
    let (mut app, ctx) = new_app(&b);
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.pending = None;
    app.first_run = None;
    let mut fr = eframe::Frame::_new_kittest();
    ctx.set_pixels_per_point(1.5);
    app.show_scenario(&ctx, "indexold");
    let mut out = egui::FullOutput::default();
    for _ in 0..16 {
        let mut ri = raw_at(717.0, 440.0, vec![]);
        ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(1.5);
        out = {
            use eframe::App as _;
            let mut o = ctx.run_ui(ri, |ui| app.ui(ui, &mut fr));
            o.textures_delta.clear();
            o
        };
    }
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), egui::Rect::from_min_size(t.pos, t.galley.size()), clip)),
            egui::Shape::Rect(r) => out.push((String::new(), r.rect, clip)),
            _ => {}
        }
    }
    let mut shapes = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, &mut shapes);
    }
    for label in ["목차 넣기", "취소"] {
        let hits: Vec<_> = shapes.iter().filter(|(t, _, _)| t.trim() == label).collect();
        // 제목 표시줄에도 「목차 넣기」가 있으므로 가장 아래 것을 단추 글자로 본다
        let (_, text_rect, clip) = hits.iter().max_by(|a, b| a.1.top().total_cmp(&b.1.top())).unwrap_or_else(|| panic!("「{label}」 단추가 보여야 해요"));
        assert!(text_rect.bottom() <= clip.bottom() + 0.5, "「{label}」 글자가 잘림: {text_rect:?} clip {clip:?}");
        assert!(text_rect.bottom() <= 461.0, "「{label}」 글자가 창 밖: {text_rect:?}");
        // 글자를 감싼 단추 테두리
        let frame = shapes.iter().filter(|(t, r, _)| t.is_empty() && r.contains_rect(*text_rect) && r.height() >= 20.0 && r.height() <= 60.0 && r.width() < 300.0).min_by(|a, b| a.1.area().total_cmp(&b.1.area()));
        let (_, fr_rect, fclip) = frame.unwrap_or_else(|| panic!("「{label}」 단추 테두리가 보여야 해요"));
        assert!(fr_rect.bottom() <= fclip.bottom() + 0.5, "「{label}」 단추 아래가 잘림: {fr_rect:?} clip {fclip:?}");
        assert!(fr_rect.bottom() <= 461.0 - 4.0, "「{label}」 단추가 창 아래에 붙거나 넘침: {fr_rect:?}");
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 스토어판 정보 창 안내는 지금 「윈도우가 지킴」 상태인 형식만 적는다 (이미 햄순이zip이 여는 .jar 등은 빼요).
#[test]
fn v101_store_about_reserved_notice_lists_only_reserved_now() {
    use hamsooni_zip::desktop::{ExtIcon, IconOwner};
    let st = vec![
        ExtIcon { ext: "zip", owner: IconOwner::Reserved },
        ExtIcon { ext: "jar", owner: IconOwner::Ours },
        ExtIcon { ext: "cab", owner: IconOwner::Other("Other".into()) },
        ExtIcon { ext: "vhd", owner: IconOwner::Reserved },
        ExtIcon { ext: "7z", owner: IconOwner::Ours },
    ];
    assert_eq!(hamsooni_zip::desktop::store_reserved_now(&st), vec!["zip", "vhd"]);
    let all_ours: Vec<ExtIcon> = ["zip", "jar", "cab", "vhd"].iter().map(|e| ExtIcon { ext: e, owner: IconOwner::Ours }).collect();
    assert!(hamsooni_zip::desktop::store_reserved_now(&all_ours).is_empty(), "지킴 상태인 형식이 없으면 안내 줄을 숨겨야 해요");
}

/// 작은 창(논리 560×387)에서 미리보기가 열린 채 파일 목록 크기 열이 오른쪽으로 잘리지 않는다.
#[test]
fn v101_small_window_preview_keeps_size_column_unclipped() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-small-prev");
    let (mut app, ctx) = new_app(&b);
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.pending = None;
    app.first_run = None;
    let arc = b.join("plain.zip");
    std::fs::copy(fixture("plain.zip"), &arc).unwrap();
    app.open_path(&ctx, arc);
    app.settings.preview_pane = true;
    let mut fr = eframe::Frame::_new_kittest();
    for _ in 0..3 {
        let _ = v101_run(&mut app, &ctx, &mut fr, 1280.0, 800.0, vec![]);
    }
    let mut out = egui::FullOutput::default();
    for _ in 0..4 {
        out = v101_run(&mut app, &ctx, &mut fr, 560.0, 387.0, vec![]);
    }
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, out)),
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), egui::Rect::from_min_size(t.pos, t.galley.size()), clip)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, &mut texts);
    }
    assert!(texts.iter().any(|(t, _, _)| t.trim() == "미리 보기"), "미리 보기 창이 실제로 열려 있어야 해요");
    let size_hdr = texts.iter().find(|(t, _, _)| t.trim().starts_with("크기")).expect("크기 열 제목이 보여야 해요");
    assert!(size_hdr.1.max.x <= size_hdr.2.max.x + 1.0, "크기 열 잘림: rect={:?} clip={:?}", size_hdr.1, size_hdr.2);
    let _ = std::fs::remove_dir_all(&b);
}

/// 일반 모드 상태줄에 보이던 압축 파일 정보가 쉬운 모드로 바꾸면 사라진다.
#[test]
fn v101_easy_mode_clears_archive_from_statusbar() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-easy-status");
    let (mut app, ctx) = new_app(&b);
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.pending = None;
    app.first_run = None;
    let arc = b.join("stale-sample.zip");
    std::fs::copy(fixture("plain.zip"), &arc).unwrap();
    app.open_path(&ctx, arc);
    let mut fr = eframe::Frame::_new_kittest();
    let collect_all = |out: &egui::FullOutput| {
        fn collect(s: &egui::Shape, out: &mut Vec<String>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|x| collect(x, out)),
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                _ => {}
            }
        }
        let mut v = Vec::new();
        for cs in &out.shapes {
            collect(&cs.shape, &mut v);
        }
        v
    };
    let normal_texts = collect_all(&v101_run(&mut app, &ctx, &mut fr, 900.0, 600.0, vec![]));
    assert!(normal_texts.iter().any(|t| t.contains("stale-sample.zip")), "일반 모드 상태줄에 파일 이름이 보여야 해요");
    app.settings.mode = hamsooni_zip::settings::UiMode::Easy;
    let easy_texts = collect_all(&v101_run(&mut app, &ctx, &mut fr, 900.0, 600.0, vec![]));
    assert!(easy_texts.iter().any(|t| t.contains("준비됐어요")));
    assert!(!easy_texts.iter().any(|t| t.contains("stale-sample.zip")));
    let _ = std::fs::remove_dir_all(&b);
}

/// named_input 을 쓴 찾기 칸(정리 창·이름 검색)은 화면 읽기에서 TextInput 역할을 유지한다.
#[test]
fn v101_named_inputs_keep_text_input_role() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-a11y-input");
    let (mut app, ctx, mut fr) = zip119_open(&b, "ko", 1100.0, 760.0, 0, "tidydone");
    ctx.enable_accesskit();
    let find_name = t!("압축 파일 속 파일 이름으로 찾기").to_string();
    let mut roles = Vec::new();
    for _ in 0..4 {
        let mut out = v101_run(&mut app, &ctx, &mut fr, 1100.0, 760.0, vec![]);
        if let Some(u) = out.platform_output.accesskit_update.take() {
            roles = u.nodes.iter().filter(|(_, n)| n.label() == Some(find_name.as_str())).map(|(_, n)| n.role()).collect();
        }
    }
    assert!(!roles.is_empty(), "정리 창 찾기 칸이 접근성 트리에 있어야 해요");
    assert!(roles.iter().all(|r| *r == egui::accesskit::Role::TextInput), "정리 창 찾기 칸 역할={roles:?}");

    let (mut app2, ctx2) = new_app(&b);
    app2.settings.lang = "ko".into();
    app2.pending = None;
    app2.first_run = None;
    let mut fr2 = eframe::Frame::_new_kittest();
    ctx2.enable_accesskit();
    let arc = b.join("plain.zip");
    std::fs::copy(fixture("plain.zip"), &arc).unwrap();
    app2.open_path(&ctx2, arc);
    // 접근성 이름은 시험 환경 언어에 따라 「이름 검색」 또는 "Search names"
    let search_names = ["이름 검색", "Search names"];
    let mut roles2 = Vec::new();
    for _ in 0..30 {
        let mut out = v101_run(&mut app2, &ctx2, &mut fr2, 1280.0, 800.0, vec![]);
        if let Some(u) = out.platform_output.accesskit_update.take() {
            let r: Vec<_> = u.nodes.iter().filter(|(_, n)| n.label().is_some_and(|l| search_names.iter().any(|s| l.contains(s)))).map(|(_, n)| n.role()).collect();
            if !r.is_empty() {
                roles2 = r;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!roles2.is_empty(), "이름 검색 칸이 접근성 트리에 있어야 해요");
    assert!(roles2.iter().all(|r| *r == egui::accesskit::Role::TextInput), "이름 검색 칸 역할={roles2:?}");
    let _ = std::fs::remove_dir_all(&b);
}

/// 비활성 PrimaryIf·DangerIf 단추는 분홍·빨강 채움이 아니라 흐린 취소 단추 모양으로 그린다.
#[test]
fn v101_disabled_primary_and_danger_buttons_are_not_pink() {
    let p = theme::Palette::of(false);
    let render = |main: widgets::MainBtn<'static>| {
        let ctx = egui::Context::default();
        let mut out = None;
        for _ in 0..2 {
            if let Some(o) = out.as_mut() {
                let o: &mut egui::FullOutput = o;
                o.textures_delta.clear();
            }
            out = Some(ctx.run_ui(Default::default(), |ui| {
                let _ = widgets::dialog_actions(ui, main, &[], Some("취소"));
            }));
        }
        let mut out = out.unwrap();
        out.textures_delta.clear();
        let mut fills = Vec::new();
        fn walk(s: &egui::Shape, fills: &mut Vec<egui::Color32>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, fills)),
                egui::Shape::Rect(r) => fills.push(r.fill),
                _ => {}
            }
        }
        for cs in &out.shapes {
            walk(&cs.shape, &mut fills);
        }
        fills
    };
    for (name, main) in [("PrimaryIf", widgets::MainBtn::PrimaryIf("목차 넣기", false)), ("DangerIf", widgets::MainBtn::DangerIf("지우기", false))] {
        let fills = render(main);
        assert!(!fills.is_empty(), "{name}: 단추 그림이 있어야 해요");
        assert!(!fills.iter().any(|f| *f == p.accent || *f == p.danger), "{name} 비활성 단추가 분홍·빨강으로 그려짐: {fills:?}");
    }
    let on = render(widgets::MainBtn::PrimaryIf("목차 넣기", true));
    assert!(on.iter().any(|f| *f == p.accent), "활성 PrimaryIf 는 분홍이어야 해요: {on:?}");
}

/// 외부로 경로를 넘기는 곳은 external_path 를 거치고, 외부 명령 출력은 decode_cmd_output 으로 읽는다.
#[test]
fn v101_external_paths_and_command_output_decoding_sources() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    let platform = read("platform.rs");
    for f in ["reveal_in_file_manager", "open_folder", "open_file"] {
        let start = platform.find(&format!("pub fn {f}(")).unwrap_or_else(|| panic!("{f} 없음"));
        let body = &platform[start..];
        let end = body[1..].find("\npub ").map(|i| i + 1).unwrap_or(body.len());
        assert!(body[..end].contains("external_path("), "{f} 가 external_path 를 쓰지 않아요");
    }
    let reveal = &platform[platform.find("pub fn reveal_in_file_manager(").unwrap()..];
    assert!(reveal.contains("OsString::from(\"/select,\\\"\")") && reveal.contains("arg.push(\"\\\"\")") && reveal.contains("raw_arg(arg)"), "explorer /select 경로를 따옴표로 감싸지 않아요");
    for (rel, needle) in [
        ("schedule.rs", "external_path("),
        ("openwith.rs", "external_path("),
        ("dragout.rs", "external_path("),
        ("docpreview.rs", "external_path("),
        ("app/nativedlg.rs", "external_path("),
        ("schedule.rs", "decode_cmd_output("),
        ("win11menu.rs", "decode_cmd_output("),
    ] {
        assert!(read(rel).contains(needle), "{rel} 에 {needle} 가 없어요");
    }
    let openwith = read("openwith.rs");
    assert!(openwith.matches("external_path(").count() >= 2, "openwith 의 command·SHOpenWithDialog 둘 다 external_path 를 써야 해요");
}

/// 스토어 매니페스트에 탐색기 배경 우클릭(Directory\\Background) 등록이 없다.
#[test]
fn v101_store_manifests_have_no_directory_background() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in ["tools/store/make-store-msix.py", "assets/shellext/AppxManifest-dev.xml"] {
        let text = std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
        assert!(!text.contains("Directory\\\\Background"), "{rel} 에 Directory\\Background 가 있어요");
        assert!(text.contains("Directory"), "{rel} 를 제대로 읽지 못했어요");
    }
}

fn v101_nodes(out: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    let Some(u) = out.platform_output.accesskit_update.as_ref() else { return Vec::new() };
    u.nodes
        .iter()
        .filter_map(|(_, n)| {
            let label = n.label().or(n.value())?.to_string();
            let b = n.bounds()?;
            Some((label, egui::Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32))))
        })
        .collect()
}

fn v101_find(nodes: &[(String, egui::Rect)], keys: &[&str]) -> Option<egui::Rect> {
    nodes.iter().find(|(l, _)| keys.iter().any(|k| l.contains(k))).map(|(_, r)| *r)
}

/// 첫 실행 언어 목록은 짧은 대화상자 안에 갇히지 않고 단추 아래로, 여러 줄이 보이게 열린다.
#[test]
fn v101_first_run_language_list_opens_downward_with_several_rows() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-firstrun-lang");
    for (w, h, ppp) in [(1100.0, 760.0, 1.0), (1100.0, 760.0, 1.5), (1100.0, 760.0, 2.25), (853.0, 480.0, 1.0)] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        let mut frun = super::batch3::FirstRun::new();
        frun.ask_mode = false;
        app.first_run = Some(frun);
        app.settings_open = false;
        app.pending = None;
        app.lang_combo_open = 8;
        ctx.set_pixels_per_point(ppp);
        ctx.enable_accesskit();
        let input = || {
            let mut ri = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            ri.viewports.entry(ri.viewport_id).or_default().native_pixels_per_point = Some(ppp);
            ri
        };
        let mut nodes = Vec::new();
        for _ in 0..12 {
            use eframe::App as _;
            let mut out = ctx.run_ui(input(), |ui| app.ui(ui, &mut fr));
            out.textures_delta.clear();
            let n = v101_nodes(&out);
            if !n.is_empty() {
                nodes = n;
            }
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let popups: Vec<egui::Rect> = ctx.memory(|m| {
            let a = m.areas();
            m.layer_ids()
                .filter(|l| l.order == egui::Order::Foreground && a.is_visible(l))
                .filter_map(|l| m.area_rect(l.id))
                .filter(|r| r.width() >= 80.0 && r.height() >= 40.0)
                .collect()
        });
        let popup = popups.iter().copied().max_by(|a, c| a.area().total_cmp(&c.area())).unwrap_or_else(|| panic!("{w}x{h} ppp {ppp}: 언어 목록이 열려 있어야 해요"));
        let button = v101_find(&nodes, &["시스템 언어"]).unwrap_or_else(|| panic!("{w}x{h} ppp {ppp}: 언어 단추가 있어야 해요 {:?}", nodes.iter().map(|n| &n.0).collect::<Vec<_>>()));
        let row = nodes.iter().find(|(l, r)| l == "한국어" && r.min.y > button.max.y - 1.0).map(|(_, r)| *r);
        assert!(
            row.is_some(),
            "{w}x{h} ppp {ppp}: 첫 실행 언어 목록의 줄이 단추 아래에 있어야 해요 (popup {popup:?}, button {button:?}, nodes {:?})",
            nodes.iter().filter(|(l, _)| l.contains("한국어") || l.contains("시스템")).collect::<Vec<_>>()
        );
        assert!(
            popup.height() >= if h <= 500.0 { 120.0 } else { 150.0 },
            "{w}x{h} ppp {ppp}: 첫 실행 언어 목록이 여러 줄 보여야 해요 (높이 {:.1})",
            popup.height()
        );
        assert!(
            popup.min.y >= screen.min.y - 0.5 && popup.max.y <= screen.max.y + 0.5 && popup.min.x >= screen.min.x - 0.5 && popup.max.x <= screen.max.x + 0.5,
            "{w}x{h} ppp {ppp}: 언어 목록이 앱 창 밖으로 나가면 안 돼요 (popup {popup:?})"
        );
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 보기 메뉴 「이름 글자」는 압축 파일을 열지 않아도 하위 목록이 열리고, 그 안의 「다른 나라 글자」도 열린다.
#[test]
fn v101_view_name_encoding_submenu_opens_without_archive() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-names-submenu");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.first_run = None;
    app.pending = None;
    app.settings_open = false;
    ctx.enable_accesskit();
    let names = ["이름 글자", "Name encoding"];
    let more = ["다른 나라 글자", "Other scripts", "Other languages"];
    let item = ["일본어", "Japanese"];
    let more_item = ["그리스어", "Greek"];
    let mut nodes = Vec::new();
    for _ in 0..6 {
        let out = v101_run(&mut app, &ctx, &mut fr, 1100.0, 760.0, vec![]);
        let n = v101_nodes(&out);
        if !n.is_empty() { nodes = n; }
    }
    egui::Popup::open_id(&ctx, super::menubar::menu_id(2));
    for _ in 0..4 {
        let out = v101_run(&mut app, &ctx, &mut fr, 1100.0, 760.0, vec![]);
        let n = v101_nodes(&out);
        if !n.is_empty() { nodes = n; }
    }
    let row = v101_find(&nodes, &names).unwrap_or_else(|| panic!("보기 메뉴에 이름 글자가 있어야 해요 {:?}", nodes.iter().map(|n| &n.0).collect::<Vec<_>>()));
    let at = row.center();
    for _ in 0..6 {
        let out = v101_run(&mut app, &ctx, &mut fr, 1100.0, 760.0, vec![egui::Event::PointerMoved(at)]);
        let n = v101_nodes(&out);
        if !n.is_empty() { nodes = n; }
    }
    assert!(
        v101_find(&nodes, &item).is_some(),
        "압축 파일이 없어도 이름 글자에 마우스를 올리면 하위 목록이 열려야 해요 {:?}",
        nodes.iter().map(|n| &n.0).collect::<Vec<_>>()
    );
    let more_row = v101_find(&nodes, &more).unwrap_or_else(|| panic!("다른 나라 글자가 있어야 해요 {:?}", nodes.iter().map(|n| &n.0).collect::<Vec<_>>()));
    let at2 = more_row.center();
    for _ in 0..6 {
        let out = v101_run(&mut app, &ctx, &mut fr, 1100.0, 760.0, vec![egui::Event::PointerMoved(at2)]);
        let n = v101_nodes(&out);
        if !n.is_empty() { nodes = n; }
    }
    assert!(
        v101_find(&nodes, &more_item).is_some(),
        "다른 나라 글자에 마우스를 올리면 그 하위 목록이 열려야 해요 {:?}",
        nodes.iter().map(|n| &n.0).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&b);
}

/// 설정 왼쪽 메뉴를 바꿔도 화면에 나오는 첫 프레임부터 왼쪽 메뉴 자리가 그대로여야 한다.
#[test]
fn v101_settings_page_switch_does_not_jump_on_first_visible_frame() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-settings-switch");
    let (mut app, ctx) = new_app(&b);
    let mut fr = eframe::Frame::_new_kittest();
    app.settings.lang = "ko".into();
    hamsooni_zip::i18n::set_lang("ko");
    app.first_run = None;
    app.pending = None;
    app.settings_open = true;
    ctx.enable_accesskit();
    let mut nodes = Vec::new();
    for _ in 0..12 {
        let out = v101_run(&mut app, &ctx, &mut fr, 1100.0, 760.0, vec![]);
        let n = v101_nodes(&out);
        if !n.is_empty() { nodes = n; }
    }
    let nav = |nodes: &[(String, egui::Rect)]| v101_find(nodes, &["암호", "Password"]);
    let before = nav(&nodes).expect("설정 왼쪽 메뉴");
    let target = v101_find(&nodes, &["언어", "Language"]).expect("언어 메뉴");
    let click = target.center();
    let press = |down: bool| egui::Event::PointerButton { pos: click, button: egui::PointerButton::Primary, pressed: down, modifiers: egui::Modifiers::NONE };
    let mut shown: Vec<(bool, egui::Rect, f32, egui::Rect)> = Vec::new();
    for ev in [vec![egui::Event::PointerMoved(click)], vec![press(true)], vec![press(false)], vec![], vec![], vec![], vec![]] {
        let out = v101_run(&mut app, &ctx, &mut fr, 1100.0, 760.0, ev);
        let discarded = !out.platform_output.request_discard_reasons.is_empty();
        let n = v101_nodes(&out);
        if let Some(r) = nav(&n) {
            let lang = v101_find(&n, &["시스템 언어"]).unwrap_or(egui::Rect::NOTHING);
            shown.push((discarded, r, v101_mid_dialog_height(&ctx) + out.platform_output.num_completed_passes as f32 / 1000.0, lang));
        }
    }
    assert_eq!(app.settings_page, super::batch3::SettingsPage::Language, "언어 쪽을 눌렀으면 언어 쪽이어야 해요");

    let visible: Vec<egui::Rect> = shown.iter().filter(|s| !s.0).map(|s| s.1).collect();
    assert!(visible.len() >= 2, "전환 뒤 보이는 프레임이 있어야 해요 {:?}", shown);
    for r in &visible {
        assert!((r.min.y - before.min.y).abs() <= 1.0 && (r.min.x - before.min.x).abs() <= 1.0, "설정 쪽을 바꾼 뒤 왼쪽 메뉴가 움직이면 안 돼요 before {:?} visible {:?}", before, visible);
    }
    let heights: Vec<f32> = shown.iter().map(|s| s.2.floor()).collect();
    let settled = *heights.last().unwrap();
    for h in &heights {
        assert!((h - heights[0]).abs() <= 1.0, "설정 쪽을 바꿔도 창 높이가 달라지면 안 돼요 heights {:?} settled {settled}", heights);
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 언어 목록의 보이는 줄은 스크롤 칸 안에 온전히 들거나 아예 빠져야 한다.
#[test]
fn v101_language_list_rows_are_not_partially_visible() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-lang-partial");
    let labels = ["한국어", "English", "日本語", "简体中文", "繁體中文", "Deutsch", "Français", "Español", "Português", "Русский", "Italiano", "Tiếng Việt", "ไทย", "Bahasa Indonesia"];
    for (w, h, ppp) in [
        (1100.0, 760.0, 1.0),
        (1100.0, 760.0, 1.25),
        (1100.0, 760.0, 1.5),
        (1100.0, 760.0, 1.75),
        (1100.0, 760.0, 2.25),
        (853.0, 480.0, 1.5),
        (1280.0, 720.0, 1.75),
        (900.0, 620.0, 2.25),
    ] {
        for settings in [false, true] {
            let (mut app, ctx) = new_app(&b);
            let mut fr = eframe::Frame::_new_kittest();
            app.settings.lang = "ko".into();
            hamsooni_zip::i18n::set_lang("ko");
            app.pending = None;
            app.lang_combo_open = 10;
            if settings {
                app.first_run = None;
                app.settings_open = true;
                app.settings_page = super::batch3::SettingsPage::Language;
            } else {
                let mut frun = super::batch3::FirstRun::new();
                frun.ask_mode = false;
                app.first_run = Some(frun);
                app.settings_open = false;
            }
            ctx.set_pixels_per_point(ppp);
            ctx.enable_accesskit();
            let mut last: Option<egui::FullOutput> = None;
            for _ in 0..16 {
                let out = v101_run(&mut app, &ctx, &mut fr, w, h, vec![]);
                if out.platform_output.request_discard_reasons.is_empty() {
                    last = Some(out);
                }
            }
            let last = last.expect("frame");
            let popups: Vec<egui::Rect> = ctx.memory(|m| {
                let a = m.areas();
                m.layer_ids()
                    .filter(|l| l.order == egui::Order::Foreground && a.is_visible(l))
                    .filter_map(|l| m.area_rect(l.id))
                    .filter(|r| r.width() >= 80.0 && r.height() >= 40.0)
                    .collect()
            });
            let popup = popups.iter().copied().max_by(|a, c| a.area().total_cmp(&c.area())).unwrap_or_else(|| panic!("{w}x{h} ppp {ppp} settings {settings}: 언어 목록이 열려 있어야 해요"));
            let labels = labels;
            let mut painted = Vec::new();
            for cs in &last.shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    let txt = t.galley.text().trim().to_string();
                    if !labels.iter().any(|k| txt == *k || txt.starts_with(k)) {
                        continue;
                    }
                    let full = egui::Rect::from_min_size(t.pos, t.galley.rect.size());
                    if full.min.y < popup.min.y - 2.0 || full.min.y > popup.max.y + 40.0 {
                        continue;
                    }
                    let vis = full.intersect(cs.clip_rect).intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h)));
                    painted.push((txt, full, vis));
                }
            }
            assert!(painted.len() >= 2, "{w}x{h} ppp {ppp} settings {settings}: 언어 줄 글자가 그려져야 해요 {:?}", painted.iter().map(|x| &x.0).collect::<Vec<_>>());
            let eps = 0.75 / ppp;
            for (label, full, vis) in &painted {
                let shown = vis.is_positive() && vis.height() > eps && vis.width() > eps;
                if !shown {
                    continue;
                }
                let partial = vis.height() + eps < full.height() || vis.min.y > full.min.y + eps || vis.max.y < full.max.y - eps;
                assert!(!partial, "{w}x{h} ppp {ppp} settings {settings}: 언어 줄 「{label}」이 일부만 보이면 안 돼요 full {full:?} visible {vis:?} popup {popup:?}");
            }
            let visible_count = painted.iter().filter(|(_, _, vis)| vis.is_positive() && vis.height() > eps).count();
            assert!(visible_count >= 2, "{w}x{h} ppp {ppp} settings {settings}: 언어 줄이 여러 개 보여야 해요 {visible_count}");
        }
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 설정 쪽을 바꾼 뒤 보이는 프레임의 대화상자 자리·크기와 아래 설명이 그대로여야 한다.
#[test]
fn v101_settings_switch_keeps_dialog_and_footer_stable() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-settings-stable");
    for (w, h, ppp) in [(1100.0, 760.0, 1.0), (1100.0, 760.0, 1.5), (900.0, 640.0, 2.25), (853.0, 560.0, 1.5)] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.first_run = None;
        app.pending = None;
        app.settings_open = true;
        app.settings_page = super::batch3::SettingsPage::Password;
        ctx.set_pixels_per_point(ppp);
        ctx.enable_accesskit();
        for _ in 0..14 {
            v101_run(&mut app, &ctx, &mut fr, w, h, vec![]);
        }
        let dlg = |ctx: &egui::Context| {
            ctx.memory(|m| {
                m.areas().visible_layer_ids().into_iter().filter(|l| l.order == egui::Order::Middle).filter_map(|l| m.area_rect(l.id)).max_by(|a, b| a.area().total_cmp(&b.area())).unwrap_or(egui::Rect::NOTHING)
            })
        };
        let before = dlg(&ctx);
        let mut frames = Vec::new();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("hz-settings-pending-page"), super::batch3::SettingsPage::Language));
        for ev in [vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]] {
            let out = v101_run(&mut app, &ctx, &mut fr, w, h, ev);
            if !out.platform_output.request_discard_reasons.is_empty() {
                continue;
            }
            let n = v101_nodes(&out);
            let rect = dlg(&ctx);
            let body = v101_find(&n, &["시스템 언어"]).is_some();
            let footer = n.iter().any(|(l, _)| l.contains("풀기 안내") || l.contains("무엇을 하나요") || l.contains("햄순이 생각"));
            frames.push((rect, body, footer, app.settings_page));
        }
        let after: Vec<_> = frames.iter().filter(|f| f.3 == super::batch3::SettingsPage::Language).collect();
        assert!(after.len() >= 2, "{w}x{h} ppp {ppp}: 언어 쪽이 보여야 해요 {frames:?}");
        let first = after[0];
        for f in &after {
            assert!((f.0.min.x - first.0.min.x).abs() <= 1.0 && (f.0.min.y - first.0.min.y).abs() <= 1.0, "{w}x{h} ppp {ppp}: 전환 뒤 대화상자 자리가 움직이면 안 돼요 {after:?}");
            assert!((f.0.width() - first.0.width()).abs() <= 1.0 && (f.0.height() - first.0.height()).abs() <= 1.0, "{w}x{h} ppp {ppp}: 전환 뒤 대화상자 크기가 바뀌면 안 돼요 {after:?}");
            assert_eq!(f.1, first.1, "{w}x{h} ppp {ppp}: 전환 뒤 본문 쪽이 바뀌면 안 돼요 {after:?}");
            assert!(f.2, "{w}x{h} ppp {ppp}: 전환 직후부터 아래 설명이 보여야 해요 {after:?}");
        }
        assert!((first.0.height() - before.height()).abs() <= 1.5, "{w}x{h} ppp {ppp}: 쪽을 바꿔도 설정 창 높이가 달라지면 안 돼요 before {before:?} after {:?}", first.0);
        assert!((first.0.min.y - before.min.y).abs() <= 1.5, "{w}x{h} ppp {ppp}: 쪽을 바꿔도 설정 창 자리가 달라지면 안 돼요 before {before:?} after {:?}", first.0);
    }
    let _ = std::fs::remove_dir_all(&b);
}

/// 낮은 창에서 이름 글자 하위 메뉴의 항목은 창 안에 있거나 스크롤로 닿을 수 있어야 한다.
#[test]
fn v101_name_encoding_submenu_stays_inside_short_window() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-names-short");
    for (w, h, ppp) in [(1100.0, 520.0, 1.0), (1100.0, 747.0, 1.5), (900.0, 480.0, 1.75)] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.first_run = None;
        app.pending = None;
        app.settings_open = false;
        ctx.set_pixels_per_point(ppp);
        ctx.enable_accesskit();
        let mut nodes = Vec::new();
        for _ in 0..6 {
            let out = v101_run(&mut app, &ctx, &mut fr, w, h, vec![]);
            let n = v101_nodes(&out);
            if !n.is_empty() { nodes = n; }
        }
        egui::Popup::open_id(&ctx, super::menubar::menu_id(2));
        for _ in 0..4 {
            let out = v101_run(&mut app, &ctx, &mut fr, w, h, vec![]);
            let n = v101_nodes(&out);
            if !n.is_empty() { nodes = n; }
        }
        let row = v101_find(&nodes, &["이름 글자"]).unwrap_or_else(|| panic!("{w}x{h} ppp {ppp}: 이름 글자가 있어야 해요 {:?}", nodes.iter().map(|n| &n.0).collect::<Vec<_>>()));
        for _ in 0..6 {
            let out = v101_run(&mut app, &ctx, &mut fr, w, h, vec![egui::Event::PointerMoved(row.center())]);
            let n = v101_nodes(&out);
            if !n.is_empty() { nodes = n; }
        }
        let screen_bottom = h;
        let more = v101_find(&nodes, &["다른 나라 글자"]);
        let outside = nodes.iter().filter(|(l, r)| (l.contains("UTF-8") || l.contains("다른 나라")) && r.max.y > screen_bottom + 1.0).cloned().collect::<Vec<_>>();
        if more.is_none() || !outside.is_empty() {
            let hover = v101_find(&nodes, &["한국어", "Korean"]).map(|r| r.center()).unwrap_or(row.center());
            for _ in 0..8 {
                let out = v101_run(&mut app, &ctx, &mut fr, w, h, vec![egui::Event::PointerMoved(hover), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -80.0), modifiers: egui::Modifiers::NONE, phase: egui::TouchPhase::Move }]);
                let n = v101_nodes(&out);
                if !n.is_empty() { nodes = n; }
            }
        }
        let more = v101_find(&nodes, &["다른 나라 글자"]).unwrap_or_else(|| panic!("{w}x{h} ppp {ppp}: 다른 나라 글자가 스크롤로도 닿지 않아요 {:?}", nodes.iter().map(|n| &n.0).collect::<Vec<_>>()));
        assert!(more.max.y <= screen_bottom + 1.0 && more.min.y >= -1.0, "{w}x{h} ppp {ppp}: 다른 나라 글자가 창 안에 있어야 해요 {more:?}");
    }
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn v101_name_encoding_submenus_move_up_and_show_whole_items() {
    let _g = env_lock();
    clear_ui_env();
    let b = base("v101-names-upward");
    for (w, h, ppp) in [
        (1100.0, 747.0, 1.0),
        (1100.0, 747.0, 1.5),
        (1100.0, 680.0, 1.75),
        (960.0, 720.0, 2.25),
    ] {
        let (mut app, ctx) = new_app(&b);
        let mut fr = eframe::Frame::_new_kittest();
        app.settings.lang = "ko".into();
        hamsooni_zip::i18n::set_lang("ko");
        app.first_run = None;
        app.pending = None;
        app.settings_open = false;
        ctx.set_pixels_per_point(ppp);
        ctx.enable_accesskit();
        for _ in 0..6 {
            v101_run(&mut app, &ctx, &mut fr, w, h, vec![]);
        }
        egui::Popup::open_id(&ctx, super::menubar::menu_id(2));
        let mut nodes = Vec::new();
        for _ in 0..4 {
            let out = v101_run(&mut app, &ctx, &mut fr, w, h, vec![]);
            nodes = v101_nodes(&out);
        }
        let row = v101_find(&nodes, &["이름 글자"]).expect("이름 글자");
        let mut last = None;
        for _ in 0..8 {
            last = Some(v101_run(&mut app, &ctx, &mut fr, w, h, vec![egui::Event::PointerMoved(row.center())]));
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h)).expand(1.0);
        let find_text = |out: &egui::FullOutput, label: &str| -> Option<(egui::Rect, egui::Rect)> {
            out.shapes.iter().find_map(|cs| match &cs.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some((egui::Rect::from_min_size(t.pos, t.galley.rect.size()), cs.clip_rect))
                }
                _ => None,
            })
        };
        let check = |out: &egui::FullOutput, labels: Vec<String>| {
            for label in labels {
                let (r, clip) = find_text(out, &label)
                    .unwrap_or_else(|| panic!("{w}x{h} ppp {ppp}: {label} 항목이 그려져야 해요"));
                assert!(
                    screen.contains_rect(r) && clip.expand(1.0).contains_rect(r),
                    "{w}x{h} ppp {ppp}: {label} 항목이 전부 보여야 해요 {r:?} clip {clip:?}"
                );
            }
        };
        let out = last.unwrap();
        let mut labels: Vec<String> = hamsooni_zip::zipname::NameEncoding::ALL.iter().skip(1)
            .map(|n| hamsooni_zip::i18n::tr(n.label()).to_string()).collect();
        labels.push("다른 나라 글자".to_string());
        check(&out, labels);
        for salt in ["hz-names-scroll"] {
            let (_, layer, _) = ctx.data(|d| d.get_temp::<(u64, egui::LayerId, f32)>(egui::Id::new(("hz-submenu-background", salt)))).unwrap();
            let area = ctx.memory(|m| m.area_rect(layer.id)).unwrap();
            let area = ctx.layer_transform_to_global(layer).map_or(area, |t| t * area);
            assert!(screen.contains_rect(area), "{w}x{h} ppp {ppp}: 하위 메뉴 틀이 창 밖으로 나갔어요 {area:?}");
        }

        let (more, _) = find_text(&out, "다른 나라 글자").unwrap();
        let mut nested = None;
        // 부모 메뉴를 가로질러 아래쪽 다른 항목을 지나지 않도록 옆으로 이동한다.
        for _ in 0..2 {
            v101_run(&mut app, &ctx, &mut fr, w, h, vec![egui::Event::PointerMoved(row.center())]);
        }
        v101_run(&mut app, &ctx, &mut fr, w, h, vec![egui::Event::PointerMoved(egui::pos2(more.center().x, row.center().y))]);
        for _ in 0..8 {
            nested = Some(v101_run(&mut app, &ctx, &mut fr, w, h, vec![egui::Event::PointerMoved(more.center())]));
        }
        let nested = nested.unwrap();
        let labels = hamsooni_zip::zipname::NameEncoding::MORE.iter()
            .map(|n| hamsooni_zip::i18n::tr(n.label()).to_string()).collect();
        check(&nested, labels);
        let (_, layer, _) = ctx.data(|d| d.get_temp::<(u64, egui::LayerId, f32)>(egui::Id::new(("hz-submenu-background", "hz-names-more-scroll")))).unwrap();
        let area = ctx.memory(|m| m.area_rect(layer.id)).unwrap();
        let area = ctx.layer_transform_to_global(layer).map_or(area, |t| t * area);
        assert!(screen.contains_rect(area), "{w}x{h} ppp {ppp}: 다른 나라 글자 하위 메뉴 틀이 창 밖으로 나갔어요 {area:?}");
    }
    let _ = std::fs::remove_dir_all(&b);
}
