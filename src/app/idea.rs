//! 일반 모드 압축 설정 창 오른쪽 「햄순이 생각」 칸.
//! 지금 고른 형식·선택의 좋은 점·아쉬운 점과 추천, 목적 단추(메일로 보내기 · 용량 확보 · 빠르게 · USB용).
//! 목적 단추는 창의 값을 바꿀 뿐이고 엔진·안전 검사는 그대로. 다른 프로그램과 견주는 말은 쓰지 않는다.
use super::*;
use hamsooni_zip::sizeguess::Estimate;


/// 압축 창 왼쪽 구역. 제목을 누르면 이 칸에 그 구역 설명을 보여 준다 (시안).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Dest,
    Format,
    Method,
    Level,
    Password,
    Split,
}

impl Section {
    pub(super) fn label(self) -> &'static str {
        match self {
            Section::Dest => t!("저장 위치"),
            Section::Format => t!("형식"),
            Section::Method => t!("방식"),
            Section::Level => t!("강도"),
            Section::Password => t!("암호"),
            Section::Split => t!("나누기"),
        }
    }

    pub(super) fn explain(self) -> &'static str {
        match self {
            Section::Dest => t!("만든 압축 파일을 어디에 둘지 고르는 칸이에요. 「원본과 같은 폴더」는 지금 고른 자리 옆에 두고, 「다른 곳」은 폴더를 직접 골라요."),
            Section::Format => t!("ZIP은 여러 환경에서 열기 쉬워요. 7Z는 더 작게 만들 수 있는 경우가 많지만, 받는 쪽에 7Z를 여는 프로그램이 필요해요. TAR 계열은 파일 권한을 그대로 담아요."),
            Section::Method => t!("압축을 어떻게 할지 고르는 칸이에요. Deflate는 윈도우 기본 압축 풀기에서도 잘 열려요. 다른 방식은 시간이 줄거나 크기가 달라질 수 있고, 여는 프로그램이 필요할 수 있어요."),
            Section::Level => t!("얼마나 오래 압축할지를 고르는 칸이에요. 「빠르게」는 시간이 짧고, 「최대」는 시간이 더 걸릴 수 있어요."),
            Section::Password => t!("암호를 걸면 내용을 다른 사람이 쉽게 열어보지 못해요. ZIP은 파일 이름이 보일 수 있고, 7Z는 이름까지 숨길 수 있어요."),
            Section::Split => t!("큰 파일을 여러 조각으로 나눠 담아요. 메일이나 FAT32 USB처럼 한 파일 크기 제한이 있을 때 써요. 나눈 파일은 윈도우 기본 압축 풀기만으로는 열리지 않을 수 있어요."),
        }
    }
}

/// 왼쪽 굵은 구역 제목. 누르면 햄순이 생각에 그 칸 설명을 보여 준다.
pub(super) fn title(ui: &mut egui::Ui, p: &Palette, focus: &mut Option<Section>, sec: Section) {
    let on = *focus == Some(sec);
    let color = if on { p.accent } else { p.text };
    let r = ui.add(egui::Label::new(RichText::new(sec.label()).size(17.0).strong().color(color)).sense(Sense::click()));
    if r.on_hover_text(t!("누르면 오른쪽 설명 칸에 이 항목을 보여 드려요")).clicked() {
        *focus = if on { None } else { Some(sec) };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Purpose {
    Mail,
    Small,
    Fast,
    Usb,
}

impl Purpose {
    pub(super) const ALL: [Purpose; 4] = [Purpose::Mail, Purpose::Small, Purpose::Fast, Purpose::Usb];

    pub(super) fn label(self) -> &'static str {
        match self {
            Purpose::Mail => t!("📮 메일로 보내기"),
            Purpose::Small => t!("📦 용량 확보"),
            Purpose::Fast => t!("⚡ 빠르게"),
            Purpose::Usb => t!("💾 USB용"),
        }
    }

    /// 단추 설명. 메일은 고른 메일 서비스의 조각 크기로, 용량 확보는 사진·영상이 많으면 줄어든다고 약속하지 않음
    pub(super) fn about(self, pc: &PendingCompress) -> String {
        let media = pc.est.result.as_ref().and_then(|r| r.as_ref()).is_some_and(|e| e.media_heavy);
        match self {
            Purpose::Mail => t!("Deflate ZIP을 {a0} MB 조각으로 나누고 압축 파일 정보도 지워요.\n조각 하나가 메일 한 통이에요.\n나눈 조각은 받는 사람에게 압축 프로그램이 필요해요", a0 = pc.mail.piece_mb()),
            Purpose::Small if media => t!("7Z 최대 압축으로 만들어요. 사진·영상·압축 파일은 이미 압축돼 있어서 크기는 거의 그대로일 수 있어요").into(),
            _ => self.about_static().into(),
        }
    }

    fn about_static(self) -> &'static str {
        match self {
            Purpose::Mail => "",
            Purpose::Small => t!("7Z 최대 압축으로 아주 작게 만들어요. 시간이 더 걸려요"),
            Purpose::Fast => t!("ZIP을 빠르게 만들면 금방 끝나요. 크기는 조금 커요"),
            Purpose::Usb => t!("어디서나 열리는 ZIP으로, 4 GB가 넘으면 4 GB씩 나눠 FAT32 USB에도 담겨요"),
        }
    }
}

/// 목적 단추: 창의 형식·방식·강도·나누기만 바꿈 (암호 등 다른 선택은 그대로).
/// 메일은 위 「 보내기 좋게」 칩과 같은 값 (정보 지우기도 켬)
pub(super) fn apply(pc: &mut PendingCompress, what: Purpose) {
    pc.sfx = false;
    pc.ai_zip = false;
    match what {
        Purpose::Mail => {
            pc.format = Format::Zip;
            pc.method = Method::Deflate;
            pc.level = Level::Normal;
            pc.zip_crypto = false;
            pc.clean_info = true;
            pc.split = SplitChoice::Email;
        }
        Purpose::Small => {
            pc.format = Format::SevenZ;
            pc.level = Level::Max;
            pc.solid = true;
            pc.split = SplitChoice::None;
        }
        Purpose::Fast => {
            pc.format = Format::Zip;
            pc.method = Method::Deflate;
            pc.level = Level::Fast;
            pc.split = SplitChoice::None;
        }
        Purpose::Usb => {
            pc.format = Format::Zip;
            pc.method = Method::Deflate;
            pc.level = Level::Normal;
            pc.split = SplitChoice::Fat32;
        }
    }
    pc.send = super::compress_ui::mail_ready(pc);
}

/// 지금 창의 값이 어느 목적 단추와 같은지 (같은 것이 없으면 None)
pub(super) fn current(pc: &PendingCompress) -> Option<Purpose> {
    if pc.sfx {
        return None;
    }
    if super::compress_ui::mail_ready(pc) {
        return Some(Purpose::Mail);
    }
    let zip_deflate = pc.format == Format::Zip && pc.method == Method::Deflate;
    match (pc.format, pc.level, pc.split) {
        (Format::SevenZ, Level::Max, SplitChoice::None) if pc.solid => Some(Purpose::Small),
        (_, Level::Fast, SplitChoice::None) if zip_deflate => Some(Purpose::Fast),
        (_, Level::Normal, SplitChoice::Fat32) if zip_deflate => Some(Purpose::Usb),
        _ => None,
    }
}

/// 지금 고른 선택의 좋은 점(+)과 아쉬운 점(−) — 사실만, 견주는 말 없이.
/// 나누기·AES 암호·Zstd 를 고르면 「어느 PC에서나 열려요」 대신 윈도우 기본 기능으로 못 연다는 것을 알림
pub(super) fn format_notes(pc: &PendingCompress) -> (Vec<&'static str>, Vec<&'static str>) {
    // 이미 압축된 파일이 많다는 말은 가늠 줄·추천에 한 번만 둔다
    format_notes_plain(pc)
}

fn format_notes_plain(pc: &PendingCompress) -> (Vec<&'static str>, Vec<&'static str>) {
    match pc.format {
        Format::Zip if pc.ai_zip => {
            let good = vec![t!("목차가 들어 있어, 파일을 다 펼치지 않고도 이름·종류·메모를 찾아볼 수 있어요")];
            // 나누기·암호 제한, 목차 공개/비공개, 윈도우 기본 풀기 안내는 왼쪽 본문에 이미 있음
            let bad = vec![t!("7Z보다 조금 커요")];
            (good, bad)
        }
        Format::Zip => {
            let split = pc.split != SplitChoice::None;
            let aes = pc.use_pw && !pc.zip_crypto;
            let zstd = pc.method == Method::Zstd;
            let mut good = Vec::new();
            let mut bad = Vec::new();
            if zstd {
                good.push(t!("빠르고 꽤 작게 줄여요"));
                // 윈도우 기본 풀기 안내는 왼쪽 ℹ 줄에 이미 있음
            }
            if split {
                bad.push(t!("나눈 ZIP은 윈도우 기본 압축 풀기로 열 수 없어요. 받는 사람에게 압축 프로그램이 있어야 해요"));
            }
            if aes {
                bad.push(t!("AES-256 암호 ZIP은 윈도우 기본 압축 풀기로 열 수 없어요. 받는 사람에게 압축 프로그램이 있어야 해요"));
                good.push(t!("AES-256 암호로 내용을 잠가요"));
            }
            // 「어느 PC에서나 열려요」는 형식 단추 「ZIP (어디서나 열림)」에 이미 있음
            if !pc.use_pw {
                good.push(t!("AES-256 암호를 걸 수 있어요"));
            }
            bad.push(t!("7Z보다 조금 커요"));
            if !pc.use_pw {
                // 암호를 켠 뒤에는 왼쪽 암호 칸 아래에 같은 안내가 있음
                bad.push(t!("암호를 걸어도 파일 이름은 보여요"));
            }
            (good, bad)
        }
        Format::SevenZ => (
            vec![t!("보통 크기를 많이 줄여요"), t!("AES-256 암호로 파일 이름까지 숨길 수 있어요")],
            vec![t!("받는 사람 PC에 7Z를 여는 프로그램이 있어야 해요"), t!("만드는 데 시간이 더 걸려요")],
        ),
        _ => (
            vec![t!("리눅스·맥에서 흔히 쓰고 파일 권한을 그대로 담아요")],
            vec![t!("암호를 걸 수 없어요"), t!("윈도우에서만 쓰는 사람에게는 낯설 수 있어요")],
        ),
    }
}

/// 크기 가늠을 보고 추천 한두 줄 (모르면 형식만 보고)
pub(super) fn advice(est: Option<&Estimate>, mail_piece: u64) -> Vec<&'static str> {
    let mut v = Vec::new();
    match est {
        Some(e) if e.media_heavy => v.push(t!("「⚡ 빠르게」로 시간을 아끼는 걸 추천해요")),
        Some(e) if e.high <= mail_piece => v.push(t!("작아서 메일 한 통에 들어가요. ZIP 그대로 보내도 돼요")),
        Some(_) => v.push(t!("보낼 거라면 「📮 메일로 보내기」, 보관할 거라면 「📦 용량 확보」를 추천해요")),
        None => v.push(t!("크기를 가늠하는 중이에요. 잠깐 뒤 추천이 바뀔 수 있어요")),
    }
    if est.is_some_and(|e| e.original > hamsooni_zip::compress::SPLIT_FAT32) {
        v.push(t!("4 GB가 넘어요. FAT32 USB에 담을 거라면 「💾 USB용」을 눌러 주세요"));
    }
    v
}

/// 칸 그리기. 접혀 있으면 아무것도 그리지 않음 (펼치기 단추는 창 위쪽)
pub(super) fn pane(ui: &mut egui::Ui, p: &Palette, pc: &mut PendingCompress, open: &mut bool, focus: Option<Section>) {
    // 제목이 길면(번역) 접기 단추와 겹치지 않게 — 단추 폭을 먼저 빼고 남는 폭에서 제목을 줄바꿈
    ui.horizontal_top(|ui| {
        let fold = t!("접기");
        let bw = ui.fonts_mut(|f| f.layout_no_wrap(fold.to_string(), egui::TextStyle::Small.resolve(ui.style()), egui::Color32::WHITE).size().x) + ui.spacing().button_padding.x * 2.0 + ui.spacing().item_spacing.x * 2.0;
        let tw = (ui.available_width() - bw).max(60.0);
        ui.allocate_ui_with_layout(egui::vec2(tw, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_max_width(tw);
            ui.add(egui::Label::new(RichText::new(t!("햄순이 생각 💡")).strong().size(15.0)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if ui.small_button(fold).on_hover_text(t!("💡 칸 접기")).clicked() {
                *open = false;
            }
        });
    });
    ui.add_space(4.0);
    if let Some(sec) = focus {
        super::section_head(ui, p, &t!("「{a0}」 칸 설명", a0 = sec.label()));
        ui.add(egui::Label::new(RichText::new(sec.explain()).color(p.text)).wrap());
        ui.add_space(8.0);
    }
    let fmt = match pc.format {
        Format::Zip if pc.ai_zip => t!("목차 ZIP"),
        Format::Zip => "ZIP",
        Format::SevenZ => "7Z",
        Format::Tar => "TAR",
        Format::TarGz => "TAR.GZ",
        Format::TarXz => "TAR.XZ",
        Format::TarZst => "TAR.ZST",
    };
    super::section_head(ui, p, &t!("지금 고른 형식: {a0}", a0 = fmt));
    let (good, bad) = format_notes(pc);
    // 목차 공개/비공개 안내는 왼쪽에서 고른 뒤에만, 한 번만 보여 줌
    for g in good {
        ui.add(egui::Label::new(RichText::new(format!("+ {g}")).color(p.text)).wrap());
    }
    for b in bad {
        ui.add(egui::Label::new(RichText::new(format!("− {b}")).color(p.subtext)).wrap());
    }
    ui.add_space(2.0);
    super::section_head(ui, p, t!("추천"));
    let est = pc.est.result.clone().flatten();
    for a in advice(est.as_ref(), pc.mail.piece()) {
        ui.add(egui::Label::new(RichText::new(a).color(p.text)).wrap());
    }
    if pc.sfx {
        return;
    }
    ui.add_space(2.0);
    super::section_head(ui, p, t!("목적으로 고르기"));
    let cur = current(pc);
    for what in Purpose::ALL {
        let on = cur == Some(what);
        let r = ui.add(egui::Button::selectable(on, what.label()).min_size(egui::vec2(ui.available_width(), 28.0)));
        let r = widgets::named(r, what.label());
        let about = what.about(pc);
        if r.on_hover_text(&about).clicked() && !on {
            apply(pc, what);
        }
        if on {
            ui.add(egui::Label::new(RichText::new(about).small().color(p.subtext)).wrap());
        }
    }
    ui.add(egui::Label::new(RichText::new(t!("고른 값은 왼쪽에서 언제든 바꿀 수 있어요. 안전 검사는 그대로예요")).small().color(p.subtext)).wrap());
    // 마지막 줄이 아래 구분선에 잘리지 않게
    ui.add_space(10.0);
}
