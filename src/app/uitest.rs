//! 화면 배치 시험용 훅과 창 크기 맞춤.
//! - `fit_viewport`: 시작할 때 모니터(작은 노트북 화면 + 배율)보다 창이 크면 줄여서 화면 안에 들어오게 한다 (항상 동작).
//! - 나머지는 환경 변수로만 켜지는 시험용: 평소에는 아무 일도 하지 않는다.
//!   HZ_UI_PPP=1.5 (배율 강제) · HZ_UI_SIZE=1280x800 (창 크기, 논리 점) · HZ_UI_SHOW=firstrun|firstrun1|firstrun2|firstrun2imp|firstrun3|settings|settingslang|firstrunlang|help|helpsecure|diag|compresszippw|compresssecure|compressaiexpert|compressaipub|compressaihid|about|license|terms|compress|convert|sfx|password|remove|removed|delete|drop|error|notice|notices|noticesbadge|noticeunclean|noticeuncleanbadge|open|confirmbig|confirmratio|damaged|edited|edited1|extractedskip|rescued|compresszipko|modifyzipinfo
//!   HZ_UI_SHOT=파일.png (그린 뒤 PNG 로 저장하고 끝냄) · HZ_UI_WHEEL=-N (찍기 전 본문을 N줄 아래로) · HZ_UI_SCROLL_TO=indexed (목차 칸이 보이게 본문을 맞춤)
use super::*;

pub(super) struct Hook {
    frame: u32,
    ppp: Option<f32>,
    size: Option<(f32, f32)>,
    show: Option<String>,
    shot: Option<PathBuf>,
    shot_sent: bool,
    fitted: bool,
    t0: std::time::Instant,
}

fn env_f(name: &str) -> Option<f32> {
    std::env::var(name).ok()?.trim().parse().ok()
}

impl Hook {
    pub(super) fn from_env() -> Self {
        let size = std::env::var("HZ_UI_SIZE").ok().and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
        });
        Hook {
            frame: 0,
            ppp: env_f("HZ_UI_PPP"),
            size,
            show: std::env::var("HZ_UI_SHOW").ok(),
            shot: std::env::var_os("HZ_UI_SHOT").map(PathBuf::from),
            shot_sent: false,
            fitted: false,
            t0: std::time::Instant::now(),
        }
    }

    /// 시험 장면 이름이 이것인가 (HZ_UI_SHOW)
    pub(super) fn shows(&self, name: &str) -> bool {
        self.show.as_deref() == Some(name)
    }

    fn active(&self) -> bool {
        self.ppp.is_some() || self.size.is_some() || self.show.is_some() || self.shot.is_some()
    }
}

impl App {
    pub(super) fn ui_hook(&mut self, ctx: &egui::Context) {
        let mut hk = std::mem::replace(&mut self.hook, Hook::from_env_inert());
        hk.frame += 1;
        let f = hk.frame;
        // 배율은 첫 프레임에, 창 크기는 배율이 적용된 다음(3번째 프레임)에 준다: 크기 명령은 '지금 배율'의 점 단위로 해석되기 때문
        if f == 1 {
            if let Some(p) = hk.ppp {
                ctx.set_pixels_per_point(p);
            }
        }
        if f == 3 {
            if let Some((w, h)) = hk.size {
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(w.min(MIN_W), h.min(MIN_H))));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
            }
        }
        if hk.size.is_none() && !hk.fitted && f >= 2 {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                hk.fitted = true;
                fit_viewport(ctx, m, self.quick.is_some());
            }
        }
        if hk.active() {
            ctx.request_repaint();
        }
        if f == 6 {
            hk.t0 = std::time::Instant::now();
            if let Some(s) = hk.show.clone() {
                self.show_scenario(ctx, &s);
            }
        }
        // HZ_UI_WHEEL=-N : 장면이 뜬 뒤 찍기 전에 본문을 N줄 아래로 굴려, 작은 화면에서 아래 칸을 찍는다
        if (7..=13).contains(&f) {
            if let Some(dy) = std::env::var("HZ_UI_WHEEL").ok().and_then(|v| v.parse::<f32>().ok()) {
                // 창 정중앙은 작은 화면에서 아래 고정 줄 위라, 본문 위쪽(제목 아래)에 둔다
                let rect = ctx.content_rect();
                let pos = egui::pos2(rect.center().x, rect.top() + (rect.height() * 0.28).max(72.0));
                ctx.input_mut(|i| {
                    i.events.push(egui::Event::PointerMoved(pos));
                    i.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, dy),
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    });
                });
            }
        }
        if let (Some(_), true, false) = (&hk.shot, f >= 14 && hk.t0.elapsed() > Duration::from_millis(1500), hk.shot_sent) {
            hk.shot_sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let evs = ctx.input(|i| i.events.clone());
        for e in evs {
            if let egui::Event::Screenshot { image, .. } = e {
                if let Some(p) = &hk.shot {
                    let _ = save_png(p, &image);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        self.hook = hk;
    }

    pub(super) fn show_scenario(&mut self, ctx: &egui::Context, s: &str) {
        if let Ok(v) = std::env::var("HZ_UI_CLOCK") {
            let pref = match v.trim() {
                "12" => hamsooni_zip::clockfmt::ClockPref::Hours12,
                "24" => hamsooni_zip::clockfmt::ClockPref::Hours24,
                "auto" => hamsooni_zip::clockfmt::ClockPref::Auto,
                _ => self.settings.clock_pref,
            };
            self.settings.clock_pref = pref;
            hamsooni_zip::clockfmt::apply(pref);
        }
        // "open+menu3" 처럼 + 로 이어 여러 장면을 차례로
        if let Some((a, b)) = s.split_once('+') {
            self.show_scenario(ctx, a);
            self.show_scenario(ctx, b);
            return;
        }
        let long = format!("압축 파일을 읽을 수 없어요: 아주 긴 오류 문장이 한 줄로 이어지면 창 밖으로 넘칠 수 있어요 {a0}", a0 = r"C:\Users\아주긴사용자이름\Documents\아주 긴 폴더 이름\또 다른 폴더\파일.zip");
        // 첫 실행 안내는 firstrun 장면에서만
        if !s.starts_with("firstrun") {
            self.first_run = None;
        }
        match s {
            "firstrun" | "firstrun1" | "firstrun2" | "firstrun2imp" | "firstrun3" => {
                let mut fr = batch3::FirstRun::new();
                fr.step = match s { "firstrun1" => 1, "firstrun2" | "firstrun2imp" => 2, "firstrun3" => 3, _ => 0 };
                if s == "firstrun2imp" {
                    fr.assoc[0] = true;
                    fr.assoc[2] = true;
                    fr.imported = Some(2);
                }
                self.first_run = Some(fr);
            }
            // 첫 실행 모드 묻기, 쉬운 모드 화면·압축하기 창·손상 안내
            "firstrunmode" => {
                let mut fr = batch3::FirstRun::new();
                fr.ask_mode = true;
                fr.mode_page = true;
                self.first_run = Some(fr);
            }
            // 시안(모드 따로 한 단계) 사진용: 모드를 물을 때 단계별 (0 언어, 1 모드, 2 테마, 3 파일 연결, 4 이용 조건)
            "firstrunmode0" | "firstrunmode1" | "firstrunmode2" | "firstrunmode3" | "firstrunmode4" => {
                let mut fr = batch3::FirstRun::new();
                fr.ask_mode = true;
                let n: u8 = s["firstrunmode".len()..].parse().unwrap_or(0);
                fr.step = n.saturating_sub(1);
                fr.mode_page = n == 1;
                self.first_run = Some(fr);
            }
            "easy" => self.settings.mode = hamsooni_zip::settings::UiMode::Easy,
            "easypack" => {
                self.settings.mode = hamsooni_zip::settings::UiMode::Easy;
                let dir = std::env::temp_dir().join("hz-uitest-easy");
                let _ = std::fs::create_dir_all(dir.join("여행 사진"));
                self.easy.pack = Some(easy::EasyPack { inputs: vec![dir.join("여행 사진")], sevenz: true, mail: true });
            }
            "easydamaged" => {
                self.settings.mode = hamsooni_zip::settings::UiMode::Easy;
                let mode = hamsooni_zip::extract::Mode::Smart;
                self.batch = Some(Batch { queue: VecDeque::new(), total: 1, placed: vec![], ok: 0, failed: vec![], rows: Default::default(), notes: vec![], pw: None, keep_pw: true, pw_typed_for: None, carried_failed: false, test: false, easy: true, into: None, picked: None });
                let item = BatchItem { path: PathBuf::from("C:\\Users\\USER\\Downloads\\사진 모음.zip"), mode };
                self.offer_confirm(&Error::Damaged("사진 3.jpg".into()), safety::Then::Batch(item), true);
            }
            // 압축 설정 창의 「햄순이 생각 」 칸 (메일용 20MB 를 고른 상태 / 사진이 많은 상태)
            "idea" | "ideamedia" => {
                self.settings.idea_pane = true;
                self.compress_paths(ctx, vec![PathBuf::from("C:\\Users\\USER\\Documents\\여행 사진")]);
                if let Some(pc) = &mut self.pending {
                    pc.est.frozen = true;
                    let media = s == "ideamedia";
                    pc.est.result = Some(Some(hamsooni_zip::sizeguess::Estimate { low: 38 << 20, high: 46 << 20, original: if media { 5 << 30 } else { 120 << 20 }, files: 214, secs: 4, media_heavy: media, kind_only: false }));
                    if !media {
                        idea::apply(pc, idea::Purpose::Mail);
                    }
                }
            }
            "settings" => self.settings_open = true,
            "settingsidea" => {
                self.settings_open = true;
                self.settings.settings_idea = true;
                self.settings.settings_idea_set = true;
                self.settings_page = super::batch3::SettingsPage::Theme;
                self.settings_idea_text = super::settings_idea::Text {
                    title: t!("글자 크기").into(),
                    what: t!("기본 글자 크기예요.").into(),
                    when: t!("처음 설치하면 이 크기예요. 대부분의 화면에 맞춰져 있어요.").into(),
                    default: t!("기본값이에요.").into(),
                };
            }
            // 「풀기」 쪽의 기본 설명 (필요한 용량 여유분·남은 임시 파일·조각 안내)
            "settingsidea-extract" => {
                self.settings_open = true;
                self.settings.settings_idea = true;
                self.settings.settings_idea_set = true;
                self.settings_page = super::batch3::SettingsPage::Extract;
            }
            "mainleft" => {
                self.left_open = Some(true);
            }
            "settingsparked" => {
                self.settings_open = true;
                self.thread_warn = None;
                self.settings.mode = hamsooni_zip::settings::UiMode::Easy;
                self.settings.expert_tune = hamsooni_zip::expert::Tune { confirm_big_gb: 8, doc_preview: true, ..hamsooni_zip::expert::Tune::default() };
                self.settings.tidy_tune = hamsooni_zip::tidy::Tune { depth: 7, max_found: 12_000, net_slow: false, timeout_s: 5 };
                self.settings.set_sched_ok_notify(true);
            },
            // 설정 초기화·내보내기 확인·가져오기 비교
            "setreset" => {
                self.settings.theme = hamsooni_zip::settings::ThemeColor::Blue;
                self.settings.receipt = 2;
                self.settings.name_date = true;
                self.settings.font_size = 2;
                self.setmove.reset = Some(true);
            }
            "setexport" => self.setmove.export = true,
            "setimport" => {
                let sample = "hzset = 1\nmade_build = 99999\nmode = \"normal\"\n[look]\ntheme = \"green\"\nbrightness = \"dark\"\n[compress]\nlevel = \"max\"\nthreads = 64\nverify_after = false\nname_with_date = true\nzip_encryption = \"zipcrypto\"\ndelete_source = true\nsparkles = 3\n[extract]\nauto_open = true\n";
                self.open_import_text(sample, "work-pc.hzset".into());
            }
            // 메뉴·도구 막대
            "menu0" | "menu1" | "menu2" | "menu3" | "menu4" => {
                let i = s[4..].parse::<usize>().unwrap_or(0);
                egui::Popup::open_id(ctx, menubar::menu_id(i));
            }
            "tbmore" => egui::Popup::open_id(ctx, egui::Id::new("hz-tb-more")),
            "tbextract" => egui::Popup::open_id(ctx, egui::Id::new("hz-tb-extract")),
            "tbcompress" => egui::Popup::open_id(ctx, egui::Id::new("hz-tb-compress")),
            "tiptest" => self.ui_tip = Some(menubar::Tb::Test),
            "helptoolbar" => self.open_help(Some("toolbar")),
            "helpscreeninfo" => self.open_help(Some("screeninfo")),
            "compareask" => {
                self.compare_scene("comparediff");
                egui::Popup::open_id(ctx, egui::Id::new(("cmp-ask", 2usize)));
            }
            "tipextract" => self.ui_tip = Some(menubar::Tb::Extract),
            // xx: 악성코드 검사 결과
            "avscan" | "avscanclean" => {
                use hamsooni_zip::avscan::{Item, Outcome, Report, Skip};
                let mut items = vec![
                    Item { path: "설치 파일/아주 긴 이름의 설치 프로그램 setup_2026_최종_정말최종.exe".into(), size: 48_000_000, outcome: Outcome::Detected },
                    Item { path: "스크립트/자동 실행.ps1".into(), size: 2_000, outcome: Outcome::Blocked },
                    Item { path: "비밀/암호 걸린 문서.docx".into(), size: 90_000, outcome: Outcome::Skipped(Skip::Encrypted) },
                    Item { path: "큰 디스크 이미지.vhdx".into(), size: 6 << 30, outcome: Outcome::Skipped(Skip::TooBig) },
                    Item { path: "망가진 사진.jpg".into(), size: 3_000_000, outcome: Outcome::Skipped(Skip::Failed(t!("손상돼서 읽지 못했어요").into())) },
                ];
                if s == "avscanclean" {
                    items.clear();
                }
                for i in 0..40 {
                    items.push(Item { path: format!("문서/보고서 {i}.pdf"), size: 100_000, outcome: Outcome::Clean });
                }
                let report = Report { items, engine: "Microsoft Defender Antivirus".into(), bytes: 1 << 30, cancelled: false };
                self.avscan = Some(avscan_ui::AvWin { archive: "2026 받은 자료 모음.zip".into(), report, filter: 0, copied: false });
            }
            "avscanunavailable" => self.on_avscanned("x.zip".into(), avscan_ui::AvResult::Unavailable(t!("이 PC 에서는 백신 검사(AMSI)를 쓸 수 없어요. 백신이 꺼져 있거나 AMSI 를 지원하지 않아요").into())),
            "receiptsame" | "receiptdiff" | "receiptbad" | "receiptmissing" => {
                use hamsooni_zip::receipt::Check;
                let c = match s {
                    "receiptsame" => Check::Same,
                    "receiptdiff" => Check::Differs(vec!["2026 납품 자료_최종본.zip".into()]),
                    "receiptmissing" => Check::Missing(vec!["2026 납품 자료_최종본.zip".into()]),
                    _ => Check::Unreadable,
                };
                self.on_receipt_checked_pub(PathBuf::from("2026 납품 자료_최종본.zip.압축영수증.txt"), c);
                if std::env::var_os("HZ_NO_RECEIPT_INFO").is_none() {
                    batch3::OPEN_RECEIPT_INFO.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            "settingstidy" => {
                // 상세 모드의 정리 세부 조정 (큰 값 → 빨간 줄)
                self.settings_open = true;
                self.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                self.settings.tidy_tune = hamsooni_zip::tidy::Tune { depth: 8, max_found: 20_000, net_slow: true, timeout_s: 2 };
                self.settings_jump_tidy = true;
            }
            "delallownet" | "delallowusb" => {
                // 「…지우기 막기」를 끄기 전 설명 창
                self.settings_open = true;
                self.settings_jump_tidy = true;
                self.del_allow_ask = Some(if s == "delallownet" { super::batch3::DelAllow::Net } else { super::batch3::DelAllow::Usb });
            }
            "settingstidymode" => {
                // 정리 칸 (모드는 settings.txt 그대로: 쉬운·일반에서 NAS·USB 줄 보기)
                self.settings_open = true;
                self.settings_jump_tidy = true;
            }
            "settingsthreads" => {
                self.settings_open = true;
                self.thread_warn = None;
                self.settings.threads = 3;
                batch3::SCROLL_TO_THREADS.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            "settingsthreadwarn" => {
                self.settings_open = true;
                self.settings.mode = hamsooni_zip::settings::UiMode::Normal;
                self.settings.threads = 64;
                self.thread_warn = Some((64, 8));
                batch3::SCROLL_TO_THREADS.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            "settingslang" => {
                self.settings_open = true;
                self.lang_combo_open = 30;
            }
            "firstrunlang" => {
                self.first_run = Some(batch3::FirstRun::new());
                self.lang_combo_open = 30;
            }
            "help" => self.open_help(None),
            "helpstart" => self.open_help(Some("start")),
            "helpcompress" => self.open_help(Some("compress")),
            "helpextract" => self.open_help(Some("extract")),
            "helppwsplit" => self.open_help(Some("pwsplit")),
            "helptidy" => self.open_help(Some("tidy")),
            // ---- 미리 보기 창 (가짜 상태로 글자 잘림만 본다)
            "repaired" => {
                use hamsooni_zip::results::{Row, Status, Why};
                let rows = vec![
                    Row::new("사진/2024 여행/아주 긴 이름의 사진 파일 0001.jpg", Status::Ok, Why::None),
                    Row::new("문서/아주 긴 이름의 보고서 최종 진짜 최종.docx", Status::Failed, Why::Crc),
                    Row::new("동영상/끝이 잘린 아주 긴 이름의 동영상.mp4", Status::Failed, Why::Truncated),
                ];
                let r = hamsooni_zip::ziprepair::RepairReport { out: Some(PathBuf::from("C:\\Users\\USER\\Downloads\\아주 긴 이름의 망가진 압축 파일 (고침).zip")), found: 1234, kept: 1232, dropped: 2, unverified: 3, had_central: false, nothing_wrong: false, stop_reason: None, rows, missing_piece: None };
                self.on_repaired(Ok(r));
            }
            // 고칠 곳 없음 + 암호 걸린 항목은 확인 못 함
            "repairednopw" => {
                let r = hamsooni_zip::ziprepair::RepairReport { found: 12345, kept: 12345, unverified: 12000, had_central: true, nothing_wrong: true, ..Default::default() };
                self.on_repaired(Ok(r));
            }
            "previewtext" | "previewimage" | "previewpw" | "previewdocpw" | "previewbig" | "previewother" => self.pv_scene(ctx, s),
            "helpupdates" => {
                self.open_help(None);
                self.help_tab = 1;
            }
            "aboutname" => {
                self.about_open = true;
                self.story_default = true;
                self.desk_refresh();
            }
            "props" => {
                self.props_win = Some(hamsooni_zip::props::Props { files: 1234, folders: 56, unpacked: 5_400_000_000, unknown_size: 3, packed: 1_200_000_000, encrypted: 7, comment: Some("아주 긴 주석 글입니다. 한 줄이 길어져도 창 밖으로 넘치지 않고 줄이 바뀌어야 해요. ".repeat(6)) });
            }
            "progresspaused" => {
                self.show_scenario(ctx, "progress");
                if let Some(j) = &self.job {
                    j.ctl.set_paused(true);
                }
            }
            "progress" => {
                // 진행 막대 + 속도·남은 시간 (가짜 작업: 보내는 쪽을 살려 둬서 끝나지 않게)
                let (tx, rx) = std::sync::mpsc::channel();
                std::mem::forget(tx);
                let ctl = hamsooni_zip::model::Control::new();
                ctl.set_total(800 << 20);
                ctl.add_done(296 << 20);
                // 세부 단계 회색 줄 (파일 쓰는 중 1234/5000)
                ctl.set_step(hamsooni_zip::model::Step::Write);
                ctl.files_total.store(5000, std::sync::atomic::Ordering::Relaxed);
                ctl.files_done.store(1234, std::sync::atomic::Ordering::Relaxed);
                let started = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(12)).unwrap_or_else(std::time::Instant::now);
                self.job = Some(Job { rx, ctl, label: hamsooni_zip::t!("푸는 중… {name}", name = "사진 모음.zip"), kind: "extract", started, step_view: StepView::default(), meter: RateMeter::default() });
            }
            "helpsecure" => self.open_help(Some(batch3::HELP_SECURE)),
            "helpreceipt" => self.open_help(Some(batch3::HELP_RECEIPT)),
            "helpsafety" => self.open_help(Some("safety")),
            "helpsmart" => self.open_help(Some("smart")),
            "helpcleaninfo" => self.open_help(Some("cleaninfo")),
            "helpresults" => self.open_help(Some("results")),
            "diag" => self.begin_diag_preview(ctx),
            // 나눠 압축 확인 창 (메일용, 아주 많을 때 대안 한 줄)
            "splitask" => {
                self.compress_paths(ctx, vec![PathBuf::from("C:\\Users\\USER\\Videos\\여행 영상")]);
                if let Some(mut pc) = self.pending.take() {
                    pc.split = SplitChoice::Email;
                    pc.est.frozen = true;
                    self.split_ask = Some(splitask::SplitAsk { pc, max: 42, mail: true });
                }
            }
            "sendcheck" => {
                self.compress_paths(ctx, vec![PathBuf::from("C:\\Users\\USER\\Documents\\보낼 자료")]);
                if let Some(mut pc) = self.pending.take() {
                    idea::apply(&mut pc, idea::Purpose::Mail);
                    pc.est.frozen = true;
                    let f = hamsooni_zip::sendcheck::Findings { runnable: vec!["설치 도우미.exe".into(), "정리하기.bat".into(), "견적서 매크로.docm".into()], runnable_total: 11, partial: true, no_password: true, big: Some(240 << 20) };
                    self.send_check = Some(sendcheck_ui::SendCheck { pc, f });
                }
            }
            "compresszippw" | "compresssecure" => {
                let inputs = vec![PathBuf::from("C:\\Users\\USER\\Documents\\보고서 폴더")];
                self.compress_paths(ctx, inputs);
                if let Some(pc) = &mut self.pending {
                    pc.use_pw = true;
                    pc.pw = PwField("secret".into());
                    pc.pw2 = PwField("secret".into());
                    pc.format = if s == "compresssecure" { Format::SevenZ } else { Format::Zip };
                }
            }
            "about" => {
                self.about_open = true;
                self.desk_refresh();
            }
            #[cfg(not(feature = "store"))]
            "aboutdl" | "abouttmp" => {
                self.about_open = true;
                self.desk_refresh();
                self.exe_place = Some(if s == "aboutdl" { desktop::Place::Downloads } else { desktop::Place::Temp });
            }
            "mascot" => {
                self.about_open = true;
                self.desk_refresh();
                for _ in 0..5 {
                    self.mascot_click(ctx);
                }
            }
            "license" => {
                self.about_open = true;
                self.license_open = true;
                self.desk_refresh();
            }
            "terms" => {
                self.about_open = true;
                self.terms_open = true;
                self.desk_refresh();
            }
            "compress" | "compress7z" | "compressai" | "compressaiexpert" | "compressaipub" | "compressaihid" | "compresspw" | "compresssend" | "compresssendbad" | "compressdev" | "compressname" | "compressest" | "compressestzero" | "compressestmail" | "compressestmedia" | "compressestnone" | "compressesting" | "compressreceipt" | "compressexpert" => {
                // 전문가 모드 압축 창 (7Z 최대 + 암호)
                if s == "compressexpert" || s == "compressaiexpert" || s == "compressaipub" || s == "compressaihid" {
                    self.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                }
                let inputs = vec![PathBuf::from("C:\\Users\\USER\\Documents\\아주 긴 이름의 프로젝트 폴더 이름입니다")];
                self.compress_paths(ctx, inputs);
                if let Some(pc) = &mut self.pending {
                    if s == "compressexpert" {
                        pc.format = Format::SevenZ;
                        pc.level = Level::Max;
                        pc.use_pw = true;
                    }
                    if s == "compress7z" {
                        pc.format = Format::SevenZ;
                    }
                    if s == "compressai" || s == "compressaiexpert" || s == "compressaipub" || s == "compressaihid" {
                        pc.format = Format::Zip;
                        pc.ai_zip = true;
                    }
                    if s == "compressaipub" {
                        pc.use_pw = true;
                        pc.pw = PwField("secret".into());
                        pc.pw2 = PwField("secret".into());
                        pc.ai_index_access = Some(hamsooni_zip::compress::AiIndexAccess::Public);
                        pc.ai_memo = t!("목차 공개를 고르면, 암호를 모르더라도 목차와 메모가 보여요.").to_string();
                    }
                    if s == "compressaihid" {
                        pc.use_pw = true;
                        pc.pw = PwField("secret".into());
                        pc.pw2 = PwField("secret".into());
                        pc.ai_index_access = Some(hamsooni_zip::compress::AiIndexAccess::Hidden);
                        pc.ai_index_always = true;
                    }
                    // 화면 시험: 메모 글자 수를 지정해 묶음 표시(1.234 / 5.000 등)를 찍기
                    if let Some(n) = std::env::var("HZ_UI_MEMO_CHARS").ok().and_then(|v| v.parse::<usize>().ok()) {
                        let n = n.min(hamsooni_zip::compress::AI_MEMO_MAX);
                        let mut m = pc.ai_memo.clone();
                        if m.chars().count() < n {
                            m.push(' ');
                            m.push_str(&"m".repeat(n.saturating_sub(m.chars().count())));
                        }
                        pc.ai_memo = m.chars().take(n).collect();
                    }
                    // plan2 3: 크기 가늠 줄 (화면 시험은 실제로 가늠하지 않음)
                    pc.est.frozen = true;
                    let est = |low: u64, high: u64, original: u64, secs: u64, media: bool, kind: bool| hamsooni_zip::sizeguess::Estimate { low, high, original, files: 1234, secs, media_heavy: media, kind_only: kind };
                    match s {
                        "compressest" => {
                            pc.est.result = Some(Some(est(1_181_116_006, 1_395_864_371, 2_576_980_377, 31, false, false)));
                            pc.split = SplitChoice::Mb100;
                        }
                        "compressestzero" => {
                            // 원본 0 B 가 안내문에 안 보이게 (시험·사진)
                            pc.est.result = Some(Some(est(921, 1024, 0, 2, false, false)));
                        }
                        "compressestmail" => pc.est.result = Some(Some(est(61_000_000, 74_000_000, 80_000_000, 3, false, false))),
                        "compressestmedia" => pc.est.result = Some(Some(est(3_400_000_000, 6_300_000_000, 4_900_000_000, 5400, true, true))),
                        "compressestnone" => pc.est.result = Some(None),
                        "compressesting" => pc.est.fake_running(),
                        "compressreceipt" => {
                            pc.format = Format::SevenZ;
                            pc.use_pw = true;
                            pc.hide_names = true;
                            pc.receipt = 2;
                            batch3::SCROLL_TO_RECEIPT.store(true, std::sync::atomic::Ordering::Relaxed);
                            batch3::OPEN_RECEIPT_INFO.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        _ => {}
                    }
                    if s == "compressname" {
                        pc.name_hint = Some(hamsooni_zip::namesuggest::Parts { core: Some("제주도 가족 여행 첫째 날 오후".into()), kind: Some(t!("사진").into()), period: Some("2019-03".into()) });
                        pc.name_pick = true;
                        pc.name_date = true;
                    }
                    if s == "compressdev" {
                        use hamsooni_zip::devdirs::DevDir;
                        let mk = |rel: &str, kind: &'static str| DevDir { rel: rel.into(), abs: PathBuf::from(rel), kind };
                        pc.dev = vec![mk("프로젝트/.git", ".git"), mk("프로젝트/node_modules", "node_modules"), mk("프로젝트/web/node_modules", "node_modules"), mk("프로젝트/target", "target"), mk("프로젝트/py/.venv", ".venv"), mk("프로젝트/src/__pycache__", "__pycache__")];
                        pc.dev_cut = true;
                        pc.dev_exclude = true;
                    }
                    if s.starts_with("compresssend") {
                        idea::apply(pc, idea::Purpose::Mail);
                        if s == "compresssendbad" {
                            pc.split = SplitChoice::Custom;
                            pc.custom_mb = "x".into();
                        }
                    }
                    if s == "compresspw" {
                        pc.use_pw = true;
                        pc.pw = PwField("secret".into());
                        pc.pw2 = PwField("secre".into());
                        pc.split = SplitChoice::Custom;
                        pc.custom_mb = "x".into();
                    }
                }
            }
            "convert" | "sfx" => {
                let path = PathBuf::from("C:\\Users\\USER\\Documents\\아주 긴 이름의 자료.zip");
                self.pending = Some(PendingCompress {
                    inputs: vec![path.clone()],
                    format: if s == "sfx" { Format::Zip } else { Format::SevenZ },
                    method: if s == "sfx" { Method::Deflate } else { self.method },
                    level: self.level,
                    pw: PwField::default(),
                    pw2: PwField::default(),
                    use_pw: false,
                    solid: true,
                    hide_names: true,
                    split: SplitChoice::None,
                    custom_mb: "100".into(),
                    convert_from: Some(path),
                    sfx: s == "sfx",
                    legacy_names: self.legacy_names,
                    zip_crypto: false,
                    ai_zip: false,
            ai_index_access: None,
            ai_memo: String::new(),
            ai_index_always: false,
                    clean_info: self.settings.clean_info,
                    clean_items: self.settings.clean_items,
                    fast: self.settings.fast,
                    keep_compressed: self.settings.keep_compressed,
                    name_date: self.settings.name_date,
                    send: false,
                            dev: Vec::new(),
                    dev_cut: false,
                    dev_exclude: false,
                    name_hint: None,
                    name_pick: false,
            est: Default::default(),
            receipt: 0,
            receipt_pw_ok: false,
            receipt_ask: None,
            mail: self.settings.mail_kind(),
            save_to: self.settings.save_default.clone(),
                });
            }
            "open" => {
                // 빌드한 PC 의 경로(CARGO_MANIFEST_DIR)를 exe 에 넣지 않으려고 실행 때 환경 변수로 받음 (재현 빌드에서 찾음)
                if let Some(fixture) = std::env::var_os("HZ_UI_AUDIT_ARCHIVE").map(PathBuf::from).filter(|p| p.is_file()) {
                    self.open_path(ctx, fixture);
                }
            }
            "password" => self.ask = Some(PwAsk { what: AskFor::Retry, input: PwField::default(), wrong: true }),
            #[cfg(not(feature = "store"))]
            "remove" => {
                self.remove_open = true;
                self.remove_report = None;
            }
            #[cfg(not(feature = "store"))]
            "removed" => {
                self.remove_open = true;
                self.remove_report = Some(vec![t!("• 바탕화면/시작 메뉴의 바로가기").into(), t!("• 설치된 앱·기본 앱 목록 등록과 설치된 복사본(설치했다면)").into()]);
            }
            #[cfg(not(feature = "store"))]
            "update" => self.upd = Some(std::cmp::Ordering::Greater),
            #[cfg(not(feature = "store"))]
            "newhome" => self.newhome = true,
            #[cfg(not(feature = "store"))]
            "downgrade" => {
                self.upd = Some(std::cmp::Ordering::Less);
                self.downgrade_ask = true;
            }
            "renameone" => self.rename_ui = Some(rename_ui::RenameUi::One { path: "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 이름이 매우 깁니다 1.txt".into(), text: "아주 긴 폴더 이름 파일 이름이 매우 깁니다 01 새 이름.txt".into(), focus: false }),
            "renumber" => self.rename_ui = Some(rename_ui::RenameUi::Renumber { items: (1..=9).map(|i| (format!("아주 긴 폴더 이름/사진 {i}.jpg"), format!("아주 긴 폴더 이름/사진 0{i}.jpg"))).collect() }),
            #[cfg(not(feature = "store"))]
            "moved" => self.moved_ask = Some(hamsooni_zip::desktop::Moved { assoc: true, startup: true, installed_missing: false, old: Some(PathBuf::from("C:\\Users\\USER\\Downloads\\아주 긴 폴더 이름\\hamsooni-zip.exe")) }),
            #[cfg(not(feature = "store"))]
            "movedinstall" => self.moved_ask = Some(hamsooni_zip::desktop::Moved { assoc: false, startup: false, installed_missing: true, old: Some(PathBuf::from("C:\\Users\\USER\\AppData\\Local\\Programs\\HamsooniZip\\hamsooni-zip.exe")) }),
            #[cfg(not(feature = "store"))]
            "osdrift" => self.os_drift = Some(hamsooni_zip::desktop::DesktopDrift { context_menu: true, win11_menu: true, assoc_missing: vec![".zip".into(), ".7z".into()], assoc_wrong: false }),
            "delete" => self.confirm_del = Some((1..=7).map(|i| format!("아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 {i} 이름이 매우 깁니다.txt")).collect()),
            "drop" => self.drop_choice = Some(vec![PathBuf::from("a.txt"), PathBuf::from("b.txt")]),
            "cloudopen" => {
                // 온라인 전용 파일 열기 알림 (박스에서는 환경 변수로 흉내)
                let z = std::env::temp_dir().join(format!("hz-ui-cloud-{}.zip", std::process::id()));
                if let Ok(f) = std::fs::File::create(&z) {
                    let mut w = zip::ZipWriter::new(f);
                    if w.start_file("자료.txt", zip::write::SimpleFileOptions::default()).is_ok() {
                        let _ = std::io::Write::write_all(&mut w, b"x");
                    }
                    let _ = w.finish();
                }
                std::env::set_var("HZ_FAKE_ONLINE_ONLY", &z);
                self.open_path(ctx, z);
                std::env::remove_var("HZ_FAKE_ONLINE_ONLY");
            }
            "devexcluded" => {
                self.notice = Some(Notice {
                    details: None,
                    kind: NoticeKind::Ok,
                    title: t!("압축 완료! 🎉").into(),
                    lines: vec![format!("{} {}", t!("🛠 개발 폴더 {a0}개는 빼고 만들었어요: {a1}", a0 = 5, a1 = "아주 긴 프로젝트 이름/node_modules, 아주 긴 프로젝트 이름/.git, 아주 긴 프로젝트 이름/target"), t!("…그 밖에 {a0}개", a0 = 2))],
                    reveal: None,
                });
            }
            "cloudextracted" => {
                self.notice = Some(Notice {
                    details: None,
                    kind: NoticeKind::Ok,
                    title: t!("다 풀었어요! 🎉").into(),
                    lines: vec![t!("위치: {a0}", a0 = "C:\\Users\\USER\\OneDrive - 아주 긴 회사 이름 주식회사\\문서\\받은 자료"), t!("☁ {a0} 동기화 폴더에 풀었어요. 파일이 많으면 동기화가 오래 걸리고, 클라우드와 다른 기기에도 올라가요", a0 = "OneDrive")],
                    reveal: None,
                });
            }
            "concatzip" => {
                // 이어 붙인 ZIP (화면 시험 전용)
                let z = std::env::temp_dir().join(format!("hz-ui-concat-{}.zip", std::process::id()));
                let one = |name: &str| {
                    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
                    if w.start_file(name, zip::write::SimpleFileOptions::default()).is_ok() {
                        let _ = std::io::Write::write_all(&mut w, b"x");
                    }
                    w.finish().map(|c| c.into_inner()).unwrap_or_default()
                };
                let _ = std::fs::write(&z, [one("앞쪽 자료.txt"), one("뒤쪽 자료.txt")].concat());
                self.open_path(ctx, z);
            }
            "riskyopen" | "riskydetails" => {
                // 주의할 이름이 든 압축 파일을 임시 폴더에 만들어 연다 (화면 시험 전용)
                let z = std::env::temp_dir().join(format!("hz-ui-risky-{}.zip", std::process::id()));
                if let Ok(f) = std::fs::File::create(&z) {
                    let mut w = zip::ZipWriter::new(f);
                    for n in ["설치 프로그램/setup.exe", "4분기 보고서.pdf.exe", "가족 여행 사진.jpg          .scr", "invoice\u{202E}fdp.exe", "도구/run.bat", "도구/정리.ps1", "홈페이지.url", "읽어 보세요.txt"] {
                        if w.start_file(n, zip::write::SimpleFileOptions::default()).is_ok() {
                            let _ = std::io::Write::write_all(&mut w, b"x");
                        }
                    }
                    let _ = w.finish();
                }
                self.open_path(ctx, z);
                self.risk_win_next = s == "riskydetails";
            }
            "tidystart" | "tidysearch" | "tidydone" | "tidyempty" | "tidywarn" | "tidysched" | "tidyconfirm" | "tidyresult" | "tidyfilter" | "tidyfind" | "tidyfinding" | "tidyfindnone" | "tidyfindplain" | "tidyformat" | "tidynet" | "tidynetstart" | "tidynetblocked" | "tidyserverwarn" | "tidyusb" | "tidyusbnet" => self.tidy_scene(s),
            "comparing" | "comparediff" | "comparesame" | "comparefail" | "comparepw" | "comparesaved" | "comparedeep" => self.compare_scene(s),
            // 저장 위치 즐겨찾기 (설정·압축 창 칩·찾을 수 없음/쓸 수 없음 창)
            "settingssave" | "settingssaverename" | "compresssave" | "saveproblem" | "saveproblemro" | "saveproblemeasy" | "destprotected" => self.save_scene(ctx, s),
            "sched" | "schedportable" | "schednote" | "schednoteicon" | "schednotelist" | "schednotelisticon" | "schednoteform" | "schednoteformicon" | "schednotesync" | "schednotesyncicon" | "schedcal" | "schedform" | "schedformoff" | "schedformtimes" | "schedformexpert" | "schedformexpertoff" | "schedformover" | "schedack" | "schedmissed" | "schedfailed" | "scheddrivegone" | "schednotify" | "schedformpw" | "schedformpwoff" => self.sched_scene(s),
            "lockcreate" | "lockunlock" | "settingslocked" | "settingslockedtop" => self.lock_scene(s),
            // 창에 압축 파일만 놓았을 때 (하나 / 여럿)
            "dropask" => self.drop_ask = Some(vec![PathBuf::from("사진 모음.zip")]),
            "dropask2" => self.drop_ask = Some(vec![PathBuf::from("사진 모음.zip"), PathBuf::from("자료.7z")]),
            "mixeddrop" => self.mixed_drop = Some((vec![PathBuf::from("사진 모음.zip"), PathBuf::from("자료.7z")], vec![PathBuf::from("보고서.docx")])),
            // ---- 새 창
            "confirmbig" => {
                self.offer_confirm(&Error::NeedsConfirm(hamsooni_zip::error::Ask::Big { total: 48 << 30 }), safety::Then::Extract, true);
            }
            "confirmratio" => {
                self.offer_confirm(&Error::NeedsConfirm(hamsooni_zip::error::Ask::Ratio { packed: 12 << 20, unpacked: 40 << 30 }), safety::Then::Extract, true);
            }
            "damaged" => {
                self.offer_confirm(&Error::Damaged(t!("'{a0}' 파일 크기가 기록과 달라요 (손상됐거나 잘렸어요)", a0 = "사진/2024 여행/아주 긴 이름의 사진 파일 0001.jpg")), safety::Then::Extract, true);
            }
            "edited" | "edited1" => {
                let arc = PathBuf::from("C:\\Users\\USER\\Documents\\보고서 모음.zip");
                let n = if s == "edited" { 3 } else { 1 };
                let files = (1..=n).map(|i| hamsooni_zip::tempdir::Watched::sample(PathBuf::from(format!("C:\\tmp\\open\\보고서 {i}.docx")), &format!("2024/분기별 보고서/보고서 {i}.docx"), arc.clone())).collect();
                self.edit_ask = Some(safety::EditAsk { files, then: safety::AfterEdit::Close });
                self.close_ok = true; // 화면 시험이 끝나면 창이 닫히도록 (실제 고친 파일은 없음)
            }
            "extractedskip" | "results" | "results100k" => {
                // 기본 알림(개수만 + 「자세히」), "results" 는 결과 창까지 연다
                let list = if s == "results100k" { sample_results_big() } else { sample_results() };
                let n = Notice { details: None, kind: NoticeKind::Ok, title: t!("일부만 풀었어요").into(), lines: vec![t!("위치: {a0}", a0 = "C:\\Users\\USER\\Downloads\\여행 사진")], reveal: list.folder.clone() };
                self.notice_with_results(n, list);
                if s != "extractedskip" {
                    if let Some(d) = self.notice.as_ref().and_then(|n| n.details.clone()) {
                        self.open_results(d);
                    }
                }
            }
            "rescued" => {
                let dir = PathBuf::from("C:\\Users\\USER\\Documents").join(hamsooni_zip::tempdir::RESCUE_DIR_NAME);
                self.show_rescued(vec![dir.join("보고서 1.docx"), dir.join("메모.txt")]);
            }
            "modifyzipinfo" => {
                // ZIP 안쪽 정보가 맞지 않을 때 안내 — 실제 글자 키와 같음
                let e = Error::Format(t!("ZIP 파일 안쪽 정보가 맞지 않아요").into());
                self.error(t!("바꾸지 못했어요 (원본은 그대로예요)"), e.to_string());
            }
            "compresszipko" => {
                self.compress_paths(ctx, vec![PathBuf::from("C:\\Users\\USER\\Documents\\보고서 폴더")]);
                if let Some(pc) = &mut self.pending {
                    pc.use_pw = true;
                    pc.pw = PwField("햄순이1234".into());
                    pc.pw2 = PwField("햄순이1234".into());
                    pc.format = Format::Zip;
                }
            }
            // ---- 새 창
            // ---- 옛 압축 파일에 목차 넣기 (살펴본 값은 정해 둔 예시)
            "indexold" | "indexoldpw" | "indexoldexpert" | "indexoldmany" | "indexoldmanynone" | "indexoldspace" | "indexoldprog" | "indexolddone" | "indexolddonemany" => {
                use hamsooni_zip::indexold::{ItemResult, OldKind, Outcome, Probe, Skip};
                use indexold_ui::{IndexOld, OldItem};
                let dir = PathBuf::from("D:\\내 자료\\다운로드");
                let pr = |kind: OldKind, size: u64, unpacked: u64, locked: bool| Probe { kind, size, unpacked, files: 120, locked, indexed: false, cloud: false, est_low: unpacked * 4 / 10, est_high: unpacked * 7 / 10, secs: 340 };
                let mk = |name: &str, p: Probe, on: bool| OldItem { path: dir.join(name), kind: p.kind, probe: Some(Ok(p)), on, want_on: on };
                match s {
                    "indexold" | "indexoldspace" => {
                        let mut st = IndexOld::with_probes(vec![mk("회사 자료.7z", pr(OldKind::SevenZ, 640 << 20, 900 << 20, false), true)]);
                        if s == "indexoldspace" {
                            st.fake_space(1_530 << 20, 300 << 20);
                        }
                        self.indexold = Some(st);
                    }
                    "indexoldpw" | "indexoldexpert" => {
                        if s == "indexoldexpert" {
                            self.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                        }
                        let mut st = IndexOld::with_probes(vec![mk("급여 명세서 2019.zip", pr(OldKind::Zip, 12 << 20, 30 << 20, true), true)]);
                        if s == "indexoldexpert" {
                            st.public = Some(true);
                            st.more_open = true;
                            st.memo = "2019년 급여 명세서 모음".into();
                        }
                        self.indexold = Some(st);
                    }
                    "indexoldprog" => {
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::mem::forget(tx);
                        let ctl = hamsooni_zip::model::Control::new();
                        ctl.set_total(800 << 20);
                        ctl.add_done(296 << 20);
                        let started = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(12)).unwrap_or_else(std::time::Instant::now);
                        self.job = Some(Job { rx, ctl, label: t!("목차 넣는 중… {a0}", a0 = "회사 자료.7z"), kind: "indexold", started, step_view: StepView::default(), meter: RateMeter::default() });
                    }
                    "indexolddone" => self.on_indexed_old(Ok(vec![ItemResult { src: dir.join("회사 자료.7z"), outcome: Outcome::Made { out: dir.join("회사 자료 (목차).zip"), bytes: 880 << 20 } }])),
                    "indexolddonemany" => self.on_indexed_old(Ok(vec![
                        ItemResult { src: dir.join("회사 자료.7z"), outcome: Outcome::Made { out: dir.join("회사 자료 (목차).zip"), bytes: 880 << 20 } },
                        ItemResult { src: dir.join("오래된 보고서.zip"), outcome: Outcome::Made { out: dir.join("오래된 보고서 (목차) (2).zip"), bytes: 12 << 20 } },
                        ItemResult { src: dir.join("사진 백업.rar"), outcome: Outcome::Skipped(Skip::WrongPassword) },
                        ItemResult { src: dir.join("백업.zip"), outcome: Outcome::Skipped(Skip::Cloud) },
                    ])),
                    _ => {
                        let on = s == "indexoldmany";
                        let mut small = pr(OldKind::Zip, 9 << 10, 20 << 10, false);
                        small.est_high = 9 << 10;
                        let cloud = Probe { cloud: true, ..pr(OldKind::Zip, 3_200 << 20, 0, false) };
                        self.indexold = Some(IndexOld::with_probes(vec![
                            mk("회사 자료.7z", pr(OldKind::SevenZ, 640 << 20, 900 << 20, false), on),
                            mk("오래된 보고서.zip", pr(OldKind::Zip, 12 << 20, 30 << 20, false), on),
                            mk("사진 백업.rar", pr(OldKind::Rar, 2_100 << 20, 2_300 << 20, true), on),
                            mk("영수증 모음.zip", small, false),
                            mk("백업.zip", cloud, false),
                        ]));
                    }
                }
            }
            "merge" => {
                let list = vec!["프로젝트/문서/아주 긴 이름의 회의록 2024년 4분기 최종본.docx".to_string(), "프로젝트/사진/표지.png".into(), "프로젝트/readme.txt".into()];
                self.merge_ask = Some(merge::MergeAsk { dest: PathBuf::from("C:\\Users\\USER\\Documents\\프로젝트"), list, idx: 0, choices: Default::default(), all: false });
            }
            "addclash" => {
                let list = vec!["프로젝트/문서/아주 긴 이름의 회의록 2024년 4분기 최종본.docx".to_string(), "프로젝트/사진/표지.png".into(), "프로젝트/readme.txt".into()];
                self.add_ask = Some(addclash::AddClashAsk { inputs: vec![], prefix: String::new(), list, idx: 0, each: Default::default(), all: false });
            }
            "confirmmany" => {
                self.offer_confirm(&Error::NeedsConfirm(hamsooni_zip::error::Ask::Many { count: 1_250_000 }), safety::Then::Extract, true);
            }
            "zipnames" => {
                // 일본어(Shift_JIS) 이름이 든 작은 ZIP 을 만들어 열고 '이름 글자'를 일본어로
                let p = std::env::var_os("HZ_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("hz-ui-zipnames.zip");
                let (name, _, _) = encoding_rs::SHIFT_JIS.encode("日本語のファイル.txt");
                let _ = std::fs::write(&p, tiny_zip(&name, b"hello"));
                self.zip_names = hamsooni_zip::zipname::NameEncoding::Japanese;
                let limits = Limits { zip_names: self.zip_names, ..Default::default() };
                self.start(ctx, "open", t!("여는 중…"), None, move |ctl, _| Done::Opened(hamsooni_zip::open::open_archive_ctl(&p, None, &limits, &ctl)));
            }
            "extractedmerge" => {
                use hamsooni_zip::results::{ResultList, Row, Status, Why};
                let mut rows: Vec<Row> = (0..6).map(|i| Row::new(format!("프로젝트/문서/{i}.txt"), Status::Ok, Why::None)).collect();
                rows.push(Row::new("프로젝트/readme.txt", Status::Ok, Why::Overwrote));
                rows.push(Row::new("프로젝트/사진/표지.png", Status::Skipped, Why::UserSkip));
                rows.push(Row { new_name: Some("회의록 (2).docx".into()), ..Row::new("프로젝트/회의록.docx", Status::Renamed, Why::KeptBoth) });
                let list = ResultList { rows, folder: Some(PathBuf::from("C:\\Users\\USER\\Documents\\프로젝트")), test: false };
                let n = Notice { details: None, kind: NoticeKind::Ok, title: t!("일부만 풀었어요").into(), lines: vec![], reveal: list.folder.clone() };
                self.notice_with_results(n, list);
            }
            // ---- 새 선택지
            "compresszipcrypto" => {
                self.compress_paths(ctx, vec![PathBuf::from("C:\\Users\\USER\\Documents\\보고서 폴더")]);
                if let Some(pc) = &mut self.pending {
                    pc.use_pw = true;
                    pc.pw = PwField("secret".into());
                    pc.pw2 = PwField("secret".into());
                    pc.format = Format::Zip;
                    pc.method = Method::Deflate;
                    pc.zip_crypto = true;
                }
            }
            "zipcryptodone" => {
                let lines = vec![
                    t!("파일 {a0}개 · {a1} → {a2} ({a3}%)", a0 = 12, a1 = human_size(5 << 20), a2 = human_size(3 << 20), a3 = "60"),
                    t!("위치: {a0}", a0 = "C:\\Users\\USER\\Documents\\보고서 폴더.zip"),
                    t!("🔒 옛 방식 암호로 잠갔어요. 윈도우 탐색기에서도 열리지만 AES-256 보다 훨씬 약해요").into(),
                ];
                self.notice = Some(Notice { details: None, kind: NoticeKind::Ok, title: t!("압축 완료! 🎉").into(), lines, reveal: Some(PathBuf::from("C:\\Users\\USER\\Documents")) });
            }
            "i18nnames" => {
                // 여러 글자(CJK·키릴·아랍·히브리·태국·데바나가리·터키어 İ·이모지) 이름을 목록에 보여 검사
                use hamsooni_zip::model::{ArchiveKind, EntryInfo, EntryKind, SalvageHealth};
                use hamsooni_zip::open::ArchiveListing;
                use hamsooni_zip::source::Parts;
                let names = [
                    "사진/바다에서 찍은 사진.jpg",
                    "見積書（最終版）.xlsx",
                    "会议记录（最终版）.docx",
                    "說明文件.txt",
                    "Документ.txt",
                    "ملف.txt",
                    "דוח.pdf",
                    "รายงาน.doc",
                    "फ़ाइल.txt",
                    "İstanbul.txt",
                    "report 📦.txt",
                    "Café résumé.txt",
                ];
                let entries: Vec<EntryInfo> = names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| EntryInfo {
                        path: (*n).into(),
                        kind: EntryKind::File,
                        size: 1024 * (i as u64 + 1),
                        compressed: 512,
                        modified: Some(hamsooni_zip::model::Stamp { year: 2026, month: 11, day: 22, hour: 20, minute: 7, second: 0, nanos: 0 }),
                        encrypted: false,
                        weak_crypto: false,
                        attrs: 0,
                        crc32: None,
                        salvage: SalvageHealth::Unchecked,
                    })
                    .collect();
                let path = PathBuf::from("names.zip");
                self.listing = Some(std::sync::Arc::new(ArchiveListing {
                    path: path.clone(),
                    parts: Parts::single(&path),
                    kind: ArchiveKind::Zip,
                    file_len: 4096,
                    entries,
                    password: None,
                    hold: Vec::new(),
                    legacy_names: false,
                    names_used: hamsooni_zip::zipname::NameEncoding::Utf8,
                    hidden_before: false,
                    inner_zip: None,
                    index_status: hamsooni_zip::model::IndexStatus::Ok,
                    salvage: false,
                    salvage_items: None,
                    zip_overlap: false,
                    outer_trailer_bad: false,
                    stream_cut: false,
                    entry_cap_hit: false,
                }));
                self.cwd.clear();
                self.rows_dirty = true;
            }
            "zipnameswestern" => {
                // 서유럽 DOS(CP437) 이름이 든 작은 ZIP 을 열고 '이름 글자'를 서유럽어 (옛 DOS 방식)으로
                let p = std::env::var_os("HZ_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("hz-ui-zipnames-cp437.zip");
                let _ = std::fs::write(&p, tiny_zip(b"Gr\x81\xe1e \x84rger.txt", b"hello"));
                self.zip_names = hamsooni_zip::zipname::NameEncoding::Western;
                let limits = Limits { zip_names: self.zip_names, ..Default::default() };
                self.start(ctx, "open", t!("여는 중…"), None, move |ctl, _| Done::Opened(hamsooni_zip::open::open_archive_ctl(&p, None, &limits, &ctl)));
            }
            "salvageindex" | "salvageindexicon" => {
                use hamsooni_zip::model::{ArchiveKind, EntryInfo, EntryKind, IndexStatus, SalvageHealth, Stamp};
                use hamsooni_zip::source::Parts;
                self.settings.icon_toolbar = s == "salvageindexicon";
                let stamp = Some(Stamp { year: 2026, month: 11, day: 28, hour: 7, minute: 40, second: 0, nanos: 0 });
                let mk = |path: &str, size: u64, h: SalvageHealth| EntryInfo {
                    path: path.into(),
                    kind: EntryKind::File,
                    size,
                    compressed: size / 2,
                    modified: stamp,
                    encrypted: false,
                    weak_crypto: false,
                    attrs: 0,
                    crc32: Some(1),
                    salvage: h,
                };
                // 맨 위에 복구 가능·손상됨이 함께 보이게 (작은 화면 찍기용)
                let entries = vec![
                    mk("사진.jpg", 2_048_000, SalvageHealth::Recoverable),
                    mk("영상.mp4", 12_000_000, SalvageHealth::Damaged),
                    mk("메모.txt", 1_234, SalvageHealth::Recoverable),
                ];
                let path = PathBuf::from("여행 사진 (손상).zip");
                self.listing = Some(std::sync::Arc::new(ArchiveListing {
                    path: path.clone(),
                    parts: Parts::single(&path),
                    kind: ArchiveKind::Zip,
                    file_len: 15_000_000,
                    entries,
                    password: None,
                    hold: Vec::new(),
                    legacy_names: false,
                    names_used: hamsooni_zip::zipname::NameEncoding::Utf8,
                    hidden_before: false,
                    inner_zip: None,
                    index_status: IndexStatus::Damaged,
                    salvage: true,
                    salvage_items: None,
                    zip_overlap: false,
                    outer_trailer_bad: false,
                    stream_cut: false,
                    entry_cap_hit: false,
                }));
                self.cwd.clear();
                self.rows_dirty = true;
            }
            "missingpiece" => {
                let e = Error::Format(t!("나눠 압축한 파일의 조각 '{a0}'이(가) 없어요. 모든 조각(.z01, .z02 … .zip)을 같은 폴더에 두고 마지막 .zip 파일을 열어 주세요", a0 = "여행 사진.z03"));
                self.error(t!("열 수 없어요"), e.to_string());
            }
            // 7Z 분할 파일에서 빠진 조각 이름 (실제 글자 키와 같음)
            "missing7z" => {
                let e = Error::Format(t!("나눠 압축한 파일의 조각 '{a0}'이(가) 없어요", a0 = "여행 사진.7z.002"));
                self.notice = Some(super::failure_notice(&e, t!("열 수 없어요")));
            }
            // 암호 창에서 「취소」: 오류(빨강)가 아니라 차분한 안내 (실제 글자 키와 같음)
            "pwcancelled" => {
                self.notice = Some(Notice { details: None, kind: NoticeKind::Info, title: t!("취소했어요").into(), lines: vec![format!("여행 사진.zip: {}", t!("암호를 입력하지 않아 건너뛰었어요"))], reveal: None });
            }
            "error" => self.error(t!("열 수 없어요"), long),
            "tidyrefuse" => self.error(t!("윈도우 폴더는 안전을 위해 찾을 수 없어요"), String::new()),
            "sesunsupported" => {
                // PKWARE 강력 암호화 중 못 푸는 방식(3DES·인증서) 안내 — 실제 풀기와 같은 글자 키
                let m = t!("「{a0}」은(는) 지원하지 않는 특수 암호화({a1})로 잠겨 있어 풀 수 없어요. 만든 프로그램으로 열어 주세요", a0 = "회계 자료 2026년 11월 최종본.xlsx", a1 = t!("인증서 방식"));
                self.notice = Some(super::failure_notice(&Error::Unsupported(m), t!("풀지 못했어요 (아무 파일도 남기지 않았어요)")));
            }
            "modify7zrefuse" => {
                // 7Z 를 고치면 다른 항목이 바뀌는 경우 거절 안내 — 실제 글자 키와 같음
                let e = Error::Unsupported(t!("이 7Z 에는 링크나 윈도우에서 그대로 쓸 수 없는 이름이 있어서, 바꾸면 다른 항목이 바뀌어요. 원본은 그대로 두었어요 (도구 › 「변환…」을 써 주세요)").into());
                self.error(t!("바꾸지 못했어요 (원본은 그대로예요)"), e.to_string());
            }
            "notice" => {
                self.notice = Some(Notice { details: None, kind: NoticeKind::Ok, title: "다 풀었어요 🎉 아주 긴 제목이 들어가도 줄이 바뀌어야 해요".into(), lines: vec![long.clone(), "둘째 줄".into()], reveal: Some(PathBuf::from("C:\\x")) });
            }
            // 지난번 갑자기 꺼짐 알림 (풀던 중): 하던 작업·원본 상태·다음 할 일·「압축 파일 열기」「폴더 열기」 단추
            "noticeunclean" | "noticeuncleanbadge" => {
                let now = hamsooni_zip::platform::local_now_secs();
                let dir = std::env::temp_dir().join(format!("hz-uitest-unclean-{}", std::process::id()));
                let _ = std::fs::create_dir_all(dir.join("사진 모음"));
                let zip = dir.join("사진 모음.zip");
                let _ = std::fs::write(&zip, b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
                let mut log = hamsooni_zip::noticelog::Log::default();
                hamsooni_zip::noticelog::record(&mut log, hamsooni_zip::noticelog::Event::Cleanup { folders: 1, bytes: 2_300_000_000 }, hamsooni_zip::noticelog::Mode::Event, now - 1800);
                let ev = hamsooni_zip::noticelog::Event::UncleanExit {
                    exits: 1,
                    kind: "extract".into(),
                    archive: zip.to_string_lossy().into_owned(),
                    dest: dir.join("사진 모음").to_string_lossy().into_owned(),
                };
                hamsooni_zip::noticelog::record(&mut log, ev, hamsooni_zip::noticelog::Mode::Event, now);
                self.notice_log = log;
                if s == "noticeunclean" {
                    self.open_notice_list();
                }
            }
            "notices" | "noticesbadge" => {
                let now = hamsooni_zip::platform::local_now_secs();
                let mut log = hamsooni_zip::noticelog::Log::default();
                hamsooni_zip::noticelog::record(&mut log, hamsooni_zip::noticelog::Event::Crash { reports: 2 }, hamsooni_zip::noticelog::Mode::Event, now - 3600);
                hamsooni_zip::noticelog::record(&mut log, hamsooni_zip::noticelog::Event::Cleanup { folders: 1, bytes: 2_300_000_000 }, hamsooni_zip::noticelog::Mode::Event, now - 1800);
                hamsooni_zip::noticelog::record(
                    &mut log,
                    hamsooni_zip::noticelog::Event::SchedMissed { id: 1, name: "사진 백업".into(), due: now - 7200 },
                    hamsooni_zip::noticelog::Mode::Event,
                    now - 600,
                );
                hamsooni_zip::noticelog::record(
                    &mut log,
                    hamsooni_zip::noticelog::Event::SchedFailed { id: 2, name: t!("문서").into(), due: now - 3600, start: now - 3500, reason: t!("디스크 공간이 모자라요").into() },
                    hamsooni_zip::noticelog::Mode::Event,
                    now,
                );
                self.notice_log = log;
                if s == "notices" {
                    self.open_notice_list();
                }
            }
            "settingsbroken" => {
                self.notice = Some(Notice { details: None, kind: NoticeKind::Info, title: t!("설정 파일이 손상되어 기본값으로 열었어요.").into(), lines: vec![], reveal: None });
            }
            "lockchanged" => {
                self.notice = Some(Notice { details: None, kind: NoticeKind::Error, title: t!("잠긴 설정을 믿을 수 없어서 지웠어요").into(), lines: vec![t!("잠긴 설정이 햄순이zip 밖에서 바뀌었어요").into(), t!("바뀐 값은 적용하지 않았어요. 예약 압축 {a0}개와 저장 위치 즐겨찾기는 다시 만들어야 해요.", a0 = 2)], reveal: None });
            }
            "dllhashfail" => {
                self.notice = Some(Notice { details: None, kind: NoticeKind::Error, title: t!("오른쪽 클릭 메뉴 파일이 달라서 등록하지 않았어요").into(), lines: vec![], reveal: None });
            }
            #[cfg(not(feature = "store"))]
            "assocwrong" => {
                self.os_drift = Some(hamsooni_zip::desktop::DesktopDrift { assoc_wrong: true, ..Default::default() });
            }


            // gg
            "verified" | "verifyfail" => {
                let fail = s == "verifyfail";
                let v = if fail { hamsooni_zip::verify::Verify::Failed(format!("{}: {}", r"아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 이름이 매우 깁니다.txt", t!("데이터가 손상됐어요"))) } else { hamsooni_zip::verify::Verify::Passed { files: 1234, bytes: 1 << 30 } };
                let r = CompressReport { output: PathBuf::from("C:\\Users\\USER\\Documents\\아주 긴 이름의 압축 파일 2026-11-16.zip"), files: 1234, bytes_in: 1 << 30, bytes_out: 1 << 29, parts: vec![PathBuf::from("C:\\x.zip")], verify: Some(v), sha256: if fail { vec![] } else { vec![(PathBuf::from("C:\\x.zip"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into())] }, ..Default::default() };
                self.on_compressed(r);
            }
            // plan2 5: 완료 안내의 영수증 한 줄
            // 7Z 최대 결과 화면의 묶는 방식 한 줄 (작은 파일이 많을 때 / 섞인 자료)
            "done7zbig" | "done7zsplit" => {
                let plan = if s == "done7zbig" { hamsooni_zip::compress::SolidPlan::Big } else { hamsooni_zip::compress::SolidPlan::Split };
                let r = CompressReport { output: PathBuf::from("D:\\자료\\아주 긴 이름의 프로젝트 자료 2026-11-17 최종본.7z"), files: 50_000, dirs: 120, bytes_in: 108_689_735, bytes_out: 6_412_000, parts: vec![PathBuf::from("D:\\자료\\아주 긴 이름의 프로젝트 자료 2026-11-17 최종본.7z")], solid_plan: Some(plan), ..Default::default() };
                self.on_compressed(r);
            }
            "compressedreceipt" | "receiptfail" => {
                let receipt = if s == "receiptfail" { Err("Access is denied. (os error 5)".to_string()) } else { Ok(PathBuf::from("D:\\자료\\2026 납품 자료_최종본.zip.압축영수증.txt")) };
                let r = CompressReport { output: PathBuf::from("D:\\자료\\2026 납품 자료_최종본.zip"), files: 23, dirs: 4, bytes_in: 2_345_678, bytes_out: 1_234_567, parts: vec![PathBuf::from("D:\\자료\\2026 납품 자료_최종본.zip")], receipt: Some(receipt), ..Default::default() };
                self.on_compressed(r);
            }

            "lockedskip" => {
                let locked = (0..7).map(|i| hamsooni_zip::model::SkipNote::new(format!("업무 메일/아주 긴 이름의 받은 편지함 보관 파일 {i}.pst"), t!("다른 프로그램이 쓰고 있어서(잠김) 건너뛰었어요"))).collect();
                let r = CompressReport { output: PathBuf::from("C:\\Users\\USER\\Documents\\업무 메일 2026-11-16.zip"), files: 120, bytes_in: 1 << 28, bytes_out: 1 << 27, parts: vec![PathBuf::from("C:\\x.zip")], locked, ..Default::default() };
                self.on_compressed(r);
            }

            "specialskip" => {
                use hamsooni_zip::model::{EntryKind, SkipNote};
                let mut skipped = vec![SkipNote { entry: Some(EntryKind::Device), ..SkipNote::new("/dev/zero", t!("일반 파일이 아니라서 건너뛰었어요")) }, SkipNote { entry: Some(EntryKind::Fifo), ..SkipNote::new("작업/아주 긴 이름의 파이프 파일 2026-12-02", t!("일반 파일이 아니라서 건너뛰었어요")) }];
                skipped.push(SkipNote { entry: Some(EntryKind::Symlink), ..SkipNote::new("작업/바로 가기", t!("심볼릭 링크는 보안상 풀지 않아요")) });
                let r = CompressReport { output: PathBuf::from("C:\\Users\\USER\\Documents\\작업 2026-12-02.zip"), files: 12, bytes_in: 1 << 20, bytes_out: 1 << 19, parts: vec![PathBuf::from("C:\\x.zip")], skipped, ..Default::default() };
                self.on_compressed(r);
            }
            "specialresults" => {
                use hamsooni_zip::model::EntryKind;
                use hamsooni_zip::results::{ResultList, Row, Status, Why};
                let kinds = [("dev/null", EntryKind::Device), ("run/mysql.fifo", EntryKind::Fifo), ("bin/busybox2", EntryKind::HardLink), ("lib/libc.so", EntryKind::Symlink)];
                let mut rows: Vec<Row> = kinds.iter().map(|(n, k)| Row::new(*n, Status::Skipped, match k { EntryKind::Symlink => Why::Unsafe, EntryKind::Device => Why::Other(t!("장치 파일은 보안상 풀지 않아요").into()), EntryKind::Fifo => Why::Other(t!("파이프(FIFO) 파일은 보안상 풀지 않아요").into()), _ => Why::Other(t!("하드 링크가 가리키는 파일이 압축 파일 안에 없어서 풀지 않아요").into()) })).collect();
                rows.extend((1..=6).map(|i| Row::new(format!("etc/설정 {i}.conf"), Status::Ok, Why::None)));
                let list = ResultList { rows, folder: Some(PathBuf::from("C:\\Users\\USER\\Downloads\\서버 백업")), test: false };
                let n = Notice { details: None, kind: NoticeKind::Ok, title: t!("일부만 풀었어요").into(), lines: vec![t!("위치: {a0}", a0 = "C:\\Users\\USER\\Downloads\\서버 백업")], reveal: list.folder.clone() };
                self.notice_with_results(n, list);
                if let Some(d) = self.notice.as_ref().and_then(|n| n.details.clone()) {
                    self.open_results(d);
                }
            }
            "batchpw" => {
                let mode = hamsooni_zip::extract::Mode::Smart;
                let mut q = VecDeque::new();
                for i in 0..4 {
                    q.push_back(BatchItem { path: PathBuf::from(format!("C:\\x\\다음 파일 {i}.zip")), mode });
                }
                self.batch = Some(Batch { queue: q, total: 6, placed: vec![], ok: 1, failed: vec![], rows: Default::default(), notes: vec![], pw: None, keep_pw: true, pw_typed_for: None, carried_failed: true, test: false, easy: false, into: None, picked: None });
                self.ask = Some(PwAsk { what: AskFor::Batch(PathBuf::from("C:\\Users\\USER\\Downloads\\아주 긴 이름의 암호 걸린 압축 파일 2026-11-16 최종본.zip"), mode), input: PwField::default(), wrong: false });
            }

            "batchtested" => {
                use hamsooni_zip::results::{Row, Status, Why};
                let mut b = Batch { queue: VecDeque::new(), total: 3, placed: vec![], ok: 2, failed: vec![("아주 긴 이름의 깨진 압축 파일 2026-11-16.zip".into(), t!("손상된 파일이 있어요").into())], rows: Default::default(), notes: vec![], pw: None, keep_pw: true, pw_typed_for: None, carried_failed: false, test: true, easy: false, into: None, picked: None };
                for n in ["사진 모음.7z", "보고서.zip"] {
                    b.rows.rows.push(Row::new(n.to_string(), Status::Ok, Why::Other(t!("이상 없어요 · 파일 {a0}개", a0 = 128))));
                }
                self.batch_test_finish(b);
            }
            "hashes" => {
                self.hash_view = Some((1..=3).map(|i| (PathBuf::from(format!("C:\\x\\아주 긴 이름의 압축 파일 2026-11-16.7z.00{i}")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_string())).collect());
            }
            "trashoffer" => {
                self.notice = Some(Notice { details: None, kind: NoticeKind::Ok, title: t!("다 풀었어요! 🎉").into(), lines: vec![t!("위치: {a0}", a0 = "C:\\Users\\USER\\Downloads\\아주 긴 이름의 압축 파일 폴더")], reveal: Some(PathBuf::from("C:\\x")) });
                self.trash_offer = Some((1..=3).map(|i| PathBuf::from(format!("C:\\x\\a.7z.00{i}"))).collect());
            }
            _ => {}
        }
    }
}

impl Hook {
    pub(super) fn from_env_inert() -> Self {
        Hook { frame: 0, ppp: None, size: None, show: None, shot: None, shot_sent: true, fitted: true, t0: std::time::Instant::now() }
    }
}

pub(super) const MIN_W: f32 = 560.0;

/// 시험 창 시작 크기
pub(super) fn env_inner_size() -> Option<egui::Vec2> {
    let s = std::env::var("HZ_UI_SIZE").ok()?;
    let (w, h) = s.split_once('x')?;
    Some(egui::vec2(w.trim().parse().ok()?, h.trim().parse().ok()?))
}

pub(super) const MIN_H: f32 = 400.0;

/// 창이 모니터보다 크면 줄이고(작업 표시줄 몫 약 8%), 최소 크기도 화면에 맞춘다. 모니터 크기는 egui 점(배율 반영) 단위.
pub(super) fn fit_viewport(ctx: &egui::Context, monitor: egui::Vec2, quick: bool) {
    let (min_w, min_h) = if quick { super::quickzip_ui::MIN_SIZE } else { (MIN_W, MIN_H) };
    let max_w = (monitor.x - 24.0).max(320.0);
    let max_h = (monitor.y * 0.92 - 40.0).max(300.0);
    let cur = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
    if let Some(sz) = cur {
        if sz.x > max_w || sz.y > max_h {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(sz.x.min(max_w), sz.y.min(max_h))));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(8.0, 8.0)));
        }
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(min_w.min(max_w), min_h.min(max_h))));
}

pub(super) fn save_png(path: &Path, img: &egui::ColorImage) -> std::io::Result<()> {
    use std::io::Write;
    let (w, h) = (img.size[0], img.size[1]);
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            let c = img.pixels[y * w + x];
            raw.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(&raw)?;
    let data = z.finish()?;
    fn crc(buf: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in buf {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut t = kind.to_vec();
        t.extend_from_slice(body);
        out.extend_from_slice(&t);
        out.extend_from_slice(&crc(&t).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    std::fs::write(path, out)
}

/// 화면 시험용: 이름 바이트를 그대로(UTF-8 표시 없이) 적은 저장 방식 ZIP 한 항목
fn tiny_zip(name: &[u8], data: &[u8]) -> Vec<u8> {
    let crc = {
        let mut c = flate2::Crc::new();
        c.update(data);
        c.sum()
    };
    let mut o = Vec::new();
    let w16 = |o: &mut Vec<u8>, v: u16| o.extend_from_slice(&v.to_le_bytes());
    let w32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
    w32(&mut o, 0x04034b50);
    for v in [20u16, 0, 0, 0, 0x5821] {
        w16(&mut o, v);
    }
    w32(&mut o, crc);
    w32(&mut o, data.len() as u32);
    w32(&mut o, data.len() as u32);
    w16(&mut o, name.len() as u16);
    w16(&mut o, 0);
    o.extend_from_slice(name);
    o.extend_from_slice(data);
    let cd = o.len() as u32;
    w32(&mut o, 0x02014b50);
    for v in [20u16, 20, 0, 0, 0, 0x5821] {
        w16(&mut o, v);
    }
    w32(&mut o, crc);
    w32(&mut o, data.len() as u32);
    w32(&mut o, data.len() as u32);
    w16(&mut o, name.len() as u16);
    for _ in 0..4 {
        w16(&mut o, 0);
    }
    w32(&mut o, 0);
    w32(&mut o, 0);
    o.extend_from_slice(name);
    let cds = o.len() as u32 - cd;
    w32(&mut o, 0x06054b50);
    for v in [0u16, 0, 1, 1] {
        w16(&mut o, v);
    }
    w32(&mut o, cds);
    w32(&mut o, cd);
    w16(&mut o, 0);
    o
}

/// 화면 시험용 결과 목록: 모든 이유를 한 번씩 + 아주 긴 이름
fn sample_results() -> hamsooni_zip::results::ResultList {
    use hamsooni_zip::results::{ResultList, Row, Status, Why};
    let long = "아주 긴 폴더 이름/제주도 가족 여행 첫째 날 아침 바닷가에서 찍은 사진 파일 0001.jpg";
    let mut rows = vec![
        Row { new_name: Some("Q_A.txt".into()), ..Row::new("Q:A.txt", Status::Renamed, Why::Reserved) },
        Row { new_name: Some("깊은 폴더/1/2/3_4_5_6_파일.txt".into()), ..Row::new("깊은 폴더/1/2/3/4/5/6/파일.txt", Status::Renamed, Why::Deep) },
        Row::new(long, Status::Failed, Why::Crc),
        Row::new("문서/계약서.pdf", Status::Failed, Why::Damaged),
        Row::new("문서/잘린 파일.hwp", Status::Failed, Why::Truncated),
        Row::new("영상/큰 영상.mp4", Status::Failed, Why::DiskFull),
        Row::new("문서/아주/깊은/폴더/안의/파일.txt", Status::Failed, Why::NameTooLong),
        Row::new("비밀/잠긴.txt", Status::Failed, Why::WrongPassword),
        Row { new_name: Some("CON_.txt".into()), ..Row::new("CON.txt", Status::Renamed, Why::Reserved) },
        Row { new_name: Some("readme (2).txt".into()), ..Row::new("docs/README.txt", Status::Renamed, Why::SameName) },
        Row { new_name: Some("표 (2).xlsx".into()), ..Row::new("표.xlsx", Status::Renamed, Why::KeptBoth) },
        Row::new("링크", Status::Skipped, Why::Unsafe),
        Row::new("__MACOSX/._사진.jpg", Status::Skipped, Why::Mac),
        Row::new("기존.txt", Status::Skipped, Why::UserSkip),
        Row::new("바꾼 파일.txt", Status::Ok, Why::Overwrote),
    ];
    rows.extend((1..=40).map(|i| Row::new(format!("사진/2024 여행/IMG_{i:04}.jpg"), Status::Ok, Why::None)));
    ResultList { rows, folder: Some(PathBuf::from("C:\\Users\\USER\\Downloads\\여행 사진")), test: false }
}

fn sample_results_big() -> hamsooni_zip::results::ResultList {
    use hamsooni_zip::results::{Row, Status, Why};
    let mut l = sample_results();
    l.rows.extend((0..100_000).map(|i| Row::new(format!("big/{:03}/file {i:06}.dat", i / 1000), if i % 997 == 0 { Status::Failed } else { Status::Ok }, if i % 997 == 0 { Why::Crc } else { Why::None })));
    l
}

impl App {
    /// 저장 위치 즐겨찾기 장면
    fn sample_save_folders(&mut self) {
        use hamsooni_zip::savedest::{Folder, SaveDefault};
        let gone = std::env::temp_dir().join("햄순이-없는-폴더").join("2026 백업");
        let company = std::env::temp_dir();
        self.settings.save_folders = vec![
            Folder { name: "회사 공유 폴더 (보안 지정 보관함)".into(), path: company.clone() },
            Folder { name: "USB 백업".into(), path: gone.clone() },
            Folder { name: "바탕 화면".into(), path: PathBuf::from("/") },
        ];
        self.settings.save_default = SaveDefault::Folder(company);
    }

    fn save_scene(&mut self, ctx: &egui::Context, s: &str) {
        use hamsooni_zip::savedest::Problem;
        self.sample_save_folders();
        let company = std::env::temp_dir();
        let inputs = vec![PathBuf::from("C:\\Users\\USER\\Documents\\아주 긴 이름의 프로젝트 폴더 이름입니다")];
        match s {
            "settingssave" | "settingssaverename" => {
                self.settings_open = true;
                if s == "settingssaverename" {
                    self.save_rename = Some((0, "회사 공유 폴더 (보안 지정 보관함)".into()));
                }
                super::savefolder::SCROLL_TO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            "compresssave" => self.compress_paths(ctx, inputs),
            _ => {
                let easy = s == "saveproblemeasy";
                let resume = if easy {
                    self.settings.mode = hamsooni_zip::settings::UiMode::Easy;
                    super::savefolder::Resume::Easy(easy::EasyPack { inputs, sevenz: false, mail: false })
                } else {
                    self.compress_paths(ctx, inputs);
                    let Some(pc) = self.pending.take() else { return };
                    super::savefolder::Resume::Normal(pc)
                };
                let (dir, kind) = if s == "saveproblemro" {
                    (company, Problem::NotWritable)
                } else if s == "destprotected" {
                    (std::path::PathBuf::from(r"C:\Windows"), Problem::Protected)
                } else {
                    (std::env::temp_dir().join("햄순이 회사 보관함 (지워짐)"), Problem::Missing)
                };
                self.save_problem = Some(super::savefolder::SaveProblem { dir, kind, resume, again: s == "saveproblem", was_source: false });
            }
        }
    }
}

/// 「백업 기록」 장면용 견본 글: 진짜 백업 기록 만드는 함수로, 임시 폴더에 만든 예전 백업(작은 ZIP)과 비교해서 만든다
fn sample_note_text() -> String {
    use hamsooni_zip::backupnote::{build, Candidate};
    use hamsooni_zip::compress::TrailerFile;
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("hz-note-scene-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let prev = dir.join("사진 2026-11-18 2100.zip");
    let now = std::time::SystemTime::now();
    if let Ok(f) = std::fs::File::create(&prev) {
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        for (n, len) in [("사진/가족/생일.jpg", 800usize), ("사진/가족/영상.mp4", 600), ("사진/여행/제주.jpg", 500), ("사진/여행/옛 사진.jpg", 300), ("사진/메모.txt", 40)] {
            let _ = z.start_file(n, o);
            let _ = z.write_all(&vec![b'x'; len]);
        }
        let _ = z.finish();
    }
    let tf = |n: &str, size: u64| TrailerFile { name: n.into(), size, modified: Some(now) };
    let files = vec![tf("사진/가족/생일.jpg", 800), tf("사진/여행/제주.jpg", 900), tf("사진/여행/부산.jpg", 700), tf("사진/메모.txt", 40)];
    let locked = vec![
        hamsooni_zip::model::SkipNote::new("사진/가족/영상.mp4", "다른 프로그램이 쓰고 있어요"),
        hamsooni_zip::model::SkipNote::new("사진/가족/비밀 사진.jpg", "권한이 없어요 (읽기 전용이거나 접근이 막혀 있어요)"),
    ];
    let cands = vec![Candidate { file_name: "사진 2026-11-18 2100.zip".into(), path: prev, complete: true }];
    let (_, bytes) = build("가족 사진 (매주 백업용)", &["사진".to_string()], "2026-11-19 21:00", &cands, &files, &locked, &[]);
    hamsooni_zip::preview::decode_text(&bytes).text
}

impl App {
    /// 예약 압축 장면 (디스크는 건드리지 않고 화면 상태만)
    fn sched_scene(&mut self, s: &str) {
        use hamsooni_zip::schedule::{Repeat, Schedule, State, Status};
        let now = hamsooni_zip::platform::local_now_secs();
        let t = std::env::temp_dir();
        // 경로는 플랫폼 구분자로 만들어, 상자(리눅스)에서도 stem() 이 마지막 폴더 이름을 쓰게 함.
        // 예전에 "C:\\Users\\..." 문자열을 쓰면 리눅스에서 경로 전체가 이름이 됨.
        let pics = t.join("아주 긴 이름의 가족 사진 폴더 2026");
        let usb = t.join("USB 백업");
        let docs = t.join("문서");
        let company = t.join("회사 공유 폴더 (보안 지정 보관함)");
        let backup = t.join("백업");
        let ext = t.join("외장하드");
        let desk = t.join("바탕 화면");
        use hamsooni_zip::savedest::Folder;
        self.settings.save_folders = vec![
            Folder { name: "아주 긴 이름의 가족 사진 폴더 2026".into(), path: pics.clone() },
            Folder { name: "USB 백업".into(), path: usb.clone() },
            Folder { name: "문서".into(), path: docs.clone() },
            Folder { name: "회사 공유 폴더 (보안 지정 보관함)".into(), path: company.clone() },
            Folder { name: "백업".into(), path: backup.clone() },
            Folder { name: "외장하드".into(), path: ext.clone() },
            Folder { name: "바탕 화면".into(), path: desk.clone() },
        ];
        let mut a = Schedule::new(1, pics, usb, now);
        a.repeat = Repeat::Weekly(0b0010101);
        a.keep = 30;
        a.name = "가족 사진 (매주 백업용)".into();
        let mut b = Schedule::new(2, docs.clone(), t.clone(), now);
        b.repeat = Repeat::Hourly(3);
        b.sevenz = true;
        b.on_battery = false;
        b.enabled = false;
        let c = Schedule::new(3, company, t.clone(), now);
        let st = |last, reason: &str| State { handled_due: now - 3600, last_start: now - 3000, last, reason: reason.into(), output: "사진 2026-11-19 2100.zip".into() , ..Default::default() };
        self.sched.list = vec![a.clone(), b, c];
        self.sched.states = vec![st(Some(Status::Failed), &tp!("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = "E:")), st(Some(Status::Late), ""), State::default()];
        self.sched.open = true;
        self.sched.avail = s != "schedportable";
        match s {
            "schedform" => self.sched.form = Some(a.clone()),
            "schedformpw" => {
                a.pw = true;
                a.sevenz = true;
                self.sched.pwf.pw.0 = "강의실문비밀번호".into();
                self.sched.pwf.pw2.0 = "강의실문비밀번호".into();
                self.sched.form = Some(a);
            }
            "schedformpwoff" => {
                // 스위치 끈 모습(형식 줄 오른쪽 「암호」). 기본 schedform 과 같으나 사진 이름용
                self.sched.form = Some(a.clone());
            }
            "schedformoff" => {
                a.enabled = false;
                self.sched.form = Some(a);
            }
            "schedformtimes" => {
                self.settings.mode = hamsooni_zip::settings::UiMode::Easy;
                a.repeat = Repeat::Times(vec![(8, 0), (12, 0), (18, 0)]);
                a.keep = 7;
                a.srcs = vec![a.src.clone(), docs.clone()];
                a.dests = vec![a.dest.clone()];
                self.sched.form = Some(a);
            }
            "schedformexpert" => {
                self.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                a.repeat = Repeat::Times(vec![(8, 0), (10, 0), (12, 0), (15, 0), (18, 0), (21, 0)]);
                a.keep = 200;
                a.srcs = vec![a.src.clone(), docs.clone()];
                a.dests = vec![a.dest.clone(), backup.clone(), ext.clone()];
                self.sched.form = Some(a);
            }
            "schedformexpertoff" => {
                self.settings.mode = hamsooni_zip::settings::UiMode::Expert;
                a.repeat = Repeat::Times(vec![(8, 0), (10, 0), (12, 0), (15, 0), (18, 0), (21, 0)]);
                a.keep = 200;
                a.srcs = vec![a.src.clone(), docs.clone()];
                a.dests = vec![a.dest.clone(), backup.clone(), ext.clone()];
                a.enabled = false;
                self.sched.form = Some(a);
            }
            "schedformover" => {
                self.settings.mode = hamsooni_zip::settings::UiMode::Easy;
                a.repeat = Repeat::Times(vec![(8, 0), (10, 0), (12, 0), (15, 0), (18, 0)]);
                a.keep = 200;
                a.srcs = vec![a.src.clone(), docs.clone(), desk.clone()];
                a.dests = vec![a.dest.clone(), backup.clone(), ext.clone()];
                self.sched.form = Some(a);
            }
            "schednote" | "schednoteicon" | "schednotelist" | "schednotelisticon" => {
                // 빠진 파일이 있는 백업: 목록에는 「확인 필요」, 이름에는 개수만, 「백업 기록」 창에 파일 이름
                self.settings.icon_toolbar = s.ends_with("icon");
                let list_only = s.starts_with("schednotelist");
                let mut st0 = st(Some(Status::Check), "");
                st0.output = format!("사진 2026-11-19 2100 ({}).zip", t!("{a0}개 빠짐", a0 = 2));
                st0.reason = hamsooni_zip::i18n::join_packed(&[tp!("{a0} 만들고 검사까지 마쳤어요 (파일 {a1}개)", a0 = "사진 2026-11-19 2100 (2개 빠짐).zip", a1 = 40), tp!("열려 있거나 읽을 수 없는 파일 {a0}개는 건너뛰었어요", a0 = 2), tp!("파일 이름은 백업 안의 기록 파일에서 볼 수 있어요")]);
                self.sched.states[0] = st0;
                let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(Ok(sample_note_text()))));
                if !list_only { self.sched.view = Some(super::schedule_ui::NoteView { title: a.name.clone(), slot }); }
            }
            "schednoteform" | "schednoteformicon" => {
                self.settings.icon_toolbar = s == "schednoteformicon";
                self.sched.form = Some(a.clone());
            }
            "schednotesync" | "schednotesyncicon" => {
                self.settings.icon_toolbar = s == "schednotesyncicon";
                let shared = t.join("OneDrive").join("백업");
                a.dest = shared.clone();
                a.dests = vec![shared];
                self.sched.form = Some(a.clone());
            }
            "schedcal" => {
                let st = hamsooni_zip::platform::local_secs_stamp(now);
                let rec = |d: u32, status, detail: &str| {
                    let day = format!("{:04}-{:02}-{:02} 21:00", st.year, st.month, d);
                    hamsooni_zip::schedule::LogRec { id: 1, status, due: Some(day.clone()), start: day, detail: detail.into() }
                };
                let mut cal = super::schedule_cal::CalUi::open(&a, now);
                cal.sel = Some(st.day as u32);
                cal.recs = vec![
                    rec(1, Status::Normal, &tp!("{a0} 만들고 검사까지 마쳤어요 (파일 {a1}개)", a0 = "사진 2026-11-01 2100.zip", a1 = 12)),
                    rec(2, Status::Failed, &tp!("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = "E:")),
                    rec(2, Status::Normal, &tp!("{a0} 만들고 검사까지 마쳤어요 (파일 {a1}개)", a0 = "사진 2026-11-02 2100.zip", a1 = 12)),
                    rec(3, Status::Missed, &tp!("놓친 예약을 이번에는 건너뛰었어요")),
                    rec(st.day as u32, Status::Failed, &tp!("디스크 공간이 모자라요")),
                    rec(st.day as u32, Status::Normal, &tp!("{a0} 만들고 검사까지 마쳤어요 (파일 {a1}개)", a0 = "아주 긴 이름의 가족 사진 2026-11-19 2100 백업 파일", a1 = 3)),
                ];
                self.sched.cal = Some(cal);
            }
            "schedack" => {
                self.sched.form = Some(a);
                self.sched.ack_ask = true;
            }
            "schedmissed" => {
                self.sched.open = false;
                self.sched.missed = vec![(1, now - 7200)];
            }
            "schedfailed" => {
                self.sched.open = false;
                self.sched.failed = vec![
                    hamsooni_zip::schedule::Unseen { id: 1, name: "사진 백업".into(), due: now - 7200, start: now - 7190, reason: tp!("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = "E:") },
                    hamsooni_zip::schedule::Unseen { id: 2, name: t!("문서").into(), due: now - 3600, start: now - 3500, reason: tp!("디스크 공간이 모자라요") },
                ];
            }
            "scheddrivegone" => {
                self.sched.open = false;
                self.sched.list = vec![a.clone()];
                self.sched.failed = vec![hamsooni_zip::schedule::Unseen {
                    id: 1,
                    name: "사진 백업".into(),
                    due: now - 7200,
                    start: now - 7190,
                    reason: tp!("저장 위치({a0})가 빠졌어요. 다시 꽂고 「지금 다시 하기」를 눌러 주세요", a0 = "E:"),
                }];
            }
            "schednotify" => {
                self.sched.open = false;
                self.sched.list = vec![];
                self.sched.notify_ask = true;
            }
            _ => {}
        }
    }
}

impl App {
    /// 설정 잠금 장면 (파일 없이 화면 상태만)
    fn lock_scene(&mut self, s: &str) {
        use super::lock_ui::{LockDlg, LockKind};
        use hamsooni_zip::lock::{Loaded, Lock, Scope, STRONG};
        let fake = Lock { all: false, scopes: vec![Scope::Schedules, Scope::Bookmarks, Scope::SetMove, Scope::Assoc, Scope::NetDelete], params: STRONG, salt: [0; 16], hash: [0; 32], seal: [0; 32] };
        self.lock.state = Some(Loaded::Locked(fake));
        let dlg = |kind, msg: Option<String>| LockDlg { kind, all: false, picks: [true, true, false, true, false, true, true, true, false], cur: PwField::default(), pw: PwField("abcd".into()), pw2: PwField::default(), msg };
        match s {
            "lockcreate" => {
                self.lock.state = Some(Loaded::None);
                self.lock.dlg = Some(dlg(LockKind::Create, Some(t!("두 암호가 달라요").into())));
            }
            "lockunlock" => self.lock.dlg = Some(dlg(LockKind::Unlock, Some(t!("암호가 달라요. {a0}초 뒤에 다시 해 보세요", a0 = 20)))),
            "settingslockedtop" => {
                self.sample_save_folders();
                self.settings_open = true;
            }
            _ => {
                self.sample_save_folders();
                self.settings_open = true;
                super::savefolder::SCROLL_TO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
}
