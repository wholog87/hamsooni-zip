//! 진행 막대 안의 「쳇바퀴 도는 햄스터」 (egui 붓으로 직접 그림, 그림 파일 없음).
//! 기본 아이콘의 햄스터처럼 한 가지 색 실루엣. 바퀴는 막대 높이 안에만 그린다.
//! 작업 중에만 그려지고, 다시 그리기는 진행 막대 쪽에서 초당 30번만 요청한다 (작업이 없으면 0).
use eframe::egui::{self, vec2, Color32, Pos2, Stroke};

use crate::theme::Palette;

/// 로고 햄스터의 크림색
const CREAM: Color32 = Color32::from_rgb(255, 248, 240);

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// 바퀴 판(강조색) 위에서 잘 보이는 실루엣 색: 어두운 강조색엔 크림, 밝은 강조색엔 짙은 바탕색
pub fn ink(p: &Palette) -> Color32 {
    if luminance(p.accent) > 0.42 {
        if p.dark { p.bg } else { p.text }
    } else {
        CREAM
    }
}

/// `center` 를 중심으로 반지름 `r` 인 쳇바퀴와 햄스터. `t` 는 초 단위 시간.
pub fn paint(painter: &egui::Painter, center: Pos2, r: f32, t: f64, p: &Palette) {
    let t = fixed_t().unwrap_or(t) as f32;
    let ink = ink(p);
    // 바깥 테두리(강조색 얇은 선) 몫을 빼고 그린다: 크림 테가 흰 바탕에 묻혀 위·아래가 납작해 보이던 것 방지.
    // 테두리 바깥 끝(+반 픽셀 번짐)까지 막대 높이 안.
    let outer = r - 0.5;
    let o = (r * 0.07).max(1.0);
    let r = outer - o;
    // 바퀴 판(강조색) + 도는 살 4개
    painter.circle_filled(center, r, p.accent);
    let spoke = Stroke::new((r * 0.1).max(0.8), ink.gamma_multiply(0.45));
    let rot = t * 4.5; // 50% 빠르게 (30fps 에서 프레임당 0.15 rad)
    for i in 0..4 {
        let a = rot + i as f32 * std::f32::consts::FRAC_PI_2;
        let d = vec2(a.cos(), a.sin());
        painter.line_segment([center - d * (r * 0.85), center + d * (r * 0.85)], spoke);
    }
    // 햄스터 실루엣 (오른쪽을 보고 달림), 모두 한 색. 발은 몸 위에 그려 또렷하게.
    let ph = t * 18.0; // 달리기 박자 50% 빠르게: 30fps 에서 한 걸음 ≈ 10.5 프레임 (깜빡임 없이 읽힘)
    for b in hamster(ph) {
        let c = center + b.c * r;
        let eye = b.part == Part::Eye;
        let col = if eye { p.accent } else { ink };
        if eye && r < 6.0 {
            continue;
        }
        painter.add(egui::Shape::ellipse_filled(c, b.rad * r, col));
    }
    // 테 (선 굵기까지 막대 높이 안에 들어가게)
    let w = (r * 0.12).max(1.0);
    painter.circle_stroke(center, r - w * 0.5, Stroke::new(w, ink));
    painter.circle_stroke(center, outer - o * 0.5, Stroke::new(o, p.accent));
}

/// 햄스터를 이루는 둥근 조각 하나 (바퀴 반지름 = 1 기준, 중심에서의 위치)
#[derive(Clone, Copy, Debug)]
pub struct Blob {
    pub c: egui::Vec2,
    pub rad: egui::Vec2,
    pub part: Part,
}

/// 햄스터 조각 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Tail,
    Body,
    Head,
    Ear,
    Paw,
    Eye,
}

/// 햄스터 전체가 들어가야 하는 원 (바퀴 테 안쪽 0.88 보다 조금 작게 — 테와 사이가 뜨게)
#[cfg_attr(not(test), allow(dead_code))]
pub const INNER_LIMIT: f32 = 0.8;
/// 햄스터 크기·높이: 그린 모양을 이만큼 줄이고 위로 올린다
const SCALE: f32 = 0.94;
const RAISE: f32 = 0.02;

/// 달리기 박자 `ph`(라디안)에서의 햄스터 조각들 (그리는 순서: 꼬리·몸·머리·귀·발·눈)
pub fn hamster(ph: f32) -> Vec<Blob> {
    use std::f32::consts::PI;
    let s = ph.sin();
    // 발이 땅을 칠 때 몸이 살짝 납작해졌다가 늘어남, 그 사이 살짝 떠오름
    let squash = 0.06 * (2.0 * ph).cos();
    let lift = 0.035 * (1.0 - (2.0 * ph).cos());
    let mut v: Vec<Blob> = Vec::with_capacity(10);
    let mut add = |x: f32, y: f32, rx: f32, ry: f32, part: Part| {
        v.push(Blob { c: vec2(x * SCALE, (y - RAISE) * SCALE), rad: vec2(rx * SCALE, ry * SCALE), part });
    };
    let (bx, by, brx, bry) = (-0.05, 0.36 - lift, 0.5 * (1.0 + squash), 0.33 * (1.0 - squash));
    add(-0.56, 0.3 - lift, 0.07, 0.07, Part::Tail);
    add(bx, by, brx, bry, Part::Body);
    add(0.3, 0.17 + 0.02 * s - lift, 0.28, 0.28, Part::Head);
    add(0.06, -0.07 + 0.02 * s - lift, 0.09, 0.09, Part::Ear); // 뒤 귀
    add(0.19, -0.09 + 0.02 * s - lift, 0.11, 0.11, Part::Ear); // 앞 귀
    // 발 4개: 배 아래 가장자리에 붙은 짧고 둥근 발. 앞뒤로 조금 흔들리고, 들 때는 배 쪽으로 살짝 올라감
    // (발 중심이 늘 몸 타원 안이라 몸과 떨어져 보이는 순간이 없음)
    for (x0, k) in [(-0.36_f32, 0.0_f32), (-0.22, 1.0), (0.06, 1.0), (0.2, 0.0)] {
        let a = ph + k * PI;
        let x = x0 + 0.05 * a.sin();
        let edge = by + bry * (1.0 - ((x - bx) / brx).powi(2)).max(0.0).sqrt();
        add(x, edge - 0.015 - 0.035 * a.cos().max(0.0), 0.1, 0.075, Part::Paw);
    }
    add(0.4, 0.12 + 0.02 * s - lift, 0.055, 0.055, Part::Eye); // 눈 (판 색)
    v
}

/// 화면 확인용: HZ_UI_WHEEL_T=초 로 시간을 고정 (평소엔 None)
fn fixed_t() -> Option<f64> {
    static T: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var("HZ_UI_WHEEL_T").ok()?.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 달리기 한 바퀴 내내 몸·발·귀·꼬리 어느 조각도 바퀴 안쪽 원(테와 사이 띄움)을 벗어나지 않는다
    #[test]
    fn hamster_stays_inside_wheel_whole_cycle() {
        let mut worst = 0.0f32;
        for i in 0..=720 {
            let ph = i as f32 / 720.0 * std::f32::consts::TAU;
            for b in hamster(ph) {
                // 타원 위의 점들 중 중심에서 가장 먼 거리
                for k in 0..64 {
                    let a = k as f32 / 64.0 * std::f32::consts::TAU;
                    let p = b.c + vec2(b.rad.x * a.cos(), b.rad.y * a.sin());
                    worst = worst.max(p.length());
                }
            }
        }
        eprintln!("hamster worst extent = {worst:.3}");
        assert!(worst <= INNER_LIMIT, "햄스터가 바퀴 밖으로 나감: {worst}");
        // 테 안쪽 가장자리(반지름의 0.88)와 최소 0.08 띄움
        assert!(0.88 - worst >= 0.08 - 1e-4, "테와 사이가 너무 좁음: {worst}");
    }

    /// 발은 어느 박자에서도 몸에 붙어 있다: 발 타원과 몸 타원이 겹치고(발 중심이 몸 안), 몸과 사이가 뜨지 않는다
    #[test]
    fn paws_always_attached_to_body() {
        let inside = |b: &Blob, p: egui::Vec2| {
            let d = p - b.c;
            (d.x / b.rad.x).powi(2) + (d.y / b.rad.y).powi(2)
        };
        let mut worst = 0.0f32;
        for i in 0..=720 {
            let ph = i as f32 / 720.0 * std::f32::consts::TAU;
            let v = hamster(ph);
            let body = v.iter().find(|b| b.part == Part::Body).unwrap();
            let paws: Vec<&Blob> = v.iter().filter(|b| b.part == Part::Paw).collect();
            assert_eq!(paws.len(), 4);
            for p in paws {
                let e = inside(body, p.c);
                worst = worst.max(e);
                assert!(e < 1.0, "박자 {ph:.2} 에서 발이 몸에서 떨어짐 (몸 타원식 {e:.3})");
                // 발 위쪽 절반은 몸 속에 묻힘 → 이음새 없이 붙어 보임
                assert!(inside(body, p.c - vec2(0.0, p.rad.y * 0.5)) < 1.0);
            }
        }
        eprintln!("paw worst body-ellipse value = {worst:.3}");
    }
}
