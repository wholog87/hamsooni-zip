//! 나눠 압축 개수 안내 — 시작 전 「최대 N개」 확인, 끝난 뒤 실제 개수
use super::*;
use hamsooni_zip::sizeguess;

pub(super) struct SplitAsk {
    pub(super) pc: PendingCompress,
    pub(super) max: u64,
    pub(super) mail: bool,
}

impl PendingCompress {
    /// 메일로 보내려는 나누기 (「메일용」 또는 「 보내기 좋게」)
    pub(super) fn mail_split(&self) -> bool {
        self.split == SplitChoice::Email || (self.send && self.split != SplitChoice::None)
    }

    /// 나눠 압축이면 원본 크기로 「최대 N개」 (못 세면 None)
    fn max_parts(&self) -> Option<u64> {
        if self.format.is_tar() || (self.sfx && self.format == Format::Zip && self.split == SplitChoice::None) {
            return None;
        }
        let piece = self.split_bytes()?;
        let total = match &self.est.result {
            Some(Some(e)) if self.convert_from.is_none() => Some(e.original),
            _ => {
                let exclude: Vec<PathBuf> = if self.dev_exclude { self.dev.iter().map(|d| d.abs.clone()).collect() } else { Vec::new() };
                let inputs: Vec<PathBuf> = match &self.convert_from {
                    Some(c) => vec![c.clone()],
                    None => self.inputs.clone(),
                };
                sizeguess::source_total(&inputs, &exclude, std::time::Duration::from_millis(1500))
            }
        }?;
        Some(sizeguess::max_parts(total, piece))
    }
}

/// 아주 많이 나뉠 때 보여 줄 대안 하나
fn alternative(pc: &PendingCompress) -> &'static str {
    if pc.mail_split() {
        t!("USB 로 전한다면 「USB 4 GB」로 나누면 훨씬 적게 나뉘어요")
    } else if pc.format == Format::Zip {
        t!("7Z로 바꾸면 더 적게 나뉠 수 있어요")
    } else {
        t!("조각 크기를 키우면 개수가 줄어요")
    }
}

impl App {
    /// 압축 설정 창의 [압축 시작]: 5개 이상으로 나뉠 수 있으면 먼저 묻는다 (다른 진입 경로도 모두 이 창을 거침)
    pub(super) fn begin_compress(&mut self, ctx: &egui::Context, pc: PendingCompress) {
        match pc.send_findings() {
            Some(f) => self.send_check = Some(sendcheck_ui::SendCheck { pc, f }),
            None => self.begin_compress_checked(ctx, pc),
        }
    }

    pub(super) fn begin_compress_checked(&mut self, ctx: &egui::Context, pc: PendingCompress) {
        match pc.max_parts() {
            Some(n) if n >= sizeguess::SPLIT_ASK_FROM => {
                let mail = pc.mail_split();
                self.split_ask = Some(SplitAsk { pc, max: n, mail });
            }
            _ => self.start_split_noted(ctx, pc),
        }
    }

    fn start_split_noted(&mut self, ctx: &egui::Context, pc: PendingCompress) {
        let split = !pc.format.is_tar() && pc.split_bytes().is_some();
        self.split_note = split.then(|| pc.mail_split());
        self.start_compress(ctx, pc);
    }

    pub(super) fn split_ask_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(a) = self.split_ask.take() else { return };
        let mut open = true;
        let mut go = false;
        let mut back = false;
        let alt = (a.max >= sizeguess::SPLIT_MANY_FROM).then(|| alternative(&a.pc));
        widgets::dialog(ctx, t!("나눠 압축"), 420.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let head = chrome::keep_ja_short_last(ui, t!("최대 {a0}개로 나뉠 수 있어요. 사진·동영상이 아니면 보통 더 적어요.", a0 = a.max).to_string(), font.clone());
                    ui.add(egui::Label::new(RichText::new(head).strong()).wrap());
                    if a.mail {
                        let m = chrome::keep_ja_short_last(ui, t!("조각 하나가 메일 한 통이에요").to_string(), font.clone());
                        ui.add(egui::Label::new(RichText::new(m).color(p.subtext)).wrap());
                    }
                    if let Some(alt) = alt {
                        ui.add_space(4.0);
                        let alt = chrome::keep_ja_short_last(ui, format!("💡 {alt}"), font.clone());
                        ui.add(egui::Label::new(RichText::new(alt).color(p.subtext)).wrap());
                    }
                },
                |ui| {
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("계속")), &[], Some(t!("취소")));
                    if a.main {
                        go = true;
                    }
                    if a.cancel {
                        back = true;
                    }
                },
            )
        });
        if go {
            self.start_split_noted(ctx, a.pc);
        } else if back || !open {
            // 취소하면 압축 설정 창으로 돌아가 조각 크기·형식을 바꿀 수 있게
            self.pending = Some(a.pc);
        } else {
            self.split_ask = Some(a);
        }
    }
}
