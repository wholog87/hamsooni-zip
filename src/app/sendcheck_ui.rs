//! 「 보내기 좋게」로 압축을 시작하기 전 점검 창. 알리기만 하고 막지 않는다 (계속하거나 설정 창으로 돌아감).
use super::*;
use hamsooni_zip::model::human_size;
use hamsooni_zip::sendcheck::{self, Findings};
use hamsooni_zip::sizeguess;

pub(super) struct SendCheck {
    pub(super) pc: PendingCompress,
    pub(super) f: Findings,
}

impl PendingCompress {
    /// 보내기 설정이면 알릴 것을 모음 (없으면 None)
    pub(super) fn send_findings(&self) -> Option<Findings> {
        if !self.send || self.convert_from.is_some() {
            return None;
        }
        let exclude: Vec<PathBuf> = if self.dev_exclude { self.dev.iter().map(|d| d.abs.clone()).collect() } else { Vec::new() };
        let size = match &self.est.result {
            Some(Some(e)) => Some(e.high),
            _ => sizeguess::source_total(&self.inputs, &exclude, std::time::Duration::from_millis(1500)),
        };
        let f = sendcheck::check(&self.inputs, &exclude, self.use_pw, size);
        (!f.is_empty()).then_some(f)
    }
}

impl App {
    pub(super) fn send_check_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(a) = self.send_check.take() else { return };
        let mut open = true;
        let mut go = false;
        let mut back = false;
        widgets::dialog(ctx, t!("보내기 전에 확인해 주세요"), 460.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    ui.horizontal(|ui| {
                        widgets::info_mark(ui, t!("이 점검은 이 PC 안에서만 해요. 인터넷에 연결하지 않고 기록도 남기지 않아요. 파일 이름과 크기만 보고, 보내는 것을 막지 않아요"));
                    });
                    if a.f.runnable_total > 0 {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(t!("실행 파일이나 스크립트가 들어 있어요 ({a0}개)", a0 = a.f.runnable_total)).color(p.danger)).wrap());
                            widgets::info_mark(ui, t!("받는 쪽 메일 서비스가 막거나 바이러스로 오인할 수 있어요. 이름의 확장자(.exe .bat .ps1 .js .lnk .docm 등)만 보고, 내용은 읽지 않아요"));
                        });
                        for n in &a.f.runnable {
                            ui.add(egui::Label::new(RichText::new(n).small()).wrap());
                        }
                        if a.f.runnable_total > a.f.runnable.len() {
                            ui.label(RichText::new(t!("…그 밖에 {a0}개", a0 = a.f.runnable_total - a.f.runnable.len())).small().color(p.subtext));
                        }
                        if a.f.partial {
                            ui.label(RichText::new(t!("폴더가 커서 일부만 살펴봤어요")).small().color(p.subtext));
                        }
                    }
                    if a.f.no_password {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(t!("암호가 걸려 있지 않아요. 보내는 동안 받는 사람 말고도 열어 볼 수 있어요")).wrap());
                            widgets::info_mark(ui, t!("설정 창의 「암호 걸기」로 암호를 걸 수 있어요. 암호는 메일과 다른 방법(전화·메신저 등)으로 알려 주세요"));
                        });
                    }
                    if let Some(sz) = a.f.big {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(t!("예상 크기가 약 {a0}예요. 메일로 보내기에는 커서 여러 통으로 나뉘거나 받는 쪽 한도를 넘을 수 있어요", a0 = human_size(sz))).wrap());
                            widgets::info_mark(ui, &t!("{a0} 이상으로 예상되면 알려요. 숫자는 시험 압축으로 가늠한 값이라 실제와 다를 수 있어요", a0 = human_size(sendcheck::SIZE_WARN)));
                        });
                    }
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let c = ui.add(widgets::primary_button(t!("설정으로 돌아가기")));
                        if !ctx.memory(|m| m.focused().is_some()) {
                            c.request_focus();
                        }
                        if c.clicked() {
                            back = true;
                        }
                        if ui.button(t!("그래도 보내기")).clicked() {
                            go = true;
                        }
                    });
                },
            )
        });
        if go {
            self.begin_compress_checked(ctx, a.pc);
        } else if back || !open {
            self.pending = Some(a.pc);
        } else {
            self.send_check = Some(a);
        }
    }
}
