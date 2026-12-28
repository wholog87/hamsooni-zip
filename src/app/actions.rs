//! 작업 시작: 열기·풀기·압축·여러 파일 풀기 (app.rs 에서 그대로 옮김)
use super::*;

fn done_from_worker_panic(kind: &'static str) -> Done {
    let e = Error::Damaged(t!("이 압축 파일을 읽다 문제가 생겼어요 (손상된 파일)").into());
    match kind {
        "open" => Done::Opened(Err(e)),
        "extract" => Done::Extracted(Err(e)),
        "compress" | "sfx" | "convert" => Done::Compressed(Err(e)),
        "indexold" => Done::IndexedOld(Err(e)),
        "modify" => Done::Modified(Err(e)),
        "test" => Done::Tested(Err(e)),
        "preview" => Done::Previewed(Err(e)),
        "open_with" => Done::OpenedWith(Err(e)),
        "doc_preview" => Done::DocPreview(Err(e)),
        "repair" => Done::Repaired(Err(e)),
        "hash" => Done::Hashed(Err(e)),
        "receipt" => Done::Receipt(std::path::PathBuf::new(), Err(e)),
        "avscan" => Done::AvScanned(String::new(), avscan_ui::AvResult::Failed(e)),
        _ => Done::Extracted(Err(e)),
    }
}

/// 못 푼 이유가 사용자가 직접 고른 것인가 (암호 창 「취소」·「그만둠」·취소 단추)
fn user_stopped(why: &str) -> bool {
    why == t!("암호를 입력하지 않아 건너뛰었어요") || why == t!("풀지 않았어요 (사용자가 그만둠)") || why == t!("취소했어요")
}

impl App {

    // ---------------------------------------------------------------- 작업 시작

    pub(super) fn start<F>(&mut self, ctx: &egui::Context, kind: &'static str, label: &str, dest: Option<PathBuf>, f: F)
    where
        F: FnOnce(Control, TempRoot) -> Done + Send + 'static,
    {
        // 작업은 한 번에 하나만. 작업 중에 다른 작업을 시작하면(왼쪽 창에서 압축 파일 더블클릭 등) 앞 작업이
        // 보이지 않게 계속 돌고 취소도 못 하게 됐다. 지금 작업이 끝날 때까지 새 작업은 받지 않는다.
        if self.job.is_some() {
            diag::record("start_while_busy", &[("kind", Field::Tag(kind))]);
            self.next_job_archive = None;
            return;
        }
        self.tmp.take_unconfirmed();
        self.tmp.retry_pending();
        let ctl = Control::new();
        let (tx, rx) = channel();
        let (c2, tmp, ctx2) = (ctl.clone(), self.tmp.clone(), ctx.clone());
        let spawned = std::thread::Builder::new().name("hamsooni-worker".into()).spawn(move || {
            platform::lower_current_thread_priority(); // CPU 만 낮춤 (I/O 는 보통): 다른 프로그램을 방해하지 않되 디스크에서 굶지 않게
            let done = match hamsooni_zip::diag::catch_worker(|| f(c2, tmp)) {
                Ok(d) => d,
                Err(_) => done_from_worker_panic(kind),
            };
            let _ = tx.send(done);
            ctx2.request_repaint();
        });
        match spawned {
            Ok(_) => {
                diag::set_limits(&Limits::default());
                self.job_dest = dest.clone();
                // 갑자기 꺼지면 다음 시작 때 무엇을 하던 중이었는지 알려 주려고 (작업 종류·압축 파일·대상 폴더만)
                let archive = self.next_job_archive.take().or_else(|| {
                    matches!(kind, "extract" | "test" | "modify" | "repair").then(|| self.listing.as_ref().map(|l| l.path.clone())).flatten()
                });
                hamsooni_zip::runmark::job_begin(kind, archive.as_deref(), dest.as_deref());
                diag::op_begin(kind, &ctl, dest);
                self.job = Some(Job { rx, ctl, label: label.to_string(), kind, started: std::time::Instant::now(), step_view: StepView::default(), meter: RateMeter::default() });
                self.notice = None;
                self.trash_offer = None;
                self.hash_offer = None;
            }
            Err(e) => {
                self.next_job_archive = None;
                diag::report_internal(&t!("작업을 시작하지 못했어요: {e}", e = e));
                self.error(t!("작업을 시작하지 못했어요"), e.to_string());
            }
        }
    }

    pub(super) fn open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.open_path_with(ctx, path, None);
    }

    pub(super) fn open_path_with(&mut self, ctx: &egui::Context, path: PathBuf, pw: Option<Secret>) {
        if self.job.is_some() {
            return; // 작업 중에는 열지 않음 (위 start 참고). 암호·이름 글자 상태도 그대로 둔다
        }
        // 다른 압축 파일을 열면 꺼내 둔 임시 파일이 지워짐 → 고친 것이 있으면 먼저 물어봄
        if self.edit_guard(AfterEdit::Open(path.clone(), pw.clone())) {
            return;
        }
        if pw.is_none() {
            self.session_pw = None; // 새 압축 파일을 열 때는 이전 암호를 잊는다
        }
        // 다른 압축 파일을 열면 '이름 글자'는 다시 자동으로
        if self.listing.as_ref().is_none_or(|l| l.path != path) {
            self.zip_names = Default::default();
        }
        self.last_open = Some(path.clone());
        let limits = Limits { zip_names: self.zip_names, ..Default::default() };
        // 내 PC 에 내용이 없는(온라인 전용) 파일이면, 여는 동안 윈도우가 내려받는다고 알림 (우리는 네트워크를 쓰지 않음)
        let online = hamsooni_zip::cloud::online_only(&path);
        if online && self.after_open.is_none() {
            self.after_open = Some(Notice {
                details: None,
                kind: NoticeKind::Ok,
                title: t!("☁ 클라우드에만 있던 파일이에요").into(),
                lines: vec![t!("열면서 윈도우(OneDrive 등)가 이 PC 로 내려받았어요. 햄순이zip은 직접 인터넷에 연결하지 않아요").into()],
                reveal: None,
            });
        }
        let label = if online { t!("☁ 클라우드에서 받아 오며 여는 중… (인터넷이 느리면 오래 걸려요)") } else { t!("여는 중…") };
        self.start(ctx, "open", label, None, move |ctl, _| Done::Opened(hamsooni_zip::open::open_archive_ctl(&path, pw.as_ref(), &limits, &ctl)));
    }

    /// 없는 폴더에 풀 때 물어볼지. 바탕 화면·다운로드처럼 정해진 자리가 없거나, 부모도 없으면(지워진 즐겨찾기) 새로 만들지 않고 묻는다. 있는 폴더 아래의 새 이름(보통 「여기에 풀기」)은 묻지 않는다
    fn should_ask_missing_dest(d: &Path) -> bool {
        if d.is_dir() {
            return false;
        }
        use hamsooni_zip::localfs::{place_path, Place};
        for pl in [Place::Desktop, Place::Downloads, Place::Documents] {
            if place_path(pl).is_some_and(|p| Self::paths_same(&p, d)) {
                return true;
            }
        }
        d.parent().is_none_or(|p| !p.is_dir())
    }

    fn paths_same(a: &Path, b: &Path) -> bool {
        #[cfg(windows)]
        {
            let na = a.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
            let nb = b.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
            na == nb
        }
        #[cfg(not(windows))]
        {
            a == b
        }
    }

    /// 풀 곳을 정할 수 없을 때 묻는다 (시스템 폴더 고르기 창, 가까운 있는 폴더에서 시작). 고르지 않으면 None
    pub(super) fn ask_extract_dest(&self, near: Option<&Path>) -> Option<PathBuf> {
        #[cfg(test)]
        {
            let _ = near;
            return tests_ask::answer();
        }
        #[cfg(not(test))]
        {
            let mut dlg = super::nativedlg::FileDialog::new().set_title(t!("풀 위치 선택"));
            if let Some(start) = near.and_then(|p| p.ancestors().find(|a| a.is_dir())) {
                dlg = dlg.set_directory(start);
            }
            dlg.pick_folder().filter(|d| d.is_dir())
        }
    }

    pub(super) fn extract_here(&mut self, ctx: &egui::Context, dest: Option<PathBuf>) {
        self.extract_here_sel(ctx, dest, None);
    }

    /// `select` 가 있으면 그 항목만 `dest` 에 그대로(새 폴더 없이) 푼다
    pub(super) fn extract_here_sel(&mut self, ctx: &egui::Context, dest: Option<PathBuf>, select: Option<Vec<String>>) {
        let Some(l) = self.listing.clone() else { return };
        // 정해진 자리(바탕 화면 등)가 없거나 부모도 없는 폴더면 새로 만들지 않고 어디에 풀지 묻는다. 있는 폴더 아래 새 이름은 그대로 만든다
        let dest = match dest {
            Some(d) if Self::should_ask_missing_dest(&d) => match self.ask_extract_dest(Some(&d)) {
                Some(x) => Some(x),
                None => return,
            },
            other => other,
        };
        let custom = dest.is_some();
        self.last_dest = Some(dest.clone());
        self.last_sel = select.clone();
        let pw = self.session_pw.clone().or_else(|| l.password.clone());
        let allow = std::mem::take(&mut self.allow);
        self.allow_last = allow;
        let merge = self.next_merge.take();
        self.last_merge = merge.clone();
        let dest = dest.unwrap_or_else(|| l.path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")));
        diag::record("extract_start", &[("entries", Field::Num(l.entries.len() as u64)), ("archive_bytes", Field::Num(l.file_len)), ("type", Field::Tag(l.kind.label())), ("custom_dest", Field::Tag(if custom { "yes" } else { "no" }))]);
        let dest_for_diag = Some(dest.clone());
        self.job_src = if l.parts.paths.is_empty() { vec![l.path.clone()] } else { l.parts.paths.clone() };
        self.start(ctx, "extract", t!("푸는 중…"), dest_for_diag, move |ctl, tmp| {
            let mode = if merge.is_some() {
                hamsooni_zip::extract::Mode::Merge
            } else if select.is_some() {
                hamsooni_zip::extract::Mode::Direct
            } else {
                hamsooni_zip::extract::Mode::Smart
            };
            let opts = ExtractOptions { password: pw, mode, select, limits: allow.limits(), skip_damaged: allow.damaged, merge: merge.unwrap_or_default(), ..Default::default() };
            let r = extract_listing(&l, &dest, &opts, &ctl, &tmp);
            Done::Extracted(r.map(|rep| (rep, dest)))
        });
    }

    /// 압축할 것을 고르면 "압축 설정" 창을 띄운다
    pub(super) fn compress_paths(&mut self, _ctx: &egui::Context, inputs: Vec<PathBuf>) {
        if inputs.is_empty() {
            return;
        }
        // 개발 폴더(node_modules·.git·target …)가 있으면 압축 설정 창에서 뺄지 묻는다 (폴더 수·시간 한도 있음)
        let (dev, dev_cut) = hamsooni_zip::devdirs::find(&inputs);
        let name_hint = if self.settings.name_suggest { hamsooni_zip::namesuggest::parts(&inputs) } else { None };
        self.pending = Some(PendingCompress {
            inputs,
            format: Format::Zip,
            method: self.method,
            level: self.level,
            pw: PwField::default(),
            pw2: PwField::default(),
            use_pw: false,
            solid: true,
            hide_names: true,
            split: SplitChoice::None,
            custom_mb: "100".into(),
            convert_from: None,
            sfx: false,
            legacy_names: self.legacy_names,
            zip_crypto: false,
            ai_zip: false,
            ai_index_access: None,
            ai_memo: String::new(),
            ai_index_always: false,
            clean_info: self.settings.clean_info,
            clean_items: self.settings.clean_items,
            fast: self.settings.fast,
            keep_compressed: self.settings.keep_compressed,
            name_date: self.settings.name_date,
            send: false,
            dev,
            dev_cut,
            dev_exclude: false,
            name_hint,
            name_pick: false,
            est: Default::default(),
            receipt: self.settings.receipt,
            receipt_pw_ok: false,
            receipt_ask: None,
            mail: self.settings.mail_kind(),
            save_to: self.settings.save_default.clone(),
        });
    }

    pub(super) fn start_compress(&mut self, ctx: &egui::Context, mut pc: PendingCompress) {
        pc.est.cancel(); // plan2 3: 시작하면 가늠은 멈춤
        let inputs = std::mem::take(&mut pc.inputs);
        // 기본 이름 = 파일(확장자 뺌)·폴더 이름, 여러 개면 들어 있는 폴더 이름 (+ 고르면 날짜)
        let first = &inputs[0];
        let stem = hamsooni_zip::compress::default_stem(&inputs, pc.name_date.then(hamsooni_zip::compress::today));
        // plan2 4: 제안을 쓰기로 했으면 그 이름 (날짜는 「날짜 붙이기」대로 _yyyy-mm-dd). 저장 창에서 사용자가 고칠 수 있음
        let stem = match pc.suggestion().filter(|_| pc.name_pick) {
            Some(s) if pc.name_date => {
                let (y, m, d) = hamsooni_zip::compress::today();
                format!("{s}_{y:04}-{m:02}-{d:02}")
            }
            Some(s) => s,
            None => stem,
        };
        let convert_from = pc.convert_from.clone();
        let sfx = pc.sfx && pc.format == Format::Zip && pc.split == SplitChoice::None;
        let stem = if let Some(c) = &convert_from { hamsooni_zip::open::display_stem(&c.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()) } else { stem };
        let ext = if sfx { "exe" } else { pc.format.ext() };
        let last = ext.rsplit('.').next().unwrap_or(ext);
        // 저장 위치 — 원본과 같은 폴더·즐겨찾기면 저장 창 없이 바로 (같은 이름이 있으면 「이름 (2)」). 폴더를 먼저 확인하고
        // 없거나 쓸 수 없으면 묻는 창
        let direct = match &pc.save_to {
            hamsooni_zip::savedest::SaveDefault::Ask => None,
            hamsooni_zip::savedest::SaveDefault::Source => Some((first.parent().filter(|d| !d.as_os_str().is_empty()).map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")), true)),
            hamsooni_zip::savedest::SaveDefault::Folder(d) => Some((d.clone(), false)),
        };
        let (mut out, direct) = if let Some((dir, was_source)) = direct {
            if let Err(kind) = hamsooni_zip::savedest::check(&dir) {
                self.save_problem = Some(savefolder::SaveProblem { dir, kind, resume: savefolder::Resume::Normal(PendingCompress { inputs, ..pc }), again: false, was_source });
                return;
            }
            (dir.join(format!("{stem}.{ext}")), true)
        } else {
            let mut dlg = super::nativedlg::FileDialog::new().set_title(if sfx { t!("자동 풀기 파일 저장") } else { t!("압축 파일 저장") }).add_filter(ext.to_uppercase(), &[last]).set_file_name(format!("{stem}.{ext}"));
            if let Some(parent) = first.parent() {
                dlg = dlg.set_directory(parent);
            }
            let Some(out) = dlg.save_file() else {
                self.pending = Some(PendingCompress { inputs, ..pc }); // 저장 위치를 안 고르면 설정 창으로 돌아감
                return;
            };
            (out, false)
        };
        // 저장 위치를 고른 뒤에만 기억 (저장 창을 닫으면 설정은 그대로)
        if self.settings.name_date != pc.name_date {
            self.settings.name_date = pc.name_date;
            self.save_settings();
        }
        // 저장 창은 고른 그 이름에 대해서만 덮어쓰기를 물어본다. 확장자를 우리가 붙였으면 묻지 않은 이름이라 덮어쓰지 않음.
        // 저장 창 없이 바로 저장하면 묻지 않은 이름이라 덮어쓰지 않음 (「이름 (2)」)
        let mut confirmed = !direct;
        if !out.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with(&format!(".{ext}"))) {
            out.as_mut_os_string().push(format!(".{ext}"));
            confirmed = false;
        }
        if pc.format.is_tar() || !pc.use_pw {
            pc.pw.0.zeroize();
            pc.pw.0.clear();
        }
        if pc.format.is_tar() {
            pc.split = SplitChoice::None;
        }
        // 목차 ZIP은 나누기·암호를 쓰지 않음 (화면에서도 숨김)
        let ai = pc.ai_zip && pc.format == Format::Zip && !pc.sfx;
        let split_bytes = if ai { None } else { pc.split_bytes() };
        if ai {
            pc.pw.0.clear();
        }
        // 고른 방식·강도를 다음 실행에도 기억. 7Z·TAR 는 ZIP 방식을 안 쓰므로 강도만.
        // 일반·쉬운 모드의 Zstd는 남기지 않아, 다음 창은 바로 ZIP과 같이 Deflate로 시작.
        if pc.format == Format::Zip && !pc.sfx && self.settings.remember_zip_method(pc.method) {
            self.save_settings();
        }
        if self.settings.level != Some(pc.level) {
            self.settings.level = Some(pc.level);
            self.save_settings();
        }
        self.method = self.settings.zip_method_in_use();
        self.level = pc.level;
        self.legacy_names = pc.legacy_names;
        let password = if pc.pw.0.is_empty() { None } else { Some(pc.pw.take_secret()) };
        pc.pw2.0.zeroize();
        let opts = CompressOptions { format: pc.format, method: pc.method, level: pc.level, password, encrypt_names: pc.hide_names, solid: pc.solid, split_bytes, legacy_names: pc.legacy_names, zip_crypto: pc.zip_crypto && pc.format == Format::Zip && !pc.sfx && !ai, ai_index: ai, ai_index_access: if ai { pc.ai_index_access.unwrap_or(AiIndexAccess::Open) } else { AiIndexAccess::Open }, ai_memo: if ai { pc.ai_memo.chars().take(hamsooni_zip::compress::AI_MEMO_MAX).collect() } else { String::new() }, ai_index_always: ai && pc.ai_index_always, replace_existing: confirmed, clean_info: pc.clean_opts(), fast: pc.fast, keep_compressed: pc.keep_compressed, verify: self.settings.verify_after, exclude_dirs: if pc.dev_exclude { pc.dev.iter().map(|d| d.abs.clone()).collect() } else { Vec::new() }, ..Default::default() }; // 저장 창이 덮어쓰기를 물어봄
        // plan2 5: 이번 압축에만. 암호가 있으면 여기서 바로 실제 단계(요약)로 낮춤 — 영수증을 먼저 고르고 암호를 나중에 켰거나
        // 저장된 설정·.hzset 에서 온 단계여도 같음. 경고 창에서 「그래도 적기」를 눌렀을 때만 2·3
        (self.receipt_next, self.receipt_detail_ok) = receipt_plan(pc.receipt, opts.password.is_some(), pc.receipt_pw_ok);
        if let Some(arc) = convert_from {
            let out = if confirmed || !sfx { out } else { unique_out(out) };
            self.run_convert(ctx, arc, out, opts, sfx);
        } else if sfx {
            let out = if confirmed { out } else { unique_out(out) };
            self.run_compress_sfx(ctx, inputs, out, opts);
        } else {
            self.run_compress(ctx, inputs, out, opts);
        }
    }

    /// 압축한 뒤 자동 풀기 exe 로 붙이기
    pub(super) fn run_compress_sfx(&mut self, ctx: &egui::Context, inputs: Vec<PathBuf>, out: PathBuf, opts: CompressOptions) {
        let receipt = std::mem::take(&mut self.receipt_next);
        let detail_ok = std::mem::take(&mut self.receipt_detail_ok);
        self.job_src = inputs.clone();
        self.next_job_archive = Some(out.clone());
        self.start(ctx, "compress", t!("자동 풀기 파일 만드는 중…"), out.parent().map(Path::to_path_buf), move |ctl, tmp| {
            let r = (|| {
                let run = tmp.new_run()?;
                let z = run.join("inner.zip");
                let mut rep = compress(&inputs, &z, &opts, &ctl, &tmp)?;
                let me = std::env::current_exe()?;
                let n = hamsooni_zip::sfx::build(&me, &z, &out, &ctl)?;
                rep.output = out.clone();
                rep.parts = vec![out.clone()];
                rep.bytes_out = n;
                rehash_sfx(&mut rep, &ctl);
                hamsooni_zip::receipt::attach_with(&mut rep, &opts, receipt, detail_ok, &ctl, &tmp);
                Ok(rep)
            })();
            Done::Compressed(r)
        });
    }

    pub(super) fn run_compress(&mut self, ctx: &egui::Context, inputs: Vec<PathBuf>, out: PathBuf, opts: CompressOptions) {
        diag::record(
            "compress_start",
            &[
                ("inputs", Field::Num(inputs.len() as u64)),
                ("format", Field::Tag(match opts.format { Format::Zip => "zip", Format::SevenZ => "7z", _ => "tar" })),
                ("method", Field::Tag(match opts.method { Method::Zstd => "zstd", Method::Deflate => "deflate", Method::Store => "store" })),
                ("level", Field::Tag(match opts.level { Level::Fast => "fast", Level::Normal => "normal", Level::Max => "max" })),
                ("encrypted", Field::Tag(if opts.password.is_some() { "yes" } else { "no" })),
                ("split", Field::Tag(if opts.split_bytes.is_some() { "yes" } else { "no" })),
            ],
        );
        let dest_for_diag = out.parent().map(Path::to_path_buf);
        let receipt = std::mem::take(&mut self.receipt_next);
        let detail_ok = std::mem::take(&mut self.receipt_detail_ok);
        self.job_src = inputs.clone();
        self.next_job_archive = Some(out.clone());
        self.start(ctx, "compress", t!("압축하는 중…"), dest_for_diag, move |ctl, tmp| {
            let mut r = compress(&inputs, &out, &opts, &ctl, &tmp);
            if let Ok(rep) = &mut r {
                hamsooni_zip::receipt::attach_with(rep, &opts, receipt, detail_ok, &ctl, &tmp);
            }
            Done::Compressed(r)
        });
    }

    /// 탐색기 메뉴 '바로 ZIP 압축': 설정 창 없이 같은 폴더에 `이름.zip` (Deflate, 어디서나 열림)
    pub(super) fn quick_zip(&mut self, ctx: &egui::Context, inputs: Vec<PathBuf>) {
        let asked = quickzip_ui::from_label(&inputs);
        let inputs: Vec<PathBuf> = inputs.into_iter().filter(|p| p.exists()).collect();
        let Some(first) = inputs.first() else {
            self.quick = Some(quickzip_ui::QuickRun::new(asked, String::new()));
            self.set_notice(Notice {
                details: None,
                kind: NoticeKind::Error,
                title: t!("압축할 파일을 찾을 수 없어요").into(),
                lines: vec![t!("옮기거나 이름을 바꾸거나 지웠을 수 있어요. 탐색기에서 다시 골라 주세요").into()],
                reveal: None,
            });
            return;
        };
        self.split_note = None; // 바로 ZIP 은 나누지 않음
        let stem = hamsooni_zip::compress::default_stem(&inputs, self.settings.name_date.then(hamsooni_zip::compress::today));
        let dir = first.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        let out = hamsooni_zip::extract::unique_path(&dir, &format!("{stem}.zip"), false);
        // 바로 ZIP 은 어디서나 열리게 늘 Deflate. 창의 기억한 방식은 바꾸지 않음
        let opts = CompressOptions { format: Format::Zip, method: Method::Deflate, level: Level::Normal, clean_info: self.settings.clean_opts(), fast: self.settings.fast, keep_compressed: self.settings.keep_compressed, verify: self.settings.verify_after, ..Default::default() };
        let out_name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.quick = Some(quickzip_ui::QuickRun::new(quickzip_ui::from_label(&inputs), out_name));
        self.run_compress(ctx, inputs, out, opts);
    }

    // ---------------------------------------------------------------- 여러 압축 파일 풀기

    pub(super) fn start_batch(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, mode: hamsooni_zip::extract::Mode) {
        self.start_batch_kind(ctx, paths, mode, false);
    }

    /// 여러 압축 파일을 고른 폴더 하나에 풀기 (탐색기 「다른 위치에 풀기」와 파일 메뉴). 폴더를 안 고르면 아무것도 하지 않음
    pub(super) fn extract_many_into_one(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let start = paths.first().and_then(|p| p.parent().map(Path::to_path_buf));
        let mut dlg = super::nativedlg::FileDialog::new().set_title(t!("압축 파일들을 풀 폴더 고르기"));
        if let Some(s) = start {
            dlg = dlg.set_directory(s);
        }
        if let Some(d) = dlg.pick_folder() {
            self.extract_many_to(ctx, paths, d);
        }
    }

    pub(super) fn extract_many_to(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, dest: PathBuf) {
        if self.job.is_some() {
            return;
        }
        self.batch_into = Some(dest);
        self.start_batch(ctx, paths, hamsooni_zip::extract::Mode::Smart);
        // 시작하지 못했으면 다음에 엉뚱한 곳에 쓰이지 않게 지움
        self.batch_into = None;
    }

    /// 여러 압축 파일을 차례로 검사만 (풀지 않음)
    pub(super) fn start_batch_test(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.start_batch_kind(ctx, paths, hamsooni_zip::extract::Mode::Direct, true);
    }

    fn start_batch_kind(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, mode: hamsooni_zip::extract::Mode, test: bool) {
        self.start_batch_full(ctx, paths, mode, test, false);
    }

    /// 쉬운 모드 풀기 — 늘 알맞게(Smart: 폴더 두 겹 방지·같은 이름이면 (2)), 원본은 그대로
    pub(super) fn start_easy_extract(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.start_batch_full(ctx, paths, hamsooni_zip::extract::Mode::Smart, false, true);
    }

    fn start_batch_full(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, mode: hamsooni_zip::extract::Mode, test: bool, easy: bool) {
        if self.job.is_some() {
            return;
        }
        let mut b = Batch { queue: VecDeque::new(), total: 0, placed: vec![], ok: 0, failed: vec![], rows: Default::default(), notes: vec![], pw: None, keep_pw: true, pw_typed_for: None, carried_failed: false, test, easy, into: self.batch_into.take(), picked: None };
        for p in paths {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if std::fs::metadata(&p).map(|m| m.is_file() && m.len() == 0).unwrap_or(false) {
                b.failed.push((name, t!("빈 파일(0바이트)이에요").into()));
                continue;
            }
            match hamsooni_zip::open::detect_kind(&p) {
                Ok(_) if p.is_file() => b.queue.push_back(BatchItem { path: p, mode }),
                Err(e) => b.failed.push((name, e.to_string())),
                Ok(_) => b.failed.push((name, t!("파일이 아니라서 열 수 없어요").into())),
            }
        }
        b.total = b.queue.len();
        diag::record("batch_start", &[("archives", Field::Num(b.total as u64))]);
        if b.queue.is_empty() {
            let lines = b.failed.iter().map(|(n, r)| format!("{n}: {r}")).collect();
            self.set_notice(Notice { details: None, kind: NoticeKind::Error, title: t!("풀 수 있는 압축 파일이 없어요").into(), lines, reveal: None });
            return;
        }
        self.batch = Some(b);
        self.batch_next(ctx);
    }

    pub(super) fn batch_next(&mut self, ctx: &egui::Context) {
        let Some(b) = &mut self.batch else { return };
        let Some(item) = b.queue.pop_front() else {
            self.batch_finish();
            return;
        };
        let idx = b.total - b.queue.len();
        let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let test = b.test;
        let easy_mode = b.easy;
        let into = b.into.clone();
        let label = if test {
            t!("검사하는 중… ({idx}/{a0}) {name}", idx = idx, a0 = b.total, name = name)
        } else if b.total > 1 {
            t!("푸는 중… ({idx}/{a0}) {name}", idx = idx, a0 = b.total, name = name)
        } else {
            t!("푸는 중… {name}", name = name)
        };
        let pw = b.pw.clone();
        let allow = std::mem::take(&mut self.allow);
        self.allow_last = allow;
        let mut dest = into.clone().or_else(|| item.path.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
        // 풀 곳 정하기: 쉬운 모드에서 원본 옆에 쓸 수 없으면(읽기 전용 폴더·CD 등) 바탕 화면에.
        // 바탕 화면도 없거나(리눅스) 고른 폴더가 지금 없으면 새로 만들거나 홈에 몰래 풀지 않고 어디에 풀지 묻는다 (고르지 않으면 이 압축 파일은 풀지 않음)
        if !test {
            let beside_unwritable = easy_mode && into.is_none() && !easy::writable_dir(&dest);
            let missing = into.as_ref().is_some_and(|d| Self::should_ask_missing_dest(d));
            if beside_unwritable || missing {
                let known = beside_unwritable.then(|| easy::desktop_dir().or_else(|| self.batch.as_ref().and_then(|b| b.picked.clone()))).flatten();
                match known.or_else(|| self.ask_extract_dest(Some(&dest))) {
                    Some(d) => {
                        if let Some(b) = &mut self.batch {
                            if missing {
                                b.into = Some(d.clone());
                            } else {
                                b.picked = Some(d.clone());
                            }
                        }
                        dest = d;
                    }
                    None => {
                        if let Some(b) = &mut self.batch {
                            b.failed.push((name, t!("풀지 않았어요 (사용자가 그만둠)").into()));
                        }
                        self.batch_next(ctx);
                        return;
                    }
                }
            }
        }
        let dest_hint = if test { None } else { Some(dest.clone()) };
        self.start(ctx, if test { "test" } else { "extract" }, &label, dest_hint, move |ctl, tmp| {
            let opts = ExtractOptions { password: pw, mode: item.mode, limits: allow.limits(), skip_damaged: allow.damaged && !test, test_only: test, ..Default::default() };
            let r = hamsooni_zip::extract::extract(&item.path, &dest, &opts, &ctl, &tmp);
            Done::Batch(item, r)
        });
    }

    /// 「풀고 나면 폴더 열기」를 켠 때만, 다 풀린 폴더를 탐색기로 연다.
    /// 여러 압축 파일을 한 번에 풀면 호출은 한 번만 하고, 대상은 공통 상위 폴더 하나다.
    pub(super) fn open_after_extract(&mut self, target: Option<PathBuf>) {
        if !self.settings.open_after_extract {
            return;
        }
        let Some(t) = target else { return };
        // 탐색기 호출은 platform::shell_browse_ok (시험·감사·HZ_NO_ASSOC 등)가 막는다
        platform::reveal_in_file_manager(&t);
        self.opened_after = Some(t);
    }

    /// 한 곳이면 그 폴더, 여러 곳이면 공통 상위 폴더 하나
    pub(super) fn reveal_after_many(placed: &[PathBuf]) -> Option<PathBuf> {
        match placed {
            [] => None,
            [one] => Some(one.clone()),
            many => {
                let mut p = many[0].parent().unwrap_or(many[0].as_path()).to_path_buf();
                for x in &many[1..] {
                    while !x.starts_with(&p) {
                        p = p.parent()?.to_path_buf();
                    }
                }
                Some(p)
            }
        }
    }

    pub(super) fn batch_finish(&mut self) {
        let Some(mut b) = self.batch.take() else { return };
        if b.test {
            return self.batch_test_finish(b);
        }
        self.local_dirty = true;
        let mut lines = vec![];
        if b.total > 1 || !b.failed.is_empty() {
            lines.push(t!("압축 파일 {a0}개 중 {a1}개를 풀었어요", a0 = b.ok + b.failed.len(), a1 = b.ok));
        }
        // 못 푼 이유가 모두 사용자가 직접 고른 것(암호 창 「취소」·그만둠·취소)이면 오류가 아니라 차분한 안내
        let stopped = b.ok == 0 && !b.failed.is_empty() && b.failed.iter().all(|(_, r)| user_stopped(r));
        // 압축 파일 하나를 통째로 못 푼 것: 줄마다 이유 (자세히 창에도 실패·건너뜀으로)
        for (n, r) in &b.failed {
            lines.push(if stopped { format!("{n}: {r}") } else { format!("⚠ {n}: {r}") });
            let user = user_stopped(r);
            let st = if user { hamsooni_zip::results::Status::Skipped } else { hamsooni_zip::results::Status::Failed };
            b.rows.rows.push(hamsooni_zip::results::Row::new(n.clone(), st, hamsooni_zip::results::Why::Other(r.clone())));
        }
        lines.extend(b.notes.iter().cloned());
        let reveal = Self::reveal_after_many(&b.placed);
        let bad = b.ok == 0 && !stopped;
        if b.ok > 0 {
            self.open_after_extract(reveal.clone());
        }
        let n = Notice {
            details: None,
            kind: if bad { NoticeKind::Error } else if stopped { NoticeKind::Info } else { NoticeKind::Ok },
            title: if stopped { t!("취소했어요").into() } else if bad { t!("풀지 못했어요 (아무 파일도 남기지 않았어요)").into() } else if b.failed.is_empty() && !b.rows.counts().problems() { if b.easy { t!("잘 끝났어요").into() } else { t!("다 풀었어요! 🎉").into() } } else { t!("일부만 풀었어요").into() },
            lines,
            reveal: reveal.clone(),
        };
        let mut list = std::mem::take(&mut b.rows);
        list.folder = reveal;
        self.notice_with_results(n, list);
    }

    /// 여러 압축 파일 검사 결과 — 한 줄 요약 + 「자세히」 창에 압축 파일마다 한 줄
    pub(super) fn batch_test_finish(&mut self, mut b: Batch) {
        use hamsooni_zip::results::{Row, Status, Why};
        let bad = b.failed.len();
        // 검사를 못 한 이유가 모두 사용자가 직접 고른 것이면 「문제」가 아니라 차분한 취소 안내
        let stopped = b.ok == 0 && bad > 0 && b.failed.iter().all(|(_, r)| user_stopped(r));
        let mut lines = vec![t!("압축 파일 {a0}개 검사: 이상 없음 {a1}개 · 문제 {a2}개", a0 = b.ok + bad, a1 = b.ok, a2 = bad).to_string()];
        if stopped {
            lines.clear();
        }
        for (n, r) in &b.failed {
            lines.push(if stopped { format!("{n}: {r}") } else { format!("⚠ {n}: {r}") });
            let user = user_stopped(r);
            b.rows.rows.push(Row::new(n.clone(), if user { Status::Skipped } else { Status::Failed }, Why::Other(r.clone())));
        }
        let n = Notice {
            details: None,
            kind: if stopped { NoticeKind::Info } else if bad == 0 { NoticeKind::Ok } else { NoticeKind::Error },
            title: if stopped { t!("취소했어요").into() } else if bad == 0 { t!("모두 이상 없어요").into() } else if b.ok == 0 { t!("검사한 압축 파일에 모두 문제가 있어요").into() } else { t!("문제가 있는 압축 파일이 있어요").into() },
            lines,
            reveal: None,
        };
        let mut list = std::mem::take(&mut b.rows);
        list.test = true;
        // 여러 개를 검사했으면 결과 창을 바로 연다 (압축 파일마다 한 줄)
        let list = std::sync::Arc::new(list);
        let mut n = n;
        n.details = Some(list.clone());
        self.set_notice(n);
        self.results_win = if b.total > 1 || bad > 0 { Some(super::results_ui::ResultsWin::new(list)) } else { None };
    }

    /// 끌어다 놓기/열기 인자: ZIP·7Z 하나면 열기, 그 외에는 압축
    pub(super) fn handle_paths(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if self.job.is_some() || paths.is_empty() {
            return;
        }
        let is_archive = |p: &PathBuf| p.is_file() && hamsooni_zip::open::detect_kind(p).is_ok();
        // 같이 놓인 분할 조각(.z01·.002·.r00…)은 첫 조각과 한 압축 파일 → 따로 세지 않음
        let firsts: Vec<PathBuf> = paths.iter().filter(|p| !looks_split_part(p)).cloned().collect();
        let paths: Vec<PathBuf> = paths.iter().filter(|p| !split_sibling(p, &firsts)).cloned().collect();
        if self.refuse_unreadable(&paths) {
            return;
        }
        if paths.len() == 1 && is_archive(&paths[0]) {
            self.open_path(ctx, paths[0].clone());
        } else if paths.len() > 1 && paths.iter().all(is_archive) {
            self.start_batch(ctx, paths, hamsooni_zip::extract::Mode::Smart);
        } else if paths.iter().any(is_archive) {
            // 섞여 있으면 짐작하지 않고 묻는다. 같이 놓인 분할 조각(.z01·.002·.r00…)은 그 압축 파일 몫으로 친다
            let (arcs, rest): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(is_archive);
            self.mixed_drop = Some((arcs, rest));
        } else {
            self.dropped_plain(ctx, paths);
        }
    }

    /// (실제 영수증 단계, 자세한 단계 허락) — 암호가 있고 허락(경고 창 「그래도 적기」)이 없으면 요약만
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn pending_receipt(pc: &PendingCompress) -> u8 {
        let pw = pc.use_pw && !pc.format.is_tar() && !pc.pw.0.is_empty();
        receipt_plan(pc.receipt, pw, pc.receipt_pw_ok).0
    }

    /// 일반 모드 창에 탐색기에서 끌어다 놓기 (아이콘·바로가기에 놓기·명령줄은 `handle_paths` 그대로 = 바로 풀기/열기).
    /// 압축 파일만이면 묻고(하나: 풀기/새 압축 파일로 만들기, 여럿: 모두 풀기/새 압축 파일로 만들기), 다른 것이 하나라도 섞이면 바로 압축 창
    pub(super) fn window_drop(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.job.is_some() {
            self.note_drop_ignored(ctx, super::note_toast::DropWhy::Busy);
            return;
        }
        let is_archive = |p: &PathBuf| p.is_file() && hamsooni_zip::open::detect_kind(p).is_ok();
        // 같이 놓인 분할 조각(.z01·.002…)은 첫 조각 몫
        let firsts: Vec<PathBuf> = paths.iter().filter(|p| !looks_split_part(p)).cloned().collect();
        let arcs: Vec<PathBuf> = paths.iter().filter(|p| !split_sibling(p, &firsts)).cloned().collect();
        if self.refuse_unreadable(&arcs) {
            return;
        }
        if arcs.iter().all(is_archive) {
            self.drop_ask = Some(arcs);
        } else if arcs.iter().any(is_archive) {
            self.compress_paths(ctx, paths);
        } else {
            self.dropped_plain(ctx, paths);
        }
    }

    /// 내 PC 창에서 압축 파일 창으로 끌어 놓은 파일: (이어서 구현) 열린 압축 파일이 있으면 추가, 아니면 새 압축
    pub(super) fn add_or_compress(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if self.job.is_some() {
            self.note_drop_ignored(ctx, super::note_toast::DropWhy::Busy);
            return;
        }
        if self.listing.is_some() && self.modify_block_reason().is_none() {
            self.start_add(ctx, paths, self.cwd.clone());
        } else {
            self.compress_paths(ctx, paths);
        }
    }

    /// 「위치로 가기」: 그 압축 파일을 본 창에 열고, 그 항목이 있는 폴더로 가서 골라 두고 그 줄까지 굴린다
    /// (열린 뒤 처리는 done.rs 의 `select_after_open`)
    pub(super) fn goto_entry(&mut self, ctx: &egui::Context, archive: PathBuf, entry: String) {
        if self.job.is_some() {
            return;
        }
        self.sel.clear();
        self.query.clear();
        self.cancel_content_search();
        self.select_after_open = Some((archive.clone(), entry));
        self.open_path(ctx, archive);
    }

    pub(super) fn error(&mut self, title: &str, msg: String) {
        self.set_notice(Notice { details: None, kind: NoticeKind::Error, title: title.into(), lines: vec![msg], reveal: None });
    }

    /// 사용자가 직접 멈춘 것: 오류(빨강)가 아니라 차분한 안내(Info). 뜻을 더할 때만 한 줄
    pub(super) fn stopped(&mut self, title: &str, msg: Option<String>) {
        self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: title.into(), lines: msg.into_iter().collect(), reveal: None });
    }
}

/// 자동 풀기 exe 로 감싼 뒤: 안의 ZIP 을 검사해 통과했으면, SHA-256 은 최종 exe 것으로 다시 계산
pub(super) fn rehash_sfx(rep: &mut hamsooni_zip::compress::CompressReport, ctl: &hamsooni_zip::model::Control) {
    if rep.verify.as_ref().is_some_and(|v| v.passed()) {
        rep.sha256 = hamsooni_zip::verify::sha256_parts(&rep.parts, ctl).unwrap_or_default();
        ctl.begin_phase(0);
    } else {
        rep.sha256.clear();
    }
}

/// `p` 가 `arcs` 가운데 하나의 분할 조각(이름 앞부분이 같고 확장자가 z01·r00·002 같은 꼴)인지
pub(super) fn split_sibling(p: &std::path::Path, arcs: &[PathBuf]) -> bool {
    if !looks_split_part(p) || !p.is_file() {
        return false;
    }
    let stem = p.file_stem();
    let dir = p.parent();
    arcs.iter().any(|a| a.parent() == dir && a.file_stem() == stem)
}

/// 둘째 이후 분할 조각처럼 보이는 확장자 (z01·r00·002…; 첫 조각 .001 은 아님)
pub(super) fn looks_split_part(p: &std::path::Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let b = ext.as_bytes();
    b.len() == 3 && ext != "001" && (b.iter().all(u8::is_ascii_digit) || ((b[0] == b'z' || b[0] == b'r') && b[1].is_ascii_digit() && b[2].is_ascii_digit()))
}

/// 영수증 실제 단계 = receipt::safe_level 과 같은 규칙 (암호 + 허락 없음 → 요약 1)
pub(super) fn receipt_plan(level: u8, encrypted: bool, allowed: bool) -> (u8, bool) {
    let allowed = allowed && encrypted;
    (hamsooni_zip::receipt::safe_level(level, encrypted, allowed), allowed)
}

/// 시험에서는 실제 폴더 고르기 창을 열지 않고, 미리 정한 답을 돌려주고 물은 횟수를 센다
#[cfg(test)]
pub(super) mod tests_ask {
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;

    thread_local! {
        static ANSWER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
        static ASKED: Cell<u32> = const { Cell::new(0) };
    }

    pub(in crate::app) fn set(answer: Option<PathBuf>) {
        ANSWER.with(|a| *a.borrow_mut() = answer);
        ASKED.with(|c| c.set(0));
    }

    pub(in crate::app) fn asked() -> u32 {
        ASKED.with(|c| c.get())
    }

    pub(super) fn answer() -> Option<PathBuf> {
        ASKED.with(|c| c.set(c.get() + 1));
        ANSWER.with(|a| a.borrow().clone())
    }
}
