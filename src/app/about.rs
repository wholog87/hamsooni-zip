//! 정보 창·라이선스 창·이용 조건 창 (app.rs 에서 그대로 옮김)
use super::*;

/// 숨은 그림: 로고를 이만큼 누르면
const MASCOT_CLICKS: u8 = 5;
/// 누르는 사이가 이보다 길면 처음부터 다시 셈 (초)
const MASCOT_GAP_SECS: f64 = 2.0;

/// 후로그 마크 높이 (논리 점)
const WHOLOG_MARK_H: f32 = 20.0;
/// 배율별 마크 높이 (픽셀). 100/125/150/200%
const WHOLOG_MARK_PX: &[u32] = &[20, 25, 30, 40];

/// 밝은 배경용 후로그 마크 (주소 글자 없음, 높이 20·25·30·40픽셀)
const WHOLOG_MARK_20: &[u8] = include_bytes!("../../assets/about/wholog-mark-20.png");
const WHOLOG_MARK_25: &[u8] = include_bytes!("../../assets/about/wholog-mark-25.png");
const WHOLOG_MARK_30: &[u8] = include_bytes!("../../assets/about/wholog-mark-30.png");
const WHOLOG_MARK_40: &[u8] = include_bytes!("../../assets/about/wholog-mark-40.png");
/// 어두운 배경용 후로그 마크 (주소 글자 없음, 높이 20·25·30·40픽셀)
const WHOLOG_MARK_DARK_20: &[u8] = include_bytes!("../../assets/about/wholog-mark-dark-20.png");
const WHOLOG_MARK_DARK_25: &[u8] = include_bytes!("../../assets/about/wholog-mark-dark-25.png");
const WHOLOG_MARK_DARK_30: &[u8] = include_bytes!("../../assets/about/wholog-mark-dark-30.png");
const WHOLOG_MARK_DARK_40: &[u8] = include_bytes!("../../assets/about/wholog-mark-dark-40.png");

fn about_wholog_mark_png(dark: bool, px: u32) -> (&'static str, &'static [u8]) {
    match (dark, px) {
        (false, 25) => ("hz-wholog-mark-25", WHOLOG_MARK_25),
        (false, 30) => ("hz-wholog-mark-30", WHOLOG_MARK_30),
        (false, 40) => ("hz-wholog-mark-40", WHOLOG_MARK_40),
        (true, 20) => ("hz-wholog-mark-dark-20", WHOLOG_MARK_DARK_20),
        (true, 25) => ("hz-wholog-mark-dark-25", WHOLOG_MARK_DARK_25),
        (true, 30) => ("hz-wholog-mark-dark-30", WHOLOG_MARK_DARK_30),
        (true, 40) => ("hz-wholog-mark-dark-40", WHOLOG_MARK_DARK_40),
        (true, _) => ("hz-wholog-mark-dark-20", WHOLOG_MARK_DARK_20),
        _ => ("hz-wholog-mark-20", WHOLOG_MARK_20),
    }
}

fn about_wholog_mark_px(ppp: f32) -> u32 {
    let want = (WHOLOG_MARK_H * ppp).round() as i32;
    *WHOLOG_MARK_PX.iter().min_by_key(|&&s| (s as i32 - want).unsigned_abs()).expect("마크 크기가 있어요")
}

/// 제작 표기 옆 후로그 마크. 눌러도 링크·네트워크 없음
fn about_wholog_mark(ui: &mut egui::Ui) {
    let dark = ui.visuals().dark_mode;
    let ppp = ui.pixels_per_point().max(0.25);
    let px = about_wholog_mark_px(ppp);
    let (id, bytes) = about_wholog_mark_png(dark, px);
    let ctx = ui.ctx();
    let key = egui::Id::new(id);
    let tex = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)).or_else(|| {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        );
        let t = ctx.load_texture(id, ci, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(key, t.clone()));
        Some(t)
    });
    if let Some(t) = tex {
        let [w, h] = t.size();
        let size = egui::vec2(w as f32 / ppp, h as f32 / ppp);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let min = egui::pos2((rect.min.x * ppp).round() / ppp, (rect.min.y * ppp).round() / ppp);
        let rect = egui::Rect::from_min_max(
            min,
            egui::pos2((min.x * ppp + w as f32).round() / ppp, (min.y * ppp + h as f32).round() / ppp),
        );
        ui.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
}

impl App {

    pub(super) fn about_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.about_open {
            self.mascot_close();
            return;
        }
        // 숨은 그림이 떠 있으면 Esc 는 사진만 닫는다 (정보 창은 그대로)
        if self.mascot_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.mascot_close();
        }
        let mut logo_clicked = false;
        let mut open = true;
        let mut save = false;
        let mut open_dir = false;
        let mut pend = seam::new_pending();
        widgets::dialog(ctx, t!("햄순이zip 정보"), 520.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            ui.horizontal(|ui| {
                logo_clicked = widgets::hamster_sense(ui, 56.0, egui::Sense::click()).clicked();
                ui.vertical(|ui| {
                    ui.label(RichText::new(t!("햄순이zip")).size(18.0).strong());
                    ui.label(RichText::new(t!("버전 {a0} · 빌드 {a1}", a0 = env!("HZ_VERSION"), a1 = option_env!("HZ_COMMIT").unwrap_or("unknown"))).color(p.subtext));
                    if let Ok(exe) = std::env::current_exe() {
                        ui.add(egui::Label::new(widgets::path_rich(t!("위치: {a0}", a0 = exe.display())).color(p.subtext)).wrap());
                    }
                    // 가로 줄이 단추 높이(30점)로 늘어 아래 칸을 밀지 않게 한다
                    ui.spacing_mut().interact_size.y = ui.text_style_height(&egui::TextStyle::Body);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        about_wholog_mark(ui);
                        ui.add(egui::Label::new(t!("기획·설계 Wholog · 개발 Grok\u{00A0}Bot 도움받음")).wrap());
                    });
                });
            });
            egui::CollapsingHeader::new(t!("「햄순이zip」 이름 이야기")).id_salt("name-story").default_open(self.story_default).show(ui, |ui| {
                ui.label(RichText::new(t!("햄순이는 실제로 키우는 햄스터의 이름이에요. 한국어에서 '-순이'는 여자아이 이름 끝에 붙는 귀엽고 다정한 말이라, 햄순이는 '꼬마 햄스터 아가씨' 쯤 되는 뜻이에요. 그리고 'zip'은 한국어 '집'과 소리가 비슷해서, 햄순이zip은 말 그대로 '햄순이의 집'이에요. 파일을 담아 두는 아늑한 집이죠.")).color(p.subtext));
            });
            if let Some(n) = batch3::mt_notice() {
                ui.label(RichText::new(n).small().color(p.subtext));
            }
            ui.add_space(6.0);
            // 설명 줄이기: 한 줄 + 나머지는 마우스를 올리면 (도움말 진단 항목에도 있음)
            ui.label(t!("평소에는 아무 기록도 파일로 남기지 않아요.")).on_hover_text(format!("{} {}", t!("문제가 생겨 멈추거나 꺼질 때만 진단 파일 1개를 저장해요."), t!("(파일 이름·경로는 들어가지 않고, 네트워크로는 보내지 않아요)")));
            ui.add_space(6.0);
            if diag::has_stall() {
                ui.label(RichText::new(t!("⚠ 작업이 60초 넘게 멈춘 적이 있어요. 지금 저장하면 그 순간의 정보도 같이 담겨요.")).color(p.danger));
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add(widgets::primary_button(t!("진단 정보 저장"))).clicked() {
                    save = true;
                }
                if ui.button(t!("진단 폴더 열기")).clicked() {
                    open_dir = true;
                }
            });
            ui.add_space(8.0);
            widgets::hsep(ui);
            ui.label(RichText::new(t!("오픈소스 라이선스")).strong()).on_hover_text(t!("이 프로그램은 7-Zip, unRAR 등 오픈소스 구성 요소를 써요. 이 고지를 열어도 기능이나 속도는 그대로예요."));
            ui.horizontal_wrapped(|ui| {
                if ui.button(t!("📜 오픈소스 라이선스 보기")).on_hover_text(t!("실행 파일 안에 들어 있는 고지를 보여 줘요. 저장을 누르기 전에는 파일을 만들지 않아요")).clicked() {
                    self.license_open = true;
                }
                if ui.button(t!("이용 조건")).on_hover_text(t!("무료 이용, 보증 없음, LGPL 부분은 수정 후 다시 링크할 수 있어요")).clicked() {
                    self.terms_open = true;
                }
            });
            ui.add(egui::Label::new(RichText::new(t!("7-Zip 소스와 다시 연결 도구는 공식 공개 페이지에서 받을 수 있어요")).small().color(p.subtext)).wrap())
                .on_hover_text(t!("스토어 패키지에는 SOURCE-AVAILABILITY.txt 로 안내가 들어 있어요"));
            ui.add_space(8.0);
            widgets::hsep(ui);
            pend = self.about_install_ui(ui, p);
            ui.add_space(6.0);
            widgets::hsep(ui);
            ui.label(RichText::new(t!("압축 기본값")).strong());
            widgets::on_off_row(ui, &mut self.legacy_names, t!("한글 이름 호환 (CP949)을 기본으로")).on_hover_text(format!("{} {}", t!("ZIP 을 만들 때 이름을 한국 윈도우 옛 방식으로 저장해요. 기본은 UTF-8 이에요."), t!("압축 설정 창에서 기본으로 이 옵션을 켜 둬요. 윈도우 기본 압축 폴더나 옛 프로그램에서 한글 이름이 보이게 해요. 이번 실행 동안만 기억해요.")));

        }));
        self.about_install_apply(pend);
        if !open {
            self.about_open = false;
        }
        if save {
            // 저장 전에 내용을 먼저 보여 준다 (P)
            self.begin_diag_preview(ctx);
            self.about_open = false;
        }
        if open_dir {
            if let Some(d) = diag::crash_dir() {
                platform::open_folder(d);
            }
        }
        if logo_clicked && self.about_open {
            self.mascot_click(ctx);
        }
        if self.mascot_open && self.about_open {
            self.mascot_overlay(ctx);
        }
    }

    /// 숨은 그림: 로고를 5번 누르면(누르는 사이가 2초 안) 햄순이 사진
    pub(super) fn mascot_click(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if now - self.mascot_last > MASCOT_GAP_SECS {
            self.mascot_clicks = 0;
        }
        self.mascot_last = now;
        self.mascot_clicks = self.mascot_clicks.saturating_add(1);
        if self.mascot_clicks >= MASCOT_CLICKS {
            self.mascot_clicks = 0;
            if self.mascot_tex.is_none() {
                self.mascot_tex = crate::mascot::photo_image().map(|img| ctx.load_texture("hz-hamsooni-photo", img, egui::TextureOptions::LINEAR));
            }
            self.mascot_open = self.mascot_tex.is_some();
        }
    }

    /// 사진 닫기 (그림 메모리도 놓음)
    pub(super) fn mascot_close(&mut self) {
        self.mascot_open = false;
        self.mascot_tex = None;
        self.mascot_clicks = 0;
    }

    /// 화면 전체를 어둡게 하고 가운데에 사진만. 아무 데나 누르거나 Esc 로 닫음. 소리·네트워크 없음
    fn mascot_overlay(&mut self, ctx: &egui::Context) {
        let Some(tex) = self.mascot_tex.clone() else {
            self.mascot_open = false;
            return;
        };
        let screen = ctx.content_rect();
        let mut close = false;
        egui::Area::new(egui::Id::new("hz-mascot")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(200));
            let [w, h] = tex.size();
            let avail = egui::vec2((rect.width() - 48.0).max(80.0), (rect.height() - 48.0).max(60.0));
            // 화면에 맞게 줄이기만 (화면 픽셀로 원본 800×600 보다 크게 키우지 않음 → 늘 또렷)
            let scale = (avail.x / w as f32).min(avail.y / h as f32).min(1.0 / ctx.pixels_per_point().max(0.25));
            let size = egui::vec2(w as f32 * scale, h as f32 * scale);
            let img_rect = egui::Rect::from_center_size(rect.center(), size);
            painter.rect_filled(img_rect.expand(6.0), 10.0, egui::Color32::WHITE);
            painter.image(tex.id(), img_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            if resp.clicked() {
                close = true;
            }
        });
        if close {
            self.mascot_close();
        }
    }


    pub(super) fn license_window(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.license_open {
            return;
        }
        let mut open = true;
        let mut save = false;
        let mut close = false;
        widgets::dialog(ctx, t!("오픈소스 라이선스"), 640.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    ui.label(RichText::new(t!("이 글은 실행 파일 안에 들어 있어요. 저장을 누르기 전에는 디스크에 파일을 만들지 않아요.")).color(p.subtext).size(12.5));
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(hamsooni_zip::notices::TEXT).size(11.5).family(egui::FontFamily::Monospace)).wrap());
                },
                |ui| {
                    let a = widgets::dialog_actions_with(
                        ui,
                        widgets::MainBtn::Primary(t!("저장…")),
                        &[],
                        Some(t!("닫기")),
                        widgets::DialogActionOpts { main_hover: Some(t!("고지 글을 텍스트 파일로 저장해요")), ..Default::default() },
                    );
                    save = a.main;
                    close = a.cancel;
                },
            );
        });
        if !open || close {
            self.license_open = false;
        }
        if save {
            if let Some(path) = super::nativedlg::FileDialog::new().set_file_name("THIRD-PARTY-NOTICES.txt").add_filter(t!("텍스트"), &["txt"]).save_file() {
                match std::fs::write(&path, hamsooni_zip::notices::TEXT) {
                    Ok(()) => {
                        self.set_notice(Notice {
                            details: None,
                            kind: NoticeKind::Ok,
                            title: t!("라이선스 고지를 저장했어요").into(),
                            lines: vec![t!("제3자 오픈소스 라이선스 안내를 저장했어요.").into()],
                            reveal: Some(path),
                        });
                        self.license_open = false;
                    }
                    Err(e) => self.error(t!("라이선스 고지를 저장하지 못했어요"), e.to_string()),
                }
            }
        }
    }


    pub(super) fn terms_window(&mut self, ctx: &egui::Context, _p: &Palette) {
        if !self.terms_open {
            return;
        }
        let mut open = true;
        let mut close = false;
        widgets::dialog(ctx, t!("이용 조건"), 560.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    ui.add(egui::Label::new(RichText::new(hamsooni_zip::terms::TEXT).size(13.0)).wrap());
                },
                |ui| {
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::None, &[], Some(t!("닫기")));
                    close = a.cancel;
                },
            );
        });
        if !open || close {
            self.terms_open = false;
        }
    }
}

#[cfg(test)]
mod wholog_mark_tests {
    use super::*;

    #[test]
    fn about_wholog_mark_px_picks_the_nearest_scale() {
        assert_eq!(about_wholog_mark_px(1.0), 20);
        assert_eq!(about_wholog_mark_px(1.25), 25);
        assert_eq!(about_wholog_mark_px(1.5), 30);
        assert_eq!(about_wholog_mark_px(2.0), 40);
    }

    #[test]
    fn wholog_marks_decode_at_the_scale_heights() {
        let sets: &[((u32, &[u8]), (u32, &[u8]))] = &[
            ((20, WHOLOG_MARK_20), (20, WHOLOG_MARK_DARK_20)),
            ((25, WHOLOG_MARK_25), (25, WHOLOG_MARK_DARK_25)),
            ((30, WHOLOG_MARK_30), (30, WHOLOG_MARK_DARK_30)),
            ((40, WHOLOG_MARK_40), (40, WHOLOG_MARK_DARK_40)),
        ];
        for ((h, light), (_, dark)) in sets {
            for bytes in [light, dark] {
                let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                    .expect("마크 PNG 를 읽어야 해요")
                    .to_rgba8();
                assert_eq!(img.height(), *h);
                assert!(img.width() > 0 && img.width() + 2 >= *h && img.width() <= *h);
            }
        }
    }
}

