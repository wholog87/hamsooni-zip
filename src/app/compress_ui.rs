//! 압축 설정 창 (app.rs 에서 그대로 옮김)
use super::*;
use hamsooni_zip::sizeguess::{self, Estimate};

/// plan2 3: 결과 크기 가늠 (고른 값이 바뀌면 다시, 3초 넘으면 포기, 압축을 시작하거나 창을 닫으면 멈춤)
#[derive(Default)]
pub(super) struct EstState {
    key: Option<(Format, Method, Level, bool, bool)>,
    ctl: Option<Control>,
    rx: Option<Receiver<Option<Estimate>>>,
    /// None = 아직, Some(None) = 포기
    pub result: Option<Option<Estimate>>,
    /// 화면 시험용: 다시 가늠하지 않음
    pub frozen: bool,
}

impl EstState {
    pub(super) fn cancel(&mut self) {
        if let Some(c) = self.ctl.take() {
            c.cancel();
        }
        self.rx = None;
    }
    pub(super) fn running(&self) -> bool {
        self.rx.is_some()
    }
    /// 화면 시험용: 가늠 중인 것처럼 멈춰 둠
    pub(super) fn fake_running(&mut self) {
        self.frozen = true;
        self.rx = Some(channel().1);
    }
}

impl Drop for EstState {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl PendingCompress {
    pub(super) fn split_bytes(&self) -> Option<u64> {
        match self.split {
            SplitChoice::None => None,
            SplitChoice::Email => Some(self.mail.piece()),
            SplitChoice::Mb10 => Some(10u64 << 20),
            SplitChoice::Mb100 => Some(100u64 << 20),
            SplitChoice::Fat32 => Some(hamsooni_zip::compress::SPLIT_FAT32),
            SplitChoice::Custom => self.custom_mb.trim().parse::<u64>().ok().filter(|m| *m > 0).map(|m| m.saturating_mul(1 << 20)),
        }
    }

    /// 고른 값이 바뀌었으면 다시 가늠 시작, 끝났으면 받기
    pub(super) fn update_estimate(&mut self, threads: usize) {
        if self.est.frozen || self.convert_from.is_some() {
            return;
        }
        let method = if self.format == Format::Zip { self.method } else { Method::Deflate };
        let key = (self.format, method, self.level, self.solid, self.dev_exclude);
        if self.est.key != Some(key) {
            self.est.cancel();
            self.est.key = Some(key);
            self.est.result = None;
            let ctl = Control::new();
            let (tx, rx) = channel();
            let (inputs, c, solid) = (self.inputs.clone(), ctl.clone(), self.solid);
            let exclude: Vec<PathBuf> = if self.dev_exclude { self.dev.iter().map(|d| d.abs.clone()).collect() } else { Vec::new() };
            let (f, l) = (self.format, self.level);
            let ok = std::thread::Builder::new()
                .name("hz-size-guess".into())
                .spawn(move || {
                    platform::lower_current_thread_priority();
                    let _ = tx.send(sizeguess::estimate_ex(&inputs, &exclude, f, method, l, solid, threads, &c, sizeguess::TIME_LIMIT));
                })
                .is_ok();
            if ok {
                self.est.ctl = Some(ctl);
                self.est.rx = Some(rx);
            } else {
                self.est.result = Some(None);
            }
        }
        if let Some(rx) = &self.est.rx {
            match rx.try_recv() {
                Ok(r) => {
                    self.est.result = Some(r);
                    self.est.rx = None;
                    self.est.ctl = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.est.result = Some(None);
                    self.est.rx = None;
                }
            }
        }
    }
}

/// 가늠 글을 검사하기 스위치 옆에 두는 데 필요한 남은 폭
const ESTIMATE_BESIDE_MIN_W: f32 = 200.0;

/// 가늠 결과 줄들 (창 아래, 시작 단추 위)
struct EstView {
    result: Option<Option<Estimate>>,
    running: bool,
    split: Option<u64>,
    send: bool,
    /// 메일 한 통에 들어가는지 볼 기준 (고른 메일 서비스의 조각 크기)
    mail_piece: u64,
}

/// 가늠 줄에 보일 글이 있는지 (없으면 검사하기 스위치를 왼쪽 끝에서 시작해 위 줄과 맞춤)
fn estimate_has_lines(v: &EstView) -> bool {
    v.result.is_some() || v.running
}

fn estimate_lines(ui: &mut egui::Ui, p: &Palette, v: &EstView) {
    match &v.result {
        None if v.running => {
            ui.label(RichText::new(hamsooni_zip::tone::say(&hamsooni_zip::tone::Moment::Estimating)).small().color(p.subtext));
        }
        Some(Some(e)) => {
            let mut s = format!("📏 {}", sizeguess::line(e));
            if let Some(b) = v.split {
                s = format!("{s} · {}", t!("조각 약 {a0}개", a0 = e.high.div_ceil(b.max(1)).max(1)));
            }
            ui.add(egui::Label::new(RichText::new(s).color(p.text)).wrap()).on_hover_text(if e.kind_only { t!("파일이 아주 많거나 클라우드에만 있는 파일이 있어서 종류만 보고 가늠했어요 (±30%)") } else { t!("큰 파일 몇 개의 일부를 시험으로 압축해 보고 가늠했어요. 실제 크기와 조금 다를 수 있어요") });
            if v.split.is_none() && !v.send && e.low > v.mail_piece {
                ui.add(egui::Label::new(RichText::new(t!("메일 한 통에 안 들어갈 것 같아요 (조각 {a0} MB 기준). 「📮 보내기 좋게」로 나눠 보세요", a0 = v.mail_piece >> 20)).small().color(p.subtext)).wrap());
            }
            if e.media_heavy {
                ui.add(egui::Label::new(RichText::new(t!("사진·영상·압축 파일은 이미 압축돼 있어서 거의 줄지 않아요")).small().color(p.subtext)).wrap());
            }
        }
        Some(None) => {
            ui.add(egui::Label::new(RichText::new(t!("크기를 미리 가늠하지 못했어요")).small().color(p.subtext)).wrap())
                .on_hover_text(t!("정해 둔 시간 안에 가늠이 끝나지 않았어요. 압축하는 데에는 영향이 없어요"));
        }
        None => {}
    }
}

/// 칸을 펼쳐 둘 수 있는 가장 좁은 화면 폭(점). 창 800 + 여백
pub(super) const IDEA_MIN_SCREEN_W: f32 = 840.0;
/// 칸을 펼친 압축 창 폭 (예전 800 — 칸이 한 줄에 몇 글자 안 들어가 좁아 보였음)
pub(super) const IDEA_DLG_W: f32 = 1000.0;
/// 칸은 창 안쪽 폭의 36% (240~360점), 나머지가 왼쪽 설정 (왼쪽은 380점 아래로 줄이지 않음).
/// 가운데 구분선·여백 17점은 `widgets::dialog_split_scroll_footer` 몫
pub(super) const IDEA_SPLIT_GAP: f32 = 17.0;
pub(super) fn split_left_w(total_w: f32) -> f32 {
    let right = (total_w * 0.36).clamp(240.0, 360.0);
    (total_w - right - IDEA_SPLIT_GAP).max(380.0).min(total_w)
}

/// 켜 둔 중요한 선택·검사하기는 접거나 스크롤하지 않고 시작 단추 위에 둠
/// 압축 창 아래 고정 줄 스위치들이 함께 쓰는 글 칸 (글 왼쪽 끝·스위치 세로 줄을 맞춤)
fn toggle_col() -> egui::Id {
    egui::Id::new("hz-compress-foot-toggles")
}

fn pinned_choices(ui: &mut egui::Ui, p: &Palette, pc: &mut PendingCompress, sfx_allowed: bool) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let tar = pc.format.is_tar();
    let pw_on = !tar && pc.use_pw;
    if pw_on && pc.format == Format::Zip && !pc.sfx && !pc.ai_zip {
        if widgets::on_off_row_column(ui, &mut pc.zip_crypto, t!("윈도우 탐색기에서도 열리게 (옛 방식 암호)"), toggle_col()).changed() && pc.zip_crypto && pc.method == Method::Zstd {
            // 탐색기는 Zstd 를 못 여니 Deflate 로
            pc.method = Method::Deflate;
        }
        if pc.zip_crypto {
            ui.add(egui::Label::new(RichText::new(t!("⚠ 옛 방식 암호는 AES-256 보다 훨씬 약해서 쉽게 뚫릴 수 있어요. 중요한 파일에는 쓰지 마세요.")).small().color(p.danger)).wrap());
        }
    }
    if pc.format == Format::Zip && !pc.ai_zip && pc.split == SplitChoice::None && (sfx_allowed || pc.sfx) {
        // 스위치 세로 줄 맞춤(0f53012 쪽) + 겹치지 않는 풍선 글(배치 6fe4c8e 쪽: 이름을 다시 적지 않음)
        widgets::on_off_row_column(ui, &mut pc.sfx, t!("자동 풀기 exe 로 만들기"), toggle_col()).on_hover_text(t!("받는 사람이 아무 프로그램 없이 더블클릭으로 풀어요 · 약 10 MB가 더 늘어요"));
        if pc.sfx {
            ui.add(egui::Label::new(RichText::new(t!("자동 풀기 파일을 보내면, 받는 사람 PC에서 경고가 뜰 수 있어요. 보낼 때 상대방에게 미리 알려 주세요.")).small().color(p.subtext)).wrap());
            ui.add(egui::Label::new(RichText::new(t!("지메일 등 여러 메일은 exe와 exe가 든 압축 파일을 막아요.")).small().color(p.subtext)).wrap());
        }
    }
    // 검사하기는 가늠 줄과 한 줄에 두어, 본문(메일·암호) 자리를 덜 먹게
    // 옛 방식 암호는 위 스위치 이름에 이미 있으므로, AES-256 일 때만 새 정보(잊으면 되찾을 수 없음)를 적는다
    if pw_on && !(pc.format == Format::Zip && pc.zip_crypto && !pc.sfx) {
        ui.add(egui::Label::new(RichText::new(t!("🔒 AES-256 · 잊은 암호는 되찾을 수 없어요")).small().color(p.subtext)).wrap());
    }
}

impl App {

    /// 압축 설정 창
    pub(super) fn compress_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut pc) = self.pending.take() else { return };
        // plan2 3: 결과 크기 가늠 (빠른 압축이면 압축과 같은 일꾼 수로 시간을 셈)
        pc.update_estimate(if pc.fast { hamsooni_zip::zippar::default_threads() } else { 1 });
        if pc.est.running() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        pc.send = mail_ready(&pc);
        let est_view = EstView { result: pc.est.result.clone(), running: pc.est.running(), split: pc.split_bytes(), send: pc.send, mail_piece: pc.mail.piece() };
        let mut go = false;
        let mut cancel = false;
        let mut keep_open = true;
        let tar = pc.format.is_tar();
        let pw_on = !tar && pc.use_pw;
        let pw_confirm = self.settings.pw_confirm;
        // 「암호 두 번 확인」이 켜져 있을 때만 확인 칸을 비교 (길이 제한은 두지 않음)
        let mismatch = pw_on && pw_confirm && pc.pw.0 != pc.pw2.0;
        let pw_empty = pw_on && pc.pw.0.is_empty();
        let mut help_topic: Option<&'static str> = None;
        let split_bad = !tar && pc.split == SplitChoice::Custom && pc.custom_mb.trim().parse::<u64>().map_or(true, |m| m == 0);
        // 일반 모드의 「햄순이 생각 」 칸 (접으면 창이 원래 폭)
        let normal_screen = !self.settings.mode.is_easy();
        // 창이 좁으면( 칸까지 둘 폭이 없으면) 칸은 저절로 접고 펼치기 단추도 숨김 (설정은 그대로 — 넓히면 다시 보임).
        // 예전엔 좁은 창에서 왼쪽 설정이 왼쪽 끝에서 잘렸음
        let idea_fits = ctx.content_rect().width() >= IDEA_MIN_SCREEN_W;
        let idea_open = normal_screen && self.settings.idea_pane && idea_fits;
        let idea_before = idea_open;
        // 접힘 460 → 560 (좁은 화면에서 내용이 460 보다 넓어 창만 커지고 분홍 제목 띠가 460 에 머물렀음)
        let dlg_w = if idea_open { IDEA_DLG_W } else { 560.0 };
        let converting = pc.convert_from.is_some();
        let save_folders = self.settings.save_folders.clone();
        let ask_place = pc.save_to == hamsooni_zip::savedest::SaveDefault::Ask;
        let sfx_allowed = self.sfx_allowed();
        // 전문가 모드면 엔진 설정·코어 수·명령줄 미리 보기 (엔진·안전 검사는 모든 모드가 같음)
        let expert = self.settings.mode == hamsooni_zip::settings::UiMode::Expert;
        let mut thr = self.settings.threads;
        let thr_before = thr;
        let verify_before = self.settings.verify_after;
        let verify = std::cell::RefCell::new(verify_before);
        // 칸이 펼쳐져 있으면 왼쪽 설정과 오른쪽 칸이 따로 스크롤 (예전엔 한 덩어리로 같이 움직이고 오른쪽 위가 비어 보였음)
        let split = idea_open;
        let idea_open = std::cell::RefCell::new(idea_open);
        // 누른 구역 제목은 창이 열려 있는 동안 기억한다 (예전엔 매 화면 새로 만들어, 눌러도 다음 화면에 풀렸음).
        // 화면 찍기에서는 처음에 「형식」을 눌러 둔 상태로 설명을 보여 준다.
        let focus_id = egui::Id::new("hz-compress-idea-focus");
        let shot_focus = if std::env::var_os("HZ_UI_SHOW").is_some() && std::env::var("HZ_MOCK_IDEA").as_deref() != Ok("none") { Some(super::idea::Section::Format) } else { None };
        let idea_focus = std::cell::RefCell::new(ctx.data(|d| d.get_temp::<Option<super::idea::Section>>(focus_id)).unwrap_or(shot_focus));
        let pc = std::cell::RefCell::new(pc);
        widgets::dialog(ctx, if pc.borrow().convert_from.is_some() { t!("형식 변환") } else { t!("압축 설정") }, dlg_w).open(&mut keep_open).show(ctx, |ui| {
            // 창 폭(제목 줄)을 넘지 않게 — 좁은 화면에서 본문이 제목 줄보다 넓어지던 것
            let total_w = ui.available_width().min(widgets::dialog_limits(ui.ctx(), dlg_w).0 - 12.0);
            let left_w = if split { split_left_w(total_w) } else { total_w };
            let top = |ui: &mut egui::Ui| {
            if ui.ctx().content_rect().height() <= 450.0 {
                ui.spacing_mut().item_spacing.y = 2.0;
            }
            let mut pc_g = pc.borrow_mut();
            let pc = &mut *pc_g;
            if normal_screen && !*idea_open.borrow() && idea_fits {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if ui.small_button(t!("💡 햄순이 생각")).on_hover_text(t!("💡 칸 펼치기")).clicked() {
                        *idea_open.borrow_mut() = true;
                    }
                });
            }
            let n = pc.inputs.len();
            let first = super::base_name(&pc.inputs[0]);
            if pc.convert_from.is_some() {
                ui.label(RichText::new(if pc.sfx { t!("🛠 {first} → 자동 풀기 exe", first = first) } else { t!("🔁 {first} → 다른 형식으로 변환", first = first) }).strong());
                ui.label(RichText::new(t!("원본은 그대로 두고, 새 파일을 따로 만들어요")).color(p.subtext));
            } else {
                // 긴 경로 대신 이름을 크게, 들어 있는 폴더는 아래에 작게 (한 줄, 넘치면 … · 올리면 전체)
                ui.add(egui::Label::new(RichText::new(if n == 1 { t!("📦 {first} 압축", first = first) } else { t!("📦 {first} 외 {a0}개 압축", first = first, a0 = n - 1) }).size(17.0).strong()).wrap());
                let folder = super::folder_part(&pc.inputs[0]);
                if !folder.is_empty() {
                    ui.add(egui::Label::new(widgets::path_rich(t!("원본 위치: {a0}", a0 = &folder)).small().color(p.subtext)).truncate()).on_hover_text(widgets::path_rich(pc.inputs[0].display().to_string()));
                }
            }
            // 저장 위치 칩 (원본과 같은 폴더 · 즐겨찾기 · 다른 곳…). 처음 값은 설정의 기본값
            super::savefolder::save_chips(ui, p, &mut pc.save_to, &save_folders, Some(&mut *idea_focus.borrow_mut()));
            // 형식을 제목과 같은 줄에 두어, 작은 화면에서 ZIP/7Z 칸이 아래 단추에 가리지 않게 함
            // 여백을 크게 두면 작은 화면에서 다음 줄 TAR 고르기가 반만 잘린다
            widgets::dialog_section(ui, p.text, None, false);
            let tar_text: String = match pc.format {
                Format::TarGz => "TAR.GZ".into(),
                Format::TarXz => "TAR.XZ".into(),
                Format::TarZst => "TAR.ZST".into(),
                Format::Tar => t!("TAR (묶기만)").to_string(),
                _ => t!("TAR 계열").to_string(),
            };
            let need = widgets::combo_w(ui, ui.spacing().combo_width.max(140.0), &tar_text);
            let add_tar = |ui: &mut egui::Ui, pc: &mut PendingCompress, p: &Palette, tar_text: &str, need: f32| {
                egui::ComboBox::from_id_salt("tarfmt").width(need).selected_text(RichText::new(tar_text).color(p.text)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pc.format, Format::TarGz, "TAR.GZ");
                    ui.selectable_value(&mut pc.format, Format::TarXz, "TAR.XZ");
                    ui.selectable_value(&mut pc.format, Format::TarZst, "TAR.ZST");
                    ui.selectable_value(&mut pc.format, Format::Tar, t!("TAR (묶기만)"));
                });
                if pc.use_pw {
                    batch3::recommend_badge(ui, p);
                }
            };
            let mut tar_next = false;
            ui.horizontal_wrapped(|ui| {
                super::idea::title(ui, p, &mut idea_focus.borrow_mut(), super::idea::Section::Format);
                if ui.selectable_label(pc.format == Format::Zip, t!("ZIP (어디서나 열림)")).clicked() && pc.format != Format::Zip {
                    pc.format = Format::Zip;
                    pc.ai_zip = false;
                }
                // 7Z 보안 모드 = 7Z + AES-256 + 파일 이름 암호화
                let secure = pc.format == Format::SevenZ && pc.use_pw && pc.hide_names;
                if ui.selectable_label(pc.format == Format::SevenZ && !secure, t!("7Z (더 작게)")).clicked() {
                    pc.format = Format::SevenZ;
                    if pc.use_pw {
                        pc.hide_names = false;
                    }
                }
                // 줄이 모자라면(긴 언어·큰 글자) 다음 줄로 내려가도록 묶지 않고 바로 놓는다
                if ui.selectable_label(secure, t!("🔒 7Z 암호+이름 숨김")).on_hover_text(t!("7Z 보안 모드: 7Z + AES-256 암호 + 파일 이름 암호화")).clicked() {
                    pc.format = Format::SevenZ;
                    pc.use_pw = true;
                    pc.hide_names = true;
                }
                // 남은 폭이 모자라면 다음 줄에 폭을 정해 두어, 좁은 자리에 칙칙하게 붙지 않게 함
                if widgets::row_room(ui) >= need {
                    add_tar(ui, pc, p, &tar_text, need);
                } else {
                    tar_next = true;
                }
            });
            if tar_next {
                ui.horizontal(|ui| {
                    add_tar(ui, pc, p, &tar_text, need);
                });
            }
            };
            let mut body = |ui: &mut egui::Ui, right: bool| {
            let mut pc_g = pc.borrow_mut();
            let pc = &mut *pc_g;
            if right {
                super::idea::pane(ui, p, pc, &mut idea_open.borrow_mut(), *idea_focus.borrow());
                return;
            }
            let ai = pc.format == Format::Zip && pc.ai_zip;
            // 방식·강도를 한 줄로 (이름은 고르는 칸 왼쪽에). 목차 ZIP은 ZIP 방식 고르기 안에 둔다 (형식 줄이 늘지 않게)
            ui.horizontal_wrapped(|ui| {
                let gap = ui.spacing().item_spacing.x;
                if pc.format == Format::Zip {
                    let method_text = match pc.method {
                        _ if ai => t!("목차 ZIP"),
                        Method::Zstd => t!("Zstd (빠르고 작게)"),
                        Method::Deflate => t!("Deflate (어디서나 열림)"),
                        Method::Store => t!("저장만 (압축 안 함)"),
                    };
                    let need = widgets::button_text_w(ui, t!("방식")) + gap + widgets::combo_w(ui, 190.0, method_text);
                    widgets::wrap_for(ui, need);
                    super::idea::title(ui, p, &mut idea_focus.borrow_mut(), super::idea::Section::Method);
                    egui::ComboBox::from_id_salt("method").width(190.0).selected_text(method_text).show_ui(ui, |ui| {
                        for (m, label) in [(Method::Deflate, t!("Deflate (어디서나 열림)")), (Method::Zstd, t!("Zstd (빠르고 작게)")), (Method::Store, t!("저장만 (압축 안 함)"))] {
                            if ui.selectable_label(!ai && pc.method == m, label).clicked() {
                                pc.method = m;
                                pc.ai_zip = false;
                            }
                        }
                        // 목차 ZIP: 표준 ZIP 이라 어디서나 풀리고, 맨 앞 목차 파일(AI_INDEX.json)로 이름·종류·메모를 찾아보기 좋음
                        if ui.selectable_label(ai, t!("목차 ZIP")).on_hover_text(t!("맨 앞에 목차 파일(AI_INDEX.json)을 넣어, 파일을 다 펼치지 않고도 이름·종류·메모를 찾아볼 수 있어요. 목차는 일반 글이라 다른 프로그램으로도 읽을 수 있어요.")).clicked() {
                            pc.ai_zip = true;
                            pc.method = Method::Deflate;
                            if !expert {
                                pc.use_pw = false;
                            }
                            pc.ai_index_access = None;
                            pc.zip_crypto = false;
                            pc.sfx = false;
                            pc.split = SplitChoice::None;
                        }
                    });
                    ui.add_space(8.0);
                }
                if ai {
                    return;
                }
                let level_text = match pc.level { Level::Fast => t!("빠르게"), Level::Normal => t!("보통"), Level::Max => t!("최대") };
                let need = widgets::button_text_w(ui, t!("강도")) + gap + widgets::combo_w(ui, 110.0, level_text);
                widgets::wrap_for(ui, need);
                super::idea::title(ui, p, &mut idea_focus.borrow_mut(), super::idea::Section::Level);
                egui::ComboBox::from_id_salt("level").width(110.0).selected_text(level_text).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pc.level, Level::Fast, t!("빠르게"));
                    ui.selectable_value(&mut pc.level, Level::Normal, t!("보통"));
                    ui.selectable_value(&mut pc.level, Level::Max, t!("최대"));
                });
            });
            if ai {
                ui.add(egui::Label::new(RichText::new(t!("목차 ZIP은 압축 방식을 정해 두었어요 (Deflate 최대 · 파일마다 따로)")).color(p.subtext)).wrap());
                ui.add(egui::Label::new(RichText::new(t!("이 압축 파일이나 목차 파일을 AI·클라우드에 올리면, 들어 있는 이름과 메모가 그 서비스로 넘어갈 수 있어요. 햄순이zip이 대신 올리지는 않아요.")).small().color(p.subtext)).wrap());
            } else if pc.keep_compressed && pc.level == Level::Max && matches!(pc.format, Format::Zip | Format::SevenZ) && (pc.method != Method::Store || pc.format == Format::SevenZ) {
                ui.add(egui::Label::new(RichText::new(t!("사진·동영상은 지금 설정 때문에 다시 압축하지 않아요. 「이미 압축된 파일은 그대로 담기」를 끄면 다시 압축해요.")).small().color(p.subtext)).wrap());
            }
            if pc.format == Format::Zip && pc.use_pw && pc.zip_crypto && !pc.sfx && pc.method == Method::Zstd {
                // 옛 방식 암호를 켠 채 Zstd 를 고르면 실제로는 Deflate 로 써지므로 화면도 Deflate 로 맞춤
                pc.method = Method::Deflate;
            }
            if pc.format == Format::Zip && pc.method == Method::Zstd && !pc.sfx {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(t!("ℹ Zstd 는 윈도우 기본 풀기에서 안 열릴 수 있어요. 어디서나 열려면 Deflate 를 고르세요")).color(p.subtext)).wrap());
            }
            if ai {
                if !expert {
                    pc.use_pw = false;
                    pc.ai_index_access = None;
                }
                pc.zip_crypto = false;
                pc.sfx = false;
                pc.split = SplitChoice::None;
                widgets::section_break(ui, false);
                ui.add(egui::Label::new(RichText::new(t!("목차 ZIP은 나눠 담을 수 없어요. 일반 모드에서는 암호를 쓰지 않아요.")).color(p.subtext)).wrap());
                if expert {
                    form_field_idea(ui, p, &mut idea_focus.borrow_mut(), super::idea::Section::Password, |ui| {
                        widgets::on_off_row(ui, &mut pc.use_pw, t!("암호 걸기"));
                    });
                    // 켜기 줄이 한 줄을 다 써서, 같은 줄에 두면 암호 칸이 오른쪽 밖으로 밀려 안 보였음
                    if pc.use_pw {
                        widgets::pw_field(ui, &mut pc.pw.0, t!("암호"), ui.available_width().min(250.0));
                    }
                    if pc.use_pw && pw_confirm {
                        form_field(ui, p, t!("암호 확인"), |ui| {
                            widgets::pw_field(ui, &mut pc.pw2.0, t!("한 번 더"), ui.available_width().min(250.0));
                        });
                    }
                    if pc.use_pw {
                        if pw_empty {
                            ui.label(RichText::new(t!("암호를 입력하거나 「암호 걸기」를 꺼 주세요")).color(p.danger));
                        } else if mismatch {
                            ui.label(RichText::new(t!("두 암호가 달라요. 다시 확인해 주세요")).color(p.danger));
                        }
                        form_field(ui, p, t!("목차"), |ui| {
                            if ui.selectable_label(pc.ai_index_access == Some(hamsooni_zip::compress::AiIndexAccess::Public), t!("목차 공개")).clicked() {
                                pc.ai_index_access = Some(hamsooni_zip::compress::AiIndexAccess::Public);
                            }
                            if ui.selectable_label(pc.ai_index_access == Some(hamsooni_zip::compress::AiIndexAccess::Hidden), t!("목차 비공개")).clicked() {
                                pc.ai_index_access = Some(hamsooni_zip::compress::AiIndexAccess::Hidden);
                            }
                        });
                        if pc.ai_index_access.is_none() {
                            ui.label(RichText::new(t!("목차 공개 또는 목차 비공개를 고르세요")).color(p.danger));
                        }
                        if pc.ai_index_access == Some(hamsooni_zip::compress::AiIndexAccess::Public) {
                            ui.add(egui::Label::new(RichText::new(t!("목차 공개를 고르면, 암호를 몰라도 파일 이름, 폴더 구조, 크기, 메모가 보여요. 잠기는 것은 파일 내용이에요. 이름 목록까지 숨기려면 목차 비공개를 고르세요.")).color(p.subtext)).wrap());
                        }
                        if pc.ai_index_access == Some(hamsooni_zip::compress::AiIndexAccess::Hidden) {
                            ui.add(egui::Label::new(RichText::new(t!("목차 비공개를 고르면, 이름과 메모도 암호 뒤에 있어요. 암호를 모르면 목차를 읽을 수 없어요. 이 방식으로 만들면, 파일 하나만 꺼낼 때도 시간이 더 걸릴 수 있어요.")).color(p.subtext)).wrap());
                        }
                        if pc.use_pw {
                            ui.add(egui::Label::new(RichText::new(t!("윈도우 기본 압축 풀기는 암호가 없을 때만 열 수 있어요. 암호를 걸면 압축 프로그램이 필요해요.")).small().color(p.subtext)).wrap());
                        }
                    } else {
                        pc.ai_index_access = None;
                    }
                }
                form_field(ui, p, t!("메모"), |ui| {
                    let te = egui::TextEdit::multiline(&mut pc.ai_memo).desired_rows(3).desired_width(ui.available_width().min(400.0));
                    if ui.add(te).changed() {
                        let max = hamsooni_zip::compress::AI_MEMO_MAX;
                        if pc.ai_memo.chars().count() > max {
                            pc.ai_memo = pc.ai_memo.chars().take(max).collect();
                        }
                    }
                });
                let n = pc.ai_memo.chars().count();
                ui.label(RichText::new(hamsooni_zip::model::memo_char_count(n, hamsooni_zip::compress::AI_MEMO_MAX)).small().color(p.subtext));
                // 스크롤 막대(약 8pt) 자리를 남기고 줄바꿈 (남기지 않으면 첫 줄 끝이 막대 밑으로 잘림: 작은 창·큰 배율 시험)
                ui.scope(|ui| {
                    ui.set_max_width((ui.available_width() - 12.0).max(80.0));
                    ui.add(egui::Label::new(RichText::new(t!("메모는 목차에 함께 들어가요. 목차 공개이거나 암호가 없으면, 이 압축 파일을 보는 사람이 메모도 읽을 수 있어요. 암호나, 남에게 보이면 곤란한 글은 적지 마세요.")).small().color(p.subtext)).wrap());
                });
                if n >= hamsooni_zip::compress::AI_MEMO_MAX {
                    ui.label(RichText::new(t!("메모는 5,000자까지 쓸 수 있어요.")).small().color(p.subtext));
                }
                if expert {
                    widgets::on_off_row(ui, &mut pc.ai_index_always, t!("작은 압축 파일에도 목차 넣기")).on_hover_text(t!("기본으로 아주 작은 압축 파일은 일반 ZIP으로 만들어요. 켜면 작은 파일에도 목차를 넣어요."));
                }
                if std::env::var("HZ_UI_SCROLL_TO").ok().as_deref() == Some("indexed") {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
            }
            // plan2 4: 이름 제안 하나만 (누르면 저장 창에 그 이름이 들어감, 자동으로 바꾸지 않음)
            if let Some(sug) = pc.name_hint.as_ref().filter(|_| pc.convert_from.is_none()).and_then(|h| h.name(pc.clean_info && pc.clean_items.time)) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t!("이런 이름은 어때요?"));
                    let label = if pc.name_pick { format!("✓ {sug}") } else { sug.clone() };
                    if ui.selectable_label(pc.name_pick, label).on_hover_text(t!("파일 이름·종류·날짜만 보고 지은 이름이에요. 다시 누르면 원래 이름으로 돌아가요")).clicked() {
                        pc.name_pick = !pc.name_pick;
                    }
                });
            }
            // 개발 폴더를 뺄지 묻기 (기본 꺼짐 — 고르는 건 사용자)
            if !pc.dev.is_empty() && pc.convert_from.is_none() {
                let list: Vec<String> = pc.dev.iter().take(20).map(|d| d.rel.clone()).collect();
                let more = if pc.dev.len() > 20 { format!("\n{}", t!("…그 밖에 {a0}개", a0 = pc.dev.len() - 20)) } else { String::new() };
                ui.add(egui::Label::new(RichText::new(t!("🛠 개발 폴더가 있어요: {a0}", a0 = hamsooni_zip::devdirs::summary(&pc.dev))).strong()).wrap()).on_hover_text(format!("{}{more}", list.join("\n")));
                widgets::on_off_row(ui, &mut pc.dev_exclude, t!("이 폴더들은 빼고 압축하기 (더 작고 빨라져요)"));
                ui.add(egui::Label::new(RichText::new(t!("node_modules·target 같은 폴더는 다시 만들 수 있어요. .git 에는 바뀐 기록이 들어 있으니 필요하면 빼지 마세요")).color(p.subtext)).wrap());
                if pc.dev_cut {
                    ui.label(RichText::new(t!("폴더가 아주 많아서 일부만 살펴봤어요")).color(p.subtext));
                }
                ui.add_space(4.0);
            }
            if pc.convert_from.is_none() {
                // 칸의 「 메일로 보내기」와 같은 값. 조각 크기는 아래 「나누기」에서 메일 서비스로 고름
                if ui.selectable_label(pc.send, t!("📮 보내기 좋게")).on_hover_text(t!("어디서나 열리는 ZIP(Deflate) + 압축 파일 정보 지우기 + 메일용 나누기를 한 번에 맞춰요")).clicked() {
                    toggle_send(pc);
                }
                ui.add_space(2.0);
            }
            if !tar && !ai {
                // 구분선은 form_field 가 직접 그린다 (여기서 또 그리면 줄이 두 겹이 돼요)
                form_field_idea(ui, p, &mut idea_focus.borrow_mut(), super::idea::Section::Password, |ui| {
                    widgets::on_off_row(ui, &mut pc.use_pw, t!("암호 걸기"));
                });
                // 켜기 줄이 한 줄을 다 써서, 같은 줄에 두면 암호 칸이 오른쪽 밖으로 밀려 안 보였음
                if pc.use_pw {
                    widgets::pw_field(ui, &mut pc.pw.0, t!("암호"), ui.available_width().min(250.0));
                }
                if pc.use_pw && pw_confirm {
                    form_field(ui, p, t!("암호 확인"), |ui| {
                        widgets::pw_field(ui, &mut pc.pw2.0, t!("한 번 더"), ui.available_width().min(250.0));
                    });
                }
                // 막는 이유는 입력 칸 바로 아래에 한 줄로 (스크롤 아래로 숨지 않게)
                if pw_empty {
                    ui.label(RichText::new(t!("암호를 입력하거나 「암호 걸기」를 꺼 주세요")).color(p.danger));
                } else if mismatch {
                    ui.label(RichText::new(t!("두 암호가 달라요. 다시 확인해 주세요")).color(p.danger));
                }
                if pc.use_pw && pc.format == Format::Zip && !hamsooni_zip::compress::zip_password_portable(&pc.pw.0) {
                    // CP949 로도 못 쓰는 글자(이모지 등)가 섞인 ZIP 암호만: 다른 프로그램에서 안 풀릴 수 있음 → 7Z 추천
                    ui.horizontal_top(|ui| {
                        let w = (ui.available_width() - 30.0).max(80.0);
                        ui.allocate_ui(egui::vec2(w, 0.0), |ui| {
                            ui.add(egui::Label::new(RichText::new(t!("이 암호에는 다른 프로그램이 못 읽는 글자(이모지 등)가 있어요. 7Z 를 추천해요.")).color(p.subtext)).wrap());
                        });
                        if widgets::help_mark(ui, t!("도움말: 암호와 보안 모드")).clicked() {
                            help_topic = Some(batch3::HELP_SECURE);
                        }
                    });
                }
                if pc.use_pw && pc.format == Format::Zip {
                    // 긴 안내 글은 「?」 단추 자리를 남기고 줄바꿈 (horizontal_wrapped 안에서는 단추가 글자 위에 겹쳤음)
                    ui.horizontal_top(|ui| {
                        let w = (ui.available_width() - 30.0).max(80.0);
                        ui.allocate_ui(egui::vec2(w, 0.0), |ui| {
                            ui.add(egui::Label::new(RichText::new(t!("ZIP은 암호를 걸어도 파일 이름이 보여요. 이름까지 숨기려면 「🔒 7Z 암호+이름 숨김」을 추천해요.")).color(p.subtext)).wrap());
                        });
                        if widgets::help_mark(ui, t!("도움말: 암호와 보안 모드")).clicked() {
                            help_topic = Some(batch3::HELP_SECURE);
                        }
                    });
                    // 옛 방식 암호 고르기는 시작 단추 위에 고정 (스크롤 아래로 잘리지 않게)
                }
                // 구분선은 form_field 가 직접 그린다 (여기서 또 그리면 줄이 두 겹이 돼요)
                form_field_idea(ui, p, &mut idea_focus.borrow_mut(), super::idea::Section::Split, |ui| {
                    ui.selectable_value(&mut pc.split, SplitChoice::None, t!("안 나눔"));
                    ui.selectable_value(&mut pc.split, SplitChoice::Email, t!("메일용 (조각 {a0} MB)", a0 = pc.mail.piece_mb())).on_hover_text(t!("조각 하나가 메일 한 통이에요. 조각 크기는 메일 서비스에 맞춰요"));
                    // 단위 글자는 화면 언어대로 (fr Mo/Go, ru МБ/ГБ)
                    ui.selectable_value(&mut pc.split, SplitChoice::Mb10, hamsooni_zip::model::unit_label(10, 2));
                    ui.selectable_value(&mut pc.split, SplitChoice::Mb100, hamsooni_zip::model::unit_label(100, 2));
                    ui.selectable_value(&mut pc.split, SplitChoice::Fat32, format!("USB {} (FAT32)", hamsooni_zip::model::unit_label(4, 3))).on_hover_text(t!("FAT32 로 포맷한 USB 는 4 GB 이상인 파일을 담지 못해요. 한 조각을 4095 MB로 만들어요"));
                    ui.selectable_value(&mut pc.split, SplitChoice::Custom, t!("직접"));
                    if pc.split == SplitChoice::Custom {
                        ui.add(egui::TextEdit::singleline(&mut pc.custom_mb).desired_width(60.0));
                        ui.label(hamsooni_zip::model::size_unit(2));
                    }
                });
                // 메일 서비스 고르기 (마지막 선택을 기억)
                if pc.split == SplitChoice::Email {
                    form_field(ui, p, t!("메일 서비스"), |ui| {
                        use hamsooni_zip::settings::MailKind;
                        ui.selectable_value(&mut pc.mail, MailKind::Small10, t!("네이버 등 일반 첨부 10 MB (조각 9 MB)")).on_hover_text(t!("파일 하나가 10 MB를 넘으면 대용량 첨부로 바뀌는 메일이에요. 조각을 9 MB로 만들어 일반 첨부로 보내요"));
                        ui.selectable_value(&mut pc.mail, MailKind::Big20, t!("지메일·아웃룩 (조각 13 MB)")).on_hover_text(t!("메일은 첨부 파일을 보낼 때 약 1.37배로 부풀려요.\n아웃룩은 보통 20 MB, 지메일은 보통 25 MB라서, 둘 다 들어가게 한 조각을 13 MB로 만들어요"));
                    });
                }
            }
            if tar {
                ui.label(RichText::new(t!("ℹ TAR 계열은 리눅스·맥에서 많이 쓰고, 암호는 지원하지 않아요 (암호가 필요하면 ZIP/7Z)")).color(p.subtext));
            }
            // 이름 뒤에 오늘 날짜 (예를 지금 이름으로 보여 줌, 고른 것을 기억)
            let sample = match pc.name_hint.as_ref().filter(|_| pc.name_pick && pc.convert_from.is_none()).and_then(|h| h.name(pc.clean_info && pc.clean_items.time)) {
                Some(s) => {
                    let (y, m, d) = hamsooni_zip::compress::today();
                    format!("{s}_{y:04}-{m:02}-{d:02}")
                }
                None => hamsooni_zip::compress::default_stem(&pc.inputs, Some(hamsooni_zip::compress::today())),
            };
            // 검사하기·자동 풀기 exe·옛 방식 암호는 아래 고정 줄에 두고, 나머지는 「더 보기」로 접음
            if pc.format == Format::SevenZ && pc.use_pw {
                widgets::on_off_row(ui, &mut pc.hide_names, t!("파일 이름도 숨기기 (암호 없이는 목록도 못 봐요)"));
            }
            let names_hidden = pc.format == Format::SevenZ && pc.use_pw && pc.hide_names;
            // 기본값이 아닌 것이 접힌 안에 있으면 펼친 채로 (숨은 설정이 없게)
            let more_open = pc.receipt != 0 || pc.clean_info || pc.legacy_names || pc.name_date || !pc.fast || !pc.keep_compressed || (pc.format == Format::SevenZ && !pc.solid);
            egui::CollapsingHeader::new(t!("더 보기")).id_salt("hz-compress-more").default_open(more_open).show(ui, |ui| {
                // 압축 파일 정보 지우기 (설정에서 기억한 것에서 시작, 모든 형식)
                if batch3::clean_picker(ui, p, &mut pc.clean_info, &mut pc.clean_items) {
                    help_topic = Some(batch3::HELP_CLEAN);
                }
                if matches!(pc.format, Format::Zip | Format::SevenZ) {
                    batch3::fast_picker(ui, p, &mut pc.fast);
                    if pc.method != Method::Store || pc.format == Format::SevenZ {
                        batch3::keep_picker(ui, p, &mut pc.keep_compressed);
                    }
                }
                // 한글 이름 호환(드물게 씀)은 정보 지우기·빠른 압축 아래로 — 작은 화면에서 자주 쓰는 선택이 먼저 보이게
                if pc.format == Format::Zip {
                    widgets::on_off_row(ui, &mut pc.legacy_names, t!("한글 이름 호환 (윈도우 기본 압축 폴더·옛 프로그램용, CP949)")).on_hover_text(t!("기본은 UTF-8 이에요. 켜면 이름을 한국 윈도우 옛 방식(CP949)으로 저장해서 탐색기 기본 압축 폴더에서도 한글이 보여요. 넣을 수 없는 문자가 있으면 그 항목만 UTF-8 로 남겨 두고 알려 드려요."));
                }
                widgets::on_off_row(ui, &mut pc.name_date, t!("이름에 오늘 날짜 붙이기 (예: {a0})", a0 = sample));
                if pc.format == Format::SevenZ {
                    widgets::on_off_row(ui, &mut pc.solid, t!("솔리드 압축 (전체를 한 덩어리로 → 더 작지만 일부만 풀 때 느려요)"));
                }
                let pw_locked = pw_on && !pc.receipt_pw_ok;
                if batch3::receipt_picker(ui, p, &mut pc.receipt, names_hidden, pw_locked, &mut pc.receipt_ask, false) {
                    help_topic = Some(batch3::HELP_RECEIPT);
                }
            });
            if expert {
                egui::CollapsingHeader::new(t!("상세 설정")).id_salt("hz-compress-expert").default_open(true).show(ui, |ui| {
                    // 날짜 붙이기를 껐으면 예시 이름에서도 날짜를 뺌
                    let stem = if pc.name_date { sample.clone() } else { pc.name_hint.as_ref().filter(|_| pc.name_pick && pc.convert_from.is_none()).and_then(|h| h.name(pc.clean_info && pc.clean_items.time)).unwrap_or_else(|| hamsooni_zip::compress::default_stem(&pc.inputs, None)) };
                    expert_section(ui, p, pc, &mut thr, *verify.borrow(), &stem);
                });
            }
            if pc.split != SplitChoice::None {
                ui.label(RichText::new(t!("✂ 나누면 만드는 동안 임시로 만든 압축 파일 크기만큼 디스크를 더 써요")).color(p.subtext));
            }
            if !pc.format.is_tar() && pc.split == SplitChoice::Custom && pc.custom_mb.trim().parse::<u64>().map_or(true, |m| m == 0) {
                ui.label(RichText::new(t!("나눌 크기(MB)를 1 이상의 숫자로 적어 주세요")).color(p.danger));
            }
            };
            let footer = |ui: &mut egui::Ui| {
            let cap = ui.available_width().min(widgets::dialog_inner_width(ui));
            ui.set_max_width(cap);
            let mut pc_g = pc.borrow_mut();
            let pc = &mut *pc_g;
            pinned_choices(ui, p, pc, sfx_allowed);
            // 검사하기 스위치는 늘 왼쪽 끝에서 시작해 위 스위치들과 글 칸·스위치 세로 줄을 맞춘다.
            // 가늠 글은 넓은 창이면 그 오른쪽, 좁은 창이면 아래 (오른쪽 끝의 취소 단추가 창 밖으로 나가지 않게)
            if estimate_has_lines(&est_view) && ui.available_width() >= 520.0 {
                let beside = ui
                    .horizontal(|ui| {
                        widgets::on_off_row_column(ui, &mut verify.borrow_mut(), t!("압축한 뒤 검사하기"), toggle_col()).on_hover_text(t!("만든 파일을 끝까지 풀어 보며 확인하고 SHA-256 도 계산해요. ZIP 은 1 GB에 몇 초 더 걸려요"));
                        let room = ui.available_width() >= ESTIMATE_BESIDE_MIN_W;
                        if room {
                            ui.vertical(|ui| estimate_lines(ui, p, &est_view));
                        }
                        room
                    })
                    .inner;
                if !beside {
                    estimate_lines(ui, p, &est_view);
                }
            } else {
                widgets::on_off_row_column(ui, &mut verify.borrow_mut(), t!("압축한 뒤 검사하기"), toggle_col()).on_hover_text(t!("만든 파일을 끝까지 풀어 보며 확인하고 SHA-256 도 계산해요. ZIP 은 1 GB에 몇 초 더 걸려요"));
                estimate_lines(ui, p, &est_view);
            }
            let start = match (converting, ask_place) {
                (true, true) => t!("변환 시작 (저장 위치 고르기)"),
                (true, false) => t!("변환 시작"),
                (false, true) => t!("압축 시작 (저장 위치 고르기)"),
                (false, false) => t!("압축 시작"),
            };
            let ai_access_missing = expert && pc.ai_zip && pc.format == Format::Zip && pc.use_pw && pc.ai_index_access.is_none();
            let a = widgets::dialog_actions(ui, widgets::MainBtn::PrimaryIf(start, !mismatch && !pw_empty && !split_bad && !ai_access_missing), &[], Some(t!("취소")));
            go = a.main;
            cancel = a.cancel;
            };
            if split {
                widgets::dialog_split_scroll_footer_with_left_top(ui, left_w, top, body, footer);
            } else {
                widgets::dialog_scroll_footer_with_top(
                    ui,
                    |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            top(ui);
                        });
                    },
                    |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            body(ui, false);
                        });
                    },
                    footer,
                );
            }
        });
        let mut pc = pc.into_inner();
        let idea_open = idea_open.into_inner();
        let focus_now = idea_focus.into_inner();
        if keep_open && !go && !cancel {
            ctx.data_mut(|d| d.insert_temp(focus_id, focus_now));
        } else {
            ctx.data_mut(|d| d.remove::<Option<super::idea::Section>>(focus_id));
        }
        let verify = verify.into_inner();
        // 암호 압축에 영수증 2·3 을 켜려 하면 경고 확인 (기본 [취소])
        if let Some(v) = pc.receipt_ask {
            match batch3::receipt_pw_confirm(ctx, p, v) {
                Some(true) => {
                    pc.receipt = v;
                    pc.receipt_pw_ok = true;
                    pc.receipt_ask = None;
                }
                Some(false) => pc.receipt_ask = None,
                None => {}
            }
        }
        if verify != verify_before {
            self.settings.verify_after = verify;
            self.save_settings();
        }
        if thr != thr_before {
            self.settings.threads = thr;
            hamsooni_zip::zippar::set_user_threads(self.settings.threads_in_use() as usize);
            self.save_settings();
        }
        if idea_fits && idea_open != idea_before {
            self.settings.idea_pane = idea_open;
            self.save_settings();
        }
        if let Some(t) = help_topic {
            self.open_help(Some(t));
        }
        // 고른 메일 서비스는 바로 기억
        if self.settings.mail_kind() != pc.mail {
            self.settings.mail = Some(pc.mail);
            self.save_settings();
        }
        if go {
            self.begin_compress(ctx, pc);
        } else if keep_open && !cancel {
            self.pending = Some(pc);
        }
    }
}

/// 지금 창의 값이 「 보내기 좋게」(= 「 메일로 보내기」) 그대로인지.
/// 위 칩·왼쪽 「나누기」의 메일용· 목적 단추가 모두 이 한 곳에서 나옴
pub(super) fn mail_ready(pc: &PendingCompress) -> bool {
    pc.format == Format::Zip && pc.method == Method::Deflate && pc.level == Level::Normal && pc.clean_info && !pc.sfx && !pc.zip_crypto && pc.split == SplitChoice::Email
}

/// 「 보내기 좋게」 칩 누르기: 켜면 메일용 값으로 맞추고, 끄면 나누기만 끔 (다른 값은 그대로)
pub(super) fn toggle_send(pc: &mut PendingCompress) {
    if mail_ready(pc) {
        pc.split = SplitChoice::None;
    } else {
        super::idea::apply(pc, super::idea::Purpose::Mail);
    }
    pc.send = mail_ready(pc);
}

/// 전문가 모드: 이 설정으로 엔진에 넘기는 값, 7Z 사전 상한, 코어 수(이 PC 논리 코어까지), 같은 설정의 명령줄.
/// 보여 주기만 하고 엔진에 새 기능을 더하지 않음 — 명령줄은 실행하지 않고 복사만
fn expert_section(ui: &mut egui::Ui, p: &Palette, pc: &PendingCompress, thr: &mut u16, verify: bool, stem: &str) {
    let o = CompressOptions { format: pc.format, method: pc.method, level: pc.level, encrypt_names: pc.hide_names, solid: pc.solid, split_bytes: pc.split_bytes(), legacy_names: pc.legacy_names, zip_crypto: pc.zip_crypto && pc.format == Format::Zip && !pc.sfx && pc.use_pw && !pc.ai_zip, clean_info: pc.clean_opts(), fast: pc.fast, keep_compressed: pc.keep_compressed, verify, ai_index: pc.ai_zip && pc.format == Format::Zip && !pc.sfx, ai_index_access: if pc.ai_zip { pc.ai_index_access.unwrap_or(hamsooni_zip::compress::AiIndexAccess::Open) } else { hamsooni_zip::compress::AiIndexAccess::Open }, ai_memo: if pc.ai_zip { pc.ai_memo.chars().take(hamsooni_zip::compress::AI_MEMO_MAX).collect() } else { String::new() }, ai_index_always: pc.ai_zip && pc.ai_index_always, exclude_dirs: if pc.dev_exclude { pc.dev.iter().map(|d| d.abs.clone()).collect() } else { Vec::new() }, ..Default::default() };
    ui.add(egui::Label::new(t!("엔진: {a0}", a0 = hamsooni_zip::compress::engine_label(&o))).wrap());
    if pc.format == Format::SevenZ {
        let d = hamsooni_zip::compress::sevenz_dict_max(pc.level);
        ui.add(egui::Label::new(RichText::new(t!("사전 크기: 최대 {a0} (자료 크기와 이 PC 메모리에 맞춰 자동으로 정해요)", a0 = hamsooni_zip::model::human_size(u64::from(d)))).color(p.subtext)).wrap());
    }
    if pc.fast && matches!(pc.format, Format::Zip | Format::SevenZ) {
        batch3::threads_picker(ui, p, thr, true, &mut None, false);
    }
    let ext = if pc.sfx { "exe" } else { pc.format.ext() };
    let out = format!("{stem}.{ext}");
    let threads = if *thr > 1 { *thr as usize } else { 0 };
    let cmd = hamsooni_zip::cli::command_preview(&o, &hamsooni_zip::cli::Preview { inputs: &pc.inputs, out: &out, password: pc.use_pw && !pc.format.is_tar(), receipt: pc.receipt, threads, sfx: pc.sfx });
    ui.add(egui::Label::new(RichText::new(t!("명령줄로 같은 설정 (암호는 넣지 않고 실행할 때 물어요)")).color(p.subtext)).wrap());
    // 긴 경로처럼 띄어쓰기 없는 부분도 어디서든 줄바꿈 (좁은 창에서 오른쪽으로 잘리던 것)
    let size = ui.style().text_styles.get(&egui::TextStyle::Small).map_or(10.0, |f| f.size);
    let mut job = egui::text::LayoutJob::simple(cmd.clone(), egui::FontId::monospace(size), ui.visuals().text_color(), ui.available_width());
    job.wrap.break_anywhere = true;
    ui.add(egui::Label::new(job).wrap().selectable(true));
    if ui.small_button(t!("복사")).clicked() {
        ui.ctx().copy_text(cmd);
    }
}

fn form_field_idea(ui: &mut egui::Ui, p: &Palette, focus: &mut Option<super::idea::Section>, sec: super::idea::Section, add: impl FnOnce(&mut egui::Ui)) {
    let first = ui.cursor().min.y <= ui.max_rect().min.y + 1.0;
    widgets::section_break(ui, first);
    super::idea::title(ui, p, focus, sec);
    ui.horizontal_wrapped(add);
}
