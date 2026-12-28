//! 쉬운 모드 화면과 흐름, 아이콘에 끌어다 놓은 파일 처리.
//! 엔진·안전 검사는 일반 모드와 같다 (같은 압축·풀기·검사 함수를 부름). 여기서는 고르는 것만 줄인다.
use super::*;
use hamsooni_zip::settings::UiMode;
use hamsooni_zip::sizeguess;
use super::actions::{looks_split_part, split_sibling};

#[derive(Default)]
pub(super) struct EasyState {
    /// 압축하기 창 (형식·메일용만 고름)
    pub(super) pack: Option<EasyPack>,
    /// 압축 전에 묻기 (빈 공간·FAT32·메일)
    pub(super) q: Option<EasyQ>,
    /// 압축 파일을 놓았거나 두 번 눌러 열었을 때: 풀지 압축할지
    pub(super) choose: Option<Vec<PathBuf>>,
    /// 일반 모드에서 exe 아이콘에 압축 파일을 놓았을 때: 바로 풀지
    pub(super) icon_ask: Option<Vec<PathBuf>>,
    /// 지금 압축이 쉬운 모드에서 시작한 것 (검사 통과 시 「잘 끝났어요」)
    pub(super) compress_job: bool,
    /// 「살려 보기」를 누른 ZIP: 풀기 묶음이 끝나면 기존 ZIP 고치기를 시작
    pub(super) rescue_after: Option<PathBuf>,
}

impl EasyState {
    pub(super) fn asking(&self) -> bool {
        self.pack.is_some() || self.q.is_some() || self.choose.is_some() || self.icon_ask.is_some()
    }
}

pub(super) struct EasyPack {
    pub(super) inputs: Vec<PathBuf>,
    pub(super) sevenz: bool,
    pub(super) mail: bool,
}

pub(super) struct EasyQ {
    title: String,
    lines: Vec<String>,
    yes: String,
    go: EasyGo,
}

/// 압축 직전 확인을 차례로 (단계마다 문제가 있으면 묻고, 예를 누르면 다음 단계부터)
#[derive(Clone)]
pub(super) struct EasyGo {
    inputs: Vec<PathBuf>,
    out: PathBuf,
    sevenz: bool,
    mail: bool,
    split: Option<u64>,
    total: Option<u64>,
    step: u8,
}

/// 이 폴더에 새 파일을 만들 수 있는가 (실제로 작은 파일을 만들었다 지워 봄)
pub(super) fn writable_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".hamsooni-write-test-{}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 바탕 화면 (원본 옆에 저장할 수 없을 때). 폴더가 없으면 None — 홈에 몰래 두지 않고 부른 쪽이 어디에 둘지 묻는다
pub(super) fn desktop_dir() -> Option<PathBuf> {
    hamsooni_zip::localfs::place_path(hamsooni_zip::localfs::Place::Desktop).filter(|d| d.is_dir())
}

/// 결과를 둘 폴더: 첫 항목 옆, 안 되면 바탕 화면 (폴더가 없어도 그 자리를 돌려주고, 저장하기 전에 확인해서 묻는다)
pub(super) fn easy_out_dir(first: &Path) -> PathBuf {
    let dir = first.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    if writable_dir(&dir) {
        return dir;
    }
    hamsooni_zip::localfs::place_path(hamsooni_zip::localfs::Place::Desktop).unwrap_or(dir)
}

fn is_archive(p: &Path) -> bool {
    p.is_file() && hamsooni_zip::open::detect_kind(p).is_ok()
}

/// 이름은 압축 파일인데 읽지 못한 것 (권한이 없거나 다른 프로그램이 쓰는 중 등): (경로, 쉬운 말 이유).
/// 이런 파일을 압축 창으로 넘기면 왜 안 열리는지 알 수 없어서, 먼저 이유를 보여 준다
pub(super) fn unreadable_archive(paths: &[PathBuf]) -> Option<(PathBuf, String)> {
    paths.iter().find_map(|p| {
        if p.is_dir() || !hamsooni_zip::open::has_archive_ext(p) {
            return None;
        }
        match hamsooni_zip::open::detect_kind(p) {
            Err(hamsooni_zip::error::Error::Io(e)) => Some((p.clone(), hamsooni_zip::error::io_plain(&e))),
            _ => None,
        }
    })
}

/// 같이 놓인 둘째 이후 분할 조각은 빼고 (첫 조각 몫)
fn without_split_parts(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let firsts: Vec<PathBuf> = paths.iter().filter(|p| !looks_split_part(p)).cloned().collect();
    paths.into_iter().filter(|p| !split_sibling(p, &firsts)).collect()
}

/// 쉬운 모드에서 놓은 것 분류: 모두 압축 파일이면 Some(true) = 풀지 압축할지 묻기, 그 밖(섞임 포함)은 압축
pub(super) fn all_archives(paths: &[PathBuf]) -> bool {
    !paths.is_empty() && paths.iter().all(|p| is_archive(p))
}

impl App {
    pub(super) fn easy_on(&self) -> bool {
        self.settings.mode.is_easy()
    }

    /// 보기 메뉴·설정 창에서 모드 바꾸기 (안전 검사·엔진은 그대로, 화면만)
    pub(super) fn set_mode(&mut self, m: UiMode) {
        if self.settings.mode == m {
            return;
        }
        if self.lock_on(hamsooni_zip::lock::Scope::Mode) {
            self.lock_refuse(hamsooni_zip::lock::Scope::Mode);
            return;
        }
        let leaving_expert = self.settings.mode == UiMode::Expert && m != UiMode::Expert;
        self.settings.mode = m;
        // 모드에 따라 쓸 수 있는 코어 수가 달라짐 (일반·쉬운 32 까지)
        hamsooni_zip::zippar::set_user_threads(self.settings.threads_in_use() as usize);
        self.method = self.settings.zip_method_in_use();
        self.save_settings();
        diag::record("mode", &[("mode", Field::Tag(m.key()))]);
        if leaving_expert {
            if let Some(n) = super::batch3::mode_leave_expert_notice(&self.settings) {
                self.set_notice(n);
            }
        }
    }

    /// exe 아이콘·바탕 화면 바로 가기에 끌어다 놓은 파일 (인자만 옴). 압축 파일이면 알맞게(Smart) 풀기.
    /// 놓거나 연 것 중 읽지 못한 압축 파일이 있으면 이유를 보여 주고 true (그 다음 단계로 넘어가지 않음)
    pub(super) fn refuse_unreadable(&mut self, paths: &[PathBuf]) -> bool {
        let Some((p, why)) = unreadable_archive(paths) else { return false };
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
        self.set_notice(Notice { details: None, kind: NoticeKind::Error, title: t!("열지 못했어요").into(), lines: vec![name, why], reveal: None });
        true
    }

    pub(super) fn icon_drop(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.job.is_some() {
            return;
        }
        let paths = without_split_parts(paths);
        if self.refuse_unreadable(&paths) {
            return;
        }
        if all_archives(&paths) {
            if self.easy_on() {
                self.start_easy_extract(ctx, paths);
            } else {
                self.easy.icon_ask = Some(paths);
            }
        } else if self.easy_on() {
            self.easy_pack_open(paths);
        } else {
            // 압축 파일이 아닌 것(섞인 것 포함): 압축 창으로 물음
            self.compress_paths(ctx, paths);
        }
    }

    /// 파일 연결로 두 번 눌러 연 것 (`--open`). 일반 모드는 예전처럼 열어 보기, 쉬운 모드는 풀지 압축할지 묻기
    pub(super) fn open_args(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if self.easy_on() {
            self.easy_drop(ctx, paths);
        } else {
            self.handle_paths(ctx, paths);
        }
    }

    /// 쉬운 모드 화면에 놓은 것: 압축 파일만이면 풀지 압축할지 묻고, 섞였거나 일반 파일이면 압축
    pub(super) fn easy_drop(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.job.is_some() {
            self.note_drop_ignored(ctx, super::note_toast::DropWhy::Busy);
            return;
        }
        let paths = without_split_parts(paths);
        if self.refuse_unreadable(&paths) {
            return;
        }
        if all_archives(&paths) {
            self.easy.choose = Some(paths);
        } else {
            self.easy_pack_open(paths);
        }
    }

    pub(super) fn easy_pack_open(&mut self, inputs: Vec<PathBuf>) {
        let inputs: Vec<PathBuf> = inputs.into_iter().filter(|p| p.exists()).collect();
        if inputs.is_empty() {
            return;
        }
        self.easy.pack = Some(EasyPack { inputs, sevenz: false, mail: false });
    }

    /// 압축하기 창에서 [압축하기]: 저장 위치를 정하고 확인 단계로
    pub(super) fn easy_pack_start(&mut self, ctx: &egui::Context, pack: EasyPack) {
        let stem = hamsooni_zip::compress::default_stem(&pack.inputs, self.settings.name_date.then(hamsooni_zip::compress::today));
        // 설정의 저장 위치 (즐겨찾기면 그 폴더 — 먼저 확인하고, 없거나 쓸 수 없으면 묻기. 몰래 다른 곳에 두지 않음).
        // 매번 묻기·원본 폴더면 예전처럼 원본 옆(안 되면 바탕 화면). 묻는 창에서 고른 「이번만」이 있으면 그것
        use hamsooni_zip::savedest::SaveDefault;
        let target = self.save_once.take().unwrap_or_else(|| self.settings.save_default.clone());
        let dir = match target {
            SaveDefault::Folder(d) => {
                if let Err(kind) = hamsooni_zip::savedest::check(&d) {
                    self.save_problem = Some(super::savefolder::SaveProblem { dir: d, kind, resume: super::savefolder::Resume::Easy(pack), again: false, was_source: false });
                    return;
                }
                d
            }
            _ => {
                let d = easy_out_dir(&pack.inputs[0]);
                // 원본 옆이 아닌 바탕 화면이 없거나 쓸 수 없으면 다른 곳에 몰래 두지 않고 같은 묻는 창 (원본 옆은 이미 안 되는 곳이라 「이번만 원본과 같은 폴더에」는 숨김)
                if pack.inputs[0].parent() != Some(d.as_path()) {
                    if let Err(kind) = hamsooni_zip::savedest::check(&d) {
                        self.save_problem = Some(super::savefolder::SaveProblem { dir: d, kind, resume: super::savefolder::Resume::Easy(pack), again: false, was_source: true });
                        return;
                    }
                }
                d
            }
        };
        let ext = if pack.sevenz { "7z" } else { "zip" };
        // 덮어쓰지 않음: 이미 있으면 「이름 (2).zip」
        let out = hamsooni_zip::extract::unique_path(&dir, &format!("{stem}.{ext}"), false);
        let total = sizeguess::source_total(&pack.inputs, &[], Duration::from_secs(3));
        let go = EasyGo { inputs: pack.inputs, out, sevenz: pack.sevenz, mail: pack.mail, split: None, total, step: 0 };
        self.easy_go(ctx, go);
    }

    /// 확인 단계를 차례로: 0 빈 공간 → 1 FAT32 → 2 메일 → 시작
    fn easy_go(&mut self, ctx: &egui::Context, mut go: EasyGo) {
        let dir = go.out.parent().map(Path::to_path_buf).unwrap_or_default();
        loop {
            match go.step {
                0 => {
                    go.step = 1;
                    let free = platform::free_space_near(&dir);
                    if let (Some(total), Some(free)) = (go.total, free) {
                        if free < total {
                            self.easy.q = Some(EasyQ {
                                title: t!("저장 위치의 빈 공간이 모자랄 수 있어요").into(),
                                lines: vec![
                                    t!("원본 크기: {a0} · 남은 공간: {a1}", a0 = human_size(total), a1 = human_size(free)),
                                    t!("압축하면 보통 더 작아지지만, 모자라면 멈추고 만들던 파일은 지워요.").into(),
                                ],
                                yes: t!("그래도 압축하기").into(),
                                go,
                            });
                            return;
                        }
                    }
                }
                1 => {
                    go.step = 2;
                    let big = go.total.is_some_and(|t| t > hamsooni_zip::compress::SPLIT_FAT32);
                    if !go.mail && big && platform::is_fat32(&dir) {
                        let mut g = go.clone();
                        g.split = Some(hamsooni_zip::compress::SPLIT_FAT32);
                        self.easy.q = Some(EasyQ {
                            title: t!("이 드라이브는 한 파일을 4 GB까지만 담을 수 있어요").into(),
                            lines: vec![t!("USB 메모리 등에서 쓰는 FAT32 드라이브예요. 4 GB씩 나눠 만들면 담을 수 있어요.").into()],
                            yes: t!("4 GB씩 나눠 만들기").into(),
                            go: g,
                        });
                        return;
                    }
                }
                2 => {
                    go.step = 3;
                    if go.mail {
                        // 일반 모드 메일용과 같은 조각 크기 (고른 메일 서비스: 10MB급 9MB / 지메일·아웃룩 13MB)
                        let piece = self.settings.mail_kind().piece();
                        let over = go.total.is_none_or(|t| t > piece);
                        if over {
                            let mut g = go.clone();
                            g.split = Some(piece);
                            let lines = match go.total {
                                Some(t) => vec![t!("최대 {a0}개 조각(메일 {a0}통)으로 나눠 만들어요. 실제 개수는 다 만든 뒤 알려 드려요.", a0 = sizeguess::max_parts(t, piece))],
                                None => vec![t!("{a0} MB 조각으로 나눠 만들어요. 실제 개수는 다 만든 뒤 알려 드려요.", a0 = piece >> 20)],
                            };
                            self.easy.q = Some(EasyQ { title: t!("메일 한 통에 다 들어가지 않을 수 있어요 (조각 {a0} MB 기준)", a0 = piece >> 20), lines, yes: t!("나눠 만들기").into(), go: g });
                            return;
                        }
                    }
                }
                _ => break,
            }
        }
        self.easy_run(ctx, go);
    }

    fn easy_run(&mut self, ctx: &egui::Context, go: EasyGo) {
        let s = &self.settings;
        let opts = CompressOptions {
            format: if go.sevenz { Format::SevenZ } else { Format::Zip },
            // ZIP 은 어디서나 열리게 Deflate. 7Z 는 기본 방식
            method: Method::Deflate,
            level: Level::Normal,
            solid: true,
            split_bytes: go.split,
            clean_info: s.clean_opts(),
            fast: s.fast,
            threads: s.threads_in_use() as usize,
            keep_compressed: s.keep_compressed,
            // 쉬운 모드는 늘 끝까지 풀어 보며 확인 (확인한 뒤에만 「잘 끝났어요」)
            verify: true,
            ..Default::default()
        };
        self.split_note = go.split.map(|_| go.mail);
        self.easy.compress_job = true;
        self.run_compress(ctx, go.inputs, go.out, opts);
    }

    /// 풀기 묶음이 끝난 뒤 「살려 보기」 ZIP 고치기 시작
    pub(super) fn easy_tick(&mut self, ctx: &egui::Context) {
        if self.job.is_none() && self.batch.is_none() && self.confirm.is_none() {
            if let Some(f) = self.easy.rescue_after.take() {
                self.start_repair(ctx, f);
            }
        }
    }

    // ------------------------------------------------------------ 화면

    /// 쉬운 모드 가운데 화면: 햄순이 그림, 큰 [압축하기]·[풀기], 끌어다 놓는 칸
    pub(super) fn easy_home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let busy = self.job.is_some();
        let mut pick_files = false;
        let mut pick_folder = false;
        let mut pick_arcs = false;
        let mut to_normal = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.06).max(8.0));
                widgets::hamster(ui, 96.0);
                ui.add_space(6.0);
                ui.label(RichText::new(t!("무엇을 할까요?")).size(22.0).strong());
                ui.add_space(12.0);
                let bw = 210.0;
                let bh = 64.0;
                let row_w = bw * 2.0 + 16.0;
                ui.allocate_ui_with_layout(egui::vec2(row_w, bh), Layout::left_to_right(Align::Center), |ui| {
                    let b = egui::Button::new(RichText::new(t!("📦 압축하기")).size(20.0).strong().color(p.on_accent())).fill(p.accent).corner_radius(CornerRadius::same(14)).min_size(egui::vec2(bw, bh));
                    if crate::widgets::add_enabled(ui, !busy, b).on_hover_text(t!("파일을 골라 압축 파일 하나로 묶어요")).clicked() {
                        pick_files = true;
                    }
                    ui.add_space(16.0);
                    let b = egui::Button::new(RichText::new(t!("📂 풀기")).size(20.0).strong().color(p.on_accent())).fill(p.accent).corner_radius(CornerRadius::same(14)).min_size(egui::vec2(bw, bh));
                    if crate::widgets::add_enabled(ui, !busy, b).on_hover_text(t!("압축 파일을 골라 원본 옆에 풀어요")).clicked() {
                        pick_arcs = true;
                    }
                });
                ui.add_space(4.0);
                if crate::widgets::add_enabled(ui, !busy, egui::Button::new(RichText::new(t!("폴더를 압축하려면 여기를 누르세요")).color(p.subtext)).frame(false)).clicked() {
                    pick_folder = true;
                }
                ui.add_space(14.0);
                // 끌어다 놓는 칸
                let w = row_w.min(ui.available_width() - 8.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 110.0), Sense::hover());
                ui.painter().rect(rect, CornerRadius::same(16), p.card, Stroke::new(2.0, p.border), egui::StrokeKind::Inside);
                let mut job = egui::text::LayoutJob::simple(t!("압축 파일은 풀지 압축할지 물어보고, 다른 파일·폴더는 압축해요").to_string(), egui::FontId::proportional(14.0), p.subtext, w - 24.0);
                job.halign = Align::Center;
                let g = ui.painter().layout_job(job);
                ui.painter().galley(egui::pos2(rect.center().x, rect.center().y - g.size().y / 2.0), g, p.subtext);
                ui.add_space(12.0);
                ui.label(RichText::new(t!("결과는 원본 옆에 저장돼요. 원본은 그대로 둬요.")).color(p.subtext));
                ui.add_space(6.0);
                if ui.add(egui::Button::new(RichText::new(t!("일반 모드로 바꾸기")).color(p.accent)).frame(false)).clicked() {
                    to_normal = true;
                }
            });
        });
        if pick_files {
            if let Some(fs) = super::nativedlg::FileDialog::new().set_title(t!("압축할 파일 선택")).pick_files() {
                self.easy_pack_open(fs);
            }
        }
        if pick_folder {
            if let Some(d) = super::nativedlg::FileDialog::new().set_title(t!("압축할 폴더 선택")).pick_folder() {
                self.easy_pack_open(vec![d]);
            }
        }
        if pick_arcs {
            if let Some(fs) = super::nativedlg::FileDialog::new().set_title(t!("풀 압축 파일 고르기")).add_filter(t!("모든 압축 파일"), ALL_EXTS).add_filter(t!("모든 파일"), &["*"]).pick_files() {
                self.start_easy_extract(ctx, without_split_parts(fs));
            }
        }
        if to_normal {
            self.set_mode(UiMode::Normal);
        }
    }

    /// 쉬운 모드 창들 + 아이콘에 놓은 압축 파일 묻기
    pub(super) fn easy_windows(&mut self, ctx: &egui::Context, p: &Palette) {
        self.easy_choose_window(ctx, p);
        self.easy_pack_window(ctx, p);
        self.easy_q_window(ctx, p);
        self.icon_ask_window(ctx, p);
    }

    fn easy_choose_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(paths) = self.easy.choose.take() else { return };
        let (mut ex, mut pack, mut no) = (false, false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("어떻게 할까요?"), 440.0).open(&mut open).show(ctx, |ui| widgets::dialog_fit_body(ui, |ui| {
            let first = paths[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.label(RichText::new(if paths.len() == 1 { first } else { t!("압축 파일 {a0}개", a0 = paths.len()) }).strong());
            ui.label(RichText::new(t!("원본은 그대로 둬요.")).color(p.subtext));
            ui.add_space(4.0);
            let one = paths.len() == 1;
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(if one { t!("풀기") } else { t!("모두 풀기") }), &[(t!("새 압축 파일로 만들기"), true)], Some(t!("취소")));
            ex = a.main;
            pack = a.extra == Some(0);
            no = a.cancel;
        }));
        if ex {
            self.start_easy_extract(ctx, paths);
        } else if pack {
            self.easy_pack_open(paths);
        } else if open && !no {
            self.easy.choose = Some(paths);
        }
    }

    fn easy_pack_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut pack) = self.easy.pack.take() else { return };
        let (mut go, mut no) = (false, false);
        let mut open = true;
        let dir = easy_out_dir(&pack.inputs[0]);
        let beside = pack.inputs[0].parent().is_some_and(|d| d == dir);
        let (save_default, save_folders) = (self.settings.save_default.clone(), self.settings.save_folders.clone());
        // 메일 서비스 (일반 모드와 같은 설정을 함께 씀)
        let mut mail_kind = self.settings.mail_kind();
        widgets::dialog(ctx, t!("압축하기"), 460.0).open(&mut open).show(ctx, |ui| {
            widgets::dialog_scroll_footer(
                ui,
                |ui| {
                    let first = pack.inputs[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.label(RichText::new(if pack.inputs.len() == 1 { first } else { t!("{name} 외 {a0}개", name = first, a0 = pack.inputs.len() - 1) }).strong());
                    let place = match &save_default {
                        hamsooni_zip::savedest::SaveDefault::Folder(d) => hamsooni_zip::savedest::name_of(&save_folders, d).map(str::to_string).unwrap_or_else(|| d.display().to_string()),
                        _ if beside => t!("원본 옆").to_string(),
                        _ => t!("바탕화면 (원본 옆에는 저장할 수 없어요)").to_string(),
                    };
                    ui.label(RichText::new(t!("저장 위치: {a0}", a0 = place)).color(p.subtext));
                    ui.add_space(8.0);
                    ui.label(RichText::new(t!("어떤 형식으로 만들까요?")).strong());
                    ui.radio_value(&mut pack.sevenz, false, t!("ZIP (어느 PC에서나 열려요)"));
                    ui.radio_value(&mut pack.sevenz, true, t!("7Z (더 작게 만들어요)"));
                    if pack.sevenz {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(t!("탐색기에서 안 열릴 수 있어요. 잘 모르겠으면 ZIP을 고르세요.")).color(p.subtext)).wrap());
                            widgets::info_mark(ui, t!("윈도우 11 최근 버전은 암호 없는 7Z를 탐색기에서 열 수 있어요. 그 앞 윈도우나 암호가 걸린 7Z는 압축 프로그램이 필요해요. 잘 모르겠으면 ZIP을 고르세요."));
                        });
                    }
                    ui.add_space(6.0);
                    widgets::on_off_row(ui, &mut pack.mail, t!("메일로 보낼 거예요"));
                    if pack.mail {
                        use hamsooni_zip::settings::MailKind;
                        ui.radio_value(&mut mail_kind, MailKind::Small10, t!("네이버 등 일반 첨부 10 MB (조각 9 MB)"));
                        ui.radio_value(&mut mail_kind, MailKind::Big20, t!("지메일·아웃룩 (조각 13 MB)"));
                        ui.add(egui::Label::new(RichText::new(t!("메일 한 통에 들어가지 않으면 나눌지 물어볼게요.")).color(p.subtext)).wrap());
                    }
                },
                |ui| {
                    let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("압축하기")), &[], Some(t!("취소")));
                    go = a.main;
                    no = a.cancel;
                },
            )
        });
        if mail_kind != self.settings.mail_kind() {
            self.settings.mail = Some(mail_kind);
            self.save_settings();
        }
        if go {
            self.easy_pack_start(ctx, pack);
        } else if open && !no {
            self.easy.pack = Some(pack);
        }
    }

    fn easy_q_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(q) = self.easy.q.take() else { return };
        let (mut yes, mut no) = (false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("확인해 주세요"), 440.0).open(&mut open).show(ctx, |ui| widgets::dialog_fit_body(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(&q.title).strong()).wrap());
            for l in &q.lines {
                ui.add(egui::Label::new(RichText::new(l).color(p.subtext)).wrap());
            }
            ui.add_space(4.0);
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(&q.yes), &[], Some(t!("취소")));
            if a.main {
                yes = true;
            }
            if a.cancel {
                no = true;
            }
        }));
        if yes {
            self.easy_go(ctx, q.go);
        } else if !open || no {
            self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: t!("압축하지 않았어요").into(), lines: vec![], reveal: None });
        } else {
            self.easy.q = Some(q);
        }
    }

    /// 일반 모드: exe 아이콘·바로 가기에 압축 파일을 놓았을 때 — 바로 풀지(기본) 열어 볼지
    fn icon_ask_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(paths) = self.easy.icon_ask.take() else { return };
        let (mut ex, mut view, mut no) = (false, false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("어떻게 할까요?"), 460.0).open(&mut open).show(ctx, |ui| widgets::dialog_fit_body(ui, |ui| {
            let first = paths[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.label(RichText::new(if paths.len() == 1 { first } else { t!("압축 파일 {a0}개", a0 = paths.len()) }).strong());
            ui.label(RichText::new(t!("압축 파일 옆에 알맞게 풀어요 (폴더가 두 겹으로 생기지 않게, 같은 이름이 있으면 (2)를 붙여요)")).color(p.subtext));
            let extras = if paths.len() == 1 { vec![(t!("열어 보기"), true)] } else { vec![] };
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("바로 풀기")), &extras, Some(t!("취소")));
            ex = a.main;
            view = a.extra == Some(0);
            no = a.cancel;
        }));
        if ex {
            self.start_batch(ctx, paths, hamsooni_zip::extract::Mode::Smart);
        } else if view {
            self.open_path(ctx, paths[0].clone());
        } else if open && !no {
            self.easy.icon_ask = Some(paths);
        }
    }

    /// 보기 메뉴 안 「모드」 고르기 (전문가 모드는 아직 화면이 없어 숨김)
    pub(super) fn mode_menu(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.label(RichText::new(t!("모드")).color(p.subtext));
        let mut m = self.settings.mode;
        let old = m;
        // 첫 실행·설정과 같은 이름 세 개
        let modes = [
            (UiMode::Easy, t!("쉬운 모드")),
            (UiMode::Normal, t!("일반 모드")),
            (UiMode::Expert, t!("상세 모드")),
        ];
        for (v, label) in modes {
            if ui.add(egui::Button::selectable(m == v, label)).clicked() {
                m = v;
            }
        }
        if m != old {
            self.set_mode(m);
        }
    }
}
