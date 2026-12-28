//! 글자 잘림·넘침 자동 검사 (시험 전용, `HZ_UI_AUDIT=보고서.txt` 일 때만 켜짐).
//! 한 프로세스 안에서 글자 크기 3단계 × 모든 장면을 차례로 띄우고, 그린 결과(글자 모양)를 살펴
//! - CLIP: 글자가 자기 영역(창·버튼·칸)의 좌우 경계를 넘어 잘림
//! - ELIDE: 「…」로 줄여 그림
//! - OVERLAP: 같은 층에서 글자끼리 겹침
//! - HANGUL: 한국어가 아닌 언어에서, 사용자 자료·상표·언어 자기 이름이 아닌 한글이 화면에 남음
//! - AREA: 창 크기 (언어별로 창이 커지는지 비교용)
//! - WIDGETS: 창마다 누르는 곳의 수·줄 수·자리 (한국어와 나란히 비교용, tools/i18n/layout-compare.py)
//!   을 한 줄씩 적고 창을 닫는다. 평소에는 아무 일도 하지 않는다.
//!
//! HZ_UI_AUDIT_SHOTS=폴더 이면 보통 글자 크기에서 장면마다 사진을 남긴다.
use super::*;
use egui::Rect;
use std::io::Write;

pub(super) struct Audit {
    pub out: PathBuf,
    scenes: Vec<String>,
    idx: usize,
    fs: u8,
    frame: u32,
    lines: Vec<String>,
    /// 보통 글자 크기에서 장면마다 찍을 사진 폴더 (HZ_UI_AUDIT_SHOTS)
    shots: Option<PathBuf>,
    shot_pending: Option<String>,
}

const HELP_IDS: &[&str] = &["start", "keys", "toolbar", "context", "win11menu", "smart", "preview", "results", "pwsplit", "secure", "cleaninfo", "speed", "repair", "names", "formats", "install", "security", "safety", "tidy", "diag", "screeninfo", "faq", "license"];
/// 화면 검사에서 한글로 남아도 되는 값: 상표, 언어 자기 이름, 시험 장면의 사용자 자료(경로·파일 이름·주석).
const HANGUL_ALLOW: &[&str] = &[
    "2026-11-16 09:00:01 [정보] 햄순이zip 이 압축 파일을 열었어요 — 아주 긴 로그 줄은 옆으로 굴려서 봐요 C:\\Users\\USER\\Documents\\아주 긴 폴더\\파일.zip\n둘째 줄\n셋째 줄\n",
    "아주 긴 프로젝트 이름/node_modules, 아주 긴 프로젝트 이름/.git, 아주 긴 프로젝트 이름/target",
    "C:\\Users\\USER\\Downloads\\아주 긴 이름의 암호 걸린 압축 파일 2026-11-16 최종본.zip",
    "회사 자료/2024년/1분기/영업 실적 보고서 2024 최종 수정본 (팀장님 확인 후 다시 고친 것).hwp",
    "사진/2024 여름/바다에서 찍은 아주 긴 이름의 사진 파일 IMG_20240801_153012.jpg",
    "C:\\Users\\USER\\Documents\\아주 긴 이름의 압축 파일 2026-11-16.zip",
    "C:\\Users\\아주긴사용자이름\\Documents\\아주 긴 폴더 이름\\또 다른 폴더\\파일.zip",
    "아주 긴 폴더 이름/제주도 가족 여행 첫째 날 아침 바닷가에서 찍은 사진 파일 0001.jpg",
    "C:\\Users\\USER\\Downloads\\아주 긴 이름의 망가진 압축 파일 (고침).zip",
    "C:\\Users\\USER\\Downloads\\아주 긴 폴더 이름\\hamsooni-zip.exe",
    "C:\\Users\\USER\\OneDrive - 아주 긴 회사 이름 주식회사\\문서\\받은 자료",
    "아주 긴 주석 글입니다. 한 줄이 길어져도 창 밖으로 넘치지 않고 줄이 바뀌어야 해요. ",
    "C:\\Users\\USER\\Documents\\아주 긴 이름의 프로젝트 폴더 이름입니다",
    "C:\\Users\\USER\\Pictures\\아주 긴 이름의 가족 사진 폴더 2026",
    "설치 파일/아주 긴 이름의 설치 프로그램 setup_2026_최종_정말최종.exe",
    "C:\\Users\\USER\\Documents\\업무 메일 2026-11-16.zip",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 이름이 매우 깁니다 1.txt",
    "C:\\Users\\USER\\Downloads\\아주 긴 이름의 압축 파일 폴더",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 이름이 매우 깁니다.txt",
    "D:\\자료\\아주 긴 이름의 프로젝트 자료 2026-11-17 최종본.7z",
    "아주 긴 이름의 여행 사진과 메모 파일 2026년 11월 정리본.txt",
    "C:\\Users\\USER\\Documents\\아주 긴 이름의 자료.zip",
    "프로젝트/문서/아주 긴 이름의 회의록 2024년 4분기 최종본.docx",
    "아주 긴 폴더 이름 파일 이름이 매우 깁니다 01 새 이름.txt",
    "사진/2024 여행/아주 긴 이름의 사진 파일 0001.jpg",
    "D:\\자료\\2026 납품 자료_최종본.zip.압축영수증.txt",
    "C:\\Users\\USER\\Documents\\보고서 폴더.zip",
    "C:\\Users\\USER\\Documents\\보고서 모음.zip",
    "C:\\Users\\USER\\Downloads\\사진 모음.zip",
    "아주 긴 이름의 깨진 압축 파일 2026-11-16.zip",
    "C:\\Users\\USER\\Documents\\보고서 폴더",
    "C:\\Users\\USER\\Downloads\\여행 사진",
    "C:\\Users\\USER\\Documents\\보낼 자료",
    "C:\\Users\\USER\\Documents\\여행 사진",
    "문서/아주 긴 이름의 보고서 최종 진짜 최종.docx",
    "C:\\Users\\USER\\Documents\\프로젝트",
    "2026 납품 자료_최종본.zip.압축영수증.txt",
    "D:\\내 자료\\여름 휴가 사진 (받은 것).zip",
    "회사 자료/2024년/보고서 2024 요약.pdf",
    "동영상/끝이 잘린 아주 긴 이름의 동영상.mp4",
    "C:\\Users\\USER\\Videos\\여행 영상",
    "가족 여행 사진.jpg          .scr",
    "회계 자료 2026년 11월 최종본.xlsx",
    "D:\\자료\\2026 납품 자료_최종본.zip",
    "사진/2024 여름/새로 받은 사진.jpg",
    "D:\\회사 공유 폴더 (보안 지정 보관함)",
    "D:\\내 자료\\여름 휴가 사진 원본.zip",
    "사진 2026-11-02 2100.zip",
    "사진 2026-11-01 2100.zip",
    "사진 2026-11-19 2100.zip",
    "프로젝트/web/node_modules",
    "문서/아주/깊은/폴더/안의/파일.txt",
    "프로젝트/src/__pycache__",
    "회사 공유 폴더 (보안 지정 보관함)",
    "2026 납품 자료_최종본.zip",
    "__MACOSX/._사진.jpg",
    "제주도 가족 여행 첫째 날 오후",
    "D:\\내 자료\\비교 결과.txt",
    "사진/바다에서 찍은 사진.jpg",
    "2026 받은 자료 모음.zip",
    "프로젝트/node_modules",
    "설치 프로그램/setup.exe",
    "비밀/암호 걸린 문서.docx",
    "햄순이 회사 보관함 (지워짐)",
    "4분기 보고서.pdf.exe",
    "프로젝트/readme.txt",
    "큰 디스크 이미지.vhdx",
    "스크립트/자동 실행.ps1",
    "프로젝트/사진/표지.png",
    "프로젝트/회의록.docx",
    "문서/여행 계획.docx",
    "프로젝트/py/.venv",
    "D:\\내 자료\\바탕화면",
    "D:\\내 자료\\다운로드",
    "문서/잘린 파일.hwp",
    "견적서 매크로.docm",
    "회사 자료 (1).7z",
    "제주 여행 사진.zip",
    "회의록 (2).docx",
    "프로그램 설치.zip",
    "큰 자료.7z.001",
    "영상/큰 영상.mp4",
    "프로젝트/target",
    "문서/계약서.pdf",
    "D:\\내 자료\\문서",
    "설치 도우미.exe",
    "도구/run.bat",
    "망가진 사진.jpg",
    "읽어 보세요.txt",
    "보고서 1.docx",
    "표 (2).xlsx",
    "도구/정리.ps1",
    "뒤쪽 자료.txt",
    "앞쪽 자료.txt",
    "바꾼 파일.txt",
    "영상/바다.mp4",
    "프로젝트/.git",
    "햄순이-없는-폴더",
    "비밀/잠긴.txt",
    "여행 사진.z03",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 1 이름이 매우 깁니다.txt",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 2 이름이 매우 깁니다.txt",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 3 이름이 매우 깁니다.txt",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 4 이름이 매우 깁니다.txt",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 5 이름이 매우 깁니다.txt",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 6 이름이 매우 깁니다.txt",
    "아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 7 이름이 매우 깁니다.txt",
    "2024/분기별 보고서/보고서 1.docx",
    "2024/분기별 보고서/보고서 2.docx",
    "2024/분기별 보고서/보고서 3.docx",
    "2024/분기별 보고서/보고서 4.docx",
    "2024/분기별 보고서/보고서 5.docx",
    "2024/분기별 보고서/보고서 6.docx",
    "2024/분기별 보고서/보고서 7.docx",
    "업무 메일/아주 긴 이름의 받은 편지함 보관 파일 0.pst",
    "업무 메일/아주 긴 이름의 받은 편지함 보관 파일 1.pst",
    "업무 메일/아주 긴 이름의 받은 편지함 보관 파일 2.pst",
    "업무 메일/아주 긴 이름의 받은 편지함 보관 파일 3.pst",
    "업무 메일/아주 긴 이름의 받은 편지함 보관 파일 4.pst",
    "업무 메일/아주 긴 이름의 받은 편지함 보관 파일 5.pst",
    "업무 메일/아주 긴 이름의 받은 편지함 보관 파일 6.pst",
    "사진 모음.zip",
    "정리하기.bat",
    "홈페이지.url",
    "사진 모음.7z",
    "사진 3.jpg",
    "보고서.docx",
    "회사 자료.7z",
    "제주 여행 사진",
    "\\\\NAS\\백업",
    "비밀 문서.7z",
    "보고서 2024",
    "프로그램 설치",
    "보고서.zip",
    "햄순이1234",
    "E:\\외장하드",
    "2026 백업",
    "기존.txt",
    "햄순이zip",
    "표.xlsx",
    "메모.txt",
    "자료.txt",
    "백업.zip",
    "USB 백업",
    "바탕 화면",
    "D:\\백업",
    "자료.7z",
    "회사 자료",
    "여행 사진",
    "한국어",
    "햄순이",
    "링크",
];

const WAIT: u32 = 7;

/// 도움말 주제 이름 → 주제 id
pub(super) fn help_id(name: &str) -> Option<&'static str> {
    HELP_IDS.iter().copied().find(|x| *x == name)
}

impl Audit {
    pub(super) fn from_env() -> Option<Self> {
        let out = PathBuf::from(std::env::var_os("HZ_UI_AUDIT")?);
        let mut scenes: Vec<String> = ["main", "firstrun", "firstrun1", "firstrun2", "firstrun2imp", "firstrun3", "firstrunlang", "settings", "settingslang", "help"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        scenes.extend(HELP_IDS.iter().map(|h| format!("help:{h}")));
        scenes.extend(
            ["helpupdates", "about", "mascot", "aboutname", "license", "terms", "diag", "compress", "compress7z", "compressai", "compresspw", "compresszippw", "compresssecure", "convert", "sfx", "password", "remove", "removed", "delete", "drop", "error", "notice", "notices", "noticesbadge", "progress", "open", "openprogress", "confirmbig", "confirmratio", "damaged", "edited", "edited1", "extractedskip", "rescued", "compresszipko", "merge", "confirmmany", "zipnames", "extractedmerge", "missingpiece", "compresszipcrypto", "zipcryptodone", "zipnameswestern", "i18nnames", "sesunsupported", "modify7zrefuse", "results", "repairednopw", "previewtext", "previewimage", "previewpw", "previewdocpw", "previewbig", "previewother", "repaired", "update", "newhome", "downgrade", "trashoffer", "verified", "verifyfail", "hashes", "batchpw", "mixeddrop", "batchtested", "lockedskip", "specialskip", "specialresults", "riskyopen", "riskydetails", "concatzip", "compresssend", "compresssendbad", "cloudopen", "cloudextracted", "compressdev", "devexcluded", "tidystart", "tidysearch", "tidydone", "tidyempty", "tidywarn", "tidysched", "tidyconfirm", "tidyresult", "tidyfilter", "compressname", "tidyfind", "tidyfinding", "tidyfindnone", "tidyfindplain", "indexold", "indexoldpw", "indexoldexpert", "indexoldmany", "indexoldmanynone", "indexoldspace", "indexolddone", "indexolddonemany", "comparing", "comparediff", "comparesame", "comparefail", "comparepw", "comparesaved", "compressest", "compressestmail", "compressestmedia", "compressesting", "compressestnone", "settingsthreads", "settingsthreadwarn", "compressreceipt", "compressexpert", "receiptsame", "receiptdiff", "receiptbad", "receiptmissing", "compressedreceipt", "done7zbig", "done7zsplit", "receiptfail", "avscan", "avscanclean", "avscanunavailable", "open+menu0", "open+menu1", "open+menu2", "open+menu3", "open+menu4", "open+tbextract", "open+tbcompress", "open+tbmore", "open+tiptest", "open+tipextract", "menu0", "menu3", "dropask", "dropask2", "idea", "ideamedia", "easy", "easypack", "easydamaged", "firstrunmode", "compareask", "splitask", "sendcheck", "renameone", "renumber", "props", "progresspaused", "results100k", "settingssave", "settingssaverename", "compresssave", "saveproblem", "saveproblemro", "saveproblemeasy", "sched", "schedportable", "schedcal", "moved", "movedinstall", "aboutdl", "abouttmp", "schedform", "schedformtimes", "schedformexpert", "schedformexpertoff", "schedformoff", "schedformover", "schedformpw", "schedformpwoff", "schedack", "schedmissed", "schedfailed", "scheddrivegone", "schednotify", "lockcreate", "lockunlock", "settingslocked", "settingslockedtop", "tidyformat", "tidynet", "tidynetstart", "tidynetblocked", "tidyserverwarn", "tidyusb", "tidyusbnet", "settingstidy", "settingstidymode", "delallownet", "delallowusb", "settingsparked", "comparedeep"]
                .iter()
                .map(|s| s.to_string()),
        );
        #[cfg(feature = "store")]
        scenes.retain(|s| !PORTABLE_SCENES.contains(&s.as_str()));
        if let Ok(only) = std::env::var("HZ_UI_AUDIT_SCENES") {
            let want: Vec<&str> = only.split(',').collect();
            scenes.retain(|s| want.contains(&s.as_str()));
        }
        let shots = std::env::var_os("HZ_UI_AUDIT_SHOTS").map(PathBuf::from);
        if let Some(d) = &shots {
            if let Err(e) = std::fs::create_dir_all(d) {
                eprintln!("audit: {}: {e}", d.display());
            }
        }
        Some(Audit { out, scenes, idx: 0, fs: 0, frame: 0, lines: vec![], shots, shot_pending: None })
    }
}

/// 스토어판에는 없는 화면 (포터블 전용)
#[cfg(feature = "store")]
const PORTABLE_SCENES: &[&str] = &["remove", "removed", "update", "newhome", "downgrade", "moved", "movedinstall", "aboutdl", "abouttmp", "schedportable", "tidysched"];

/// 장면을 시작할 때 되돌릴 설정·잠금·화면 상태
pub(super) struct SceneBase {
    settings: hamsooni_zip::settings::Settings,
    left_open: Option<bool>,
    settings_page: batch3::SettingsPage,
}

impl App {
    /// 앞 장면이 바꾼 설정·잠금·설정 쪽을 처음 상태로
    fn audit_restore_base(&mut self) {
        let Some(b) = &self.scene_base else {
            self.scene_base = Some(SceneBase { settings: self.settings.clone(), left_open: self.left_open, settings_page: self.settings_page });
            return;
        };
        self.settings = b.settings.clone();
        self.left_open = b.left_open;
        self.settings_page = b.settings_page;
        hamsooni_zip::clockfmt::apply(self.settings.clock_pref);
        self.lock = Default::default();
    }

    pub(super) fn audit_reset(&mut self) {
        self.audit_restore_base();
        batch3::SCROLL_TO_RECEIPT.store(false, std::sync::atomic::Ordering::Relaxed);
        batch3::OPEN_RECEIPT_INFO.store(false, std::sync::atomic::Ordering::Relaxed);
        self.first_run = None;
        self.settings_open = false;
        self.settings_jump_tidy = false;
        self.lang_combo_open = 0;
        self.help_open = false;
        self.help_topic = None;
        self.help_tab = 0;
        self.about_open = false;
        self.license_open = false;
        self.terms_open = false;
        self.story_default = false;
        self.diag_preview = None;
        self.pending = None;
        self.ask = None;
        self.batch = None;
        self.install_reset();
        self.confirm_del = None;
        self.rename_ui = None;
        self.indexold = None;
        self.indexold_offer = None;
        self.props_win = None;
        if let Some(j) = &self.job {
            j.ctl.set_paused(false);
        }
        // 앞 장면에서 연 대화상자가 다음 장면 사진·잘림 검사에 남지 않게 (설정 잠금, 예약 실패, 보내기 확인 등)
        self.send_check = None;
        self.split_ask = None;
        self.lock.dlg = None;
        self.sched.open = false;
        self.sched.form = None;
        self.sched.ack_ask = false;
        self.sched.del_ask = None;
        self.sched.all_ask = false;
        self.sched.note = None;
        self.sched.missed.clear();
        self.sched.failed.clear();
        self.sched.cal = None;
        self.sched.notify_ask = false;
        self.sched.retry_note = None;
        self.save_problem = None;
        self.save_once = None;
        self.save_rename = None;
        self.save_note = None;
        self.thread_warn = None;
        self.easy = Default::default();
        self.mascot_open = false;
        self.undo = None;
        self.after_open = None;
        self.receipt_pick = None;
        self.receipt_picking = false;
        self.open_with_dlg = None;
        self.sfx_self = None;
        self.edit_flow = None;
        self.next_merge = None;
        self.focus_search = false;
        self.content_pw = None;
        self.select_after_open = None;
        self.trash_offer = None;
        self.hash_offer = None;
        self.hash_view = None;
        self.drop_choice = None;
        self.mixed_drop = None;
        self.drop_ask = None;
        self.risk = None;
        self.risk_win = false;
        self.risk_hidden = false;
        self.risk_after_unlock = false;
        self.tidy = None;
        self.compare = None;
        self.avscan = None;
        self.tidy_shown = false;
        self.confirm = None;
        self.merge_ask = None;
        self.add_ask = None;
        self.zip_names = Default::default();
        self.edit_ask = None;
        self.notice = None;
        self.results_win = None;
        self.job = None;
        self.ui_tip = None;
        self.pv = None;
    }

    /// 프레임 시작 때: 장면 바꾸기
    pub(super) fn audit_begin(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.audit.take() else { return };
        ctx.request_repaint();
        for e in ctx.input(|i| i.raw.events.clone()) {
            let egui::Event::Screenshot { image, .. } = e else { continue };
            if let (Some(name), Some(d)) = (a.shot_pending.take(), &a.shots) {
                let p = d.join(format!("{}.png", name.replace([':', '+'], "_")));
                if let Err(e) = uitest::save_png(&p, &image) {
                    eprintln!("audit: {}: {e}", p.display());
                }
            }
        }
        if a.shot_pending.is_some() {
            self.audit = Some(a);
            return;
        }
        a.frame += 1;
        if a.frame == 1 {
            theme::set_font_size(a.fs);
            theme::apply(ctx, self.dark);
            // 닫힌 창이 흐려지며 남아 있으면 다음 장면 사진·자리 비교에 섞인다
            ctx.all_styles_mut(|st| st.animation_time = 0.0);
            self.audit_reset();
            egui::Popup::close_all(ctx);
            let s = a.scenes[a.idx].clone();
            if let Some(h) = s.strip_prefix("help:") {
                self.open_help(None);
                self.help_topic = help_id(h);
            } else if s == "open" || s == "openprogress" {
                if let Some(p) = std::env::var_os("HZ_UI_AUDIT_ARCHIVE") {
                    if self.listing.is_none() {
                        self.open_path(ctx, PathBuf::from(p));
                    }
                }
                if s == "openprogress" {
                    self.show_scenario(ctx, "progress");
                }
            } else if s != "main" {
                self.show_scenario(ctx, &s);
            }
        }
        self.audit = Some(a);
    }

    /// 프레임 끝: 그린 글자 검사
    pub(super) fn audit_end(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.audit.take() else { return };
        if a.frame >= WAIT {
            let tag = format!("{}\t{}\t{}\t{}", hamsooni_zip::i18n::lang(), ["small", "normal", "large"][a.fs as usize], ctx.pixels_per_point(), a.scenes[a.idx]);
            collect(ctx, &tag, &mut a.lines);
            if a.fs == 1 && a.shots.is_some() {
                a.shot_pending = Some(a.scenes[a.idx].clone());
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            a.frame = 0;
            a.idx += 1;
            if a.idx >= a.scenes.len() {
                a.idx = 0;
                a.fs += 1;
                if a.fs > 2 {
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&a.out) {
                        for l in &a.lines {
                            let _ = writeln!(f, "{l}");
                        }
                        let _ = writeln!(f, "DONE\t{}\t{}", hamsooni_zip::i18n::lang(), ctx.pixels_per_point());
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }
        self.audit = Some(a);
    }
}

struct T {
    text: String,
    rect: Rect,
    clip: Rect,
    layer: egui::LayerId,
    rows: usize,
    /// 줄마다의 자리 (여러 줄 글은 감싸는 네모가 옆 단추와 겹쳐 보이므로 줄끼리 비교)
    parts: Vec<Rect>,
    /// 글꼴별 글자 (빠진 글자·아이콘 찾기)
    secs: Vec<(String, egui::FontId)>,
}

fn walk(s: &egui::Shape, clip: Rect, layer: egui::LayerId, out: &mut Vec<T>, lines: &mut Vec<String>, tag: &str) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, layer, out, lines, tag)),
        egui::Shape::Text(t) => {
            let text = t.galley.text().replace(['\n', '\t'], " ");
            if text.trim().is_empty() {
                return;
            }
            let rect = t.galley.mesh_bounds.translate(t.pos.to_vec2());
            if !rect.is_positive() {
                return;
            }
            if t.galley.elided {
                lines.push(format!("{tag}\tELIDE\t{text}"));
            }
            let job = &t.galley.job;
            let secs = job.sections.iter().filter_map(|sec| job.text.get(sec.byte_range.start.0..sec.byte_range.end.0).map(|x| (x.to_string(), sec.format.font_id.clone()))).collect();
            let parts = if t.galley.rows.len() > 1 {
                t.galley.rows.iter().filter(|r| !r.glyphs.is_empty()).map(|r| r.rect().translate(t.pos.to_vec2())).collect()
            } else {
                vec![rect]
            };
            out.push(T { text, rect, clip, layer, rows: t.galley.rows.len(), parts, secs });
        }
        _ => {}
    }
}


fn is_hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

/// 라이선스·이용 조건·진단 보고서 본문은 기획상 한국어. 화면 뼈대 번역은 다른 장면에서 검사한다.
const HANGUL_SKIP_SCENES: &[&str] = &["license", "terms", "diag"];

fn allow_frags() -> Vec<&'static str> {
    let mut v: Vec<&str> = HANGUL_ALLOW.to_vec();
    for a in HANGUL_ALLOW {
        for part in a.split(['/', '\\']) {
            let part = part.trim();
            if part.chars().any(is_hangul) {
                v.push(part);
            }
        }
    }
    v.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));
    v.dedup();
    v
}

fn hangul_span(s: &str) -> Option<&str> {
    let start = s.find(is_hangul)?;
    let (end, ch) = s.char_indices().rev().find(|(_, c)| is_hangul(*c))?;
    Some(&s[start..end + ch.len_utf8()])
}

/// 사용자 자료·상표·자기 이름을 뺀 뒤에도 한글이 남으면 번역 누수.
/// 경로 조각과, 줄임표로 잘린 이름(허용 조각의 앞/뒤)은 사용자 자료로 본다.
fn hangul_leak(text: &str) -> bool {
    if !text.chars().any(is_hangul) {
        return false;
    }
    let frags = allow_frags();
    let mut rest = text.to_string();
    for a in &frags {
        if !a.is_empty() && rest.contains(*a) {
            rest = rest.replace(*a, "\u{200b}");
        }
    }
    if !rest.chars().any(is_hangul) {
        return false;
    }
    let Some(raw) = hangul_span(&rest) else { return false };
    let ok = |part: &str| frags.iter().any(|a| a.starts_with(part) || a.ends_with(part) || a.contains(part));
    // 가운데가 줄임표로 잘린 이름: 「아주 긴… 가족 사진 폴더」
    let pieces: Vec<&str> = raw.split(['…', '⋯']).flat_map(|s| s.split("...")).map(str::trim).filter(|s| s.chars().any(is_hangul)).collect();
    if pieces.len() > 1 && pieces.iter().all(|p| ok(p)) {
        return false;
    }
    let span = raw.replace(['…', '⋯'], "").replace("...", "");
    if !span.chars().any(is_hangul) {
        return false;
    }
    // 같은 사용자 자료가 여러 번 이어지거나, 앞만 같고 뒤가 잘린 긴 로그
    let long = |a: &str| a.chars().filter(|&c| is_hangul(c)).count() >= 8;
    if frags.iter().any(|a| long(a) && (span.starts_with(*a) || text.contains(*a))) {
        return false;
    }
    !ok(&span)
}

fn collect(ctx: &egui::Context, tag: &str, lines: &mut Vec<String>) {
    let screen = ctx.content_rect();
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut ts: Vec<T> = vec![];
    ctx.graphics(|g| {
        for l in &layers {
            if let Some(pl) = g.get(*l) {
                for cs in pl.all_entries() {
                    walk(&cs.shape, cs.clip_rect, *l, &mut ts, lines, tag);
                }
            }
        }
    });
    if std::env::var_os("HZ_UI_AUDIT_DUMP").is_some() {
        for t in &ts {
            lines.push(format!("{tag}\tTEXT\t{}\t{}\tclip={}\t{:?}\trows={}\t{:?}", t.text, fmt(t.rect), fmt(t.clip), t.layer.id.short_debug_format(), t.rows, t.layer.order));
        }
    }
    if hamsooni_zip::i18n::lang() != "ko" {
        let scene = tag.split('\t').nth(3).unwrap_or("");
        if !HANGUL_SKIP_SCENES.contains(&scene) {
            for t in &ts {
                if hangul_leak(&t.text) {
                    lines.push(format!("{tag}\tHANGUL\t{}", t.text.replace(['\n', '\t'], " ")));
                }
            }
        }
    }
    // 글꼴에 없는 글자 — egui has_glyph 는 대체 글꼴(NotoEmoji 등)을 못 봐 오탐이 많아 HZ_UI_AUDIT_GLYPH=1 일 때만.
    // 실제 검사는 theme::tests::every_symbol_on_screen_has_a_glyph (글꼴 cmap 직접)
    let glyph = std::env::var_os("HZ_UI_AUDIT_GLYPH").is_some();
    ctx.fonts_mut(|f| if glyph {
        for t in &ts {
            let mut miss: Vec<String> = vec![];
            for (x, fid) in &t.secs {
                for c in x.chars() {
                    if !c.is_whitespace() && !c.is_control() && !('\u{fe00}'..='\u{fe0f}').contains(&c) && c != '\u{200d}' && !f.has_glyph(fid, c) {
                        let m = format!("U+{:04X}", c as u32);
                        if !miss.contains(&m) {
                            miss.push(m);
                        }
                    }
                }
            }
            if !miss.is_empty() {
                lines.push(format!("{tag}\tGLYPH\t{}\t{}", t.text, miss.join(",")));
            }
        }
    });
    for t in &ts {
        let vis_y = t.rect.max.y > t.clip.min.y + 2.0 && t.rect.min.y < t.clip.max.y - 2.0;
        if !vis_y || t.clip.width() < 1.0 {
            continue;
        }
        let over_l = t.clip.min.x - t.rect.min.x;
        let over_r = t.rect.max.x - t.clip.max.x;
        if over_l > 1.5 || over_r > 1.5 {
            lines.push(format!("{tag}\tCLIP\t{}\t{:.0}px\t{}", t.text, over_l.max(over_r), fmt(t.rect)));
        }
        if t.rect.max.x > screen.max.x + 1.0 || t.rect.min.x < screen.min.x - 1.0 {
            lines.push(format!("{tag}\tOFFSCREEN\t{}\t{}", t.text, fmt(t.rect)));
        }
    }
    for i in 0..ts.len() {
        for j in i + 1..ts.len() {
            let (a, b) = (&ts[i], &ts[j]);
            if a.layer != b.layer {
                continue;
            }
            let ia = a.rect.shrink(1.5).intersect(b.rect.shrink(1.5));
            let rows_meet = a.parts.iter().any(|x| b.parts.iter().any(|y| {
                let i = x.shrink(1.5).intersect(y.shrink(1.5));
                i.is_positive() && i.area() > 6.0
            }));
            if rows_meet && ia.is_positive() && ia.area() > 6.0 {
                let vis = a.clip.intersect(b.clip).intersect(ia);
                if vis.is_positive() && vis.area() > 6.0 {
                    lines.push(format!("{tag}\tOVERLAP\t{}\t|\t{}\t{}", a.text, b.text, fmt(ia)));
                }
            }
        }
    }
    let painted: std::collections::HashSet<egui::LayerId> = ts.iter().map(|t| t.layer).collect();
    for l in &layers {
        if painted.contains(l) && (l.order == egui::Order::Middle || l.order == egui::Order::Foreground) {
            if let Some(r) = ctx.memory(|m| m.area_rect(l.id)) {
                lines.push(format!("{tag}\tAREA\t{:?}\t{:.0}x{:.0}", l.id.short_debug_format(), r.width(), r.height()));
            }
        }
    }
    // 누르는 곳 배치 (언어끼리 비교용)
    let wins: Vec<(egui::LayerId, Rect)> = layers
        .iter()
        .filter(|l| painted.contains(l) && (l.order == egui::Order::Middle || l.order == egui::Order::Foreground))
        .filter_map(|l| ctx.memory(|m| m.area_rect(l.id)).map(|r| (*l, r)))
        .collect();
    let hot = ctx.interactive_rects_last_pass();
    for (l, r) in &wins {
        let mut mine: Vec<Rect> = hot
            .iter()
            .filter(|h| {
                let c = h.center();
                r.contains(c) && !wins.iter().any(|(_, o)| o.area() < r.area() && o.contains(c))
            })
            .map(|h| h.translate(-r.min.to_vec2()))
            .collect();
        if mine.is_empty() {
            continue;
        }
        mine.sort_by(|a, b| a.center().y.total_cmp(&b.center().y).then(a.center().x.total_cmp(&b.center().x)));
        let mut rows = 1;
        for w in mine.windows(2) {
            if w[1].center().y - w[0].center().y > 6.0 {
                rows += 1;
            }
        }
        let list: Vec<String> = mine.iter().map(|h| fmt(*h)).collect();
        lines.push(format!("{tag}\tWIDGETS\t{:?}\t{:.0}x{:.0}\tn={}\trows={rows}\t{}", l.id.short_debug_format(), r.width(), r.height(), mine.len(), list.join(" ")));
    }
}

fn fmt(r: Rect) -> String {
    format!("{:.0},{:.0}-{:.0},{:.0}", r.min.x, r.min.y, r.max.x, r.max.y)
}

#[cfg(test)]
mod hangul_tests {
    use super::{hangul_leak, is_hangul};

    #[test]
    fn user_data_and_cut_names_are_allowed() {
        assert!(!hangul_leak("Fotosicherung"));
        assert!(!hangul_leak("📦 Compress 아주 긴 이름의 프로젝트 폴더 이름입니다"));
        assert!(!hangul_leak("📁 다운로드"));
        assert!(!hangul_leak("Left: 여름 휴가 사진 원본.zip"));
        assert!(!hangul_leak("Location: D:\\내 자료"));
        assert!(!hangul_leak("사진/2024 여름"));
        assert!(!hangul_leak("문서"));
        assert!(!hangul_leak("C:\\Users\\USER\\Pictur…주 긴 이름의 가족 사진 폴더 2026"));
        assert!(!hangul_leak("できる名前: C__Users_USER_Pictures_아주 긴… 가족 사진 폴더 2026 YYYY-MM-DD HHMM.zip"));
        assert!(!hangul_leak("햄순이zip"));
        assert!(!hangul_leak("한국어"));
        assert!(!hangul_leak("  · 아주 긴 폴더 이름/또 다른 긴 폴더 이름/파일 1 이름이 매우 깁니다.txt"));
        assert!(!hangul_leak("  · 2024/분기별 보고서/보고서 1.docx"));
        assert!(!hangul_leak("  · 업무 메일/아주 긴 이름의 받은 편지함 보관 파일 0.pst: Skipped: in use by another program (locked)"));
        let log = "2026-11-16 09:00:01 [정보] 햄순이zip 이 압축 파일을 열었어요 — 아주 긴 로그 줄은 옆으로 굴려서 봐요 C:\\Users\\USER\\Documents\\아주 긴 폴더\\파일.zip\n둘째 줄\n셋째 줄\n";
        assert!(!hangul_leak(&log.repeat(40)));
    }

    #[test]
    fn leftover_korean_ui_is_a_leak() {
        assert!(hangul_leak("• 임시 폴더와 충돌 보고서 (%LOCALAPPDATA%\\HamsooniZip, 포터블이면 exe 옆 폴더)"));
        assert!(hangul_leak("Grund: 저장 폴더를 찾을 수 없어요 (USB가 빠졌나요?)"));
        assert!(is_hangul('가'));
        assert!(!is_hangul('G'));
    }
}
