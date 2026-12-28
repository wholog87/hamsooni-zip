//! '합쳐 풀기' — 이미 있는 폴더에 풀 때 같은 이름 파일을 하나씩 묻는다 (덮어쓰기 / 건너뛰기 / 둘 다 두기, 모두 적용).
//! 아무것도 묻지 않고 덮어쓰지 않는다. 덮어쓴 원래 파일은 휴지통으로 간다.
use super::*;
use hamsooni_zip::extract::{MergeChoices, Resolve};

pub(super) struct MergeAsk {
    pub(super) dest: PathBuf,
    pub(super) list: Vec<String>,
    pub(super) idx: usize,
    pub(super) choices: MergeChoices,
    pub(super) all: bool,
}

impl App {
    /// 다른 압축 파일을 열 때: 앞 압축 파일에 대한 질문 창과 '그래도 풀기' 허락을 버린다
    pub(super) fn forget_questions_about_previous_archive(&mut self) {
        self.merge_ask = None;
        self.add_ask = None;
        self.next_merge = None;
        self.last_merge = None;
        if self.confirm.as_ref().is_some_and(|c| matches!(c.then, safety::Then::Extract | safety::Then::Retry)) {
            self.confirm = None;
        }
        if self.ask.as_ref().is_some_and(|a| matches!(a.what, AskFor::Extract(_) | AskFor::Retry)) {
            self.ask = None;
        }
        self.allow = Default::default();
        self.allow_last = Default::default();
    }

    pub(super) fn ask_conflicts(&mut self, list: Vec<String>) {
        let dest = self.last_dest.clone().flatten().unwrap_or_default();
        let choices = self.last_merge.clone().unwrap_or_default();
        self.merge_ask = Some(MergeAsk { dest, list, idx: 0, choices, all: false });
    }

    pub(super) fn merge_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut m) = self.merge_ask.take() else { return };
        let n = m.list.len();
        let name = m.list.get(m.idx).cloned().unwrap_or_default();
        let mut pick: Option<Resolve> = None;
        let mut stop = false;
        let mut open = true;
        widgets::dialog(ctx, t!("같은 이름의 파일이 있어요"), 580.0).open(&mut open).show(ctx, |ui| {
            // 글자를 키워도 아래 단추 줄이 화면 밖으로 밀리지 않게, 본문만 스크롤한다.
            widgets::dialog_scroll_footer(ui, |ui| {
                ui.label(RichText::new(t!("{a0} / {a1}", a0 = m.idx + 1, a1 = n)).color(p.subtext));
                ui.add(egui::Label::new(RichText::new(&name).strong()).wrap());
            }, |ui| {
                // 경고문은 단추와 같이 고정: 글자를 키워도 스크롤 칸에 숨지 않게.
                let can_overwrite = platform::has_recycle_bin(&m.dest);
                let warn = t!("이 폴더에는 휴지통이 없어요. 덮어쓰면 원래 파일이 <<영구히 지워지므로>> 덮어쓰기는 할 수 없어요");
                if !can_overwrite {
                    widgets::danger_emph_label(ui, p, warn);
                }
                if n - m.idx > 1 {
                    widgets::on_off_row(ui, &mut m.all, t!("남은 {a0}개 모두 똑같이", a0 = n - m.idx));
                }
                let overwrite_hover = if can_overwrite {
                    t!("원래 파일은 휴지통으로 보내고 새 파일로 바꿔요").to_string()
                } else {
                    hamsooni_zip::i18n::strip_emph(warn)
                };
                let a = widgets::dialog_actions_with(
                    ui,
                    widgets::MainBtn::Primary(t!("둘 다 두기")),
                    &[(t!("건너뛰기"), true), (t!("덮어쓰기"), can_overwrite)],
                    Some(t!("그만두기")),
                    widgets::DialogActionOpts {
                        main_hover: Some(t!("새 파일 이름 끝에 (2) 를 붙여요")),
                        extra_hover: &[Some(t!("원래 파일을 그대로 두고 새 파일은 풀지 않아요")), Some(overwrite_hover.as_str())],
                        ..Default::default()
                    },
                );
                if a.main {
                    pick = Some(Resolve::KeepBoth);
                } else if a.extra == Some(0) {
                    pick = Some(Resolve::Skip);
                } else if a.extra == Some(1) {
                    pick = Some(Resolve::Overwrite);
                }
                if a.cancel {
                    stop = true;
                }
            });
        });
        if stop || !open {
            self.set_notice(Notice { details: None, kind: NoticeKind::Info, title: t!("풀지 않았어요 (아무 파일도 바꾸지 않았어요)").into(), lines: vec![], reveal: None });
            return;
        }
        let Some(r) = pick else {
            self.merge_ask = Some(m);
            return;
        };
        if m.all {
            m.choices.all = Some(r);
        } else {
            m.choices.each.insert(name, r);
            m.idx += 1;
            if m.idx < n {
                self.merge_ask = Some(m);
                return;
            }
        }
        // 다 정했음 → 앞서 허락받은 것(아주 큰 파일 등)은 그대로 두고 다시 풀기
        self.allow = self.allow_last;
        self.next_merge = Some(m.choices);
        let dest = m.dest;
        self.extract_here_sel(ctx, Some(dest), None);
    }
}
