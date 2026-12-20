//! Flash Cleaner's own design (round 10): simple, green, with a light and a dark mode.
//! Colours are functions so the whole app can switch mode while running (`set_dark`).
//! Names stay in capitals so they read like the colour constants they replaced.
#![allow(non_snake_case)]
use eframe::egui::Color32;
use std::sync::atomic::{AtomicBool, Ordering};

static DARK: AtomicBool = AtomicBool::new(false);

static FOLLOW: AtomicBool = AtomicBool::new(true);

/// Whether the theme follows Windows' light/dark app setting (the default).
pub fn set_follow_system(on: bool) {
    FOLLOW.store(on, Ordering::Relaxed);
}

pub fn follows_system() -> bool {
    FOLLOW.load(Ordering::Relaxed)
}

pub fn set_dark(on: bool) {
    DARK.store(on, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

macro_rules! colour {
    ($name:ident, $light:expr, $dark:expr) => {
        pub fn $name() -> Color32 {
            if is_dark() { $dark } else { $light }
        }
    };
}

// Text and surfaces.
colour!(TEXT, rgb(17, 24, 39), rgb(229, 231, 235));
colour!(MID_GREY, rgb(100, 107, 118), rgb(156, 163, 175));
colour!(LINE_GREY, rgb(229, 231, 235), rgb(48, 53, 60));
colour!(LIGHT_GREY, rgb(243, 244, 246), rgb(36, 40, 46));
colour!(CONTENT_BG, rgb(244, 246, 245), rgb(17, 19, 22));
colour!(SURFACE, rgb(255, 255, 255), rgb(28, 31, 36));
colour!(PANEL, rgb(250, 251, 250), rgb(23, 26, 30));
colour!(TITLEBAR, rgb(244, 246, 245), rgb(17, 19, 22));
colour!(TITLE_INK, rgb(55, 65, 81), rgb(209, 213, 219));
colour!(TOAST, rgb(17, 24, 39), rgb(55, 65, 81));

// Navigation rail.
colour!(SIDEBAR, rgb(255, 255, 255), rgb(12, 14, 16));
colour!(SIDEBAR_TEXT, rgb(55, 65, 81), rgb(209, 213, 219));
colour!(SIDEBAR_MUTED, rgb(107, 114, 128), rgb(128, 135, 145));
colour!(SIDEBAR_HOVER, rgb(243, 244, 246), rgb(30, 34, 39));
colour!(SIDEBAR_LINE, rgb(229, 231, 235), rgb(38, 42, 48));
colour!(NAV_SELECTED_BG, rgb(220, 252, 231), rgb(20, 61, 38));
colour!(NAV_SELECTED_INK, rgb(21, 128, 61), rgb(134, 239, 172));

// Green accent.
colour!(SELECTED, rgb(22, 163, 74), rgb(34, 197, 94));
colour!(BUTTON, rgb(22, 163, 74), rgb(22, 163, 74));
colour!(BUTTON_HOVER, rgb(21, 128, 61), rgb(21, 128, 61));
colour!(BUTTON_PRESSED, rgb(22, 101, 52), rgb(22, 101, 52));
colour!(ACCENT_TEXT, rgb(21, 128, 61), rgb(74, 222, 128));
colour!(SECONDARY_HOVER, rgb(240, 253, 244), rgb(23, 45, 32));
colour!(LIGHT_BLUE, rgb(220, 252, 231), rgb(20, 61, 38));
colour!(DISABLED, rgb(167, 220, 184), rgb(40, 80, 55));
colour!(TOGGLE_OFF, rgb(209, 213, 219), rgb(75, 85, 99));

// Status colours.
colour!(GREEN, rgb(22, 163, 74), rgb(74, 222, 128));
colour!(LIGHT_GREEN, rgb(220, 252, 231), rgb(20, 61, 38));
colour!(ORANGE, rgb(217, 119, 6), rgb(251, 191, 36));
colour!(RED, rgb(220, 38, 38), rgb(248, 113, 113));
colour!(BADGE, rgb(239, 68, 68), rgb(239, 68, 68));

/// Pure white — for text and marks drawn on the green accent, in both modes.
pub const WHITE: Color32 = Color32::WHITE;

/// Corner radius for buttons, cards and dialogs.
pub const RADIUS: f32 = 10.0;
pub const CARD_RADIUS: f32 = 14.0;

/// Window controls strip above the work area.
pub const TITLE_H: f32 = 36.0;
/// Navigation rail width and item height.
pub const SIDEBAR_W: f32 = 224.0;
pub const ITEM_H: f32 = 46.0;
