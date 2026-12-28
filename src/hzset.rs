//! 설정 파일 `.hzset`.
//! - 메모장으로 읽히는 TOML 모양 글. 외부 라이브러리 없이 필요한 만큼만 읽는다(문자열·참거짓·정수·문자열 배열, `[구역]`).
//! - 넣는 것: 모양(테마·밝기·글자 크기·도구 막대·말투), 압축·풀기 기본값(체크 상자·강도·형식·코어 수 등), 모드(자리만).
//! - 저장 위치 즐겨찾기([save] folders·default)는 경로와 이름만 넣는다 (회사에서 정한 폴더를 여러 PC 에 같이 쓰게).
//! - 빼는 것: 언어, (즐겨찾기 밖의) 경로, 최근 파일, 결과 기록, 첫 실행 여부·「새 집」 알림(이 PC 것), 암호(나중에 기억 기능이 생겨도 절대 넣지 않음).
//! - 가져오기: 깨진 파일은 전부 거부, 모르는 항목·범위 밖 값은 그것만 건너뜀, 막는 항목(원본 지우기·묻지 않고 덮어쓰기·안전 검사·자동 열기/실행)은 늘 무시
//!   형식 번호가 이 버전보다 높으면 멈춤. 옛 JSON 내보내기도 같은 길로 읽음.
//! - 이 파일은 값을 읽기만 한다: 프로그램 실행·통신·다른 파일 건드리기 없음. 파일 연결·오른쪽 클릭 메뉴는 바꾸지 않음.
use crate::compress::{Level, Method};
use crate::settings::{Brightness, Settings, ThemeColor, UiMode, SEND_MB_MAX, THREADS_MAX};
use crate::t;
use std::path::PathBuf;

/// 이 버전이 쓰고 읽는 형식 번호. 형식을 크게 바꿀 때만 올린다.
pub const FORMAT: i64 = 1;
/// 파일 크기 상한
pub const MAX_BYTES: usize = 64 * 1024;
const MAX_KEY: usize = 64;
const MAX_STR: usize = 1024;
const MAX_ARR: usize = 200;
pub const EXT: &str = "hzset";

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Str(String),
    Int(i64),
    Bool(bool),
    Arr(Vec<String>),
}

/// 읽기 실패 (파일 전체를 거부)
#[derive(Clone, Debug, PartialEq)]
pub enum ReadError {
    TooBig,
    Broken { line: usize },
    TooLong { line: usize },
    NotOurs,
    TooNew { format: i64 },
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::TooBig => f.write_str(t!("설정 파일이 너무 커요 (64 KB까지)")),
            ReadError::Broken { line } => f.write_str(&t!("설정 파일이 손상돼서 읽을 수 없어요 ({a0}번째 줄)", a0 = line)),
            ReadError::TooLong { line } => f.write_str(&t!("이름이나 값이 너무 긴 줄이 있어요 ({a0}번째 줄)", a0 = line)),
            ReadError::NotOurs => f.write_str(t!("햄순이zip 설정 파일이 아니에요")),
            ReadError::TooNew { .. } => f.write_str(t!("더 새 버전의 햄순이zip에서 만든 설정 파일이에요. 햄순이zip을 업데이트해 주세요")),
        }
    }
}

/// 화면을 속이는 숨은 글자(제어 문자·글자 방향 바꾸기·폭 없는 글자)를 지운다
pub fn clean_text(s: &str) -> String {
    s.chars().filter(|c| !(c.is_control() || matches!(*c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069 | 0xFEFF))).collect()
}

// ---------------------------------------------------------------- 읽기 (TOML 일부)

fn parse_str(s: &str, line: usize) -> Result<(String, &str), ReadError> {
    let bad = ReadError::Broken { line };
    let mut out = String::new();
    let mut it = s.char_indices();
    it.next(); // 여는 따옴표
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Ok((out, &s[i + 1..])),
            '\\' => match it.next().map(|x| x.1) {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('u') => {
                    let hex: String = (0..4).filter_map(|_| it.next().map(|x| x.1)).collect();
                    let ch = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).ok_or(bad.clone())?;
                    out.push(ch);
                }
                _ => return Err(bad),
            },
            c => out.push(c),
        }
        if out.len() > MAX_STR {
            return Err(ReadError::TooLong { line });
        }
    }
    Err(bad)
}

fn strip_comment(rest: &str) -> &str {
    let r = rest.trim_start();
    if r.is_empty() || r.starts_with('#') { "" } else { r }
}

fn parse_val(v: &str, line: usize) -> Result<Val, ReadError> {
    let bad = ReadError::Broken { line };
    let v = v.trim();
    if v.starts_with('"') {
        let (s, rest) = parse_str(v, line)?;
        if !strip_comment(rest).is_empty() {
            return Err(bad);
        }
        return Ok(Val::Str(clean_text(&s)));
    }
    if let Some(mut inner) = v.strip_prefix('[') {
        let mut arr = Vec::new();
        loop {
            inner = inner.trim_start();
            if let Some(rest) = inner.strip_prefix(']') {
                if !strip_comment(rest).is_empty() {
                    return Err(bad);
                }
                return Ok(Val::Arr(arr));
            }
            if !inner.starts_with('"') {
                return Err(bad);
            }
            let (s, rest) = parse_str(inner, line)?;
            arr.push(clean_text(&s));
            if arr.len() > MAX_ARR {
                return Err(ReadError::TooLong { line });
            }
            inner = rest.trim_start();
            if let Some(r) = inner.strip_prefix(',') {
                inner = r;
            } else if !inner.starts_with(']') {
                return Err(bad);
            }
        }
    }
    let word = v.split('#').next().unwrap_or("").trim();
    match word {
        "true" => Ok(Val::Bool(true)),
        "false" => Ok(Val::Bool(false)),
        w if !w.is_empty() && w.len() <= 18 && w.trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) && w.trim_start_matches('-').len() == w.len() - usize::from(w.starts_with('-')) && w != "-" => {
            w.parse::<i64>().map(Val::Int).map_err(|_| bad)
        }
        _ => Err(bad),
    }
}

fn valid_name(k: &str) -> bool {
    !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// 글을 (「구역.이름」, 값) 목록으로. 문법이 하나라도 틀리면 전부 거부.
pub fn parse(text: &str) -> Result<Vec<(String, Val)>, ReadError> {
    if text.len() > MAX_BYTES {
        return Err(ReadError::TooBig);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains('\0') {
        return Err(ReadError::Broken { line: 1 });
    }
    let mut out: Vec<(String, Val)> = Vec::new();
    let mut section = String::new();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let l = raw.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some(rest) = l.strip_prefix('[') {
            let Some((name, after)) = rest.split_once(']') else { return Err(ReadError::Broken { line }) };
            let name = name.trim();
            if name.len() > MAX_KEY {
                return Err(ReadError::TooLong { line });
            }
            if !valid_name(name) || !strip_comment(after).is_empty() {
                return Err(ReadError::Broken { line });
            }
            section = name.to_string();
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { return Err(ReadError::Broken { line }) };
        let k = k.trim();
        if k.len() > MAX_KEY {
            return Err(ReadError::TooLong { line });
        }
        if !valid_name(k) {
            return Err(ReadError::Broken { line });
        }
        let key = if section.is_empty() { k.to_string() } else { format!("{section}.{k}") };
        if out.iter().any(|(x, _)| *x == key) {
            return Err(ReadError::Broken { line });
        }
        out.push((key, parse_val(v, line)?));
    }
    Ok(out)
}

// ---------------------------------------------------------------- 항목 표

/// 들어가는 항목 (쓰는 순서). 이름이 바뀌면 RENAMED 에 옛 이름을 남긴다.
pub const KEYS: &[&str] = &[
    "look.theme",
    "look.brightness",
    "look.clock",
    "look.font_size",
    "look.toolbar",
    "look.cute_tone",
    "compress.zip_method",
    "compress.level",
    "compress.fast",
    "compress.threads",
    "compress.keep_compressed",
    "compress.quickzip_close",
    "compress.verify_after",
    "compress.clean_info",
    "compress.clean_info_items",
    "compress.name_with_date",
    "compress.name_suggest",
    "compress.send_split_mb",
    "compress.receipt",
    "compress.pw_confirm",
    "extract.keep_mac_files",
    "extract.result_details",
    "extract.trash_after_extract",
    "extract.open_after_extract",
    "extract.preview_pane",
    "tidy.net_delete_block",
    "tidy.usb_delete_block",
    "tidy.depth",
    "tidy.max_archives",
    "tidy.net_pace",
    "tidy.timeout_s",
    "save.folders",
    "expert.sevenz_mem_mb",
    "expert.confirm_big_gb",
    "expert.confirm_many",
    "expert.notify_min_s",
    "expert.preview_windows",
    "expert.sched_ok_notify",
    "expert.video_thumb_mb",
    "expert.video_thumb_s",
    "expert.doc_preview",
    "save.default",
    "open.overrides",
    "open.last",
];

/// 자리만 정의한 항목 (이 버전에는 기능·화면이 없음): 읽어도 바꾸지 않고 알려 준다
pub const RESERVED: &[&str] = &["expert.filter", "compress.zip_encryption", "compress.sevenz_hide_names", "compress.name_encoding"];
/// 아예 가져오지 않는 항목 (어느 구역에 있든)
pub const BLOCKED: &[&str] = &["delete_source", "overwrite_without_asking", "safety_checks", "auto_open", "auto_run"];
/// 이 PC 것이라 가져오지 않는 항목
const LOCAL: &[&str] = &["lang", "language", "first_run_done", "newhome", "path", "paths", "recent", "recent_files", "results", "history"];
/// 옛 이름 → 지금 이름 (옛 JSON 내보내기와 앞으로 바뀔 이름)
pub const RENAMED: &[(&str, &str)] = &[
    ("theme", "look.theme"),
    ("brightness", "look.brightness"),
    ("font_size", "look.font_size"),
    ("toolbar", "look.toolbar"),
    ("cute_tone", "look.cute_tone"),
    ("zip_method", "compress.zip_method"),
    ("level", "compress.level"),
    ("fast_compress", "compress.fast"),
    ("compress.fast_compress", "compress.fast"),
    ("compress_threads", "compress.threads"),
    ("keep_compressed", "compress.keep_compressed"),
    ("quickzip_close_when_done", "compress.quickzip_close"),
    ("verify_after_compress", "compress.verify_after"),
    ("clean_info", "compress.clean_info"),
    ("clean_info_items", "compress.clean_info_items"),
    ("name_with_date", "compress.name_with_date"),
    ("name_suggest", "compress.name_suggest"),
    ("send_split_mb", "compress.send_split_mb"),
    ("receipt", "compress.receipt"),
    ("pw_confirm", "compress.pw_confirm"),
    ("keep_mac_files", "extract.keep_mac_files"),
    ("result_details", "extract.result_details"),
    ("trash_after_extract", "extract.trash_after_extract"),
    ("open_after_extract", "extract.open_after_extract"),
    ("preview_pane", "extract.preview_pane"),
    ("tidy_net_delete_block", "tidy.net_delete_block"),
    ("tidy_usb_delete_block", "tidy.usb_delete_block"),
    ("tidy_depth", "tidy.depth"),
    ("tidy_max", "tidy.max_archives"),
    ("tidy_net_pace", "tidy.net_pace"),
    ("tidy_timeout", "tidy.timeout_s"),
    ("expert_sevenz_mem_mb", "expert.sevenz_mem_mb"),
    ("expert_confirm_big_gb", "expert.confirm_big_gb"),
    ("expert_confirm_many", "expert.confirm_many"),
    ("expert_notify_min_s", "expert.notify_min_s"),
    ("expert_preview_windows", "expert.preview_windows"),
    ("expert_sched_ok_notify", "expert.sched_ok_notify"),
    ("expert_video_thumb_mb", "expert.video_thumb_mb"),
    ("expert_video_thumb_s", "expert.video_thumb_s"),
    ("expert_doc_preview", "expert.doc_preview"),
];

/// 화면에 보일 항목 이름
pub fn label(key: &str) -> &'static str {
    match key {
        "look.theme" => t!("테마"),
        "look.brightness" => t!("밝기"),
        "look.clock" => t!("시각 표시"),
        "look.font_size" => t!("글자 크기"),
        "look.toolbar" => t!("도구 막대 모양"),
        "look.cute_tone" => t!("햄순이 말투"),
        "compress.zip_method" => t!("ZIP 압축 방식"),
        "compress.level" => t!("압축 강도"),
        "compress.fast" => t!("여러 코어로 만들기"),
        "compress.threads" => t!("압축에 쓸 코어 수"),
        "compress.keep_compressed" => t!("이미 압축된 파일은 그대로 담기"),
        "compress.quickzip_close" => t!("바로 압축이 끝나면 창 닫기"),
        "compress.verify_after" => t!("압축한 뒤 검사하기"),
        "compress.clean_info" => t!("압축 파일 정보 지우기"),
        "compress.clean_info_items" => t!("지울 정보"),
        "compress.name_with_date" => t!("이름 뒤에 오늘 날짜"),
        "compress.name_suggest" => t!("이름 제안"),
        "compress.send_split_mb" => t!("보내기 좋게 한 조각 크기"),
        "compress.receipt" => t!("압축영수증"),
        "compress.pw_confirm" => t!("암호 두 번 확인"),
        "extract.keep_mac_files" => t!("맥 전용 보조 파일도 풀기"),
        "extract.result_details" => t!("풀기 결과 자세히 보기"),
        "extract.trash_after_extract" => t!("다 푼 압축 파일을 휴지통으로 보낼지 묻기"),
        "extract.open_after_extract" => t!("풀고 나면 폴더 열기"),
        "extract.preview_pane" => t!("미리 보기 창"),
        "tidy.net_delete_block" => t!("NAS·서버 폴더 지우기 막기"),
        "tidy.usb_delete_block" => t!("USB 지우기 막기"),
        "tidy.depth" => t!("폴더 깊이"),
        "tidy.max_archives" => t!("찾을 압축 파일 최대 개수"),
        "tidy.net_pace" => t!("네트워크 읽기 속도"),
        "tidy.timeout_s" => t!("파일 하나 검사 제한 시간"),
        "save.folders" => t!("저장 위치 즐겨찾기"),
        "expert.sevenz_mem_mb" => t!("7Z 최대 메모리"),
        "expert.confirm_big_gb" => t!("풀기 확인: 큰 파일"),
        "expert.confirm_many" => t!("풀기 확인: 많은 파일"),
        "expert.notify_min_s" => t!("창이 뒤에 있을 때 완료 알림"),
        "expert.preview_windows" => t!("미리 보기 창 최대 개수"),
        "expert.sched_ok_notify" => t!("예약 성공 알림"),
        "expert.video_thumb_mb" => t!("영상 장면: 묻기 크기"),
        "expert.video_thumb_s" => t!("영상 장면: 기다릴 시간"),
        "expert.doc_preview" => t!("문서 미리 보기 도우미"),
        "save.default" => t!("저장 위치"),
        "open.overrides" => t!("형식별 연결 프로그램"),
        "open.last" => t!("마지막으로 쓴 프로그램"),
        "mode" => t!("모드"),
        "expert.filter" => t!("파일 거르기 규칙"),
        "compress.zip_encryption" => t!("ZIP 암호 방식"),
        "compress.sevenz_hide_names" => t!("7Z 파일 이름 숨기기"),
        "compress.name_encoding" => t!("파일 이름 인코딩"),
        _ => t!("알 수 없는 항목"),
    }
}

/// 건너뛴·막은 항목을 화면에 보일 이름. 모르는 항목만 파일 속 이름 그대로.
pub fn item_name(key: &str) -> String {
    let full = RENAMED.iter().find(|(old, _)| *old == key).map(|(_, new)| *new).unwrap_or(key);
    let l = label(full);
    if l != t!("알 수 없는 항목") {
        return l.to_string();
    }
    if is_password_key(key) {
        return t!("암호").to_string();
    }
    let name = key.rsplit('.').next().unwrap_or(key);
    match name {
        "delete_source" => t!("원본 지우기"),
        "overwrite_without_asking" => t!("묻지 않고 덮어쓰기"),
        "safety_checks" => t!("안전 검사"),
        "auto_open" => t!("자동 열기"),
        "auto_run" => t!("자동 실행"),
        "lang" | "language" => t!("언어"),
        "first_run_done" => t!("첫 실행 안내"),
        "newhome" => t!("새 버전 알림"),
        "path" | "paths" => t!("폴더 경로"),
        "recent" | "recent_files" => t!("최근 파일"),
        "results" | "history" => t!("결과 기록"),
        _ => return key.to_string(),
    }
    .to_string()
}

/// 모드 이름 (화면용)
pub fn mode_label(m: UiMode) -> &'static str {
    match m {
        UiMode::Easy => t!("쉬운 모드"),
        UiMode::Normal => t!("일반 모드"),
        UiMode::Expert => t!("상세 모드"),
    }
}

fn on_off(b: bool) -> String {
    if b { t!("켜짐") } else { t!("꺼짐") }.to_string()
}

/// 설정에서 항목 값 (파일에 쓰는 값)
pub fn get(s: &Settings, key: &str) -> Option<Val> {
    Some(match key {
        "look.theme" => Val::Str(s.theme.key().into()),
        "look.brightness" => Val::Str(brightness_key(s.brightness).into()),
        "look.clock" => Val::Str(s.clock_pref.key().into()),
        "look.font_size" => Val::Str(["small", "normal", "large"][s.font_size.min(2) as usize].into()),
        "look.toolbar" => Val::Str(if s.icon_toolbar { "icon" } else { "text" }.into()),
        "look.cute_tone" => Val::Bool(s.cute_tone),
        "compress.zip_method" => Val::Str(s.zip_method.map(|m| m.key()).unwrap_or("auto").into()),
        "compress.level" => Val::Str(s.level.map(|m| m.key()).unwrap_or("auto").into()),
        "compress.fast" => Val::Bool(s.fast),
        "compress.threads" => Val::Int(s.threads as i64),
        "compress.keep_compressed" => Val::Bool(s.keep_compressed),
        "compress.quickzip_close" => Val::Bool(s.quickzip_close),
        "compress.verify_after" => Val::Bool(s.verify_after),
        "compress.clean_info" => Val::Bool(s.clean_info),
        "compress.clean_info_items" => Val::Str(s.clean_items.to_list()),
        "compress.name_with_date" => Val::Bool(s.name_date),
        "compress.name_suggest" => Val::Bool(s.name_suggest),
        "compress.send_split_mb" => Val::Int(s.send_mb as i64),
        "compress.receipt" => Val::Int(s.receipt as i64),
        "compress.pw_confirm" => Val::Bool(s.pw_confirm),
        "extract.keep_mac_files" => Val::Bool(s.keep_mac_files),
        "extract.result_details" => Val::Bool(s.result_details),
        "extract.trash_after_extract" => Val::Bool(s.trash_after_extract),
        "extract.open_after_extract" => Val::Bool(s.open_after_extract),
        "extract.preview_pane" => Val::Bool(s.preview_pane),
        "tidy.net_delete_block" => Val::Bool(s.net_delete_block),
        "tidy.usb_delete_block" => Val::Bool(s.usb_delete_block),
        "tidy.depth" => Val::Int(s.tidy_tune.depth as i64),
        "tidy.max_archives" => Val::Int(s.tidy_tune.max_found as i64),
        "tidy.net_pace" => Val::Str(if s.tidy_tune.net_slow { "slow" } else { "normal" }.into()),
        "tidy.timeout_s" => Val::Int(s.tidy_tune.timeout_s as i64),
        "expert.sevenz_mem_mb" => Val::Int(s.expert_tune.sevenz_mem_mb as i64),
        "expert.confirm_big_gb" => Val::Int(s.expert_tune.confirm_big_gb as i64),
        "expert.confirm_many" => Val::Int(s.expert_tune.confirm_many as i64),
        "expert.notify_min_s" => Val::Int(s.expert_tune.notify_min_s as i64),
        "expert.preview_windows" => Val::Int(s.expert_tune.preview_windows as i64),
        "expert.sched_ok_notify" => Val::Bool(s.sched_ok_notify),
        "expert.video_thumb_mb" => Val::Int(s.expert_tune.video_thumb_mb as i64),
        "expert.video_thumb_s" => Val::Int(s.expert_tune.video_thumb_s as i64),
        "expert.doc_preview" => Val::Bool(s.expert_tune.doc_preview),
        "save.folders" => Val::Arr(s.save_folders.iter().map(crate::savedest::encode).collect()),
        "save.default" => Val::Str(s.save_default.key()),
        "open.overrides" => Val::Arr(s.open_with.iter().map(|o| o.encode()).collect()),
        "open.last" => Val::Str(s.open_with_last.to_string_lossy().into_owned()),
        _ => return None,
    })
}

fn brightness_key(b: Brightness) -> &'static str {
    match b {
        Brightness::System => "system",
        Brightness::Light => "light",
        Brightness::Dark => "dark",
    }
}

/// 화면에 보일 값 (쉬운 말)
pub fn show(s: &Settings, key: &str) -> String {
    match key {
        "look.theme" => crate::i18n::tr(s.theme.label()).to_string(),
        "look.brightness" => match s.brightness {
            Brightness::System => t!("윈도우 설정 따라"),
            Brightness::Light => t!("밝게"),
            Brightness::Dark => t!("어둡게"),
        }
        .to_string(),
        "look.clock" => match s.clock_pref {
            crate::clockfmt::ClockPref::Auto => t!("자동").to_string(),
            crate::clockfmt::ClockPref::Hours12 => t!("오전·오후").to_string(),
            crate::clockfmt::ClockPref::Hours24 => t!("24시간").to_string(),
        },
        "look.font_size" => [t!("작게"), t!("보통"), t!("크게")][s.font_size.min(2) as usize].to_string(),
        "look.toolbar" => if s.icon_toolbar { t!("아이콘 모드") } else { t!("글자 모드") }.to_string(),
        "compress.zip_method" | "compress.level" => match get(s, key) {
            Some(Val::Str(v)) if v == "auto" => t!("기본").to_string(),
            Some(Val::Str(v)) => v.to_ascii_uppercase(),
            _ => String::new(),
        },
        "compress.threads" => if s.threads == 0 { t!("자동").to_string() } else { t!("{a0}개", a0 = s.threads) },
        "compress.send_split_mb" => if s.send_mb == 0 { t!("안 나눔").to_string() } else { format!("{} MB", s.send_mb) },
        "compress.receipt" => [t!("만들지 않기"), t!("요약만"), t!("파일 목록 포함"), t!("파일별 SHA-256 포함 (느려요)")][s.receipt.min(3) as usize].to_string(),
        "compress.clean_info_items" => s.clean_items.to_list(),
        "save.folders" => {
            if s.save_folders.is_empty() {
                t!("없음").to_string()
            } else {
                s.save_folders.iter().map(|f| format!("{} ({})", f.name, f.path.display())).collect::<Vec<_>>().join(", ")
            }
        }
        "save.default" => save_default_text(s),
        "open.overrides" => {
            if s.open_with.is_empty() {
                t!("없음").to_string()
            } else {
                s.open_with.iter().map(|o| format!(".{} → {}", o.ext, o.app.display())).collect::<Vec<_>>().join(", ")
            }
        }
        "open.last" => {
            if s.open_with_last.as_os_str().is_empty() {
                t!("없음").to_string()
            } else {
                s.open_with_last.display().to_string()
            }
        }
        _ => match get(s, key) {
            Some(Val::Bool(b)) => on_off(b),
            Some(Val::Int(n)) => n.to_string(),
            Some(Val::Str(v)) => v,
            _ => String::new(),
        },
    }
}

/// 저장 위치 기본값 (화면용)
pub fn save_default_text(s: &Settings) -> String {
    use crate::savedest::SaveDefault;
    match &s.save_default {
        SaveDefault::Ask => t!("매번 묻기").to_string(),
        SaveDefault::Source => t!("원본과 같은 폴더").to_string(),
        SaveDefault::Folder(p) => crate::savedest::name_of(&s.save_folders, p).map(str::to_string).unwrap_or_else(|| p.display().to_string()),
    }
}

/// 항목 하나를 설정에 넣기. Err = 범위 밖·종류가 틀림(건너뜀)
fn set(s: &mut Settings, key: &str, v: &Val) -> Result<(), ()> {
    let b = || if let Val::Bool(b) = v { Ok(*b) } else { Err(()) };
    let st = || if let Val::Str(x) = v { Ok(x.as_str()) } else { Err(()) };
    let int = |lo: i64, hi: i64| if let Val::Int(n) = v { if (lo..=hi).contains(n) { Ok(*n) } else { Err(()) } } else { Err(()) };
    match key {
        "look.theme" => s.theme = ThemeColor::from_key(st()?).ok_or(())?,
        "look.brightness" => {
            s.brightness = match st()? {
                "system" => Brightness::System,
                "light" => Brightness::Light,
                "dark" => Brightness::Dark,
                _ => return Err(()),
            }
        }
        "look.clock" => s.clock_pref = crate::clockfmt::ClockPref::from_key(st()?).ok_or(())?,
        "look.font_size" => s.font_size = match st()? { "small" => 0, "normal" => 1, "large" => 2, _ => return Err(()) },
        "look.toolbar" => s.icon_toolbar = match st()? { "icon" => true, "text" => false, _ => return Err(()) },
        "look.cute_tone" => s.cute_tone = b()?,
        "compress.zip_method" => s.zip_method = match st()? { "auto" => None, m => Some(Method::from_key(m).ok_or(())?) },
        "compress.level" => s.level = match st()? { "auto" => None, m => Some(Level::from_key(m).ok_or(())?) },
        "compress.fast" => s.fast = b()?,
        "compress.threads" => s.threads = int(0, THREADS_MAX as i64)? as u16,
        "compress.keep_compressed" => s.keep_compressed = b()?,
        "compress.quickzip_close" => s.quickzip_close = b()?,
        "compress.verify_after" => s.verify_after = b()?,
        "compress.clean_info" => s.clean_info = b()?,
        "compress.clean_info_items" => s.clean_items = crate::cleaninfo::CleanOpts::parse(st()?).ok_or(())?,
        "compress.name_with_date" => s.name_date = b()?,
        "compress.name_suggest" => s.name_suggest = b()?,
        "compress.send_split_mb" => s.send_mb = int(0, SEND_MB_MAX as i64)? as u32,
        "compress.receipt" => s.receipt = int(0, 3)? as u8,
        "compress.pw_confirm" => s.pw_confirm = b()?,
        "extract.keep_mac_files" => s.keep_mac_files = b()?,
        "extract.result_details" => s.result_details = b()?,
        "extract.trash_after_extract" => s.trash_after_extract = b()?,
        "extract.open_after_extract" => s.open_after_extract = b()?,
        "extract.preview_pane" => s.preview_pane = b()?,
        "tidy.net_delete_block" => s.net_delete_block = b()?,
        "tidy.usb_delete_block" => s.usb_delete_block = b()?,
        "tidy.depth" => s.tidy_tune.depth = int(1, crate::tidy::TUNE_DEPTH_MAX as i64)? as u8,
        "tidy.max_archives" => s.tidy_tune.max_found = int(crate::tidy::TUNE_MAX_MIN as i64, crate::tidy::TUNE_MAX_MAX as i64)? as u32,
        "tidy.net_pace" => s.tidy_tune.net_slow = match st()? { "slow" => true, "normal" => false, _ => return Err(()) },
        "tidy.timeout_s" => s.tidy_tune.timeout_s = int(1, crate::tidy::TUNE_TIMEOUT_MAX as i64)? as u8,
        "expert.sevenz_mem_mb" => s.expert_tune.sevenz_mem_mb = int(0, crate::expert::SEVENZ_MEM_MAX_MB as i64)? as u32,
        "expert.confirm_big_gb" => s.expert_tune.confirm_big_gb = int(crate::expert::CONFIRM_BIG_GB_MIN as i64, crate::expert::CONFIRM_BIG_GB_MAX as i64)? as u32,
        "expert.confirm_many" => s.expert_tune.confirm_many = int(crate::expert::CONFIRM_MANY_MIN as i64, crate::expert::CONFIRM_MANY_MAX as i64)? as u32,
        "expert.notify_min_s" => s.expert_tune.notify_min_s = int(0, crate::expert::NOTIFY_MIN_S_MAX as i64)? as u16,
        "expert.preview_windows" => s.expert_tune.preview_windows = int(crate::expert::PREVIEW_WINDOWS_MIN as i64, crate::expert::PREVIEW_WINDOWS_MAX as i64)? as u8,
        "expert.sched_ok_notify" => s.set_sched_ok_notify(b()?),
        "expert.video_thumb_mb" => s.expert_tune.video_thumb_mb = int(1, crate::videothumb::SIZE_MB_MAX as i64)? as u32,
        "expert.video_thumb_s" => s.expert_tune.video_thumb_s = int(1, crate::videothumb::TIMEOUT_S_MAX as i64)? as u8,
        "expert.doc_preview" => s.expert_tune.doc_preview = b()?,
        "save.folders" => {
            let Val::Arr(a) = v else { return Err(()) };
            if a.len() > crate::savedest::MAX {
                return Err(());
            }
            let mut list = Vec::new();
            for x in a {
                let f = crate::savedest::decode(x).ok_or(())?;
                if let Ok(i) = crate::savedest::add(&mut list, f.path.clone()) {
                    list[i].name = f.name;
                }
            }
            s.save_folders = list;
        }
        "save.default" => s.save_default = crate::savedest::SaveDefault::from_key(st()?).ok_or(())?,
        "open.overrides" => {
            let Val::Arr(a) = v else { return Err(()) };
            let mut list = Vec::new();
            for item in a {
                let o = crate::openwith::Override::decode(item).ok_or(())?;
                crate::openwith::set(&mut list, &o.ext, o.app);
            }
            s.open_with = list;
        }
        "open.last" => s.open_with_last = std::path::PathBuf::from(st()?),
        _ => return Err(()),
    }
    Ok(())
}

// ---------------------------------------------------------------- 내보내기

fn toml_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if c.is_control() => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn val_text(v: &Val) -> String {
    match v {
        Val::Str(s) => toml_str(s),
        Val::Int(n) => n.to_string(),
        Val::Bool(b) => b.to_string(),
        Val::Arr(a) => format!("[{}]", a.iter().map(|x| toml_str(x)).collect::<Vec<_>>().join(", ")),
    }
}

/// 이 버전의 빌드 번호
pub fn my_build() -> i64 {
    option_env!("HZ_BUILD").and_then(|b| b.parse().ok()).unwrap_or(0)
}

/// .hzset 글 만들기. 경로·언어·암호·기록·이 PC 값은 넣지 않는다.
pub fn export(s: &Settings) -> String {
    let mut t = String::new();
    t.push_str("# Hamsooni Zip settings (.hzset). Plain text: open with Notepad.\n");
    t.push_str("# No passwords, language, recent files or history are stored here.\n");
    t.push_str("# Folder paths: only the save-location bookmarks ([save] folders), so the same folders can be used on another PC.\n");
    t.push_str(&format!("hzset = {FORMAT}\n"));
    t.push_str(&format!("made_by = {}\n", toml_str(&format!("Hamsooni Zip {}", env!("HZ_VERSION")))));
    t.push_str(&format!("made_build = {}\n", my_build()));
    t.push_str(&format!("mode = {}   # easy | normal\n", toml_str(s.mode.key())));
    let mut section = "";
    for key in KEYS {
        let (sec, name) = key.split_once('.').unwrap_or(("", key));
        if sec != section {
            t.push_str(&format!("\n[{sec}]\n"));
            section = sec;
        }
        if let Some(v) = get(s, key) {
            t.push_str(&format!("{name} = {}\n", val_text(&v)));
        }
    }
    t.push_str("\n[expert]\nfilter = []   # reserved\n");
    t
}

/// 내보내기 확인 화면용: (항목 이름, 값) — 파일에 들어가는 그대로
pub fn export_rows(s: &Settings) -> Vec<(&'static str, String)> {
    std::iter::once((label("mode"), mode_label(s.mode).to_string())).chain(KEYS.iter().map(|k| (label(k), show(s, k)))).collect()
}

/// 사용자가 직접 적은 글자 (설정 이름·거르기 규칙). 1.00 에는 아직 없어 늘 비어 있음 — 생기면 여기서 돌려준다
pub fn typed_rows(_s: &Settings) -> Vec<(&'static str, String)> {
    Vec::new()
}

// ---------------------------------------------------------------- 가져오기

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub key: &'static str,
    pub label: &'static str,
    pub from: String,
    pub to: String,
    /// 주의가 필요한 값 (빨간 표시)
    pub warn: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipWhy {
    /// 이 버전이 모르는 항목
    Unknown,
    /// 범위 밖이거나 종류가 틀린 값
    BadValue,
    /// 이 PC 것이라 가져오지 않음 (언어·경로 등)
    Local,
    /// 암호는 가져오지 않음
    Password,
    /// 자리만 있는 항목 (이 버전에는 기능이 없음)
    NotYet,
}

impl SkipWhy {
    pub fn text(self) -> &'static str {
        match self {
            SkipWhy::Unknown => t!("이 버전이 모르는 항목이라 건너뛰었어요"),
            SkipWhy::BadValue => t!("값이 범위를 벗어나서 건너뛰었어요"),
            SkipWhy::Local => t!("이 PC 의 값을 그대로 둬요"),
            SkipWhy::Password => t!("암호는 가져오지 않아요"),
            SkipWhy::NotYet => t!("이 버전에는 아직 없는 기능이라 건너뛰었어요"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// 「그대로 적용」 결과
    pub as_is: Settings,
    /// 「안전하게 맞춰서 적용」 결과 (주의 항목은 지금 값이나 이 PC 에 맞춘 값)
    pub safe: Settings,
    /// 지금 → 가져올 값 (as_is 기준)
    pub changes: Vec<Change>,
    pub skipped: Vec<(String, SkipWhy)>,
    /// 막는 항목 (안전을 위해 가져오지 않음)
    pub blocked: Vec<String>,
    /// 자리만 있는 항목 중 보안을 낮추는 값 (빨간 표시만, 바꾸지 않음)
    pub reserved_warn: Vec<String>,
    /// 안전 적용에서 줄인 값 한 줄씩 (예: 「압축에 쓸 코어 수: 16개 → 3개」)
    pub adjusted: Vec<String>,
    /// 두 가지 적용 모두에서 이 PC 에 맞춘 값 (예: 코어 수를 이 PC 코어 수까지)
    pub fitted: Vec<String>,
    /// 새 버전에서 만든 파일
    pub newer: bool,
    /// 옛 JSON 형식이었음
    pub old_json: bool,
}

impl Plan {
    pub fn has_warnings(&self) -> bool {
        self.changes.iter().any(|c| c.warn) || !self.reserved_warn.is_empty()
    }
}

/// 이 PC 정보 (메모리 맞추기용)
#[derive(Clone, Copy, Debug)]
pub struct PcInfo {
    pub ram: u64,
    pub cores: usize,
}

impl PcInfo {
    pub fn here() -> PcInfo {
        PcInfo { ram: crate::diag::sys::ram_now().0.unwrap_or(4 << 30), cores: crate::zippar::logical_cores() }
    }
}

/// 이 PC 에서 7Z 일꾼 하나가 쓰는 메모리 (지금 엔진의 계산과 같음: 사전×11 + 조각(=사전)×2)
pub fn worker_bytes(level: Option<Level>, ram: u64) -> u64 {
    let dict = u64::from(crate::compress::lzma2_dict_cap_for(level.unwrap_or(Level::Normal), ram));
    dict * 13
}

/// 이 PC 에서 함께 돌려도 되는 일꾼 수 (램의 절반 안, 코어 수 안)
pub fn fit_threads(level: Option<Level>, pc: PcInfo) -> u16 {
    let by_mem = (pc.ram / 2 / worker_bytes(level, pc.ram).max(1)).max(1);
    by_mem.min(pc.cores.max(1) as u64).min(THREADS_MAX as u64) as u16
}

fn is_password_key(k: &str) -> bool {
    let n = k.rsplit('.').next().unwrap_or(k).to_ascii_lowercase();
    n.contains("password") || n.contains("passwd") || n == "pw" || n.starts_with("pw_") && n != "pw_confirm" || n.contains("secret")
}

/// 내보내기 — 저장 위치 즐겨찾기·예약 압축을 넣을지 고름. 예약은 [schedules] 에 (암호 없음, 가져오면 꺼진 채로)
pub fn export_with(s: &Settings, bookmarks: bool, schedules: &[crate::schedule::Schedule]) -> String {
    let mut t = if bookmarks {
        export(s)
    } else {
        let mut c = s.clone();
        c.save_folders.clear();
        if matches!(c.save_default, crate::savedest::SaveDefault::Folder(_)) {
            c.save_default = crate::savedest::SaveDefault::Source;
        }
        export(&c)
    };
    if !schedules.is_empty() {
        t.push_str("\n[schedules]\n# Scheduled compress (no passwords). Imported schedules start turned off.\n");
        let items: Vec<String> = schedules
            .iter()
            // 한 줄에 `키=값|키=값…` (윈도우 경로에는 | 가 없음, 이름의 | 는 ¦ 로)
            .map(|sc| {
                let mut c = sc.clone();
                c.name = c.name.replace('|', "¦");
                c.prefix = c.prefix.replace('|', "¦");
                // 암호 칸은 「암호를 쓰는 예약」 표시만 남김. 키 번호는 이 PC 에서만 뜻이 있음 (다른 PC 에서는 암호를 다시 넣어야 함)
                c.pwkey.clear();
                c.pwgen = 0;
                toml_str(&crate::schedule::to_text(std::slice::from_ref(&c)).lines().filter(|l| l.contains('=')).collect::<Vec<_>>().join("|"))
            })
            .collect();
        t.push_str(&format!("items = [{}]\n", items.join(", ")));
    }
    t
}

/// 설정 잠금: 내보낸 파일에도 잠금(해시·소금·범위, 암호 없음)을 넣음
pub fn lock_section(l: &crate::lock::Lock) -> String {
    format!("\n[lock]\n# Settings lock (hash only, no password)\nrecord = {}\n", toml_str(&l.to_text().trim_end().replace('\n', "|")))
}
/// .hzset 안의 설정 잠금
pub fn lock_in(text: &str) -> Option<crate::lock::Lock> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let items = parse(body).ok()?;
    items.into_iter().find_map(|(k, v)| match (k.as_str(), v) {
        ("lock.record", Val::Str(s)) => crate::lock::Lock::parse(&s.replace('|', "\n")),
        _ => None,
    })
}

/// .hzset 안의 예약 압축 (꺼진 채로, id 는 0 — 넣을 때 새로 매김)
pub fn schedules_in(text: &str) -> Vec<crate::schedule::Schedule> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(items) = parse(body) else { return vec![] };
    let mut out = vec![];
    for (k, v) in items {
        if let ("schedules.items", Val::Arr(a)) = (k.as_str(), v) {
            for one in a {
                let txt = format!("[schedule]\n{}\n", one.replace('|', "\n").lines().map(|l| if l.starts_with("id=") { "id=1".to_string() } else { l.to_string() }).collect::<Vec<_>>().join("\n"));
                if let Some(mut sc) = crate::schedule::parse(&txt).pop() {
                    sc.id = 0;
                    sc.enabled = false;
                    sc.pwkey.clear();
                    sc.pwgen = 0;
                    out.push(sc);
                }
            }
        }
    }
    out.truncate(crate::schedule::MAX);
    out
}

/// 글(.hzset 또는 옛 JSON)을 읽어 바뀌는 목록을 만든다. 실제로 바꾸지는 않음.
pub fn plan_import(cur: &Settings, text: &str, pc: PcInfo) -> Result<Plan, ReadError> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (items, old_json) = if body.trim_start().starts_with('{') { (from_old_json(body)?, true) } else { (parse(body)?, false) };
    let num = |k: &str| items.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
    let mut newer = false;
    if !old_json {
        match num("hzset") {
            Some(Val::Int(n)) if n == FORMAT => {}
            Some(Val::Int(n)) if n > FORMAT => return Err(ReadError::TooNew { format: n }),
            _ => return Err(ReadError::NotOurs),
        }
        if let Some(Val::Int(b)) = num("made_build") {
            newer = b > my_build();
        }
    }
    let mut as_is = cur.clone();
    let mut skipped = Vec::new();
    let mut blocked = Vec::new();
    let mut reserved_warn = Vec::new();
    for (k, v) in &items {
        // 예약 압축은 설정이 아니라 따로 (`schedules_in`)
        if matches!(k.as_str(), "hzset" | "made_by" | "made_build") || k.starts_with("schedules.") || k.starts_with("lock.") {
            continue;
        }
        let name = k.rsplit('.').next().unwrap_or(k);
        if BLOCKED.contains(&name) {
            blocked.push(k.clone());
            continue;
        }
        if is_password_key(k) {
            skipped.push((k.clone(), SkipWhy::Password));
            continue;
        }
        if LOCAL.contains(&name) {
            skipped.push((k.clone(), SkipWhy::Local));
            continue;
        }
        // 모드. 전문가 모드도 생겨 그대로 가져옴 (바뀌는 목록에 보이고 확인을 받음)
        if k == "mode" {
            match v {
                Val::Str(m) if UiMode::from_key(m).is_some() => as_is.mode = UiMode::from_key(m).unwrap_or(as_is.mode),
                _ => skipped.push((k.clone(), SkipWhy::BadValue)),
            }
            continue;
        }
        if RESERVED.contains(&k.as_str()) {
            let weak = match (k.as_str(), v) {
                ("compress.zip_encryption", Val::Str(x)) => x.eq_ignore_ascii_case("zipcrypto"),
                ("compress.sevenz_hide_names", Val::Bool(b)) => !b,
                ("compress.name_encoding", Val::Str(x)) => !x.eq_ignore_ascii_case("utf8") && !x.eq_ignore_ascii_case("utf-8"),
                _ => false,
            };
            if weak {
                reserved_warn.push(k.clone());
            }
            let quiet = matches!((k.as_str(), v), ("expert.filter", Val::Arr(a)) if a.is_empty());
            if !quiet {
                skipped.push((k.clone(), SkipWhy::NotYet));
            }
            continue;
        }
        let key = RENAMED.iter().find(|(old, _)| *old == k.as_str()).map(|(_, new)| *new).unwrap_or(k.as_str());
        if !KEYS.contains(&key) {
            skipped.push((k.clone(), SkipWhy::Unknown));
            continue;
        }
        if set(&mut as_is, key, v).is_err() {
            skipped.push((k.clone(), SkipWhy::BadValue));
        }
    }
    // 기본값이 가리키는 즐겨찾기가 없으면 「매번 묻기」
    crate::savedest::fix_default(&as_is.save_folders, &mut as_is.save_default);
    // 범위가 이 PC 에 맞지 않는 값: 코어 수는 이 PC 코어 수까지 (두 결과 모두 — 「맞춘 뒤 알림」)
    let mut adjusted = Vec::new();
    let mut fitted = Vec::new();
    if as_is.threads as usize > pc.cores.max(1) {
        let to = pc.cores.max(1) as u16;
        fitted.push(format!("{}: {} → {}", label("compress.threads"), t!("{a0}개", a0 = as_is.threads), t!("{a0}개", a0 = to)));
        as_is.threads = to;
    }
    // 주의 항목과 안전 적용
    let mut safe = as_is.clone();
    let heavy = as_is.threads != 0 && as_is.threads != cur.threads && as_is.threads > fit_threads(as_is.level, pc);
    if heavy {
        let to = fit_threads(as_is.level, pc);
        adjusted.push(format!("{}: {} → {}", label("compress.threads"), t!("{a0}개", a0 = as_is.threads), t!("{a0}개", a0 = to)));
        safe.threads = to;
    }
    let verify_off = !as_is.verify_after && cur.verify_after;
    if verify_off {
        safe.verify_after = true;
    }
    // 가져온 파일이 NAS·서버 지우기 막기를 끄려 하면 「안전하게」에서는 켜 둠 (빨간 표시)
    let net_off = !as_is.net_delete_block && cur.net_delete_block;
    if net_off {
        safe.net_delete_block = true;
    }
    // USB 지우기 막기도 같게
    let usb_off = !as_is.usb_delete_block && cur.usb_delete_block;
    if usb_off {
        safe.usb_delete_block = true;
    }
    // 정리 찾기 세부 조정 — 오래 걸릴 수 있는 값은 「안전하게」에서 지금 값 그대로 (빨간 표시)
    let tune_keys = ["tidy.depth", "tidy.max_archives", "tidy.net_pace", "tidy.timeout_s"];
    let heavy_new = as_is.tidy_tune.heavy();
    let heavy_cur = cur.tidy_tune.heavy();
    let tune_warn: Vec<&str> = (0..4).filter(|i| heavy_new[*i] && !heavy_cur[*i] && get(cur, tune_keys[*i]) != get(&as_is, tune_keys[*i])).map(|i| tune_keys[i]).collect();
    for k in &tune_keys {
        if tune_warn.contains(k) {
            match *k {
                "tidy.depth" => safe.tidy_tune.depth = cur.tidy_tune.depth,
                "tidy.max_archives" => safe.tidy_tune.max_found = cur.tidy_tune.max_found,
                "tidy.net_pace" => safe.tidy_tune.net_slow = cur.tidy_tune.net_slow,
                _ => safe.tidy_tune.timeout_s = cur.tidy_tune.timeout_s,
            }
        }
    }
    let mut changes = Vec::new();
    if cur.mode != as_is.mode {
        changes.push(Change { key: "mode", label: label("mode"), from: mode_label(cur.mode).into(), to: mode_label(as_is.mode).into(), warn: false });
    }
    for key in KEYS {
        if get(cur, key) != get(&as_is, key) {
            // 이 PC 에 없는 즐겨찾기 폴더가 있으면 빨간 표시 (가져와도 저장할 때 다시 확인하고 물음)
            let missing_folder = *key == "save.folders" && as_is.save_folders.iter().any(|f| !f.path.is_dir());
            let warn = (*key == "compress.threads" && heavy) || (*key == "compress.verify_after" && verify_off) || (*key == "tidy.net_delete_block" && net_off) || (*key == "tidy.usb_delete_block" && usb_off) || tune_warn.contains(key) || missing_folder;
            changes.push(Change { key, label: label(key), from: show(cur, key), to: show(&as_is, key), warn });
        }
    }
    // 이 PC 값은 언제나 그대로
    for s in [&mut as_is, &mut safe] {
        s.lang = cur.lang.clone();
        s.first_run_done = cur.first_run_done;
        s.newhome = cur.newhome;
    }
    Ok(Plan { as_is, safe, changes, skipped, blocked, reserved_warn, adjusted, fitted, newer, old_json })
}

/// 의 옛 JSON 내보내기를 (이름, 값) 목록으로 (이름은 RENAMED 로 옮김)
fn from_old_json(text: &str) -> Result<Vec<(String, Val)>, ReadError> {
    use crate::settings_json::{parse as jparse, Val as J};
    if text.len() > MAX_BYTES {
        return Err(ReadError::TooBig);
    }
    let root = jparse(text).map_err(|_| ReadError::Broken { line: 1 })?;
    let J::Obj(top) = root else { return Err(ReadError::NotOurs) };
    let get = |k: &str| top.iter().find(|(x, _)| x == k).map(|(_, v)| v);
    if !matches!(get("app"), Some(J::Str(a)) if a == "hamsooni-zip") || !matches!(get("kind"), Some(J::Str(a)) if a == "settings") {
        return Err(ReadError::NotOurs);
    }
    match get("format") {
        Some(J::Num(n)) if *n == 1.0 => {}
        Some(J::Num(n)) if *n > 1.0 => return Err(ReadError::TooNew { format: *n as i64 }),
        _ => return Err(ReadError::NotOurs),
    }
    let Some(J::Obj(items)) = get("settings") else { return Err(ReadError::NotOurs) };
    let mut out = Vec::new();
    for (k, v) in items {
        if k.len() > MAX_KEY {
            return Err(ReadError::TooLong { line: 1 });
        }
        let val = match v {
            J::Null => Val::Str("auto".into()),
            J::Bool(b) => Val::Bool(*b),
            J::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => Val::Int(*n as i64),
            J::Num(_) => Val::Str(String::new()),
            J::Str(s) => Val::Str(clean_text(s)),
            _ => Val::Str(String::new()),
        };
        // 옛 font_size 는 글자 ("small" 등) 그대로, receipt·threads·send 는 숫자
        out.push((k.clone(), val));
    }
    Ok(out)
}

// ---------------------------------------------------------------- 초기화

/// 처음 값으로 되돌린 설정. 이 PC 값(언어·첫 실행·「새 집」 알림)은 그대로 둔다.
pub fn reset_target(cur: &Settings) -> Settings {
    Settings { lang: cur.lang.clone(), first_run_done: cur.first_run_done, mode: cur.mode, newhome: cur.newhome, ..Settings::default() }
}

/// 초기화로 바뀌는 목록 (지금 값 → 처음 값)
pub fn reset_changes(cur: &Settings) -> Vec<Change> {
    let to = reset_target(cur);
    KEYS.iter().filter(|k| get(cur, k) != get(&to, k)).map(|k| Change { key: k, label: label(k), from: show(cur, k), to: show(&to, k), warn: false }).collect()
}

// ---------------------------------------------------------------- 이전 설정 보관

/// 보관본 위치: 설정 파일 옆
pub fn backup_path() -> PathBuf {
    let p = Settings::path();
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "settings.txt".into());
    let stem = name.strip_suffix(".txt").unwrap_or(&name).to_string();
    p.with_file_name(format!("{stem}.prev.txt"))
}

/// 지금 설정을 보관 (하나만, 덮어씀)
pub fn backup_save(s: &Settings) -> std::io::Result<()> {
    let p = backup_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let (y, m, d) = crate::compress::today();
    std::fs::write(&p, format!("# saved={y:04}-{m:02}-{d:02}\n{}", s.to_text()))
}

/// 보관본 날짜 (없으면 None)
pub fn backup_date() -> Option<(u16, u8, u8)> {
    let text = std::fs::read_to_string(backup_path()).ok()?;
    let d = text.lines().next()?.strip_prefix("# saved=")?;
    let mut it = d.split('-').map(|x| x.trim().parse::<u32>().ok());
    Some((it.next()?? as u16, it.next()?? as u8, it.next()?? as u8))
}

pub fn backup_load() -> Option<Settings> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(backup_path()).ok()?.take(MAX_BYTES as u64).read_to_end(&mut buf).ok()?;
    Some(Settings::parse(&String::from_utf8_lossy(&buf)))
}

pub fn backup_delete() -> bool {
    std::fs::remove_file(backup_path()).is_ok()
}

// ---------------------------------------------------------------- 모든 설정과 기록 지우기

/// 설정 파일·보관본·충돌 보고서·남은 임시 폴더를 지운다 (우리가 만든 것만). 지운 것을 한 줄씩 돌려준다.
pub fn wipe_all() -> Vec<String> {
    let mut lines = Vec::new();
    let st = Settings::path();
    if st.is_file() && std::fs::remove_file(&st).is_ok() {
        lines.push(t!("지웠어요: 설정 파일").to_string());
    }
    if backup_delete() {
        lines.push(t!("지웠어요: 보관된 이전 설정").to_string());
    }
    let (app, portable) = crate::tempdir::app_dir();
    let crash = app.join("crash");
    if crash.is_dir() {
        let n = crate::diag::report::delete_all(&crash, None);
        let _ = std::fs::remove_dir(&crash);
        if n > 0 {
            lines.push(t!("지웠어요: 충돌 보고서 {a0}개", a0 = n));
        }
    }
    let n = crate::tempdir::TempRoot::locate().cleanup_stale();
    if n > 0 {
        lines.push(t!("지웠어요: 남은 임시 폴더 {a0}개", a0 = n));
    }
    if !portable {
        let _ = std::fs::remove_dir(app.join("tmp"));
        let _ = std::fs::remove_dir(&app);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc() -> PcInfo {
        PcInfo { ram: 16 << 30, cores: 8 }
    }

    #[test]
    fn roundtrip_same_settings() {
        let mut s = Settings::default();
        s.theme = ThemeColor::Burgundy;
        s.level = Some(Level::Max);
        s.threads = 4;
        s.send_mb = 7;
        s.receipt = 2;
        s.icon_toolbar = true;
        let text = export(&s);
        let p = plan_import(&Settings::default(), &text, pc()).unwrap();
        assert!(p.skipped.is_empty() && p.blocked.is_empty(), "{:?} {:?}", p.skipped, p.blocked);
        for k in KEYS {
            assert_eq!(get(&p.as_is, k), get(&s, k), "{k}");
        }
        assert_eq!(p.as_is, p.safe);
    }

    /// 내보낸 파일에는 경로·사용자 이름·암호·언어가 없다
    #[test]
    fn export_has_no_private_things() {
        let mut s = Settings::default();
        s.lang = "ko".into();
        s.first_run_done = true;
        let text = export(&s);
        let low = text.to_ascii_lowercase();
        for bad in ["c:\\", "/home/", "users", "appdata", "lang", "password", "first_run", "newhome"] {
            let hit = low.lines().filter(|l| !l.starts_with('#')).any(|l| l.contains(bad));
            assert!(!hit, "{bad} 가 들어 있음:\n{text}");
        }
        if let Ok(u) = std::env::var("USER").or_else(|_| std::env::var("USERNAME")) {
            if u.len() >= 3 {
                assert!(!text.contains(&u), "사용자 이름이 들어 있음");
            }
        }
        assert!(text.contains("hzset = 1"));
    }

    /// 깨진 파일은 전부 거부 (조금도 바꾸지 않음)
    #[test]
    fn broken_file_rejected() {
        let cur = Settings::default();
        for bad in [
            "hzset = 1\n[look\ntheme = \"blue\"\n",
            "hzset = 1\ntheme \"blue\"\n",
            "hzset = 1\n[look]\ntheme = \"blue\n",
            "hzset = 1\n[look]\ntheme = blue\n",
            "hzset = 1\n[look]\ntheme = \"blue\"\ntheme = \"pink\"\n",
            "hzset = 1\n[compress]\nthreads = 1.5\n",
            "hzset = 1\0\n",
            "{ \"app\": \"hamsooni-zip\", ",
        ] {
            assert!(matches!(plan_import(&cur, bad, pc()), Err(ReadError::Broken { .. })), "{bad:?}");
        }
        let long_key = format!("hzset = 1\n{} = 1\n", "a".repeat(65));
        assert!(matches!(plan_import(&cur, &long_key, pc()), Err(ReadError::TooLong { .. })));
        let long_val = format!("hzset = 1\n[look]\ntheme = \"{}\"\n", "a".repeat(2000));
        assert!(matches!(plan_import(&cur, &long_val, pc()), Err(ReadError::TooLong { .. })));
        let big = format!("hzset = 1\n{}", "# x\n".repeat(20000));
        assert_eq!(plan_import(&cur, &big, pc()).unwrap_err(), ReadError::TooBig);
        assert_eq!(plan_import(&cur, "[look]\ntheme = \"blue\"\n", pc()).unwrap_err(), ReadError::NotOurs);
    }

    /// 모르는 항목·범위 밖 값은 그것만 건너뛰고 나머지는 적용
    #[test]
    fn unknown_and_out_of_range_skipped() {
        let text = "hzset = 1\nmade_build = 1\n[look]\ntheme = \"blue\"\nsparkles = true\n[compress]\nreceipt = 9\nsend_split_mb = -1\nlevel = \"ultra\"\nfast = \"yes\"\nname_with_date = true\n[weird]\nx = 1\n";
        let p = plan_import(&Settings::default(), text, pc()).unwrap();
        assert_eq!(p.as_is.theme, ThemeColor::Blue);
        assert!(p.as_is.name_date);
        assert_eq!(p.as_is.receipt, Settings::default().receipt);
        let skip: Vec<_> = p.skipped.iter().map(|(k, w)| (k.as_str(), *w)).collect();
        assert!(skip.contains(&("look.sparkles", SkipWhy::Unknown)));
        assert!(skip.contains(&("weird.x", SkipWhy::Unknown)));
        assert!(skip.contains(&("compress.receipt", SkipWhy::BadValue)));
        assert!(skip.contains(&("compress.send_split_mb", SkipWhy::BadValue)));
        assert!(skip.contains(&("compress.level", SkipWhy::BadValue)));
        assert!(skip.contains(&("compress.fast", SkipWhy::BadValue)));
        assert!(!p.newer);
        // 숨은 글자는 지운다
        assert_eq!(clean_text("bl\u{202e}ue\u{7}"), "blue");
    }

    /// 막는 항목·암호·이 PC 값은 언제나 무시
    #[test]
    fn blocked_items_ignored() {
        let text = "hzset = 1\nlang = \"en\"\n[compress]\ndelete_source = true\noverwrite_without_asking = true\npassword = \"1234\"\n[extract]\nauto_open = true\nauto_run = true\nsafety_checks = false\n";
        let mut cur = Settings::default();
        cur.lang = "ko".into();
        let p = plan_import(&cur, text, pc()).unwrap();
        assert_eq!(p.blocked.len(), 5, "{:?}", p.blocked);
        assert!(p.skipped.iter().any(|(k, w)| k == "compress.password" && *w == SkipWhy::Password));
        assert!(p.skipped.iter().any(|(k, w)| k == "lang" && *w == SkipWhy::Local));
        assert_eq!(p.as_is.lang, "ko");
        assert_eq!(p.as_is, cur);
        assert!(p.changes.is_empty());
    }

    /// 형식 번호가 이 버전보다 높으면 멈춤
    #[test]
    fn newer_format_stops() {
        let e = plan_import(&Settings::default(), "hzset = 2\n[look]\ntheme = \"blue\"\n", pc()).unwrap_err();
        assert_eq!(e, ReadError::TooNew { format: 2 });
        // 같은 형식이지만 새 빌드가 만든 파일은 읽되 표시
        let p = plan_import(&Settings::default(), "hzset = 1\nmade_build = 999999\n[look]\ntheme = \"blue\"\n", pc()).unwrap();
        assert!(p.newer);
    }

    /// 옛 JSON 형식과 새 형식 모두 읽음 (옛 언어는 이 PC 값 그대로)
    #[test]
    fn old_and_new_formats() {
        let mut s = Settings::default();
        s.theme = ThemeColor::Green;
        s.receipt = 1;
        s.name_date = true;
        s.lang = "en".into();
        let json = s.export_json();
        let p = plan_import(&Settings::default(), &json, pc()).unwrap();
        assert!(p.old_json);
        assert_eq!(p.as_is.theme, ThemeColor::Green);
        assert_eq!(p.as_is.receipt, 1);
        assert!(p.as_is.name_date);
        assert_eq!(p.as_is.lang, Settings::default().lang);
        assert!(p.skipped.iter().any(|(k, w)| k == "lang" && *w == SkipWhy::Local));
        let p2 = plan_import(&Settings::default(), &export(&s), pc()).unwrap();
        assert!(!p2.old_json);
        assert_eq!(p2.as_is.theme, ThemeColor::Green);
        assert!(p2.skipped.is_empty());
    }

    /// 메모리 맞추기: 이 PC 에 무거운 코어 수는 주의 표시, 안전 적용은 맞는 수로
    #[test]
    fn heavy_threads_fitted() {
        let small = PcInfo { ram: 8 << 30, cores: 16 };
        let text = "hzset = 1\n[compress]\nlevel = \"max\"\nthreads = 64\nverify_after = false\n";
        let p = plan_import(&Settings::default(), text, small).unwrap();
        assert_eq!(p.as_is.threads, 16, "코어 수까지는 맞춤");
        let fit = fit_threads(Some(Level::Max), small);
        assert!((1..16).contains(&fit));
        assert_eq!(p.safe.threads, fit);
        assert!(p.safe.verify_after && !p.as_is.verify_after);
        assert!(p.has_warnings());
        assert!(p.changes.iter().any(|c| c.key == "compress.threads" && c.warn));
        assert!(p.changes.iter().any(|c| c.key == "compress.verify_after" && c.warn));
        // 자리만 있는 약한 암호 방식은 빨간 표시, 바꾸지 않음
        let p = plan_import(&Settings::default(), "hzset = 1\nmode = \"expert\"\n[compress]\nzip_encryption = \"zipcrypto\"\n", pc()).unwrap();
        assert_eq!(p.reserved_warn, vec!["compress.zip_encryption".to_string()]);
        assert_eq!(p.as_is.mode, UiMode::Expert, "3zj: 전문가 모드도 가져옴");
        assert_eq!(p.as_is, Settings { mode: UiMode::Expert, ..Settings::default() });
    }

    /// 모드 칸이 실제로 이어짐 — 내보낸 모드가 그대로 돌아오고, 쉬운·일반만 가져옴
    #[test]
    fn mode_slot_round_trip() {
        let easy = Settings { mode: UiMode::Easy, ..Settings::default() };
        let text = export(&easy);
        assert!(text.contains("mode = \"easy\""));
        let p = plan_import(&Settings::default(), &text, pc()).unwrap();
        assert_eq!(p.as_is.mode, UiMode::Easy);
        assert!(p.changes.iter().any(|c| c.key == "mode"));
        // 같은 모드면 바뀌는 것 없음, 이상한 값은 건너뜀
        assert!(plan_import(&easy, &text, pc()).unwrap().changes.is_empty());
        let p = plan_import(&easy, "hzset = 1\nmode = \"normal\"\n", pc()).unwrap();
        assert_eq!(p.as_is.mode, UiMode::Normal);
        let p = plan_import(&Settings::default(), "hzset = 1\nmode = \"beginner\"\n", pc()).unwrap();
        assert!(p.skipped.iter().any(|(k, w)| k == "mode" && *w == SkipWhy::BadValue));
        assert_eq!(p.as_is.mode, UiMode::Normal);
    }

    /// 건너뛴·막은 항목은 화면용 이름, 모르는 항목만 파일 속 이름
    #[test]
    fn item_names_for_screen() {
        // 다른 시험이 언어를 바꿀 수 있어 글자 대신 「내부 이름이 아님」만 봄
        for k in ["compress.delete_source", "compress.overwrite_without_asking", "extract.safety_checks", "extract.auto_open", "extract.auto_run", "lang", "compress.password", "mode", "fast_compress", "paths"] {
            assert_ne!(item_name(k), k, "{k}");
            assert!(!item_name(k).contains('_') && !item_name(k).contains('.'), "{k}");
        }
        assert_eq!(item_name("weird.sparkles"), "weird.sparkles");
    }

    #[test]
    fn reset_keeps_this_pc_values() {
        let mut s = Settings::default();
        s.lang = "ja".into();
        s.first_run_done = true;
        s.theme = ThemeColor::Blue;
        s.receipt = 3;
        let t = reset_target(&s);
        assert_eq!(t.lang, "ja");
        assert!(t.first_run_done);
        assert_eq!(t.theme, Settings::default().theme);
        assert_eq!(reset_changes(&s).len(), 2);
    }

    /// 옛 .hzset 의 zip_method=zstd 는 그대로 들어오고, 일반 모드에서 다음 창에 쓸 값은 Deflate
    #[test]
    fn import_keeps_zstd_key_for_expert_but_normal_uses_deflate() {
        let text = "hzset = 1\nmode = \"normal\"\n[compress]\nzip_method = \"zstd\"\nlevel = \"max\"\n";
        let p = plan_import(&Settings::default(), text, pc()).unwrap();
        assert!(p.blocked.is_empty() && p.skipped.iter().all(|(k, _)| k != "compress.zip_method"), "{:?}", p.skipped);
        assert_eq!(p.as_is.zip_method, Some(Method::Zstd));
        assert_eq!(p.as_is.mode, UiMode::Normal);
        assert_eq!(p.as_is.zip_method_in_use(), Method::Deflate);
        let text = "hzset = 1\nmode = \"expert\"\n[compress]\nzip_method = \"zstd\"\n";
        let p = plan_import(&Settings::default(), text, pc()).unwrap();
        assert_eq!(p.as_is.zip_method, Some(Method::Zstd));
        assert_eq!(p.as_is.zip_method_in_use(), Method::Zstd);
        let s = Settings { mode: UiMode::Expert, zip_method: Some(Method::Zstd), ..Settings::default() };
        let back = plan_import(&Settings::default(), &export(&s), pc()).unwrap();
        assert_eq!(back.as_is.zip_method, Some(Method::Zstd));
        assert_eq!(back.as_is.zip_method_in_use(), Method::Zstd);
    }
}

#[cfg(test)]
mod save_folder_tests {
    use super::*;
    use crate::savedest::{Folder, SaveDefault};

    /// 3zo: 저장 위치 즐겨찾기는 .hzset 으로 나가고 들어옴 (경로·이름만). 이 PC 에 없는 폴더는 빨간 표시
    #[test]
    fn save_folders_export_import() {
        let here = std::env::temp_dir();
        let gone = PathBuf::from(if cfg!(windows) { r"Q:\없는\회사 보관" } else { "/없는/회사 보관" });
        let mut s = Settings::default();
        s.save_folders = vec![Folder { name: "임시".into(), path: here.clone() }, Folder { name: "회사 | 보관".into(), path: gone.clone() }];
        s.save_default = SaveDefault::Folder(gone.clone());
        let text = export(&s);
        assert!(text.contains("[save]") && text.contains("folders = ["));
        let plan = plan_import(&Settings::default(), &text, PcInfo { ram: 16 << 30, cores: 8 }).unwrap();
        assert_eq!(plan.as_is.save_folders, s.save_folders);
        assert_eq!(plan.as_is.save_default, s.save_default);
        let c = plan.changes.iter().find(|c| c.key == "save.folders").unwrap();
        assert!(c.warn, "이 PC 에 없는 폴더");
        // 기본값이 목록에 없는 폴더면 매번 묻기
        let t2 = "hzset = 1\n[save]\nfolders = []\ndefault = \"folder:/x\"\n";
        assert_eq!(plan_import(&Settings::default(), t2, PcInfo { ram: 16 << 30, cores: 8 }).unwrap().as_is.save_default, SaveDefault::Ask);
        // 30개까지 받고, 31개부터는 그 항목만 건너뜀
        let many: Vec<String> = (0..30).map(|i| format!("\"/d/{i}|n{i}\"")).collect();
        let t3 = format!("hzset = 1\n[save]\nfolders = [{}]\n", many.join(", "));
        let p3 = plan_import(&Settings::default(), &t3, PcInfo { ram: 16 << 30, cores: 8 }).unwrap();
        assert_eq!(p3.as_is.save_folders.len(), 30);
        let too: Vec<String> = (0..31).map(|i| format!("\"/d/{i}|n{i}\"")).collect();
        let t4 = format!("hzset = 1\n[save]\nfolders = [{}]\n", too.join(", "));
        let p4 = plan_import(&Settings::default(), &t4, PcInfo { ram: 16 << 30, cores: 8 }).unwrap();
        assert!(p4.as_is.save_folders.is_empty() && p4.skipped.iter().any(|(k, w)| k == "save.folders" && *w == SkipWhy::BadValue));
    }

    #[test]
    fn open_with_export_import() {
        let mut s = Settings::default();
        crate::openwith::set(&mut s.open_with, "pdf", PathBuf::from(r"C:\Apps\reader.exe"));
        s.open_with_last = PathBuf::from(r"C:\Apps\reader.exe");
        let text = export(&s);
        assert!(text.contains("[open]") && text.contains("overrides = [") && text.contains("last = "), "{text}");
        let plan = plan_import(&Settings::default(), &text, PcInfo { ram: 16 << 30, cores: 8 }).unwrap();
        assert_eq!(plan.as_is.open_with, s.open_with);
        assert_eq!(plan.as_is.open_with_last, s.open_with_last);
        let bad = "hzset = 1\n[open]\noverrides = [\"not-a-pair\"]\n";
        let p2 = plan_import(&Settings::default(), bad, PcInfo { ram: 16 << 30, cores: 8 }).unwrap();
        assert!(p2.as_is.open_with.is_empty() && p2.skipped.iter().any(|(k, w)| k == "open.overrides" && *w == SkipWhy::BadValue));
    }

    /// 3zo: 내보내기에서 즐겨찾기 빼기·예약 넣기, 가져오면 예약은 꺼진 채로
    #[test]
    fn export_with_bookmarks_and_schedules() {
        let mut s = Settings::default();
        s.save_folders = vec![Folder { name: "a".into(), path: PathBuf::from("/a") }];
        let mut sc = crate::schedule::Schedule::new(4, PathBuf::from("/a"), PathBuf::from("/b"), 0);
        sc.name = "밤 \"백업\" | 2".into();
        sc.prefix = "회사|문서".into();
        let t = export_with(&s, false, std::slice::from_ref(&sc));
        assert!(!t.contains("folders = [\"/a|"), "즐겨찾기 뺌");
        let back = schedules_in(&t);
        assert_eq!(back.len(), 1);
        assert_eq!((back[0].id, back[0].enabled, back[0].src.clone(), back[0].name.clone(), back[0].prefix.clone()), (0, false, PathBuf::from("/a"), sc.name.replace('|', "¦"), "회사¦문서".into()));
        let plan = plan_import(&Settings::default(), &t, PcInfo { ram: 16 << 30, cores: 8 }).unwrap();
        assert!(plan.skipped.iter().all(|(k, _)| !k.starts_with("schedules")), "예약은 설정 건너뜀 목록에 안 나옴");
        assert!(export_with(&s, true, &[]).contains("folders = [\"/a|") && schedules_in(&export(&s)).is_empty());
    }

    #[test]
    fn lock_travels_in_hzset_without_password() {
        let l = crate::lock::Lock::create("pw-1234", "pw-1234", false, vec![crate::lock::Scope::Bookmarks], crate::lock::Params { m_kib: 8192, t: 1, p: 1 }).unwrap();
        let mut t = export_with(&Settings::default(), true, &[]);
        t.push_str(&lock_section(&l));
        assert!(!t.contains("pw-1234"));
        let back = lock_in(&t).expect("lock in file");
        assert_eq!(back, l);
        assert!(back.verify("pw-1234"));
        let plan = plan_import(&Settings::default(), &t, PcInfo { ram: 8 << 30, cores: 8 }).unwrap();
        assert!(plan.changes.is_empty(), "잠금 줄은 설정 변경으로 보이지 않음");
        assert!(lock_in(&export_with(&Settings::default(), true, &[])).is_none());
    }
}
