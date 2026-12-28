//! 사용자 설정 (테마·첫 실행 완료·암호 두 번 확인 등). 암호는 절대 넣지 않는다.
//! 위치: 휴대용이면 exe 옆 `hamsooni-zip.settings`, 아니면 `%LOCALAPPDATA%\HamsooniZip\settings.txt`.
//! 시험용으로 `HZ_CONFIG_DIR` 을 주면 그 폴더의 `settings.txt` 를 쓴다 (실제 설정을 건드리지 않음).
//! 형식: `키=값` 한 줄씩 (UTF-8). 모르는 키는 무시하고, 깨진 파일이면 기본값으로 시작한다.
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeColor {
    Pink,
    Blue,
    Green,
    White,
    Burgundy,
}

impl ThemeColor {
    pub const ALL: [ThemeColor; 5] = [ThemeColor::Pink, ThemeColor::Blue, ThemeColor::Green, ThemeColor::White, ThemeColor::Burgundy];
    pub fn key(self) -> &'static str {
        match self {
            ThemeColor::Pink => "pink",
            ThemeColor::Blue => "blue",
            ThemeColor::Green => "green",
            ThemeColor::White => "white",
            ThemeColor::Burgundy => "burgundy",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ThemeColor::Pink => "핑크",
            ThemeColor::Blue => "블루",
            ThemeColor::Green => "연두",
            ThemeColor::White => "화이트",
            ThemeColor::Burgundy => "버건디",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        // 예전 네이비·라이트 블루는 블루 하나로 합침
        if s == "navy" || s == "lightblue" {
            return Some(ThemeColor::Blue);
        }
        Self::ALL.into_iter().find(|t| t.key() == s)
    }
}

/// 밝기: 윈도우 설정 따라가기 / 늘 밝게 / 늘 어둡게
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brightness {
    System,
    Light,
    Dark,
}

impl Brightness {
    fn key(self) -> &'static str {
        match self {
            Brightness::System => "system",
            Brightness::Light => "light",
            Brightness::Dark => "dark",
        }
    }
    fn from_key(s: &str) -> Option<Self> {
        match s {
            "system" => Some(Brightness::System),
            "light" => Some(Brightness::Light),
            "dark" => Some(Brightness::Dark),
            _ => None,
        }
    }
}

/// 메일용 나누기의 메일 서비스 갈래. 조각 크기만 다름
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailKind {
    /// 일반 첨부가 파일 하나 10MB 까지인 메일 (네이버 등): 조각 9MB.
    /// 네이버 고객센터 21295: 「1개에 10MB가 넘지 않는 파일을 일반 파일로 분류」 — 파일 크기 기준이라 인코딩으로 부푸는 몫은 따로 안 뺌
    Small10,
    /// 20MB 이상 첨부되는 메일 (지메일·아웃룩): 조각 13MB (첨부는 약 1.37배로 커져 20MB 안)
    Big20,
}

impl MailKind {
    pub fn key(self) -> &'static str {
        match self {
            MailKind::Small10 => "10mb",
            MailKind::Big20 => "20mb",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "10mb" => Some(MailKind::Small10),
            "20mb" => Some(MailKind::Big20),
            _ => None,
        }
    }
    /// 한 조각 크기 (바이트)
    pub fn piece(self) -> u64 {
        match self {
            MailKind::Small10 => crate::compress::SPLIT_EMAIL_10,
            MailKind::Big20 => crate::compress::SPLIT_EMAIL,
        }
    }
    /// 한 조각 크기 (MB, 화면 표시용)
    pub fn piece_mb(self) -> u64 {
        self.piece() >> 20
    }
    /// 고른 적이 없을 때: 한국어 화면이면 10MB급(네이버), 아니면 13MB
    pub fn default_for(lang: &str) -> Self {
        if lang == "ko" { MailKind::Small10 } else { MailKind::Big20 }
    }
}

/// 화면 모드. 엔진·안전 검사는 모든 모드가 같다 (모드는 보이는 화면만 바꿈)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UiMode {
    /// 쉬운 모드: 큰 [압축하기]·[풀기] 단추만
    Easy,
    /// 일반 모드: 지금 화면 (기본)
    #[default]
    Normal,
    /// 전문가 모드: 일반 화면 + 압축 창 「전문가 설정」. 설정에서만 켬 (보기 메뉴에는 켰을 때만 보임)
    Expert,
}

impl UiMode {
    pub fn key(self) -> &'static str {
        match self {
            UiMode::Easy => "easy",
            UiMode::Normal => "normal",
            UiMode::Expert => "expert",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "easy" => Some(UiMode::Easy),
            "normal" => Some(UiMode::Normal),
            "expert" => Some(UiMode::Expert),
            _ => None,
        }
    }
    /// 화면에 쉬운 모드를 쓸지 (전문가 모드는 일반 화면 + 더 보이는 설정)
    pub fn is_easy(self) -> bool {
        self == UiMode::Easy
    }
}

/// 언어 설정값 "system" = 윈도우 표시 언어를 따름 (기본)
pub const LANG_SYSTEM: &str = "system";

/// 기획 I 의 12개 언어: (코드, 표시 이름, 번역 완료). 번역이 들어오면 true 로 바꾼다.
pub const LANGS: &[(&str, &str, bool)] = &[
    ("ko", "한국어", true),
    ("en", "English", true),
    ("zh-Hans", "简体中文", true),
    ("zh-Hant", "繁體中文", true),
    ("ja", "日本語", true),
    ("es", "Español", true),
    ("de", "Deutsch", true),
    ("fr", "Français", true),
    ("ru", "Русский", true),
    ("pt", "Português", true),
    ("vi", "Tiếng Việt", true),
    ("id", "Bahasa Indonesia", true),
];

/// 실제로 쓸 언어 코드 (시스템 언어면 윈도우 표시 언어)
pub fn effective_lang(setting: &str) -> String {
    if setting == LANG_SYSTEM { detect_lang() } else { setting.to_string() }
}

/// 언어 코드의 표시 이름
pub fn lang_label(code: &str) -> &'static str {
    LANGS.iter().find(|(c, _, _)| *c == code).map(|(_, n, _)| *n).unwrap_or("한국어")
}

/// 「 보내기 좋게」 기본 조각 크기(MB) — compress::SPLIT_EMAIL 과 같음
pub const SEND_MB_DEFAULT: u32 = 13;
pub const SEND_MB_MAX: u32 = 1_000_000;

/// 실제로 시험한 코어 수. 일반·쉬운 모드는 여기까지만 고르고 쓴다 (33 이상은 전문가 모드에서만, 「실험 기능」)
pub const THREADS_TESTED: u16 = 32;

/// 코어 수 설정의 위쪽 끝 (실제로는 이 PC 의 논리 코어 수로 다시 줄임)
pub const THREADS_MAX: u16 = 1024;

/// 일반·쉬운 모드에서 상세 모드로 정한 32 초과 값을, 같은 칸을 만져서 조용히 덮지 않기 위함.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadChange {
    Keep,
    Apply(u16),
    /// 바꾸기 전에 「상세에서 정한 N개가 바뀌어요」를 보여 줌
    Warn { from: u16, to: u16 },
}

pub fn thread_change(stored: u16, requested: u16, expert: bool) -> ThreadChange {
    if requested == stored {
        ThreadChange::Keep
    } else if !expert && stored > THREADS_TESTED {
        ThreadChange::Warn { from: stored, to: requested }
    } else {
        ThreadChange::Apply(requested)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub first_run_done: bool,
    /// 화면 모드 (기본 일반, 일반이면 파일에 적지 않음)
    pub mode: UiMode,
    /// 압축 설정 창의 「햄순이 생각 」 칸을 펼쳐 둘지 (기본 펼침, 접으면 기억)
    pub idea_pane: bool,
    /// 마지막으로 고른 메일 서비스 갈래 (없으면 화면 언어로 정함, 고른 뒤에만 파일에 적음)
    pub mail: Option<MailKind>,
    pub theme: ThemeColor,
    pub brightness: Brightness,
    /// 예약 시각 표시: 윈도우 시계 따라가기 / 오전·오후 / 24시간 (저장 값은 항상 24시간)
    pub clock_pref: crate::clockfmt::ClockPref,
    /// 압축할 때 암호를 두 번 입력 (기본 꺼짐)
    pub pw_confirm: bool,
    /// 고른 언어 (윈도우 언어로 미리 고름)
    pub lang: String,
    /// 글자 크기: 0 작게, 1 보통(기본), 2 크게
    pub font_size: u8,
    /// 맥 전용 보조 파일(__MACOSX 등)도 풀기 (기본 꺼짐 = 뺌)
    pub keep_mac_files: bool,
    /// 마지막으로 고른 ZIP 압축 방식 (None = 아직 안 고름 → `compress::DEFAULT_ZIP_METHOD`)
    pub zip_method: Option<crate::compress::Method>,
    /// 마지막으로 고른 압축 강도 (None = 보통)
    pub level: Option<crate::compress::Level>,
    /// 「압축 파일 정보 지우기」 기본으로 켜기 (기본 꺼짐). 압축 창의 같은 체크의 처음 값
    pub clean_info: bool,
    /// 그때 지울 것 (보조 파일·시각·주석·사진 위치). 처음에는 모두 켜짐, 고른 것을 기억
    pub clean_items: crate::cleaninfo::CleanOpts,
    /// 풀기 결과 자세히 보기 (기본 꺼짐): 풀고 나면 항목별 결과 창
    pub result_details: bool,
    /// 「여러 코어로 만들기」 (기본 켜짐)
    pub fast: bool,
    /// 「이미 압축된 파일은 그대로 담기」 (기본 켜짐)
    pub keep_compressed: bool,
    /// 탐색기 「바로 ZIP 압축」이 잘 끝나면 작은 진행 창을 닫기 (기본 켜짐, 옛 파일에 없으면 켜짐)
    pub quickzip_close: bool,
    /// 압축 파일 안 미리 보기 창. 기본 꺼짐: 좁은 화면에서 목록을 넓게, 고르기만 해도 풀지 않게
    pub preview_pane: bool,
    /// 다 푼(실패 0) 압축 파일을 휴지통으로 보낼지 묻기 (기본 꺼짐)
    pub trash_after_extract: bool,
    /// 풀기를 마치면 풀린 폴더를 탐색기로 열기 (기본 꺼짐: 고른 때만)
    pub open_after_extract: bool,
    /// 압축한 뒤 끝까지 풀어 검사 + SHA-256 (기본 켜짐: ZIP 은 1GB 에 몇 초, 7Z 는 몇 %)
    pub verify_after: bool,
    /// 압축 파일 정리에서 NAS·서버(네트워크) 폴더의 파일은 지우지 않음 (기본 켜짐, 끄면 영구 삭제 확인을 거쳐서만)
    pub net_delete_block: bool,
    /// 압축 파일 정리에서 휴지통이 없는 USB·이동식 드라이브의 파일은 지우지 않음 (기본 켜짐, 끄면 영구 삭제 확인을 거쳐서만). 옛 파일에 없으면 켜짐
    pub usb_delete_block: bool,
    /// 상세 모드 「정리 찾기 세부 조정」 (일반·쉬운 모드에서는 쓰지 않고 기본값)
    pub tidy_tune: crate::tidy::Tune,
    /// 상세 모드 「추가 세부 조정」. 일반·쉬운 모드에서는 기본값. 이 PC 에만 저장, 통신 없음.
    pub expert_tune: crate::expert::Tune,
    /// 예약 성공 알림 (기본 꺼짐). 모드와 상관없이 적용. 이 PC 에만 저장, 통신 없음.
    pub sched_ok_notify: bool,
    /// 첫 예약 저장 때 성공 알림을 이미 물었는지. 이 PC 에만 저장, 통신 없음.
    pub sched_ok_notify_asked: bool,
    /// 예약 암호를 켤 때 「실시간 보호가 꺼져 있어요」 안내를 「다시 보지 않기」로 껐음 (켜면 파일에 적음)
    pub av_hint_off: bool,
    /// 새 압축 파일 이름 뒤에 오늘 날짜 (기본 꺼짐)
    pub name_date: bool,
    /// 「 보내기 좋게」 한 조각 크기(MB). 0 = 안 나눔. 기본 13 (메일 20MB 제한에 맞음)
    pub send_mb: u32,
    /// plan2 말투: 기다릴 때·잘 끝났을 때·빈 화면에만 햄순이 말투 (기본 켜짐). 끄면 모두 평범한 말
    pub cute_tone: bool,
    /// plan2 4: 압축할 때 내용으로 이름 제안 (기본 켜짐, 제안만 — 자동으로 바꾸지 않음)
    pub name_suggest: bool,
    /// plan2 5: 압축영수증 0 = 안 만듦(기본), 1 = 요약만, 2 = 파일 목록, 3 = 파일별 SHA-256
    pub receipt: u8,
    /// 압축에 쓸 코어 수 0 = 자동(코어−1, 최대 8), 1~논리 코어 수
    pub threads: u16,
    /// 「새 집」 알림: 처음 실행한 날·다시 물어도 되는 날·다시 묻지 않기 (이 PC 것 — 설정 내보내기에는 안 들어감)
    pub newhome: crate::newhome::State,
    /// 위쪽 도구 막대 모양: false = 글자 모드(기본), true = 아이콘 모드 (마우스를 올리면 이름이 뜸)
    pub icon_toolbar: bool,
    /// 저장 위치 즐겨찾기 (경로·이름, 상세 30·일반 10)
    pub save_folders: Vec<crate::savedest::Folder>,
    /// 저장 위치 기본값 (매번 묻기·원본 폴더·즐겨찾기 하나)
    pub save_default: crate::savedest::SaveDefault,
    /// 형식별 연결 프로그램 (이 프로그램만 기억, 윈도우 기본 앱은 바꾸지 않음)
    pub open_with: Vec<crate::openwith::Override>,
    /// 마지막으로 고른 연결 프로그램
    pub open_with_last: std::path::PathBuf,
    /// 설정 잠금 표시 (잠금 기록이 지워졌는지 알아보는 짝 — 잠금 자체는 settings-lock.txt)
    pub locked: bool,
    /// 설정 창 「햄순이 생각」 칸을 펼쳐 둘지
    pub settings_idea: bool,
    /// 사용자가 접기·펼치기를 눌러 값을 정했는지. 아니면 짧은 화면은 접고 큰 화면은 펼침
    pub settings_idea_set: bool,
    /// 왼쪽 창 즐겨찾기. None 이면 기본(바탕화면·문서·다운로드). Some 은 사용자가 손본 목록
    pub fav_folders: Option<Vec<crate::favplace::Item>>,
    /// 왼쪽 창 「즐겨찾기」 묶음을 펼쳐 둘지 (기본 펼침)
    pub fav_open: bool,
    /// 왼쪽 창 「내 PC」(드라이브) 묶음을 펼쳐 둘지 (기본 펼침)
    pub pc_open: bool,
    /// 사용자가 「즐겨찾기」·「내 PC」 묶음을 직접 열고 접었는지. 아니면 짧은 화면에서 둘 다 접어 두고, 긴 화면에서는 fav_open·pc_open 대로
    pub places_open_set: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { first_run_done: false, mode: UiMode::Normal, idea_pane: true, mail: None, theme: ThemeColor::Pink, brightness: Brightness::System, clock_pref: crate::clockfmt::ClockPref::Auto, pw_confirm: true, lang: LANG_SYSTEM.to_string(), font_size: 1, keep_mac_files: false, zip_method: None, level: None, clean_info: false, clean_items: crate::cleaninfo::CleanOpts::ALL, result_details: false, fast: true, keep_compressed: true, quickzip_close: true, preview_pane: false, trash_after_extract: false, open_after_extract: true, verify_after: true, net_delete_block: true, usb_delete_block: true, tidy_tune: crate::tidy::Tune { depth: 4, max_found: 5_000, net_slow: true, timeout_s: 2 }, expert_tune: crate::expert::Tune::default(), sched_ok_notify: false, sched_ok_notify_asked: false, av_hint_off: false, name_date: false, send_mb: SEND_MB_DEFAULT, cute_tone: true, name_suggest: true, receipt: 0, threads: 0, newhome: crate::newhome::State { first_day: 0, next_day: 0, off: false }, icon_toolbar: false, save_folders: Vec::new(), save_default: crate::savedest::SaveDefault::Source, open_with: Vec::new(), open_with_last: std::path::PathBuf::new(), locked: false, settings_idea: true, settings_idea_set: false, fav_folders: None, fav_open: true, pc_open: true, places_open_set: false }
    }
}

impl Settings {
    /// 압축할 때 실제로 지울 것 (끄면 아무것도)
    pub fn clean_opts(&self) -> crate::cleaninfo::CleanOpts {
        if self.clean_info {
            self.clean_items
        } else {
            crate::cleaninfo::CleanOpts::NONE
        }
    }

    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        // 메모장 등으로 고쳐 저장하면 맨 앞에 BOM 이 붙는다 → 첫 줄 키를 못 읽던 것
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut saw_save_default = false;
        let mut _saw_fav = false;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "first_run_done" => s.first_run_done = v == "1",
                "mode" => s.mode = UiMode::from_key(v).unwrap_or(s.mode),
                "idea_pane" => s.idea_pane = v != "0",
                "mail_service" => s.mail = MailKind::from_key(v).or(s.mail),
                "theme" => s.theme = ThemeColor::from_key(v).unwrap_or(s.theme),
                "brightness" => s.brightness = Brightness::from_key(v).unwrap_or(s.brightness),
                "clock_format" => s.clock_pref = crate::clockfmt::ClockPref::from_key(v).unwrap_or(s.clock_pref),
                "pw_confirm" => s.pw_confirm = v == "1",
                "keep_mac_files" => s.keep_mac_files = v == "1",
                "clean_info" => s.clean_info = v == "1",
                "clean_info_items" => s.clean_items = crate::cleaninfo::CleanOpts::parse(v).unwrap_or(s.clean_items),
                "result_details" => s.result_details = v == "1",
                "fast_compress" => s.fast = v != "0",
                "keep_compressed" => s.keep_compressed = v != "0",
                "quickzip_close_when_done" => s.quickzip_close = v != "0",
                "preview_pane" => s.preview_pane = v == "1",
                "trash_after_extract" => s.trash_after_extract = v == "1",
                "open_after_extract" => s.open_after_extract = v == "1",
                "verify_after_compress" => s.verify_after = v != "0",
                "tidy_net_delete_block" => s.net_delete_block = v != "0",
                "tidy_usb_delete_block" => s.usb_delete_block = v != "0",
                "tidy_depth" => s.tidy_tune.depth = v.parse().unwrap_or(s.tidy_tune.depth),
                "tidy_max" => s.tidy_tune.max_found = v.parse().unwrap_or(s.tidy_tune.max_found),
                "tidy_net_pace" => s.tidy_tune.net_slow = v != "normal",
                "tidy_timeout" => s.tidy_tune.timeout_s = v.parse().unwrap_or(s.tidy_tune.timeout_s),
                "expert_sevenz_mem_mb" => s.expert_tune.sevenz_mem_mb = v.parse().unwrap_or(s.expert_tune.sevenz_mem_mb),
                "expert_confirm_big_gb" => s.expert_tune.confirm_big_gb = v.parse().unwrap_or(s.expert_tune.confirm_big_gb),
                "expert_confirm_many" => s.expert_tune.confirm_many = v.parse().unwrap_or(s.expert_tune.confirm_many),
                "expert_notify_min_s" => s.expert_tune.notify_min_s = v.parse().unwrap_or(s.expert_tune.notify_min_s),
                "expert_preview_windows" => s.expert_tune.preview_windows = v.parse().unwrap_or(s.expert_tune.preview_windows),
                "expert_sched_ok_notify" => s.expert_tune.sched_ok_notify = v == "1",
                "sched_ok_notify" => s.sched_ok_notify = v == "1",
                "sched_ok_notify_asked" => s.sched_ok_notify_asked = v == "1",
                "av_hint_off" => s.av_hint_off = v == "1",
                "expert_video_thumb_mb" => s.expert_tune.video_thumb_mb = v.parse().unwrap_or(s.expert_tune.video_thumb_mb),
                "expert_video_thumb_s" => s.expert_tune.video_thumb_s = v.parse().unwrap_or(s.expert_tune.video_thumb_s),
                "expert_doc_preview" => s.expert_tune.doc_preview = v == "1",
                "name_with_date" => s.name_date = v == "1",
                "cute_tone" => s.cute_tone = v != "0",
                "toolbar" => s.icon_toolbar = v == "icon",
                "name_suggest" => s.name_suggest = v != "0",
                "receipt" => s.receipt = v.parse::<u8>().ok().filter(|n| *n <= 3).unwrap_or(s.receipt),
                "compress_threads" => s.threads = v.parse::<u16>().ok().filter(|n| *n <= THREADS_MAX).unwrap_or(s.threads),
                "first_run_day" => s.newhome.first_day = v.parse::<i64>().ok().filter(|n| *n >= 0).unwrap_or(0),
                "newhome_next" => s.newhome.next_day = v.parse::<i64>().ok().filter(|n| *n >= 0).unwrap_or(0),
                "newhome_off" => s.newhome.off = v == "1",
                "save_folder" => {
                    if let Some(f) = crate::savedest::decode(v) {
                        if let Ok(i) = crate::savedest::add(&mut s.save_folders, f.path.clone()) {
                            s.save_folders[i].name = f.name;
                        }
                    }
                }
                "save_default" => { saw_save_default = true; s.save_default = crate::savedest::SaveDefault::from_key(v).unwrap_or(crate::savedest::SaveDefault::Ask); }
                "open_with" => {
                    if let Some(o) = crate::openwith::Override::decode(v) {
                        if crate::openwith::path_is_safe(&o.app) {
                            crate::openwith::set(&mut s.open_with, &o.ext, o.app);
                        }
                    }
                }
                "open_with_last" => {
                    let p = std::path::PathBuf::from(v);
                    if crate::openwith::path_is_safe(&p) {
                        s.open_with_last = p;
                    }
                }
                "locked" => s.locked = v == "1",
                "send_split_mb" => s.send_mb = v.parse::<u32>().ok().filter(|n| *n <= SEND_MB_MAX).unwrap_or(s.send_mb),
                "font_size" => s.font_size = match v { "small" => 0, "large" => 2, _ => 1 },
                "zip_method" => s.zip_method = crate::compress::Method::from_key(v),
                "level" => s.level = crate::compress::Level::from_key(v),
                "lang" if v == LANG_SYSTEM || LANGS.iter().any(|(c, _, _)| *c == v) => s.lang = v.to_string(),
                "settings_idea" => {
                    s.settings_idea = v != "0";
                    s.settings_idea_set = true;
                }
                "fav_open" => {
                    s.fav_open = v != "0";
                    s.places_open_set = true;
                }
                "pc_open" => {
                    s.pc_open = v != "0";
                    s.places_open_set = true;
                }
                "fav_set" => {
                    _saw_fav = true;
                    if s.fav_folders.is_none() {
                        s.fav_folders = Some(Vec::new());
                    }
                }
                "fav_folder" => {
                    _saw_fav = true;
                    let list = s.fav_folders.get_or_insert_with(Vec::new);
                    if let Some(item) = crate::favplace::decode(v) {
                        let _ = crate::favplace::insert(list, item);
                    }
                }
                _ => {}
            }
        }
        // 예전 파일은 기본이 「매번 묻기」라 키를 안 적음. 이미 쓴 설정은 그대로 두고, 새 설치만 「원본과 같은 폴더」
        if !saw_save_default && s.first_run_done {
            s.save_default = crate::savedest::SaveDefault::Ask;
        }
        crate::savedest::fix_default(&s.save_folders, &mut s.save_default);
        s.tidy_tune = s.tidy_tune.clamped();
        s.expert_tune = s.expert_tune.clamp();
        s.sync_sched_ok_notify(text.lines().any(|l| l.split_once('=').is_some_and(|(k, _)| k.trim() == "sched_ok_notify")));
        s
    }

    /// 예약 성공 알림: 새 키를 우선하고, 옛 파일은 expert_sched_ok_notify 를 씀. 두 값을 같게 맞춤.
    fn sync_sched_ok_notify(&mut self, saw_new: bool) {
        if saw_new {
            self.expert_tune.sched_ok_notify = self.sched_ok_notify;
        } else {
            self.sched_ok_notify = self.expert_tune.sched_ok_notify;
        }
    }

    pub fn set_sched_ok_notify(&mut self, on: bool) {
        self.sched_ok_notify = on;
        self.expert_tune.sched_ok_notify = on;
    }

    /// 첫 예약을 새로 저장했고, 아직 안 물었으며, 알림이 꺼져 있으면 물을지
    pub fn should_ask_sched_ok_notify(&self, is_new: bool, was_empty: bool) -> bool {
        !self.sched_ok_notify_asked && is_new && was_empty && !self.sched_ok_notify
    }

    /// 다른 PC 로 옮길 설정을 JSON 으로. 경로·암호·이 PC 에만 맞는 값(첫 실행 여부)은 넣지 않는다.
    pub fn export_json(&self) -> String {
        use crate::settings_json::{q, Val};
        let opt = |o: Option<&str>| o.map(|x| Val::Str(x.to_string())).unwrap_or(Val::Null);
        let items: Vec<(&str, Val)> = vec![
            ("theme", Val::Str(self.theme.key().into())),
            ("brightness", Val::Str(self.brightness.key().into())),
            ("clock_format", Val::Str(self.clock_pref.key().into())),
            ("lang", Val::Str(self.lang.clone())),
            ("font_size", Val::Str(["small", "normal", "large"][self.font_size.min(2) as usize].into())),
            ("pw_confirm", Val::Bool(self.pw_confirm)),
            ("keep_mac_files", Val::Bool(self.keep_mac_files)),
            ("zip_method", opt(self.zip_method.map(|m| m.key()))),
            ("level", opt(self.level.map(|l| l.key()))),
            ("clean_info", Val::Bool(self.clean_info)),
            ("clean_info_items", Val::Str(self.clean_items.to_list())),
            ("result_details", Val::Bool(self.result_details)),
            ("fast_compress", Val::Bool(self.fast)),
            ("keep_compressed", Val::Bool(self.keep_compressed)),
            ("quickzip_close_when_done", Val::Bool(self.quickzip_close)),
            ("preview_pane", Val::Bool(self.preview_pane)),
            ("trash_after_extract", Val::Bool(self.trash_after_extract)),
            ("open_after_extract", Val::Bool(self.open_after_extract)),
            ("verify_after_compress", Val::Bool(self.verify_after)),
            ("tidy_net_delete_block", Val::Bool(self.net_delete_block)),
            ("tidy_usb_delete_block", Val::Bool(self.usb_delete_block)),
            ("tidy_depth", Val::Num(self.tidy_tune.depth as f64)),
            ("tidy_max", Val::Num(self.tidy_tune.max_found as f64)),
            ("tidy_net_pace", Val::Str(if self.tidy_tune.net_slow { "slow" } else { "normal" }.to_string())),
            ("tidy_timeout", Val::Num(self.tidy_tune.timeout_s as f64)),
            ("expert_sevenz_mem_mb", Val::Num(self.expert_tune.sevenz_mem_mb as f64)),
            ("expert_confirm_big_gb", Val::Num(self.expert_tune.confirm_big_gb as f64)),
            ("expert_confirm_many", Val::Num(self.expert_tune.confirm_many as f64)),
            ("expert_notify_min_s", Val::Num(self.expert_tune.notify_min_s as f64)),
            ("expert_preview_windows", Val::Num(self.expert_tune.preview_windows as f64)),
            ("expert_sched_ok_notify", Val::Bool(self.expert_tune.sched_ok_notify)),
            ("expert_video_thumb_mb", Val::Num(self.expert_tune.video_thumb_mb as f64)),
            ("expert_video_thumb_s", Val::Num(self.expert_tune.video_thumb_s as f64)),
            ("expert_doc_preview", Val::Bool(self.expert_tune.doc_preview)),
            ("name_with_date", Val::Bool(self.name_date)),
            ("send_split_mb", Val::Num(self.send_mb as f64)),
            ("cute_tone", Val::Bool(self.cute_tone)),
            ("toolbar", Val::Str(if self.icon_toolbar { "icon" } else { "text" }.to_string())),
            ("name_suggest", Val::Bool(self.name_suggest)),
            ("receipt", Val::Num(self.receipt as f64)),
            ("compress_threads", Val::Num(self.threads as f64)),
            ("open_with", Val::Arr(self.open_with.iter().map(|o| Val::Str(o.encode())).collect())),
            ("open_with_last", Val::Str(self.open_with_last.to_string_lossy().into_owned())),
        ];
        let mut t = String::from("{\n  \"app\": \"hamsooni-zip\",\n  \"kind\": \"settings\",\n  \"format\": 1,\n  \"settings\": {\n");
        for (i, (k, v)) in items.iter().enumerate() {
            t.push_str(&format!("    {}: {}{}\n", q(k), v.to_json(), if i + 1 < items.len() { "," } else { "" }));
        }
        t.push_str("  }\n}\n");
        t
    }

    /// 가져오기 — 모든 값을 먼저 검사하고, 하나라도 틀리면 아무것도 바꾸지 않는다.
    /// 돌려주는 것: 바뀐 설정과 모르는(무시한) 키 목록. 첫 실행 여부는 지금 것을 그대로 둔다.
    pub fn import_json(&self, text: &str) -> Result<(Settings, Vec<String>), String> {
        use crate::settings_json::{parse, Val};
        if text.len() > 64 * 1024 {
            return Err(crate::t!("설정 파일이 너무 커요").into());
        }
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let root = parse(text).map_err(|e| crate::t!("설정 파일을 읽을 수 없어요 ({a0})", a0 = e).to_string())?;
        let Val::Obj(top) = root else { return Err(crate::t!("햄순이zip 설정 파일이 아니에요").into()) };
        let get = |k: &str| top.iter().find(|(x, _)| x == k).map(|(_, v)| v);
        if !matches!(get("app"), Some(Val::Str(a)) if a == "hamsooni-zip") || !matches!(get("kind"), Some(Val::Str(a)) if a == "settings") {
            return Err(crate::t!("햄순이zip 설정 파일이 아니에요").into());
        }
        match get("format") {
            Some(Val::Num(n)) if *n == 1.0 => {}
            _ => return Err(crate::t!("이 버전에서 읽을 수 없는 설정 파일이에요").into()),
        }
        let Some(Val::Obj(items)) = get("settings") else { return Err(crate::t!("햄순이zip 설정 파일이 아니에요").into()) };
        let mut s = self.clone();
        let mut unknown = Vec::new();
        let bad = |k: &str| -> String { crate::t!("'{a0}' 값이 올바르지 않아요", a0 = k) };
        for (k, v) in items {
            let b = || if let Val::Bool(b) = v { Ok(*b) } else { Err(bad(k)) };
            let st = || if let Val::Str(x) = v { Ok(x.as_str()) } else { Err(bad(k)) };
            match k.as_str() {
                "theme" => s.theme = ThemeColor::from_key(st()?).ok_or_else(|| bad(k))?,
                "brightness" => s.brightness = Brightness::from_key(st()?).ok_or_else(|| bad(k))?,
                "clock_format" => s.clock_pref = crate::clockfmt::ClockPref::from_key(st()?).ok_or_else(|| bad(k))?,
                "lang" => {
                    let l = st()?;
                    if l != LANG_SYSTEM && !LANGS.iter().any(|(c, _, _)| *c == l) {
                        return Err(bad(k));
                    }
                    s.lang = l.to_string();
                }
                "font_size" => s.font_size = match st()? { "small" => 0, "normal" => 1, "large" => 2, _ => return Err(bad(k)) },
                "pw_confirm" => s.pw_confirm = b()?,
                "keep_mac_files" => s.keep_mac_files = b()?,
                "zip_method" => s.zip_method = if matches!(v, Val::Null) { None } else { Some(crate::compress::Method::from_key(st()?).ok_or_else(|| bad(k))?) },
                "level" => s.level = if matches!(v, Val::Null) { None } else { Some(crate::compress::Level::from_key(st()?).ok_or_else(|| bad(k))?) },
                "clean_info" => s.clean_info = b()?,
                "clean_info_items" => s.clean_items = crate::cleaninfo::CleanOpts::parse(st()?).ok_or_else(|| bad(k))?,
                "result_details" => s.result_details = b()?,
                "fast_compress" => s.fast = b()?,
                "keep_compressed" => s.keep_compressed = b()?,
                "quickzip_close_when_done" => s.quickzip_close = b()?,
                "preview_pane" => s.preview_pane = b()?,
                "trash_after_extract" => s.trash_after_extract = b()?,
                "open_after_extract" => s.open_after_extract = b()?,
                "verify_after_compress" => s.verify_after = b()?,
                "tidy_net_delete_block" => s.net_delete_block = b()?,
                "tidy_usb_delete_block" => s.usb_delete_block = b()?,
                "tidy_depth" | "tidy_max" | "tidy_timeout" => {
                    let Val::Num(n) = v else { return Err(bad(k)) };
                    let (lo, hi) = match k.as_str() {
                        "tidy_depth" => (1.0, crate::tidy::TUNE_DEPTH_MAX as f64),
                        "tidy_max" => (crate::tidy::TUNE_MAX_MIN as f64, crate::tidy::TUNE_MAX_MAX as f64),
                        _ => (1.0, crate::tidy::TUNE_TIMEOUT_MAX as f64),
                    };
                    if n.fract() != 0.0 || *n < lo || *n > hi {
                        return Err(bad(k));
                    }
                    match k.as_str() {
                        "tidy_depth" => s.tidy_tune.depth = *n as u8,
                        "tidy_max" => s.tidy_tune.max_found = *n as u32,
                        _ => s.tidy_tune.timeout_s = *n as u8,
                    }
                }
                "tidy_net_pace" => {
                    s.tidy_tune.net_slow = match st()? {
                        "slow" => true,
                        "normal" => false,
                        _ => return Err(bad(k)),
                    }
                }
                "name_with_date" => s.name_date = b()?,
                "cute_tone" => s.cute_tone = b()?,
                "toolbar" => {
                    s.icon_toolbar = match st()? {
                        "icon" => true,
                        "text" => false,
                        _ => return Err(bad(k)),
                    }
                }
                "name_suggest" => s.name_suggest = b()?,
                "receipt" => {
                    let Val::Num(n) = v else { return Err(bad(k)) };
                    if n.fract() != 0.0 || *n < 0.0 || *n > 3.0 {
                        return Err(bad(k));
                    }
                    s.receipt = *n as u8;
                }
                "compress_threads" => {
                    let Val::Num(n) = v else { return Err(bad(k)) };
                    if n.fract() != 0.0 || *n < 0.0 || *n > THREADS_MAX as f64 {
                        return Err(bad(k));
                    }
                    s.threads = *n as u16;
                }
                "send_split_mb" => {
                    let Val::Num(n) = v else { return Err(bad(k)) };
                    if n.fract() != 0.0 || *n < 0.0 || *n > SEND_MB_MAX as f64 {
                        return Err(bad(k));
                    }
                    s.send_mb = *n as u32;
                }
                "expert_sevenz_mem_mb" | "expert_confirm_big_gb" | "expert_confirm_many" | "expert_notify_min_s" | "expert_preview_windows" | "expert_video_thumb_mb" | "expert_video_thumb_s" => {
                    let Val::Num(n) = v else { return Err(bad(k)) };
                    if n.fract() != 0.0 || *n < 0.0 {
                        return Err(bad(k));
                    }
                    match k.as_str() {
                        "expert_sevenz_mem_mb" => s.expert_tune.sevenz_mem_mb = *n as u32,
                        "expert_confirm_big_gb" => s.expert_tune.confirm_big_gb = *n as u32,
                        "expert_confirm_many" => s.expert_tune.confirm_many = *n as u32,
                        "expert_notify_min_s" => s.expert_tune.notify_min_s = *n as u16,
                        "expert_preview_windows" => s.expert_tune.preview_windows = *n as u8,
                        "expert_video_thumb_mb" => s.expert_tune.video_thumb_mb = *n as u32,
                        _ => s.expert_tune.video_thumb_s = *n as u8,
                    }
                }
                "expert_sched_ok_notify" => s.expert_tune.sched_ok_notify = b()?,
                "expert_doc_preview" => s.expert_tune.doc_preview = b()?,
                "open_with" => {
                    let Val::Arr(a) = v else { return Err(bad(k)) };
                    let mut list = Vec::new();
                    for item in a {
                        let Val::Str(s0) = item else { return Err(bad(k)) };
                        let o = crate::openwith::Override::decode(s0).ok_or_else(|| bad(k))?;
                        if !crate::openwith::path_is_safe(&o.app) {
                            return Err(bad(k));
                        }
                        crate::openwith::set(&mut list, &o.ext, o.app);
                    }
                    s.open_with = list;
                }
                "open_with_last" => {
                    let Val::Str(s0) = v else { return Err(bad(k)) };
                    let p = std::path::PathBuf::from(s0);
                    if p.as_os_str().is_empty() || crate::openwith::path_is_safe(&p) {
                        s.open_with_last = p;
                    } else {
                        return Err(bad(k));
                    }
                }
                _ => unknown.push(k.clone()),
            }
        }
        s.tidy_tune = s.tidy_tune.clamped();
        s.expert_tune = s.expert_tune.clamp();
        s.sync_sched_ok_notify(false); // JSON 은 옛 키(expert_sched_ok_notify)만 씀
        Ok((s, unknown))
    }

    /// 지금 쓸 메일 서비스 갈래 (고른 적 없으면 화면 언어로)
    pub fn mail_kind(&self) -> MailKind {
        self.mail.unwrap_or_else(|| MailKind::default_for(&effective_lang(&self.lang)))
    }

    /// 실제로 쓸 코어 수 (0 = 자동). 일반·쉬운 모드는 32 까지로 줄여 쓰고, 적힌 값은 그대로 둔다
    pub fn threads_in_use(&self) -> u16 {
        if self.mode == UiMode::Expert { self.threads } else { self.threads.min(THREADS_TESTED) }
    }

    /// 다음 압축 창에 쓸 ZIP 방식. 일반·쉬운 모드에서는 기억된 Zstd를 Deflate로 돌림 (탐색기 호환). 상세 모드는 기억한 값을 씀.
    pub fn zip_method_in_use(&self) -> crate::compress::Method {
        let m = self.zip_method.unwrap_or(crate::compress::DEFAULT_ZIP_METHOD);
        if self.mode == UiMode::Expert || m != crate::compress::Method::Zstd {
            m
        } else {
            crate::compress::DEFAULT_ZIP_METHOD
        }
    }

    /// 방금 고른 ZIP 방식을 설정에 남길지. 일반·쉬운 모드의 Zstd는 남기지 않음. 값이 바뀌었으면 true.
    pub fn remember_zip_method(&mut self, method: crate::compress::Method) -> bool {
        if self.mode != UiMode::Expert && method == crate::compress::Method::Zstd {
            return false;
        }
        if self.zip_method == Some(method) {
            return false;
        }
        self.zip_method = Some(method);
        true
    }

    pub fn to_text(&self) -> String {
        let mut t = format!(
            "# 햄순이zip 설정 (암호는 저장하지 않아요)\nfirst_run_done={}\ntheme={}\nbrightness={}\npw_confirm={}\nlang={}\nfont_size={}\nkeep_mac_files={}\n",
            self.first_run_done as u8,
            self.theme.key(),
            self.brightness.key(),
            self.pw_confirm as u8,
            self.lang,
            ["small", "normal", "large"][self.font_size.min(2) as usize],
            self.keep_mac_files as u8
        );
        if self.mode != UiMode::Normal {
            t.push_str(&format!("mode={}\n", self.mode.key()));
        }
        if self.clock_pref != crate::clockfmt::ClockPref::Auto {
            t.push_str(&format!("clock_format={}\n", self.clock_pref.key()));
        }
        if let Some(m) = self.mail {
            t.push_str(&format!("mail_service={}\n", m.key()));
        }
        if !self.idea_pane {
            t.push_str("idea_pane=0\n");
        }
        // 고른 적이 있을 때만 적는다 (안 고른 사람은 기본값이 바뀌면 새 기본값을 따름)
        if let Some(m) = self.zip_method {
            t.push_str(&format!("zip_method={}\n", m.key()));
        }
        if let Some(l) = self.level {
            t.push_str(&format!("level={}\n", l.key()));
        }
        if self.clean_info {
            t.push_str("clean_info=1\n");
        }
        if self.clean_items != crate::cleaninfo::CleanOpts::ALL {
            t.push_str(&format!("clean_info_items={}\n", self.clean_items.to_list()));
        }
        if !self.fast {
            t.push_str("fast_compress=0\n");
        }
        if self.preview_pane {
            t.push_str("preview_pane=1\n");
        }
        if !self.keep_compressed {
            t.push_str("keep_compressed=0\n");
        }
        if !self.quickzip_close {
            t.push_str("quickzip_close_when_done=0\n");
        }
        if self.result_details {
            t.push_str("result_details=1\n");
        }
        if !self.verify_after {
            t.push_str("verify_after_compress=0\n");
        }
        if !self.net_delete_block {
            t.push_str("tidy_net_delete_block=0\n");
        }
        if !self.usb_delete_block {
            t.push_str("tidy_usb_delete_block=0\n");
        }
        let td = crate::tidy::Tune::default();
        if self.tidy_tune.depth != td.depth {
            t.push_str(&format!("tidy_depth={}\n", self.tidy_tune.depth));
        }
        if self.tidy_tune.max_found != td.max_found {
            t.push_str(&format!("tidy_max={}\n", self.tidy_tune.max_found));
        }
        if !self.tidy_tune.net_slow {
            t.push_str("tidy_net_pace=normal\n");
        }
        if self.tidy_tune.timeout_s != td.timeout_s {
            t.push_str(&format!("tidy_timeout={}\n", self.tidy_tune.timeout_s));
        }
        let et = crate::expert::Tune::default();
        if self.expert_tune.sevenz_mem_mb != et.sevenz_mem_mb {
            t.push_str(&format!("expert_sevenz_mem_mb={}\n", self.expert_tune.sevenz_mem_mb));
        }
        if self.expert_tune.confirm_big_gb != et.confirm_big_gb {
            t.push_str(&format!("expert_confirm_big_gb={}\n", self.expert_tune.confirm_big_gb));
        }
        if self.expert_tune.confirm_many != et.confirm_many {
            t.push_str(&format!("expert_confirm_many={}\n", self.expert_tune.confirm_many));
        }
        if self.expert_tune.notify_min_s != et.notify_min_s {
            t.push_str(&format!("expert_notify_min_s={}\n", self.expert_tune.notify_min_s));
        }
        if self.expert_tune.preview_windows != et.preview_windows {
            t.push_str(&format!("expert_preview_windows={}\n", self.expert_tune.preview_windows));
        }
        if self.sched_ok_notify {
            t.push_str("sched_ok_notify=1\n");
        }
        if self.sched_ok_notify_asked {
            t.push_str("sched_ok_notify_asked=1\n");
        }
        if self.av_hint_off {
            t.push_str("av_hint_off=1\n");
        }
        if self.expert_tune.sched_ok_notify {
            t.push_str("expert_sched_ok_notify=1\n");
        }
        if self.expert_tune.video_thumb_mb != et.video_thumb_mb {
            t.push_str(&format!("expert_video_thumb_mb={}\n", self.expert_tune.video_thumb_mb));
        }
        if self.expert_tune.video_thumb_s != et.video_thumb_s {
            t.push_str(&format!("expert_video_thumb_s={}\n", self.expert_tune.video_thumb_s));
        }
        if self.expert_tune.doc_preview {
            t.push_str("expert_doc_preview=1\n");
        }
        if self.trash_after_extract {
            t.push_str("trash_after_extract=1\n");
        }
        // 기본값과 같아도 키를 남긴다. 나중에 기본값이 바뀌어도 사용자가 고른 값이 유지된다.
        t.push_str(&format!("open_after_extract={}\n", self.open_after_extract as u8));
        if self.send_mb != SEND_MB_DEFAULT {
            t.push_str(&format!("send_split_mb={}\n", self.send_mb));
        }
        if self.name_date {
            t.push_str("name_with_date=1\n");
        }
        if !self.cute_tone {
            t.push_str("cute_tone=0\n");
        }
        if self.icon_toolbar {
            t.push_str("toolbar=icon\n");
        }
        if !self.name_suggest {
            t.push_str("name_suggest=0\n");
        }
        if self.receipt != 0 {
            t.push_str(&format!("receipt={}\n", self.receipt));
        }
        if self.threads != 0 {
            t.push_str(&format!("compress_threads={}\n", self.threads));
        }
        if self.newhome.first_day > 0 {
            t.push_str(&format!("first_run_day={}\n", self.newhome.first_day));
        }
        if self.newhome.next_day > 0 {
            t.push_str(&format!("newhome_next={}\n", self.newhome.next_day));
        }
        if self.newhome.off {
            t.push_str("newhome_off=1\n");
        }
        for f in &self.save_folders {
            t.push_str(&format!("save_folder={}\n", crate::savedest::encode(f)));
        }
        t.push_str(&format!("save_default={}\n", self.save_default.key()));
        for o in &self.open_with {
            t.push_str(&format!("open_with={}\n", o.encode()));
        }
        if !self.open_with_last.as_os_str().is_empty() {
            t.push_str(&format!("open_with_last={}\n", self.open_with_last.display()));
        }
        if self.locked {
            t.push_str("locked=1\n");
        }
        if self.settings_idea_set {
            t.push_str(if self.settings_idea { "settings_idea=1\n" } else { "settings_idea=0\n" });
        }
        if self.places_open_set || !self.fav_open || !self.pc_open {
            t.push_str(if self.fav_open { "fav_open=1\n" } else { "fav_open=0\n" });
            t.push_str(if self.pc_open { "pc_open=1\n" } else { "pc_open=0\n" });
        }
        if let Some(list) = &self.fav_folders {
            t.push_str("fav_set=1\n");
            for f in list {
                t.push_str(&format!("fav_folder={}\n", crate::favplace::encode(f)));
            }
        }
        t
    }

    /// 왼쪽 창에 그릴 즐겨찾기 (옛 파일은 기본 세 곳)
    pub fn fav_list(&self) -> Vec<crate::favplace::Item> {
        self.fav_folders.clone().unwrap_or_else(crate::favplace::defaults)
    }

    /// 손보기 시작하면 기본 목록을 복사해 기억한다
    pub fn fav_list_mut(&mut self) -> &mut Vec<crate::favplace::Item> {
        self.fav_folders.get_or_insert_with(crate::favplace::defaults)
    }

    /// 설정 파일 위치
    pub fn path() -> PathBuf {
        if let Some(d) = std::env::var_os("HZ_CONFIG_DIR") {
            return PathBuf::from(d).join("settings.txt");
        }
        let (app, portable) = crate::tempdir::app_dir();
        if portable {
            app.join("hamsooni-zip.settings")
        } else {
            app.join("settings.txt")
        }
    }

    pub fn load() -> Settings {
        load_inner().0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadNote {
    Broken,
}

static LOAD_NOTE: std::sync::Mutex<Option<LoadNote>> = std::sync::Mutex::new(None);

const KNOWN_SETTINGS_KEYS: &[&str] = &[
    "first_run_done", "mode", "idea_pane", "mail_service", "theme", "brightness", "clock_format",
    "pw_confirm", "keep_mac_files", "clean_info", "clean_info_items", "result_details",
    "fast_compress", "keep_compressed", "quickzip_close_when_done", "preview_pane", "trash_after_extract", "open_after_extract",
    "verify_after_compress", "tidy_net_delete_block", "tidy_depth", "tidy_max", "tidy_net_pace",
    "tidy_timeout", "expert_sevenz_mem_mb", "expert_confirm_big_gb", "expert_confirm_many",
    "expert_notify_min_s", "expert_preview_windows", "expert_sched_ok_notify", "sched_ok_notify",
    "sched_ok_notify_asked", "av_hint_off", "expert_video_thumb_mb", "expert_video_thumb_s", "expert_doc_preview",
    "name_with_date", "cute_tone", "toolbar", "name_suggest", "receipt", "compress_threads",
    "first_run_day", "newhome_next", "newhome_off", "save_folder", "save_default", "open_with",
    "open_with_last", "locked", "send_split_mb", "font_size", "zip_method", "level", "lang",
];

pub fn is_known_key(k: &str) -> bool {
    KNOWN_SETTINGS_KEYS.contains(&k)
}

fn has_known_settings_key(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim().trim_start_matches('\u{feff}');
        if l.is_empty() || l.starts_with('#') {
            return false;
        }
        l.split_once('=').is_some_and(|(k, _)| is_known_key(k.trim()))
    })
}

fn is_broken_settings(buf: &[u8]) -> bool {
    if buf.is_empty() {
        return false;
    }
    if buf.contains(&0) {
        return true;
    }
    let text = String::from_utf8_lossy(buf);
    !has_known_settings_key(&text)
}

fn broken_backup_path(p: &std::path::Path) -> std::path::PathBuf {
    let name = p.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| "settings.txt".into());
    p.with_file_name(format!("{name}.broken"))
}

/// 설정 파일을 한 번 읽음 (최대 64KB)
fn read_settings_once(p: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(p)?.take(64 * 1024).read_to_end(&mut buf)?;
    Ok(buf)
}

/// 다른 창이 저장하며 파일을 바꿔 끼우는 순간에 읽으면 윈도우는 잠깐 접근 거부·공유 위반·잠금(오류 5·32·33)을 돌려줄 수 있다.
fn transient_read_error(e: &std::io::Error) -> bool {
    use std::io::ErrorKind as K;
    matches!(e.kind(), K::PermissionDenied | K::WouldBlock | K::Interrupted | K::TimedOut) || matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// 읽기를 짧게 몇 번만(합쳐서 약 60ms) 다시 해 본다. 파일 없음은 첫 실행이 보통이라 2번(약 3ms)만, 그 밖의 오류는 그대로 돌려준다.
/// 끝까지 안 되면 마지막 오류를 그대로 돌려줘 부른 쪽이 숨기지 않게 한다.
pub(crate) fn read_with_retry<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    const DELAYS_MS: [u64; 6] = [1, 2, 4, 8, 16, 32];
    let mut i = 0;
    loop {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => {
                // 윈도우에서는 다른 창이 설정 파일을 바꿔 끼우는 순간 잠깐 「파일 없음」도 난다 (진단: NotFound 가 3번 잇달아 나와 기본 설정이 읽힘).
                // 그래서 파일 없음도 다른 일시 오류와 같이 다시 읽는다. 정말 없는 파일(첫 실행)은 약 60ms 늦게 기본값이 될 뿐이다.
                let budget = if e.kind() == std::io::ErrorKind::NotFound || transient_read_error(&e) {
                    DELAYS_MS.len()
                } else {
                    0
                };
                if i >= budget {
                    return Err(e);
                }
                std::thread::sleep(std::time::Duration::from_millis(DELAYS_MS[i]));
                i += 1;
            }
        }
    }
}

pub(crate) fn read_settings_bytes(p: &std::path::Path) -> std::io::Result<Vec<u8>> {
    read_with_retry(|| read_settings_once(p))
}

/// 손상된 설정 파일이 있으면 복사본을 남기고 알림을 적어 둔다 (원본은 그대로).
pub fn note_broken_if_needed() {
    let p = Settings::path();
    match read_settings_bytes(&p) {
        Ok(buf) if is_broken_settings(&buf) => {
            let bak = broken_backup_path(&p);
            if let Some(dir) = bak.parent() {
                std::fs::create_dir_all(dir).ok();
            }
            std::fs::write(&bak, &buf).ok();
            *LOAD_NOTE.lock().unwrap_or_else(|e| e.into_inner()) = Some(LoadNote::Broken);
        }
        _ => {}
    }
}

pub fn take_load_note() -> Option<LoadNote> {
    LOAD_NOTE.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn load_inner() -> (Settings, Option<LoadNote>) {
    note_broken_if_needed();
    let note = *LOAD_NOTE.lock().unwrap_or_else(|e| e.into_inner());
    let s = match read_settings_bytes(&Settings::path()) {
        Ok(buf) if is_broken_settings(&buf) => Settings::default(),
        Ok(buf) => Settings::parse(&String::from_utf8_lossy(&buf)),
        // 파일이 없으면(첫 실행) 기본값이 맞다. 그 밖의 읽기 오류는 다시 해 본 뒤에도 안 되면 기본값으로 쓰되, 진단 기록에 남긴다 (조용히 넘기지 않음).
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                crate::diag::record("settings_read_failed", &[("os", crate::diag::Field::Num(u64::try_from(e.raw_os_error().unwrap_or(0)).unwrap_or(0)))]);
            }
            Settings::default()
        }
    };
    (s, note)
}

impl Settings {


    /// 쓰기 실패는 조용히 넘어간다 (다음 실행에 첫 실행 창이 다시 보일 뿐). 임시 파일에 쓰고 바꿔 끼워 반쪽 파일을 막는다.
    pub fn save(&self) -> std::io::Result<()> {
        let p = Self::path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        // 햄순이zip 을 두 개 켜 두고 동시에 저장하면 같은 임시 파일을 같이 써서 저장이 실패하거나 섞였다 →
        // 임시 파일 이름을 프로그램·저장마다 다르게, 바꿔 끼우기는 다른 창이 읽는 중이면 잠깐 뒤 다시
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = p.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let tmp = p.with_file_name(format!("{name}.{}-{n}.tmp", std::process::id()));
        if let Err(e) = std::fs::write(&tmp, self.to_text()) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        let mut last = None;
        for i in 0..20 {
            match std::fs::rename(&tmp, &p) {
                Ok(()) => return Ok(()),
                Err(e) => last = Some(e),
            }
            std::thread::sleep(std::time::Duration::from_millis(5 + i * 5));
        }
        let _ = std::fs::remove_file(&tmp);
        Err(last.unwrap_or_else(|| std::io::Error::other("rename")))
    }
}

/// 윈도우 표시 언어에 해당하는 언어 코드 (12개 중 없으면 영어, 알 수 없으면 한국어)
pub fn detect_lang() -> String {
    lang_from_tag(&windows_ui_lang().unwrap_or_default())
}

fn lang_from_tag(tag: &str) -> String {
    let tag = tag.to_ascii_lowercase().replace('_', "-");
    if tag.is_empty() {
        return "ko".into();
    }
    if tag.starts_with("zh") {
        let hant = tag.contains("hant") || tag.contains("tw") || tag.contains("hk") || tag.contains("mo");
        return if hant { "zh-Hant" } else { "zh-Hans" }.into();
    }
    let pri = tag.split(['-', '.']).next().unwrap_or("");
    LANGS.iter().find(|(c, _, _)| *c == pri).map(|(c, _, _)| c.to_string()).unwrap_or_else(|| "en".into())
}

#[cfg(windows)]
fn windows_ui_lang() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let lid = unsafe { GetUserDefaultUILanguage() };
    // 주 언어 ID(아래 10비트) → 태그. 중국어는 지역으로 간체/번체 구분
    let tag = match lid & 0x3ff {
        0x12 => "ko",
        0x09 => "en",
        0x04 => match lid {
            0x0404 | 0x0c04 | 0x1404 => "zh-tw",
            _ => "zh-cn",
        },
        0x11 => "ja",
        0x0a => "es",
        0x07 => "de",
        0x0c => "fr",
        0x19 => "ru",
        0x16 => "pt",
        0x2a => "vi",
        0x21 => "id",
        _ => "other",
    };
    Some(tag.to_string())
}

#[cfg(not(windows))]
fn windows_ui_lang() -> Option<String> {
    std::env::var("LANG").ok()
}

#[cfg(test)]
mod tests {

    /// 다른 창이 저장하는 순간의 일시적인 읽기 오류는 다시 해 보고, 진짜 오류는 그대로 돌려준다
    #[test]
    fn read_with_retry_retries_transient_errors_and_never_hides_real_ones() {
        use std::io::{Error, ErrorKind};
        // 접근 거부 2번 뒤 성공 → 성공
        let mut n = 0;
        let r = read_with_retry(|| {
            n += 1;
            if n <= 2 { Err(Error::from(ErrorKind::PermissionDenied)) } else { Ok(7) }
        });
        assert_eq!((r.unwrap(), n), (7, 3));
        // 계속 접근 거부 → 횟수는 정해져 있고(1+6번) 마지막 오류가 그대로 나옴
        let mut n = 0;
        let e = read_with_retry(|| -> std::io::Result<()> { n += 1; Err(Error::from(ErrorKind::PermissionDenied)) }).unwrap_err();
        assert_eq!((e.kind(), n), (ErrorKind::PermissionDenied, 7));
        // 파일 없음도 바꿔 끼우는 순간의 일시 오류일 수 있어 접근 거부와 같이 다시 읽는다 (1+6번, 약 60ms)
        let mut n = 0;
        let e = read_with_retry(|| -> std::io::Result<()> { n += 1; Err(Error::from(ErrorKind::NotFound)) }).unwrap_err();
        assert_eq!((e.kind(), n), (ErrorKind::NotFound, 7));
        // 파일 없음이 몇 번 난 뒤 생기면(바꿔 끼우는 중) 그 내용을 읽는다
        let mut n = 0;
        let r = read_with_retry(|| {
            n += 1;
            if n <= 4 { Err(Error::from(ErrorKind::NotFound)) } else { Ok(9) }
        });
        assert_eq!((r.unwrap(), n), (9, 5));
        // 그 밖의 오류(예: 잘못된 데이터)는 다시 하지 않고 바로
        let mut n = 0;
        let e = read_with_retry(|| -> std::io::Result<()> { n += 1; Err(Error::from(ErrorKind::InvalidData)) }).unwrap_err();
        assert_eq!((e.kind(), n), (ErrorKind::InvalidData, 1));
        // 윈도우 공유 위반(32)·잠금 위반(33)도 일시적
        for code in [32, 33] {
            let mut n = 0;
            let r = read_with_retry(|| {
                n += 1;
                if n == 1 { Err(Error::from_raw_os_error(code)) } else { Ok(()) }
            });
            assert!(r.is_ok() && n == 2, "os error {code}");
        }
    }

    /// 실제 파일을 읽을 때도 되고 (없으면 NotFound, 있으면 내용), 설정 불러오기는 그대로 동작
    #[test]
    fn read_settings_bytes_reads_file_and_reports_missing() {
        let d = std::env::temp_dir().join(format!("hz-set-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let e = read_settings_bytes(&d.join("nope.txt")).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
        std::fs::write(d.join("s.txt"), b"theme=pink\n").unwrap();
        assert_eq!(read_settings_bytes(&d.join("s.txt")).unwrap(), b"theme=pink\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 「 보내기 좋게」 조각 크기 기억·옮기기 (0 = 안 나눔, 소수·음수·너무 큰 값은 거절)
    #[test]
    fn send_split_mb_round_trip() {
        let mut s = Settings::default();
        assert_eq!(s.send_mb, SEND_MB_DEFAULT);
        assert!(!s.to_text().contains("send_split_mb"));
        s.send_mb = 9;
        assert_eq!(Settings::parse(&s.to_text()).send_mb, 9);
        s.send_mb = 0;
        assert_eq!(Settings::parse(&s.to_text()).send_mb, 0);
        assert_eq!(Settings::parse("send_split_mb=abc\n").send_mb, SEND_MB_DEFAULT);
        let (back, _) = Settings::default().import_json(&s.export_json()).unwrap();
        assert_eq!(back.send_mb, 0);
        for bad in ["1.5", "-1", "2000000", "\"9\""] {
            let j = s.export_json().replace("\"send_split_mb\": 0", &format!("\"send_split_mb\": {bad}"));
            assert!(Settings::default().import_json(&j).is_err(), "{bad}");
        }
    }

    use super::*;

    /// 3zg: 코어 수 33 이상은 지우지 않고 남기되, 일반·쉬운 모드에서는 32 로 줄여 씀 (자동 0 은 그대로)
    #[test]
    fn threads_over_tested_kept_but_capped_in_use() {
        let mut s = Settings::parse("compress_threads=64\n");
        assert_eq!(s.threads, 64);
        assert_eq!(s.threads_in_use(), THREADS_TESTED);
        assert!(s.to_text().contains("compress_threads=64"), "값은 지우지 않음");
        s.mode = UiMode::Easy;
        assert_eq!(s.threads_in_use(), 32);
        s.mode = UiMode::Expert;
        assert_eq!(s.threads_in_use(), 64);
        s.mode = UiMode::Normal;
        s.threads = 8;
        assert_eq!(s.threads_in_use(), 8);
        s.threads = 0;
        assert_eq!(s.threads_in_use(), 0);
        assert_eq!(thread_change(64, 64, false), ThreadChange::Keep);
        assert_eq!(thread_change(64, 16, false), ThreadChange::Warn { from: 64, to: 16 });
        assert_eq!(thread_change(64, 0, false), ThreadChange::Warn { from: 64, to: 0 });
        assert_eq!(thread_change(64, 16, true), ThreadChange::Apply(16));
        assert_eq!(thread_change(8, 16, false), ThreadChange::Apply(16));
        assert_eq!(thread_change(0, 8, false), ThreadChange::Apply(8));
    }

    /// 3zf: 모드는 일반이면 적지 않아 예전 설정 파일은 그대로 일반 모드
    #[test]
    fn mode_default_normal_and_round_trip() {
        assert_eq!(Settings::parse("first_run_done=1\ntheme=pink\n").mode, UiMode::Normal);
        assert!(!Settings::default().to_text().contains("mode="));
        for m in [UiMode::Easy, UiMode::Expert] {
            let s = Settings { mode: m, ..Settings::default() };
            assert!(s.to_text().contains(&format!("mode={}", m.key())));
            assert_eq!(Settings::parse(&s.to_text()).mode, m);
        }
        assert_eq!(Settings::parse("mode=beginner\n").mode, UiMode::Normal);
    }

    #[test]
    fn new_install_saves_to_source_folder_old_files_keep_ask() {
        assert_eq!(Settings::default().save_default, crate::savedest::SaveDefault::Source);
        let text = Settings::default().to_text();
        assert!(text.contains("save_default=source"), "{text}");
        assert_eq!(Settings::parse(&text).save_default, crate::savedest::SaveDefault::Source);
        // 예전 설정: 키 없음 + 이미 쓴 파일 → 매번 묻기 유지
        let old = Settings::parse("first_run_done=1\ntheme=pink\n");
        assert_eq!(old.save_default, crate::savedest::SaveDefault::Ask);
        assert!(old.to_text().contains("save_default=ask"));
        assert_eq!(Settings::parse("first_run_done=1\nsave_default=ask\n").save_default, crate::savedest::SaveDefault::Ask);
        assert_eq!(Settings::parse("first_run_done=1\nsave_default=source\n").save_default, crate::savedest::SaveDefault::Source);
        let folder = Settings::parse("first_run_done=1\nsave_folder=D:\\보관|보관\nsave_default=folder:D:\\보관\n");
        match folder.save_default {
            crate::savedest::SaveDefault::Folder(p) => assert_eq!(p, std::path::PathBuf::from(r"D:\보관")),
            other => panic!("{other:?}"),
        }
        // 목록에 없는 즐겨찾기는 예전처럼 매번 묻기로
        assert_eq!(Settings::parse("first_run_done=1\nsave_default=folder:D:\\보관\n").save_default, crate::savedest::SaveDefault::Ask);
        let again = Settings::parse(&Settings::parse("first_run_done=1\nsave_default=ask\n").to_text());
        assert_eq!(again.save_default, crate::savedest::SaveDefault::Ask);
    }

    #[test]
    fn round_trip_and_bad_input() {
        let s = Settings { first_run_done: true, mode: UiMode::Easy, idea_pane: false, mail: Some(MailKind::Small10), theme: ThemeColor::Burgundy, brightness: Brightness::Dark, clock_pref: crate::clockfmt::ClockPref::Hours12, pw_confirm: true, lang: "en".into(), font_size: 2, keep_mac_files: true, zip_method: Some(crate::compress::Method::Deflate), level: Some(crate::compress::Level::Max), clean_info: true, clean_items: crate::cleaninfo::CleanOpts { side: true, time: false, comment: true, gps: false }, result_details: true, fast: false, keep_compressed: false, quickzip_close: false, preview_pane: true, trash_after_extract: true, open_after_extract: true, verify_after: false, net_delete_block: false, usb_delete_block: false, tidy_tune: crate::tidy::Tune { depth: 7, max_found: 20_000, net_slow: false, timeout_s: 5 }, expert_tune: crate::expert::Tune { sevenz_mem_mb: 512, confirm_big_gb: 16, confirm_many: 100_000, notify_min_s: 20, preview_windows: 6, sched_ok_notify: true, video_thumb_mb: 1024, video_thumb_s: 10, doc_preview: true }, sched_ok_notify: true, sched_ok_notify_asked: true, av_hint_off: false, name_date: true, send_mb: 0, cute_tone: false, name_suggest: false, receipt: 2, threads: 3, newhome: crate::newhome::State { first_day: 20500, next_day: 20600, off: true }, icon_toolbar: true, save_folders: vec![crate::savedest::Folder { name: "회사 보관함".into(), path: std::path::PathBuf::from("D:\\회사\\보관") }], save_default: crate::savedest::SaveDefault::Folder(std::path::PathBuf::from("D:\\회사\\보관")), open_with: vec![crate::openwith::Override { ext: "pdf".into(), app: std::path::PathBuf::from(r"C:\\Apps\\reader.exe") }], open_with_last: std::path::PathBuf::from(r"C:\\Apps\\reader.exe"), locked: true, settings_idea: true, settings_idea_set: false, fav_folders: None, fav_open: true, pc_open: true, places_open_set: false };
        assert_eq!(Settings::parse(&s.to_text()), s);
        // 압축 방식·강도: 안 고른 사람은 적지 않음, 이상한 값은 무시
        assert!(!Settings::default().to_text().contains("zip_method"));
        let m = Settings::parse("zip_method=lzma\nlevel=ultra\n");
        assert_eq!((m.zip_method, m.level), (None, None));
        let m = Settings::parse("zip_method=store\nlevel=fast\n");
        assert_eq!((m.zip_method, m.level), (Some(crate::compress::Method::Store), Some(crate::compress::Level::Fast)));
        let d = Settings::parse("garbage\ntheme=rainbow\npw_confirm=yes\nlang=xx\npassword=secret\n");
        assert_eq!(d.theme, ThemeColor::Pink);
        assert!(!d.pw_confirm && !d.first_run_done);
        assert!(!d.to_text().contains("secret"), "모르는 키(암호 등)는 다시 쓰지 않음");
        assert_eq!(d.lang, LANG_SYSTEM, "언어 기본값은 시스템 언어");
        // 예전 테마 값 옮기기
        assert_eq!(Settings::parse("theme=navy\n").theme, ThemeColor::Blue);
        assert_eq!(Settings::parse("theme=lightblue\n").theme, ThemeColor::Blue);
        assert!(Settings::parse("theme=navy\n").to_text().contains("theme=blue"));
        assert_eq!(LANGS.len(), 12);
        assert_eq!(Settings::parse("lang=vi\n").lang, "vi");
        // 새 설치 기본값: 암호 두 번 확인·풀고 나면 폴더 열기는 켜짐
        assert!(Settings::default().pw_confirm && Settings::default().open_after_extract);
        assert!(Settings::default().to_text().contains("pw_confirm=1"));
        assert!(Settings::default().to_text().contains("open_after_extract=1"));
        // 키가 없으면 새 기본값, 파일이 0/1 을 적으면 그대로
        assert!(Settings::parse("first_run_done=1\n").pw_confirm && Settings::parse("first_run_done=1\n").open_after_extract);
        let off = Settings::parse("pw_confirm=0\nopen_after_extract=0\n");
        assert!(!off.pw_confirm && !off.open_after_extract);
        assert!(off.to_text().contains("pw_confirm=0"));
        assert!(off.to_text().contains("open_after_extract=0"));
        // 다시 저장해도 꺼 둔 선택이 유지된다 (기본값이 켜짐이어도 키를 씀)
        let again = Settings::parse(&off.to_text());
        assert!(!again.pw_confirm && !again.open_after_extract);
    }

    #[test]
    fn save_and_load_in_test_dir() {
        let dir = std::env::temp_dir().join(format!("hz-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("HZ_CONFIG_DIR", &dir);
        let mut s = Settings::load();
        assert!(!s.first_run_done);
        s.first_run_done = true;
        s.theme = ThemeColor::Blue;
        s.save().unwrap();
        let back = Settings::load();
        assert!(back.first_run_done && back.theme == ThemeColor::Blue);
        std::env::remove_var("HZ_CONFIG_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sched_ok_notify_is_not_tied_to_mode_and_old_files_still_load() {
        let old = Settings::parse("expert_sched_ok_notify=1\nmode=easy\n");
        assert!(old.sched_ok_notify && old.expert_tune.sched_ok_notify);
        assert!(!old.sched_ok_notify_asked);
        let t = old.to_text();
        assert!(t.contains("sched_ok_notify=1") && t.contains("expert_sched_ok_notify=1"));
        assert!(!t.contains("sched_ok_notify_asked"));
        let both = Settings::parse("sched_ok_notify=1\nsched_ok_notify_asked=1\n");
        assert!(both.sched_ok_notify && both.sched_ok_notify_asked && both.expert_tune.sched_ok_notify);
        // 새 키가 있으면 그 값을 씀 (옛 키가 달라도)
        let prefer = Settings::parse("sched_ok_notify=0\nexpert_sched_ok_notify=1\n");
        assert!(!prefer.sched_ok_notify && !prefer.expert_tune.sched_ok_notify);
        let mut s = Settings::default();
        assert!(!s.should_ask_sched_ok_notify(false, true));
        assert!(!s.should_ask_sched_ok_notify(true, false));
        assert!(s.should_ask_sched_ok_notify(true, true));
        s.set_sched_ok_notify(true);
        assert!(s.sched_ok_notify && s.expert_tune.sched_ok_notify);
        assert!(!s.should_ask_sched_ok_notify(true, true), "이미 켜져 있으면 다시 묻지 않음");
        s.set_sched_ok_notify(false);
        s.sched_ok_notify_asked = true;
        assert!(!s.should_ask_sched_ok_notify(true, true));
    }

    #[test]
    fn clock_format_round_trips_and_defaults_to_auto() {
        assert_eq!(Settings::parse("").clock_pref, crate::clockfmt::ClockPref::Auto);
        assert_eq!(Settings::parse("clock_format=12\n").clock_pref, crate::clockfmt::ClockPref::Hours12);
        assert_eq!(Settings::parse("clock_format=24\n").clock_pref, crate::clockfmt::ClockPref::Hours24);
        assert_eq!(Settings::parse("clock_format=nope\n").clock_pref, crate::clockfmt::ClockPref::Auto);
        let mut s = Settings::default();
        assert!(!s.to_text().contains("clock_format="));
        s.clock_pref = crate::clockfmt::ClockPref::Hours12;
        assert!(s.to_text().contains("clock_format=12"));
        assert_eq!(Settings::parse(&s.to_text()).clock_pref, crate::clockfmt::ClockPref::Hours12);
        let (back, _) = Settings::default().import_json(&s.export_json()).unwrap();
        assert_eq!(back.clock_pref, crate::clockfmt::ClockPref::Hours12);
        s.clock_pref = crate::clockfmt::ClockPref::Hours24;
        let (back, _) = Settings::default().import_json(&s.export_json()).unwrap();
        assert_eq!(back.clock_pref, crate::clockfmt::ClockPref::Hours24);
    }

    #[test]
    fn expert_range_and_bookmark_parse_clamps_match_new_caps() {
        let s = Settings::parse("expert_notify_min_s=300\nexpert_preview_windows=16\ntidy_timeout=60\n");
        assert_eq!(s.expert_tune.notify_min_s, 300);
        assert_eq!(s.expert_tune.preview_windows, 16);
        assert_eq!(s.tidy_tune.timeout_s, 60);
        let over = Settings::parse("expert_notify_min_s=400\nexpert_preview_windows=20\ntidy_timeout=90\n");
        assert_eq!(over.expert_tune.notify_min_s, crate::expert::NOTIFY_MIN_S_MAX);
        assert_eq!(over.expert_tune.preview_windows, crate::expert::PREVIEW_WINDOWS_MAX);
        assert_eq!(over.tidy_tune.timeout_s, crate::tidy::TUNE_TIMEOUT_MAX);
        let def = Settings::parse("");
        assert_eq!(def.expert_tune.notify_min_s, crate::expert::NOTIFY_MIN_S_DEFAULT);
        assert_eq!(def.expert_tune.preview_windows, crate::expert::PREVIEW_WINDOWS_DEFAULT);
        assert_eq!(def.tidy_tune.timeout_s, 2);
        let mut text = String::new();
        for i in 0..30 {
            text.push_str(&format!("save_folder=/d/{i}|n{i}\n"));
        }
        let many = Settings::parse(&text);
        assert_eq!(many.save_folders.len(), 30);
        text.push_str("save_folder=/d/30|n30\n");
        let too = Settings::parse(&text);
        assert_eq!(too.save_folders.len(), 30, "31번째는 더하지 않음");
    }

    #[test]
    fn detect_lang_maps_twelve_locales_and_falls_back_to_english() {
        let cases = [
            ("ko_KR.UTF-8", "ko"),
            ("en_US.UTF-8", "en"),
            ("ja_JP.UTF-8", "ja"),
            ("zh_CN.UTF-8", "zh-Hans"),
            ("zh_TW.UTF-8", "zh-Hant"),
            ("zh_HK.UTF-8", "zh-Hant"),
            ("es_ES.UTF-8", "es"),
            ("de_DE.UTF-8", "de"),
            ("fr_FR.UTF-8", "fr"),
            ("ru_RU.UTF-8", "ru"),
            ("pt_BR.UTF-8", "pt"),
            ("vi_VN.UTF-8", "vi"),
            ("id_ID.UTF-8", "id"),
            ("ar_SA.UTF-8", "en"),
            ("he_IL.UTF-8", "en"),
            ("sv_SE.UTF-8", "en"),
            ("it_IT.UTF-8", "en"),
            ("other", "en"),
            ("", "ko"),
        ];
        for (tag, want) in cases {
            assert_eq!(lang_from_tag(tag), want, "tag={tag}");
        }
    }

    /// 일반·쉬운 모드는 Zstd를 다음 창에 쓰지 않고, 상세 모드는 기억한다. 옛 설정 파일의 zstd는 그대로 읽힌다.
    #[test]
    fn zstd_is_not_used_in_normal_or_easy_but_still_loads() {
        use crate::compress::Method;
        let old = Settings::parse("first_run_done=1\nzip_method=zstd\nlevel=max\nunknown_old=1\n");
        assert_eq!(old.zip_method, Some(Method::Zstd), "옛 파일의 zstd는 그대로 읽힘");
        assert_eq!(old.level, Some(crate::compress::Level::Max));
        assert_eq!(old.mode, UiMode::Normal);
        assert!(old.to_text().contains("zip_method=zstd"));
        assert!(!old.to_text().contains("unknown_old"), "모르는 키는 다시 쓰지 않음");
        for mode in [UiMode::Easy, UiMode::Normal] {
            let s = Settings { mode, zip_method: Some(Method::Zstd), ..Settings::default() };
            assert_eq!(s.zip_method_in_use(), Method::Deflate, "{mode:?}");
            let mut s = s;
            assert!(!s.remember_zip_method(Method::Zstd));
            assert_eq!(s.zip_method, Some(Method::Zstd), "일반·쉬운에서 Zstd를 골라도 적힌 값은 덮지 않음");
            assert!(s.remember_zip_method(Method::Store));
            assert_eq!(s.zip_method, Some(Method::Store));
            assert_eq!(s.zip_method_in_use(), Method::Store);
            assert!(!s.remember_zip_method(Method::Zstd));
            assert_eq!(s.zip_method, Some(Method::Store), "Zstd로 덮어쓰지 않음");
        }
        let mut ex = Settings { mode: UiMode::Expert, zip_method: Some(Method::Zstd), ..Settings::default() };
        assert_eq!(ex.zip_method_in_use(), Method::Zstd);
        assert!(!ex.remember_zip_method(Method::Zstd));
        ex.zip_method = Some(Method::Deflate);
        assert!(ex.remember_zip_method(Method::Zstd));
        assert_eq!(ex.zip_method, Some(Method::Zstd));
        assert!(ex.to_text().contains("zip_method=zstd"));
        // 쉬운 모드 표시만 바꿔도 파일의 zstd는 남고, 다음 창은 Deflate
        ex.mode = UiMode::Easy;
        assert_eq!(ex.zip_method, Some(Method::Zstd));
        assert_eq!(ex.zip_method_in_use(), Method::Deflate);
        let none = Settings::default();
        assert_eq!(none.zip_method_in_use(), Method::Deflate);
    }
    #[test]
    fn settings_idea_and_favorites_are_backward_compatible() {
        let old = Settings::parse("first_run_done=1\ntheme=blue\n");
        assert!(old.settings_idea && !old.settings_idea_set && old.fav_open && old.pc_open);
        assert!(old.fav_folders.is_none());
        assert_eq!(old.fav_list().len(), 3);
        assert!(old.fav_list()[0].place == Some(crate::localfs::Place::Desktop));
        // 옛 프로그램이 무시할 새 키만 적힘. 기본값이면 키를 안 적음
        let t = old.to_text();
        assert!(!t.contains("settings_idea="), "{t}");
        assert!(!t.contains("fav_set="), "{t}");
        assert!(!t.contains("fav_folder="), "{t}");
        assert!(!t.contains("fav_open="), "{t}");
        let mut s = Settings::default();
        s.settings_idea = false;
        s.settings_idea_set = true;
        s.fav_open = false;
        s.pc_open = false;
        let list = s.fav_list_mut();
        crate::favplace::remove(list, 0); // 바탕화면 빼기
        crate::favplace::add(list, std::path::PathBuf::from("/tmp/work"), "작업함".into());
        let text = s.to_text();
        assert!(text.contains("settings_idea=0") && text.contains("fav_open=0") && text.contains("pc_open=0"));
        assert!(text.contains("fav_set=1"));
        assert!(text.contains("fav_folder=place:documents"));
        assert!(text.contains("fav_folder=place:downloads"));
        assert!(!text.contains("place:desktop"));
        assert!(text.contains("fav_folder=/tmp/work|작업함"));
        let back = Settings::parse(&text);
        assert!(!back.settings_idea && back.settings_idea_set && !back.fav_open && !back.pc_open);
        let got = back.fav_list();
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].place, Some(crate::localfs::Place::Documents));
        assert_eq!(got[2].display_name(), "작업함");
        // 모르는 키는 무시 (옛 프로그램과 같음)
        let ignore = Settings::parse("settings_idea=0\nfav_set=1\nfav_folder=place:downloads\nunknown_future=1\n");
        assert!(!ignore.settings_idea && ignore.settings_idea_set);
        let opened = Settings::parse("settings_idea=1\n");
        assert!(opened.settings_idea && opened.settings_idea_set);
        assert_eq!(ignore.fav_list().len(), 1);
        assert_eq!(ignore.fav_list()[0].place, Some(crate::localfs::Place::Downloads));
        // 빈 목록도 기억
        let empty = Settings::parse("fav_set=1\n");
        assert_eq!(empty.fav_list().len(), 0);
    }

}
