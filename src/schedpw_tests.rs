//! 예약 백업 암호 — 영구 회귀·공격 시험 (schedule.rs 시험 모듈 안에서 돎: setup·at 을 같이 씀)
use super::tests::{at, setup};
use super::*;
use crate::schedpw::{self, fake_env, PwError};
use crate::secret::Secret;

const PW: &str = "햄순이-Backup-PW-9876!";

fn pw_sched(b: &std::path::Path, id: u32, sevenz: bool) -> Schedule {
    let src = b.join(format!("원본{id}"));
    std::fs::create_dir_all(src.join("속")).unwrap();
    std::fs::write(src.join("비밀 계약서.txt"), "내용 ".repeat(500)).unwrap();
    std::fs::write(src.join("속").join("사진.bin"), vec![7u8; 4000]).unwrap();
    let d = b.join(format!("보관{id}"));
    std::fs::create_dir_all(&d).unwrap();
    let mut s = Schedule::new(id, src, d, 0);
    s.sevenz = sevenz;
    s.pw = true;
    s.pwkey = schedpw::new_key_id();
    s.pwgen = 1;
    schedpw::store(id, &s.pwkey, s.pwgen, &Secret::new(PW)).unwrap();
    s
}

fn outputs(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// 폴더 전체(예약 폴더·보관 폴더·임시)에서 암호 평문(UTF-8·UTF-16LE) 찾기
fn find_plain(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let u8b = PW.as_bytes().to_vec();
    let u16b: Vec<u8> = PW.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut hit = vec![];
    let mut st = vec![root.to_path_buf()];
    while let Some(d) = st.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                st.push(p);
            } else if let Ok(b) = std::fs::read(&p) {
                if b.windows(u8b.len()).any(|w| w == u8b) || b.windows(u16b.len()).any(|w| w == u16b) {
                    hit.push(p);
                }
            }
        }
    }
    hit
}

#[test]
fn stored_password_roundtrips_and_is_not_plaintext_anywhere() {
    let _lang = crate::i18n::lang_lock();
    let b = setup("pw-plain");
    fake_env::set(None, None, None);
    let s = pw_sched(&b, 1, true);
    save(std::slice::from_ref(&s)).unwrap();
    let got = schedpw::for_schedule(&s).unwrap().unwrap();
    assert_eq!(got.as_bytes(), PW.as_bytes());
    let tmp = crate::tempdir::TempRoot::at(b.join("tmp"));
    let r = run(&s, at(2026, 12, 6, 12, 0), &tmp);
    assert_eq!(r.status, Status::Normal, "{}", r.message);
    assert!(r.message.contains("암호로 잠갔어요"), "{}", r.message);
    let txt = std::fs::read_to_string(dir().join("schedules.txt")).unwrap();
    assert!(txt.contains("pw=1") && !txt.contains(PW), "{txt}");
    assert!(find_plain(&b).is_empty(), "평문 암호가 남음: {:?}", find_plain(&b));
    set_test_dir(None);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn backups_open_only_with_the_password_and_7z_hides_names() {
    let _lang = crate::i18n::lang_lock();
    let b = setup("pw-open");
    fake_env::set(None, None, None);
    for (id, sevenz) in [(1, true), (2, false)] {
        let s = pw_sched(&b, id, sevenz);
        let tmp = crate::tempdir::TempRoot::at(b.join(format!("tmp{id}")));
        let r = run(&s, at(2026, 12, 6, 12, id as u8), &tmp);
        assert_eq!(r.status, Status::Normal, "{}", r.message);
        let out = outputs(&s.dests[0]);
        assert_eq!(out.len(), 1, "{out:?}");
        let pw = Secret::new(PW);
        let wrong = Secret::new("틀린 암호 12345");
        if sevenz {
            assert!(crate::open::open_archive(&out[0]).is_err(), "7Z 는 암호 없이 이름도 안 보여야 해요");
            assert!(crate::open::open_archive_with(&out[0], Some(&wrong)).is_err());
        } else {
            let l = crate::open::open_archive(&out[0]).unwrap();
            assert!(l.entries.iter().filter(|e| e.kind == crate::model::EntryKind::File).all(|e| e.encrypted), "ZIP 은 모든 파일이 잠겨야 해요");
        }
        let l = crate::open::open_archive_with(&out[0], Some(&pw)).unwrap();
        assert!(l.entries.iter().any(|e| e.path.contains("비밀 계약서.txt")));
        let dest = b.join(format!("풀기{id}"));
        let mut o = crate::extract::ExtractOptions::default();
        o.password = Some(wrong);
        assert!(crate::extract::extract(&out[0], &dest, &o, &crate::model::Control::new(), &tmp).is_err(), "틀린 암호로 풀리면 안 돼요");
        o.password = Some(pw);
        crate::extract::extract(&out[0], &dest, &o, &crate::model::Control::new(), &tmp).unwrap();
    }
    set_test_dir(None);
    let _ = std::fs::remove_dir_all(&b);
}

fn assert_stops_without_output(s: &Schedule, b: &std::path::Path, want: &str) {
    let tmp = crate::tempdir::TempRoot::at(b.join("tmp-stop"));
    let r = run(s, at(2026, 12, 6, 13, 0), &tmp);
    assert_eq!(r.status, Status::Failed, "{}", r.message);
    assert!(r.message.contains(want), "{} / {want}", r.message);
    assert!(outputs(&s.dests[0]).is_empty(), "암호 없이 백업이 만들어짐: {:?}", outputs(&s.dests[0]));
}

#[test]
fn other_user_other_pc_other_sid_stop_without_backup() {
    let _lang = crate::i18n::lang_lock();
    let b = setup("pw-other");
    fake_env::set(None, None, None);
    let s = pw_sched(&b, 1, true);
    fake_env::set(Some("남의 사용자"), None, None);
    assert!(matches!(schedpw::for_schedule(&s), Err(PwError::OtherPcOrUser)));
    assert_stops_without_output(&s, &b, "다른 PC나 다른 윈도우 사용자");
    fake_env::set(None, Some("다른-PC-0000"), None);
    assert!(matches!(schedpw::for_schedule(&s), Err(PwError::OtherPcOrUser)));
    assert_stops_without_output(&s, &b, "다른 PC나 다른 윈도우 사용자");
    fake_env::set(None, None, Some("S-1-5-21-1-2-3-1001"));
    assert!(matches!(schedpw::for_schedule(&s), Err(PwError::OtherPcOrUser)));
    fake_env::set(None, None, None);
    assert!(schedpw::for_schedule(&s).is_ok(), "원래 사용자·PC 로 돌아오면 다시 써요");
    set_test_dir(None);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn key_file_copy_swap_tamper_missing_and_pw_off_all_stop() {
    let _lang = crate::i18n::lang_lock();
    let b = setup("pw-tamper");
    fake_env::set(None, None, None);
    let s1 = pw_sched(&b, 1, true);
    let mut s2 = pw_sched(&b, 2, true);
    let k1 = schedpw::key_file(1);
    let k2 = schedpw::key_file(2);
    let orig2 = std::fs::read(&k2).unwrap();
    // 다른 예약의 키 파일을 복사해 넣음
    std::fs::copy(&k1, &k2).unwrap();
    assert!(matches!(schedpw::for_schedule(&s2), Err(PwError::Mismatch)));
    assert_stops_without_output(&s2, &b, "맞지 않아요");
    // 한 바이트 바꿈
    let mut t = orig2.clone();
    let n = t.len() - 3;
    t[n] ^= 0x5a;
    std::fs::write(&k2, &t).unwrap();
    assert!(matches!(schedpw::for_schedule(&s2), Err(PwError::Mismatch)));
    // 원래대로 + 세대 번호만 손으로 바꿈
    std::fs::write(&k2, &orig2).unwrap();
    s2.pwgen = 9;
    assert!(matches!(schedpw::for_schedule(&s2), Err(PwError::Mismatch)));
    s2.pwgen = 1;
    // 키 번호를 바꿈
    let mut s2k = s2.clone();
    s2k.pwkey = schedpw::new_key_id();
    assert!(matches!(schedpw::for_schedule(&s2k), Err(PwError::Mismatch)));
    // 예약 파일에서 pw=1 을 지움 (키 파일은 남음) → 암호 없이 만들지 않음
    let mut off = s1.clone();
    off.pw = false;
    assert!(matches!(schedpw::for_schedule(&off), Err(PwError::Tampered)));
    assert_stops_without_output(&off, &b, "예약 파일이 바뀐 것 같아요");
    // 키 파일이 없어짐
    std::fs::remove_file(&k1).unwrap();
    assert!(matches!(schedpw::for_schedule(&s1), Err(PwError::Missing)));
    assert_stops_without_output(&s1, &b, "저장된 암호 파일이 없어요");
    set_test_dir(None);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn schedules_file_text_round_trips_and_old_files_load_without_password() {
    let _lang = crate::i18n::lang_lock();
    let b = setup("pw-compat");
    fake_env::set(None, None, None);
    // 예전 판 예약 파일(암호 줄 없음)은 암호 꺼짐으로 그대로 읽히고, 다시 써도 글이 같다
    let old = Schedule::new(3, b.join("s"), b.join("d"), 0);
    let text_old = to_text(std::slice::from_ref(&old));
    assert!(!text_old.contains("pw=") && !text_old.contains("pwkey") && !text_old.contains("index_access"), "{text_old}");
    let back = parse(&text_old);
    assert_eq!(back.len(), 1);
    assert!(!back[0].pw && back[0].pwkey.is_empty() && back[0].pwgen == 0);
    assert_eq!(to_text(&back), text_old, "암호를 안 쓰는 예약의 글은 예전과 같아야 해요");
    // 암호를 쓰는 예약: 글에는 표시·키 번호·세대 번호만, 암호 없음
    let s = pw_sched(&b, 4, true);
    let t = to_text(std::slice::from_ref(&s));
    assert!(t.contains("pw=1") && t.contains(&format!("pwkey={}", s.pwkey)) && t.contains("pwgen=1") && !t.contains(PW), "{t}");
    let p = parse(&t);
    assert!(p[0].pw && p[0].pwkey == s.pwkey && p[0].pwgen == 1);
    // 키 파일을 지우는 동작
    forget_files(4);
    assert!(!schedpw::has_key_file(4));
    set_test_dir(None);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn debugger_attached_stops_without_unlocking_or_backup() {
    let _lang = crate::i18n::lang_lock();
    let b = setup("pw-debugger");
    fake_env::set(None, None, None);
    let s = pw_sched(&b, 1, true);
    fake_env::DEBUGGER.with(|d| d.set(true));
    assert!(matches!(schedpw::for_schedule(&s), Err(PwError::Debugger)));
    assert_stops_without_output(&s, &b, "디버거");
    fake_env::DEBUGGER.with(|d| d.set(false));
    assert!(schedpw::for_schedule(&s).unwrap().is_some());
    set_test_dir(None);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn av_hint_off_setting_round_trips_and_is_absent_by_default() {
    let d = crate::settings::Settings::default();
    assert!(!d.av_hint_off);
    assert!(!d.to_text().contains("av_hint_off"), "기본값은 파일에 적지 않아요");
    let mut s = d.clone();
    s.av_hint_off = true;
    let t = s.to_text();
    assert!(t.contains("av_hint_off=1"));
    assert!(crate::settings::Settings::parse(&t).av_hint_off);
    assert!(crate::settings::is_known_key("av_hint_off"));
}
