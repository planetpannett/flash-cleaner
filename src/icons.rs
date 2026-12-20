//! Vector icons and the welcome illustration, drawn with simple shapes.
use eframe::egui::{epaint::PathShape, pos2, vec2, Color32, Painter, Pos2, Rect, Rounding, Shape, Stroke, Vec2};
use std::f32::consts::{PI, TAU};

fn heart_points(c: Pos2, s: f32) -> Vec<Pos2> {
    // Classic heart curve, scaled to roughly `s` wide.
    let n = 48;
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * TAU;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            pos2(c.x + x * s / 34.0, c.y - y * s / 34.0 - s * 0.02)
        })
        .collect()
}

fn filled_path(p: &Painter, pts: Vec<Pos2>, fill: Color32) {
    // Fan triangulation from the centroid (works for star-shaped outlines like the heart).
    let n = pts.len() as f32;
    let cx = pts.iter().map(|q| q.x).sum::<f32>() / n;
    let cy = pts.iter().map(|q| q.y).sum::<f32>() / n;
    let c = pos2(cx, cy);
    let mut mesh = eframe::egui::epaint::Mesh::default();
    mesh.colored_vertex(c, fill);
    for q in &pts {
        mesh.colored_vertex(*q, fill);
    }
    let m = pts.len() as u32;
    for i in 0..m {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % m);
    }
    p.add(Shape::mesh(mesh));
}

pub fn heart_check(p: &Painter, c: Pos2, s: f32, fg: Color32, bg: Color32) {
    filled_path(p, heart_points(c, s), fg);
    let st = Stroke::new(s * 0.11, bg);
    p.line_segment([pos2(c.x - s * 0.2, c.y - s * 0.02), pos2(c.x - s * 0.04, c.y + s * 0.14)], st);
    p.line_segment([pos2(c.x - s * 0.04, c.y + s * 0.14), pos2(c.x + s * 0.24, c.y - s * 0.16)], st);
}

pub fn heart_pulse(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let pts = heart_points(c, s);
    p.add(Shape::closed_line(pts, Stroke::new(2.0, col)));
    let y = c.y + s * 0.02;
    let line = vec![
        pos2(c.x - s * 0.62, y),
        pos2(c.x - s * 0.22, y),
        pos2(c.x - s * 0.1, y - s * 0.22),
        pos2(c.x + s * 0.04, y + s * 0.2),
        pos2(c.x + s * 0.16, y),
        pos2(c.x + s * 0.62, y),
    ];
    p.add(Shape::line(line, Stroke::new(2.0, col)));
}

pub fn gear(p: &Painter, c: Pos2, r: f32, col: Color32, hole: Color32) {
    let teeth = 8;
    let mut pts = Vec::new();
    for i in 0..teeth * 4 {
        let a = i as f32 / (teeth * 4) as f32 * TAU;
        let rr = if (i / 2) % 2 == 0 { r } else { r * 0.74 };
        pts.push(c + vec2(a.cos(), a.sin()) * rr);
    }
    filled_path(p, pts, col);
    p.circle_filled(c, r * 0.62, col);
    p.circle_filled(c, r * 0.3, hole);
}

pub fn broom(p: &Painter, c: Pos2, s: f32, col: Color32) {
    // Handle from top-right to the head at bottom-left.
    let top = c + vec2(s * 0.45, -s * 0.5);
    let neck = c + vec2(-s * 0.05, s * 0.02);
    p.line_segment([top, neck], Stroke::new(s * 0.12, col));
    let d = (neck - top).normalized();
    let n = vec2(-d.y, d.x);
    let a = neck + n * s * 0.12;
    let b = neck - n * s * 0.12;
    let a2 = a + d * s * 0.42 + n * s * 0.12;
    let b2 = b + d * s * 0.42 - n * s * 0.12;
    p.add(Shape::convex_polygon(vec![a, a2, b2, b], col, Stroke::NONE));
}

pub fn rocket(p: &Painter, c: Pos2, s: f32, col: Color32, window: Color32) {
    let body = vec![
        c + vec2(0.0, -s * 0.55),
        c + vec2(s * 0.2, -s * 0.28),
        c + vec2(s * 0.2, s * 0.25),
        c + vec2(-s * 0.2, s * 0.25),
        c + vec2(-s * 0.2, -s * 0.28),
    ];
    p.add(Shape::convex_polygon(body, col, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![c + vec2(-s * 0.2, 0.0), c + vec2(-s * 0.2, s * 0.3), c + vec2(-s * 0.42, s * 0.36), c + vec2(-s * 0.38, s * 0.12)], col, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![c + vec2(s * 0.2, 0.0), c + vec2(s * 0.38, s * 0.12), c + vec2(s * 0.42, s * 0.36), c + vec2(s * 0.2, s * 0.3)], col, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![c + vec2(-s * 0.1, s * 0.3), c + vec2(s * 0.1, s * 0.3), c + vec2(0.0, s * 0.5)], col, Stroke::NONE));
    p.circle_filled(c + vec2(0.0, -s * 0.12), s * 0.09, window);
}

pub fn chip(p: &Painter, c: Pos2, s: f32, col: Color32, bg: Color32) {
    let r = Rect::from_center_size(c, Vec2::splat(s * 0.62));
    for i in 0..4 {
        let t = -0.2 + i as f32 * 0.135;
        let o = s * t;
        let st = Stroke::new(s * 0.06, col);
        p.line_segment([pos2(c.x + o, r.top() - s * 0.14), pos2(c.x + o, r.bottom() + s * 0.14)], st);
        p.line_segment([pos2(r.left() - s * 0.14, c.y + o), pos2(r.right() + s * 0.14, c.y + o)], st);
    }
    p.rect_filled(r, Rounding::same(s * 0.08), col);
    gear(p, c, s * 0.2, bg, col);
}

pub fn refresh(p: &Painter, c: Pos2, s: f32, col: Color32) {
    let r = s * 0.38;
    let st = Stroke::new(s * 0.1, col);
    for (a0, a1) in [(-PI * 0.9, -PI * 0.15), (PI * 0.1, PI * 0.85)] {
        let pts: Vec<Pos2> = (0..=16).map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / 16.0;
            c + vec2(a.cos(), a.sin()) * r
        }).collect();
        let end = *pts.last().unwrap();
        p.add(Shape::line(pts, st));
        let tangent = vec2(-a1.sin(), a1.cos());
        let normal = vec2(a1.cos(), a1.sin());
        p.add(Shape::convex_polygon(vec![end + tangent * s * 0.16, end + normal * s * 0.13, end - normal * s * 0.13], col, Stroke::NONE));
    }
    p.rect_filled(Rect::from_center_size(c, Vec2::splat(s * 0.26)), Rounding::same(2.0), col);
}

pub fn wrench(p: &Painter, c: Pos2, s: f32, col: Color32, bg: Color32) {
    let a = c + vec2(-s * 0.32, s * 0.32);
    let b = c + vec2(s * 0.2, -s * 0.2);
    p.line_segment([a, b], Stroke::new(s * 0.16, col));
    p.circle_filled(a, s * 0.08, col);
    p.circle_filled(b, s * 0.22, col);
    p.add(Shape::convex_polygon(vec![b + vec2(0.0, -s * 0.06), b + vec2(s * 0.26, -s * 0.32), b + vec2(s * 0.32, -s * 0.06), b + vec2(s * 0.06, 0.0)], bg, Stroke::NONE));
}

pub fn person(p: &Painter, c: Pos2, s: f32, col: Color32) {
    p.circle_stroke(c, s * 0.5, Stroke::new(2.0, col));
    p.circle_filled(c + vec2(0.0, -s * 0.12), s * 0.17, col);
    let pts: Vec<Pos2> = (0..=16).map(|i| {
        let a = PI + PI * i as f32 / 16.0;
        c + vec2(0.0, s * 0.36) + vec2(a.cos() * s * 0.3, a.sin() * s * 0.22)
    }).collect();
    p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
}

/// Fill a rectangle with a top-to-bottom colour blend.
pub fn vgradient(p: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = eframe::egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

/// App logo: a green bucket with a yellow lightning bolt and a mop (assets/logo_96.png),
/// drawn about `r * 2.3` points across, centred on `c`.
pub fn emblem(p: &Painter, c: Pos2, r: f32) {
    thread_local! {
        static LOGO: std::cell::RefCell<Option<eframe::egui::TextureHandle>> = const { std::cell::RefCell::new(None) };
    }
    let id = LOGO.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let bytes = include_bytes!("../assets/logo_96.png");
            if let Ok(img) = image::load_from_memory_with_format(bytes, image::ImageFormat::Png) {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let ci = eframe::egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                *slot = Some(p.ctx().load_texture("flash_cleaner_logo", ci, eframe::egui::TextureOptions::LINEAR));
            }
        }
        slot.as_ref().map(|t| t.id())
    });
    let rect = Rect::from_center_size(c, Vec2::splat(r * 2.3));
    match id {
        Some(id) => {
            p.image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(rect.shrink(r * 0.2), Rounding::same(r * 0.55), Color32::from_rgb(22, 163, 74));
        }
    }
}

fn bubble(p: &Painter, c: Pos2, r: f32) {
    p.circle_filled(c, r + 6.0, Color32::from_rgb(240, 253, 244));
    p.circle_stroke(c, r + 6.0, Stroke::new(1.0, Color32::from_rgb(187, 247, 208)));
    p.circle_filled(c, r, Color32::from_rgb(220, 252, 231));
}

/// Welcome picture (own artwork): someone working on a laptop with floating badges.
pub fn welcome_art(p: &Painter, rect: Rect) {
    let o = rect.min;
    let at = |x: f32, y: f32| o + vec2(x, y);
    let skin = Color32::from_rgb(253, 212, 188);
    let blue = Color32::from_rgb(34, 197, 94);
    let dark_blue = Color32::from_rgb(21, 128, 61);
    let hair = Color32::from_rgb(20, 83, 45);

    // Floating badges.
    bubble(p, at(30.0, 82.0), 17.0);
    folder(p, at(30.0, 82.0), 15.0, dark_blue);
    bubble(p, at(76.0, 22.0), 11.0);
    shield(p, at(76.0, 22.0), 13.0, dark_blue);
    bubble(p, at(190.0, 52.0), 20.0);
    bars(p, at(190.0, 52.0), 18.0, dark_blue);

    // Body.
    let torso = vec![at(70.0, 128.0), at(95.0, 108.0), at(140.0, 108.0), at(160.0, 128.0), at(166.0, 180.0), at(62.0, 180.0)];
    p.add(Shape::convex_polygon(torso, blue, Stroke::NONE));
    // Neck and head.
    p.rect_filled(Rect::from_min_size(at(108.0, 92.0), vec2(18.0, 20.0)), Rounding::same(4.0), skin);
    p.circle_filled(at(118.0, 72.0), 24.0, skin);
    // Hair.
    let hair_pts = vec![at(92.0, 66.0), at(98.0, 46.0), at(118.0, 38.0), at(140.0, 44.0), at(146.0, 60.0), at(132.0, 56.0), at(110.0, 58.0), at(98.0, 74.0)];
    p.add(Shape::convex_polygon(hair_pts, hair, Stroke::NONE));
    p.circle_filled(at(96.0, 74.0), 6.0, skin);
    // Face.
    p.circle_filled(at(124.0, 72.0), 2.0, Color32::from_rgb(60, 50, 50));
    p.circle_filled(at(136.0, 72.0), 2.0, Color32::from_rgb(60, 50, 50));
    let smile: Vec<Pos2> = (0..=8).map(|i| {
        let a = PI * 0.2 + PI * 0.6 * i as f32 / 8.0;
        at(130.0, 80.0) + vec2(a.cos(), a.sin()) * 6.0
    }).collect();
    p.add(Shape::line(smile, Stroke::new(1.5, Color32::from_rgb(170, 90, 80))));
    // Arms.
    p.line_segment([at(150.0, 130.0), at(170.0, 166.0)], Stroke::new(16.0, blue));
    p.circle_filled(at(176.0, 168.0), 8.0, skin);
    p.line_segment([at(76.0, 136.0), at(92.0, 170.0)], Stroke::new(16.0, blue));
    // Laptop.
    let screen = vec![at(158.0, 108.0), at(244.0, 108.0), at(228.0, 172.0), at(142.0, 172.0)];
    p.add(Shape::convex_polygon(screen, Color32::from_rgb(187, 247, 208), Stroke::NONE));
    p.add(Shape::convex_polygon(vec![at(196.0, 132.0), at(206.0, 132.0), at(202.0, 146.0), at(192.0, 146.0)], Color32::from_rgb(220, 252, 231), Stroke::NONE));
    p.rect_filled(Rect::from_min_size(at(104.0, 172.0), vec2(130.0, 6.0)), Rounding::same(3.0), dark_blue);
    p.circle_filled(at(96.0, 172.0), 8.0, skin);
}

fn folder(p: &Painter, c: Pos2, s: f32, col: Color32) {
    p.rect_filled(Rect::from_center_size(c + vec2(0.0, s * 0.05), vec2(s * 1.1, s * 0.75)), Rounding::same(2.0), col);
    p.rect_filled(Rect::from_min_size(c + vec2(-s * 0.55, -s * 0.42), vec2(s * 0.45, s * 0.2)), Rounding::same(2.0), col);
}

fn shield(p: &Painter, c: Pos2, s: f32, col: Color32) {
    p.add(Shape::convex_polygon(vec![c + vec2(0.0, -s * 0.55), c + vec2(s * 0.45, -s * 0.35), c + vec2(s * 0.38, s * 0.15), c + vec2(0.0, s * 0.55), c + vec2(-s * 0.38, s * 0.15), c + vec2(-s * 0.45, -s * 0.35)], col, Stroke::NONE));
}

fn bars(p: &Painter, c: Pos2, s: f32, col: Color32) {
    for (i, h) in [0.45f32, 0.75, 1.0].iter().enumerate() {
        let x = c.x - s * 0.45 + i as f32 * s * 0.35;
        p.rect_filled(Rect::from_min_max(pos2(x, c.y + s * 0.45 - s * h * 0.9), pos2(x + s * 0.22, c.y + s * 0.45)), Rounding::same(1.5), col);
    }
}

/// A plain path helper used for check marks in lists.
pub fn tick(p: &Painter, c: Pos2, s: f32, col: Color32) {
    p.add(PathShape::line(vec![c + vec2(-s * 0.4, 0.0), c + vec2(-s * 0.1, s * 0.3), c + vec2(s * 0.45, -s * 0.35)], Stroke::new(s * 0.18, col)));
}
