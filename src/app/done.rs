//! 작업 결과 받기(poll_job): 끝난 작업을 안내 카드로 (app.rs 에서 그대로 옮김)
use hamsooni_zip::cleaninfo::{CleanOpts, CleanTally};
use super::*;

impl App {

    // ---------------------------------------------------------------- 작업 결과 수신

    pub(super) fn poll_job(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        let done = match job.rx.try_recv() {
            Ok(d) => d,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.job = None;
                diag::report_internal(t!("작업이 결과 없이 끝났어요"));
                diag::op_end();
                hamsooni_zip::runmark::job_end();
                self.error(t!("작업이 예기치 않게 끝났어요"), t!("다시 시도해 주세요 (진단 기록을 남겼어요)").into());
                return;
            }
        };
        let (job_kind, ms) = (job.kind, job.started.elapsed().as_millis() as u64);
        let notify_ok = matches!(
            &done,
            Done::Extracted(Ok(_)) | Done::Compressed(Ok(_)) | Done::Tested(Ok(_)) | Done::Modified(Ok(_)) | Done::IndexedOld(Ok(_))
        );
        if notify_ok {
            self.maybe_done_toast(ctx, ms);
        }
        self.job = None;
        // 「새 집」 알림은 작업이 끝난 뒤에만 다시 본다
        self.newhome_check();
        self.trim_at = Some(std::time::Instant::now() + Duration::from_millis(1500));
        let mut diag_note = false;
        // 진단: 결과 기록 + 예상 밖 오류면 보고서 (작업 상태가 남아 있을 때 먼저 씀)
        match &done {
            Done::Opened(Ok(l)) => diag::record("open_ok", &[("type", Field::Tag(l.kind.label())), ("entries", Field::Num(l.entries.len() as u64)), ("bytes", Field::Num(l.file_len)), ("ms", Field::Num(ms))]),
            Done::Batch(_, Ok(r)) => diag::record("batch_item_ok", &[("files", Field::Num(r.files)), ("bytes", Field::Num(r.bytes)), ("ms", Field::Num(ms))]),
            Done::Batch(_, Err(Error::PasswordRequired | Error::WrongPassword | Error::Cancelled)) => {}
            Done::Batch(_, Err(e)) => {
                diag_note = diag::report_worker_error(job_kind, e).is_some();
            }
            Done::Extracted(Ok((r, _))) => diag::record("extract_ok", &[("files", Field::Num(r.files)), ("dirs", Field::Num(r.dirs)), ("bytes", Field::Num(r.bytes)), ("skipped", Field::Num(r.skipped.len() as u64)), ("ms", Field::Num(ms))]),
            Done::Compressed(Ok(r)) => diag::record("compress_ok", &[("files", Field::Num(r.files)), ("bytes_in", Field::Num(r.bytes_in)), ("bytes_out", Field::Num(r.bytes_out)), ("ms", Field::Num(ms))]),
            Done::Modified(Ok(_)) | Done::Tested(Ok(_)) | Done::Previewed(Ok(_)) | Done::OpenedWith(Ok(_)) | Done::DocPreview(Ok(_)) => diag::record("tool_ok", &[("ms", Field::Num(ms))]),
            Done::Modified(Err(e)) | Done::Tested(Err(e)) | Done::Previewed(Err(e)) | Done::OpenedWith(Err(e)) | Done::DocPreview(Err(e)) if matches!(e, Error::PasswordRequired | Error::WrongPassword | Error::Cancelled) => {}
            Done::Hashed(_) | Done::Receipt(..) | Done::AvScanned(..) => {}
            Done::IndexedOld(Ok(v)) => diag::record("indexold_ok", &[("files", Field::Num(v.len() as u64)), ("ms", Field::Num(ms))]),
            Done::IndexedOld(Err(e)) => {
                diag_note = diag::report_worker_error(job_kind, e).is_some();
            }
            Done::Repaired(Ok(r)) => diag::record("repair_ok", &[("kept", Field::Num(r.kept as u64)), ("dropped", Field::Num(r.dropped as u64)), ("ms", Field::Num(ms))]),
            Done::Repaired(Err(_)) => diag::record("repair_fail", &[("ms", Field::Num(ms))]),
            Done::Opened(Err(Error::Cancelled)) | Done::Extracted(Err(Error::Cancelled)) | Done::Compressed(Err(Error::Cancelled)) => {}
            Done::Opened(Err(e)) | Done::Extracted(Err(e)) | Done::Compressed(Err(e)) | Done::Modified(Err(e)) | Done::Tested(Err(e)) | Done::Previewed(Err(e)) | Done::OpenedWith(Err(e)) | Done::DocPreview(Err(e)) => {
                diag_note = diag::report_worker_error(job_kind, e).is_some();
            }
        }
        diag::op_end();
        hamsooni_zip::runmark::job_end();
        match done {
            Done::Batch(item, res) => {
                let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                // '남은 파일에도 이 암호 쓰기'를 끄면 그 파일에만 쓰고 잊음
                if let Some(b) = &mut self.batch {
                    if !b.keep_pw && !matches!(res, Err(Error::NeedsConfirm(_))) {
                        b.pw = None;
                    }
                }
                match res {
                    Ok(mut rep) => {
                        if let Some(b) = self.batch.as_mut().filter(|b| b.test) {
                            // 검사만 — 압축 파일마다 한 줄
                            b.ok += 1;
                            let why = hamsooni_zip::results::Why::Other(t!("이상 없어요 · 파일 {a0}개", a0 = rep.files));
                            b.rows.rows.push(hamsooni_zip::results::Row::new(name.clone(), hamsooni_zip::results::Status::Ok, why));
                        } else if let Some(b) = &mut self.batch {
                            b.ok += 1;
                            b.placed.extend(std::mem::take(&mut rep.placed));
                            // 항목별 결과는 「이름 › 경로」로 모아 「자세히」 창에
                            b.rows.extend_prefixed(&name, std::mem::take(&mut rep.rows));
                            if let Some(l) = hamsooni_zip::extract::motw_failed_line(&rep) {
                                b.notes.push(format!("{name}: {l}"));
                            }
                            if rep.weak_crypto {
                                b.notes.push(format!("{name}: {}", t!("⚠ 이 파일은 오래된 약한 암호(ZipCrypto 등)로 걸려 있었어요. 풀 수는 있지만 안전하지 않은 방식이라, 새로 압축할 때는 AES-256 을 쓰세요")));
                            }
                        }
                        self.batch_continue = true;
                    }
                    // 검사 중 손상은 묻지 않고 '문제'로 적는다
                    Err(e) if e.is_damaged() && self.batch.as_ref().is_some_and(|b| b.test) => {
                        if let Some(b) = &mut self.batch {
                            b.failed.push((name, e.to_string()));
                        }
                        self.batch_continue = true;
                    }
                    Err(e) if matches!(e, Error::NeedsConfirm(_)) || e.is_damaged() => {
                        if !self.offer_confirm(&e, Then::Batch(item), true) {
                            if let Some(b) = &mut self.batch {
                                b.failed.push((name, e.to_string()));
                            }
                            self.batch_continue = true;
                        }
                    }
                    Err(e @ (Error::PasswordRequired | Error::WrongPassword)) => {
                        // 앞 파일에서 입력한 암호를 이어 쓰다 틀린 것이면 '틀렸어요'가 아니라 '앞 암호가 안 맞아요'
                        let mut wrong = matches!(e, Error::WrongPassword);
                        if let Some(b) = &mut self.batch {
                            if b.pw.is_some() && b.pw_typed_for.as_ref() != Some(&item.path) {
                                wrong = false;
                                b.carried_failed = true;
                            }
                            b.pw = None;
                        }
                        self.ask = Some(PwAsk { what: AskFor::Batch(item.path, item.mode), input: PwField::default(), wrong });
                    }
                    Err(Error::Cancelled) => {
                        if let Some(b) = &mut self.batch {
                            b.queue.clear();
                            b.failed.push((name, t!("취소했어요").into()));
                        }
                        self.batch_continue = true;
                    }
                    Err(e) => {
                        if let Some(b) = &mut self.batch {
                            b.failed.push((name, e.to_string()));
                        }
                        self.batch_continue = true;
                    }
                }
            }
            Done::Modified(r) => self.on_modified(ctx, r),
            Done::Tested(r) => self.on_tested(r),
            Done::Previewed(r) => self.on_previewed(r),
            Done::OpenedWith(r) => self.on_opened_with(r),
            Done::DocPreview(r) => self.on_doc_previewed(r),
            Done::Repaired(r) => self.on_repaired(r),
            Done::IndexedOld(r) => self.on_indexed_old(r),
            Done::Hashed(Ok(v)) => self.hash_view = Some(v),
            Done::Receipt(p, r) => self.on_receipt_checked(p, r),
            Done::AvScanned(n, r) => self.on_avscanned(n, r),
            Done::Hashed(Err(Error::Cancelled)) => {}
            Done::Hashed(Err(e)) => self.error(t!("SHA-256 을 계산하지 못했어요"), e.to_string()),
            Done::Opened(Ok(l)) => {
                // 다른 압축 파일을 열었으면, 앞 압축 파일에 대해 묻던 창(그래도 풀기·합쳐 풀기·풀기 암호)은 닫는다.
                // 그대로 두면 답했을 때 새로 연 압축 파일을 앞 파일의 허락으로 풀었다
                if self.listing.as_ref().is_none_or(|old| old.path != l.path) {
                    self.forget_questions_about_previous_archive();
                }
                // 이전 압축 파일에서 임시로 꺼내 둔 파일들 정리 (고친 것은 열기 전에 물어봤음, 다시 넣는 중이면 그대로)
                if !self.edit_flow_active() {
                    self.preview_runs.clear();
                }
                self.cwd.clear();
                self.query.clear();
                self.cancel_content_search();
                self.sel.clear();
                self.sel_anchor = None;
                if let Some(parent) = l.path.parent().filter(|d| d.is_dir()) {
                    self.local_go(Some(parent.to_path_buf()));
                }
                let is_sfx = self.sfx_self.as_ref().is_some_and(|s| *s == l.path);
                if let Some(c) = self.keep_cwd.take() {
                    let pre = format!("{c}/");
                    if c.is_empty() || l.entries.iter().any(|e| e.path.starts_with(&pre)) {
                        self.cwd = c;
                    }
                }
                self.scan_risk(&l);
                let pick = self.select_after_open.take().filter(|(a, e)| *a == l.path && l.entries.iter().any(|x| x.path == *e)).map(|(_, e)| e);
                if let Some(e) = &pick {
                    self.cwd = e.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
                }
                self.open_stamp = super::note_toast::stamp(&l.path);
                // 강제 종료로 이 폴더에 남은 우리 「되돌리기」 폴더·임시 파일(죽은 실행 것, 10분 지난 것만)을 따로 치운다.
                // 예전엔 같은 폴더에 다음 쓰기가 있을 때만 치웠음. 여는 것을 늦추지 않게 따로 돌리고, 네트워크 위치는 건드리지 않음
                if let Some(dir) = l.path.parent().filter(|d| !d.as_os_str().is_empty() && !hamsooni_zip::platform::is_network_path(d)) {
                    let dir = dir.to_path_buf();
                    // 못 띄우면 예전처럼 다음 쓰기 때 치운다
                    let _ = std::thread::Builder::new().name("hz-sweep-undo".into()).spawn(move || hamsooni_zip::tempdir::sweep_stale_siblings(&dir));
                }
                if self.note_toast.as_ref().is_some_and(|n| n.reload) {
                    self.note_toast = None; // 새로 읽었으니 「다시 읽기」 안내는 닫는다
                }
                self.listing = Some(Arc::new(l));
                self.rows_dirty = true;
                self.table_gen += 1;
                if let Some(e) = pick {
                    self.rebuild_rows();
                    if let Some(i) = self.rows.iter().position(|r| r.full_path == e) {
                        self.sel.insert(e);
                        self.sel_anchor = Some(i);
                        self.scroll_to_row = Some(i);
                    }
                }
                self.edit_step(ctx);
                if let Some(n) = self.after_open.take() {
                    self.set_notice(n);
                } else if is_sfx {
                    self.set_notice(Notice {
                        details: None,
                        kind: NoticeKind::Ok,
                        title: t!("📦 자동 풀기 파일이에요").into(),
                        lines: vec![t!("'📤 풀기'를 누르면 이 파일 옆에 풀려요. 다른 압축 파일과 똑같은 안전 검사(위험한 경로·압축 폭탄)를 거쳐요. 이 파일은 햄순이zip 프로그램도 함께 들어 있어서 용량이 커요").into()],
                        reveal: None,
                    });
                }
            }
            Done::Opened(Err(Error::Cancelled)) => {
                self.set_notice(Notice {
                    details: None,
                    kind: NoticeKind::Info,
                    title: t!("멈췄어요").into(),
                    lines: vec![],
                    reveal: None,
                });
            }
            Done::Opened(Err(Error::PasswordRequired)) => {
                if let Some(p) = self.last_open.clone() {
                    self.ask = Some(PwAsk { what: AskFor::Open(p), input: PwField::default(), wrong: false });
                }
            }
            Done::Opened(Err(Error::WrongPassword)) => {
                if let Some(p) = self.last_open.clone() {
                    self.ask = Some(PwAsk { what: AskFor::Open(p), input: PwField::default(), wrong: true });
                }
            }
            Done::Opened(Err(e)) => {
                let zip = self.last_open.as_ref().is_some_and(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")));
                let mut msg = e.to_string();
                if zip && matches!(e, Error::Format(_) | Error::Damaged(_) | Error::Io(_)) {
                    msg = format!("{msg}\n{}", t!("「🔧 ZIP 고치기…」로 살릴 수 있는 항목만 새 파일에 담아 볼 수 있어요 (원본은 그대로)"));
                }
                self.error(t!("열 수 없어요"), msg)
            }
            Done::Extracted(Ok((mut rep, dest))) => {
                self.local_dirty = true;
                let mut lines = vec![];
                if let Some(p) = rep.placed.first() {
                    lines.push(t!("위치: {a0}", a0 = if rep.placed.len() == 1 { p.display().to_string() } else { dest.display().to_string() }));
                }
                // 기본은 개수만 (항목별 이유는 「자세히」 창). 안전 경고는 그대로 남김
                if rep.weak_crypto {
                    lines.push(t!("⚠ 이 파일은 오래된 약한 암호(ZipCrypto 등)로 걸려 있었어요. 풀 수는 있지만 안전하지 않은 방식이라, 새로 압축할 때는 AES-256 을 쓰세요").into());
                }
                // 실기: 실시간 백신이 막은 파일
                if !rep.av_blocked.is_empty() {
                    let names: Vec<&str> = rep.av_blocked.iter().take(3).map(|p| p.rsplit('/').next().unwrap_or(p)).collect();
                    lines.push(t!("⚠ 백신이 위험하다고 본 파일 {a0}개는 열 수 없게 막혔어요: {a1}", a0 = rep.av_blocked.len(), a1 = names.join(", ")));
                }
                // 동기화 폴더에 풀었으면 알림 (경로·환경 변수만 봄)
                if let Some(svc) = hamsooni_zip::cloud::sync_service(&dest) {
                    lines.push(t!("☁ {a0} 동기화 폴더에 풀었어요. 파일이 많으면 동기화가 오래 걸리고, 클라우드와 다른 기기에도 올라가요", a0 = svc));
                }
                if let Some(l) = hamsooni_zip::extract::motw_failed_line(&rep) {
                    lines.push(l);
                }
                if rep.motw_applied {
                    lines.push(t!("인터넷에서 받은 파일이라는 표시를 풀린 파일에도 붙였어요 (윈도우가 열기 전에 한 번 더 확인해 줘요)").into());
                }
                let reveal = Some(rep.reveal_target(&dest));
                self.open_after_extract(reveal.clone());
                let list = hamsooni_zip::results::ResultList { rows: std::mem::take(&mut rep.rows), folder: reveal.clone(), test: false };
                let c = list.counts();
                let title = if c.failed == 0 && c.skipped == 0 { t!("다 풀었어요! 🎉") } else { t!("일부만 풀었어요") };
                let all_ok = c.failed == 0 && c.skipped == 0;
                let dirs = rep.dirs;
                self.notice_with_results(Notice { details: None, kind: NoticeKind::Ok, title: title.into(), lines, reveal }, list);
                // 폴더만 든 압축 파일은 「0개 풀었어요」 대신 만든 폴더 수
                if let Some(n) = self.notice.as_mut().filter(|n| !n.lines.is_empty()) {
                    n.lines[0] = c.summary_with_dirs(dirs);
                }
                // 설정을 켰고, 전체를(고른 것만이 아니라) 실패·건너뜀 0 으로 풀었고, 진짜 파일(겹친 형식 임시 파일 아님)이며 휴지통이 있는 드라이브일 때만 묻기
                self.trash_offer = None;
                if self.settings.trash_after_extract && all_ok && self.last_sel.is_none() && !self.allow_last.damaged {
                    if let Some(l) = &self.listing {
                        let parts = l.parts.paths.clone();
                        if l.hold.is_empty() && !parts.is_empty() && parts.iter().all(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())) && platform::has_recycle_bin(&parts[0]) {
                            self.trash_offer = Some(parts);
                        }
                    }
                }
            }
            Done::Extracted(Err(e @ (Error::PasswordRequired | Error::WrongPassword))) => {
                self.session_pw = None;
                let d = self.last_dest.clone().unwrap_or(None);
                self.ask = Some(PwAsk { what: AskFor::Extract(d), input: PwField::default(), wrong: matches!(e, Error::WrongPassword) });
            }
            Done::Extracted(Err(Error::Conflicts(list))) => self.ask_conflicts(list),
            Done::Extracted(Err(e)) => {
                if !self.offer_confirm(&e, Then::Extract, true) {
                    self.set_notice(failure_notice(&e, t!("풀지 못했어요 (아무 파일도 남기지 않았어요)")));
                    self.refine_failure(t!("풀지 못했어요"));
                }
            }
            Done::Compressed(Ok(r)) => self.on_compressed(r),
            Done::Compressed(Err(e)) => {
                self.split_note = None;
                self.easy.compress_job = false;
                self.set_notice(failure_notice(&e, t!("압축하지 못했어요 (아무 파일도 남기지 않았어요)")));
                if self.quick.is_some() && matches!(e, Error::Cancelled) {
                    self.quick_cancel_reason();
                } else {
                    self.refine_failure(t!("압축하지 못했어요"));
                }
            }
        }
        if self.batch_continue {
            self.batch_continue = false;
            self.batch_next_pending = true;
        }
        if diag_note {
            if let Some(n) = &mut self.notice {
                add_diag_line(&mut n.lines);
            }
        }
    }

    /// 작업 실패 알림 다듬기: 드라이브가 빠졌으면 어느 쪽(원본·저장 위치)인지 말하고,
    /// 임시 파일을 지웠다고 확인하지 못했으면 「아무 파일도 남기지 않았어요」를 빼고 남았을 수 있다고 알린다
    pub(super) fn refine_failure(&mut self, plain_title: &str) {
        let unconfirmed = self.tmp.take_unconfirmed();
        let src_gone = self.job_src.iter().any(|p| platform::volume_missing(p));
        let dst_gone = self.job_dest.as_deref().is_some_and(platform::volume_missing);
        let Some(n) = self.notice.as_mut().filter(|n| n.kind == NoticeKind::Error) else { return };
        if let Some(line) = removed_drive_line(src_gone, dst_gone) {
            n.lines = vec![line.to_string()];
        }
        if unconfirmed > 0 {
            n.title = plain_title.to_string();
            n.lines.push(t!("임시 파일이 남았을 수 있어요. 드라이브를 다시 연결하면 지워요").into());
        }
    }

    pub(super) fn on_compressed(&mut self, r: CompressReport) {
        if let Some(q) = self.quick.as_mut() {
            q.clean = quickzip_ui::report_is_quiet(&r);
        }
        let pct = if r.bytes_in > 0 { r.bytes_out as f64 * 100.0 / r.bytes_in as f64 } else { 100.0 };
        let mut lines = vec![
            t!("파일 {a0}개 · {a1} → {a2} ({a3}%)", a0 = r.files, a1 = human_size(r.bytes_in), a2 = human_size(r.bytes_out), a3 = format!("{:.0}", pct)),
            t!("위치: {a0}", a0 = r.output.display()),
        ];
        lines.extend(skipped_lines(&r.skipped));
        // 따로 고른 것끼리 이름이 같아 번호를 붙였으면 원래 이름과 바뀐 이름을 알림 (많으면 앞 5개)
        if !r.renamed_inputs.is_empty() {
            lines.push(t!("이름이 같은 것이 있어 번호를 붙였어요 ({a0}개)", a0 = r.renamed_inputs.len()));
            for (a, b) in r.renamed_inputs.iter().take(5) {
                lines.push(format!("  · {a} → {b}"));
            }
            if r.renamed_inputs.len() > 5 {
                lines.push(format!("  {}", t!("…그 밖에 {a0}개", a0 = r.renamed_inputs.len() - 5)));
            }
        }
        // 잠긴 파일 등은 빼고 만들었음 — 이름과 이유 (많으면 앞 5개)
        if !r.locked.is_empty() {
            lines.push(t!("⚠ 열 수 없는 파일 {a0}개는 빼고 만들었어요", a0 = r.locked.len()));
            for s in r.locked.iter().take(5) {
                lines.push(format!("  · {}: {}", s.path, s.reason));
            }
            if r.locked.len() > 5 {
                lines.push(format!("  {}", t!("…그 밖에 {a0}개", a0 = r.locked.len() - 5)));
            }
        }
        // 뺀 개발 폴더
        if !r.dev_excluded.is_empty() {
            let names: Vec<&str> = r.dev_excluded.iter().take(3).map(String::as_str).collect();
            let more = if r.dev_excluded.len() > 3 { format!(" {}", t!("…그 밖에 {a0}개", a0 = r.dev_excluded.len() - 3)) } else { String::new() };
            lines.push(format!("{}{more}", t!("🛠 개발 폴더 {a0}개는 빼고 만들었어요: {a1}", a0 = r.dev_excluded.len(), a1 = names.join(", "))));
        }
        // plan2 5: 압축영수증 (실패해도 압축은 성공, 한 줄만)
        match &r.receipt {
            Some(Ok(p)) => lines.push(t!("📋 압축영수증을 만들었어요: {a0}", a0 = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
            Some(Err(e)) => lines.push(t!("압축영수증은 만들지 못했어요: {a0}", a0 = e)),
            None => {}
        }
        if r.zip_crypto {
            lines.push(t!("🔒 옛 방식 암호로 잠갔어요. 윈도우 탐색기에서도 열리지만 AES-256 보다 훨씬 약해요").into());
        } else if r.encrypted {
            lines.push(t!("🔒 AES-256 으로 암호화했어요. 잊은 암호는 되찾을 수 없어요").into());
        }
        // 나눠 압축이면 실제 개수 (메일용이면 메일 통 수)
        if let Some(mail) = self.split_note.take() {
            let n = r.parts.len();
            // 한 조각이면 나눈 게 아니므로 그렇게 말한다
            lines.push(if n <= 1 {
                t!("나눌 필요 없이 파일 하나로 만들었어요.").to_string()
            } else if mail {
                t!("실제로 {a0}개로 나눴어요. 메일 {a0}통이에요.", a0 = n)
            } else {
                t!("실제로 {a0}개로 나눴어요.", a0 = n)
            });
        }
        if r.parts.len() > 1 {
            let is_zip = r.output.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
            if is_zip {
                lines.push(t!("✂ {a0}개 조각으로 나눴어요 (.z01, .z02 … 그리고 마지막 .zip). 조각을 한 폴더에 모아 두고 아무 조각이나 열면 전체가 열려요", a0 = r.parts.len()));
            } else {
                lines.push(t!("✂ {a0}개 조각으로 나눴어요 (이름 끝이 .001, .002 …). 첫 조각 하나만 열어도 전체가 열려요", a0 = r.parts.len()));
            }
        }
        if r.name_fallbacks > 0 {
            lines.push(t!("일부 이름({a0}개)은 옛 방식(CP949)으로 넣을 수 없어 UTF-8 로 저장했어요. 윈도우 기본 압축 폴더에서는 그 이름이 깨질 수 있어요", a0 = r.name_fallbacks));
        }
        // 실제로 Zstd 로 쓴 ZIP 일 때만 (옛 방식 암호는 Zstd 를 골라도 Deflate 로 씀)
        if r.zip_zstd {
            lines.push(t!("Zstd 방식이라 윈도우 기본 압축 풀기에서는 안 열릴 수 있어요. 어디서나 열어야 하면 「Deflate (어디서나 열림)」으로 압축해 주세요").into());
        }
        if r.kept_as_is > 0 {
            lines.push(t!("사진·동영상처럼 이미 압축된 파일 {a0}개는 압축하지 않고 그대로 담았어요", a0 = r.kept_as_is));
        }
        if r.ai_zip_plain {
            lines.push(t!("목차가 필요 없는 작은 압축 파일이라 일반 ZIP으로 만들었어요.").into());
        }
        // 7Z 최대에서 어떤 방식으로 묶었는지 한 줄
        match r.solid_plan {
            Some(hamsooni_zip::compress::SolidPlan::Big) => lines.push(t!("작은 파일이 많아 크기를 더 줄이는 방식으로 묶었어요").into()),
            Some(hamsooni_zip::compress::SolidPlan::Split) => lines.push(t!("여러 덩어리로 나눠 여러 코어가 함께 빠르게 묶었어요").into()),
            None => {}
        }
        // 지운 것과 지우지 않은 것을 그대로 말한다 (다 지웠다고 말하지 않음)
        if r.clean_info.any() {
            lines.extend(clean_info_lines(r.clean_info, &r.clean, true));
        }
        // 검사 결과는 맨 앞에 (실패면 분명한 오류로)
        let mut kind = NoticeKind::Ok;
        let mut title: String = t!("압축 완료! 🎉").into();
        // 쉬운 모드: 검사를 통과했을 때만 「잘 끝났어요」
        if std::mem::take(&mut self.easy.compress_job) && r.verify.as_ref().is_some_and(|v| v.passed()) {
            title = t!("잘 끝났어요").into();
        }
        match &r.verify {
            Some(hamsooni_zip::verify::Verify::Passed { files, .. }) => lines.insert(0, t!("✅ 검사 통과: 파일 {a0}개를 끝까지 풀어 보며 확인했어요", a0 = files)),
            Some(hamsooni_zip::verify::Verify::Failed(e)) => {
                kind = NoticeKind::Error;
                title = t!("압축했지만 검사에서 문제를 찾았어요").into();
                lines.insert(0, t!("⚠ 검사 실패: {a0}", a0 = e));
                lines.insert(1, t!("만든 파일은 남겨 뒀어요. 이 파일은 믿지 말고 다시 압축해 주세요. 디스크나 메모리 문제일 수 있어요").into());
            }
            Some(hamsooni_zip::verify::Verify::Cancelled) => lines.insert(0, t!("검사는 멈췄어요. 압축 파일은 끝까지 만들어졌어요").into()),
            None => {}
        }
        self.hash_offer = (!r.sha256.is_empty()).then(|| r.sha256.clone());
        self.set_notice(Notice { details: None, kind, title, lines, reveal: Some(r.output) });
    }
}

/// 압축·넣기에서 건너뛴 것 한 줄씩: 링크 개수, 장치·파이프 같은 특수 파일은 개수와 이름 (앞 3개)
pub(super) fn skipped_lines(skipped: &[hamsooni_zip::model::SkipNote]) -> Vec<String> {
    let mut lines = Vec::new();
    let special: Vec<&str> = skipped.iter().filter(|s| s.is_special()).map(|s| s.path.as_str()).collect();
    if skipped.len() > special.len() {
        lines.push(t!("🔗 링크 {a0}개는 따라가지 않고 건너뛰었어요", a0 = skipped.len() - special.len()));
    }
    if !special.is_empty() {
        let more = if special.len() > 3 { format!(" {}", t!("…그 밖에 {a0}개", a0 = special.len() - 3)) } else { String::new() };
        lines.push(format!("{}{more}", t!("⚠ 장치·파이프 같은 특수 파일 {a0}개는 담지 않았어요: {a1}", a0 = special.len(), a1 = special.iter().take(3).copied().collect::<Vec<_>>().join(", "))));
    }
    lines
}

/// 「압축 파일 정보 지우기」 결과 안내: 지운 것 → 못 지운 것 → 고르지 않아 그대로 둔 것 → 이 기능이 보지 않는 것.
/// 다 지웠다고 말하지 않고, 한 일과 하지 못한 일을 그대로 적는다. `new_archive` = 새로 만든 압축 파일(시각 줄이기가 모든 항목에 적용)
pub(super) fn clean_info_lines(co: CleanOpts, c: &CleanTally, new_archive: bool) -> Vec<String> {
    let mut v = vec![t!("🗑 압축 파일 정보 지우기").to_string()];
    // 지운 것
    if co.time {
        if new_archive {
            v.push(t!("✔ 시각: 수정 시각만 넣고 연 시각·만든 시각·시간대는 넣지 않았어요").to_string());
        } else {
            v.push(t!("✔ 시각: 새로 넣은 파일은 수정 시각만 넣었어요 (연 시각·만든 시각·시간대 없음)").to_string());
        }
    }
    if co.side && c.side_skipped > 0 {
        v.push(t!("✔ 보조 파일 {a0}개(Thumbs.db·desktop.ini·~$ 임시 파일 등)는 넣지 않았어요", a0 = c.side_skipped).to_string());
    }
    if co.comment && c.comment_removed {
        v.push(t!("✔ 원래 압축 파일에 있던 설명(주석)을 지웠어요").to_string());
    }
    if co.gps && c.gps_removed > 0 {
        v.push(t!("✔ 사진 {a0}장의 위치 정보(GPS)를 지웠어요 (원본 사진은 그대로예요)", a0 = c.gps_removed).to_string());
    }
    // 못 지운 것
    if c.gps_not_removed() > 0 {
        let mut why = Vec::new();
        if c.gps_kept_format > 0 {
            why.push(t!("HEIC·WebP·RAW 같은 형식 {a0}장", a0 = c.gps_kept_format).to_string());
        }
        if c.gps_kept_big > 0 {
            why.push(t!("64 MB보다 큰 사진 {a0}장", a0 = c.gps_kept_big).to_string());
        }
        if c.gps_kept_unsafe > 0 {
            why.push(t!("안전하게 고칠 수 없는 사진 {a0}장", a0 = c.gps_kept_unsafe).to_string());
        }
        v.push(t!("⚠ 위치 정보를 못 지운 사진 {a0}장 — 원래대로 넣었어요 ({a1})", a0 = c.gps_not_removed(), a1 = why.join(" · ")).to_string());
    }
    if c.gps_found > 0 {
        v.push(t!("⚠ 위치 정보가 있는 사진 {a0}장은 그대로 넣었어요 (사진 위치 지우기를 고르지 않음)", a0 = c.gps_found).to_string());
    }
    if c.photos_unchecked > 0 {
        v.push(t!("사진 {a0}장은 위치 정보를 확인하지 못했어요", a0 = c.photos_unchecked).to_string());
    }
    // 고르지 않아 그대로 둔 것
    let mut off = Vec::new();
    if !co.side {
        off.push(t!("보조 파일").to_string());
    }
    if !co.time {
        off.push(t!("시각 정보").to_string());
    }
    if !co.comment {
        off.push(t!("주석").to_string());
    }
    if !co.gps {
        off.push(t!("사진 위치").to_string());
    }
    if !off.is_empty() {
        v.push(t!("고르지 않아 그대로 둔 것: {a0}", a0 = off.join(" · ")).to_string());
    }
    if c.inner_unchecked > 0 {
        v.push(t!("파일 안의 정보(문서 작성자, 동영상 위치 등)는 지우지 않아요. 문서·PDF·동영상 등 {a0}개는 확인하지 않았어요", a0 = c.inner_unchecked).to_string());
    } else {
        v.push(t!("문서 작성자·동영상 위치 같은 파일 안의 다른 정보는 지우지 않아요").to_string());
    }
    v
}

impl App {
    /// plan2 5: 압축영수증을 끌어다 놓았을 때 — 옆의 압축 파일을 다시 해시해 맞춰 봄
    pub(super) fn check_receipt(&mut self, ctx: &egui::Context, path: PathBuf) {
        let dir = path.parent().map(Path::to_path_buf);
        self.start(ctx, "receipt", t!("압축영수증과 맞춰 보는 중…"), dir, move |ctl, _| {
            let r = hamsooni_zip::receipt::check(&path, &ctl);
            Done::Receipt(path, r)
        });
    }

    /// 열린 압축 파일(조각 포함)이 디스크의 파일이고, 고치는 중이 아니면 그 경로들
    fn open_files_for_receipt_check(&self) -> Option<Vec<PathBuf>> {
        if self.edit_flow.is_some() || self.edit_ask.is_some() {
            return None;
        }
        if self.preview_runs.iter().any(|r| !r.changed().is_empty()) {
            return None;
        }
        let l = self.listing.as_ref()?;
        let files = l.parts.paths.clone();
        if files.is_empty() || files.iter().any(|p| !p.is_file()) {
            return None;
        }
        Some(files)
    }

    /// 끌어다 놓은 것 안에 압축영수증이 하나면 맞춰 본다. 처리했으면 true (열린 압축에 넣지 않음)
    pub(super) fn try_drop_receipt(&mut self, ctx: &egui::Context, dropped: &[PathBuf]) -> bool {
        let recs: Vec<&PathBuf> = dropped.iter().filter(|p| hamsooni_zip::receipt::looks_like(p) && p.is_file()).collect();
        if recs.len() != 1 {
            return false;
        }
        let receipt = recs[0].clone();
        let others: Vec<PathBuf> = dropped.iter().filter(|p| *p != &receipt).cloned().collect();
        let Some(names) = hamsooni_zip::receipt::names_in(&receipt) else {
            // 깨졌거나 너무 크거나 이진 파일 — 맞춰 보면 Unreadable
            self.check_receipt(ctx, receipt);
            return true;
        };
        if others.is_empty() {
            if let Some(files) = self.open_files_for_receipt_check() {
                if let Some(pairs) = hamsooni_zip::receipt::pair_dropped(&names, files) {
                    self.check_receipt_with(ctx, receipt, pairs);
                    return true;
                }
            }
            self.check_receipt(ctx, receipt);
            return true;
        }
        if others.iter().any(|p| !p.is_file()) {
            return false;
        }
        if let Some(pairs) = hamsooni_zip::receipt::pair_dropped(&names, others) {
            self.check_receipt_with(ctx, receipt, pairs);
            true
        } else {
            false
        }
    }

    /// 짝을 못 찾은 조각 대신 고른 파일로 맞춰 봄
    fn check_receipt_with(&mut self, ctx: &egui::Context, path: PathBuf, picked: Vec<(String, PathBuf)>) {
        let dir = path.parent().map(Path::to_path_buf);
        self.receipt_picking = true;
        self.start(ctx, "receipt", t!("압축영수증과 맞춰 보는 중…"), dir, move |ctl, _| {
            let r = hamsooni_zip::receipt::check_with(&path, &picked, &ctl);
            Done::Receipt(path, r)
        });
    }

    /// 「어느 파일과 맞춰 볼까요?」 — 짝을 못 찾았을 때 파일을 골라 맞춰 봄. 조각이 여럿이면 조각 수만큼 고름
    pub(super) fn receipt_pick_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some((path, missing)) = self.receipt_pick.take() else { return };
        let (mut pick, mut close) = (false, false);
        let mut open = true;
        widgets::dialog(ctx, t!("어느 파일과 맞춰 볼까요?"), 520.0).open(&mut open).show(ctx, |ui| widgets::dialog_body(ui, |ui| {
            ui.add(egui::Label::new(t!("압축영수증 옆에서 압축 파일을 찾지 못했어요. 이름을 바꿨거나 다른 곳에 있다면 직접 골라 주세요.")).wrap());
            ui.add(egui::Label::new(RichText::new(missing.join(", ")).color(p.subtext)).wrap());
            if missing.len() > 1 {
                ui.add(egui::Label::new(t!("조각이 {a0}개예요. 조각 {a0}개를 한꺼번에 골라 주세요 (이름 순서대로 맞춰 봐요).", a0 = missing.len())).wrap());
            }
            ui.add_space(4.0);
            let a = widgets::dialog_actions(ui, widgets::MainBtn::Primary(t!("파일 고르기…")), &[], Some(t!("닫기")));
            pick = a.main;
            close = a.cancel;
        }));
        if pick {
            let dlg = super::nativedlg::FileDialog::new().set_title(t!("어느 파일과 맞춰 볼까요?"));
            let dlg = match path.parent() {
                Some(d) => dlg.set_directory(d),
                None => dlg,
            };
            let files = if missing.len() > 1 { dlg.pick_files().unwrap_or_default() } else { dlg.pick_file().into_iter().collect() };
            if files.is_empty() {
                self.receipt_pick = Some((path, missing));
                return;
            }
            match hamsooni_zip::receipt::pair_picked(&missing, files) {
                Ok(pairs) => self.check_receipt_with(ctx, path, pairs),
                Err(n) => {
                    self.set_notice(Notice { details: None, kind: NoticeKind::Error, title: t!("고른 파일 수가 조각 수와 달라요").into(), lines: vec![t!("조각 {a0}개를 모두 골라야 맞춰 볼 수 있어요 (고른 파일 {a1}개)", a0 = missing.len(), a1 = n)], reveal: None });
                }
            }
            return;
        }
        if open && !close {
            self.receipt_pick = Some((path, missing));
        }
    }

    /// 화면 시험용
    pub(super) fn on_receipt_checked_pub(&mut self, path: PathBuf, c: hamsooni_zip::receipt::Check) {
        self.on_receipt_checked(path, Ok(c));
    }

    fn on_receipt_checked(&mut self, path: PathBuf, r: Result<hamsooni_zip::receipt::Check, Error>) {
        use hamsooni_zip::receipt::Check;
        let was_picking = std::mem::take(&mut self.receipt_picking);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (kind, title, lines): (NoticeKind, String, Vec<String>) = match r {
            Ok(Check::Same) => (NoticeKind::Ok, t!("압축영수증과 같아요").into(), vec![t!("옆에 있는 압축 파일이 압축영수증을 만든 때와 같아요").into(), name]),
            Ok(Check::Differs(v)) => {
                (NoticeKind::Error, hamsooni_zip::tone::receipt_differs_title(), vec![v.join(", "), name])
            }
            Ok(Check::Missing(v)) => {
                // 처음 맞춰 볼 때 짝이 없으면 「어느 파일과 맞춰 볼까요?」 (고른 파일로 다시 볼 때는 묻지 않음)
                if !was_picking {
                    self.receipt_pick = Some((path.clone(), v));
                    return;
                }
                (NoticeKind::Error, t!("압축영수증 옆에 압축 파일이 없어요").into(), vec![v.join(", "), name])
            }
            Ok(Check::Unreadable) => (NoticeKind::Error, t!("읽을 수 없는 압축영수증이에요").into(), vec![name]),
            Err(Error::Cancelled) => (NoticeKind::Info, t!("멈췄어요").into(), vec![]),
            Err(e) => (NoticeKind::Error, t!("압축영수증과 맞춰 보지 못했어요").into(), vec![e.to_string()]),
        };
        self.set_notice(Notice { details: None, kind, title, lines, reveal: None });
    }

    fn maybe_done_toast(&self, ctx: &egui::Context, ms: u64) {
        let tune = hamsooni_zip::expert::active(self.settings.mode, self.settings.expert_tune);
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if focused || ms < u64::from(tune.notify_min_s) * 1000 {
            return;
        }
        let secs = (ms / 1000).max(1);
        hamsooni_zip::schedule::show_toast_later(t!("작업이 끝났어요").into(), t!("{a0}초 걸렸어요", a0 = secs));
    }
}

/// 드라이브가 빠진 쪽을 쉬운 말로 (둘 다 아니면 None)
pub(super) fn removed_drive_line(src_gone: bool, dst_gone: bool) -> Option<&'static str> {
    match (src_gone, dst_gone) {
        (true, true) => Some(t!("USB가 빠진 것 같아요. 다시 꽂고 다시 해 보세요")),
        (true, false) => Some(t!("원본(USB)이 빠진 것 같아요. 다시 꽂고 다시 해 보세요")),
        (false, true) => Some(t!("저장 위치(USB)가 빠진 것 같아요. 다시 꽂고 다시 해 보세요")),
        (false, false) => None,
    }
}

/// 진단 기록을 남겼다는 줄을 붙인다. 오류 줄이 이미 진단 폴더를 말하면 두 줄을 한 줄로 합치고,
/// 드라이브가 빠졌다는 줄이면(원인을 이미 앎) 붙이지 않는다
pub(super) fn add_diag_line(lines: &mut Vec<String>) {
    let generic = t!("파일을 읽거나 쓰지 못했어요. 다시 해 보고, 계속되면 ℹ 정보 → 진단 폴더의 기록을 보내 주세요");
    let removed = [removed_drive_line(true, true), removed_drive_line(true, false), removed_drive_line(false, true)];
    if lines.iter().any(|l| removed.contains(&Some(l.as_str()))) {
        return;
    }
    if let Some(l) = lines.iter_mut().find(|l| l.contains(generic)) {
        *l = l.replace(generic, t!("파일을 읽거나 쓰지 못했어요. 원인을 찾을 수 있게 진단 기록을 남겼어요 (ℹ 정보 → 진단 폴더 열기)"));
        return;
    }
    lines.push(t!("원인을 찾을 수 있게 진단 기록을 남겼어요 (ℹ 정보 → 진단 폴더 열기). 파일 이름은 들어 있지 않아요").into());
}
