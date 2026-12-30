//! 위쪽 두 줄: 메뉴 줄(파일·편집·보기·도구·도움말 — 모든 기능)과 도구 막대 한 줄(자주 쓰는 것만).
//! 도구 막대는 「글자 모드」(기본)와 「아이콘 모드」 두 가지. 자리가 모자라면 덜 쓰는 것부터 » 메뉴로 보내고
//! 두 번째 줄로 내려가지 않는다. 아이콘은 붓으로 그리는 납작한 그림(외부 그림 없음)이라 150% 에서도 선명하다.
use super::*;
use egui::{pos2, vec2, Color32, Id, Key, Modifiers, Popup, Rect, Sense};

/// 메뉴·도구 막대가 하는 모든 일
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Act {
    Open,
    CompressFiles,
    CompressFolder,
    Extract,
    ExtractTo,
    ExtractMerge,
    ExtractSel,
    ExtractMany,
    Props,
    CopyList,
    View,
    OpenWith,
    OpenMusic,
    Quit,
    AddFiles,
    AddFolder,
    Delete,
    Rename,
    Renumber,
    SelectAll,
    Search,
    MyPc,
    Preview,
    Dark,
    Reload,
    ToolbarText,
    ToolbarIcon,
    Test,
    Sha256,
    AvScan,
    Compare,
    Convert,
    IndexOld,
    Sfx,
    Repair,
    Tidy,
    TidyFind,
    Settings,
    Help,
    About,
}

impl Act {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) const ALL: [Act; 40] = [
        Act::Open, Act::CompressFiles, Act::CompressFolder, Act::Extract, Act::ExtractTo, Act::ExtractMerge, Act::ExtractSel, Act::ExtractMany, Act::Props, Act::CopyList, Act::View, Act::OpenWith, Act::OpenMusic, Act::Quit,
        Act::AddFiles, Act::AddFolder, Act::Delete, Act::Rename, Act::Renumber, Act::SelectAll, Act::Search,
        Act::MyPc, Act::Preview, Act::Dark, Act::Reload, Act::ToolbarText, Act::ToolbarIcon,
        Act::Test, Act::Sha256, Act::AvScan, Act::Compare, Act::Convert, Act::IndexOld, Act::Sfx, Act::Repair, Act::Tidy, Act::TidyFind, Act::Settings,
        Act::Help, Act::About,
    ];

    /// 화면 글자 (메뉴·글자 모드 단추). 그림 글자가 앞에 붙은 것은 기존 단추 문구 그대로
    pub(super) fn label(self, dark: bool) -> &'static str {
        match self {
            Act::Open => t!("📂 열기"),
            Act::CompressFiles => t!("파일 압축하기…"),
            Act::CompressFolder => t!("폴더 압축하기…"),
            Act::Extract => t!("📤 풀기"),
            Act::ExtractTo => t!("다른 위치에 풀기…"),
            Act::ExtractMerge => t!("합쳐 풀기…"),
            Act::ExtractSel => t!("선택 항목 풀기"),
            Act::ExtractMany => t!("여러 압축 파일을 한 폴더에 풀기…"),
            Act::Props => t!("압축 파일 정보…"),
            Act::CopyList => t!("이름 목록 복사"),
            Act::View => t!("🔍 열어 보기"),
            Act::OpenWith => t!("연결 프로그램으로 열기"),
            Act::OpenMusic => t!("음악 앱으로 열기"),
            Act::Quit => t!("끝내기"),
            Act::AddFiles => t!("➕ 파일 추가"),
            Act::AddFolder => t!("📁 폴더 추가"),
            Act::Delete => t!("➖ 선택 삭제"),
            Act::Rename => t!("✏ 이름 바꾸기"),
            Act::Renumber => t!("🔢 번호 맞추기…"),
            Act::SelectAll => t!("모두 고르기"),
            Act::Search => t!("🔍 이름 검색"),
            Act::MyPc => t!("🖥 내 PC"),
            Act::Preview => t!("👁 미리 보기"),
            Act::Dark => {
                if dark {
                    t!("☀ 라이트")
                } else {
                    t!("🌙 다크")
                }
            }
            Act::Reload => t!("다시 읽기"),
            Act::ToolbarText => t!("글자 모드"),
            Act::ToolbarIcon => t!("아이콘 모드"),
            Act::Test => t!("✔ 검사"),
            Act::Sha256 => t!("SHA-256"),
            Act::AvScan => t!("🛡 악성코드 검사"),
            Act::Compare => t!("⇄ 비교…"),
            Act::Convert => t!("🔁 변환…"),
            Act::IndexOld => t!("목차 넣기…"),
            Act::Sfx => t!("🛠 자동 풀기 exe"),
            Act::Repair => t!("🔧 ZIP 고치기…"),
            Act::Tidy => t!("압축 파일 정리"),
            Act::TidyFind => t!("압축 속 파일 찾기…"),
            Act::Settings => t!("⚙ 설정"),
            Act::Help => t!("? 도움말"),
            Act::About => t!("ℹ 정보"),
        }
    }

    /// 단축키 (메뉴 오른쪽·풍선 도움말에 보여 줌)
    pub(super) fn shortcut(self) -> Option<&'static str> {
        Some(match self {
            Act::Open => "Ctrl+O",
            Act::Extract => "Ctrl+E",
            Act::SelectAll => "Ctrl+A",
            Act::Search => "Ctrl+F",
            Act::Delete => "Delete",
            Act::Rename => "F2",
            Act::Preview => "Space",
            Act::Reload => "F5",
            Act::Help => "F1",
            Act::Quit => "Alt+F4",
            _ => return None,
        })
    }

    /// 무엇을 하는지 한 줄 (풍선 도움말). 기존 단추의 설명 문구 그대로
    fn about(self, sel_empty: bool, is_zip: bool) -> Option<&'static str> {
        Some(match self {
            Act::Extract => t!("자동 폴더 풀기: 최상위 항목이 여러 개면 새 폴더에, 하나면 그 자리에 풀어요"),
            Act::ExtractMerge => t!("이미 있는 폴더 안에 합쳐서 풀어요. 같은 이름 파일은 하나씩 물어봐요"),
            Act::ExtractSel => t!("고른 항목만 왼쪽에 보이는 폴더에 풀어요 (끌어다 놓아도 돼요)"),
            Act::Props => t!("열어 둔 압축 파일의 파일 수·크기·주석을 보여 줘요"),
            Act::CopyList => t!("고른 항목(없으면 전부)의 이름을 한 줄에 하나씩 복사해요"),
            Act::ExtractMany => t!("압축 파일을 여러 개 골라 폴더 하나에 한꺼번에 풀어요. 같은 이름 파일은 기본으로 덮어쓰지 않고 (2)를 붙여요"),
            Act::MyPc => t!("왼쪽 '내 PC' 창 보이기/숨기기 (창이 좁으면 자동으로 숨겨져요)"),
            Act::Preview => t!("고른 그림·글·영상·문서 파일을 오른쪽에 보여 줘요 (Space).\n그림·글·문서 글은 메모리에서만 풀고, 영상은 그 파일만 잠깐 풀어 장면을 만들어요"),
            Act::AddFiles => t!("지금 보고 있는 폴더에 파일을 넣어요 (끌어다 놓아도 돼요)"),
            Act::AddFolder => t!("폴더를 통째로 넣어요"),
            Act::Delete => t!("고른 항목을 압축 파일에서 지워요 (확인을 한 번 더 물어요)"),
            Act::Rename => t!("고른 항목 하나의 이름을 압축 파일 안에서 바꿔요. 내용은 다시 압축하지 않아요"),
            Act::Renumber => t!("고른 항목들 이름 속 첫 번호의 자릿수를 맞춰요 (1, 2, 10 → 01, 02, 10). 바꾸기 전에 어떻게 바뀌는지 보여 줘요"),
            Act::View => t!("풀지 않고 임시로 꺼내 기본 프로그램으로 열어요 (닫으면 지워져요). 더블클릭도 같아요"),
            Act::OpenWith => t!("고른 파일을 지정한 프로그램으로 열어요. 윈도우 기본 앱은 바꾸지 않아요"),
            Act::OpenMusic => t!("고른 음악을 이 PC의 음악 앱으로 열어요. 윈도우 기본 앱은 바꾸지 않아요"),
            Act::Test => t!("아무것도 풀지 않고 압축 파일이 손상되지 않았는지 끝까지 확인해요"),
            Act::Sha256 => t!("이 압축 파일(조각마다)의 SHA-256 을 계산해 보여 줘요. 받은 파일이 바뀌지 않았는지 비교할 때 써요"),
            Act::AvScan => {
                if sel_empty {
                    t!("이 PC 에 설치된 백신에게 압축 파일 속 파일을 하나씩 보여 줘요. 풀지 않고 메모리에서만 읽어요")
                } else {
                    t!("고른 항목만 이 PC 에 설치된 백신으로 검사해요. 풀지 않고 메모리에서만 읽어요")
                }
            }
            Act::Compare => t!("다른 압축 파일과 비교해서 무엇이 다른지 보여 줘요 (풀지 않아요)"),
            Act::IndexOld => t!("목차가 없는 옛 압축 파일에 목차를 넣어, 목차가 든 새 ZIP을 옆에 만들어요 (원본은 그대로)"),
            Act::Convert => t!("ZIP · 7Z · TAR.GZ · TAR.XZ · TAR.ZST 등 다른 형식으로 바꿔 새 파일로 저장해요 (원본은 그대로)"),
            Act::Sfx => {
                if is_zip {
                    t!("이 ZIP 을 프로그램 없이도 풀리는 exe 한 개로 만들어요")
                } else {
                    t!("ZIP 으로 바꾼 뒤 자동 풀기 exe 로 만들어요")
                }
            }
            Act::Repair => t!("손상된 ZIP 에서 살릴 수 있는 파일만 골라 '(고침).zip' 을 새로 만들어요. 원본은 그대로 둬요"),
            Act::Tidy => t!("쌓여 있는 압축 파일을 찾아서 무엇이 들었는지 알려 드려요."),
            _ => return None,
        })
    }
}

/// 그림 글자·말줄임표를 뺀 이름 (아이콘 풍선·화면 읽기 프로그램용)
pub(super) fn plain_name(label: &str) -> String {
    let mut s = label.trim();
    if let Some((head, rest)) = s.split_once(' ') {
        if !head.is_empty() && head.chars().all(|c| !c.is_alphanumeric()) {
            s = rest.trim();
        }
    }
    s.trim_end_matches('…').trim_end_matches("...").trim().to_string()
}

/// 이름 + 단축키 (풍선 첫 줄)
fn name_with_key(a: Act, dark: bool) -> String {
    match a.shortcut() {
        Some(k) => format!("{} ({k})", plain_name(a.label(dark))),
        None => plain_name(a.label(dark)),
    }
}

/// 한 줄에 다 안 들어가면 순위가 큰(덜 쓰는) 것부터 숨긴다. `more_w` 는 » 단추 폭.
/// 돌려주는 값: 각 항목을 도구 막대에 보일지
pub(super) fn fit_row(widths: &[f32], rank: &[u8], avail: f32, more_w: f32) -> Vec<bool> {
    let mut show = vec![true; widths.len()];
    let total: f32 = widths.iter().sum();
    if total <= avail {
        return show;
    }
    let mut used = total + more_w;
    let mut order: Vec<usize> = (0..widths.len()).collect();
    order.sort_by(|&a, &b| rank[b].cmp(&rank[a]).then(b.cmp(&a)));
    for i in order {
        if used <= avail {
            break;
        }
        show[i] = false;
        used -= widths[i];
    }
    show
}

/// 도구 막대 항목 (보이는 순서)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tb {
    MyPc,
    Open,
    Compress,
    Extract,
    AddFiles,
    Delete,
    View,
    Test,
    Preview,
    Settings,
    Help,
}

impl Tb {
    pub(super) const ALL: [Tb; 11] = [Tb::MyPc, Tb::Open, Tb::Compress, Tb::Extract, Tb::AddFiles, Tb::Delete, Tb::View, Tb::Test, Tb::Preview, Tb::Settings, Tb::Help];
    /// 숨기는 순서 (클수록 먼저 » 로)
    fn rank(self) -> u8 {
        match self {
            Tb::Open | Tb::Extract | Tb::Compress => 0,
            Tb::Settings => 2,
            Tb::Test => 3,
            Tb::AddFiles => 4,
            Tb::Delete => 5,
            Tb::MyPc => 6,
            Tb::Help => 7,
            Tb::View => 8,
            Tb::Preview => 9,
        }
    }
    fn act(self) -> Act {
        match self {
            Tb::MyPc => Act::MyPc,
            Tb::Open => Act::Open,
            Tb::Compress => Act::CompressFiles,
            Tb::Extract => Act::Extract,
            Tb::AddFiles => Act::AddFiles,
            Tb::Delete => Act::Delete,
            Tb::View => Act::View,
            Tb::Test => Act::Test,
            Tb::Preview => Act::Preview,
            Tb::Settings => Act::Settings,
            Tb::Help => Act::Help,
        }
    }
    fn icon(self) -> Icon {
        match self {
            Tb::MyPc => Icon::Pc,
            Tb::Open => Icon::Open,
            Tb::Compress => Icon::Compress,
            Tb::Extract => Icon::Extract,
            Tb::AddFiles => Icon::Add,
            Tb::Delete => Icon::Delete,
            Tb::View => Icon::View,
            Tb::Test => Icon::Test,
            Tb::Preview => Icon::Eye,
            Tb::Settings => Icon::Gear,
            Tb::Help => Icon::Help,
        }
    }
    /// 압축 파일이 열려 있을 때만 의미가 있는 항목 (안 열렸으면 자리만 차지하지 않게 숨김 — 예전 도구 줄과 같음)
    fn needs_listing(self) -> bool {
        matches!(self, Tb::AddFiles | Tb::Delete | Tb::View | Tb::Test | Tb::Preview)
    }
}

/// 손으로 그리는 아이콘
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Icon {
    Pc,
    Open,
    Compress,
    Extract,
    Add,
    Delete,
    View,
    Test,
    Eye,
    Gear,
    Help,
    More,
}

/// 아이콘 단추 크기 (점 단위)
const ICON_BTN: f32 = 30.0;
fn submenu_shift(screen: Rect, frame_top: f32, frame_bottom: f32) -> f32 {
    (frame_bottom - (screen.bottom() - 4.0))
        .max(0.0)
        .min((frame_top - (screen.top() + 4.0)).max(0.0))
}

fn fix_submenu_background(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    for salt in ["hz-names-scroll", "hz-names-more-scroll"] {
        let key = Id::new(("hz-submenu-background", salt));
        let data = ctx.data(|d| d.get_temp::<(u64, egui::LayerId, f32)>(key));
        if let Some((shown, layer, shift)) = data {
            if shown == pass && shift > 0.0 {
                let clip = ctx.content_rect().translate(vec2(0.0, shift));
                ctx.graphics_mut(|g| {
                    if let Some(list) = g.get_mut(layer) {
                        // 메뉴 틀의 배경은 첫 항목에 먼저 자리를 잡아 둔 뒤 마지막에 그려진다.
                        list.mutate_shape(egui::layers::ShapeIdx(0), |shape| shape.clip_rect = clip);
                    }
                });
            }
        }
    }
}

/// 메뉴가 창 아래끝까지 다 안 들어가면 메뉴 안에서 위아래로 굴릴 수 있게 한다.
/// 하위 메뉴는 아래에 자리가 모자라면 위로 올리고, 창 전체 높이보다 길면 안에서 스크롤한다.
fn menu_scroll<R>(ui: &mut egui::Ui, salt: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let frame = egui::Frame::menu(ui.style()).total_margin();
    let submenu = matches!(salt, "hz-names-scroll" | "hz-names-more-scroll");
    let local_top = ui.cursor().top();
    let max_h = if submenu {
        (screen.height() - frame.top - frame.bottom - 8.0).max(48.0)
    } else {
        (screen.bottom() - local_top - frame.bottom - 4.0).max(48.0)
    };
    let id = ui.id().with(("hz-menu-content-h", salt));
    let stored = ctx.data(|d| d.get_temp::<f32>(id));
    let last_h = stored.unwrap_or(max_h);
    let view_h = last_h.min(max_h).max(1.0);
    let top = ui.cursor().min;
    let room = Rect::from_min_size(top, vec2(ui.available_width(), view_h));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(*ui.layout()));
    let initial_shift = if submenu {
        submenu_shift(screen, local_top - frame.top, local_top + view_h + frame.bottom)
    } else {
        0.0
    };
    if submenu {
        child.set_clip_rect(screen.translate(vec2(0.0, initial_shift)));
    }
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt((salt, id))
        .max_height(view_h)
        .min_scrolled_height(view_h.min(64.0))
        .auto_shrink([true, true]);
    if submenu && last_h > max_h + 0.5 {
        scroll = scroll.scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible);
    }
    let out = scroll.show(&mut child, body);
    let used = child.min_rect();
    ui.advance_cursor_after_rect(used);
    let content_h = out.content_size.y;
    if submenu {
        let shift = submenu_shift(screen, local_top - frame.top, used.bottom() + frame.bottom);
        let layer = ui.layer_id();
        let previous = ctx.layer_transform_to_global(layer).map_or(0.0, |t| t.translation.y);
        ctx.set_transform_layer(layer, egui::emath::TSTransform::from_translation(vec2(0.0, -shift)));
        if (shift - initial_shift).abs() > 0.5 {
            ctx.request_discard("submenu position");
        }
        if (shift + previous).abs() > 0.5 {
            ctx.request_repaint();
        }
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(Id::new(("hz-submenu-background", salt)), (pass, layer, shift)));
    }
    if stored.is_none() || (content_h - last_h).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(id, content_h));
        if submenu {
            ctx.request_discard("submenu content height");
        } else {
            ctx.request_repaint();
        }
    }
    let max_off = (content_h - out.inner_rect.height()).max(0.0);
    if max_off > 0.5 {
        let step = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let mut d = 0.0;
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                d -= step * 2.0;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                d += step * 2.0;
            }
            if i.consume_key(Modifiers::NONE, Key::End) {
                d = -max_off - out.state.offset.y - 1.0;
            }
            if i.consume_key(Modifiers::NONE, Key::Home) {
                d = out.state.offset.y + 1.0;
            }
        });
        if d != 0.0 {
            let mut st = out.state;
            st.offset.y = (st.offset.y - d).clamp(0.0, max_off);
            st.store(ui.ctx(), out.id);
            ui.ctx().request_repaint();
        }
    }
    out.inner
}

/// 메뉴 항목의 풍선 도움말. 기본 위치(항목 바로 아래)는 아래 메뉴 항목을 가리므로 메뉴 옆(오른쪽, 자리가 없으면 왼쪽)에 띄운다.
fn menu_tip(r: &egui::Response, text: &str) {
    let mut tip = if r.enabled() { egui::Tooltip::for_enabled(r) } else { egui::Tooltip::for_disabled(r) };
    tip.popup = tip
        .popup
        .align(egui::RectAlign::RIGHT_START)
        .align_alternatives(&[egui::RectAlign::LEFT_START, egui::RectAlign::RIGHT_END, egui::RectAlign::LEFT_END]);
    // 옆 자리가 도움말 폭보다 좁으면 창 안으로 밀려 메뉴 위를 덮으므로, 넓은 쪽 옆자리에 맞춰 폭을 줄여 여러 줄로 접는다.
    let screen = r.ctx.content_rect();
    let frame_w = r.ctx.global_style().spacing.menu_margin.sum().x + 4.0;
    let right_w = screen.right() - r.rect.right() - 4.0 - frame_w;
    let left_w = r.rect.left() - screen.left() - 4.0 - frame_w;
    let side_w = right_w.max(left_w);
    if side_w < left_w + 0.5 {
        tip.popup = tip.popup.align(egui::RectAlign::LEFT_START).align_alternatives(&[egui::RectAlign::RIGHT_START]);
    }
    let max_w = side_w.min(r.ctx.global_style().spacing.tooltip_width);
    tip.show(|ui| {
        ui.set_max_width(max_w.max(60.0));
        ui.label(text);
    });
}

/// 메뉴 머리 id (Alt+글자로 열 때 씀)
pub(super) fn menu_id(i: usize) -> Id {
    Id::new(("hz-menubar", i))
}
pub(super) const MENU_KEYS: [Key; 5] = [Key::F, Key::E, Key::V, Key::T, Key::H];

/// 아이콘 하나 그리기. `r` 는 그릴 네모(정사각형), `c` 는 선 색, `acc` 는 강조 색
pub(super) fn paint_icon(painter: &egui::Painter, r: Rect, icon: Icon, c: Color32, acc: Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let s = r.width() / 16.0; // 16칸 격자
    let o = pos2(snap(r.min.x), snap(r.min.y));
    let p = |x: f32, y: f32| pos2(o.x + x * s, o.y + y * s);
    let w = (1.5 * s).max(1.0);
    let st = Stroke::new(w, c);
    let sa = Stroke::new(w, acc);
    let line = |a: egui::Pos2, b: egui::Pos2, st: Stroke| painter.line_segment([a, b], st);
    let poly = |pts: Vec<egui::Pos2>, st: Stroke| painter.add(egui::Shape::line(pts, st));
    let rr = |a: egui::Pos2, b: egui::Pos2, st: Stroke| painter.rect_stroke(Rect::from_two_pos(a, b), CornerRadius::same((1.5 * s) as u8), st, egui::StrokeKind::Middle);
    match icon {
        Icon::Pc => {
            rr(p(2.0, 2.5), p(14.0, 11.0), st);
            line(p(8.0, 11.0), p(8.0, 13.5), st);
            line(p(5.0, 13.5), p(11.0, 13.5), st);
        }
        Icon::Open => {
            poly(vec![p(1.5, 12.5), p(1.5, 3.0), p(6.0, 3.0), p(7.5, 4.5), p(12.5, 4.5), p(12.5, 6.5)], st);
            poly(vec![p(1.5, 12.5), p(4.0, 6.5), p(15.0, 6.5), p(12.5, 12.5), p(1.5, 12.5)], sa);
        }
        Icon::Compress => {
            // 상자 속으로 들어가는 화살표 (풀기와 짝: 풀기는 상자에서 나오는 화살표)
            poly(vec![p(2.0, 7.5), p(2.0, 14.0), p(14.0, 14.0), p(14.0, 7.5)], st);
            line(p(8.0, 1.5), p(8.0, 11.0), sa);
            poly(vec![p(4.5, 7.5), p(8.0, 11.0), p(11.5, 7.5)], sa);
        }
        Icon::Extract => {
            poly(vec![p(2.0, 7.5), p(2.0, 14.0), p(14.0, 14.0), p(14.0, 7.5)], st);
            line(p(8.0, 11.0), p(8.0, 1.5), sa);
            poly(vec![p(4.5, 5.0), p(8.0, 1.5), p(11.5, 5.0)], sa);
        }
        Icon::Add => {
            poly(vec![p(9.0, 1.5), p(3.0, 1.5), p(3.0, 14.5), p(8.0, 14.5)], st);
            poly(vec![p(9.0, 1.5), p(13.0, 5.5), p(13.0, 8.0)], st);
            line(p(12.0, 9.5), p(12.0, 15.0), sa);
            line(p(9.25, 12.25), p(14.75, 12.25), sa);
        }
        Icon::Delete => {
            line(p(2.0, 4.0), p(14.0, 4.0), st);
            poly(vec![p(6.0, 4.0), p(6.0, 2.0), p(10.0, 2.0), p(10.0, 4.0)], st);
            poly(vec![p(3.5, 4.0), p(4.5, 14.5), p(11.5, 14.5), p(12.5, 4.0)], st);
            line(p(6.5, 7.0), p(6.8, 12.0), sa);
            line(p(9.5, 7.0), p(9.2, 12.0), sa);
        }
        Icon::View => {
            poly(vec![p(7.0, 2.5), p(2.5, 2.5), p(2.5, 13.5), p(13.5, 13.5), p(13.5, 9.0)], st);
            line(p(7.5, 8.5), p(14.0, 2.0), sa);
            poly(vec![p(9.5, 2.0), p(14.0, 2.0), p(14.0, 6.5)], sa);
        }
        Icon::Test => {
            painter.circle_stroke(p(8.0, 8.0), 6.3 * s, st);
            poly(vec![p(4.8, 8.2), p(7.0, 10.5), p(11.3, 5.8)], sa);
        }
        Icon::Eye => {
            let mut pts = Vec::new();
            for i in 0..=16 {
                let t = i as f32 / 16.0;
                let x = 1.5 + 13.0 * t;
                let y = 8.0 - 4.5 * (std::f32::consts::PI * t).sin();
                pts.push(p(x, y));
            }
            for i in (0..16).rev() {
                let t = i as f32 / 16.0;
                let x = 1.5 + 13.0 * t;
                let y = 8.0 + 4.5 * (std::f32::consts::PI * t).sin();
                pts.push(p(x, y));
            }
            poly(pts, st);
            painter.circle_filled(p(8.0, 8.0), 2.2 * s, acc);
        }
        Icon::Gear => {
            let ctr = p(8.0, 8.0);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (sn, cs) = a.sin_cos();
                line(pos2(ctr.x + cs * 4.6 * s, ctr.y + sn * 4.6 * s), pos2(ctr.x + cs * 6.8 * s, ctr.y + sn * 6.8 * s), Stroke::new(w * 1.6, c));
            }
            painter.circle_stroke(ctr, 4.6 * s, st);
            painter.circle_stroke(ctr, 1.8 * s, sa);
        }
        Icon::Help => {
            painter.circle_stroke(p(8.0, 8.0), 6.3 * s, st);
            let mut pts = Vec::new();
            for i in 0..=10 {
                let a = std::f32::consts::PI * (1.0 + i as f32 / 10.0 * 1.25);
                pts.push(pos2(o.x + (8.0 + 2.3 * a.cos()) * s, o.y + (6.3 + 2.3 * a.sin()) * s));
            }
            pts.push(p(8.0, 9.6));
            poly(pts, sa);
            painter.circle_filled(p(8.0, 11.9), 0.95 * s, acc);
        }
        Icon::More => {
            for x in [4.0, 8.0, 12.0] {
                painter.circle_filled(p(x, 8.0), 1.3 * s, c);
            }
        }
    }
}

/// 작은 아래 세모 (펼침 표시)
fn paint_caret(painter: &egui::Painter, ctr: egui::Pos2, c: Color32) {
    painter.add(egui::Shape::convex_polygon(vec![pos2(ctr.x - 3.5, ctr.y - 1.75), pos2(ctr.x + 3.5, ctr.y - 1.75), pos2(ctr.x, ctr.y + 2.25)], c, Stroke::NONE));
}

/// 아이콘 단추: 납작하고, 올리면 바탕이 생기고, 켜진 상태면 강조 바탕. 화면 읽기 이름 = `name`
pub(super) fn icon_button(ui: &mut egui::Ui, icon: Icon, name: &str, enabled: bool, on: bool, primary: bool, caret: bool) -> egui::Response {
    let p = Palette::of(ui.visuals().dark_mode);
    let w = if caret { ICON_BTN + 10.0 } else { ICON_BTN };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ICON_BTN - 2.0), if enabled { Sense::click() } else { Sense::hover() });
    let resp = widgets::named(resp, name);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let cr = CornerRadius::same(7);
        let hot = enabled && (resp.hovered() || resp.has_focus());
        if primary && enabled {
            painter.rect_filled(rect, cr, if hot { p.accent.gamma_multiply(0.85) } else { p.accent });
        } else if on {
            painter.rect_filled(rect, cr, p.accent_soft);
        } else if hot {
            painter.rect_filled(rect, cr, p.hover);
        }
        if resp.has_focus() {
            painter.rect_stroke(rect, cr, Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
        }
        let (c, acc) = if !enabled {
            let g = p.disabled_text();
            (g, g)
        } else if primary {
            (p.on_accent(), p.on_accent())
        } else {
            (p.text, p.accent)
        };
        let isz = 18.0;
        let ix = rect.min.x + (ICON_BTN - isz) / 2.0;
        let ir = Rect::from_min_size(pos2(ix, rect.center().y - isz / 2.0), vec2(isz, isz));
        paint_icon(painter, ir, icon, c, acc);
        if caret {
            paint_caret(painter, pos2(rect.max.x - 8.0, rect.center().y + 1.0), c);
        }
    }
    resp
}

/// 아이콘 모드의 텍스트 모드 폭 재기: 단추 글자 폭 + 안쪽 여백
fn text_btn_w(ui: &egui::Ui, text: &str) -> f32 {
    let g = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
    g.size().x + ui.spacing().button_padding.x * 2.0 + ui.spacing().item_spacing.x
}

impl App {
    pub(super) fn icon_mode(&self) -> bool {
        self.settings.icon_toolbar
    }

    /// 자동 풀기 exe 를 화면에서 고를 수 있는지 — 전문가 모드에서만 (설정에서 전문가 모드를 켜면 보임)
    pub(super) fn sfx_allowed(&self) -> bool {
        self.settings.mode == hamsooni_zip::settings::UiMode::Expert
    }

    fn one_file_selected(&self) -> bool {
        self.sel.len() == 1 && self.rows.iter().any(|r| !r.is_dir && self.sel.contains(&r.full_path))
    }

    fn files_selected(&self) -> bool {
        !self.sel.is_empty() && self.rows.iter().any(|r| !r.is_dir && self.sel.contains(&r.full_path))
    }

    pub(super) fn selected_files(&self) -> Vec<String> {
        self.rows.iter().filter(|r| !r.is_dir && self.sel.contains(&r.full_path)).map(|r| r.full_path.clone()).collect()
    }

    // 단추 상태라 화면을 그릴 때마다 불림: 싼 확장자 확인을 먼저 해서, 많이 골랐는데 음악이 없을 때 고른 목록을 줄마다 찾지 않게
    fn music_selected(&self) -> bool {
        !self.sel.is_empty() && self.rows.iter().any(|r| !r.is_dir && hamsooni_zip::openwith::is_music(&r.full_path) && self.sel.contains(&r.full_path))
    }

    pub(super) fn selected_music(&self) -> Vec<String> {
        self.rows.iter().filter(|r| !r.is_dir && hamsooni_zip::openwith::is_music(&r.full_path) && self.sel.contains(&r.full_path)).map(|r| r.full_path.clone()).collect()
    }

    /// 지금 누를 수 있는지 (예전 단추 조건 그대로)
    pub(super) fn act_enabled(&self, a: Act) -> bool {
        let busy = self.job.is_some();
        let has = self.listing.is_some();
        let can_mod = !busy && has && self.modify_block_reason().is_none();
        match a {
            Act::Open | Act::CompressFiles | Act::CompressFolder | Act::Repair | Act::ExtractMany => !busy,
            Act::Extract | Act::ExtractTo | Act::ExtractMerge | Act::Reload => !busy && has,
            Act::ExtractSel => !busy && has && !self.sel.is_empty() && self.local_dir.is_some(),
            Act::View => !busy && has && self.one_file_selected(),
            Act::OpenWith => !busy && has && self.files_selected(),
            Act::OpenMusic => !busy && has && self.music_selected(),
            Act::AddFiles | Act::AddFolder => can_mod,
            Act::Delete => can_mod && !self.sel.is_empty(),
            Act::Rename => can_mod && self.sel.len() == 1,
            Act::Renumber => can_mod && self.sel.len() >= 2,
            Act::SelectAll | Act::Search | Act::Preview | Act::Props | Act::CopyList => has,
            Act::Test | Act::Sha256 | Act::AvScan | Act::Compare | Act::Convert | Act::IndexOld | Act::Sfx => !busy && has,
            Act::Quit | Act::MyPc | Act::Dark | Act::ToolbarText | Act::ToolbarIcon | Act::Tidy | Act::TidyFind | Act::Settings | Act::Help | Act::About => true,
        }
    }

    /// 켜고 끄는 항목의 지금 상태 (그 밖에는 None)
    fn act_on(&self, a: Act, ctx: &egui::Context) -> Option<bool> {
        match a {
            Act::MyPc => Some(self.left_open.unwrap_or(ctx.content_rect().width() >= 820.0)),
            Act::Preview => Some(self.settings.preview_pane),
            Act::ToolbarText => Some(!self.settings.icon_toolbar),
            Act::ToolbarIcon => Some(self.settings.icon_toolbar),
            _ => None,
        }
    }

    /// 풍선 도움말: 이름(단축키) + 설명, 못 누를 때는 이유
    fn act_tip(&self, a: Act) -> String {
        let is_zip = self.listing.as_ref().is_some_and(|l| matches!(l.kind, hamsooni_zip::model::ArchiveKind::Zip));
        let mut s = name_with_key(a, self.dark);
        if let Some(d) = a.about(self.sel.is_empty(), is_zip) {
            s.push('\n');
            s.push_str(d);
        }
        if matches!(a, Act::AddFiles | Act::AddFolder | Act::Delete | Act::Rename | Act::Renumber) && self.listing.is_some() {
            if let Some(r) = self.modify_block_reason() {
                s.push('\n');
                s.push_str(&r);
            }
        }
        s
    }

    /// 실제로 하기 (예전 단추 안의 내용을 그대로 옮김)
    pub(super) fn do_act(&mut self, ctx: &egui::Context, a: Act) {
        if !self.act_enabled(a) {
            return;
        }
        diag::record("menu_act", &[("act", Field::Tag(act_key(a)))]);
        match a {
            Act::Open => {
                if let Some(f) = super::nativedlg::FileDialog::new().set_title(t!("압축 파일 열기")).add_filter(t!("모든 압축 파일"), ALL_EXTS).add_filter(t!("모든 파일"), &["*"]).pick_file() {
                    self.open_path(ctx, f);
                }
            }
            Act::CompressFiles => {
                if let Some(fs) = super::nativedlg::FileDialog::new().set_title(t!("압축할 파일 선택")).pick_files() {
                    self.compress_paths(ctx, fs);
                }
            }
            Act::CompressFolder => {
                if let Some(d) = super::nativedlg::FileDialog::new().set_title(t!("압축할 폴더 선택")).pick_folder() {
                    self.compress_paths(ctx, vec![d]);
                }
            }
            Act::Extract => self.extract_here(ctx, None),
            Act::ExtractTo => {
                if let Some(d) = super::nativedlg::FileDialog::new().set_title(t!("풀 위치 선택")).pick_folder() {
                    self.extract_here(ctx, Some(d));
                }
            }
            Act::ExtractMerge => {
                if let Some(d) = super::nativedlg::FileDialog::new().set_title(t!("합쳐 풀 폴더 선택")).pick_folder() {
                    self.next_merge = Some(Default::default());
                    self.extract_here(ctx, Some(d));
                }
            }
            Act::ExtractSel => {
                if let (Some(d), false) = (self.local_dir.clone(), self.sel.is_empty()) {
                    let paths: Vec<String> = self.sel.iter().cloned().collect();
                    self.extract_here_sel(ctx, Some(d), Some(paths));
                }
            }
            Act::View => {
                if let Some(p) = self.sel.iter().next().cloned() {
                    self.preview(ctx, p);
                }
            }
            Act::OpenWith => {
                let paths = self.selected_files();
                if !paths.is_empty() {
                    self.start_open_with(ctx, paths);
                }
            }
            Act::OpenMusic => {
                let paths = self.selected_music();
                if !paths.is_empty() {
                    self.start_open_music(ctx, paths);
                }
            }
            Act::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Act::ExtractMany => {
                if let Some(fs) = super::nativedlg::FileDialog::new().set_title(t!("한 폴더에 풀 압축 파일 고르기")).pick_files() {
                    self.extract_many_into_one(ctx, fs);
                }
            }
            Act::Props => self.props_open(),
            Act::CopyList => self.copy_list(ctx),
            Act::AddFiles => {
                if let Some(fs) = super::nativedlg::FileDialog::new().set_title(t!("압축 파일에 넣을 파일 선택")).pick_files() {
                    self.start_add(ctx, fs, self.cwd.clone());
                }
            }
            Act::AddFolder => {
                if let Some(d) = super::nativedlg::FileDialog::new().set_title(t!("압축 파일에 넣을 폴더 선택")).pick_folder() {
                    self.start_add(ctx, vec![d], self.cwd.clone());
                }
            }
            Act::Delete => self.confirm_del = Some(self.sel.iter().cloned().collect()),
            Act::Rename => self.rename_begin(),
            Act::Renumber => self.renumber_begin(),
            Act::SelectAll => self.sel = self.rows.iter().map(|r| r.full_path.clone()).collect(),
            Act::Search => self.focus_search = true,
            Act::MyPc => {
                let shown = self.act_on(Act::MyPc, ctx).unwrap_or(true);
                self.left_open = Some(!shown);
            }
            Act::Preview => self.toggle_pane(),
            Act::Dark => {
                self.dark = !self.dark;
                diag::record("theme", &[("mode", Field::Tag(if self.dark { "dark" } else { "light" }))]);
                self.settings.brightness = if self.dark { hamsooni_zip::settings::Brightness::Dark } else { hamsooni_zip::settings::Brightness::Light };
                self.save_settings();
                theme::apply(ctx, self.dark);
            }
            Act::Reload => {
                if let Some(l) = self.listing.clone() {
                    self.open_path_with(ctx, l.path.clone(), self.session_pw.clone().or(l.password.clone()));
                }
            }
            Act::ToolbarText | Act::ToolbarIcon => {
                self.settings.icon_toolbar = a == Act::ToolbarIcon;
                self.save_settings();
            }
            Act::Test => self.test_archive(ctx),
            Act::Sha256 => {
                if let Some(l) = &self.listing {
                    let parts = l.parts.paths.clone();
                    self.start(ctx, "hash", t!("SHA-256 계산하는 중…"), None, move |ctl, _| Done::Hashed(hamsooni_zip::verify::sha256_parts(&parts, &ctl)));
                }
            }
            Act::AvScan => self.start_avscan(ctx),
            Act::Compare => {
                if let Some(l) = self.listing.clone() {
                    if let Some(other) = super::nativedlg::FileDialog::new().set_title(t!("비교할 다른 압축 파일 고르기")).set_directory(l.path.parent().unwrap_or(Path::new("."))).pick_file() {
                        self.open_compare(l.path.clone(), other);
                    }
                }
            }
            Act::Convert => self.open_convert(false),
            Act::IndexOld => self.open_indexold_from_listing(),
            Act::Sfx if !self.sfx_allowed() => {}
            Act::Sfx => {
                if let Some(l) = self.listing.clone() {
                    let is_zip = matches!(l.kind, hamsooni_zip::model::ArchiveKind::Zip);
                    if is_zip && l.parts.paths.len() == 1 && hamsooni_zip::sfx::find_payload(&l.path).is_none() {
                        self.sfx_from_open(ctx);
                    } else {
                        self.open_convert(true);
                    }
                }
            }
            Act::Repair => {
                let mut d = super::nativedlg::FileDialog::new().set_title(t!("고칠 ZIP 파일 선택")).add_filter("ZIP", &["zip", "z01", "001"]).add_filter(t!("모든 파일"), &["*"]);
                if let Some(dir) = self.last_open.as_ref().and_then(|p| p.parent()) {
                    d = d.set_directory(dir);
                }
                if let Some(f) = d.pick_file() {
                    self.start_repair(ctx, f);
                }
            }
            Act::Tidy => self.open_tidy(),
            Act::TidyFind => self.open_tidy_find(),
            Act::Settings => self.settings_open = true,
            Act::Help => self.open_help(None),
            Act::About => {
                self.about_open = true;
                self.desk_refresh();
                diag::record("about_open", &[]);
            }
        }
    }

    /// 메뉴 안 한 줄. 누르면 Some(a)
    fn menu_item(&self, ui: &mut egui::Ui, ctx: &egui::Context, a: Act) -> Option<Act> {
        let en = self.act_enabled(a);
        let label = a.label(self.dark);
        let mut b = match self.act_on(a, ctx) {
            Some(on) => egui::Button::selectable(on, label),
            None => egui::Button::new(label),
        };
        if let Some(k) = a.shortcut() {
            b = b.shortcut_text(k);
        }
        let r = crate::widgets::add_enabled(ui, en, b);
        let r = widgets::named(r, &plain_name(label));
        let tip = a.about(self.sel.is_empty(), self.listing.as_ref().is_some_and(|l| matches!(l.kind, hamsooni_zip::model::ArchiveKind::Zip)));
        if let Some(t) = tip {
            menu_tip(&r, t);
        }
        r.clicked().then_some(a)
    }

    /// 도구 막대 「풀기」 메뉴: 이 폴더에 풀기 · 다른 위치에 풀기… · 합쳐 풀기… · 선택 항목 풀기
    fn extract_menu(&self, ui: &mut egui::Ui, ctx: &egui::Context) -> Option<Act> {
        ui.set_min_width(200.0);
        let mut out = None;
        let here = t!("이 폴더에 풀기");
        let mut b = egui::Button::new(here);
        if let Some(k) = Act::Extract.shortcut() {
            b = b.shortcut_text(k);
        }
        let r = widgets::named(crate::widgets::add_enabled(ui, self.act_enabled(Act::Extract), b), here);
        if let Some(t) = Act::Extract.about(self.sel.is_empty(), false) {
            menu_tip(&r, t);
        }
        if r.clicked() {
            out = Some(Act::Extract);
        }
        if let Some(x) = self.menu_items(ui, ctx, &[Some(Act::ExtractTo), Some(Act::ExtractMerge), Some(Act::ExtractSel)]) {
            out = Some(x);
        }
        out
    }

    fn menu_items(&self, ui: &mut egui::Ui, ctx: &egui::Context, acts: &[Option<Act>]) -> Option<Act> {
        let mut out = None;
        let mut need_sep = false;
        let mut any = false;
        for a in acts {
            match a {
                Some(a) => {
                    if need_sep && any {
                        ui.separator();
                    }
                    need_sep = false;
                    any = true;
                    if let Some(x) = self.menu_item(ui, ctx, *a) {
                        out = Some(x);
                    }
                }
                None => {
                    if any {
                        need_sep = true;
                    }
                }
            }
        }
        out
    }

    /// 메뉴 하나의 내용
    fn menu_body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, i: usize) -> Option<Act> {
        ui.set_min_width(200.0);
        match i {
            0 => self.menu_items(ui, ctx, &[Some(Act::Open), None, Some(Act::CompressFiles), Some(Act::CompressFolder), None, Some(Act::Extract), Some(Act::ExtractTo), Some(Act::ExtractMerge), Some(Act::ExtractSel), Some(Act::ExtractMany), Some(Act::View), Some(Act::OpenWith), Some(Act::OpenMusic), None, Some(Act::Quit)]),
            1 => self.menu_items(ui, ctx, &[Some(Act::AddFiles), Some(Act::AddFolder), Some(Act::Delete), Some(Act::Rename), Some(Act::Renumber), None, Some(Act::SelectAll), Some(Act::Search), None, Some(Act::CopyList), Some(Act::Props)]),
            2 => {
                let mut out = self.menu_items(ui, ctx, &[Some(Act::MyPc), Some(Act::Preview), Some(Act::Reload), None]);
                ui.label(RichText::new(t!("도구 막대")).color(Palette::of(self.dark).subtext));
                if let Some(a) = self.menu_items(ui, ctx, &[Some(Act::ToolbarText), Some(Act::ToolbarIcon), None, Some(Act::Dark)]) {
                    out = Some(a);
                }
                self.names_submenu(ui, ctx);
                ui.separator();
                self.mode_menu(ui, &Palette::of(self.dark));
                out
            }
            // 자동 풀기 exe 는 전문가 모드에서만 (일반·쉬운 모드 메뉴에서 뺌, 코드·CLI 는 그대로)
            3 => {
                let mut items: Vec<Option<Act>> = vec![Some(Act::Test), Some(Act::Sha256), Some(Act::AvScan), None, Some(Act::Compare), Some(Act::Convert), Some(Act::IndexOld), Some(Act::Sfx), Some(Act::Repair), None, Some(Act::Tidy), Some(Act::TidyFind), None, Some(Act::Settings)];
                if !self.sfx_allowed() {
                    items.retain(|a| *a != Some(Act::Sfx));
                }
                self.menu_items(ui, ctx, &items)
            }
            _ => self.menu_items(ui, ctx, &[Some(Act::Help), Some(Act::About)]),
        }
    }

    /// 보기 ▸ 이름 글자 (ZIP·TAR 파일 이름이 깨져 보일 때 고르는 글자 — 예전 도구 둘째 줄의 고르기 칸)
    fn names_submenu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let en = self.job.is_none() && self.listing.as_ref().is_some_and(|l| matches!(l.kind, hamsooni_zip::model::ArchiveKind::Zip | hamsooni_zip::model::ArchiveKind::Tar(_)));
        let used = self.listing.as_ref().map_or(hamsooni_zip::zipname::system_default(), |l| l.names_used);
        let show = move |n: hamsooni_zip::zipname::NameEncoding| if n == hamsooni_zip::zipname::NameEncoding::Auto { hamsooni_zip::zipname::NameEncoding::auto_label(used) } else { hamsooni_zip::i18n::tr(n.label()).to_string() };
        let old = self.zip_names;
        // 하위 메뉴 단추는 늘 열 수 있게 둔다. 압축 파일을 열지 않았거나 작업 중이면 안의 고르기만 막는다.
        ui.menu_button(t!("이름 글자"), |ui| menu_scroll(ui, "hz-names-scroll", |ui| {
            for n in hamsooni_zip::zipname::NameEncoding::ALL {
                ui.add_enabled_ui(en, |ui| {
                    ui.selectable_value(&mut self.zip_names, n, show(n));
                });
            }
            ui.menu_button(t!("다른 나라 글자"), |ui| menu_scroll(ui, "hz-names-more-scroll", |ui| {
                ui.add_enabled_ui(en, |ui| {
                    for n in hamsooni_zip::zipname::NameEncoding::MORE {
                        ui.selectable_value(&mut self.zip_names, n, show(n));
                    }
                });
            }));
        }))
            .response
            .on_hover_text(t!("파일 이름이 깨져 보이면 그 압축 파일을 만든 나라의 글자를 골라 보세요"));
        fix_submenu_background(ctx);
        if old != self.zip_names {
            if let Some(l) = &self.listing {
                self.open_path_with(ctx, l.path.clone(), self.session_pw.clone().or(l.password.clone()));
            }
        }
    }

    fn menu_titles() -> [&'static str; 5] {
        [t!("파일(F)"), t!("편집(E)"), t!("보기(V)"), t!("도구(T)"), t!("도움말(H)")]
    }

    /// Alt+F/E/V/T/H, F10 으로 메뉴 열기, 열린 메뉴에서 ←→ 로 옆 메뉴
    fn menu_keys(&mut self, ctx: &egui::Context) {
        if widgets::any_window_open(ctx) {
            return;
        }
        let open_now = (0..5).find(|&i| Popup::is_id_open(ctx, menu_id(i)));
        for (i, k) in MENU_KEYS.iter().enumerate() {
            if ctx.input_mut(|inp| inp.consume_key(Modifiers::ALT, *k)) {
                Popup::open_id(ctx, menu_id(i));
                return;
            }
        }
        if open_now.is_none() && ctx.input_mut(|inp| inp.consume_key(Modifiers::NONE, Key::F10)) {
            Popup::open_id(ctx, menu_id(0));
            return;
        }
        if let Some(i) = open_now {
            if ctx.input_mut(|inp| inp.consume_key(Modifiers::NONE, Key::ArrowRight)) {
                Popup::open_id(ctx, menu_id((i + 1) % 5));
            } else if ctx.input_mut(|inp| inp.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
                Popup::open_id(ctx, menu_id((i + 4) % 5));
            } else if ctx.input_mut(|inp| inp.consume_key(Modifiers::NONE, Key::F10)) {
                Popup::close_id(ctx, menu_id(i));
            }
        }
    }

    /// 위쪽 전체: 메뉴 줄 + 도구 막대 한 줄
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        self.menu_keys(ctx);
        let locked = widgets::any_window_open(ctx);
        let mut act: Option<Act> = None;
        egui::Panel::top("menubar").frame(egui::Frame::new().fill(p.card).inner_margin(Margin { left: 8, right: 8, top: 3, bottom: 1 })).show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                self.notice_badge_icon(ui, p);
                ui.add_space(2.0);
                for (i, title) in Self::menu_titles().into_iter().enumerate() {
                    if locked {
                        let r = ui.add(egui::Button::new(title).frame_when_inactive(false).sense(egui::Sense::hover()));
                        let _ = widgets::named(r, &plain_name(title));
                        continue;
                    }
                    let r = ui.add(egui::Button::new(title).frame_when_inactive(false).selected(Popup::is_id_open(ctx, menu_id(i))));
                    let r = widgets::named(r, &plain_name(title));
                    // (F) 를 붙이는 언어(한·중·일)가 아니면 단축키를 마우스 올렸을 때 알려 줌. 키는 모든 언어에서 Alt+F/E/V/T/H
                    let r = if title.contains('(') { r } else { r.on_hover_text(format!("Alt+{}", MENU_KEYS[i].name())) };
                    // 다른 메뉴가 열려 있으면 올리기만 해도 옮겨 감 (윈도우 메뉴처럼)
                    let other_open = (0..5).any(|j| j != i && Popup::is_id_open(ctx, menu_id(j)));
                    if other_open && r.hovered() {
                        Popup::open_id(ctx, menu_id(i));
                    }
                    let inner = Popup::menu(&r).id(menu_id(i)).show(|ui| menu_scroll(ui, "hz-menu-scroll", |ui| self.menu_body(ui, ctx, i)));
                    if let Some(a) = inner.and_then(|x| x.inner) {
                        act = Some(a);
                    }
                }
            });
        });
        // 쉬운 모드는 도구 막대 없이 메뉴 줄만 (가운데 큰 단추로)
        if !self.easy_on() { egui::Panel::top("toolbar").frame(egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).inner_margin(Margin::symmetric(10, 6))).show(ui, |ui| {
            if let Some(a) = self.toolbar_row(ui, ctx, p) {
                if !locked {
                    act = Some(a);
                }
            }
        }); }
        if let Some(a) = act {
            if !locked {
                self.do_act(ctx, a);
            }
        }
    }

    /// 도구 막대 항목 하나의 폭 (재기만 함)
    fn tb_width(&self, ui: &egui::Ui, it: Tb) -> f32 {
        let gap = ui.spacing().item_spacing.x;
        if self.icon_mode() {
            return match it {
                Tb::Compress => ICON_BTN + 10.0 + gap,
                Tb::Extract => ICON_BTN + 10.0 + gap,
                _ => ICON_BTN + gap,
            };
        }
        match it {
            Tb::Compress => text_btn_w(ui, &format!("📦 {} ⏷", t!("압축하기"))),
            Tb::Extract => text_btn_w(ui, &format!("{} ⏷", it.act().label(self.dark))),
            _ => text_btn_w(ui, it.act().label(self.dark)),
        }
    }

    fn toolbar_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) -> Option<Act> {
        let mut act = None;
        let has = self.listing.is_some();
        let items: Vec<Tb> = Tb::ALL.into_iter().filter(|t| has || !t.needs_listing()).collect();
        let widths: Vec<f32> = items.iter().map(|&t| self.tb_width(ui, t)).collect();
        let ranks: Vec<u8> = items.iter().map(|t| t.rank()).collect();
        let gap = ui.spacing().item_spacing.x;
        let check_w = text_btn_w(ui, t!("내용도 찾기")) + widgets::ON_OFF_TRACK_W + 8.0;
        let hint = t!("🔍 이름 검색");
        let hint_w = ui.fonts_mut(|f| f.layout_no_wrap(hint.to_string(), egui::TextStyle::Body.resolve(ui.style()), egui::Color32::WHITE).size().x) + 20.0;
        let search_min = if has { hint_w.max(110.0) + gap + check_w + gap } else { 0.0 };
        let more_w = ICON_BTN + gap;
        let avail = ui.available_width() - search_min - 2.0;
        let show = fit_row(&widths, &ranks, avail, more_w);
        let hidden: Vec<Tb> = items.iter().zip(&show).filter(|(_, s)| !**s).map(|(t, _)| *t).collect();
        ui.horizontal(|ui| {
            let left: Vec<Tb> = items.iter().zip(&show).filter(|(t, s)| **s && !matches!(t, Tb::Settings | Tb::Help)).map(|(t, _)| *t).collect();
            for it in left {
                if let Some(a) = self.tb_item(ui, ctx, p, it) {
                    act = Some(a);
                }
            }
            let right: Vec<Tb> = items.iter().zip(&show).filter(|(t, s)| **s && matches!(t, Tb::Settings | Tb::Help)).map(|(t, _)| *t).collect();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !hidden.is_empty() {
                    let name = t!("더 보기");
                    let r = if self.icon_mode() { icon_button(ui, Icon::More, name, true, false, false, false) } else { widgets::named(ui.button("»"), name).on_hover_text(name) };
                    let r = r.on_hover_text(name);
                    Popup::menu(&r).id(Id::new("hz-tb-more")).show(|ui| menu_scroll(ui, "hz-tb-more-scroll", |ui| {
                        ui.set_min_width(200.0);
                        for it in &hidden {
                            let acts: Vec<Option<Act>> = match it {
                                Tb::Compress => vec![Some(Act::CompressFiles), Some(Act::CompressFolder)],
                                Tb::Extract => {
                                    if let Some(a) = self.extract_menu(ui, ctx) {
                                        act = Some(a);
                                    }
                                    continue;
                                }
                                Tb::AddFiles => vec![Some(Act::AddFiles), Some(Act::AddFolder)],
                                t => vec![Some(t.act())],
                            };
                            if let Some(a) = self.menu_items(ui, ctx, &acts) {
                                act = Some(a);
                            }
                        }
                    }));
                }
                for it in right.into_iter().rev() {
                    if let Some(a) = self.tb_item(ui, ctx, p, it) {
                        act = Some(a);
                    }
                }
                if has {
                    let room = (ui.available_width() - gap * 2.0 - check_w).max(110.0);
                    let w = hint_w.max(110.0).min(room);
                    let id = Id::new("hz-search");
                    // 찾기 칸: 입력기(IME) 글자는 egui TextEdit 가 그대로 받음. 너비는 안내 글이 들어가게
                    let r = ui.add(egui::TextEdit::singleline(&mut self.query).id(id).hint_text(hint).desired_width(w));
                    let r = widgets::named_input(r, &plain_name(t!("🔍 이름 검색")));
                    if std::mem::take(&mut self.focus_search) {
                        r.request_focus();
                    }
                    if r.changed() {
                        if self.query.chars().count() == 1 {
                            diag::record("search_start", &[]);
                        }
                        self.rows_dirty = true;
                        self.table_gen += 1;
                        self.sync_content_search(ctx);
                    }
                    let was = self.content_search;
                    let tip = t!("이름뿐 아니라 문서 안의 글에서도 찾아요. 암호가 걸린 문서와 너무 큰 문서는 건너뛰어요.");
                    ui.label(t!("내용도 찾기"));
                    let c = widgets::on_off_switch_ex(ui, &mut self.content_search, t!("내용도 찾기"), false).on_hover_text(tip);
                    let _ = widgets::named(c, t!("내용도 찾기"));
                    if self.content_search != was {
                        self.rows_dirty = true;
                        self.table_gen += 1;
                        self.sync_content_search(ctx);
                    }
                }
            });
        });
        act
    }

    /// 도구 막대 단추 하나 (글자/아이콘). 눌린 일을 돌려줌
    fn tb_item(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, _p: &Palette, it: Tb) -> Option<Act> {
        let icon = self.icon_mode();
        let a = it.act();
        let en = self.act_enabled(a);
        let tip = self.act_tip(a);
        let name = plain_name(a.label(self.dark));
        let on = self.act_on(a, ctx);
        let mut out = None;
        match it {
            Tb::Compress => {
                let en = self.act_enabled(Act::CompressFiles);
                let label = t!("압축하기");
                let r = if icon { icon_button(ui, Icon::Compress, label, en, false, false, true) } else { widgets::named(crate::widgets::add_enabled(ui, en, egui::Button::new(format!("📦 {label} ⏷"))), label) };
                // 글자 모드에서는 단추에 이미 「압축하기」가 있으므로 같은 말을 풍선으로 되풀이하지 않음
                let r = if icon { r.on_hover_text(label).on_disabled_hover_text(label) } else { r };
                Popup::menu(&r).id(Id::new("hz-tb-compress")).show(|ui| menu_scroll(ui, "hz-tb-compress-scroll", |ui| {
                    ui.set_min_width(180.0);
                    if let Some(x) = self.menu_items(ui, ctx, &[Some(Act::CompressFiles), Some(Act::CompressFolder)]) {
                        out = Some(x);
                    }
                }));
            }
            Tb::Extract => {
                // 누르면 풀기 방법 메뉴 (바로 풀지 않음). 첫 줄이 이 폴더에 풀기
                let r = if icon { icon_button(ui, Icon::Extract, &name, en, false, true, true) } else { widgets::named(crate::widgets::add_enabled(ui, en, widgets::primary_button(format!("{} ⏷", a.label(self.dark)))), &name) };
                if self.ui_tip == Some(it) {
                    r.show_tooltip_text(&tip);
                }
                let r = r.on_hover_text(&tip).on_disabled_hover_text(&tip);
                Popup::menu(&r).id(Id::new("hz-tb-extract")).show(|ui| menu_scroll(ui, "hz-tb-extract-scroll", |ui| {
                    if let Some(x) = self.extract_menu(ui, ctx) {
                        out = Some(x);
                    }
                }));
            }
            _ => {
                let r = if icon {
                    icon_button(ui, it.icon(), &name, en, on.unwrap_or(false), false, false)
                } else if let Some(on) = on {
                    widgets::named(crate::widgets::add_enabled(ui, en, egui::Button::selectable(on, a.label(self.dark))), &name)
                } else {
                    widgets::named(crate::widgets::add_enabled(ui, en, egui::Button::new(a.label(self.dark))), &name)
                };
                if self.ui_tip == Some(it) {
                    r.show_tooltip_text(&tip);
                }
                if r.on_hover_text(&tip).on_disabled_hover_text(&tip).clicked() {
                    out = Some(a);
                }
            }
        }
        out
    }
}

/// 진단 기록용 짧은 이름 (화면 글자 아님)
fn act_key(a: Act) -> &'static str {
    match a {
        Act::Open => "open",
        Act::CompressFiles => "compress_files",
        Act::CompressFolder => "compress_folder",
        Act::Extract => "extract",
        Act::ExtractTo => "extract_to",
        Act::ExtractMerge => "extract_merge",
        Act::ExtractSel => "extract_sel",
        Act::ExtractMany => "extract_many",
        Act::Props => "props",
        Act::CopyList => "copy_list",
        Act::View => "view",
        Act::OpenWith => "open_with",
        Act::OpenMusic => "open_music",
        Act::Quit => "quit",
        Act::AddFiles => "add_files",
        Act::AddFolder => "add_folder",
        Act::Delete => "delete",
        Act::Rename => "rename",
        Act::Renumber => "renumber",
        Act::SelectAll => "select_all",
        Act::Search => "search",
        Act::MyPc => "my_pc",
        Act::Preview => "preview",
        Act::Dark => "dark",
        Act::Reload => "reload",
        Act::ToolbarText => "toolbar_text",
        Act::ToolbarIcon => "toolbar_icon",
        Act::Test => "test",
        Act::Sha256 => "sha256",
        Act::AvScan => "avscan",
        Act::Compare => "compare",
        Act::Convert => "convert",
        Act::IndexOld => "index_old",
        Act::Sfx => "sfx",
        Act::Repair => "repair",
        Act::Tidy => "tidy",
        Act::TidyFind => "tidy_find",
        Act::Settings => "settings",
        Act::Help => "help",
        Act::About => "about",
    }
}

/// 고르기 화면용 작은 미리 보기 (글자 모드 / 아이콘 모드)
fn style_preview(ui: &mut egui::Ui, icon: bool) {
    let p = Palette::of(ui.visuals().dark_mode);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(170.0, 210.0), 30.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), p.card);
    painter.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let mut x = rect.min.x + 6.0;
    let cy = rect.center().y;
    if icon {
        for (ic, primary) in [(Icon::Open, false), (Icon::Compress, false), (Icon::Extract, true), (Icon::Add, false), (Icon::Test, false), (Icon::Gear, false)] {
            let b = Rect::from_min_size(pos2(x, cy - 11.0), vec2(22.0, 22.0));
            if primary {
                painter.rect_filled(b, CornerRadius::same(5), p.accent);
            }
            let (c, a) = if primary { (p.on_accent(), p.on_accent()) } else { (p.text, p.accent) };
            paint_icon(painter, b.shrink(3.0), ic, c, a);
            x += 27.0;
        }
    } else {
        let font = egui::FontId::proportional(11.0);
        for (a, primary) in [(Act::Open, false), (Act::Extract, true), (Act::AddFiles, false)] {
            let text = plain_name(a.label(false));
            let g = painter.layout_no_wrap(text, font.clone(), if primary { p.on_accent() } else { p.text });
            let w = g.size().x + 12.0;
            if x + w > rect.max.x - 4.0 {
                break;
            }
            let b = Rect::from_min_size(pos2(x, cy - 10.0), vec2(w, 20.0));
            painter.rect_filled(b, CornerRadius::same(5), if primary { p.accent } else { p.button });
            painter.galley(pos2(b.min.x + 6.0, cy - g.size().y / 2.0), g, p.text);
            x += w + 5.0;
        }
    }
}

impl App {
    /// 첫 실행(테마·말투 단계)과 설정에서 같이 쓰는 「도구 막대 모양」 고르기. 바로 적용
    pub(super) fn toolbar_style_picker(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.label(RichText::new(t!("도구 막대 모양")).strong());
        // 카드 폭을 남은 폭에 맞춘다. 222점 고정이면 두 카드(+여백)가 설정 창 안쪽 폭보다 넓어져
        // 창이 제목 줄보다 넓게 그려졌다(좁은 창·긴 언어에서 제목 줄 오른쪽이 잘려 보임). 틀(Frame)은 미리 크기를 몰라 줄바꿈도 안 됨.
        let gap = ui.spacing().item_spacing.x;
        let card_w = ((ui.available_width() - gap) / 2.0 - 16.0 - 4.0).clamp(172.0, 222.0);
        ui.horizontal_wrapped(|ui| {
            for (icon, name, desc) in [(false, t!("글자 모드"), t!("단추에 이름을 글자로 써서 보여 줘요")), (true, t!("아이콘 모드"), t!("작은 그림 단추만 보여 줘요. 마우스를 올리면 이름이 떠요"))] {
                let on = self.settings.icon_toolbar == icon;
                let fr = egui::Frame::new().fill(if on { p.accent_soft } else { p.bg }).stroke(Stroke::new(if on { 1.5 } else { 1.0 }, if on { p.accent } else { p.border })).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(8));
                let r = fr
                    .show(ui, |ui| {
                        ui.set_width(card_w);
                        ui.vertical(|ui| {
                            let rr = ui.radio(on, name).on_hover_text(desc);
                            style_preview(ui, icon);
                            rr.clicked()
                        })
                        .inner
                    });
                let card = ui.interact(r.response.rect, Id::new(("hz-tb-style", icon)), Sense::click()).on_hover_text(desc);
                if (r.inner || card.clicked()) && self.settings.icon_toolbar != icon {
                    self.settings.icon_toolbar = icon;
                    diag::record("toolbar_style", &[("mode", Field::Tag(if icon { "icon" } else { "text" }))]);
                }
            }
        });
        if self.first_run.is_some() {
            ui.add(egui::Label::new(RichText::new(t!("설정에서 언제든 바꿀 수 있어요")).small().color(p.subtext)).wrap());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_all_when_room() {
        assert_eq!(fit_row(&[10.0, 20.0, 30.0], &[0, 1, 2], 60.0, 5.0), vec![true, true, true]);
    }

    #[test]
    fn fit_hides_highest_rank_first() {
        // 60 이 안 들어감 → » 5 를 더하고 순위 큰 것(2번)부터 숨김
        assert_eq!(fit_row(&[10.0, 20.0, 30.0], &[0, 1, 2], 50.0, 5.0), vec![true, true, false]);
        assert_eq!(fit_row(&[10.0, 20.0, 30.0], &[2, 1, 0], 40.0, 5.0), vec![false, false, true]);
        // 아무리 좁아도 끝남 (모두 숨김)
        assert_eq!(fit_row(&[10.0, 20.0], &[0, 0], 1.0, 5.0), vec![false, false]);
    }

    #[test]
    fn fit_never_exceeds_width() {
        let ws = [40.0, 70.0, 90.0, 55.0, 60.0, 33.0, 80.0];
        let rk = [0, 0, 0, 3, 5, 4, 9];
        for avail in (0..500).step_by(7) {
            let s = fit_row(&ws, &rk, avail as f32, 30.0);
            let used: f32 = ws.iter().zip(&s).filter(|(_, v)| **v).map(|(w, _)| *w).sum::<f32>() + if s.iter().all(|v| *v) { 0.0 } else { 30.0 };
            assert!(s.iter().all(|v| !v) || used <= avail as f32, "avail {avail}: {used}");
        }
    }

    #[test]
    fn plain_names() {
        assert_eq!(plain_name("📂 열기"), "열기");
        assert_eq!(plain_name("다른 위치에 풀기…"), "다른 위치에 풀기");
        assert_eq!(plain_name("SHA-256"), "SHA-256");
        assert_eq!(plain_name("? 도움말"), "도움말");
        assert_eq!(plain_name("Open"), "Open");
    }

    #[test]
    fn every_act_has_label_and_key() {
        let mut keys = std::collections::HashSet::new();
        for a in Act::ALL {
            assert!(!a.label(false).is_empty());
            assert!(keys.insert(act_key(a)), "{a:?}");
        }
        assert_eq!(keys.len(), Act::ALL.len());
    }
}
