//! (5070 시험에서 찾은 작은 불편) 영구 시험 — 창 쪽
//! 4: 암호 창에서 직접 「취소」를 눌렀을 때 빨간 「풀지 못했어요」가 아니라 차분한 「취소했어요」
//! 1: 읽을 권한이 없는 압축 파일을 어떤 길로 열어도 압축 창이 아니라 이유가 나옴 (길과 겹치지 않는 길)
use super::*;
use hamsooni_zip::secret::Secret;

fn pw_zip(b: &Path, name: &str, pw: &str) -> PathBuf {
    let src = b.join(format!("src-{name}"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("글.txt"), "햄순이 ".repeat(500)).unwrap();
    let o = CompressOptions { password: Some(Secret::new(pw)), ..Default::default() };
    compress(&[src], &b.join(name), &o, &Control::new(), &TempRoot::at(b.join("mk"))).unwrap().output
}

fn text_of(app: &App) -> String {
    let n = app.notice.as_ref().expect("안내가 있어야 해요");
    format!("{} | {}", n.title, n.lines.join(" | "))
}

/// 암호 창 「취소」 하나뿐인 풀기: 빨간 오류가 아니라 「취소했어요」 (작업 표시줄도 빨강 아님)
#[test]
fn password_cancel_in_extract_is_calm_info_not_red_failure() {
    let _env = env_lock();
    let b = base("ux5-pwcancel");
    let a = pw_zip(&b, "a.zip", "pw-a");
    let (mut app, ctx) = new_app(&b);
    app.start_batch(&ctx, vec![a.clone()], hamsooni_zip::extract::Mode::Smart);
    wait_batch(&mut app, &ctx);
    assert!(matches!(&app.ask, Some(PwAsk { what: AskFor::Batch(..), .. })), "암호를 물어야 해요");
    app.ask = None;
    app.batch_pw_cancelled(&ctx, &a);
    wait_batch(&mut app, &ctx);
    assert!(app.batch.is_none() && app.ask.is_none());
    let n = app.notice.as_ref().unwrap();
    assert_eq!(n.kind, NoticeKind::Info, "{}", text_of(&app));
    assert_eq!(n.title, t!("취소했어요"));
    assert!(!text_of(&app).contains("풀지 못했어요"), "{}", text_of(&app));
    assert!(n.lines.iter().any(|l| l.contains("a.zip") && l.contains(t!("암호를 입력하지 않아 건너뛰었어요"))), "{}", text_of(&app));
    assert_eq!(taskbar_bar(None, Some(n.kind)), crate::taskbar::Bar::None);
    // 아무 파일도 안 풀렸고 폴더도 안 남음
    assert!(!b.join("a").exists());
    let _ = std::fs::remove_dir_all(&b);
}

/// 여럿을 풀다 모두 「취소」: 같은 차분한 안내. 하나라도 풀렸으면 예전처럼 「일부만 풀었어요」
#[test]
fn password_cancel_in_many_extracts_stays_calm_and_partial_stays_partial() {
    let _env = env_lock();
    let b = base("ux5-pwcancel-many");
    let a = pw_zip(&b, "a.zip", "pw-a");
    let c = pw_zip(&b, "c.zip", "pw-c");
    // 보관된 시험 파일 곁에 풀면 tests/fixtures 에 「pack」 폴더가 남으므로, 임시 폴더에 복사본을 두고 푼다
    let plain = b.join("plain.zip");
    std::fs::copy(fixture("plain.zip"), &plain).unwrap();
    let mode = hamsooni_zip::extract::Mode::Smart;
    // 둘 다 취소
    let (mut app, ctx) = new_app(&b);
    app.start_batch(&ctx, vec![a.clone(), c.clone()], mode);
    wait_batch(&mut app, &ctx);
    for p in [&a, &c] {
        assert!(matches!(&app.ask, Some(PwAsk { what: AskFor::Batch(q, _), .. }) if q == p), "{p:?} 암호를 물어야 해요");
        app.ask = None;
        app.batch_pw_cancelled(&ctx, p);
        wait_batch(&mut app, &ctx);
    }
    assert!(app.batch.is_none());
    let n = app.notice.as_ref().unwrap();
    assert_eq!((n.kind, n.title.as_str()), (NoticeKind::Info, t!("취소했어요")), "{}", text_of(&app));
    assert!(n.lines.iter().filter(|l| l.contains(".zip")).count() >= 2 && !n.lines.iter().any(|l| l.contains('⚠')), "{}", text_of(&app));
    // 하나는 풀리고 하나는 취소 → 일부만 풀었어요 (오류 아님, 예전과 같음)
    let (mut app, ctx) = new_app(&b);
    app.start_batch(&ctx, vec![plain, a.clone()], mode);
    wait_batch(&mut app, &ctx);
    app.ask = None;
    app.batch_pw_cancelled(&ctx, &a);
    wait_batch(&mut app, &ctx);
    let n = app.notice.as_ref().unwrap();
    assert_eq!((n.kind, n.title.as_str()), (NoticeKind::Ok, t!("일부만 풀었어요")), "{}", text_of(&app));
    let _ = std::fs::remove_dir_all(&b);
}

/// 진짜 실패(손상된 파일)는 취소 안내로 숨기지 않음: 여전히 빨간 「풀지 못했어요」
#[test]
fn real_failure_is_still_red_after_the_cancel_fix() {
    let _env = env_lock();
    let b = base("ux5-realfail");
    let bad = b.join("bad.zip");
    std::fs::write(&bad, b"PK\x03\x04 not really a zip, cut off").unwrap();
    let (mut app, ctx) = new_app(&b);
    app.start_batch(&ctx, vec![bad], hamsooni_zip::extract::Mode::Smart);
    wait_batch(&mut app, &ctx);
    app.ask = None;
    let n = app.notice.as_ref().expect("안내가 있어야 해요");
    assert_ne!(n.kind, NoticeKind::Info, "{}", text_of(&app));
    assert_ne!(n.title, t!("취소했어요"), "{}", text_of(&app));
    let _ = std::fs::remove_dir_all(&b);
}

/// 검사(풀지 않고 확인)에서 모두 취소해도 「문제가 있어요」가 아니라 「취소했어요」
#[test]
fn password_cancel_in_test_run_is_calm_too() {
    let _env = env_lock();
    let b = base("ux5-pwcancel-test");
    let a = pw_zip(&b, "a.zip", "pw-a");
    let (mut app, ctx) = new_app(&b);
    app.start_batch_test(&ctx, vec![a.clone()]);
    wait_batch(&mut app, &ctx);
    assert!(matches!(&app.ask, Some(PwAsk { what: AskFor::Batch(..), .. })), "암호를 물어야 해요");
    app.ask = None;
    app.batch_pw_cancelled(&ctx, &a);
    wait_batch(&mut app, &ctx);
    let n = app.notice.as_ref().unwrap();
    assert_eq!((n.kind, n.title.as_str()), (NoticeKind::Info, t!("취소했어요")), "{}", text_of(&app));
    assert!(!text_of(&app).contains("문제"), "{}", text_of(&app));
    let _ = std::fs::remove_dir_all(&b);
}

/// 읽을 권한이 없는 압축 파일: 탐색기 오른쪽 단추(바로 풀기·폴더로 풀기·검사)와 「열기」 길도 압축 창이 아니라 이유가 나옴
#[cfg(unix)]
#[test]
fn unreadable_archive_through_context_verbs_shows_reason() {
    use std::os::unix::fs::PermissionsExt;
    let _env = env_lock();
    let b = base("ux5-unreadable");
    let arc = b.join("locked.zip");
    std::fs::copy(fixture("plain.zip"), &arc).unwrap();
    std::fs::set_permissions(&arc, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert!(std::fs::File::open(&arc).is_err(), "시험 전제: 이 계정은 그 파일을 못 읽어야 함");
    let why = t!("권한이 없어서 파일을 읽거나 쓰지 못했어요. 보호된 폴더이거나 다른 프로그램이 쓰는 중일 수 있어요");
    let mode = hamsooni_zip::extract::Mode::Smart;
    for how in ["바로 풀기", "폴더로 풀기", "검사"] {
        let (mut app, ctx) = new_app(&b);
        app.pending = None;
        match how {
            "바로 풀기" => app.start_batch(&ctx, vec![arc.clone()], mode),
            "폴더로 풀기" => app.start_batch(&ctx, vec![arc.clone()], hamsooni_zip::extract::Mode::AlwaysFolder),
            _ => app.start_batch_test(&ctx, vec![arc.clone()]),
        }
        wait_batch(&mut app, &ctx);
        app.ask = None;
        let text = text_of(&app);
        assert!(text.contains(why), "{how}: 이유가 나와야 해요: {text}");
        assert!(app.pending.is_none() && app.easy.pack.is_none(), "{how}: 압축 창으로 넘어가면 안 됨");
        assert!(!b.join("locked").exists(), "{how}");
    }
    // 열기(두 번 눌러 열기)는 이유를 보여 주고 열린 것이 없음
    let (mut app, ctx) = new_app(&b);
    app.pending = None;
    app.open_args(&ctx, vec![arc.clone()]);
    assert!(app.listing.is_none() && app.pending.is_none());
    assert!(text_of(&app).contains(why), "{}", text_of(&app));
    std::fs::set_permissions(&arc, std::fs::Permissions::from_mode(0o644)).unwrap();
    let _ = std::fs::remove_dir_all(&b);
}

/// 같은 종류의 버그 점검: 사용자가 진행 창에서 직접 멈춘 다른 작업들(고치기·검사·바꾸기·미리보기·연결 프로그램으로 열기)도
/// 빨간 오류 카드가 아니라 차분한 「취소했어요」 안내여야 하고, 같은 말을 두 번 쓰지 않는다
#[test]
fn other_user_stops_are_calm_info_not_red_errors() {
    let _env = env_lock();
    let b = base("ux5-stops");
    let (mut app, ctx) = new_app(&b);
    let check = |app: &mut App, what: &str| {
        let n = app.notice.take().unwrap_or_else(|| panic!("{what}: 안내가 없어요"));
        assert_eq!(n.kind, NoticeKind::Info, "{what}: 취소는 오류(빨강)가 아니에요: {} | {:?}", n.title, n.lines);
        assert_eq!(taskbar_bar(None, Some(n.kind)), crate::taskbar::Bar::None, "{what}");
        assert!(n.title.contains(t!("취소했어요")), "{what}: {}", n.title);
        assert!(n.lines.iter().all(|l| l != t!("취소했어요")), "{what}: 같은 말을 두 번 쓰면 안 돼요: {:?}", n.lines);
    };
    app.on_repaired(Err(Error::Cancelled));
    check(&mut app, "고치기");
    app.on_tested(Err(Error::Cancelled));
    check(&mut app, "검사");
    app.on_modified(&ctx, Err(Error::Cancelled));
    check(&mut app, "넣기·지우기·이름 바꾸기");
    app.on_previewed(Err(Error::Cancelled));
    check(&mut app, "미리보기");
    app.on_opened_with(Err(Error::Cancelled));
    check(&mut app, "연결 프로그램으로 열기");
    // 진짜 실패는 그대로 빨강
    app.on_modified(&ctx, Err(Error::Format("x".into())));
    let n = app.notice.take().unwrap();
    assert_eq!(n.kind, NoticeKind::Error, "{}", n.title);
    assert_eq!(n.title, t!("바꾸지 못했어요 (원본은 그대로예요)"));
    let _ = std::fs::remove_dir_all(&b);
}
