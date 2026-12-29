//! Material 3 Expressive monochrome desktop GUI for Vader5Pro Haptic Manager for FH6.
//!
//! The realtime loop lives in a background thread (`runtime::RuntimeHandle`);
//! this module only renders a snapshot, animates widgets and sends commands.

use crate::i18n::{Lang, S};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Key, Label, Layout, Margin, Pos2, Rect, Response, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, TextStyle, Ui, UiBuilder, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vader5_fh6_haptics::config::{
    self, Config, MAX_GUI_SEND_HZ, MAX_UI_SCALE, MIN_GUI_SEND_HZ, MIN_UI_SCALE,
};
use vader5_fh6_haptics::logging;
use vader5_fh6_haptics::runtime::{GameState, MotorTest, RuntimeHandle, RuntimeSnapshot};
use vader5_fh6_haptics::{config_path, exe_dir, log_path};

pub const APP_NAME: &str = "Vader5Pro Haptic Manager for FH6";

// ---------------------------------------------------------------------------
// Palette and typography
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Palette {
    dark: bool,
    bg: Color32,
    card: Color32,
    elevated: Color32,
    hover: Color32,
    accent: Color32,
    on_accent: Color32,
    text: Color32,
    text_dim: Color32,
    border: Color32,
    track: Color32,
}

impl Palette {
    fn dark_mono() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(0x0D, 0x0D, 0x0E),
            card: Color32::from_rgb(0x15, 0x15, 0x17),
            elevated: Color32::from_rgb(0x1E, 0x1E, 0x22),
            hover: Color32::from_rgb(0x2A, 0x2A, 0x30),
            accent: Color32::from_rgb(0xF4, 0xF4, 0xF6),
            on_accent: Color32::from_rgb(0x11, 0x11, 0x13),
            text: Color32::from_rgb(0xF4, 0xF4, 0xF6),
            text_dim: Color32::from_rgb(0x9A, 0x9A, 0xA3),
            border: Color32::from_rgb(0x2A, 0x2A, 0x30),
            track: Color32::from_rgb(0x2A, 0x2A, 0x30),
        }
    }

    fn light_mono() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(0xF5, 0xF5, 0xF7),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            elevated: Color32::from_rgb(0xEC, 0xEC, 0xEF),
            hover: Color32::from_rgb(0xE0, 0xE0, 0xE5),
            accent: Color32::from_rgb(0x18, 0x18, 0x1B),
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text: Color32::from_rgb(0x18, 0x18, 0x1B),
            text_dim: Color32::from_rgb(0x6E, 0x6E, 0x78),
            border: Color32::from_rgb(0xD9, 0xD9, 0xDF),
            track: Color32::from_rgb(0xDC, 0xDC, 0xE2),
        }
    }
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

fn semibold_font(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}

fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

// ---------------------------------------------------------------------------
// Embedded fonts (never touch the network at runtime)
// ---------------------------------------------------------------------------

const GOOGLE_SANS_REGULAR: &[u8] = include_bytes!("../assets/fonts/GoogleSans-Regular.ttf");
const GOOGLE_SANS_BOLD: &[u8] = include_bytes!("../assets/fonts/GoogleSans-Bold.ttf");
const JETBRAINS_MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
const JETBRAINS_MONO_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.ttf");

const SYSTEM_REGULAR: &str = r"C:\Windows\Fonts\segoeui.ttf";
const SYSTEM_SEMIBOLD: &str = r"C:\Windows\Fonts\seguisb.ttf";
const SYSTEM_MONO: &str = r"C:\Windows\Fonts\consola.ttf";

fn with_fallback(primary: &[&str], fallback: &[String]) -> Vec<String> {
    let mut out: Vec<String> = primary.iter().map(|s| (*s).to_string()).collect();
    for name in fallback {
        if !out.contains(name) {
            out.push(name.clone());
        }
    }
    out
}

/// Builds the complete egui font set for the selected `ui_font` mode:
/// `google_sans` (UI Google Sans + mono JetBrains Mono), `jetbrains_mono`
/// (everything JetBrains Mono) or `system` (Segoe UI + Consolas if installed,
/// otherwise embedded fallbacks).
fn build_fonts(mode: &str) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "google_sans_regular".to_string(),
        Arc::new(FontData::from_static(GOOGLE_SANS_REGULAR)),
    );
    fonts.font_data.insert(
        "google_sans_bold".to_string(),
        Arc::new(FontData::from_static(GOOGLE_SANS_BOLD)),
    );
    fonts.font_data.insert(
        "jetbrains_mono_regular".to_string(),
        Arc::new(FontData::from_static(JETBRAINS_MONO_REGULAR)),
    );
    fonts.font_data.insert(
        "jetbrains_mono_semibold".to_string(),
        Arc::new(FontData::from_static(JETBRAINS_MONO_SEMIBOLD)),
    );

    let mut system_loaded = [false; 3];
    for (idx, (key, path)) in [
        ("system_regular", SYSTEM_REGULAR),
        ("system_semibold", SYSTEM_SEMIBOLD),
        ("system_mono", SYSTEM_MONO),
    ]
    .into_iter()
    .enumerate()
    {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(key.to_string(), Arc::new(FontData::from_owned(bytes)));
            system_loaded[idx] = true;
        }
    }

    let default_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let (prop, semi, mono) = match mode {
        "jetbrains_mono" => (
            with_fallback(&["jetbrains_mono_regular"], &default_prop),
            with_fallback(
                &["jetbrains_mono_semibold", "jetbrains_mono_regular"],
                &default_prop,
            ),
            with_fallback(&["jetbrains_mono_regular"], &default_mono),
        ),
        "system" => {
            let prop = if system_loaded[0] {
                with_fallback(&["system_regular"], &default_prop)
            } else {
                with_fallback(&["google_sans_regular"], &default_prop)
            };
            let semi = if system_loaded[1] {
                with_fallback(
                    &[
                        "system_semibold",
                        if system_loaded[0] {
                            "system_regular"
                        } else {
                            "google_sans_regular"
                        },
                    ],
                    &default_prop,
                )
            } else if system_loaded[0] {
                with_fallback(&["system_regular", "google_sans_bold"], &default_prop)
            } else {
                with_fallback(&["google_sans_bold", "google_sans_regular"], &default_prop)
            };
            let mono = if system_loaded[2] {
                with_fallback(&["system_mono"], &default_mono)
            } else {
                with_fallback(&["jetbrains_mono_regular"], &default_mono)
            };
            (prop, semi, mono)
        }
        _ => (
            with_fallback(&["google_sans_regular"], &default_prop),
            with_fallback(&["google_sans_bold", "google_sans_regular"], &default_prop),
            with_fallback(&["jetbrains_mono_regular"], &default_mono),
        ),
    };

    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(semibold_family(), semi);
    fonts.families.insert(FontFamily::Monospace, mono);
    fonts
}

fn apply_fonts(ctx: &egui::Context, mode: &str) {
    ctx.set_fonts(build_fonts(mode));
}

fn mono_style(dark: bool) -> egui::Style {
    let pal = if dark {
        Palette::dark_mono()
    } else {
        Palette::light_mono()
    };
    let mut style = egui::Style::default();
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.dark_mode = dark;
    visuals.override_text_color = Some(pal.text);
    visuals.weak_text_color = Some(pal.text_dim);
    visuals.panel_fill = pal.bg;
    visuals.window_fill = pal.card;
    visuals.window_stroke = Stroke::new(1.0, pal.border);
    visuals.window_corner_radius = CornerRadius::same(22);
    visuals.extreme_bg_color = pal.elevated;
    visuals.text_edit_bg_color = Some(pal.elevated);
    visuals.faint_bg_color = pal.elevated;
    visuals.code.bg_color = pal.elevated;
    visuals.hyperlink_color = pal.text;
    visuals.warn_fg_color = pal.text;
    visuals.error_fg_color = pal.text;
    visuals.selection.bg_fill = pal.accent;
    visuals.selection.stroke = Stroke::new(1.0, pal.on_accent);
    visuals.widgets.noninteractive.bg_fill = pal.card;
    visuals.widgets.noninteractive.weak_bg_fill = pal.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.text);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(16);
    visuals.widgets.inactive.bg_fill = pal.elevated;
    visuals.widgets.inactive.weak_bg_fill = pal.elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.text);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(100);
    visuals.widgets.hovered.bg_fill = pal.hover;
    visuals.widgets.hovered.weak_bg_fill = pal.hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, pal.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(100);
    visuals.widgets.hovered.expansion = 0.0;
    visuals.widgets.active.bg_fill = pal.accent;
    visuals.widgets.active.weak_bg_fill = pal.accent;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, pal.on_accent);
    visuals.widgets.active.corner_radius = CornerRadius::same(100);
    visuals.widgets.open.bg_fill = pal.elevated;
    visuals.widgets.open.weak_bg_fill = pal.elevated;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, pal.border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, pal.text);
    visuals.widgets.open.corner_radius = CornerRadius::same(16);

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(16.0, 8.0);
    style.spacing.interact_size.y = 32.0;
    style.spacing.scroll.bar_width = 8.0;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::new(23.0, semibold_family()));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.5, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(14.0, semibold_family()));
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Monospace, mono_font(12.0));
    style
}

// ---------------------------------------------------------------------------
// Custom easing tweens (cubic-out / spring, ~0.24–0.32 s)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Ease {
    OutCubic,
    Spring,
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_spring(t: f32) -> f32 {
    // Ease-out-back: soft Material 3 spring with a gentle overshoot.
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.18;
    let c3 = c1 + 1.0;
    let p = t - 1.0;
    1.0 + c3 * p * p * p + c1 * p * p
}

fn apply_ease(ease: Ease, t: f32) -> f32 {
    match ease {
        Ease::OutCubic => ease_out_cubic(t),
        Ease::Spring => ease_spring(t),
    }
}

#[derive(Clone, Copy)]
struct TweenState {
    value: f32,
    from: f32,
    target: f32,
    start: f64,
    duration: f32,
}

fn tween(
    ctx: &egui::Context,
    id: egui::Id,
    target: f32,
    duration: f32,
    animations: bool,
    ease: Ease,
) -> f32 {
    let now = ctx.input(|i| i.time);
    let mut st = ctx
        .data(|d| d.get_temp::<TweenState>(id))
        .unwrap_or(TweenState {
            value: target,
            from: target,
            target,
            start: now,
            duration,
        });
    if (st.target - target).abs() > 1e-5 {
        st.from = st.value;
        st.target = target;
        st.start = now;
        st.duration = duration;
    } else {
        st.duration = duration;
    }
    if !animations || duration <= 0.0 {
        st.value = target;
        st.from = target;
        st.target = target;
        st.start = now;
    } else {
        let t = ((now - st.start) / f64::from(duration)).clamp(0.0, 1.0) as f32;
        if t >= 1.0 {
            st.value = target;
        } else {
            st.value = st.from + (st.target - st.from) * apply_ease(ease, t);
            ctx.request_repaint();
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
    st.value
}

// ---------------------------------------------------------------------------
// Brand emblem (vector chevron / header logo + runtime window icon)
// ---------------------------------------------------------------------------

fn paint_brand_emblem(painter: &egui::Painter, rect: Rect, pal: &Palette) {
    let c = rect.center();
    let s = rect.width() * 0.5;
    let pos = |x: f32, y: f32| Pos2::new(c.x + x * s, c.y + y * s);
    let tile = rect.shrink(1.0);
    painter.rect_filled(tile, CornerRadius::same(14), pal.elevated);
    painter.rect_stroke(
        tile,
        CornerRadius::same(14),
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    let acc = pal.accent;
    // Steering wheel: rim, hub and upper spokes.
    painter.circle_stroke(
        pos(0.0, -0.05),
        0.66 * s,
        Stroke::new((0.17 * s).max(2.0), acc),
    );
    painter.circle_filled(pos(0.0, -0.05), 0.16 * s, acc);
    let sp_w = (0.11 * s).max(2.0);
    let sp_r = CornerRadius::same((sp_w * 0.5).round().clamp(1.0, 20.0) as u8);
    for sign in [-1.0f32, 1.0] {
        let spoke = Rect::from_center_size(pos(sign * 0.36, -0.05), Vec2::new(0.58 * s, sp_w));
        painter.rect_filled(spoke, sp_r, acc);
    }
    // Gamepad silhouette in front of the lower wheel.
    let body = Rect::from_center_size(pos(0.0, 0.36), Vec2::new(1.12 * s, 0.40 * s));
    painter.rect_filled(
        body,
        CornerRadius::same((0.17 * s).round().clamp(1.0, 40.0) as u8),
        acc,
    );
    for sign in [-1.0f32, 1.0] {
        painter.circle_filled(pos(sign * 0.46, 0.52), 0.17 * s, acc);
    }
    // Negative-space controls (same color as the tile).
    let cut = pal.elevated;
    let dpad = pos(-0.27, 0.34);
    let cut_r = CornerRadius::same(2);
    painter.rect_filled(
        Rect::from_center_size(dpad, Vec2::new(0.21 * s, 0.072 * s)),
        cut_r,
        cut,
    );
    painter.rect_filled(
        Rect::from_center_size(dpad, Vec2::new(0.072 * s, 0.21 * s)),
        cut_r,
        cut,
    );
    painter.circle_filled(pos(0.22, 0.30), 0.048 * s, cut);
    painter.circle_filled(pos(0.36, 0.41), 0.048 * s, cut);
}

fn window_icon() -> egui::IconData {
    const SIZE: u32 = 256;
    egui::IconData {
        rgba: vader5_fh6_haptics::icon_art::render_icon_rgba(SIZE),
        width: SIZE,
        height: SIZE,
    }
}

// ---------------------------------------------------------------------------
// Custom M3 widgets
// ---------------------------------------------------------------------------

fn m3_toggle(
    ui: &mut Ui,
    pal: &Palette,
    animations: bool,
    id_salt: impl Hash + std::fmt::Debug,
    value: &mut bool,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(54.0, 32.0), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let id = ui.scope_id().with(("toggle", id_salt));
    let ctx = ui.ctx().clone();
    let t = tween(
        &ctx,
        id,
        if *value { 1.0 } else { 0.0 },
        0.30,
        animations,
        Ease::Spring,
    );
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let press = tween(
        &ctx,
        id.with("press"),
        if pressed { 1.0 } else { 0.0 },
        0.18,
        animations,
        Ease::OutCubic,
    );
    let t_clamped = t.clamp(0.0, 1.0);
    let expand = press * 2.5;
    let painter = ui.painter();
    let track = Rect::from_center_size(rect.center(), Vec2::new(48.0, 26.0));
    let track_fill = mix(pal.track, pal.accent, t_clamped);
    painter.rect_filled(track, CornerRadius::same(13), track_fill);
    if t_clamped < 0.5 {
        painter.rect_stroke(
            track,
            CornerRadius::same(13),
            Stroke::new(1.0, pal.border),
            StrokeKind::Inside,
        );
    }
    let off_x = track.left() + 13.0;
    let on_x = track.right() - 14.0;
    let radius_base = lerp(8.0, 11.0, t_clamped) + press * 2.0;
    let center_x = lerp(off_x, on_x, t).clamp(
        track.left() + radius_base.min(13.0),
        track.right() - radius_base.min(13.0),
    );
    let center = Pos2::new(center_x, track.center().y);
    if hovered || pressed {
        painter.circle_filled(
            center,
            radius_base + 4.0 + expand,
            with_alpha(pal.accent, if pal.dark { 30 } else { 22 }),
        );
    }
    let thumb = mix(pal.text_dim, pal.on_accent, t_clamped);
    painter.circle_filled(center, radius_base, thumb);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Pill button. When `fixed_width` is `Some`, all buttons in a row can share the
/// same width for a symmetric Material 3 layout.
fn chip_button_sized(
    ui: &mut Ui,
    pal: &Palette,
    text: &str,
    fixed_width: Option<f32>,
    primary: bool,
    selected: bool,
    enabled: bool,
) -> Response {
    let font = semibold_font(13.5);
    let text_color = if !enabled {
        pal.text_dim
    } else if primary || selected {
        pal.on_accent
    } else {
        pal.text
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), text_color);
    let mut width = (galley.size().x + 28.0).max(46.0);
    if let Some(w) = fixed_width {
        width = w.max(galley.size().x + 20.0);
    }
    let size = Vec2::new(width, 34.0);
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = if primary || selected {
        let base = pal.accent;
        if pressed {
            mix(base, pal.bg, 0.18)
        } else if hovered {
            mix(base, pal.bg, 0.08)
        } else {
            base
        }
    } else if pressed {
        mix(pal.hover, pal.accent, 0.10)
    } else if hovered {
        pal.hover
    } else {
        pal.elevated
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(100), fill);
    if !primary && !selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(100),
            Stroke::new(1.0, pal.border),
            StrokeKind::Inside,
        );
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, text_color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

fn chip_button(
    ui: &mut Ui,
    pal: &Palette,
    text: &str,
    primary: bool,
    selected: bool,
    enabled: bool,
) -> Response {
    chip_button_sized(ui, pal, text, None, primary, selected, enabled)
}

fn badge_button(ui: &mut Ui, pal: &Palette, text: &str, enabled: bool) -> Response {
    let font = mono_font(12.5);
    let color = if enabled { pal.text } else { pal.text_dim };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), color);
    let size = Vec2::new((galley.size().x + 18.0).max(34.0), 26.0);
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(100),
        if hovered { pal.hover } else { pal.elevated },
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(100),
        Stroke::new(1.0, if hovered { pal.text_dim } else { pal.border }),
        StrokeKind::Inside,
    );
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Rounded text input with vertically centered text, matching the 34 px pill
/// button height used next to it in Settings.
fn text_input(
    ui: &mut Ui,
    pal: &Palette,
    id_salt: &'static str,
    text: &mut String,
    width: f32,
) -> Response {
    ui.push_id(("text_input", id_salt), |ui| {
        let frame = Frame::new()
            .fill(pal.elevated)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(CornerRadius::same(17))
            .inner_margin(Margin::symmetric(12, 0));
        ui.add(
            TextEdit::singleline(text)
                .font(mono_font(13.0))
                .text_color(pal.text)
                .frame(frame)
                .desired_width(width)
                .min_size(Vec2::new(width, 34.0))
                .align(Align2::CENTER_CENTER)
                .margin(Margin::symmetric(2, 8)),
        )
    })
    .inner
}

fn format_value(value: f32, decimals: usize) -> String {
    format!("{:.*}", decimals, value)
}

fn quantize(value: f32, range: &std::ops::RangeInclusive<f32>, step: f32) -> f32 {
    let min = *range.start();
    let max = *range.end();
    let clamped = value.clamp(min, max);
    if step > 0.0 {
        ((clamped / step).round() * step).clamp(min, max)
    } else {
        clamped
    }
}

fn m3_slider(
    ui: &mut Ui,
    pal: &Palette,
    animations: bool,
    id_salt: &'static str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    changed: &mut bool,
) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
    let id = ui.scope_id().with(("slider_widget", id_salt));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);

    if response.clicked() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            let pad = 13.0;
            let x0 = rect.left() + pad;
            let x1 = rect.right() - pad;
            let t = ((pos.x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
            let raw = min + t * span;
            let snapped = quantize(raw, &range, step);
            if (snapped - *value).abs() > 1e-6 {
                *value = snapped;
                *changed = true;
            }
        }
    }

    let ctx = ui.ctx().clone();
    let target = ((*value - min) / span).clamp(0.0, 1.0);
    let dragged = response.dragged();
    let anim_t = if dragged || !animations {
        target
    } else {
        tween(
            &ctx,
            id.with("value"),
            target,
            0.26,
            animations,
            Ease::OutCubic,
        )
    };
    let hover_target = if response.hovered() || dragged {
        1.0
    } else {
        0.0
    };
    let hover_t = tween(
        &ctx,
        id.with("hover"),
        hover_target,
        0.22,
        animations,
        Ease::OutCubic,
    )
    .clamp(0.0, 1.0);
    let drag_t = tween(
        &ctx,
        id.with("drag"),
        if dragged { 1.0 } else { 0.0 },
        0.18,
        animations,
        Ease::Spring,
    )
    .clamp(0.0, 1.3);

    let pad = 13.0;
    let track = Rect::from_min_max(
        Pos2::new(rect.left() + pad, rect.center().y - 4.0),
        Pos2::new(rect.right() - pad, rect.center().y + 4.0),
    );
    let thumb_x = track.left() + anim_t.clamp(0.0, 1.0) * track.width();
    let painter = ui.painter();
    painter.rect_filled(track, CornerRadius::same(4), pal.track);
    if anim_t > 0.001 {
        let active = Rect::from_min_max(
            track.min,
            Pos2::new(thumb_x.max(track.left() + 8.0), track.max.y),
        );
        painter.rect_filled(active, CornerRadius::same(4), pal.accent);
    }
    let thumb_pos = Pos2::new(thumb_x, track.center().y);
    if hover_t > 0.01 || drag_t > 0.01 {
        painter.circle_filled(
            thumb_pos,
            13.0 + 3.0 * hover_t + 2.0 * drag_t,
            with_alpha(
                pal.accent,
                ((if pal.dark { 26 } else { 20 }) as f32 * hover_t) as u8,
            ),
        );
    }
    let radius = 8.5 + 1.5 * hover_t + 1.6 * drag_t;
    painter.circle_filled(thumb_pos, radius, pal.accent);
    if pal.dark {
        painter.circle_filled(thumb_pos, (radius - 4.5).max(2.0), pal.bg);
    }
    let _ = response.on_hover_cursor(CursorIcon::PointingHand);
}

#[derive(Clone)]
struct SliderEdit {
    id: String,
    buffer: String,
    /// Text shown when the editor was opened; unchanged text is never snapped.
    initial: String,
    just_opened: bool,
}

/// Applies manually typed slider text. Unchanged text leaves the value alone
/// (no snapping to `step`); a new finite value is clamped to `range` but kept
/// exact so values like 7.2 or 0.32 survive.
fn commit_slider_text(
    value: &mut f32,
    buffer: &str,
    initial: &str,
    range: &std::ops::RangeInclusive<f32>,
) -> bool {
    if buffer.trim() == initial.trim() {
        return false;
    }
    let cleaned = buffer.trim().replace(',', ".");
    let Ok(parsed) = cleaned.parse::<f32>() else {
        return false;
    };
    if !parsed.is_finite() {
        return false;
    }
    let clamped = parsed.clamp(*range.start(), *range.end());
    if (clamped - *value).abs() > 1e-6 {
        *value = clamped;
        true
    } else {
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn slider_row(
    ui: &mut Ui,
    pal: &Palette,
    animations: bool,
    edit: &mut Option<SliderEdit>,
    id: &'static str,
    title: &str,
    desc: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    decimals: usize,
    unit: &str,
    changed: &mut bool,
) {
    ui.push_id(("slider_row", id), |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(14.0)
                        .family(semibold_family())
                        .color(pal.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let editing_this = edit.as_ref().is_some_and(|e| e.id == id);
                    if editing_this {
                        let mut commit = false;
                        let mut cancel = false;
                        let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));
                        let escape_pressed = ui.input(|i| i.key_pressed(Key::Escape));
                        if let Some(e) = edit.as_mut() {
                            let resp = ui.add(
                                TextEdit::singleline(&mut e.buffer)
                                    .font(mono_font(13.0))
                                    .desired_width(74.0)
                                    .min_size(Vec2::new(74.0, 26.0))
                                    .align(Align2::CENTER_CENTER)
                                    .frame(
                                        Frame::new()
                                            .fill(pal.elevated)
                                            .stroke(Stroke::new(1.0, pal.border))
                                            .corner_radius(CornerRadius::same(13))
                                            .inner_margin(Margin::symmetric(8, 2)),
                                    )
                                    .margin(Margin::symmetric(4, 3)),
                            );
                            if e.just_opened {
                                resp.request_focus();
                                e.just_opened = false;
                            }
                            if escape_pressed {
                                cancel = true;
                            } else if resp.lost_focus() || (enter_pressed && resp.has_focus()) {
                                commit = true;
                            }
                            if !unit.is_empty() {
                                ui.label(RichText::new(unit).size(12.0).color(pal.text_dim));
                            }
                        }
                        if cancel {
                            *edit = None;
                        } else if commit {
                            if let Some(e) = edit.as_ref() {
                                if commit_slider_text(value, &e.buffer, &e.initial, &range) {
                                    *changed = true;
                                }
                            }
                            *edit = None;
                        }
                    } else {
                        let value_text = format_value(*value, decimals);
                        let mut text = value_text.clone();
                        if !unit.is_empty() {
                            text.push(' ');
                            text.push_str(unit);
                        }
                        if badge_button(ui, pal, &text, true).clicked() {
                            *edit = Some(SliderEdit {
                                id: id.to_string(),
                                buffer: value_text.clone(),
                                initial: value_text,
                                just_opened: true,
                            });
                        }
                    }
                });
            });
            if !desc.is_empty() {
                ui.add_space(1.0);
                ui.label(RichText::new(desc).size(12.0).color(pal.text_dim));
            }
            ui.add_space(4.0);
            let mut local_changed = false;
            m3_slider(
                ui,
                pal,
                animations,
                id,
                value,
                range,
                step,
                &mut local_changed,
            );
            if local_changed {
                *changed = true;
            }
            ui.add_space(8.0);
        });
    });
}

fn segmented_control(
    ui: &mut Ui,
    pal: &Palette,
    id_salt: &'static str,
    options: &[(&'static str, &str)],
    selected: &str,
) -> Option<&'static str> {
    let mut picked = None;
    let width = ui.available_width();
    let n = options.len().max(1);
    let height = 38.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(19), pal.elevated);
    let seg_w = (rect.width() - 8.0) / n as f32;
    for (i, (value, label)) in options.iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(rect.left() + 4.0 + i as f32 * seg_w, rect.top() + 4.0),
            Vec2::new(seg_w, height - 8.0),
        );
        let resp = ui
            .interact(
                seg,
                ui.scope_id().with(("segment", id_salt, *value)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let is_selected = *value == selected;
        if resp.clicked() {
            picked = Some(*value);
        }
        let hovered = resp.hovered();
        if is_selected {
            painter.rect_filled(seg, CornerRadius::same(15), pal.accent);
        } else if hovered {
            painter.rect_filled(seg, CornerRadius::same(15), pal.hover);
        }
        let color = if is_selected {
            pal.on_accent
        } else if hovered {
            pal.text
        } else {
            pal.text_dim
        };
        painter.text(
            seg.center(),
            Align2::CENTER_CENTER,
            *label,
            semibold_font(13.0),
            color,
        );
    }
    picked
}

/// Compact animated `RU | EN` monochrome pill for the top-right header corner.
fn lang_pill(ui: &mut Ui, pal: &Palette, animations: bool, lang: &mut Lang) -> bool {
    let width = 92.0;
    let height = 32.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let ctx = ui.ctx().clone();
    let t = tween(
        &ctx,
        ui.scope_id().with("lang_pill"),
        if *lang == Lang::En { 1.0 } else { 0.0 },
        0.28,
        animations,
        Ease::Spring,
    );
    let painter = ui.painter().clone();
    painter.rect_filled(rect, CornerRadius::same(16), pal.elevated);
    painter.rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    let half = (rect.width() - 6.0) * 0.5;
    let pill_left = rect.left() + 3.0 + t.clamp(0.0, 1.0) * half;
    let pill = Rect::from_min_size(
        Pos2::new(pill_left, rect.top() + 3.0),
        Vec2::new(half, rect.height() - 6.0),
    );
    painter.rect_filled(pill, CornerRadius::same(13), pal.accent);
    let mut changed = false;
    for (i, (code, label)) in [("ru", "RU"), ("en", "EN")].into_iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(rect.left() + 3.0 + i as f32 * half, rect.top()),
            Vec2::new(half, rect.height()),
        );
        let resp = ui
            .interact(seg, ui.scope_id().with(("lang_seg", code)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            let new_lang = if i == 0 { Lang::Ru } else { Lang::En };
            if new_lang != *lang {
                *lang = new_lang;
                changed = true;
            }
        }
        let active = (*lang == Lang::Ru && i == 0) || (*lang == Lang::En && i == 1);
        let color = if active {
            pal.on_accent
        } else if resp.hovered() {
            pal.text
        } else {
            pal.text_dim
        };
        painter.text(
            seg.center(),
            Align2::CENTER_CENTER,
            label,
            semibold_font(12.5),
            color,
        );
    }
    changed
}

// ---------------------------------------------------------------------------
// Editor helper bound to Config + slider edit state
// ---------------------------------------------------------------------------

trait SliderInt: Copy {
    fn to_slider_f32(self) -> f32;
    fn from_slider_f32(value: f32) -> Self;
}

macro_rules! impl_slider_int {
    ($($t:ty),+ $(,)?) => {
        $(
            impl SliderInt for $t {
                fn to_slider_f32(self) -> f32 {
                    self as f32
                }
                fn from_slider_f32(value: f32) -> Self {
                    value.round().max(0.0) as $t
                }
            }
        )+
    };
}
impl_slider_int!(u8, u16, u32, u64);

struct Editor<'a> {
    cfg: &'a mut Config,
    edit: &'a mut Option<SliderEdit>,
    animations: bool,
    dirty: &'a mut bool,
}

impl<'a> Editor<'a> {
    fn mark(&mut self) {
        *self.dirty = true;
    }

    fn toggle<F: FnOnce(&mut Config) -> &mut bool>(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        id: &'static str,
        title: &str,
        desc: &str,
        get: F,
    ) {
        let Editor {
            cfg,
            animations,
            dirty,
            ..
        } = self;
        let mut changed = false;
        let field = get(&mut **cfg);
        let mut local = *field;
        ui.push_id(("toggle_row", id), |ui| {
            Frame::new()
                .fill(pal.elevated)
                .corner_radius(14)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(title)
                                    .size(14.0)
                                    .family(semibold_family())
                                    .color(pal.text),
                            );
                            if !desc.is_empty() {
                                ui.label(RichText::new(desc).size(12.0).color(pal.text_dim));
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if m3_toggle(ui, pal, *animations, id, &mut local).changed() {
                                changed = true;
                            }
                        });
                    });
                });
        });
        if changed {
            *field = local;
            **dirty = true;
        }
        ui.add_space(6.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn f32<F: FnOnce(&mut Config) -> &mut f32>(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        id: &'static str,
        title: &str,
        desc: &str,
        get: F,
        range: std::ops::RangeInclusive<f32>,
        step: f32,
        decimals: usize,
        unit: &str,
    ) {
        let Editor {
            cfg,
            edit,
            animations,
            dirty,
        } = self;
        let field = get(&mut **cfg);
        let mut value = *field;
        let mut changed = false;
        slider_row(
            ui,
            pal,
            *animations,
            edit,
            id,
            title,
            desc,
            &mut value,
            range,
            step,
            decimals,
            unit,
            &mut changed,
        );
        if changed {
            *field = value;
            **dirty = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn scaled<F: FnOnce(&mut Config) -> &mut f32>(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        id: &'static str,
        title: &str,
        desc: &str,
        get: F,
        factor: f32,
        display_range: std::ops::RangeInclusive<f32>,
        step: f32,
        decimals: usize,
        unit: &str,
    ) {
        let Editor {
            cfg,
            edit,
            animations,
            dirty,
        } = self;
        let field = get(&mut **cfg);
        let mut value = *field * factor;
        let mut changed = false;
        slider_row(
            ui,
            pal,
            *animations,
            edit,
            id,
            title,
            desc,
            &mut value,
            display_range,
            step,
            decimals,
            unit,
            &mut changed,
        );
        if changed {
            *field = value / factor;
            **dirty = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn percent<F: FnOnce(&mut Config) -> &mut f32>(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        id: &'static str,
        title: &str,
        desc: &str,
        get: F,
        range: std::ops::RangeInclusive<f32>,
        step: f32,
    ) {
        self.scaled(ui, pal, id, title, desc, get, 100.0, range, step, 0, "%");
    }

    #[allow(clippy::too_many_arguments)]
    fn int<F: FnOnce(&mut Config) -> &mut T, T>(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        id: &'static str,
        title: &str,
        desc: &str,
        get: F,
        range: std::ops::RangeInclusive<f32>,
        unit: &str,
    ) where
        T: SliderInt,
    {
        let Editor {
            cfg,
            edit,
            animations,
            dirty,
        } = self;
        let field = get(&mut **cfg);
        let mut value = field.to_slider_f32();
        let mut changed = false;
        slider_row(
            ui,
            pal,
            *animations,
            edit,
            id,
            title,
            desc,
            &mut value,
            range,
            1.0,
            0,
            unit,
            &mut changed,
        );
        if changed {
            *field = T::from_slider_f32(value);
            **dirty = true;
        }
    }
}

// ---------------------------------------------------------------------------
// Presets and validation helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Preset {
    Default,
    DryTrack,
    DriftGravel,
    SmoothComfort,
}

const PRESETS: [Preset; 4] = [
    Preset::Default,
    Preset::DryTrack,
    Preset::DriftGravel,
    Preset::SmoothComfort,
];

fn preset_label(s: &S, preset: Preset) -> &'static str {
    match preset {
        Preset::Default => s.preset_default,
        Preset::DryTrack => s.preset_dry,
        Preset::DriftGravel => s.preset_drift,
        Preset::SmoothComfort => s.preset_comfort,
    }
}

fn carry_connection_and_ui(base: &Config, c: &mut Config) {
    c.bind_addr = base.bind_addr.clone();
    c.send_rate_hz = base.send_rate_hz;
    c.watchdog_ms = base.watchdog_ms;
    c.keepalive_ms = base.keepalive_ms;
    c.hid_min_delta = base.hid_min_delta;
    c.log_file = base.log_file;
    c.vid = base.vid;
    c.pid = base.pid;
    c.report_id = base.report_id;
    c.with_checksum = base.with_checksum;
    c.ui_theme = base.ui_theme.clone();
    c.ui_font = base.ui_font.clone();
    c.ui_lang = base.ui_lang.clone();
    c.ui_scale_percent = base.ui_scale_percent;
    c.ui_animations = base.ui_animations;
}

/// Builds a preset from the calibrated Default baseline, keeping connection and
/// GUI preferences from `base`. Transport, network and UI fields are never
/// changed by a tuning preset.
fn preset_config(base: &Config, preset: Preset) -> Config {
    let mut c = Config::default();
    carry_connection_and_ui(base, &mut c);
    match preset {
        Preset::Default => {
            // Config::default() is the calibrated Default / «Основной» preset.
        }
        Preset::DryTrack => {
            // config.sport.json: no software smoothing, crisp 6.5 Hz limiter pulse,
            // higher caps, sharper wheelspin/suspension, no ABS pulse.
            // Fields changed in Config::default() are pinned to their old preset values.
            c.slip_deadzone = 0.9;
            c.rt_slip_full = 6.0;
            c.rpm_start_ratio = 0.9;
            c.rpm_full_ratio = 0.95;
            c.rpm_rt_max = 45;
            c.rpm_pulse_hz = 6.5;
            c.shift_pulse_strength = 90;
            c.shift_pulse_ms = 70;
            c.lt_max = 110;
            c.rt_max = 90;
            c.rt_min_active = 8;
            c.rt_gamma = 1.0;
            c.lt_attack = 1.0;
            c.lt_release = 1.0;
            c.lt_slew_up = 255.0;
            c.lt_abs_pulse_hz = 0.0;
            c.rt_attack = 1.0;
            c.rt_release = 1.0;
            c.rt_slew_up = 255.0;
            c.drift_side_balance = 0.8;
            c.grip_rumble_gain = 0.4;
            c.grip_impact_gain = 1.2;
            c.grip_attack = 1.0;
            c.grip_release = 1.0;
            c.grip_slip_deadzone = 1.0;
            c.grip_slip_full = 8.0;
            c.grip_slip_gain = 0.7;
        }
        Preset::DriftGravel => {
            // config.drift.json: wide slip range, strong side-to-side drift,
            // boosted RT/grip ceilings and firmer shift kick.
            // Fields changed in Config::default() are pinned to their old preset values.
            c.rt_slip_full = 30.0;
            c.rpm_start_ratio = 0.86;
            c.rpm_full_ratio = 0.95;
            c.rpm_rt_max = 30;
            c.rpm_pulse_hz = 0.0;
            c.shift_pulse_strength = 100;
            c.shift_pulse_ms = 80;
            c.rt_max = 120;
            c.rt_min_active = 8;
            c.rt_gamma = 0.7;
            c.rt_release = 1.0;
            c.drift_side_balance = 0.9;
            c.grip_max = 225;
            c.grip_gamma = 0.85;
            c.grip_rumble_gain = 0.3;
            c.grip_slip_deadzone = 2.0;
            c.grip_slip_full = 35.0;
            c.grip_slip_gain = 0.95;
        }
        Preset::SmoothComfort => {
            // config.comfort.json: lower ceilings, redline/shift pulse off,
            // softer LT envelope and impacts, moderate road rumble.
            // Fields changed in Config::default() are pinned to their old preset values.
            c.lt_slip_full = 6.0;
            c.rt_slip_full = 18.0;
            c.rpm_enabled = false;
            c.rpm_start_ratio = 0.86;
            c.rpm_full_ratio = 0.95;
            c.rpm_rt_max = 55;
            c.rpm_pulse_hz = 0.0;
            c.shift_pulse_enabled = false;
            c.shift_pulse_strength = 75;
            c.shift_pulse_ms = 80;
            c.crash_grip_max = 170;
            c.lt_max = 65;
            c.rt_max = 55;
            c.rt_min_active = 8;
            c.rt_gamma = 1.0;
            c.rt_release = 1.0;
            c.lt_attack = 0.5;
            c.lt_release = 0.22;
            c.lt_slew_up = 28.0;
            c.lt_abs_pulse_hz = 0.0;
            c.grip_max = 140;
            c.grip_rumble_gain = 0.4;
            c.grip_impact_gain = 1.0;
            c.grip_release = 0.14;
            c.grip_slip_full = 25.0;
        }
    }
    c.sanitized()
}

fn tuning_only(config: &Config) -> Config {
    let mut c = config.clone();
    c.bind_addr.clear();
    c.send_rate_hz = 0;
    c.watchdog_ms = 0;
    c.keepalive_ms = 0;
    c.hid_min_delta = 0;
    c.log_file = false;
    c.vid = 0;
    c.pid = 0;
    c.report_id = 0;
    c.with_checksum = false;
    c.ui_theme.clear();
    c.ui_font.clear();
    c.ui_lang.clear();
    c.ui_scale_percent = 0;
    c.ui_animations = false;
    c
}

/// Field-wise comparison with a small tolerance for `f32` values, so JSON
/// round-trips / rounding noise (0.36 -> 0.35999998, 1.3 -> 1.3000001) still
/// detect the active preset. Non-float fields are compared exactly.
fn tuning_approx_eq(a: &Config, b: &Config, eps: f32) -> bool {
    let close = |x: f32, y: f32| (x - y).abs() <= eps;
    a.bind_addr == b.bind_addr
        && a.send_rate_hz == b.send_rate_hz
        && close(a.brake_deadzone, b.brake_deadzone)
        && close(a.throttle_deadzone, b.throttle_deadzone)
        && close(a.slip_deadzone, b.slip_deadzone)
        && close(a.lt_slip_full, b.lt_slip_full)
        && close(a.rt_slip_full, b.rt_slip_full)
        && a.rpm_enabled == b.rpm_enabled
        && close(a.rpm_start_ratio, b.rpm_start_ratio)
        && close(a.rpm_full_ratio, b.rpm_full_ratio)
        && a.rpm_rt_max == b.rpm_rt_max
        && close(a.rpm_pulse_hz, b.rpm_pulse_hz)
        && close(a.rpm_pulse_depth, b.rpm_pulse_depth)
        && a.rpm_pulse_shape == b.rpm_pulse_shape
        && close(a.rpm_pulse_duty, b.rpm_pulse_duty)
        && a.shift_pulse_enabled == b.shift_pulse_enabled
        && a.shift_pulse_strength == b.shift_pulse_strength
        && a.shift_pulse_ms == b.shift_pulse_ms
        && a.top_speed_enabled == b.top_speed_enabled
        && close(a.top_speed_start_kmh, b.top_speed_start_kmh)
        && close(a.top_speed_full_kmh, b.top_speed_full_kmh)
        && a.top_speed_gain == b.top_speed_gain
        && a.top_speed_target == b.top_speed_target
        && a.top_speed_limiter_boost == b.top_speed_limiter_boost
        && a.crash_enabled == b.crash_enabled
        && close(a.crash_accel_threshold, b.crash_accel_threshold)
        && close(a.crash_accel_full, b.crash_accel_full)
        && a.crash_grip_max == b.crash_grip_max
        && a.crash_hold_ms == b.crash_hold_ms
        && a.crash_decay_ms == b.crash_decay_ms
        && close(a.crash_impact_threshold, b.crash_impact_threshold)
        && close(a.crash_side_balance, b.crash_side_balance)
        && a.lt_enabled == b.lt_enabled
        && a.rt_slip_enabled == b.rt_slip_enabled
        && a.lt_max == b.lt_max
        && a.rt_max == b.rt_max
        && a.lt_min_active == b.lt_min_active
        && close(a.lt_gamma, b.lt_gamma)
        && close(a.lt_attack, b.lt_attack)
        && close(a.lt_release, b.lt_release)
        && close(a.lt_slew_up, b.lt_slew_up)
        && close(a.lt_abs_pulse_hz, b.lt_abs_pulse_hz)
        && close(a.lt_abs_pulse_depth, b.lt_abs_pulse_depth)
        && a.lt_abs_pulse_shape == b.lt_abs_pulse_shape
        && close(a.lt_abs_pulse_duty, b.lt_abs_pulse_duty)
        && a.rt_min_active == b.rt_min_active
        && close(a.rt_gamma, b.rt_gamma)
        && close(a.rt_attack, b.rt_attack)
        && close(a.rt_release, b.rt_release)
        && close(a.rt_slew_up, b.rt_slew_up)
        && a.rumble_enabled == b.rumble_enabled
        && a.impact_enabled == b.impact_enabled
        && a.drift_enabled == b.drift_enabled
        && close(a.rumble_min_speed_kmh, b.rumble_min_speed_kmh)
        && close(a.drift_side_balance, b.drift_side_balance)
        && a.spawn_ignore_ms == b.spawn_ignore_ms
        && a.grip_max == b.grip_max
        && a.grip_min_active == b.grip_min_active
        && close(a.grip_gamma, b.grip_gamma)
        && close(a.grip_deadzone, b.grip_deadzone)
        && close(a.grip_gain, b.grip_gain)
        && close(a.grip_rumble_gain, b.grip_rumble_gain)
        && close(a.grip_impact_gain, b.grip_impact_gain)
        && close(a.impact_full_m, b.impact_full_m)
        && close(a.grip_attack, b.grip_attack)
        && close(a.grip_release, b.grip_release)
        && close(a.grip_slip_deadzone, b.grip_slip_deadzone)
        && close(a.grip_slip_full, b.grip_slip_full)
        && close(a.grip_slip_gain, b.grip_slip_gain)
        && a.watchdog_ms == b.watchdog_ms
        && a.keepalive_ms == b.keepalive_ms
        && a.hid_min_delta == b.hid_min_delta
        && a.log_file == b.log_file
        && a.vid == b.vid
        && a.pid == b.pid
        && a.report_id == b.report_id
        && a.with_checksum == b.with_checksum
        && a.ui_theme == b.ui_theme
        && a.ui_font == b.ui_font
        && a.ui_lang == b.ui_lang
        && a.ui_scale_percent == b.ui_scale_percent
        && a.ui_animations == b.ui_animations
}

fn detect_preset(config: &Config) -> Option<Preset> {
    let current = tuning_only(&config.clone().sanitized());
    PRESETS.into_iter().find(|preset| {
        let candidate = tuning_only(&preset_config(config, *preset));
        tuning_approx_eq(&candidate, &current, 1e-4)
    })
}

fn validate_bind_addr(text: &str, lang: Lang) -> Result<String, String> {
    let en = lang.is_en();
    let trimmed = text.trim();
    let addr: std::net::SocketAddr = trimmed.parse().map_err(|e| {
        if en {
            format!("Expected IP:port (for example 127.0.0.1:20440): {e}")
        } else {
            format!("Нужен адрес вида IP:порт (например 127.0.0.1:20440): {e}")
        }
    })?;
    if addr.port() == 0 {
        return Err(if en {
            "Port 0 is not valid — use for example 127.0.0.1:20440".to_string()
        } else {
            "Порт 0 не подходит — укажите, например, 127.0.0.1:20440".to_string()
        });
    }
    if (5200..=5300).contains(&addr.port()) {
        return Err(if en {
            "Ports 5200–5300 are used by Forza Horizon 6 itself — choose 20440 or another free port"
                .to_string()
        } else {
            "Порт 5200–5300 занят самой Forza Horizon 6 — выберите 20440 или другой свободный порт"
                .to_string()
        });
    }
    Ok(trimmed.to_string())
}

fn parse_hex_u16(text: &str, lang: Lang) -> Result<u16, String> {
    let en = lang.is_en();
    let t = text.trim();
    let hex = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    if hex.is_empty() {
        return Err(if en {
            "Empty value".to_string()
        } else {
            "Пустое значение".to_string()
        });
    }
    let value = u16::from_str_radix(hex, 16).map_err(|_| {
        if en {
            format!("“{t}” is not a hex number (example: 37D7)")
        } else {
            format!("«{t}» — не hex-число (пример: 37D7)")
        }
    })?;
    if value == 0 {
        return Err(if en {
            "ID cannot be 0000".to_string()
        } else {
            "ID не может быть 0000".to_string()
        });
    }
    Ok(value)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LogFilter {
    All,
    Events,
    Errors,
}

fn log_matches(line: &str, filter: LogFilter) -> bool {
    match filter {
        LogFilter::All => true,
        LogFilter::Events => {
            if line.contains("[warn]") || line.contains("[error]") {
                return false;
            }
            [
                "[race]", "[hid]", "[safety]", "[config]", "[exit]", "[test]", "[mock]", "[udp]",
                "[dump]", "[cli]", "[log]",
            ]
            .iter()
            .any(|tag| line.contains(tag))
        }
        LogFilter::Errors => line.contains("[warn]") || line.contains("[error]"),
    }
}

fn parse_iface_num(hid_interface: &str) -> Option<i32> {
    hid_interface
        .strip_prefix("if=")
        .and_then(|rest| rest.split(" · ").next())
        .and_then(|num| num.trim().parse::<i32>().ok())
}

#[cfg(test)]
fn interface_short(iface_num: Option<i32>, lang: Lang) -> String {
    match iface_num {
        Some(n) if lang.is_en() => format!("Interface #{n}"),
        Some(n) => format!("Интерфейс #{n}"),
        None => "HID".to_string(),
    }
}

// ---------------------------------------------------------------------------
// Application state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Main,
    Debug,
    Settings,
}

impl Tab {
    fn index(self) -> usize {
        match self {
            Tab::Main => 0,
            Tab::Debug => 1,
            Tab::Settings => 2,
        }
    }
}

/// In-flight "Apply address" request: the working `config.bind_addr` is only
/// replaced after the worker confirms the new socket is really bound.
struct PendingBind {
    addr: String,
    baseline_error: Option<String>,
    baseline_last_error: Option<String>,
    since: Instant,
}

fn backup_config_path() -> std::path::PathBuf {
    let mut path = config_path();
    path.set_file_name("config.json.bak");
    path
}

struct GuiApp {
    runtime: RuntimeHandle,
    config: Config,
    snapshot: RuntimeSnapshot,
    seen_config_rev: u64,

    tab: Tab,
    tab_started: f64,
    tab_dir: f32,
    open_sections: HashSet<&'static str>,
    section_heights: HashMap<&'static str, f32>,
    slider_edit: Option<SliderEdit>,

    config_dirty: bool,
    config_pending_since: Option<Instant>,

    logs: Vec<String>,
    last_log_poll: Instant,
    seen_log_revision: u64,
    pause_scroll: bool,
    log_filter: LogFilter,

    bind_draft: String,
    bind_draft_error: Option<String>,
    pending_bind: Option<PendingBind>,
    vid_draft: String,
    pid_draft: String,
    hid_draft_error: Option<String>,

    previous_preset_config: Option<Config>,

    applied_theme: String,
    applied_font: String,
    applied_scale: u32,
    toast: Option<(String, Instant)>,
    finalized: bool,
}

impl GuiApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.set_style_of(egui::Theme::Dark, mono_style(true));
        ctx.set_style_of(egui::Theme::Light, mono_style(false));

        let runtime = RuntimeHandle::spawn();
        let config = config::load(&config_path())
            .unwrap_or_else(|_| Config::default())
            .sanitized();
        apply_fonts(ctx, &config.ui_font);
        let theme = if config.ui_theme == "light" {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        };
        ctx.set_theme(theme);
        ctx.set_zoom_factor(config.ui_scale_percent as f32 / 100.0);

        let now = ctx.input(|i| i.time);
        let mut open_sections = HashSet::new();
        open_sections.insert("power");
        let snapshot = runtime.snapshot();
        Self {
            bind_draft: config.bind_addr.clone(),
            vid_draft: format!("{:04X}", config.vid),
            pid_draft: format!("{:04X}", config.pid),
            applied_theme: config.ui_theme.clone(),
            applied_font: config.ui_font.clone(),
            applied_scale: config.ui_scale_percent,
            seen_config_rev: snapshot.config_rev,
            runtime,
            config,
            snapshot,
            tab: Tab::Main,
            tab_started: now - 10.0,
            tab_dir: 1.0,
            open_sections,
            section_heights: HashMap::new(),
            slider_edit: None,
            config_dirty: false,
            config_pending_since: None,
            logs: Vec::new(),
            last_log_poll: Instant::now() - Duration::from_secs(10),
            seen_log_revision: u64::MAX,
            pause_scroll: false,
            log_filter: LogFilter::All,
            bind_draft_error: None,
            pending_bind: None,
            hid_draft_error: None,
            previous_preset_config: None,
            toast: None,
            finalized: false,
        }
    }

    fn lang(&self) -> Lang {
        Lang::from_config(&self.config.ui_lang)
    }

    fn palette(&self) -> Palette {
        if self.config.ui_theme == "light" {
            Palette::light_mono()
        } else {
            Palette::dark_mono()
        }
    }

    fn apply_prefs_if_needed(&mut self, ctx: &egui::Context) {
        let theme_key = if self.config.ui_theme == "light" {
            "light"
        } else {
            "dark"
        };
        if self.applied_theme != theme_key {
            ctx.set_theme(if theme_key == "light" {
                egui::Theme::Light
            } else {
                egui::Theme::Dark
            });
            self.applied_theme = theme_key.to_string();
        }
        if self.applied_font != self.config.ui_font {
            apply_fonts(ctx, &self.config.ui_font);
            self.applied_font = self.config.ui_font.clone();
        }
        if self.applied_scale != self.config.ui_scale_percent {
            ctx.set_zoom_factor(self.config.ui_scale_percent as f32 / 100.0);
            self.applied_scale = self.config.ui_scale_percent;
        }
    }

    fn set_toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    fn send_config_now(&mut self) {
        self.config_pending_since = None;
        let mut clean = self.config.clone().sanitized();
        // Keep an in-flight address request attached to live slider edits.
        if let Some(pending) = &self.pending_bind {
            clean.bind_addr = pending.addr.clone();
        }
        self.runtime.apply_config(clean);
    }

    fn save_config_now(&mut self) {
        let lang = self.lang();
        let s = S::get(lang);
        let clean = self.config.clone().sanitized();
        match config::save(&config_path(), &clean) {
            Ok(()) => {
                self.config = clean.clone();
                // Notify the worker about our own write so its watcher does not
                // treat the fresh file as an external edit.
                self.runtime.config_saved(clean);
                self.config_pending_since = None;
                vader5_fh6_haptics::log_info!(
                    "[config] config.json сохранён из GUI: {}",
                    config_path().display()
                );
                self.set_toast(s.toast_saved);
            }
            Err(e) => {
                vader5_fh6_haptics::log_error!("[config] не удалось сохранить config.json: {e}");
                self.set_toast(s.save_error_toast(&e));
            }
        }
    }

    fn use_loaded_config(&mut self, loaded: Config) {
        self.config = loaded.sanitized();
        self.bind_draft = self.config.bind_addr.clone();
        self.vid_draft = format!("{:04X}", self.config.vid);
        self.pid_draft = format!("{:04X}", self.config.pid);
        self.bind_draft_error = None;
        self.hid_draft_error = None;
        self.pending_bind = None;
        self.slider_edit = None;
        self.config_pending_since = None;
        self.config_dirty = false;
    }

    fn reload_config_from_file(&mut self) {
        let lang = self.lang();
        let s = S::get(lang);
        match config::load(&config_path()) {
            Ok(loaded) => {
                self.use_loaded_config(loaded);
                self.runtime.apply_config(self.config.clone());
                self.set_toast(s.toast_reloaded);
                vader5_fh6_haptics::log_info!("[config] config.json перечитан из GUI");
            }
            Err(e) => {
                self.set_toast(s.load_error_toast(&e));
                vader5_fh6_haptics::log_warn!("[config] загрузка из GUI не удалась: {e}");
            }
        }
    }

    /// Picks up a config the worker re-read from disk (external editor).
    fn sync_from_snapshot(&mut self) {
        if self.snapshot.config_rev == self.seen_config_rev {
            return;
        }
        self.seen_config_rev = self.snapshot.config_rev;
        if let Some(cfg) = self.snapshot.synced_config.clone() {
            self.use_loaded_config(cfg);
            self.previous_preset_config = None;
            vader5_fh6_haptics::log_info!("[config] конфиг обновлён из файла (внешние изменения)");
        }
    }

    /// Confirms or rejects an in-flight "Apply address" request from snapshots.
    fn process_pending_bind(&mut self) {
        let Some(pending) = self.pending_bind.as_ref() else {
            return;
        };
        let addr = pending.addr.clone();
        let snap = &self.snapshot;
        let confirmed = snap.bind_error.is_none()
            && snap.bind_addr == addr
            && snap.bound_addr.as_deref() == Some(addr.as_str());
        if confirmed {
            self.pending_bind = None;
            self.config.bind_addr = addr.clone();
            self.bind_draft = addr;
            self.bind_draft_error = None;
            let s = S::get(self.lang());
            self.set_toast(s.toast_addr_applied);
            return;
        }
        let failed = snap.bind_error.is_some()
            && snap.bind_addr != addr
            && (snap.bind_error != pending.baseline_error
                || snap.last_error != pending.baseline_last_error);
        let timed_out = pending.since.elapsed() >= Duration::from_secs(3);
        if failed || timed_out {
            // Keep the working bind_addr and the user's draft text for correction.
            self.pending_bind = None;
        }
    }

    fn remember_for_undo(&mut self) {
        let previous = self.config.clone().sanitized();
        let bak = backup_config_path();
        match config::save(&bak, &previous) {
            Ok(()) => vader5_fh6_haptics::log_info!(
                "[config] резервная копия сохранена: {}",
                bak.display()
            ),
            Err(e) => vader5_fh6_haptics::log_warn!(
                "[config] не удалось сохранить {}: {e}",
                bak.display()
            ),
        }
        self.previous_preset_config = Some(previous);
    }

    fn apply_preset(&mut self, preset: Preset) {
        let lang = self.lang();
        let s = S::get(lang);
        let current = self.config.clone().sanitized();
        let next = preset_config(&current, preset);
        if next != current {
            self.remember_for_undo();
        }
        self.config = next;
        self.send_config_now();
        let label = preset_label(s, preset);
        self.set_toast(s.preset_toast(label));
    }

    fn reset_to_default_preset(&mut self) {
        let lang = self.lang();
        let s = S::get(lang);
        let current = self.config.clone().sanitized();
        let next = preset_config(&current, Preset::Default);
        if next != current {
            self.remember_for_undo();
        }
        self.config = next;
        self.send_config_now();
        self.set_toast(s.toast_reset);
    }

    fn reset_all_defaults(&mut self) {
        let lang = self.lang();
        let s = S::get(lang);
        let mut next = Config::default();
        next.ui_theme = self.config.ui_theme.clone();
        next.ui_font = self.config.ui_font.clone();
        next.ui_lang = self.config.ui_lang.clone();
        next.ui_scale_percent = self.config.ui_scale_percent;
        next.ui_animations = self.config.ui_animations;
        let next = next.sanitized();
        if next != self.config.clone().sanitized() {
            self.remember_for_undo();
        }
        self.config = next;
        self.bind_draft = self.config.bind_addr.clone();
        self.vid_draft = format!("{:04X}", self.config.vid);
        self.pid_draft = format!("{:04X}", self.config.pid);
        self.bind_draft_error = None;
        self.hid_draft_error = None;
        self.pending_bind = None;
        self.slider_edit = None;
        self.config_dirty = false;
        self.send_config_now();
        self.set_toast(s.toast_reset);
    }

    fn undo_preset_change(&mut self) {
        let Some(previous) = self.previous_preset_config.take() else {
            return;
        };
        let s = S::get(self.lang());
        self.config = previous.sanitized();
        self.bind_draft = self.config.bind_addr.clone();
        self.vid_draft = format!("{:04X}", self.config.vid);
        self.pid_draft = format!("{:04X}", self.config.pid);
        self.bind_draft_error = None;
        self.hid_draft_error = None;
        self.pending_bind = None;
        self.slider_edit = None;
        self.config_dirty = false;
        self.send_config_now();
        self.set_toast(s.toast_undo);
    }

    fn finalize(&mut self) {
        if self.finalized {
            return;
        }
        self.finalized = true;
        // Pick up a config the worker re-read from disk just before exit.
        self.snapshot = self.runtime.snapshot();
        self.sync_from_snapshot();
        // Stop the worker (sends 0,0,0,0 and saves its config), then save the
        // latest GUI config as the final word.
        self.runtime.shutdown();
        let clean = self.config.clone().sanitized();
        let path = config_path();
        // The worker already saved its copy; skip a redundant rewrite when the
        // file on disk already matches the final GUI config.
        let already_saved = config::load(&path)
            .map(|saved| saved == clean)
            .unwrap_or(false);
        if !already_saved {
            match config::save_on_exit(&path, &clean) {
                Ok(true) => {}
                Ok(false) => vader5_fh6_haptics::log_warn!(
                    "[exit] {} не читается (ошибка в JSON?), файл не перезаписан",
                    path.display()
                ),
                Err(e) => vader5_fh6_haptics::log_error!(
                    "[exit] не удалось сохранить config.json при выходе: {e}"
                ),
            }
        }
    }
}

impl Drop for GuiApp {
    fn drop(&mut self) {
        self.finalize();
    }
}

// ---------------------------------------------------------------------------
// Visual building blocks
// ---------------------------------------------------------------------------

fn metric_tile(ui: &mut Ui, pal: &Palette, label: &str, value: &str, sub: &str) {
    Frame::new()
        .fill(pal.elevated)
        .corner_radius(16)
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(label)
                    .size(11.5)
                    .family(semibold_family())
                    .color(pal.text_dim),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(value)
                    .size(18.0)
                    .family(semibold_family())
                    .color(pal.text),
            );
            if !sub.is_empty() {
                ui.add_space(1.0);
                ui.label(RichText::new(sub).size(11.5).color(pal.text_dim));
            }
        });
}

fn compact_metric(ui: &mut Ui, pal: &Palette, label: &str, value: &str) {
    Frame::new()
        .fill(pal.elevated)
        .corner_radius(14)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(label)
                    .size(11.0)
                    .family(semibold_family())
                    .color(pal.text_dim),
            );
            ui.label(
                RichText::new(value)
                    .size(14.5)
                    .family(FontFamily::Monospace)
                    .color(pal.text),
            );
        });
}

fn motor_bar(
    ui: &mut Ui,
    pal: &Palette,
    animations: bool,
    id_salt: &'static str,
    label: &str,
    level: u8,
) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
    let id = ui.scope_id().with(("motor_bar", id_salt));
    let target = level as f32 / 255.0;
    let anim = if animations {
        tween(ui.ctx(), id, target, 0.32, animations, Ease::OutCubic).clamp(0.0, 1.0)
    } else {
        target
    };
    let painter = ui.painter();
    let label_w = (width * 0.42).clamp(118.0, 150.0);
    let value_w = 92.0;
    painter.text(
        Pos2::new(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        semibold_font(13.5),
        pal.text,
    );
    let track_rect = Rect::from_min_max(
        Pos2::new(rect.left() + label_w, rect.center().y - 5.0),
        Pos2::new(rect.right() - value_w, rect.center().y + 5.0),
    );
    painter.rect_filled(track_rect, CornerRadius::same(5), pal.track);
    let fill_w = (track_rect.width() * anim).max(if level > 0 { 5.0 } else { 0.0 });
    if level > 0 || anim > 0.01 {
        let fill = Rect::from_min_size(
            track_rect.min,
            Vec2::new(fill_w.min(track_rect.width()), track_rect.height()),
        );
        painter.rect_filled(fill, CornerRadius::same(5), pal.accent);
        if level > 0 {
            let tip = Pos2::new(fill.right().min(track_rect.right()), track_rect.center().y);
            painter.circle_filled(
                tip,
                8.0,
                with_alpha(pal.accent, if pal.dark { 40 } else { 30 }),
            );
            painter.circle_filled(tip, 5.0, pal.accent);
        }
    }
    let pct = (level as f32 / 255.0 * 100.0).round() as u32;
    painter.text(
        Pos2::new(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{pct}% · {level}"),
        mono_font(12.0),
        if level > 0 { pal.text } else { pal.text_dim },
    );
}

pub const ABOUT_GITHUB_URL: &str = "https://github.com/anquopen/vader5pro-fh6-haptics";
pub const ABOUT_AUTHOR: &str = "anquopen";

/// Opens a URL in the user's default browser without relying on optional eframe features.
fn open_external_url(url: &str) {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: *mut core::ffi::c_void,
                operation: *const u16,
                file: *const u16,
                parameters: *const u16,
                directory: *const u16,
                show_cmd: i32,
            ) -> *mut core::ffi::c_void;
        }
        fn wide(value: &str) -> Vec<u16> {
            OsStr::new(value)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        }
        let operation = wide("open");
        let target = wide(url);
        // SAFETY: both strings are NUL-terminated UTF-16 buffers alive for the call.
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1, // SW_SHOWNORMAL
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

fn about_kv_row(ui: &mut Ui, pal: &Palette, label: &str, value: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(108.0, 22.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            label,
            FontId::new(12.5, FontFamily::Proportional),
            pal.text_dim,
        );
        ui.label(
            RichText::new(value)
                .size(13.5)
                .family(semibold_family())
                .color(pal.text),
        );
    });
}

fn clickable_link(ui: &mut Ui, pal: &Palette, url: &str) -> bool {
    ui.add(
        Label::new(
            RichText::new(url)
                .size(12.5)
                .family(FontFamily::Monospace)
                .color(pal.text)
                .underline(),
        )
        .sense(Sense::click()),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}

/// Settings → About body. Returns `true` when the GitHub link was copied.
fn draw_about_content(ui: &mut Ui, pal: &Palette, s: &S) -> bool {
    let mut copied = false;
    Frame::new()
        .fill(pal.elevated)
        .corner_radius(16)
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (logo_rect, _) = ui.allocate_exact_size(Vec2::new(46.0, 46.0), Sense::hover());
                paint_brand_emblem(ui.painter(), logo_rect, pal);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(s.app_title)
                            .size(17.0)
                            .family(semibold_family())
                            .color(pal.text),
                    );
                    ui.label(
                        RichText::new(s.about_version())
                            .size(12.5)
                            .family(FontFamily::Monospace)
                            .color(pal.text_dim),
                    );
                });
            });
            ui.add_space(10.0);
            about_kv_row(ui, pal, s.about_author_label, ABOUT_AUTHOR);
            about_kv_row(ui, pal, s.about_license_label, s.about_license);
            ui.add_space(4.0);
            ui.add(
                Label::new(
                    RichText::new(s.about_fonts_note)
                        .size(12.0)
                        .color(pal.text_dim),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(s.about_github_label)
                        .size(12.5)
                        .color(pal.text_dim),
                );
                if clickable_link(ui, pal, ABOUT_GITHUB_URL) {
                    open_external_url(ABOUT_GITHUB_URL);
                }
                if chip_button(ui, pal, s.about_copy_link, false, false, true).clicked() {
                    ui.ctx().copy_text(ABOUT_GITHUB_URL.to_string());
                    copied = true;
                }
            });
        });
    copied
}

fn static_card(ui: &mut Ui, pal: &Palette, title: &str, subtitle: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(pal.card)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(20)
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(16.5)
                    .family(semibold_family())
                    .color(pal.text),
            );
            ui.label(RichText::new(subtitle).size(12.0).color(pal.text_dim));
            ui.add_space(8.0);
            let (divider, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(divider, 0, pal.border);
            ui.add_space(12.0);
            add(ui);
        });
    ui.add_space(10.0);
}

// ---------------------------------------------------------------------------
// Header, tabs, animated sections, status & motors
// ---------------------------------------------------------------------------

impl GuiApp {
    fn header(&mut self, ui: &mut Ui, pal: &Palette, lang: &mut Lang) {
        let s = S::get(*lang);
        ui.horizontal(|ui| {
            let (logo_rect, _) = ui.allocate_exact_size(Vec2::new(50.0, 50.0), Sense::hover());
            paint_brand_emblem(ui.painter(), logo_rect, pal);
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(s.app_title)
                        .size(22.0)
                        .family(semibold_family())
                        .color(pal.text),
                );
                ui.label(RichText::new(s.subtitle).size(12.5).color(pal.text_dim));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if lang_pill(ui, pal, self.config.ui_animations, lang) {
                    self.config.ui_lang = lang.code().to_string();
                    self.config_dirty = true;
                }
                if let Some((text, at)) = &self.toast {
                    if at.elapsed() < Duration::from_secs(3) {
                        Frame::new()
                            .fill(pal.elevated)
                            .corner_radius(100)
                            .inner_margin(Margin::symmetric(12, 6))
                            .stroke(Stroke::new(1.0, pal.border))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(text)
                                        .size(12.0)
                                        .family(semibold_family())
                                        .color(pal.text),
                                );
                            });
                    }
                }
                if self.config.ui_animations {
                    ui.ctx().request_repaint_after(Duration::from_millis(200));
                }
            });
        });
    }

    fn tabs(&mut self, ui: &mut Ui, pal: &Palette, s: &S) {
        let tabs = [
            (s.tab_main, Tab::Main),
            (s.tab_debug, Tab::Debug),
            (s.tab_settings, Tab::Settings),
        ];
        let width = ui.available_width();
        let height = 52.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), height));
        let painter = ui.painter().clone();
        painter.rect_filled(bar, CornerRadius::same(26), pal.elevated);
        painter.rect_stroke(
            bar,
            CornerRadius::same(26),
            Stroke::new(1.0, pal.border),
            StrokeKind::Inside,
        );

        let target_index = self.tab.index() as f32;
        let anim_index = if self.config.ui_animations {
            let raw = tween(
                ui.ctx(),
                ui.scope_id().with("tab_slide"),
                target_index,
                0.30,
                true,
                Ease::Spring,
            );
            raw.clamp(0.0, tabs.len() as f32 - 1.0)
        } else {
            target_index
        };
        let inner_left = bar.left() + 5.0;
        let inner_w = bar.width() - 10.0;
        let tab_w = inner_w / tabs.len() as f32;
        let pill = Rect::from_min_size(
            Pos2::new(inner_left + anim_index * tab_w, bar.top() + 5.0),
            Vec2::new(tab_w, bar.height() - 10.0),
        );
        painter.rect_filled(pill, CornerRadius::same(21), pal.accent);

        for (i, (label, tab)) in tabs.iter().enumerate() {
            let tab_rect = Rect::from_min_size(
                Pos2::new(inner_left + i as f32 * tab_w, bar.top() + 5.0),
                Vec2::new(tab_w, bar.height() - 10.0),
            );
            let resp = ui
                .interact(tab_rect, ui.scope_id().with(("tab_btn", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() && self.tab != *tab {
                let old = self.tab.index() as f32;
                let new = tab.index() as f32;
                self.tab = *tab;
                self.tab_dir = if new >= old { 1.0 } else { -1.0 };
                self.tab_started = ui.ctx().input(|inp| inp.time);
                ui.ctx().request_repaint();
            }
            let active = self.tab == *tab;
            let hovered = resp.hovered();
            if hovered && !active {
                painter.rect_filled(tab_rect, CornerRadius::same(21), pal.hover);
            }
            let color = if active {
                pal.on_accent
            } else if hovered {
                pal.text
            } else {
                pal.text_dim
            };
            painter.text(
                tab_rect.center(),
                Align2::CENTER_CENTER,
                *label,
                semibold_font(15.0),
                color,
            );
        }
    }

    fn section(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        id: &'static str,
        title: &str,
        subtitle: &str,
        add: impl FnOnce(&mut Ui, &mut Editor),
    ) {
        let is_open = self.open_sections.contains(id);
        let mut new_open = is_open;
        let animations = self.config.ui_animations;
        let ctx = ui.ctx().clone();
        let anim_id = ui.scope_id().with(("section_anim", id));
        let t = if animations {
            tween(
                &ctx,
                anim_id,
                if is_open { 1.0 } else { 0.0 },
                0.28,
                true,
                Ease::OutCubic,
            )
            .clamp(0.0, 1.0)
        } else if is_open {
            1.0
        } else {
            0.0
        };

        let config = &mut self.config;
        let slider_edit = &mut self.slider_edit;
        let config_dirty = &mut self.config_dirty;
        let heights = &mut self.section_heights;

        Frame::new()
            .fill(pal.card)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(20)
            .inner_margin(Margin::symmetric(18, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let width = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() {
                    new_open = !is_open;
                }
                let hovered = resp.hovered();
                if hovered {
                    ui.painter().rect_filled(
                        rect.expand2(Vec2::new(10.0, 4.0)),
                        CornerRadius::same(14),
                        with_alpha(pal.hover, if pal.dark { 120 } else { 160 }),
                    );
                }
                let painter = ui.painter();
                painter.text(
                    Pos2::new(rect.left() + 2.0, rect.center().y - 9.0),
                    Align2::LEFT_CENTER,
                    title,
                    semibold_font(15.5),
                    pal.text,
                );
                painter.text(
                    Pos2::new(rect.left() + 2.0, rect.center().y + 11.0),
                    Align2::LEFT_CENTER,
                    subtitle,
                    FontId::new(12.0, FontFamily::Proportional),
                    pal.text_dim,
                );

                // Animated chevron rotates smoothly through 180 degrees.
                let center = Pos2::new(rect.right() - 14.0, rect.center().y);
                let angle = t * std::f32::consts::PI;
                let half = 5.5;
                let stroke = Stroke::new(
                    2.0,
                    if hovered {
                        pal.text
                    } else {
                        mix(pal.text_dim, pal.text, t)
                    },
                );
                let p1 = Pos2::new(center.x - half, center.y - 2.0);
                let p2 = Pos2::new(center.x, center.y + 3.5);
                let p3 = Pos2::new(center.x + half, center.y - 2.0);
                let rot = |p: Pos2| -> Pos2 {
                    let dx = p.x - center.x;
                    let dy = p.y - center.y;
                    Pos2::new(
                        center.x + dx * angle.cos() - dy * angle.sin(),
                        center.y + dx * angle.sin() + dy * angle.cos(),
                    )
                };
                painter.line_segment([rot(p1), rot(p2)], stroke);
                painter.line_segment([rot(p2), rot(p3)], stroke);

                if is_open || t > 0.002 {
                    ui.add_space(4.0);
                    let (divider, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter()
                        .rect_filled(divider, 0, with_alpha(pal.border, (t * 255.0) as u8));
                    let start = ui.cursor().min;
                    let body_w = ui.available_width();
                    let base_clip = ui.clip_rect();
                    let cached_h = heights.get(id).copied().unwrap_or(160.0);
                    let clip_h = if t >= 0.999 {
                        10_000.0
                    } else {
                        (cached_h * t).max(0.0)
                    };
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_size(start, Vec2::new(body_w, 10_000.0)))
                            .layout(Layout::top_down(Align::LEFT)),
                    );
                    child.set_clip_rect(
                        base_clip.intersect(Rect::from_min_size(start, Vec2::new(body_w, clip_h))),
                    );
                    child.set_opacity((0.25 + 0.75 * t).clamp(0.0, 1.0));
                    child.add_space(10.0);
                    let mut editor = Editor {
                        cfg: config,
                        edit: slider_edit,
                        animations,
                        dirty: config_dirty,
                    };
                    add(&mut child, &mut editor);
                    let full_h = child.min_rect().height().max(0.0);
                    heights.insert(id, full_h);
                    let alloc_h = if t >= 0.999 { full_h } else { full_h * t };
                    ui.advance_cursor_after_rect(Rect::from_min_size(
                        start,
                        Vec2::new(body_w, alloc_h),
                    ));
                }
            });
        if new_open != is_open {
            if new_open {
                self.open_sections.insert(id);
            } else {
                self.open_sections.remove(id);
            }
        }
        ui.add_space(10.0);
    }

    /// Collapsible card without a config `Editor` (used by Settings → About).
    /// Mirrors `section()`: same M3 card, clip-rect height tween and 180° chevron.
    fn collapsible_card(
        &mut self,
        ui: &mut Ui,
        pal: &Palette,
        id: &'static str,
        title: &str,
        subtitle: &str,
        add: impl FnOnce(&mut Ui),
    ) {
        let is_open = self.open_sections.contains(id);
        let mut new_open = is_open;
        let animations = self.config.ui_animations;
        let ctx = ui.ctx().clone();
        let anim_id = ui.scope_id().with(("section_anim", id));
        let t = if animations {
            tween(
                &ctx,
                anim_id,
                if is_open { 1.0 } else { 0.0 },
                0.28,
                true,
                Ease::OutCubic,
            )
            .clamp(0.0, 1.0)
        } else if is_open {
            1.0
        } else {
            0.0
        };
        let heights = &mut self.section_heights;

        Frame::new()
            .fill(pal.card)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(20)
            .inner_margin(Margin::symmetric(18, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let width = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() {
                    new_open = !is_open;
                }
                let hovered = resp.hovered();
                if hovered {
                    ui.painter().rect_filled(
                        rect.expand2(Vec2::new(10.0, 4.0)),
                        CornerRadius::same(14),
                        with_alpha(pal.hover, if pal.dark { 120 } else { 160 }),
                    );
                }
                let painter = ui.painter();
                painter.text(
                    Pos2::new(rect.left() + 2.0, rect.center().y - 9.0),
                    Align2::LEFT_CENTER,
                    title,
                    semibold_font(15.5),
                    pal.text,
                );
                painter.text(
                    Pos2::new(rect.left() + 2.0, rect.center().y + 11.0),
                    Align2::LEFT_CENTER,
                    subtitle,
                    FontId::new(12.0, FontFamily::Proportional),
                    pal.text_dim,
                );

                let center = Pos2::new(rect.right() - 14.0, rect.center().y);
                let angle = t * std::f32::consts::PI;
                let half = 5.5;
                let stroke = Stroke::new(
                    2.0,
                    if hovered {
                        pal.text
                    } else {
                        mix(pal.text_dim, pal.text, t)
                    },
                );
                let p1 = Pos2::new(center.x - half, center.y - 2.0);
                let p2 = Pos2::new(center.x, center.y + 3.5);
                let p3 = Pos2::new(center.x + half, center.y - 2.0);
                let rot = |p: Pos2| -> Pos2 {
                    let dx = p.x - center.x;
                    let dy = p.y - center.y;
                    Pos2::new(
                        center.x + dx * angle.cos() - dy * angle.sin(),
                        center.y + dx * angle.sin() + dy * angle.cos(),
                    )
                };
                painter.line_segment([rot(p1), rot(p2)], stroke);
                painter.line_segment([rot(p2), rot(p3)], stroke);

                if is_open || t > 0.002 {
                    ui.add_space(4.0);
                    let (divider, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter()
                        .rect_filled(divider, 0, with_alpha(pal.border, (t * 255.0) as u8));
                    let start = ui.cursor().min;
                    let body_w = ui.available_width();
                    let base_clip = ui.clip_rect();
                    let cached_h = heights.get(id).copied().unwrap_or(180.0);
                    let clip_h = if t >= 0.999 {
                        10_000.0
                    } else {
                        (cached_h * t).max(0.0)
                    };
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_size(start, Vec2::new(body_w, 10_000.0)))
                            .layout(Layout::top_down(Align::LEFT)),
                    );
                    child.set_clip_rect(
                        base_clip.intersect(Rect::from_min_size(start, Vec2::new(body_w, clip_h))),
                    );
                    child.set_opacity((0.25 + 0.75 * t).clamp(0.0, 1.0));
                    child.add_space(10.0);
                    add(&mut child);
                    let full_h = child.min_rect().height().max(0.0);
                    heights.insert(id, full_h);
                    let alloc_h = if t >= 0.999 { full_h } else { full_h * t };
                    ui.advance_cursor_after_rect(Rect::from_min_size(
                        start,
                        Vec2::new(body_w, alloc_h),
                    ));
                }
            });
        if new_open != is_open {
            if new_open {
                self.open_sections.insert(id);
            } else {
                self.open_sections.remove(id);
            }
        }
        ui.add_space(10.0);
    }

    fn status_card(&mut self, ui: &mut Ui, pal: &Palette, s: &S) {
        let snap = &self.snapshot;
        Frame::new()
            .fill(pal.card)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(20)
            .inner_margin(Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(s.status_title)
                            .size(11.5)
                            .family(semibold_family())
                            .color(pal.text_dim),
                    );
                    if snap.mock_active {
                        ui.label(
                            RichText::new(s.badge_sim)
                                .size(12.0)
                                .family(semibold_family())
                                .color(pal.text),
                        );
                    }
                    if snap.test_active {
                        ui.label(
                            RichText::new(s.badge_test)
                                .size(12.0)
                                .family(semibold_family())
                                .color(pal.text),
                        );
                    }
                });
                ui.add_space(8.0);
                let hid_value = if snap.hid_connected {
                    s.hid_connected
                } else {
                    s.hid_not_found
                };
                let hid_sub = if snap.hid_connected {
                    s.hid_line(parse_iface_num(&snap.hid_interface), snap.hid_max_write_ms)
                } else {
                    s.hid_connect_hint.to_string()
                };
                let game_sub =
                    s.game_panel_sub(snap.game_state, snap.packet_age_ms, &snap.bind_addr);
                let speed_value = if snap.game_state == GameState::InRace {
                    format!("{:.0} {}", snap.speed_kmh, s.unit_kmh)
                } else {
                    s.speed_placeholder.to_string()
                };
                let speed_sub = s.speed_panel_sub(
                    snap.game_state,
                    snap.packets_per_s,
                    snap.packet_age_ms,
                    snap.packets_bad,
                );
                let gear_value = if snap.game_state == GameState::InRace {
                    s.gear_value(snap.gear)
                } else {
                    s.speed_placeholder.to_string()
                };
                let rpm_pct = if snap.game_state == GameState::InRace {
                    snap.rpm_ratio * 100.0
                } else {
                    0.0
                };
                let rpm_sub = s.rpm_sub(rpm_pct);
                ui.columns(4, |cols| {
                    metric_tile(&mut cols[0], pal, s.tile_gamepad, hid_value, &hid_sub);
                    metric_tile(
                        &mut cols[1],
                        pal,
                        s.tile_game,
                        s.game_state_label(snap.game_state),
                        &game_sub,
                    );
                    metric_tile(&mut cols[2], pal, s.tile_speed, &speed_value, &speed_sub);
                    metric_tile(&mut cols[3], pal, s.tile_gear_rpm, &gear_value, &rpm_sub);
                });
                if let Some(err) = &snap.bind_error {
                    ui.add_space(8.0);
                    ui.label(RichText::new(s.fmt_socket(err)).size(12.0).color(pal.text));
                }
            });
    }

    fn motors_card(&mut self, ui: &mut Ui, pal: &Palette, s: &S) {
        let snap = self.snapshot.clone();
        let active_preset = detect_preset(&self.config);
        let animations = self.config.ui_animations;
        Frame::new()
            .fill(pal.card)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(20)
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(s.motors_title)
                            .size(17.0)
                            .family(semibold_family())
                            .color(pal.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(s.hid_tx_stats(snap.hid_tx_per_s, snap.hid_err_per_s))
                                .size(11.5)
                                .color(pal.text_dim),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.columns(2, |cols| {
                    cols[0].set_width(cols[0].available_width());
                    motor_bar(
                        &mut cols[0],
                        pal,
                        animations,
                        "L",
                        s.motor_left,
                        snap.levels[0],
                    );
                    motor_bar(
                        &mut cols[0],
                        pal,
                        animations,
                        "R",
                        s.motor_right,
                        snap.levels[1],
                    );
                    cols[1].set_width(cols[1].available_width());
                    motor_bar(
                        &mut cols[1],
                        pal,
                        animations,
                        "LT",
                        s.motor_lt,
                        snap.levels[2],
                    );
                    motor_bar(
                        &mut cols[1],
                        pal,
                        animations,
                        "RT",
                        s.motor_rt,
                        snap.levels[3],
                    );
                });
                ui.add_space(12.0);

                // Motor test row: six equal pill buttons in one even line.
                ui.label(
                    RichText::new(s.test_title)
                        .size(12.0)
                        .family(semibold_family())
                        .color(pal.text_dim),
                );
                ui.add_space(4.0);
                let gap = 8.0;
                let test_buttons: [(MotorTest, &str, bool); 6] = [
                    (MotorTest::All, s.test_all, true),
                    (MotorTest::LeftGrip, s.test_l, false),
                    (MotorTest::RightGrip, s.test_r, false),
                    (MotorTest::LeftTrigger, s.test_lt, false),
                    (MotorTest::RightTrigger, s.test_rt, false),
                    (MotorTest::Stop, s.test_stop, false),
                ];
                let bw = (ui.available_width() - gap * (test_buttons.len() as f32 - 1.0))
                    / test_buttons.len() as f32;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (motor, label, primary) in test_buttons {
                        if chip_button_sized(ui, pal, label, Some(bw), primary, false, true)
                            .clicked()
                        {
                            if motor == MotorTest::Stop {
                                self.runtime.stop_motors();
                            } else {
                                self.runtime.test_motor(motor);
                            }
                        }
                    }
                });
                ui.add_space(10.0);

                // Presets row: four presets + Reset + Undo, equal pill widths.
                ui.label(
                    RichText::new(s.presets_title)
                        .size(12.0)
                        .family(semibold_family())
                        .color(pal.text_dim),
                );
                ui.add_space(4.0);
                let preset_gap = 8.0;
                let preset_count = PRESETS.len() + 2;
                let can_undo = self.previous_preset_config.is_some();
                let pw = (ui.available_width() - preset_gap * (preset_count as f32 - 1.0))
                    / preset_count as f32;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = preset_gap;
                    for preset in PRESETS {
                        let selected = active_preset == Some(preset);
                        if chip_button_sized(
                            ui,
                            pal,
                            preset_label(s, preset),
                            Some(pw),
                            false,
                            selected,
                            true,
                        )
                        .clicked()
                        {
                            self.apply_preset(preset);
                        }
                    }
                    if chip_button_sized(ui, pal, s.preset_reset, Some(pw), false, false, true)
                        .clicked()
                    {
                        self.reset_to_default_preset();
                    }
                    if chip_button_sized(ui, pal, s.preset_undo, Some(pw), false, false, can_undo)
                        .clicked()
                    {
                        self.undo_preset_change();
                    }
                });
            });
        ui.add_space(10.0);
    }
}

// ---------------------------------------------------------------------------
// Tab 1: Main / Основа
// ---------------------------------------------------------------------------

impl GuiApp {
    fn osnova_tab(&mut self, ui: &mut Ui, pal: &Palette, s: &S) {
        ScrollArea::vertical()
            .id_salt("osnova_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.status_card(ui, pal, s);
                ui.add_space(10.0);
                self.motors_card(ui, pal, s);

                // 1. Power & curves
                self.section(
                    ui,
                    pal,
                    "power",
                    s.sec_power_title,
                    s.sec_power_sub,
                    |ui, ed| {
                        ed.int(
                            ui,
                            pal,
                            "grip_max",
                            s.par_grip_max_t,
                            s.par_grip_max_d,
                            |c| &mut c.grip_max,
                            0.0..=255.0,
                            "",
                        );
                        ed.int(
                            ui,
                            pal,
                            "lt_max",
                            s.par_lt_max_t,
                            s.par_lt_max_d,
                            |c| &mut c.lt_max,
                            0.0..=255.0,
                            "",
                        );
                        ed.int(
                            ui,
                            pal,
                            "rt_max",
                            s.par_rt_max_t,
                            s.par_rt_max_d,
                            |c| &mut c.rt_max,
                            0.0..=255.0,
                            "",
                        );
                        ed.int(
                            ui,
                            pal,
                            "grip_min_active",
                            s.par_grip_min_t,
                            s.par_grip_min_d,
                            |c| &mut c.grip_min_active,
                            0.0..=255.0,
                            "",
                        );
                        ed.int(
                            ui,
                            pal,
                            "lt_min_active",
                            s.par_lt_min_t,
                            s.par_lt_min_d,
                            |c| &mut c.lt_min_active,
                            0.0..=255.0,
                            "",
                        );
                        ed.int(
                            ui,
                            pal,
                            "rt_min_active",
                            s.par_rt_min_t,
                            s.par_rt_min_d,
                            |c| &mut c.rt_min_active,
                            0.0..=255.0,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_gamma",
                            s.par_grip_gamma_t,
                            s.par_grip_gamma_d,
                            |c| &mut c.grip_gamma,
                            0.3..=3.0,
                            0.05,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "lt_gamma",
                            s.par_lt_gamma_t,
                            s.par_lt_gamma_d,
                            |c| &mut c.lt_gamma,
                            0.3..=3.0,
                            0.05,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "rt_gamma",
                            s.par_rt_gamma_t,
                            s.par_rt_gamma_d,
                            |c| &mut c.rt_gamma,
                            0.3..=3.0,
                            0.05,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_gain",
                            s.par_grip_gain_t,
                            s.par_grip_gain_d,
                            |c| &mut c.grip_gain,
                            0.0..=2.0,
                            0.05,
                            2,
                            "",
                        );
                    },
                );

                // 2. Smoothing
                self.section(
                    ui,
                    pal,
                    "smoothing",
                    s.sec_smooth_title,
                    s.sec_smooth_sub,
                    |ui, ed| {
                        if chip_button(ui, pal, s.btn_smooth_reset, true, false, true).clicked() {
                            let c = &mut *ed.cfg;
                            c.lt_attack = 1.0;
                            c.lt_release = 1.0;
                            c.lt_slew_up = 255.0;
                            c.rt_attack = 1.0;
                            c.rt_release = 1.0;
                            c.rt_slew_up = 255.0;
                            c.grip_attack = 1.0;
                            c.grip_release = 1.0;
                            ed.mark();
                        }
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(s.group_lt)
                                .size(12.5)
                                .family(semibold_family())
                                .color(pal.text_dim),
                        );
                        ui.add_space(6.0);
                        ed.f32(
                            ui,
                            pal,
                            "lt_attack",
                            s.par_lt_attack_t,
                            s.par_lt_attack_d,
                            |c| &mut c.lt_attack,
                            0.01..=1.0,
                            0.01,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "lt_release",
                            s.par_lt_release_t,
                            s.par_lt_release_d,
                            |c| &mut c.lt_release,
                            0.0..=1.0,
                            0.01,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "lt_slew_up",
                            s.par_lt_slew_t,
                            s.par_lt_slew_d,
                            |c| &mut c.lt_slew_up,
                            1.0..=255.0,
                            1.0,
                            0,
                            "",
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(s.group_rt)
                                .size(12.5)
                                .family(semibold_family())
                                .color(pal.text_dim),
                        );
                        ui.add_space(6.0);
                        ed.f32(
                            ui,
                            pal,
                            "rt_attack",
                            s.par_rt_attack_t,
                            s.par_rt_attack_d,
                            |c| &mut c.rt_attack,
                            0.01..=1.0,
                            0.01,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "rt_release",
                            s.par_rt_release_t,
                            s.par_rt_release_d,
                            |c| &mut c.rt_release,
                            0.0..=1.0,
                            0.01,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "rt_slew_up",
                            s.par_rt_slew_t,
                            s.par_rt_slew_d,
                            |c| &mut c.rt_slew_up,
                            1.0..=255.0,
                            1.0,
                            0,
                            "",
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(s.group_grips)
                                .size(12.5)
                                .family(semibold_family())
                                .color(pal.text_dim),
                        );
                        ui.add_space(6.0);
                        ed.f32(
                            ui,
                            pal,
                            "grip_attack",
                            s.par_grip_attack_t,
                            s.par_grip_attack_d,
                            |c| &mut c.grip_attack,
                            0.01..=1.0,
                            0.01,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_release",
                            s.par_grip_release_t,
                            s.par_grip_release_d,
                            |c| &mut c.grip_release,
                            0.0..=1.0,
                            0.01,
                            2,
                            "",
                        );
                    },
                );

                // 3. Braking / ABS
                self.section(ui, pal, "abs", s.sec_abs_title, s.sec_abs_sub, |ui, ed| {
                    ed.toggle(
                        ui,
                        pal,
                        "lt_enabled",
                        s.par_lt_enabled_t,
                        s.par_lt_enabled_d,
                        |c| &mut c.lt_enabled,
                    );
                    ed.f32(
                        ui,
                        pal,
                        "brake_deadzone",
                        s.par_brake_dz_t,
                        s.par_brake_dz_d,
                        |c| &mut c.brake_deadzone,
                        0.0..=0.5,
                        0.01,
                        2,
                        "",
                    );
                    ed.f32(
                        ui,
                        pal,
                        "slip_deadzone_lt",
                        s.par_slip_dz_lt_t,
                        s.par_slip_dz_lt_d,
                        |c| &mut c.slip_deadzone,
                        0.2..=5.0,
                        0.05,
                        2,
                        "",
                    );
                    ed.f32(
                        ui,
                        pal,
                        "lt_slip_full",
                        s.par_lt_slip_full_t,
                        s.par_lt_slip_full_d,
                        |c| &mut c.lt_slip_full,
                        0.5..=20.0,
                        0.1,
                        1,
                        "",
                    );
                    ed.f32(
                        ui,
                        pal,
                        "lt_abs_pulse_hz",
                        s.par_lt_abs_pulse_t,
                        s.par_lt_abs_pulse_d,
                        |c| &mut c.lt_abs_pulse_hz,
                        0.0..=20.0,
                        0.5,
                        1,
                        s.unit_hz,
                    );
                    let lt_shape = ed.cfg.lt_abs_pulse_shape.clone();
                    ui.label(
                        RichText::new(s.pulse_shape_label)
                            .size(14.0)
                            .family(semibold_family())
                            .color(pal.text),
                    );
                    if let Some(pick) = segmented_control(
                        ui,
                        pal,
                        "lt_abs_pulse_shape",
                        &[
                            ("sine", s.pulse_shape_smooth),
                            ("square", s.pulse_shape_punch),
                        ],
                        &lt_shape,
                    ) {
                        ed.cfg.lt_abs_pulse_shape = pick.to_string();
                        ed.mark();
                    }
                    ui.label(
                        RichText::new(s.pulse_shape_hint)
                            .size(12.0)
                            .color(pal.text_dim),
                    );
                    ui.add_space(8.0);
                    ed.percent(
                        ui,
                        pal,
                        "lt_abs_pulse_depth",
                        s.par_pulse_depth_t,
                        s.par_pulse_depth_d,
                        |c| &mut c.lt_abs_pulse_depth,
                        0.0..=100.0,
                        5.0,
                    );
                    if ed.cfg.lt_abs_pulse_shape == "square" {
                        ed.percent(
                            ui,
                            pal,
                            "lt_abs_pulse_duty",
                            s.par_pulse_duty_t,
                            s.par_pulse_duty_d,
                            |c| &mut c.lt_abs_pulse_duty,
                            10.0..=90.0,
                            5.0,
                        );
                    }
                });

                // 4. Wheelspin
                self.section(
                    ui,
                    pal,
                    "wheelspin",
                    s.sec_spin_title,
                    s.sec_spin_sub,
                    |ui, ed| {
                        ed.toggle(
                            ui,
                            pal,
                            "rt_slip_enabled",
                            s.par_rt_slip_enabled_t,
                            s.par_rt_slip_enabled_d,
                            |c| &mut c.rt_slip_enabled,
                        );
                        ed.f32(
                            ui,
                            pal,
                            "throttle_deadzone",
                            s.par_throttle_dz_t,
                            s.par_throttle_dz_d,
                            |c| &mut c.throttle_deadzone,
                            0.0..=0.5,
                            0.01,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "slip_deadzone_rt",
                            s.par_slip_dz_rt_t,
                            s.par_slip_dz_rt_d,
                            |c| &mut c.slip_deadzone,
                            0.2..=5.0,
                            0.05,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "rt_slip_full",
                            s.par_rt_slip_full_t,
                            s.par_rt_slip_full_d,
                            |c| &mut c.rt_slip_full,
                            0.5..=50.0,
                            0.1,
                            1,
                            "",
                        );
                        ed.int(
                            ui,
                            pal,
                            "rt_max_slip",
                            s.par_rt_max_slip_t,
                            s.par_rt_max_slip_d,
                            |c| &mut c.rt_max,
                            0.0..=255.0,
                            "",
                        );
                    },
                );

                // 5. RPM & shifts
                self.section(ui, pal, "rpm", s.sec_rpm_title, s.sec_rpm_sub, |ui, ed| {
                    ed.toggle(
                        ui,
                        pal,
                        "rpm_enabled",
                        s.par_rpm_enabled_t,
                        s.par_rpm_enabled_d,
                        |c| &mut c.rpm_enabled,
                    );
                    ed.percent(
                        ui,
                        pal,
                        "rpm_start_ratio",
                        s.par_rpm_start_t,
                        s.par_rpm_start_d,
                        |c| &mut c.rpm_start_ratio,
                        50.0..=99.0,
                        1.0,
                    );
                    ed.percent(
                        ui,
                        pal,
                        "rpm_full_ratio",
                        s.par_rpm_full_t,
                        s.par_rpm_full_d,
                        |c| &mut c.rpm_full_ratio,
                        55.0..=100.0,
                        1.0,
                    );
                    ed.int(
                        ui,
                        pal,
                        "rpm_rt_max",
                        s.par_rpm_rt_max_t,
                        s.par_rpm_rt_max_d,
                        |c| &mut c.rpm_rt_max,
                        0.0..=255.0,
                        "",
                    );
                    ed.f32(
                        ui,
                        pal,
                        "rpm_pulse_hz",
                        s.par_rpm_pulse_t,
                        s.par_rpm_pulse_d,
                        |c| &mut c.rpm_pulse_hz,
                        0.0..=20.0,
                        0.5,
                        1,
                        s.unit_hz,
                    );
                    let rpm_shape = ed.cfg.rpm_pulse_shape.clone();
                    ui.label(
                        RichText::new(s.pulse_shape_label)
                            .size(14.0)
                            .family(semibold_family())
                            .color(pal.text),
                    );
                    if let Some(pick) = segmented_control(
                        ui,
                        pal,
                        "rpm_pulse_shape",
                        &[
                            ("sine", s.pulse_shape_smooth),
                            ("square", s.pulse_shape_punch),
                        ],
                        &rpm_shape,
                    ) {
                        ed.cfg.rpm_pulse_shape = pick.to_string();
                        ed.mark();
                    }
                    ui.label(
                        RichText::new(s.pulse_shape_hint)
                            .size(12.0)
                            .color(pal.text_dim),
                    );
                    ui.add_space(8.0);
                    ed.percent(
                        ui,
                        pal,
                        "rpm_pulse_depth",
                        s.par_pulse_depth_t,
                        s.par_pulse_depth_d,
                        |c| &mut c.rpm_pulse_depth,
                        0.0..=100.0,
                        5.0,
                    );
                    if ed.cfg.rpm_pulse_shape == "square" {
                        ed.percent(
                            ui,
                            pal,
                            "rpm_pulse_duty",
                            s.par_pulse_duty_t,
                            s.par_pulse_duty_d,
                            |c| &mut c.rpm_pulse_duty,
                            10.0..=90.0,
                            5.0,
                        );
                    }
                    ed.toggle(
                        ui,
                        pal,
                        "shift_pulse_enabled",
                        s.par_shift_enabled_t,
                        s.par_shift_enabled_d,
                        |c| &mut c.shift_pulse_enabled,
                    );
                    ed.int(
                        ui,
                        pal,
                        "shift_pulse_strength",
                        s.par_shift_strength_t,
                        s.par_shift_strength_d,
                        |c| &mut c.shift_pulse_strength,
                        0.0..=255.0,
                        "",
                    );
                    ed.int(
                        ui,
                        pal,
                        "shift_pulse_ms",
                        s.par_shift_ms_t,
                        s.par_shift_ms_d,
                        |c| &mut c.shift_pulse_ms,
                        20.0..=300.0,
                        s.unit_ms,
                    );
                });

                // 6. Top speed
                self.section(
                    ui,
                    pal,
                    "top_speed",
                    s.sec_top_title,
                    s.sec_top_sub,
                    |ui, ed| {
                        ed.toggle(
                            ui,
                            pal,
                            "top_speed_enabled",
                            s.par_top_enabled_t,
                            s.par_top_enabled_d,
                            |c| &mut c.top_speed_enabled,
                        );
                        ed.f32(
                            ui,
                            pal,
                            "top_speed_start_kmh",
                            s.par_top_start_t,
                            s.par_top_start_d,
                            |c| &mut c.top_speed_start_kmh,
                            100.0..=500.0,
                            5.0,
                            0,
                            s.unit_kmh,
                        );
                        ed.f32(
                            ui,
                            pal,
                            "top_speed_full_kmh",
                            s.par_top_full_t,
                            s.par_top_full_d,
                            |c| &mut c.top_speed_full_kmh,
                            120.0..=600.0,
                            5.0,
                            0,
                            s.unit_kmh,
                        );
                        ui.label(
                            RichText::new(s.top_target_label)
                                .size(14.0)
                                .family(semibold_family())
                                .color(pal.text),
                        );
                        let selected = ed.cfg.top_speed_target.clone();
                        if let Some(pick) = segmented_control(
                            ui,
                            pal,
                            "top_target",
                            &[
                                ("rt", s.top_target_rt),
                                ("grips", s.top_target_grips),
                                ("both", s.top_target_both),
                            ],
                            &selected,
                        ) {
                            ed.cfg.top_speed_target = pick.to_string();
                            ed.mark();
                        }
                        ui.label(
                            RichText::new(s.top_target_hint)
                                .size(12.0)
                                .color(pal.text_dim),
                        );
                        ui.add_space(8.0);
                        ed.int(
                            ui,
                            pal,
                            "top_speed_gain",
                            s.par_top_gain_t,
                            s.par_top_gain_d,
                            |c| &mut c.top_speed_gain,
                            0.0..=120.0,
                            "",
                        );
                        ed.toggle(
                            ui,
                            pal,
                            "top_speed_limiter_boost",
                            s.par_top_boost_t,
                            s.par_top_boost_d,
                            |c| &mut c.top_speed_limiter_boost,
                        );
                    },
                );

                // 7. Surface
                self.section(
                    ui,
                    pal,
                    "rumble",
                    s.sec_rumble_title,
                    s.sec_rumble_sub,
                    |ui, ed| {
                        ed.toggle(
                            ui,
                            pal,
                            "rumble_enabled",
                            s.par_rumble_enabled_t,
                            s.par_rumble_enabled_d,
                            |c| &mut c.rumble_enabled,
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_rumble_gain",
                            s.par_rumble_gain_t,
                            s.par_rumble_gain_d,
                            |c| &mut c.grip_rumble_gain,
                            0.0..=3.0,
                            0.05,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_deadzone",
                            s.par_grip_deadzone_t,
                            s.par_grip_deadzone_d,
                            |c| &mut c.grip_deadzone,
                            0.0..=0.5,
                            0.005,
                            3,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "rumble_min_speed_kmh",
                            s.par_rumble_min_speed_t,
                            s.par_rumble_min_speed_d,
                            |c| &mut c.rumble_min_speed_kmh,
                            0.0..=60.0,
                            0.5,
                            1,
                            s.unit_kmh,
                        );
                    },
                );

                // 8. Suspension
                self.section(
                    ui,
                    pal,
                    "impact",
                    s.sec_impact_title,
                    s.sec_impact_sub,
                    |ui, ed| {
                        ed.toggle(
                            ui,
                            pal,
                            "impact_enabled",
                            s.par_impact_enabled_t,
                            s.par_impact_enabled_d,
                            |c| &mut c.impact_enabled,
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_impact_gain",
                            s.par_impact_gain_t,
                            s.par_impact_gain_d,
                            |c| &mut c.grip_impact_gain,
                            0.0..=3.0,
                            0.05,
                            2,
                            "",
                        );
                        ed.scaled(
                            ui,
                            pal,
                            "impact_full_m",
                            s.par_impact_full_t,
                            s.par_impact_full_d,
                            |c| &mut c.impact_full_m,
                            100.0,
                            0.5..=15.0,
                            0.1,
                            1,
                            s.unit_cm,
                        );
                        ed.int(
                            ui,
                            pal,
                            "spawn_ignore_ms",
                            s.par_spawn_ignore_t,
                            s.par_spawn_ignore_d,
                            |c| &mut c.spawn_ignore_ms,
                            0.0..=2000.0,
                            s.unit_ms,
                        );
                    },
                );

                // 9. Drift
                self.section(
                    ui,
                    pal,
                    "drift",
                    s.sec_drift_title,
                    s.sec_drift_sub,
                    |ui, ed| {
                        ed.toggle(
                            ui,
                            pal,
                            "drift_enabled",
                            s.par_drift_enabled_t,
                            s.par_drift_enabled_d,
                            |c| &mut c.drift_enabled,
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_slip_deadzone",
                            s.par_slip_deadzone_t,
                            s.par_slip_deadzone_d,
                            |c| &mut c.grip_slip_deadzone,
                            0.0..=10.0,
                            0.05,
                            2,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_slip_full",
                            s.par_slip_full_t,
                            s.par_slip_full_d,
                            |c| &mut c.grip_slip_full,
                            1.0..=50.0,
                            0.1,
                            1,
                            "",
                        );
                        ed.f32(
                            ui,
                            pal,
                            "grip_slip_gain",
                            s.par_slip_gain_t,
                            s.par_slip_gain_d,
                            |c| &mut c.grip_slip_gain,
                            0.0..=2.0,
                            0.05,
                            2,
                            "",
                        );
                        ed.percent(
                            ui,
                            pal,
                            "drift_side_balance",
                            s.par_drift_balance_t,
                            s.par_drift_balance_d,
                            |c| &mut c.drift_side_balance,
                            0.0..=100.0,
                            5.0,
                        );
                    },
                );

                // 10. Crash
                self.section(
                    ui,
                    pal,
                    "crash",
                    s.sec_crash_title,
                    s.sec_crash_sub,
                    |ui, ed| {
                        ed.toggle(
                            ui,
                            pal,
                            "crash_enabled",
                            s.par_crash_enabled_t,
                            s.par_crash_enabled_d,
                            |c| &mut c.crash_enabled,
                        );
                        let g = ed.cfg.crash_accel_threshold / 9.80665;
                        let desc = s.crash_threshold_desc(g);
                        ed.f32(
                            ui,
                            pal,
                            "crash_accel_threshold",
                            s.par_crash_thr_t,
                            &desc,
                            |c| &mut c.crash_accel_threshold,
                            10.0..=150.0,
                            1.0,
                            0,
                            s.unit_ms2,
                        );
                        let g_full = ed.cfg.crash_accel_full / 9.80665;
                        let desc_full = s.crash_full_desc(g_full);
                        ed.f32(
                            ui,
                            pal,
                            "crash_accel_full",
                            s.par_crash_full_t,
                            &desc_full,
                            |c| &mut c.crash_accel_full,
                            20.0..=400.0,
                            5.0,
                            0,
                            s.unit_ms2,
                        );
                        ed.int(
                            ui,
                            pal,
                            "crash_grip_max",
                            s.par_crash_max_t,
                            s.par_crash_max_d,
                            |c| &mut c.crash_grip_max,
                            0.0..=255.0,
                            "",
                        );
                        ed.int(
                            ui,
                            pal,
                            "crash_hold_ms",
                            s.par_crash_hold_t,
                            s.par_crash_hold_d,
                            |c| &mut c.crash_hold_ms,
                            0.0..=500.0,
                            s.unit_ms,
                        );
                        ed.int(
                            ui,
                            pal,
                            "crash_decay_ms",
                            s.par_crash_decay_t,
                            s.par_crash_decay_d,
                            |c| &mut c.crash_decay_ms,
                            0.0..=1000.0,
                            s.unit_ms,
                        );
                        ed.percent(
                            ui,
                            pal,
                            "crash_side_balance",
                            s.par_crash_balance_t,
                            s.par_crash_balance_d,
                            |c| &mut c.crash_side_balance,
                            0.0..=100.0,
                            5.0,
                        );
                        ed.scaled(
                            ui,
                            pal,
                            "crash_impact_threshold",
                            s.par_crash_impact_t,
                            s.par_crash_impact_d,
                            |c| &mut c.crash_impact_threshold,
                            100.0,
                            1.0..=30.0,
                            0.5,
                            1,
                            s.unit_cm,
                        );
                    },
                );
                ui.add_space(20.0);
            });
    }
}

// ---------------------------------------------------------------------------
// Tab 2: Debug Log / Дебаг-лог
// ---------------------------------------------------------------------------

impl GuiApp {
    fn debug_tab(&mut self, ui: &mut Ui, pal: &Palette, s: &S) {
        let log_rev = logging::ring_revision();
        if self.last_log_poll.elapsed() >= Duration::from_millis(120)
            && log_rev != self.seen_log_revision
        {
            self.logs = logging::ring_lines();
            self.seen_log_revision = log_rev;
            self.last_log_poll = Instant::now();
        }
        let snap = self.snapshot.clone();

        Frame::new()
            .fill(pal.card)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(20)
            .inner_margin(Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(s.dbg_metrics_title)
                        .size(15.5)
                        .family(semibold_family())
                        .color(pal.text),
                );
                ui.add_space(8.0);
                let items: Vec<(&str, String)> = vec![
                    (s.dbg_udp, format!("{:.0}", snap.packets_per_s)),
                    (s.dbg_bad, format!("{}", snap.packets_bad)),
                    (s.dbg_age, s.age_text_short(snap.packet_age_ms)),
                    ("slip_f", format!("{:.2}", snap.slip_f)),
                    ("slip_r", format!("{:.2}", snap.slip_r)),
                    (s.dbg_rumble, format!("{:.3}", snap.rumble)),
                    (
                        s.dbg_impact,
                        if s.lang.is_en() {
                            format!("{:.4} m", snap.impact_m)
                        } else {
                            format!("{:.4} м", snap.impact_m)
                        },
                    ),
                    (
                        s.dbg_crash,
                        format!("{:.1} {}", snap.crash_accel, s.unit_ms2),
                    ),
                    (s.dbg_speed, format!("{:.1}", snap.speed_kmh)),
                    ("rpm_ratio", format!("{:.3}", snap.rpm_ratio)),
                    (s.dbg_gear, format!("{}", snap.gear)),
                    (s.dbg_hid_tx, format!("{}", snap.hid_tx_per_s)),
                    (s.dbg_hid_err, format!("{}", snap.hid_err_per_s)),
                    (
                        s.dbg_max_write,
                        format!("{:.1} {}", snap.hid_max_write_ms, s.unit_ms),
                    ),
                ];
                egui::Grid::new("debug_metrics_grid")
                    .num_columns(4)
                    .spacing([10.0, 10.0])
                    .show(ui, |ui| {
                        for (i, (label, value)) in items.iter().enumerate() {
                            compact_metric(ui, pal, label, value);
                            if (i + 1) % 4 == 0 {
                                ui.end_row();
                            }
                        }
                    });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("{}: {}", s.dbg_hid_iface, snap.hid_interface))
                        .size(11.5)
                        .family(FontFamily::Monospace)
                        .color(pal.text_dim),
                );
            });
        ui.add_space(10.0);

        // Unified controls panel.
        Frame::new()
            .fill(pal.card)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(18)
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(7.0, 7.0);
                    if chip_button(ui, pal, s.dbg_pause_scroll, false, self.pause_scroll, true)
                        .clicked()
                    {
                        self.pause_scroll = !self.pause_scroll;
                    }
                    for (filter, label) in [
                        (LogFilter::All, s.dbg_filter_all),
                        (LogFilter::Events, s.dbg_filter_events),
                        (LogFilter::Errors, s.dbg_filter_errors),
                    ] {
                        if chip_button(ui, pal, label, false, self.log_filter == filter, true)
                            .clicked()
                        {
                            self.log_filter = filter;
                        }
                    }
                    if chip_button(ui, pal, s.dbg_copy_log, false, false, true).clicked() {
                        let text: Vec<String> = self
                            .logs
                            .iter()
                            .filter(|l| log_matches(l, self.log_filter))
                            .cloned()
                            .collect();
                        let n = text.len();
                        ui.ctx().copy_text(text.join("\n"));
                        self.set_toast(s.copied_toast(n));
                    }
                    if chip_button(ui, pal, s.dbg_open_log, false, false, true).clicked() {
                        let path = log_path();
                        if !path.exists() && !self.config.log_file {
                            self.set_toast(s.toast_log_disabled);
                        } else {
                            let _ = Command::new("notepad.exe").arg(&path).spawn();
                        }
                    }
                    if chip_button(ui, pal, s.dbg_clear, false, false, true).clicked() {
                        logging::clear_ring();
                        self.logs.clear();
                        self.seen_log_revision = logging::ring_revision();
                        self.set_toast(s.toast_log_cleared);
                    }
                    let mock_label = if snap.mock_active {
                        s.dbg_sim_stop
                    } else {
                        s.dbg_sim_start
                    };
                    if chip_button(ui, pal, mock_label, true, false, true).clicked() {
                        if snap.mock_active {
                            self.runtime.stop_mock();
                        } else {
                            self.runtime.start_mock();
                        }
                    }
                });
            });
        ui.add_space(10.0);

        // Monospace scrollable log feed (~11.5 px so compact lines fit on one row).
        let filtered: Vec<&String> = self
            .logs
            .iter()
            .filter(|l| log_matches(l, self.log_filter))
            .collect();
        let remaining = ui.available_height().max(220.0);
        let pause_scroll = self.pause_scroll;
        Frame::new()
            .fill(pal.card)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(20)
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(remaining - 24.0);
                let scroll_h = (remaining - 30.0).max(160.0);
                ScrollArea::vertical()
                    .id_salt("debug_log_scroll")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .content_margin(Margin::symmetric(6, 6))
                    .stick_to_bottom(!pause_scroll)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if filtered.is_empty() {
                            ui.label(
                                RichText::new(s.dbg_log_empty)
                                    .family(FontFamily::Monospace)
                                    .size(11.5)
                                    .color(pal.text_dim),
                            );
                        }
                        for line in &filtered {
                            let is_err = line.contains("[warn]") || line.contains("[error]");
                            let is_event = [
                                "[race]", "[hid]", "[safety]", "[config]", "[exit]", "[test]",
                                "[mock]",
                            ]
                            .iter()
                            .any(|tag| line.contains(tag));
                            let color = if is_err || is_event {
                                pal.text
                            } else {
                                pal.text_dim
                            };
                            let mut text = RichText::new(line.as_str())
                                .family(FontFamily::Monospace)
                                .size(11.5)
                                .color(color);
                            if is_err {
                                text = text.strong();
                            }
                            ui.add(Label::new(text).wrap());
                        }
                    });
            });
    }
}

// ---------------------------------------------------------------------------
// Tab 3: Settings / Настройки
// ---------------------------------------------------------------------------

impl GuiApp {
    fn settings_tab(&mut self, ui: &mut Ui, pal: &Palette, s: &S) {
        let lang = self.lang();
        ScrollArea::vertical()
            .id_salt("settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                // --- About (collapsed by default, same animated M3 card as Main sections)
                let mut copied_link = false;
                self.collapsible_card(ui, pal, "about", s.about_title, s.about_sub, |ui| {
                    if draw_about_content(ui, pal, s) {
                        copied_link = true;
                    }
                });
                if copied_link {
                    self.set_toast(s.about_copied);
                }

                // --- Appearance
                static_card(ui, pal, s.set_ui_title, s.set_ui_sub, |ui| {
                    ui.label(
                        RichText::new(s.set_theme_label)
                            .size(14.0)
                            .family(semibold_family())
                            .color(pal.text),
                    );
                    let selected = self.config.ui_theme.clone();
                    if let Some(pick) = segmented_control(
                        ui,
                        pal,
                        "theme",
                        &[("dark", s.set_theme_dark), ("light", s.set_theme_light)],
                        &selected,
                    ) {
                        self.config.ui_theme = pick.to_string();
                        self.config_dirty = true;
                    }
                    ui.label(
                        RichText::new(s.set_theme_hint)
                            .size(12.0)
                            .color(pal.text_dim),
                    );
                    ui.add_space(10.0);

                    ui.label(
                        RichText::new(s.set_font_label)
                            .size(14.0)
                            .family(semibold_family())
                            .color(pal.text),
                    );
                    let selected_font = self.config.ui_font.clone();
                    if let Some(pick) = segmented_control(
                        ui,
                        pal,
                        "font",
                        &[
                            ("google_sans", s.set_font_google),
                            ("jetbrains_mono", s.set_font_jetbrains),
                            ("system", s.set_font_system),
                        ],
                        &selected_font,
                    ) {
                        self.config.ui_font = pick.to_string();
                        self.config_dirty = true;
                    }
                    ui.label(
                        RichText::new(s.set_font_hint)
                            .size(12.0)
                            .color(pal.text_dim),
                    );
                    ui.add_space(10.0);

                    {
                        let anims = self.config.ui_animations;
                        let mut ed = Editor {
                            cfg: &mut self.config,
                            edit: &mut self.slider_edit,
                            animations: anims,
                            dirty: &mut self.config_dirty,
                        };
                        ed.int(
                            ui,
                            pal,
                            "ui_scale_percent",
                            s.par_ui_scale_t,
                            s.par_ui_scale_d,
                            |c| &mut c.ui_scale_percent,
                            MIN_UI_SCALE as f32..=MAX_UI_SCALE as f32,
                            s.unit_percent,
                        );
                        ed.toggle(
                            ui,
                            pal,
                            "ui_animations",
                            s.par_ui_anim_t,
                            s.par_ui_anim_d,
                            |c| &mut c.ui_animations,
                        );
                    }
                });

                // --- FH6 telemetry
                static_card(ui, pal, s.set_fh6_title, s.set_fh6_sub, |ui| {
                    ui.label(
                        RichText::new(s.set_bind_t)
                            .size(14.0)
                            .family(semibold_family())
                            .color(pal.text),
                    );
                    ui.label(RichText::new(s.set_bind_d).size(12.0).color(pal.text_dim));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        text_input(ui, pal, "bind_addr", &mut self.bind_draft, 214.0);
                        if chip_button(ui, pal, s.btn_apply_addr, true, false, true).clicked() {
                            match validate_bind_addr(&self.bind_draft, lang) {
                                Ok(addr) => {
                                    self.bind_draft = addr.clone();
                                    self.bind_draft_error = None;
                                    if addr == self.config.bind_addr {
                                        // Same address: confirm only if the socket is really bound.
                                        if self.snapshot.bind_error.is_none()
                                            && self.snapshot.bind_addr == addr
                                            && self.snapshot.bound_addr.as_deref()
                                                == Some(addr.as_str())
                                        {
                                            self.set_toast(s.toast_addr_applied);
                                        }
                                    } else {
                                        // Send the candidate without replacing the working
                                        // bind_addr until the worker confirms the new socket.
                                        let mut candidate = self.config.clone().sanitized();
                                        candidate.bind_addr = addr.clone();
                                        self.runtime.apply_config(candidate);
                                        self.config_dirty = false;
                                        self.config_pending_since = None;
                                        self.pending_bind = Some(PendingBind {
                                            addr,
                                            baseline_error: self.snapshot.bind_error.clone(),
                                            baseline_last_error: self.snapshot.last_error.clone(),
                                            since: Instant::now(),
                                        });
                                    }
                                }
                                Err(e) => {
                                    self.bind_draft_error = Some(e);
                                }
                            }
                        }
                    });
                    if let Some(err) = &self.bind_draft_error {
                        ui.label(
                            RichText::new(format!("{} {err}", s.err_prefix))
                                .size(12.0)
                                .family(semibold_family())
                                .color(pal.text),
                        );
                    }
                    if let Some(err) = &self.snapshot.bind_error {
                        ui.label(
                            RichText::new(s.fmt_socket(err))
                                .size(12.0)
                                .color(pal.text_dim),
                        );
                    } else if let Some(bound) = &self.snapshot.bound_addr {
                        ui.label(
                            RichText::new(s.fmt_listening(bound))
                                .size(12.0)
                                .color(pal.text_dim),
                        );
                    }
                    ui.add_space(8.0);
                    {
                        let anims = self.config.ui_animations;
                        let mut ed = Editor {
                            cfg: &mut self.config,
                            edit: &mut self.slider_edit,
                            animations: anims,
                            dirty: &mut self.config_dirty,
                        };
                        ed.int(
                            ui,
                            pal,
                            "watchdog_ms",
                            s.set_watchdog_t,
                            s.set_watchdog_d,
                            |c| &mut c.watchdog_ms,
                            50.0..=2000.0,
                            s.unit_ms,
                        );
                    }
                    ui.add_space(4.0);
                    Frame::new()
                        .fill(pal.elevated)
                        .corner_radius(14)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(s.memo_title)
                                    .size(13.5)
                                    .family(semibold_family())
                                    .color(pal.text),
                            );
                            ui.add_space(4.0);
                            for line in s.memo_lines {
                                ui.add(
                                    Label::new(RichText::new(*line).size(12.0).color(pal.text_dim))
                                        .wrap(),
                                );
                            }
                        });
                });

                // --- Controller & HID
                static_card(ui, pal, s.set_hid_title, s.set_hid_sub, |ui| {
                    ui.label(
                        RichText::new(s.set_ids_t)
                            .size(14.0)
                            .family(semibold_family())
                            .color(pal.text),
                    );
                    ui.label(RichText::new(s.set_ids_d).size(12.0).color(pal.text_dim));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("VID").size(12.5).color(pal.text_dim));
                        text_input(ui, pal, "vid", &mut self.vid_draft, 76.0);
                        ui.add_space(4.0);
                        ui.label(RichText::new("PID").size(12.5).color(pal.text_dim));
                        text_input(ui, pal, "pid", &mut self.pid_draft, 76.0);
                        ui.add_space(2.0);
                        if chip_button(ui, pal, s.btn_apply_ids, false, false, true).clicked() {
                            match (
                                parse_hex_u16(&self.vid_draft, lang),
                                parse_hex_u16(&self.pid_draft, lang),
                            ) {
                                (Ok(vid), Ok(pid)) => {
                                    self.config.vid = vid;
                                    self.config.pid = pid;
                                    self.vid_draft = format!("{vid:04X}");
                                    self.pid_draft = format!("{pid:04X}");
                                    self.hid_draft_error = None;
                                    self.send_config_now();
                                    self.set_toast(s.toast_ids_applied);
                                }
                                (v, p) => {
                                    let err = match (v.err(), p.err()) {
                                        (Some(a), Some(b)) => format!("VID: {a}; PID: {b}"),
                                        (Some(a), None) => format!("VID: {a}"),
                                        (None, Some(b)) => format!("PID: {b}"),
                                        _ => String::new(),
                                    };
                                    self.hid_draft_error = Some(err);
                                }
                            }
                        }
                    });
                    if let Some(err) = &self.hid_draft_error {
                        ui.label(
                            RichText::new(format!("{} {err}", s.err_prefix))
                                .size(12.0)
                                .family(semibold_family())
                                .color(pal.text),
                        );
                    }
                    ui.add_space(8.0);
                    {
                        let anims = self.config.ui_animations;
                        let mut ed = Editor {
                            cfg: &mut self.config,
                            edit: &mut self.slider_edit,
                            animations: anims,
                            dirty: &mut self.config_dirty,
                        };
                        ed.int(
                            ui,
                            pal,
                            "send_rate_hz",
                            s.par_send_rate_t,
                            s.par_send_rate_d,
                            |c| &mut c.send_rate_hz,
                            MIN_GUI_SEND_HZ as f32..=MAX_GUI_SEND_HZ as f32,
                            s.unit_hz,
                        );
                        ed.int(
                            ui,
                            pal,
                            "hid_min_delta",
                            s.par_hid_delta_t,
                            s.par_hid_delta_d,
                            |c| &mut c.hid_min_delta,
                            0.0..=20.0,
                            "",
                        );
                        ed.int(
                            ui,
                            pal,
                            "keepalive_ms",
                            s.par_keepalive_t,
                            s.par_keepalive_d,
                            |c| &mut c.keepalive_ms,
                            100.0..=3000.0,
                            s.unit_ms,
                        );
                        ed.int(
                            ui,
                            pal,
                            "report_id",
                            s.par_report_id_t,
                            s.par_report_id_d,
                            |c| &mut c.report_id,
                            0.0..=255.0,
                            "",
                        );
                        ed.toggle(
                            ui,
                            pal,
                            "with_checksum",
                            s.par_checksum_t,
                            s.par_checksum_d,
                            |c| &mut c.with_checksum,
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        if chip_button(ui, pal, s.btn_reconnect, true, false, true).clicked() {
                            self.runtime.reconnect_hid();
                            self.set_toast(s.toast_reconnecting);
                        }
                        let hid_text = if self.snapshot.hid_connected {
                            s.now_connected_text(&self.snapshot.hid_interface)
                        } else {
                            s.now_not_found.to_string()
                        };
                        ui.label(RichText::new(hid_text).size(12.0).color(pal.text_dim));
                    });
                });

                // --- Files
                static_card(ui, pal, s.set_files_title, s.set_files_sub, |ui| {
                    {
                        let anims = self.config.ui_animations;
                        let mut ed = Editor {
                            cfg: &mut self.config,
                            edit: &mut self.slider_edit,
                            animations: anims,
                            dirty: &mut self.config_dirty,
                        };
                        ed.toggle(
                            ui,
                            pal,
                            "log_file",
                            s.par_log_file_t,
                            s.par_log_file_d,
                            |c| &mut c.log_file,
                        );
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if chip_button(ui, pal, s.btn_save_cfg, true, false, true).clicked() {
                            self.save_config_now();
                        }
                        if chip_button(ui, pal, s.btn_reload_cfg, false, false, true).clicked() {
                            self.reload_config_from_file();
                        }
                        if chip_button(ui, pal, s.btn_open_folder, false, false, true).clicked() {
                            let dir = exe_dir();
                            let _ = Command::new("explorer.exe").arg(&dir).spawn();
                        }
                        if chip_button(ui, pal, s.btn_reset_all, false, false, true).clicked() {
                            self.reset_all_defaults();
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("config.json: {}", config_path().display()))
                            .size(12.0)
                            .family(FontFamily::Monospace)
                            .color(pal.text_dim),
                    );
                    ui.label(RichText::new(s.files_hint).size(12.0).color(pal.text_dim));
                });
                ui.add_space(20.0);
            });
    }
}

// ---------------------------------------------------------------------------
// eframe App
// ---------------------------------------------------------------------------

impl eframe::App for GuiApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.snapshot = self.runtime.snapshot();
        self.sync_from_snapshot();
        self.process_pending_bind();
        self.apply_prefs_if_needed(&ctx);
        let pal = self.palette();
        let mut lang = self.lang();
        let now = ctx.input(|i| i.time);

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(pal.bg)
                    .inner_margin(Margin::symmetric(24, 16)),
            )
            .show(ui, |ui| {
                self.header(ui, &pal, &mut lang);
                ui.add_space(10.0);
                lang = self.lang();
                let s = S::get(lang);
                self.tabs(ui, &pal, s);
                ui.add_space(12.0);

                // Soft crossfade + small upward slide when switching tabs.
                let (alpha, slide) = if self.config.ui_animations {
                    let t = ((now - self.tab_started) / 0.26).clamp(0.0, 1.0) as f32;
                    let eased = ease_out_cubic(t);
                    if t < 1.0 {
                        ctx.request_repaint();
                    }
                    (0.18 + 0.82 * eased, (1.0 - eased) * 8.0)
                } else {
                    (1.0, 0.0)
                };
                ui.add_space(slide);
                ui.scope(|ui| {
                    ui.set_opacity(alpha);
                    match self.tab {
                        Tab::Main => self.osnova_tab(ui, &pal, s),
                        Tab::Debug => self.debug_tab(ui, &pal, s),
                        Tab::Settings => self.settings_tab(ui, &pal, s),
                    }
                });
            });

        // Live-apply config edits quickly (~40 ms) while runtime debounces its
        // `[config]` log line by ~250 ms, so sliders feel instant without log spam.
        if self.config_dirty {
            self.config_dirty = false;
            self.config_pending_since = Some(Instant::now());
        }
        if let Some(since) = self.config_pending_since {
            if since.elapsed() >= Duration::from_millis(40) {
                self.send_config_now();
            } else {
                ctx.request_repaint_after(Duration::from_millis(20));
            }
        }
        if self.slider_edit.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        if let Some((_, at)) = &self.toast {
            if at.elapsed() < Duration::from_secs(3) {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        // Adaptive repaint: full speed only while driving, testing, mocking or animating.
        let active = self.snapshot.game_state == GameState::InRace
            || self.snapshot.mock_active
            || self.snapshot.test_active
            || self.snapshot.levels.iter().any(|&l| l > 0);
        let delay = if active {
            Duration::from_millis(33)
        } else if self.config.ui_animations {
            Duration::from_millis(160)
        } else {
            Duration::from_millis(350)
        };
        ctx.request_repaint_after(delay);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.finalize();
    }
}

/// Starts the desktop GUI; returns an error if the OpenGL/window backend fails.
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1180.0, 840.0])
            .with_min_inner_size([940.0, 640.0])
            .with_icon(Arc::new(window_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "vader5-fh6-haptics",
        options,
        Box::new(|cc| Ok(Box::new(GuiApp::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_address_validation_rejects_reserved_and_bad_ports() {
        for lang in [Lang::Ru, Lang::En] {
            assert_eq!(
                validate_bind_addr(" 127.0.0.1:20440 ", lang).unwrap(),
                "127.0.0.1:20440"
            );
            for bad in [
                "127.0.0.1:5200",
                "127.0.0.1:5250",
                "127.0.0.1:5300",
                "127.0.0.1:0",
                "not-an-address",
                "127.0.0.1",
            ] {
                assert!(validate_bind_addr(bad, lang).is_err(), "{bad}");
            }
        }
        assert!(validate_bind_addr("127.0.0.1:5250", Lang::Ru)
            .unwrap_err()
            .contains("5200–5300"));
        assert!(validate_bind_addr("127.0.0.1:5250", Lang::En)
            .unwrap_err()
            .contains("5200–5300"));
    }

    #[test]
    fn hex_u16_parser_accepts_common_forms_and_rejects_zero() {
        for lang in [Lang::Ru, Lang::En] {
            assert_eq!(parse_hex_u16("37D7", lang).unwrap(), 0x37D7);
            assert_eq!(parse_hex_u16("0x2401", lang).unwrap(), 0x2401);
            assert_eq!(parse_hex_u16("0X00ff", lang).unwrap(), 0x00FF);
            assert!(parse_hex_u16("0000", lang).is_err());
            assert!(parse_hex_u16("", lang).is_err());
            assert!(parse_hex_u16("ZZZZ", lang).is_err());
            assert!(parse_hex_u16("10000", lang).is_err());
        }
    }

    #[test]
    fn default_preset_matches_calibrated_config_defaults() {
        let c = Config::default();
        // Default / «Основной» preset with new RT tuning and pulse shaping.
        assert_eq!(c.lt_slip_full, 4.0);
        assert_eq!(c.rt_slip_full, 18.0);
        assert_eq!(c.lt_max, 95);
        assert_eq!(c.lt_gamma, 1.0);
        assert_eq!(c.lt_attack, 1.0);
        assert_eq!(c.lt_release, 0.8);
        assert_eq!(c.lt_slew_up, 255.0);
        assert_eq!(c.lt_abs_pulse_hz, 7.5);
        assert_eq!(c.lt_abs_pulse_depth, 0.35);
        assert_eq!(c.lt_abs_pulse_shape, "sine");
        assert_eq!(c.lt_abs_pulse_duty, 0.50);
        assert_eq!(c.rt_max, 140);
        assert_eq!(c.rt_min_active, 16);
        assert_eq!(c.rt_gamma, 1.6);
        assert_eq!(c.rt_attack, 1.0);
        assert_eq!(c.rt_release, 0.8);
        assert_eq!(c.rt_slew_up, 255.0);
        assert!(c.rpm_enabled);
        assert_eq!(c.rpm_start_ratio, 0.92);
        assert_eq!(c.rpm_full_ratio, 0.97);
        assert_eq!(c.rpm_rt_max, 75);
        assert_eq!(c.rpm_pulse_hz, 7.5);
        assert_eq!(c.rpm_pulse_depth, 0.35);
        assert_eq!(c.rpm_pulse_shape, "sine");
        assert_eq!(c.rpm_pulse_duty, 0.50);
        assert!(c.shift_pulse_enabled);
        assert_eq!(c.shift_pulse_strength, 140);
        assert_eq!(c.shift_pulse_ms, 65);
        assert_eq!(c.grip_max, 210);
        assert_eq!(c.grip_min_active, 22);
        assert_eq!(c.grip_gamma, 1.2);
        assert_eq!(c.grip_deadzone, 0.04);
        assert_eq!(c.grip_gain, 1.1);
        assert_eq!(c.grip_rumble_gain, 0.5);
        assert_eq!(c.grip_impact_gain, 1.1);
        assert_eq!(c.impact_full_m, 0.055);
        assert_eq!(c.grip_attack, 0.36);
        assert_eq!(c.grip_release, 0.18);
        assert_eq!(c.grip_slip_deadzone, 1.1);
        assert_eq!(c.grip_slip_full, 16.0);
        assert_eq!(c.grip_slip_gain, 0.85);
        assert_eq!(c.drift_side_balance, 0.65);
        assert!(c.crash_enabled);
        assert_eq!(c.crash_accel_threshold, 42.0);
        assert_eq!(c.crash_accel_full, 130.0);
        assert_eq!(c.crash_grip_max, 255);
        assert_eq!(c.crash_hold_ms, 65);
        assert_eq!(c.crash_decay_ms, 160);
        assert_eq!(c.crash_impact_threshold, 0.065);
        assert_eq!(c.crash_side_balance, 0.40);
        assert_eq!(c.ui_font, "google_sans");
        assert_eq!(c.ui_lang, "ru");

        let base = Config::default();
        let p = preset_config(&base, Preset::Default);
        assert_eq!(tuning_only(&p), tuning_only(&c));
        assert_eq!(detect_preset(&c), Some(Preset::Default));
    }

    #[test]
    fn named_presets_have_expected_tuning_and_keep_transport_and_ui() {
        let mut base = Config::default();
        base.bind_addr = "127.0.0.1:21000".into();
        base.send_rate_hz = 45;
        base.ui_theme = "light".into();
        base.ui_font = "jetbrains_mono".into();
        base.ui_lang = "en".into();
        base.ui_scale_percent = 115;
        base.ui_animations = false;
        base.vid = 0x1234;
        base.pid = 0x5678;

        for preset in PRESETS {
            let c = preset_config(&base, preset);
            assert_eq!(c.bind_addr, "127.0.0.1:21000");
            assert_eq!(c.send_rate_hz, 45);
            assert_eq!(c.vid, 0x1234);
            assert_eq!(c.pid, 0x5678);
            assert_eq!(c.ui_theme, "light");
            assert_eq!(c.ui_font, "jetbrains_mono");
            assert_eq!(c.ui_lang, "en");
            assert_eq!(c.ui_scale_percent, 115);
            assert!(!c.ui_animations);
            assert_eq!(c.clone().sanitized(), c);
            assert_eq!(detect_preset(&c), Some(preset));
        }

        // Dry Track / Сухой спорт (config.sport.json).
        let dry = preset_config(&base, Preset::DryTrack);
        assert_eq!(dry.slip_deadzone, 0.9);
        assert_eq!(dry.lt_slip_full, 4.0);
        assert_eq!(dry.rt_slip_full, 6.0);
        assert!(dry.rpm_enabled);
        assert_eq!(dry.rpm_start_ratio, 0.9);
        assert_eq!(dry.rpm_full_ratio, 0.95);
        assert_eq!(dry.rpm_rt_max, 45);
        assert_eq!(dry.rpm_pulse_hz, 6.5);
        assert!(dry.shift_pulse_enabled);
        assert_eq!(dry.shift_pulse_strength, 90);
        assert_eq!(dry.shift_pulse_ms, 70);
        assert_eq!(dry.lt_max, 110);
        assert_eq!(dry.rt_max, 90);
        assert_eq!(dry.rt_min_active, 8);
        assert_eq!(dry.rt_gamma, 1.0);
        assert_eq!(dry.lt_attack, 1.0);
        assert_eq!(dry.lt_release, 1.0);
        assert_eq!(dry.lt_slew_up, 255.0);
        assert_eq!(dry.lt_abs_pulse_hz, 0.0);
        assert_eq!(dry.rt_attack, 1.0);
        assert_eq!(dry.rt_release, 1.0);
        assert_eq!(dry.rt_slew_up, 255.0);
        assert_eq!(dry.drift_side_balance, 0.8);
        assert_eq!(dry.grip_rumble_gain, 0.4);
        assert_eq!(dry.grip_impact_gain, 1.2);
        assert_eq!(dry.grip_attack, 1.0);
        assert_eq!(dry.grip_release, 1.0);
        assert_eq!(dry.grip_slip_deadzone, 1.0);
        assert_eq!(dry.grip_slip_full, 8.0);
        assert_eq!(dry.grip_slip_gain, 0.7);

        // Drift & Gravel / Дрифт и гравий (config.drift.json).
        let drift = preset_config(&base, Preset::DriftGravel);
        assert_eq!(drift.rt_slip_full, 30.0);
        assert_eq!(drift.rpm_start_ratio, 0.86);
        assert_eq!(drift.rpm_full_ratio, 0.95);
        assert_eq!(drift.rpm_rt_max, 30);
        assert_eq!(drift.rpm_pulse_hz, 0.0);
        assert_eq!(drift.shift_pulse_strength, 100);
        assert_eq!(drift.shift_pulse_ms, 80);
        assert_eq!(drift.rt_max, 120);
        assert_eq!(drift.rt_min_active, 8);
        assert_eq!(drift.rt_gamma, 0.7);
        assert_eq!(drift.rt_release, 1.0);
        assert_eq!(drift.drift_side_balance, 0.9);
        assert_eq!(drift.grip_max, 225);
        assert_eq!(drift.grip_gamma, 0.85);
        assert_eq!(drift.grip_rumble_gain, 0.3);
        assert_eq!(drift.grip_slip_deadzone, 2.0);
        assert_eq!(drift.grip_slip_full, 35.0);
        assert_eq!(drift.grip_slip_gain, 0.95);

        // Smooth Comfort / Мягкий комфорт (config.comfort.json).
        let comfort = preset_config(&base, Preset::SmoothComfort);
        assert_eq!(comfort.lt_slip_full, 6.0);
        assert_eq!(comfort.rt_slip_full, 18.0);
        assert!(!comfort.rpm_enabled);
        assert_eq!(comfort.rpm_start_ratio, 0.86);
        assert_eq!(comfort.rpm_full_ratio, 0.95);
        assert_eq!(comfort.rpm_rt_max, 55);
        assert_eq!(comfort.rpm_pulse_hz, 0.0);
        assert!(!comfort.shift_pulse_enabled);
        assert_eq!(comfort.shift_pulse_strength, 75);
        assert_eq!(comfort.shift_pulse_ms, 80);
        assert_eq!(comfort.crash_grip_max, 170);
        assert_eq!(comfort.lt_max, 65);
        assert_eq!(comfort.rt_max, 55);
        assert_eq!(comfort.rt_min_active, 8);
        assert_eq!(comfort.rt_gamma, 1.0);
        assert_eq!(comfort.rt_release, 1.0);
        assert_eq!(comfort.lt_attack, 0.5);
        assert_eq!(comfort.lt_release, 0.22);
        assert_eq!(comfort.lt_slew_up, 28.0);
        assert_eq!(comfort.lt_abs_pulse_hz, 0.0);
        assert_eq!(comfort.grip_max, 140);
        assert_eq!(comfort.grip_rumble_gain, 0.4);
        assert_eq!(comfort.grip_impact_gain, 1.0);
        assert_eq!(comfort.grip_release, 0.14);
        assert_eq!(comfort.grip_slip_full, 25.0);
    }

    #[test]
    fn detect_preset_tolerates_f32_round_trip_noise() {
        // Review example: JSON round-trip noise on float fields must not break detection.
        let noisy_default = Config {
            grip_attack: 0.35999998,
            lt_gamma: 1.0000001,
            rt_gamma: 1.6000001,
            ..Config::default()
        };
        assert_eq!(detect_preset(&noisy_default), Some(Preset::Default));

        const FLOAT_KEYS: [&str; 25] = [
            "grip_attack",
            "grip_release",
            "grip_gamma",
            "grip_gain",
            "grip_rumble_gain",
            "grip_impact_gain",
            "grip_slip_deadzone",
            "grip_slip_full",
            "grip_slip_gain",
            "lt_gamma",
            "rt_gamma",
            "lt_attack",
            "lt_release",
            "rt_attack",
            "rt_release",
            "lt_slip_full",
            "rt_slip_full",
            "lt_abs_pulse_hz",
            "lt_abs_pulse_depth",
            "lt_abs_pulse_duty",
            "rpm_start_ratio",
            "rpm_full_ratio",
            "rpm_pulse_hz",
            "rpm_pulse_depth",
            "rpm_pulse_duty",
        ];
        for preset in PRESETS {
            let config = preset_config(&Config::default(), preset);
            let text = config.to_json_pretty().unwrap();
            let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
            let obj = value.as_object_mut().unwrap();
            for key in FLOAT_KEYS {
                let Some(v) = obj.get(key).and_then(|v| v.as_f64()) else {
                    continue;
                };
                let noisy = (v as f32) * (1.0 + 1e-7) - 2e-8;
                obj.insert(key.to_string(), serde_json::json!(noisy));
            }
            let noisy = config::parse_str(&serde_json::to_string(&value).unwrap()).unwrap();
            assert_eq!(
                detect_preset(&noisy),
                Some(preset),
                "noisy JSON round-trip lost preset {preset:?}"
            );
            // Shape strings must also survive the JSON round-trip unchanged.
            let clean = config::parse_str(&config.to_json_pretty().unwrap()).unwrap();
            assert_eq!(
                clean, config,
                "plain JSON round-trip changed preset {preset:?}"
            );
            assert_eq!(clean.lt_abs_pulse_shape, config.lt_abs_pulse_shape);
            assert_eq!(clean.rpm_pulse_shape, config.rpm_pulse_shape);
        }
    }

    #[test]
    fn pulse_fields_participate_in_preset_detection() {
        let base = Config::default();
        let cases = [
            (
                "lt_abs_pulse_depth",
                Config {
                    lt_abs_pulse_depth: 0.6,
                    ..base.clone()
                },
            ),
            (
                "lt_abs_pulse_shape",
                Config {
                    lt_abs_pulse_shape: "square".to_string(),
                    ..base.clone()
                },
            ),
            (
                "lt_abs_pulse_duty",
                Config {
                    lt_abs_pulse_duty: 0.7,
                    ..base.clone()
                },
            ),
            (
                "rpm_pulse_depth",
                Config {
                    rpm_pulse_depth: 0.6,
                    ..base.clone()
                },
            ),
            (
                "rpm_pulse_shape",
                Config {
                    rpm_pulse_shape: "square".to_string(),
                    ..base.clone()
                },
            ),
            (
                "rpm_pulse_duty",
                Config {
                    rpm_pulse_duty: 0.7,
                    ..base.clone()
                },
            ),
        ];
        for (name, cfg) in cases {
            assert_eq!(
                detect_preset(&cfg),
                None,
                "changing {name} must clear the Default preset highlight"
            );
        }
    }

    #[test]
    fn slider_text_commit_keeps_exact_values_and_ignores_unchanged_text() {
        let range = 0.0..=20.0;
        let mut v = 7.2_f32;
        assert!(!commit_slider_text(&mut v, "7.2", "7.2", &range));
        assert_eq!(v, 7.2);
        let mut v = 0.32_f32;
        assert!(!commit_slider_text(&mut v, "0.32", "0.32", &range));
        assert_eq!(v, 0.32);
        // Really new text keeps the exact value instead of snapping to step=0.1.
        assert!(commit_slider_text(&mut v, "0.321", "0.32", &range));
        assert_eq!(v, 0.321);
        // Out-of-range input is clamped to the slider range.
        assert!(commit_slider_text(&mut v, "99", "0.321", &range));
        assert_eq!(v, 20.0);
        assert!(commit_slider_text(&mut v, "-5", "20.0", &range));
        assert_eq!(v, 0.0);
        assert!(!commit_slider_text(&mut v, "NaN", "0.0", &range));
        assert_eq!(v, 0.0);
    }

    #[test]
    fn localize_error_translates_known_errors_for_english_only() {
        use crate::i18n::localize_error;
        let ru = "не удалось занять UDP 127.0.0.1:20440: Address already in use. Возможно, порт уже занят другим экземпляром утилиты";
        assert_eq!(localize_error(ru, Lang::Ru), ru);
        assert_eq!(
            localize_error(ru, Lang::En),
            "could not bind UDP 127.0.0.1:20440: Address already in use. The port may already be in use by another instance of the utility"
        );
        let json = r"некорректный JSON: expected value at line 1 column 3 в C:\game\config.json";
        assert_eq!(
            localize_error(json, Lang::En),
            r"invalid JSON: expected value at line 1 column 3 in C:\game\config.json"
        );
        assert_eq!(
            localize_error(
                r"не удалось записать C:\game\config.json: Access is denied. (os error 5)",
                Lang::En
            ),
            r"could not write C:\game\config.json: Access is denied. (os error 5)"
        );
        assert_eq!(
            localize_error(
                r"C:\game\config.json удалён или недоступен; оставляю прежний конфиг",
                Lang::En
            ),
            r"C:\game\config.json was removed or is unavailable; keeping the previous config"
        );
        assert_eq!(
            S::get(Lang::En).fmt_socket(ru),
            "Socket: could not bind UDP 127.0.0.1:20440: Address already in use. The port may already be in use by another instance of the utility"
        );
    }

    #[test]
    fn reset_to_default_preset_returns_to_default_tuning() {
        let mut base = Config::default();
        base.bind_addr = "127.0.0.1:22222".into();
        base.ui_font = "jetbrains_mono".into();
        let drifted = preset_config(&base, Preset::DriftGravel);
        assert_eq!(detect_preset(&drifted), Some(Preset::DriftGravel));
        let reset = preset_config(&drifted, Preset::Default);
        assert_eq!(detect_preset(&reset), Some(Preset::Default));
        assert_eq!(reset.bind_addr, "127.0.0.1:22222");
        assert_eq!(reset.ui_font, "jetbrains_mono");
    }

    #[test]
    fn about_metadata_matches_cargo_manifest_and_release_files() {
        assert_eq!(env!("CARGO_PKG_VERSION"), "0.2.0-beta");
        assert_eq!(env!("CARGO_PKG_LICENSE"), "MIT");
        assert!(env!("CARGO_PKG_AUTHORS").contains("anquopen"));
        assert_eq!(
            env!("CARGO_PKG_REPOSITORY"),
            "https://github.com/anquopen/vader5pro-fh6-haptics"
        );

        let ru = S::get(Lang::Ru);
        let en = S::get(Lang::En);
        assert_eq!(ru.about_title, "О программе");
        assert_eq!(en.about_title, "About");
        assert_eq!(ru.about_version(), "Бета 0.2 (v0.2.0-beta)");
        assert_eq!(en.about_version(), "Beta 0.2 (v0.2.0-beta)");
        assert_eq!(ABOUT_AUTHOR, "anquopen");
        assert_eq!(
            ABOUT_GITHUB_URL,
            "https://github.com/anquopen/vader5pro-fh6-haptics"
        );
        assert_eq!(ru.about_license, "MIT License");
        assert_eq!(en.about_license, "MIT License");
        assert!(ru.about_fonts_note.contains("SIL OFL 1.1"));
        assert!(en.about_fonts_note.contains("SIL Open Font License 1.1"));
        assert_eq!(ru.about_copy_link, "Копировать ссылку");
        assert_eq!(en.about_copy_link, "Copy link");

        let license = include_str!("../LICENSE");
        assert!(license.contains("MIT License"));
        assert!(license.contains("Copyright (c) 2026 anquopen"));
        let third = include_str!("../THIRD_PARTY_LICENSES.md");
        for needle in [
            "Google Sans",
            "2025 The Google Sans Project Authors",
            "JetBrains Mono",
            "SIL Open Font License 1.1",
            "epaint_default_fonts",
            "Hack Regular",
            "Ubuntu Light",
            "emoji-icon-font",
            "libsdl-org/SDL",
            "ForzaTuningAdvisor",
            "eframe",
            "hidapi",
            "serde_json",
        ] {
            assert!(
                third.contains(needle),
                "THIRD_PARTY_LICENSES missing {needle}"
            );
        }
        let readme = include_str!("../README.md");
        for needle in [
            "Vader5Pro Haptic Manager for FH6",
            "v0.2.0-beta",
            "CHANGELOG.md",
            "Allow third-party apps to take over",
            "Vibration Scale",
            "Steam Input",
            "not affiliated with Flydigi, Valve, Microsoft, or Playground Games",
            "SmartScreen",
            "cargo build --release",
        ] {
            assert!(readme.contains(needle), "README missing {needle}");
        }
        let forbidden = [
            concat!("C:", "\\", "Users", "\\"),
            concat!("App", "Data", "\\", "Roaming"),
            concat!("Prism", "Launcher"),
        ];
        for needle in forbidden {
            assert!(
                !readme.contains(needle),
                "README leaks local path: {needle}"
            );
            assert!(!third.contains(needle));
        }
    }

    #[test]
    fn localization_covers_both_languages_and_age_formatting() {
        let ru = S::get(Lang::Ru);
        let en = S::get(Lang::En);
        assert_ne!(ru.tab_main, en.tab_main);
        assert_eq!(ru.presets_title, "Пресеты");
        assert_eq!(en.presets_title, "Presets");
        assert_eq!(ru.preset_default, "Основной");
        assert_eq!(en.preset_default, "Default");
        assert_eq!(ru.age_text_short(Some(376_455.0)), "> 5 с");
        assert_eq!(en.age_text_short(Some(376_455.0)), "> 5 s");
        assert_eq!(ru.age_text_short(Some(350.0)), "350 мс");
        assert_eq!(en.age_text_short(Some(350.0)), "350 ms");
        assert_eq!(ru.age_text_short(None), "—");
        // Steam Input must stay enabled (memo correctness) in both languages.
        assert!(ru
            .memo_lines
            .iter()
            .any(|l| l.contains("Steam Input оставить включённым")));
        assert!(en
            .memo_lines
            .iter()
            .any(|l| l.contains("Keep Steam Input enabled")));
        assert!(!ru
            .memo_lines
            .iter()
            .any(|l| l.contains("Steam Input = Отключить")));
        // Gamepad status sub must not contain usage_page clutter.
        let line = ru.hid_line(Some(1), 0.0);
        assert_eq!(line, "Интерфейс #1 · 0.0 мс");
        assert!(!line.contains("usage_page"));
        assert_eq!(en.hid_line(Some(1), 0.0), "Interface #1 · 0.0 ms");
        assert_eq!(ru.hid_line(None, 2.4), "HID · 2.4 мс");
    }

    #[test]
    fn fonts_build_for_all_three_modes_and_contain_cyrillic_capable_google_sans() {
        for mode in ["google_sans", "jetbrains_mono", "system"] {
            let defs = build_fonts(mode);
            assert!(!defs
                .families
                .get(&FontFamily::Proportional)
                .unwrap()
                .is_empty());
            assert!(!defs.families.get(&semibold_family()).unwrap().is_empty());
            assert!(!defs
                .families
                .get(&FontFamily::Monospace)
                .unwrap()
                .is_empty());
            assert!(defs.font_data.contains_key("google_sans_regular"));
            assert!(defs.font_data.contains_key("jetbrains_mono_regular"));
        }
        let g = build_fonts("google_sans");
        assert_eq!(
            g.families.get(&FontFamily::Proportional).unwrap()[0],
            "google_sans_regular"
        );
        assert_eq!(
            g.families.get(&FontFamily::Monospace).unwrap()[0],
            "jetbrains_mono_regular"
        );
        assert_eq!(
            g.families.get(&semibold_family()).unwrap()[0],
            "google_sans_bold"
        );
        let j = build_fonts("jetbrains_mono");
        assert_eq!(
            j.families.get(&FontFamily::Proportional).unwrap()[0],
            "jetbrains_mono_regular"
        );
        assert_eq!(
            j.families.get(&FontFamily::Monospace).unwrap()[0],
            "jetbrains_mono_regular"
        );
        assert_eq!(
            j.families.get(&semibold_family()).unwrap()[0],
            "jetbrains_mono_semibold"
        );
    }

    #[test]
    fn easing_is_smooth_and_spring_overshoots_gently() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.5);
        assert!(ease_spring(0.0).abs() < 1e-5);
        assert!((ease_spring(1.0) - 1.0).abs() < 1e-6);
        let peak = (0..=100)
            .map(|i| ease_spring(i as f32 / 100.0))
            .fold(0.0f32, f32::max);
        assert!(peak > 1.0 && peak < 1.2, "spring peak {peak}");
    }

    #[test]
    fn log_filters_split_events_and_errors() {
        let info = "[12:00:00] [status] udp=60/s";
        let event = "[12:00:00] [race] IsRaceOn=1 — телеметрия пошла";
        let warn = "[12:00:01] [warn] [hid] медленная запись";
        let err = "[12:00:02] [error] [hid] ошибка write";
        assert!(log_matches(info, LogFilter::All));
        assert!(!log_matches(info, LogFilter::Events));
        assert!(log_matches(event, LogFilter::Events));
        assert!(log_matches(warn, LogFilter::Errors));
        assert!(log_matches(err, LogFilter::Errors));
        assert!(!log_matches(warn, LogFilter::Events));
        assert!(!log_matches(event, LogFilter::Errors));
    }

    #[test]
    fn interface_number_parsing_strips_usage_page_for_status_card() {
        assert_eq!(parse_iface_num("if=1 · usage_page=0xFFA0"), Some(1));
        assert_eq!(parse_iface_num("if=0 · usage_page=0xFFA0"), Some(0));
        assert_eq!(parse_iface_num("—"), None);
        assert_eq!(interface_short(Some(1), Lang::Ru), "Интерфейс #1");
        assert_eq!(interface_short(Some(1), Lang::En), "Interface #1");
    }
}
