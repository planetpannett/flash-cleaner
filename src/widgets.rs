//! Buttons and small widgets styled like the original (button.css colours).
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontFamily, FontId, Rect, Response, Rounding, Sense, Stroke, Ui};

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.fonts(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x)
}

/// Filled blue button.
pub fn primary_at(ui: &mut Ui, rect: Rect, text: &str, enabled: bool) -> Response {
    let resp = ui.interact(rect, ui.id().with(("primary", text, rect.min.x as i32, rect.min.y as i32)), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled {
        DISABLED()
    } else if resp.is_pointer_button_down_on() {
        BUTTON_PRESSED()
    } else if resp.hovered() {
        BUTTON_HOVER()
    } else {
        BUTTON()
    };
    ui.painter().rect_filled(rect, Rounding::same(RADIUS), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(16.0), WHITE);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// White button with a blue outline.
pub fn outline_at(ui: &mut Ui, rect: Rect, text: &str, enabled: bool) -> Response {
    let resp = ui.interact(rect, ui.id().with(("outline", text, rect.min.x as i32, rect.min.y as i32)), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if enabled && resp.hovered() { SECONDARY_HOVER() } else { SURFACE() };
    let col = if enabled { ACCENT_TEXT() } else { DISABLED() };
    ui.painter().rect_filled(rect, Rounding::same(RADIUS), fill);
    ui.painter().rect_stroke(rect.shrink(1.0), Rounding::same(RADIUS), Stroke::new(2.0, col));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(16.0), col);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Button laid out in the current flow; width fits the text.
pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let w = text_width(ui, text, bold(16.0)) + 40.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w.max(100.0), 40.0), Sense::hover());
    primary_at(ui, rect, text, enabled)
}

pub fn outline(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let w = text_width(ui, text, bold(16.0)) + 40.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w.max(100.0), 40.0), Sense::hover());
    outline_at(ui, rect, text, enabled)
}

/// Small compact button used in tables.
pub fn small(ui: &mut Ui, text: &str, filled: bool) -> Response {
    let w = text_width(ui, text, bold(13.0)) + 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let hovered = resp.hovered();
    if filled {
        ui.painter().rect_filled(rect, Rounding::same(RADIUS), if hovered { BUTTON_HOVER() } else { BUTTON() });
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(13.0), WHITE);
    } else {
        ui.painter().rect_filled(rect, Rounding::same(RADIUS), if hovered { SECONDARY_HOVER() } else { SURFACE() });
        ui.painter().rect_stroke(rect.shrink(0.5), Rounding::same(RADIUS), Stroke::new(1.5, ACCENT_TEXT()));
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(13.0), ACCENT_TEXT());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Square check box with a label; returns true when toggled.
pub fn check(ui: &mut Ui, value: &mut bool, label: &str, font: FontId) -> bool {
    check_r(ui, value, label, font).clicked()
}

/// Same as `check`, but returns the response so callers can add a right-click menu.
pub fn check_r(ui: &mut Ui, value: &mut bool, label: &str, font: FontId) -> Response {
    let tw = text_width(ui, label, font.clone());
    // Never wider than the space left: long labels end with "…" and show in full on hover.
    let room = (ui.available_width() - 26.0).max(40.0);
    let fits = tw <= room;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(22.0 + tw.min(room) + 4.0, 22.0), Sense::click());
    if !fits {
        resp = resp.on_hover_text(label);
    }
    if resp.hovered() || resp.context_menu_opened() {
        ui.painter().rect_filled(rect.expand2(vec2(4.0, 1.0)), Rounding::same(6.0), LIGHT_BLUE());
    }
    let b = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), vec2(15.0, 15.0));
    if *value {
        ui.painter().rect_filled(b, Rounding::same(4.0), BUTTON());
        crate::icons::tick(ui.painter(), b.center(), 11.0, WHITE);
    } else {
        ui.painter().rect_filled(b, Rounding::same(4.0), SURFACE());
        ui.painter().rect_stroke(b, Rounding::same(4.0), Stroke::new(1.2, if resp.hovered() { BUTTON() } else { MID_GREY() }));
    }
    if fits {
        ui.painter().text(pos2(rect.left() + 22.0, rect.center().y), Align2::LEFT_CENTER, label, font, TEXT());
    } else {
        let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), font, TEXT());
        job.wrap = egui::text::TextWrapping { max_width: room, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let g = ui.fonts(|f| f.layout_job(job));
        ui.painter().galley(pos2(rect.left() + 22.0, rect.center().y - g.size().y / 2.0), g, TEXT());
    }
    if resp.clicked() {
        *value = !*value;
    }
    resp
}

/// Secure-overwrite methods grouped by pass level, each with what it does on hover.
/// Returns the method picked this frame, if any.
pub fn wipe_methods(ui: &mut Ui, current: Option<crate::settings::WipeMethod>) -> Option<crate::settings::WipeMethod> {
    let mut picked = None;
    let mut level = 0;
    for m in crate::settings::WipeMethod::ALL {
        let p = m.passes();
        let band = match p {
            1 => 1,
            2..=3 => 3,
            4..=7 => 7,
            _ => 35,
        };
        if band != level {
            level = band;
            let head = match band {
                1 => "1 pass — fast, enough for SSDs and modern drives",
                3 => "3 passes — government standards",
                7 => "7 passes — high security",
                _ => "33–35 passes — maximum (very slow)",
            };
            ui.add_space(4.0);
            ui.label(egui::RichText::new(head).font(bold(12.0)).color(MID_GREY()));
        }
        if ui.selectable_label(current == Some(m), m.label()).on_hover_text(m.about()).clicked() {
            picked = Some(m);
        }
    }
    picked
}

/// On/off switch.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    let t = ui.ctx().animate_bool(resp.id, *on);
    let bg = if *on { BUTTON() } else { TOGGLE_OFF() };
    ui.painter().rect_filled(rect, Rounding::same(11.0), bg);
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, WHITE);
    let clicked = resp.clicked();
    if clicked {
        *on = !*on;
    }
    clicked
}

/// Rounded label ("chip").
pub fn chip(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    let w = text_width(ui, text, bold(11.0)) + 18.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(11.0), bg);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(11.0), fg);
}

pub fn link(ui: &mut Ui, text: &str, size: f32) -> Response {
    let resp = ui.add(egui::Label::new(egui::RichText::new(text).font(regular(size)).color(BUTTON()).underline()).sense(Sense::click()));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(bold(22.0)).color(TEXT()));
}

pub fn sub(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(regular(14.0)).color(MID_GREY()));
}

pub fn body(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(regular(14.0)).color(TEXT()));
}

/// Thin progress bar.
pub fn progress(ui: &mut Ui, frac: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(4.0), LIGHT_GREY());
    let mut f = rect;
    f.set_width(rect.width() * frac.clamp(0.0, 1.0));
    ui.painter().rect_filled(f, Rounding::same(4.0), GREEN());
}

/// Animated "busy" bar for jobs without a known length.
pub fn busy(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(4.0), LIGHT_GREY());
    let t = (ui.input(|i| i.time) as f32 * 0.7).fract();
    let seg = rect.width() * 0.3;
    let x0 = rect.left() + (rect.width() + seg) * t - seg;
    let r = Rect::from_min_max(pos2(x0.max(rect.left()), rect.top()), pos2((x0 + seg).min(rect.right()), rect.bottom()));
    if r.width() > 0.0 {
        ui.painter().rect_filled(r, Rounding::same(4.0), SELECTED());
    }
    ui.ctx().request_repaint();
}

/// A white card with a light border; content laid out inside.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::none()
        .fill(SURFACE())
        .stroke(Stroke::new(1.0, LINE_GREY()))
        .rounding(Rounding::same(CARD_RADIUS))
        .shadow(egui::epaint::Shadow { offset: vec2(0.0, 2.0), blur: 18.0, spread: 0.0, color: Color32::from_black_alpha(if crate::theme::is_dark() { 60 } else { 12 }) })
        .inner_margin(egui::Margin::same(16.0))
        // Always lay card contents out top-to-bottom, even when the card sits in a row.
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), add).inner
        })
        .inner
}
