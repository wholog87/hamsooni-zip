//! ZIP 항목 이름 인코딩.
//!

//! 읽기: Info-ZIP Unicode Path(0x7075)가 있으면 그걸 쓰고, 그다음 UTF-8 플래그(general purpose bit 11)
//! 플래그가 없어도 유효한 UTF-8이면 UTF-8, 아니면 CP949(windows-949 / encoding_rs::EUC_KR).
//! 쓰기: 기본은 UTF-8(비 ASCII 이면 플래그는 zip 크레이트가 설정). `legacy`(한글 이름 호환)면 CP949·플래그 없음
//! 넣을 수 없는 문자가 있으면 UTF-8로 되돌린다.
use zip::ExtraField;

/// Language encoding flag (EFS), general purpose bit 11.
pub const GPBF_UTF8: u16 = 1 << 11;

/// ZIP 에 이름을 기록한 글자 방식. Auto 는 UTF-8 우선, 나머지는 한국어(CP949).
/// 서유럽어는 두 가지: ZIP 표준·DOS·윈도우 탐색기(미국)가 쓰는 CP437 과, 일부 윈도우 프로그램이 쓰는 CP1252.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NameEncoding {
    #[default]
    Auto,
    Korean,
    Japanese,
    Chinese,
    Traditional,
    Western,
    WesternWin,
    Cyrillic,
    CyrillicWin,
    Utf8,
    Greek,
    GreekWin,
    Turkish,
    TurkishWin,
    Arabic,
    ArabicWin,
    Hebrew,
    HebrewWin,
    Thai,
    Vietnamese,
}
impl NameEncoding {
    /// 메뉴 첫 줄들 (예전과 같은 차례)
    pub const ALL: [Self; 10] = [Self::Auto, Self::Korean, Self::Japanese, Self::Chinese, Self::Traditional, Self::Western, Self::WesternWin, Self::Cyrillic, Self::CyrillicWin, Self::Utf8];
    /// 메뉴 '다른 나라 글자' 안: 그리스·터키·아랍·히브리·태국·베트남
    pub const MORE: [Self; 10] = [Self::Greek, Self::GreekWin, Self::Turkish, Self::TurkishWin, Self::Arabic, Self::ArabicWin, Self::Hebrew, Self::HebrewWin, Self::Thai, Self::Vietnamese];
    /// 한 바이트 글자 후보 (자동 고르기 차례)
    const SINGLE: [Self; 12] = [Self::Cyrillic, Self::CyrillicWin, Self::Greek, Self::GreekWin, Self::Turkish, Self::TurkishWin, Self::Arabic, Self::ArabicWin, Self::Hebrew, Self::HebrewWin, Self::Thai, Self::Vietnamese];
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "자동",
            Self::Korean => "한국어",
            Self::Japanese => "일본어",
            Self::Chinese => "중국어 (간체)",
            Self::Traditional => "중국어 (번체)",
            Self::Western => "서유럽어 (옛 DOS 방식)",
            Self::WesternWin => "서유럽어 (윈도우 방식)",
            Self::Cyrillic => "키릴 문자 (옛 DOS 방식)",
            Self::CyrillicWin => "키릴 문자 (윈도우 방식)",
            Self::Utf8 => "UTF-8",
            Self::Greek => "그리스어 (옛 DOS 방식)",
            Self::GreekWin => "그리스어 (윈도우 방식)",
            Self::Turkish => "터키어 (옛 DOS 방식)",
            Self::TurkishWin => "터키어 (윈도우 방식)",
            Self::Arabic => "아랍어 (옛 DOS 방식)",
            Self::ArabicWin => "아랍어 (윈도우 방식)",
            Self::Hebrew => "히브리어 (옛 DOS 방식)",
            Self::HebrewWin => "히브리어 (윈도우 방식)",
            Self::Thai => "태국어",
            Self::Vietnamese => "베트남어",
        }
    }
    /// 명령줄 `--names` 값
    pub fn from_key(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "ko" | "cp949" | "euc-kr" => Self::Korean,
            "ja" | "sjis" | "shift-jis" | "shift_jis" | "cp932" => Self::Japanese,
            "zh" | "gbk" | "gb2312" | "gb18030" | "cp936" => Self::Chinese,
            "zh-hant" | "big5" | "cp950" => Self::Traditional,
            "western" | "cp437" | "dos" | "ibm437" => Self::Western,
            "western-win" | "cp1252" | "latin1" | "windows-1252" => Self::WesternWin,
            "ru" | "cyrillic" | "cp866" | "ibm866" | "oem866" => Self::Cyrillic,
            "ru-win" | "cyrillic-win" | "cp1251" | "windows-1251" => Self::CyrillicWin,
            "utf8" | "utf-8" => Self::Utf8,
            "el" | "greek" | "cp737" => Self::Greek,
            "el-win" | "greek-win" | "cp1253" | "windows-1253" => Self::GreekWin,
            "tr" | "turkish" | "cp857" => Self::Turkish,
            "tr-win" | "turkish-win" | "cp1254" | "windows-1254" => Self::TurkishWin,
            "ar" | "arabic" | "cp720" => Self::Arabic,
            "ar-win" | "arabic-win" | "cp1256" | "windows-1256" => Self::ArabicWin,
            "he" | "hebrew" | "cp862" => Self::Hebrew,
            "he-win" | "hebrew-win" | "cp1255" | "windows-1255" => Self::HebrewWin,
            "th" | "thai" | "cp874" | "windows-874" | "tis-620" => Self::Thai,
            "vi" | "vietnamese" | "cp1258" | "windows-1258" => Self::Vietnamese,
            _ => return None,
        })
    }
    /// 윈도우 OEM 코드 페이지 → 이름 글자 (ZIP 의 옛 이름은 OEM 코드 페이지로 적힘)
    pub fn from_codepage(cp: u32) -> Self {
        match cp {
            949 | 51949 => Self::Korean,
            932 => Self::Japanese,
            936 | 54936 => Self::Chinese,
            950 => Self::Traditional,
            437 | 850 => Self::Western,
            1252 => Self::WesternWin,
            866 => Self::Cyrillic,
            1251 => Self::CyrillicWin,
            737 => Self::Greek,
            1253 => Self::GreekWin,
            857 => Self::Turkish,
            1254 => Self::TurkishWin,
            720 => Self::Arabic,
            1256 => Self::ArabicWin,
            862 => Self::Hebrew,
            1255 => Self::HebrewWin,
            874 => Self::Thai,
            1258 => Self::Vietnamese,
            _ => Self::Western,
        }
    }

    /// 미리보기 화면에 쓰는 짧은 글자 이름
    pub fn preview_label(self) -> &'static str {
        match self {
            Self::Utf8 | Self::Auto => "UTF-8",
            Self::Korean => "CP949",
            Self::Japanese => "Shift_JIS",
            Self::Chinese => "GBK",
            Self::Traditional => "Big5",
            Self::Western => "CP437",
            Self::WesternWin => "Windows-1252",
            Self::Cyrillic => "CP866",
            Self::CyrillicWin => "Windows-1251",
            Self::Greek => "CP737",
            Self::GreekWin => "Windows-1253",
            Self::Turkish => "CP857",
            Self::TurkishWin => "Windows-1254",
            Self::Arabic => "CP720",
            Self::ArabicWin => "Windows-1256",
            Self::Hebrew => "CP862",
            Self::HebrewWin => "Windows-1255",
            Self::Thai => "Windows-874",
            Self::Vietnamese => "Windows-1258",
        }
    }

    /// '자동'이 실제로 고른 것을 보여 줄 때 ("자동 (일본어)")
    pub fn auto_label(resolved: Self) -> String {
        Self::auto_label_with(resolved, |s| crate::i18n::tr(s).to_string())
    }

    fn auto_label_with(resolved: Self, tr: impl Fn(&'static str) -> String) -> String {
        let r = if resolved == Self::Auto { Self::Korean } else { resolved };
        if r == Self::Korean {
            return tr("자동 (한국어)");
        }
        format!("{} ({})", tr("자동"), tr(r.label()))
    }

    /// 한 바이트 표: encoding_rs 에 없는 옛 DOS 표는 직접, 나머지는 encoding_rs
    fn single_byte(self) -> Option<Result<&'static [char; 128], &'static encoding_rs::Encoding>> {
        Some(match self {
            Self::Western => Ok(&CP437_HIGH),
            Self::Greek => Ok(&CP737_HIGH),
            Self::Turkish => Ok(&CP857_HIGH),
            Self::Arabic => Ok(&CP720_HIGH),
            Self::Hebrew => Ok(&CP862_HIGH),
            Self::WesternWin => Err(encoding_rs::WINDOWS_1252),
            Self::Cyrillic => Err(encoding_rs::IBM866),
            Self::CyrillicWin => Err(encoding_rs::WINDOWS_1251),
            Self::GreekWin => Err(encoding_rs::WINDOWS_1253),
            Self::TurkishWin => Err(encoding_rs::WINDOWS_1254),
            Self::ArabicWin => Err(encoding_rs::WINDOWS_1256),
            Self::HebrewWin => Err(encoding_rs::WINDOWS_1255),
            Self::Thai => Err(encoding_rs::WINDOWS_874),
            Self::Vietnamese => Err(encoding_rs::WINDOWS_1258),
            _ => return None,
        })
    }

    /// 바꿀 수 없는 바이트가 있으면 None
    fn decode_strict(self, raw: &[u8]) -> Option<String> {
        match self.single_byte()? {
            Ok(t) => raw.iter().map(|&b| if b < 0x80 { Some(b as char) } else { Some(t[(b - 0x80) as usize]).filter(|&c| c != '\u{fffd}') }).collect(),
            Err(e) => e.decode_without_bom_handling_and_without_replacement(raw).map(|c| c.into_owned()),
        }
    }

    /// 이 글자로 바이트를 글 줄로
    pub fn decode(self, raw: &[u8]) -> String {
        if let Some(Ok(t)) = self.single_byte() {
            return raw.iter().map(|&b| if b < 0x80 { b as char } else { t[(b - 0x80) as usize] }).collect();
        }
        let codec = match self {
            Self::Japanese => encoding_rs::SHIFT_JIS,
            Self::Chinese => encoding_rs::GBK,
            Self::Traditional => encoding_rs::BIG5,
            Self::Utf8 => encoding_rs::UTF_8,
            Self::Korean | Self::Auto => encoding_rs::EUC_KR,
            o => match o.single_byte() {
                Some(Err(e)) => e,
                _ => encoding_rs::EUC_KR,
            },
        };
        codec.decode(raw).0.into_owned()
    }
}

/// 이 PC 의 OEM 코드 페이지에 맞는 기본 이름 글자 (윈도우가 아니면 한국어). ZIP 옛 이름은 보통 OEM.
pub fn system_default() -> NameEncoding {
    #[cfg(windows)]
    {
        // SAFETY: 인자 없는 읽기 전용 호출
        let cp = unsafe { windows_sys::Win32::Globalization::GetOEMCP() };
        NameEncoding::from_codepage(cp)
    }
    #[cfg(not(windows))]
    {
        NameEncoding::Korean
    }
}

/// 이 PC 의 ANSI(ACP) 코드 페이지. 일부 프로그램은 옛 ZIP 이름을 OEM 이 아니라 이것으로 적음.
pub fn system_ansi() -> NameEncoding {
    #[cfg(windows)]
    {
        // SAFETY: 인자 없는 읽기 전용 호출
        let cp = unsafe { windows_sys::Win32::Globalization::GetACP() };
        NameEncoding::from_codepage(cp)
    }
    #[cfg(not(windows))]
    {
        NameEncoding::Korean
    }
}

/// 옛 방식(UTF-8 표시 없는) 이름 바이트들을 이 글자로 풀었을 때 얼마나 그럴듯한지 (0~1). 풀 수 없는 바이트가 있으면 None.
pub fn plausibility(enc: NameEncoding, raws: &[&[u8]]) -> Option<f32> {
    if enc.single_byte().is_some() && enc != NameEncoding::Western && enc != NameEncoding::WesternWin {
        return single_byte_score(enc, raws);
    }
    let (mut good, mut total) = (0f32, 0usize);
    for raw in raws {
        match enc {
            NameEncoding::Korean | NameEncoding::Chinese | NameEncoding::Traditional => {
                let codec = match enc {
                    NameEncoding::Korean => encoding_rs::EUC_KR,
                    NameEncoding::Chinese => encoding_rs::GBK,
                    _ => encoding_rs::BIG5,
                };
                codec.decode_without_bom_handling_and_without_replacement(raw)?;
                // 두 바이트 글자의 자리: 그 나라에서 흔히 쓰는 글자 영역이면 good
                let mut i = 0;
                while i < raw.len() {
                    let b = raw[i];
                    if b < 0x80 {
                        i += 1;
                        continue;
                    }
                    let t = raw.get(i + 1).copied().unwrap_or(0);
                    total += 1;
                    let ok = match enc {
                        // KS X 1001 한글 영역 (B0~C8) 과 기호 (A1~AC), 뒤 바이트 A1~FE
                        NameEncoding::Korean => ((0xB0..=0xC8).contains(&b) && (0xA1..=0xFE).contains(&t) || (0xA1..=0xAC).contains(&b) && (0xA1..=0xFE).contains(&t)) as u8 as f32,
                        // GB2312 1급 한자 (B0~D7) 와 기호 (A1~A9). 2급 한자(D8~F7)는 드물어 반만 (그리스·아랍 글자가 2급 한자로 풀리는 것 구분)
                        NameEncoding::Chinese if !(0xA1..=0xFE).contains(&t) => 0.0,
                        NameEncoding::Chinese if (0xB0..=0xD7).contains(&b) || (0xA1..=0xA9).contains(&b) => 1.0,
                        NameEncoding::Chinese if (0xD8..=0xF7).contains(&b) => 0.4,
                        NameEncoding::Chinese => 0.0,
                        // Big5 상용자 (A4~C6), 기호 (A1~A3)
                        _ => ((0xA1..=0xC6).contains(&b) && ((0x40..=0x7E).contains(&t) || (0xA1..=0xFE).contains(&t))) as u8 as f32,
                    };
                    good += ok;
                    i += 2;
                }
            }
            NameEncoding::Japanese => {
                let s = encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(raw)?;
                for c in s.chars().filter(|c| !c.is_ascii()) {
                    total += 1;
                    // 히라가나·가타카나·1수준 한자·전각 기호는 good, 2수준 한자(앞 바이트 99 이상)는 드물어 반만, 반각 가타카나는 파일 이름에 드묾
                    good += match c as u32 {
                        0x3000..=0x30FF | 0xFF01..=0xFF5E => 1.0,
                        0x4E00..=0x9FFF if encoding_rs::SHIFT_JIS.encode(&c.to_string()).0.first().is_some_and(|&b| b < 0x99) => 1.0,
                        0x4E00..=0x9FFF => 0.4,
                        _ => 0.0,
                    };
                }
            }
            _ => return Some(0.1),
        }
    }
    Some(if total == 0 { 1.0 } else { good / total as f32 })
}

/// '자동': 이 PC 의 코드 페이지를 먼저, 그 글자로 풀리지 않거나 어색하면 다른 후보 중 가장 그럴듯한 것을.
/// 모두 어색하면 서유럽(CP437). 한국어 PC 에서 한국어 이름은 언제나 CP949.
pub fn resolve_auto(raws: &[&[u8]], sys: NameEncoding) -> NameEncoding {
    const OK: f32 = 0.6;
    let sys = if sys == NameEncoding::Auto { NameEncoding::Korean } else { sys };
    if raws.is_empty() {
        return sys;
    }
    let mut best: Option<(f32, NameEncoding)> = None;
    for c in [NameEncoding::Korean, NameEncoding::Japanese, NameEncoding::Chinese, NameEncoding::Traditional] {
        if let Some(s) = plausibility(c, raws).filter(|s| *s >= OK) {
            if best.is_none_or(|(b, _)| s > b + 0.05) {
                best = Some((s, c));
            }
        }
    }
    // 한 바이트 글자가 아주 그럴듯하고 동아시아 글자보다 훨씬 나으면 그쪽 (태국어 이름이 CP949 로도 풀리는 경우)
    let single = best_single_byte_scored(raws, sys);
    let cjk = [sys].into_iter().filter(|s| matches!(s, NameEncoding::Korean | NameEncoding::Japanese | NameEncoding::Chinese | NameEncoding::Traditional)).filter_map(|s| plausibility(s, raws)).fold(best.map_or(0.0, |(b, _)| b), f32::max);
    if let Some((_, c)) = single.filter(|(s, _)| *s >= 0.8 && *s > cjk + 0.15) {
        return c;
    }
    // PC 글자가 그럴듯하고, 다른 후보가 훨씬(0.25 이상) 더 그럴듯하지 않으면 PC 글자 그대로
    if sys != NameEncoding::Western {
        if let Some(s) = plausibility(sys, raws).filter(|s| *s >= OK) {
            if best.is_none_or(|(b, _)| b < s + 0.25) {
                return sys;
            }
        }
    }
    if let Some((_, c)) = best {
        return c;
    }
    // CJK 가 아니면 한 바이트 글자(키릴·그리스·터키·아랍·히브리·태국·베트남)를 헤아리고, 아니면 서유럽 CP437
    single.map(|(_, c)| c).unwrap_or(NameEncoding::Western)
}

/// 한 바이트 후보 중 가장 그럴듯한 것과 그 점수 (이 PC 글자는 비슷하면 먼저)
fn best_single_byte_scored(raws: &[&[u8]], sys: NameEncoding) -> Option<(f32, NameEncoding)> {
    const OK: f32 = 0.6;
    let mut cands = vec![sys, system_ansi()];
    cands.extend(NameEncoding::SINGLE);
    let mut best: Option<(f32, NameEncoding)> = None;
    for c in cands {
        if !NameEncoding::SINGLE.contains(&c) {
            continue;
        }
        if let Some(s) = plausibility(c, raws).filter(|s| *s >= OK) {
            let bonus = if c == sys { 0.25 } else { 0.0 };
            if best.is_none_or(|(b, _)| s + bonus > b + 0.02) {
                best = Some((s + bonus, c));
            }
        }
    }
    best.map(|(s, c)| (if c == sys { s - 0.25 } else { s }, c))
}

/// 한 바이트 글자의 글자 모양: 그 글자 영역, 흔한 글자, (라틴 글자면) 꼭 보여야 하는 글자
struct Script {
    in_script: fn(char) -> bool,
    common: &'static str,
    latin: bool,
    distinct: &'static str,
}

fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x0591..=0x05C7 | 0x064B..=0x065F | 0x0670 | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E)
}

fn script_of(enc: NameEncoding) -> Script {
    use NameEncoding::*;
    match enc {
        Greek | GreekWin => Script { in_script: |c| matches!(c as u32, 0x0370..=0x03FF), common: "αοιετσνηυρπκμλςάέίόύήώΑΟΙΕΤΣΝΗΥΡΠΚΜΛΆΈΊΌΎΉΏ", latin: false, distinct: "" },
        Turkish | TurkishWin => Script { in_script: |c| "çÇğĞıİöÖşŞüÜâÂîÎûÛ".contains(c), common: "çÇğĞıİöÖşŞüÜ", latin: true, distinct: "ğĞıİşŞ" },
        Arabic | ArabicWin => Script {
            in_script: |c| matches!(c as u32, 0x0600..=0x06FF) || is_mark(c),
            common: "ءآأؤإئابةتثجحخدذرزسشصضطظعغفقكلمنهوىيپچژکگی",
            latin: false,
            distinct: "",
        },
        Hebrew | HebrewWin => Script { in_script: |c| matches!(c as u32, 0x05D0..=0x05EA) || is_mark(c), common: "אבגדהוזחטיכלמנסעפצקרשתךםןףץ", latin: false, distinct: "" },
        Thai => Script { in_script: |c| matches!(c as u32, 0x0E01..=0x0E5B), common: "", latin: false, distinct: "" },
        Vietnamese => Script {
            in_script: |c| is_mark(c) || "àáâãèéêìíòóôõùúýăđĩũơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹÀÁÂÃÈÉÊÌÍÒÓÔÕÙÚÝĂĐĨŨƠƯ".contains(c),
            common: "ăâđêôơưĂÂĐÊÔƠƯ\u{300}\u{301}\u{303}\u{309}\u{323}",
            latin: true,
            distinct: "ăĂđĐơƠưƯ\u{300}\u{301}\u{303}\u{309}\u{323}",
        },
        _ => Script { in_script: |c| matches!(c as u32, 0x0400..=0x052F), common: "оеаинтсрвлкмдпуяыьОЕАИНТСРВЛКМДПУЯ", latin: false, distinct: "" },
    }
}

/// 한 바이트 글자로 풀었을 때 그럴듯한 정도 (0~1): 그 나라 글자 비율과 흔한 글자 비율의 평균.
/// 한 낱말 안에 라틴 글자와 섞이거나(라틴이 아닌 글자), 글자 규칙(낱말 끝 글자·태국 모음 자리·그리스 강세·소문자 뒤 대문자)을 어기면 어색한 글자로 센다.
fn single_byte_score(enc: NameEncoding, raws: &[&[u8]]) -> Option<f32> {
    let sc = script_of(enc);
    let (mut high, mut good, mut common, mut distinct) = (0usize, 0usize, 0usize, false);
    for raw in raws {
        let text = enc.decode_strict(raw)?;
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || is_mark(chars[i])) {
                i += 1;
            }
            if i == start {
                high += !chars[i].is_ascii() as usize;
                i += 1;
                continue;
            }
            let word = &chars[start..i];
            let mixed = !sc.latin && word.iter().any(|c| c.is_ascii_alphabetic());
            let thai_consonant = |c: char| ('\u{E01}'..='\u{E2E}').contains(&c);
            let has_consonant = word.iter().any(|&c| thai_consonant(c));
            let mut tonos = 0;
            for (j, &c) in word.iter().enumerate() {
                if c.is_ascii() {
                    continue;
                }
                high += 1;
                let next = word.get(j + 1).copied();
                let rule = match c {
                    'ς' => next.is_none_or(|n| !n.is_alphabetic()),
                    'ך' | 'ם' | 'ן' | 'ף' | 'ץ' => next.is_none_or(|n| !('\u{5D0}'..='\u{5EA}').contains(&n)),
                    '\u{E40}'..='\u{E44}' => next.is_some_and(thai_consonant),
                    // 태국 윗·아랫 모음과 성조는 자음(이나 다른 부호) 바로 뒤에만
                    '\u{E31}' | '\u{E34}'..='\u{E3A}' | '\u{E47}'..='\u{E4E}' => j > 0 && (thai_consonant(word[j - 1]) || is_mark(word[j - 1])),
                    // 그리스어 낱말에는 강세 모음이 하나뿐
                    'ά' | 'έ' | 'ή' | 'ί' | 'ό' | 'ύ' | 'ώ' | 'Ά' | 'Έ' | 'Ή' | 'Ί' | 'Ό' | 'Ύ' | 'Ώ' | 'ΐ' | 'ΰ' => {
                        tonos += 1;
                        tonos == 1
                    }
                    _ => true,
                };
                // 낱말 안에서 소문자 뒤 대문자는 어색함
                let case_ok = sc.latin || !(c.is_uppercase() && j > 0 && word[j - 1].is_lowercase());
                if !mixed && rule && case_ok && (sc.in_script)(c) {
                    good += 1;
                    // 태국어는 자음이 있는 낱말의 글자를 모두 흔한 글자로 (모음·성조만 있는 낱말은 아님)
                    common += if enc == NameEncoding::Thai { has_consonant as usize } else { sc.common.contains(c) as usize };
                    distinct |= sc.distinct.contains(c);
                }
            }
        }
    }
    if high == 0 {
        return Some(1.0);
    }
    if sc.latin && !distinct {
        return Some(0.0);
    }
    Some((good + common) as f32 / (2 * high) as f32)
}

/// CP737 (그리스어 옛 DOS) 0x80..=0xFF
const CP737_HIGH: [char; 128] = [
    '\u{391}', '\u{392}', '\u{393}', '\u{394}', '\u{395}', '\u{396}', '\u{397}', '\u{398}', '\u{399}', '\u{39a}', '\u{39b}', '\u{39c}', '\u{39d}', '\u{39e}', '\u{39f}', '\u{3a0}',
    '\u{3a1}', '\u{3a3}', '\u{3a4}', '\u{3a5}', '\u{3a6}', '\u{3a7}', '\u{3a8}', '\u{3a9}', '\u{3b1}', '\u{3b2}', '\u{3b3}', '\u{3b4}', '\u{3b5}', '\u{3b6}', '\u{3b7}', '\u{3b8}',
    '\u{3b9}', '\u{3ba}', '\u{3bb}', '\u{3bc}', '\u{3bd}', '\u{3be}', '\u{3bf}', '\u{3c0}', '\u{3c1}', '\u{3c3}', '\u{3c2}', '\u{3c4}', '\u{3c5}', '\u{3c6}', '\u{3c7}', '\u{3c8}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{2561}', '\u{2562}', '\u{2556}', '\u{2555}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255d}', '\u{255c}', '\u{255b}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252c}', '\u{251c}', '\u{2500}', '\u{253c}', '\u{255e}', '\u{255f}', '\u{255a}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256c}', '\u{2567}',
    '\u{2568}', '\u{2564}', '\u{2565}', '\u{2559}', '\u{2558}', '\u{2552}', '\u{2553}', '\u{256b}', '\u{256a}', '\u{2518}', '\u{250c}', '\u{2588}', '\u{2584}', '\u{258c}', '\u{2590}', '\u{2580}',
    '\u{3c9}', '\u{3ac}', '\u{3ad}', '\u{3ae}', '\u{3ca}', '\u{3af}', '\u{3cc}', '\u{3cd}', '\u{3cb}', '\u{3ce}', '\u{386}', '\u{388}', '\u{389}', '\u{38a}', '\u{38c}', '\u{38e}',
    '\u{38f}', '\u{b1}', '\u{2265}', '\u{2264}', '\u{3aa}', '\u{3ab}', '\u{f7}', '\u{2248}', '\u{b0}', '\u{2219}', '\u{b7}', '\u{221a}', '\u{207f}', '\u{b2}', '\u{25a0}', '\u{a0}',
];
/// CP857 (터키어 옛 DOS) 0x80..=0xFF
const CP857_HIGH: [char; 128] = [
    '\u{c7}', '\u{fc}', '\u{e9}', '\u{e2}', '\u{e4}', '\u{e0}', '\u{e5}', '\u{e7}', '\u{ea}', '\u{eb}', '\u{e8}', '\u{ef}', '\u{ee}', '\u{131}', '\u{c4}', '\u{c5}',
    '\u{c9}', '\u{e6}', '\u{c6}', '\u{f4}', '\u{f6}', '\u{f2}', '\u{fb}', '\u{f9}', '\u{130}', '\u{d6}', '\u{dc}', '\u{f8}', '\u{a3}', '\u{d8}', '\u{15e}', '\u{15f}',
    '\u{e1}', '\u{ed}', '\u{f3}', '\u{fa}', '\u{f1}', '\u{d1}', '\u{11e}', '\u{11f}', '\u{bf}', '\u{ae}', '\u{ac}', '\u{bd}', '\u{bc}', '\u{a1}', '\u{ab}', '\u{bb}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{c1}', '\u{c2}', '\u{c0}', '\u{a9}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255d}', '\u{a2}', '\u{a5}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252c}', '\u{251c}', '\u{2500}', '\u{253c}', '\u{e3}', '\u{c3}', '\u{255a}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256c}', '\u{a4}',
    '\u{ba}', '\u{aa}', '\u{ca}', '\u{cb}', '\u{c8}', '\u{fffd}', '\u{cd}', '\u{ce}', '\u{cf}', '\u{2518}', '\u{250c}', '\u{2588}', '\u{2584}', '\u{a6}', '\u{cc}', '\u{2580}',
    '\u{d3}', '\u{df}', '\u{d4}', '\u{d2}', '\u{f5}', '\u{d5}', '\u{b5}', '\u{fffd}', '\u{d7}', '\u{da}', '\u{db}', '\u{d9}', '\u{ec}', '\u{ff}', '\u{af}', '\u{b4}',
    '\u{ad}', '\u{b1}', '\u{fffd}', '\u{be}', '\u{b6}', '\u{a7}', '\u{f7}', '\u{b8}', '\u{b0}', '\u{a8}', '\u{b7}', '\u{b9}', '\u{b3}', '\u{b2}', '\u{25a0}', '\u{a0}',
];
/// CP720 (아랍어 옛 DOS) 0x80..=0xFF
const CP720_HIGH: [char; 128] = [
    '\u{fffd}', '\u{fffd}', '\u{e9}', '\u{e2}', '\u{fffd}', '\u{e0}', '\u{fffd}', '\u{e7}', '\u{ea}', '\u{eb}', '\u{e8}', '\u{ef}', '\u{ee}', '\u{fffd}', '\u{fffd}', '\u{fffd}',
    '\u{fffd}', '\u{651}', '\u{652}', '\u{f4}', '\u{a4}', '\u{640}', '\u{fb}', '\u{f9}', '\u{621}', '\u{622}', '\u{623}', '\u{624}', '\u{a3}', '\u{625}', '\u{626}', '\u{627}',
    '\u{628}', '\u{629}', '\u{62a}', '\u{62b}', '\u{62c}', '\u{62d}', '\u{62e}', '\u{62f}', '\u{630}', '\u{631}', '\u{632}', '\u{633}', '\u{634}', '\u{635}', '\u{ab}', '\u{bb}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{2561}', '\u{2562}', '\u{2556}', '\u{2555}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255d}', '\u{255c}', '\u{255b}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252c}', '\u{251c}', '\u{2500}', '\u{253c}', '\u{255e}', '\u{255f}', '\u{255a}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256c}', '\u{2567}',
    '\u{2568}', '\u{2564}', '\u{2565}', '\u{2559}', '\u{2558}', '\u{2552}', '\u{2553}', '\u{256b}', '\u{256a}', '\u{2518}', '\u{250c}', '\u{2588}', '\u{2584}', '\u{258c}', '\u{2590}', '\u{2580}',
    '\u{636}', '\u{637}', '\u{638}', '\u{639}', '\u{63a}', '\u{641}', '\u{b5}', '\u{642}', '\u{643}', '\u{644}', '\u{645}', '\u{646}', '\u{647}', '\u{648}', '\u{649}', '\u{64a}',
    '\u{2261}', '\u{64b}', '\u{64c}', '\u{64d}', '\u{64e}', '\u{64f}', '\u{650}', '\u{2248}', '\u{b0}', '\u{2219}', '\u{b7}', '\u{221a}', '\u{207f}', '\u{b2}', '\u{25a0}', '\u{a0}',
];
/// CP862 (히브리어 옛 DOS) 0x80..=0xFF
const CP862_HIGH: [char; 128] = [
    '\u{5d0}', '\u{5d1}', '\u{5d2}', '\u{5d3}', '\u{5d4}', '\u{5d5}', '\u{5d6}', '\u{5d7}', '\u{5d8}', '\u{5d9}', '\u{5da}', '\u{5db}', '\u{5dc}', '\u{5dd}', '\u{5de}', '\u{5df}',
    '\u{5e0}', '\u{5e1}', '\u{5e2}', '\u{5e3}', '\u{5e4}', '\u{5e5}', '\u{5e6}', '\u{5e7}', '\u{5e8}', '\u{5e9}', '\u{5ea}', '\u{a2}', '\u{a3}', '\u{a5}', '\u{20a7}', '\u{192}',
    '\u{e1}', '\u{ed}', '\u{f3}', '\u{fa}', '\u{f1}', '\u{d1}', '\u{aa}', '\u{ba}', '\u{bf}', '\u{2310}', '\u{ac}', '\u{bd}', '\u{bc}', '\u{a1}', '\u{ab}', '\u{bb}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{2561}', '\u{2562}', '\u{2556}', '\u{2555}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255d}', '\u{255c}', '\u{255b}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252c}', '\u{251c}', '\u{2500}', '\u{253c}', '\u{255e}', '\u{255f}', '\u{255a}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256c}', '\u{2567}',
    '\u{2568}', '\u{2564}', '\u{2565}', '\u{2559}', '\u{2558}', '\u{2552}', '\u{2553}', '\u{256b}', '\u{256a}', '\u{2518}', '\u{250c}', '\u{2588}', '\u{2584}', '\u{258c}', '\u{2590}', '\u{2580}',
    '\u{3b1}', '\u{df}', '\u{393}', '\u{3c0}', '\u{3a3}', '\u{3c3}', '\u{b5}', '\u{3c4}', '\u{3a6}', '\u{398}', '\u{3a9}', '\u{3b4}', '\u{221e}', '\u{3c6}', '\u{3b5}', '\u{2229}',
    '\u{2261}', '\u{b1}', '\u{2265}', '\u{2264}', '\u{2320}', '\u{2321}', '\u{f7}', '\u{2248}', '\u{b0}', '\u{2219}', '\u{b7}', '\u{221a}', '\u{207f}', '\u{b2}', '\u{25a0}', '\u{a0}',
];

/// CP437 (IBM PC / DOS) 0x80..=0xFF. encoding_rs 에 없어 표로 둔다 (0x00..0x7F 는 ASCII 그대로).
const CP437_HIGH: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å',
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ',
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»',
    '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
    '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧',
    '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
    'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩',
    '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

pub fn decode_cp437(raw: &[u8]) -> String {
    raw.iter().map(|&b| if b < 0x80 { b as char } else { CP437_HIGH[(b - 0x80) as usize] }).collect()
}

/// 한 ZIP 항목의 이름을 우리 규칙으로 풀어 UTF-8 String 을 돌려준다.
pub fn from_zip_entry_with<R: std::io::Read>(e: &zip::read::ZipFile<'_, R>, encoding: NameEncoding) -> String {
    let raw = e.name_raw();
    if let Some(s) = unicode_path_from_fields(e.extra_data_fields(), raw) {
        return s;
    }
    if let Some(extra) = e.extra_data() {
        if let Some(s) = unicode_path_from_extra(&extra, raw) {
            return s;
        }
    }
    decode_name(raw, e.flags().as_u16() & GPBF_UTF8 != 0, encoding)
}

/// 이름이 UTF-8 표시 없이 옛 방식 글자(한국어·일본어 등)로 적힌 항목인가 ('이름 글자' 고르기를 보여 줄지)
pub fn is_legacy_name<R: std::io::Read>(e: &zip::read::ZipFile<'_, R>) -> bool {
    let raw = e.name_raw();
    e.flags().as_u16() & GPBF_UTF8 == 0
        && std::str::from_utf8(raw).is_err()
        && unicode_path_from_fields(e.extra_data_fields(), raw).is_none()
        && e.extra_data().is_none_or(|x| unicode_path_from_extra(&x, raw).is_none())
}

/// `utf8_flag` 가 켜져 있거나 바이트가 유효한 UTF-8 이면 UTF-8, 아니면 CP949.
pub fn decode_legacy_name(raw: &[u8], utf8_flag: bool) -> String {
    decode_name(raw, utf8_flag, NameEncoding::Auto)
}

pub fn decode_name(raw: &[u8], utf8_flag: bool, encoding: NameEncoding) -> String {
    if utf8_flag {
        return String::from_utf8_lossy(raw).into_owned();
    }
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => encoding.decode(raw),
    }
}

/// `legacy` 이면 CP949 로 넣는다. 넣을 수 없는 문자가 있으면 UTF-8 로 되돌리고 `fallback=true`.
/// 두 번째 값은 "UTF-8 로 저장하니 플래그가 켜져야 한다"는 뜻이 아니라, 호환 옵션에서 폴백이 일어났는지다.
pub fn encode_zip_name(name: &str, legacy: bool) -> EncodedName {
    if !legacy {
        return EncodedName { bytes: name.as_bytes().to_vec(), fallback: false };
    }
    let (bytes, _, unmappable) = encoding_rs::EUC_KR.encode(name);
    if unmappable {
        EncodedName { bytes: name.as_bytes().to_vec(), fallback: true }
    } else {
        EncodedName { bytes: bytes.into_owned(), fallback: false }
    }
}

#[derive(Debug, Clone)]
pub struct EncodedName {
    pub bytes: Vec<u8>,
    /// 한글 이름 호환을 켰지만 CP949 로 넣지 못해 UTF-8 로 저장함
    pub fallback: bool,
}

fn unicode_path_from_fields<'a, I>(fields: I, raw: &[u8]) -> Option<String>
where
    I: Iterator<Item = &'a ExtraField>,
{
    for f in fields {
        if let ExtraField::UnicodePath(u) = f {
            if let Ok(bytes) = u.clone().unwrap_valid(raw) {
                if let Ok(s) = std::str::from_utf8(&bytes) {
                    return Some(s.to_string());
                }
            }
        }
    }
    None
}

/// 크레이트가 0x7075 를 해석하지 못한 경우를 위한 직접 파싱.
fn unicode_path_from_extra(extra: &[u8], raw: &[u8]) -> Option<String> {
    let mut i = 0;
    while i + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[i], extra[i + 1]]);
        let sz = u16::from_le_bytes([extra[i + 2], extra[i + 3]]) as usize;
        i += 4;
        if i + sz > extra.len() {
            break;
        }
        let data = &extra[i..i + sz];
        i += sz;
        if id != 0x7075 || data.len() < 5 {
            continue;
        }
        // version (1 byte) + crc32 (4) + utf-8 name
        let crc = u32::from_le_bytes([data[1], data[2], data[3], data[4]]);
        if crc != crc32_of(raw) {
            continue;
        }
        if let Ok(s) = std::str::from_utf8(&data[5..]) {
            return Some(s.to_string());
        }
    }
    None
}

fn crc32_of(b: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(b);
    c.sum()
}

/// 같은 길이의 ASCII 자리표시 이름. ZIP 에 잠시 썼다가 [`patch_zip_names`] 로 실제 바이트(CP949)로 바꾼다.
/// (`zip` 0.9.1 은 공개 API 로 비 UTF-8 이름을 받지 못함)
pub fn placeholder_name(len: usize, used: &mut std::collections::HashSet<Vec<u8>>) -> Vec<u8> {
    assert!(len > 0, "이름 없는 항목의 임시 이름을 만들지 못했어요");
    let mut n = 0u64;
    loop {
        let mut v = vec![b'~'; len];
        let id = n.to_le_bytes();
        let take = id.len().min(len.saturating_sub(1));
        v[1..1 + take].copy_from_slice(&id[..take]);
        n += 1;
        if used.insert(v.clone()) {
            return v;
        }
        if n == 0 {
            return v; // 40억 개를 다 쓴 경우: 겹칠 수 있어도 멈추지 않음
        }
    }
}

/// 끝나기 전에 `/` 가 있으면 자리표시도 `/` 로 끝낸다 (폴더 항목).
pub fn placeholder_for(actual: &[u8], used: &mut std::collections::HashSet<Vec<u8>>) -> Vec<u8> {
    let mut v = placeholder_name(actual.len(), used);
    if actual.ends_with(b"/") && !v.ends_with(b"/") && !v.is_empty() {
        // used 집합에 이미 넣은 값을 고치므로 다시 등록
        used.remove(&v);
        let last = v.len() - 1;
        v[last] = b'/';
        used.insert(v.clone());
    }
    v
}

/// 완성된 ZIP 바이트에서 로컬/중앙 디렉터리 항목 이름을 `replacements` 대로 바꾼다.
/// 각 쌍은 같은 길이여야 하며, UTF-8 플래그(bit 11)는 끈다.
pub fn patch_zip_names(data: &mut [u8], replacements: &[(Vec<u8>, Vec<u8>)]) -> Result<(), String> {
    if replacements.is_empty() {
        return Ok(());
    }
    for (a, b) in replacements {
        if a.len() != b.len() {
            return Err("임시 이름과 실제 이름 길이가 달라요".into());
        }
    }
    let cd = find_central_dir(data)?;
    let mut pos = cd.offset;
    let end = cd.offset.saturating_add(cd.size);
    if end > data.len() {
        return Err("압축 파일 목록이 잘려 있어요".into());
    }
    for _ in 0..cd.entries {
        if pos + 46 > end || crate::le::u32(data, pos) != 0x0201_4b50 {
            return Err("압축 파일 목록 표시가 맞지 않아요".into());
        }
        let nlen = crate::le::u16(data, pos + 28) as usize;
        let elen = crate::le::u16(data, pos + 30) as usize;
        let clen = crate::le::u16(data, pos + 32) as usize;
        let local = crate::le::u32(data, pos + 42) as usize;
        let name_at = pos + 46;
        if name_at + nlen > data.len() {
            return Err("압축 파일 목록의 이름이 잘려 있어요".into());
        }
        maybe_replace(data, pos + 8, name_at, nlen, replacements);
        patch_local(data, local, replacements)?;
        pos = name_at + nlen + elen + clen;
    }
    Ok(())
}

/// 파일로 저장된 ZIP 에 이름 치환을 적용한다.
pub fn patch_zip_file(path: &std::path::Path, replacements: &[(Vec<u8>, Vec<u8>)]) -> std::io::Result<()> {
    if replacements.is_empty() {
        return Ok(());
    }
    let mut data = std::fs::read(path)?;
    patch_zip_names(&mut data, replacements).map_err(std::io::Error::other)?;
    std::fs::write(path, data)
}

struct Cd {
    offset: usize,
    size: usize,
    entries: u64,
}

fn find_central_dir(data: &[u8]) -> Result<Cd, String> {
    // EOCD: 최소 22바이트. 주석 최대 64KiB 를 고려해 뒤에서 찾는다.
    if data.len() < 22 {
        return Err("ZIP이 너무 짧아요".into());
    }
    let from = data.len().saturating_sub(22 + 65535);
    let mut eocd = None;
    let mut i = data.len() - 22;
    loop {
        if i < from {
            break;
        }
        if data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            let comment = crate::le::u16(data, i + 20) as usize;
            if i + 22 + comment == data.len() {
                eocd = Some(i);
                break;
            }
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    let eocd = eocd.ok_or_else(|| "ZIP 끝 기록을 찾지 못했어요".to_string())?;
    let entries = crate::le::u16(data, eocd + 10) as u64;
    let size = crate::le::u32(data, eocd + 12) as u64;
    let offset = crate::le::u32(data, eocd + 16) as u64;
    if entries == 0xffff || size == 0xffff_ffff || offset == 0xffff_ffff {
        return find_central_dir_zip64(data, eocd);
    }
    Ok(Cd { offset: offset as usize, size: size as usize, entries })
}

fn find_central_dir_zip64(data: &[u8], eocd: usize) -> Result<Cd, String> {
    // ZIP64 EOCD locator 는 일반 EOCD 바로 앞 20바이트
    if eocd < 20 {
        return Err("ZIP64 위치 정보가 없어요".into());
    }
    let loc = eocd - 20;
    if data[loc..loc + 4] != [0x50, 0x4b, 0x06, 0x07] {
        return Err("ZIP64 위치 서명이 없어요".into());
    }
    let z64 = crate::le::u64(data, loc + 8) as usize;
    if z64.checked_add(56).is_none_or(|e| e > data.len()) || data[z64..z64 + 4] != [0x50, 0x4b, 0x06, 0x06] {
        return Err("ZIP64 끝 기록이 없어요".into());
    }
    let entries = crate::le::u64(data, z64 + 32);
    let size = crate::le::u64(data, z64 + 40) as usize;
    let offset = crate::le::u64(data, z64 + 48) as usize;
    Ok(Cd { offset, size, entries })
}

fn patch_local(data: &mut [u8], off: usize, replacements: &[(Vec<u8>, Vec<u8>)]) -> Result<(), String> {
    if off + 30 > data.len() || crate::le::u32(data, off) != 0x0403_4b50 {
        return Err("파일 시작 표시가 맞지 않아요".into());
    }
    let nlen = crate::le::u16(data, off + 26) as usize;
    let name_at = off + 30;
    if name_at + nlen > data.len() {
        return Err("파일 시작 쪽 이름이 잘려 있어요".into());
    }
    maybe_replace(data, off + 6, name_at, nlen, replacements);
    Ok(())
}

fn maybe_replace(data: &mut [u8], flags_at: usize, name_at: usize, nlen: usize, replacements: &[(Vec<u8>, Vec<u8>)]) {
    let cur = &data[name_at..name_at + nlen];
    for (from, to) in replacements {
        if cur == from.as_slice() {
            data[name_at..name_at + nlen].copy_from_slice(to);
            let mut flags = crate::le::u16(data, flags_at);
            flags &= !GPBF_UTF8;
            data[flags_at..flags_at + 2].copy_from_slice(&flags.to_le_bytes());
            return;
        }
    }
}


#[cfg(test)]
mod tests {
    #[test]
    fn cp437_table_matches_ibm_pc() {
        let all: Vec<u8> = (0x80..=0xFF).collect();
        assert_eq!(decode_cp437(&all), "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}");
        // 'Grüße.txt' 를 DOS ZIP(CP437)으로 적은 바이트
        assert_eq!(decode_name(b"Gr\x81\xe1e.txt", false, NameEncoding::Western), "Grüße.txt");
        assert_eq!(decode_name(b"Gr\xfc\xdfe.txt", false, NameEncoding::WesternWin), "Grüße.txt");
        assert_eq!(NameEncoding::from_key("cp437"), Some(NameEncoding::Western));
        assert_eq!(NameEncoding::from_key("cp1252"), Some(NameEncoding::WesternWin));
    }

    use super::*;

    #[test]
    fn utf8_flag_uses_utf8() {
        assert_eq!(decode_legacy_name("한글.txt".as_bytes(), true), "한글.txt");
    }

    #[test]
    fn valid_utf8_without_flag_stays_utf8() {
        assert_eq!(decode_legacy_name("한글.txt".as_bytes(), false), "한글.txt");
    }

    #[test]
    fn cp949_without_flag_decodes_hangul() {
        let (b, _, _) = encoding_rs::EUC_KR.encode("한글 파일.txt");
        let raw = b.into_owned();
        assert!(std::str::from_utf8(&raw).is_err(), "CP949 한글은 UTF-8 이 아님");
        assert_eq!(decode_legacy_name(&raw, false), "한글 파일.txt");
    }

    #[test]
    fn encode_legacy_roundtrip() {
        let e = encode_zip_name("문서/한글.hwp", true);
        assert!(!e.fallback);
        assert_ne!(e.bytes, "문서/한글.hwp".as_bytes());
        assert_eq!(decode_legacy_name(&e.bytes, false), "문서/한글.hwp");
    }

    #[test]
    fn encode_legacy_falls_back_on_unmappable() {
        // 한글과 BMP 밖 이모지는 CP949 에 없음
        let e = encode_zip_name("이름😀.txt", true);
        assert!(e.fallback);
        assert_eq!(e.bytes, "이름😀.txt".as_bytes());
    }

    #[test]
    fn encode_default_is_utf8() {
        let e = encode_zip_name("한글.txt", false);
        assert!(!e.fallback);
        assert_eq!(e.bytes, "한글.txt".as_bytes());
    }

    #[test]
    fn patch_replaces_equal_length_names_and_clears_utf8_flag() {
        // 최소 ZIP: 이름 "XXXX.txt"(9) 저장, 내용 "hi"
        let name = b"XXXX.txt";
        let data_c = b"hi";
        let mut z = Vec::new();
        let push16 = |z: &mut Vec<u8>, x: u16| z.extend_from_slice(&x.to_le_bytes());
        let push32 = |z: &mut Vec<u8>, x: u32| z.extend_from_slice(&x.to_le_bytes());
        // local
        z.extend_from_slice(&0x04034b50u32.to_le_bytes());
        push16(&mut z, 20);
        push16(&mut z, GPBF_UTF8);
        push16(&mut z, 0);
        push16(&mut z, 0);
        push16(&mut z, 0);
        push32(&mut z, 0);
        push32(&mut z, data_c.len() as u32);
        push32(&mut z, data_c.len() as u32);
        push16(&mut z, name.len() as u16);
        push16(&mut z, 0);
        z.extend_from_slice(name);
        z.extend_from_slice(data_c);
        let cd = z.len() as u32;
        z.extend_from_slice(&0x02014b50u32.to_le_bytes());
        push16(&mut z, 20);
        push16(&mut z, 20);
        push16(&mut z, GPBF_UTF8);
        push16(&mut z, 0);
        push16(&mut z, 0);
        push16(&mut z, 0);
        push32(&mut z, 0);
        push32(&mut z, data_c.len() as u32);
        push32(&mut z, data_c.len() as u32);
        push16(&mut z, name.len() as u16);
        push16(&mut z, 0);
        push16(&mut z, 0);
        push16(&mut z, 0);
        push16(&mut z, 0);
        push32(&mut z, 0);
        push32(&mut z, 0);
        z.extend_from_slice(name);
        let cd_size = z.len() as u32 - cd;
        z.extend_from_slice(&0x06054b50u32.to_le_bytes());
        push16(&mut z, 0);
        push16(&mut z, 0);
        push16(&mut z, 1);
        push16(&mut z, 1);
        push32(&mut z, cd_size);
        push32(&mut z, cd);
        push16(&mut z, 0);
        let repl = encode_zip_name("한글.txt", true).bytes;
        assert_eq!(repl.len(), name.len());
        patch_zip_names(&mut z, &[(name.to_vec(), repl.clone())]).unwrap();
        assert!(z.windows(repl.len()).any(|w| w == repl.as_slice()));
        assert!(!z.windows(name.len()).any(|w| w == name));
        // 플래그 확인(로컬)
        let flags = u16::from_le_bytes([z[6], z[7]]);
        assert_eq!(flags & GPBF_UTF8, 0);
    }

    /// '자동'은 이 PC 코드 페이지를 먼저, 어색하면 그럴듯한 후보를 (실제 구조의 이름들)
    #[test]
    fn auto_follows_codepage_and_guesses() {
        use NameEncoding::*;
        let enc = |e: &'static encoding_rs::Encoding, v: &[&str]| -> Vec<Vec<u8>> { v.iter().map(|s| e.encode(s).0.into_owned()).collect() };
        let ko = enc(encoding_rs::EUC_KR, &["2024 여름 휴가 사진/", "2024 여름 휴가 사진/바다에서 찍은 사진.jpg", "회의록_최종_수정본.hwp", "견적서(햄순이네).xlsx"]);
        let ja = enc(encoding_rs::SHIFT_JIS, &["新しいフォルダー/", "新しいフォルダー/写真_001.jpg", "見積書（最終版）.xlsx", "ドキュメント.txt"]);
        let zh = enc(encoding_rs::GBK, &["新建文件夹/", "新建文件夹/照片_001.jpg", "会议记录（最终版）.docx", "说明文档.txt"]);
        let tw = enc(encoding_rs::BIG5, &["新增資料夾/", "新增資料夾/相片_001.jpg", "會議記錄.docx", "說明文件.txt"]);
        let we: Vec<Vec<u8>> = vec![b"Gr\x81\xe1e.txt".to_vec(), b"Caf\x82/Men\xa4.doc".to_vec(), b"R\x82sum\x82.pdf".to_vec()];
        fn r(v: &[Vec<u8>]) -> Vec<&[u8]> {
            v.iter().map(|x| x.as_slice()).collect()
        }
        // 한국어 PC: 한국어는 언제나 CP949, 일본어·중국어(간체)·번체·서유럽은 알아봄
        assert_eq!(resolve_auto(&r(&ko), Korean), Korean);
        assert_eq!(resolve_auto(&r(&ja), Korean), Japanese);
        assert_eq!(resolve_auto(&r(&zh), Korean), Chinese);
        assert_eq!(resolve_auto(&r(&tw), Korean), Traditional);
        assert_eq!(resolve_auto(&r(&we), Korean), Western);
        // 일본어 PC
        assert_eq!(resolve_auto(&r(&ja), Japanese), Japanese);
        assert_eq!(resolve_auto(&r(&ko), Japanese), Korean);
        // 중국어 PC (간체·번체): 자기 글자 먼저
        assert_eq!(resolve_auto(&r(&zh), Chinese), Chinese);
        assert_eq!(resolve_auto(&r(&tw), Traditional), Traditional);
        assert_eq!(resolve_auto(&r(&ja), Chinese), Japanese);
        // 서유럽 PC: 옛 DOS 이름은 CP437, 한국어·일본어는 알아봄
        assert_eq!(resolve_auto(&r(&we), Western), Western);
        assert_eq!(resolve_auto(&r(&ko), Western), Korean);
        assert_eq!(resolve_auto(&r(&ja), Western), Japanese);
        // 옛 이름이 없으면 PC 기본
        assert_eq!(resolve_auto(&[], Japanese), Japanese);
        // 코드 페이지 표
        assert_eq!((NameEncoding::from_codepage(949), NameEncoding::from_codepage(932), NameEncoding::from_codepage(936), NameEncoding::from_codepage(950), NameEncoding::from_codepage(437), NameEncoding::from_codepage(850)), (Korean, Japanese, Chinese, Traditional, Western, Western));
        assert_eq!((NameEncoding::from_codepage(866), NameEncoding::from_codepage(1251), NameEncoding::from_codepage(1252)), (Cyrillic, CyrillicWin, WesternWin));
        assert_eq!(NameEncoding::from_key("cp866"), Some(Cyrillic));
        assert_eq!(NameEncoding::from_key("cp1251"), Some(CyrillicWin));

        let ru = enc(encoding_rs::IBM866, &["Документ.txt", "Фото_001.jpg", "Новая папка/отчёт.doc"]);
        let ruw = enc(encoding_rs::WINDOWS_1251, &["Документ.txt", "Фото_001.jpg", "Новая папка/отчёт.doc"]);
        // 한국어 PC 에서도 키릴 이름은 알아봄 (CP866 과 CP1251 구분)
        assert_eq!(resolve_auto(&r(&ru), Korean), Cyrillic);
        assert_eq!(resolve_auto(&r(&ruw), Korean), CyrillicWin);
        // 키릴 PC: 자기 글자 먼저, 한국어·일본어는 알아봄
        assert_eq!(resolve_auto(&r(&ru), Cyrillic), Cyrillic);
        assert_eq!(resolve_auto(&r(&ruw), CyrillicWin), CyrillicWin);
        assert_eq!(resolve_auto(&r(&ko), Cyrillic), Korean);
        assert_eq!(resolve_auto(&r(&ja), Cyrillic), Japanese);
        // 서유럽 이름은 키릴로 오인하지 않음
        assert_eq!(resolve_auto(&r(&we), Korean), Western);
        assert_eq!(resolve_auto(&r(&we), Cyrillic), Western);
    }

    /// 그리스·터키·아랍·히브리·태국·베트남 옛 이름: 한국어 PC 에서도 알아보고, DOS·윈도우 방식을 구분
    #[test]
    fn br126_auto_detects_greek_turkish_arabic_hebrew_thai_vietnamese() {
        use NameEncoding::*;
        let names: [(&[&str], NameEncoding, NameEncoding); 12] = [
            (&["Ελληνικά αρχεία/", "Ελληνικά αρχεία/Φωτογραφία_001.jpg", "Έγγραφο πελάτη.doc", "Σημειώσεις.txt"], Greek, GreekWin),
            (&["Türkçe belgeler/", "Türkçe belgeler/Fotoğraf_001.jpg", "Müşteri listesi.xls", "Açıklama dosyası.txt"], Turkish, TurkishWin),
            (&["ملفات عربية/", "ملفات عربية/صورة_001.jpg", "تقرير العمل.doc", "ملاحظات.txt"], Arabic, ArabicWin),
            (&["קבצים בעברית/", "קבצים בעברית/תמונה_001.jpg", "מסמך לקוח.doc", "הערות.txt"], Hebrew, HebrewWin),
            (&["ไฟล์ภาษาไทย/", "ไฟล์ภาษาไทย/รูปภาพ_001.jpg", "เอกสารลูกค้า.doc", "บันทึก.txt"], Thai, Thai),
            (&["Tài liệu tiếng Việt/", "Tài liệu tiếng Việt/Ảnh_001.jpg", "Báo cáo công việc.doc", "Ghi chú.txt"], Vietnamese, Vietnamese),
            (&["Ελληνικός φάκελος/Αναφορά.doc", "Ελληνικά αρχεία.txt"], Greek, GreekWin),
            (&["Türkçe klasör/Rapor çğö.doc", "Türkçe ğış İ.txt"], Turkish, TurkishWin),
            (&["مجلد عربي/تقرير.doc", "مجلد عربي/ملف عربي.txt", "ملف عربي.txt"], Arabic, ArabicWin),
            (&["תיקייה עברית/דוח.doc", "קובץ עברי.txt"], Hebrew, HebrewWin),
            (&["โฟลเดอร์ไทย/รายงาน.doc", "ไฟล์ภาษาไทย.txt"], Thai, Thai),
            (&["Thư mục Việt/Báo cáo năm.doc", "Tiếng Việt.txt"], Vietnamese, Vietnamese),
        ];
        let others: Vec<(Vec<Vec<u8>>, NameEncoding)> = vec![
            (["Документ.txt", "Новая папка/отчёт.doc"].iter().map(|n| encoding_rs::IBM866.encode(n).0.into_owned()).collect(), Cyrillic),
            (["Документ.txt", "Новая папка/отчёт.doc"].iter().map(|n| encoding_rs::WINDOWS_1251.encode(n).0.into_owned()).collect(), CyrillicWin),
            (vec![b"Gr\x81\xe1e.txt".to_vec(), b"Caf\x82/Men\xa4.doc".to_vec(), b"R\x82sum\x82.pdf".to_vec()], Western),
            (["2024 여름 휴가 사진/바다.jpg", "회의록_최종.hwp"].iter().map(|n| encoding_rs::EUC_KR.encode(n).0.into_owned()).collect(), Korean),
            (["新しいフォルダー/写真.jpg", "見積書.xlsx"].iter().map(|n| encoding_rs::SHIFT_JIS.encode(n).0.into_owned()).collect(), Japanese),
        ];
        for (list, dos, win) in names {
            for enc in [dos, win] {
                let raws: Vec<Vec<u8>> = list.iter().map(|n| encode_single(enc, n)).collect();
                let refs: Vec<&[u8]> = raws.iter().map(|x| x.as_slice()).collect();
                for pc in [Korean, Western, Japanese, Chinese, enc] {
                    let got = resolve_auto(&refs, pc);
                    assert_eq!(got, enc, "{:?} 이름을 {:?} PC 에서 {:?} 로 봄", enc, pc, got);
                }
                use unicode_normalization::UnicodeNormalization;
                let back: Vec<String> = raws.iter().map(|x| enc.decode(x).nfc().collect()).collect();
                assert_eq!(back, list.iter().map(|s| s.nfc().collect::<String>()).collect::<Vec<_>>(), "{enc:?} 왕복");
            }
        }
        for (raws, want) in others {
            let refs: Vec<&[u8]> = raws.iter().map(|x| x.as_slice()).collect();
            assert_eq!(resolve_auto(&refs, Korean), want, "예전 판정이 바뀌면 안 돼요: {want:?}");
        }
        for (k, e) in [("cp737", Greek), ("cp1253", GreekWin), ("cp857", Turkish), ("cp1254", TurkishWin), ("cp720", Arabic), ("cp1256", ArabicWin), ("cp862", Hebrew), ("cp1255", HebrewWin), ("cp874", Thai), ("cp1258", Vietnamese)] {
            assert_eq!(NameEncoding::from_key(k), Some(e));
        }
        assert_eq!((NameEncoding::from_codepage(737), NameEncoding::from_codepage(1253), NameEncoding::from_codepage(857), NameEncoding::from_codepage(1254)), (Greek, GreekWin, Turkish, TurkishWin));
        assert_eq!((NameEncoding::from_codepage(720), NameEncoding::from_codepage(1256), NameEncoding::from_codepage(862), NameEncoding::from_codepage(1255)), (Arabic, ArabicWin, Hebrew, HebrewWin));
        assert_eq!((NameEncoding::from_codepage(874), NameEncoding::from_codepage(1258)), (Thai, Vietnamese));
    }

    /// 시험용: 한 바이트 글자로 적기 (표를 거꾸로, 베트남어는 윈도우 방식처럼 글자 + 성조 부호로 나눔)
    fn encode_single(enc: NameEncoding, s: &str) -> Vec<u8> {
        use unicode_normalization::UnicodeNormalization;
        match enc.single_byte().unwrap() {
            Ok(t) => s.chars().map(|c| if c.is_ascii() { c as u8 } else { 0x80 + t.iter().position(|&x| x == c).unwrap_or_else(|| panic!("{c}")) as u8 }).collect(),
            Err(e) => {
                let text: String = if enc == NameEncoding::Vietnamese { vi_split(s) } else { s.nfc().collect() };
                let (b, _, bad) = e.encode(&text);
                assert!(!bad, "{enc:?} {s}");
                b.into_owned()
            }
        }
    }

    fn vi_split(s: &str) -> String {
        use unicode_normalization::UnicodeNormalization;
        const TONE: [char; 5] = ['\u{300}', '\u{301}', '\u{303}', '\u{309}', '\u{323}'];
        let mut r = String::new();
        for c in s.nfc() {
            let (_, _, bad) = encoding_rs::WINDOWS_1258.encode(&c.to_string());
            if !bad {
                r.push(c);
                continue;
            }
            let d: Vec<char> = c.to_string().nfd().collect();
            r.extend(d.iter().filter(|x| !TONE.contains(x)).collect::<String>().nfc());
            r.extend(d.iter().filter(|x| TONE.contains(x)));
        }
        r
    }

    #[test]
    fn auto_label_uses_the_whole_translated_line_for_korean() {
        let tr = |s: &str| format!("<{s}>");
        assert_eq!(NameEncoding::auto_label_with(NameEncoding::Korean, tr), "<자동 (한국어)>");
        assert_eq!(NameEncoding::auto_label_with(NameEncoding::Auto, tr), "<자동 (한국어)>");
        assert_eq!(NameEncoding::auto_label_with(NameEncoding::Japanese, tr), "<자동> (<일본어>)");
    }
}
