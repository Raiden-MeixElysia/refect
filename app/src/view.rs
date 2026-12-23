//! The Refect window: a dock for navigation and quick actions, a sidebar for preset info,
//! and the equalizer workspace (response curve, band faders, band inspector).

use crate::icons as ic;
use crate::prefs::{Accent, CornerStyle, Omarchy, PresetFilter, PresetSort, TextSize, ThemeMode, UiFont, VizStyle};
use crate::presets::{Entry, Group, BANDS};
use crate::{
    db_to_norm, freq_to_norm, norm_to_db, norm_to_freq, norm_to_q, q_to_norm, round1, round_freq,
    OnlineCatalogEntry, Refect, SettingsTab, Workspace, FREQ_RANGE, GAIN_RANGE, PREAMP_RANGE, Q_RANGE, STATE_ERROR,
    STATE_RUNNING, STATE_STARTING,
};
use refect_dsp::{response, Band, BandKind, Preset};
use rune::tok::{motion, Family};
use rune::{
    canvas, col, el, oklch, row, text as rune_text, text_input, Align, Color, Cx, Drag, El, LineCap,
    Phase, ScrollSpec, Shadow, Shape, TextStyle, Transition, Tx,
};
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

thread_local! {
    /// Interface font, text scale and corner softness for the frame being laid out.
    static LOOK: Cell<(UiFont, TextSize, CornerStyle)> =
        const { Cell::new((UiFont::Sans, TextSize::Default, CornerStyle::Default)) };
    /// The desktop's light/dark preference from the most recent frame, for the plugin.
    static SYSTEM_DARK: Cell<bool> = const { Cell::new(true) };
    /// The desktop's reduced-motion preference from the most recent frame, for the plugin.
    static REDUCED_MOTION: Cell<bool> = const { Cell::new(false) };
    /// Window width from the most recent layout pass, used for responsive breakpoints.
    static WINDOW_W: Cell<f32> = const { Cell::new(1120.0) };
    /// Tiled windows often lose vertical space as well as width; use a denser workspace there.
    static MINI_WINDOW: Cell<bool> = const { Cell::new(false) };
    /// True once the window has completed at least one layout pass.
    static WINDOW_MEASURED: Cell<bool> = const { Cell::new(false) };
    /// Responsive chrome/spacing scale factor derived from the window width and user zoom.
    static UI_SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// User zoom factor adjusted with Ctrl+Shift++ / Ctrl+Shift+- / Ctrl+Shift+0.
    static USER_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

/// Smoothly maps window width to a UI spacing scale factor with a gentle continuous
/// ramp (no sudden stepping while dragging a window border or tiling).
fn window_scale(width: f32) -> f32 {
    if width <= 960.0 {
        0.94
    } else if width < 1200.0 {
        0.94 + (width - 960.0) / 240.0 * 0.06
    } else if width < 1800.0 {
        1.0 + (width - 1200.0) / 600.0 * 0.06
    } else {
        1.06
    }
}

/// Scale a chrome or spacing length by the current responsive UI scale factor.
fn sc(value: f32) -> f32 {
    value * UI_SCALE.with(|c| c.get())
}

/// Scale an icon with the current UI scale/user zoom, clamped so glyphs stay crisp
/// and proportional next to scaled text and controls.
fn ico(glyph: &'static rune::Icon, size: f32) -> El {
    let k = UI_SCALE.with(|c| c.get()).clamp(0.88, 1.35);
    rune::icon(glyph, (size * k).round())
}

/// All interface text goes through here; no drop shadow is applied.
fn text(content: impl Into<String>) -> El {
    rune_text(content)
}

/// Below this width the preset sidebar auto-collapses and opens as a drawer on demand.
const SIDEBAR_COLLAPSE_W: f32 = 1100.0;
/// Below this width secondary title-bar actions move into an overflow menu.
const TITLE_OVERFLOW_W: f32 = 1040.0;
/// Compact workstation layout for common half-screen/tiled window sizes.
const MINI_WINDOW_W: f32 = 1100.0;
const MINI_WINDOW_H: f32 = 640.0;

pub(crate) fn is_narrow_window() -> bool {
    WINDOW_W.with(|c| c.get()) < SIDEBAR_COLLAPSE_W
}

/// True only after a layout pass has measured the window as wide, so startup scenes
/// never discard `sidebar_open` or `show_title_menu` before the first frame.
pub(crate) fn is_wide_measured() -> bool {
    WINDOW_MEASURED.with(|c| c.get()) && !is_narrow_window()
}

pub(crate) fn title_overflow() -> bool {
    WINDOW_W.with(|c| c.get()) < TITLE_OVERFLOW_W
}

pub(crate) fn title_fits_measured() -> bool {
    WINDOW_MEASURED.with(|c| c.get()) && !title_overflow()
}

fn is_mini_window() -> bool {
    MINI_WINDOW.with(|c| c.get())
}

/// Blink cadence for the focused field's caret. The visible phase starts a little longer so
/// the caret reads immediately after focus or typing.
const CARET_ON: f64 = 0.55;
const CARET_PERIOD: f64 = 1.0;

/// A leading thin space keeps the focused caret off the placeholder's first glyph while
/// preserving the hint for empty fields.
fn placeholder(label: &str) -> String {
    format!("\u{2009}{label}")
}

fn focused_text_signature(s: &Refect) -> Option<u64> {
    let (which, edit) = if s.query.focused {
        (1u8, &s.query)
    } else if s.catalog_query.focused {
        (2u8, &s.catalog_query)
    } else if s.theme_query.focused {
        (3u8, &s.theme_query)
    } else if s.new_name.focused {
        (4u8, &s.new_name)
    } else {
        return None;
    };
    let mut h = DefaultHasher::new();
    which.hash(&mut h);
    edit.text.hash(&mut h);
    edit.anchor.hash(&mut h);
    edit.focus.hash(&mut h);
    edit.preedit.hash(&mut h);
    Some(h.finish())
}

/// Restart the caret's visible phase as soon as the view sees a focus, text or selection
/// change, before the next poll runs.
pub(crate) fn note_caret_input(s: &Refect) {
    let signature = focused_text_signature(s).unwrap_or(0);
    let mut caret = s.caret.get();
    if caret.signature != signature {
        caret.signature = signature;
        caret.visible = true;
        caret.epoch = None;
        s.caret.set(caret);
    }
}

/// Blink the focused text field's caret using the runtime clock. Resets to visible whenever
/// focus, text or selection changes, and holds still when reduced motion is requested.
pub(crate) fn step_caret_blink(s: &Refect, t: f64, tx: &mut Tx) -> bool {
    let signature = focused_text_signature(s).unwrap_or(0);
    let mut caret = s.caret.get();
    let reduced = REDUCED_MOTION.with(|c| c.get());
    if signature == 0 || reduced {
        let changed = !caret.visible || caret.signature != signature || caret.epoch.is_some();
        caret.signature = signature;
        caret.visible = true;
        caret.epoch = None;
        s.caret.set(caret);
        return changed;
    }
    if caret.signature != signature || caret.epoch.is_none() {
        caret.signature = signature;
        caret.visible = true;
        caret.epoch = Some(t);
        s.caret.set(caret);
        tx.wake_after(Duration::from_secs_f64(CARET_ON));
        return true;
    }
    let epoch = caret.epoch.unwrap_or(t);
    let phase = (t - epoch).max(0.0).rem_euclid(CARET_PERIOD);
    let visible = phase < CARET_ON;
    let changed = visible != caret.visible;
    caret.visible = visible;
    s.caret.set(caret);
    let next = if visible { CARET_ON - phase } else { CARET_PERIOD - phase };
    tx.wake_after(Duration::from_secs_f64(next.max(0.01)));
    changed
}

/// Caret colour for an app text field: the theme's text colour while the blink phase is on,
/// transparent while off. Position and horizontal scrolling stay exact because Rune's text
/// input paints the caret.
fn caret_color(s: &Refect, p: &Paint) -> Color {
    if s.caret.get().visible { p.c.text } else { Color::TRANSPARENT }
}

/// Advance the smoothed window width toward the last measured viewport width. Called from
/// poll before each view so responsive scale and breakpoint changes glide instead of jumping;
/// schedules short wakeups only while the spring is moving.
pub(crate) fn step_resize(s: &Refect, t: f64, tx: &mut Tx) -> bool {
    let mut r = s.resize.get();
    if !r.measured {
        return false;
    }
    let dt = (t - r.last_t).clamp(0.0, 0.1) as f32;
    r.last_t = t;
    let reduced = REDUCED_MOTION.with(|c| c.get());
    let mut changed = false;
    if reduced {
        if (r.shown - r.target).abs() > 0.001 || r.vel != 0.0 {
            r.shown = r.target;
            r.vel = 0.0;
            changed = true;
        }
    } else {
        let x = r.shown - r.target;
        if x.abs() > 0.02 || r.vel.abs() > 0.05 {
            if dt > 0.0 {
                // Exact critically damped spring step, stable for variable frame times.
                // A resize is continuously driven by the compositor. Settle quickly so
                // the workspace follows tiling and drag-resize without a rubbery tail.
                let omega = 30.0f32;
                let e = (-omega * dt).exp();
                let temp = (r.vel + omega * x) * dt;
                let next_x = (x + temp) * e;
                let next_v = (r.vel - omega * temp) * e;
                r.shown = r.target + next_x;
                r.vel = next_v;
                if next_x.abs() < 0.015 && next_v.abs() < 0.06 {
                    r.shown = r.target;
                    r.vel = 0.0;
                }
                changed = true;
            }
            if (r.shown - r.target).abs() > 0.005 || r.vel != 0.0 {
                tx.wake_after(Duration::from_millis(8));
            }
        } else if x != 0.0 || r.vel != 0.0 {
            r.shown = r.target;
            r.vel = 0.0;
            changed = true;
        }
    }
    s.resize.set(r);
    changed
}

/// Root layout hook: the window rect changing (including the final configure of a drag) wakes
/// poll so the spring always settles, even when no other frame request is pending.
pub(crate) fn note_window_layout(s: &mut Refect, [_x, _y, w, h]: [f32; 4], tx: &mut Tx) {
    if w <= 1.0 {
        return;
    }
    // Use the actual root layout rect as the source of truth. On scaled displays
    // Rune's cached layout_size can lag a compositor tile/configure by one frame.
    MINI_WINDOW.with(|c| c.set(w <= MINI_WINDOW_W || h <= MINI_WINDOW_H));
    let mut sb = s.sidebar.get();
    if !sb.measured {
        let open = if w < SIDEBAR_COLLAPSE_W { s.sidebar_open } else { s.sidebar_pinned };
        let target = if open { SIDEBAR_W } else { 0.0 };
        sb.measured = true;
        sb.target = target;
        sb.shown = target;
        sb.vel = 0.0;
        sb.last_t = 0.0;
        s.sidebar.set(sb);
        // Mount the sidebar whole on its first frame so it never fades in over the workspace.
        tx.instant();
    }
    let reduced = REDUCED_MOTION.with(|c| c.get());
    let mut r = s.resize.get();
    if !r.measured {
        r.measured = true;
        r.target = w;
        r.shown = w;
        r.vel = 0.0;
        s.resize.set(r);
        return;
    }
    if (r.target - w).abs() > 0.25 {
        r.target = w;
        if reduced {
            r.shown = w;
            r.vel = 0.0;
        }
        s.resize.set(r);
    }
    if !reduced && ((r.shown - r.target).abs() > 0.01 || r.vel != 0.0) {
        tx.wake_after(Duration::from_millis(8));
    }
}

/// The sidebar's full width when it should be visible for the current window width and
/// open/pinned state, or zero when it is collapsed.
pub(crate) fn sidebar_target(s: &Refect) -> f32 {
    let open = if is_narrow_window() { s.sidebar_open } else { s.sidebar_pinned };
    if open { SIDEBAR_W } else { 0.0 }
}

/// Advance the sidebar width toward its target. The shell clips the pane while it is
/// collapsing, so the main workspace can grow into that space smoothly.
pub(crate) fn step_sidebar(s: &Refect, t: f64, tx: &mut Tx) -> bool {
    let mut r = s.sidebar.get();
    if !r.measured {
        let target = sidebar_target(s);
        r.measured = true;
        r.target = target;
        r.shown = target;
        r.vel = 0.0;
        s.sidebar.set(r);
        return false;
    }
    let target = sidebar_target(s);
    let dt = (t - r.last_t).clamp(0.0, 0.1) as f32;
    r.last_t = t;
    let reduced = REDUCED_MOTION.with(|c| c.get()) || !s.sidebar_animation;
    let mut changed = false;
    if reduced {
        if (r.shown - target).abs() > 0.01 || r.vel != 0.0 {
            r.shown = target;
            r.vel = 0.0;
            changed = true;
        }
    } else {
        let x = r.shown - target;
        if x.abs() > 0.05 || r.vel.abs() > 0.1 {
            if dt > 0.0 {
                // Same critically damped spring as the window width; a little faster so a
                // drawer open/close feels immediate.
                let omega = 16.0f32;
                let e = (-omega * dt).exp();
                let temp = (r.vel + omega * x) * dt;
                let next_x = (x + temp) * e;
                let next_v = (r.vel - omega * temp) * e;
                r.shown = target + next_x;
                r.vel = next_v;
                if next_x.abs() < 0.05 && next_v.abs() < 0.08 {
                    r.shown = target;
                    r.vel = 0.0;
                }
                changed = true;
            }
            if (r.shown - target).abs() > 0.05 || r.vel != 0.0 {
                tx.wake_after(Duration::from_millis(8));
            }
        } else if x != 0.0 || r.vel != 0.0 {
            r.shown = target;
            r.vel = 0.0;
            changed = true;
        }
    }
    s.sidebar.set(r);
    changed
}

fn set_look(font: UiFont, size: TextSize, corner: CornerStyle) {
    LOOK.with(|c| c.set((font, size, corner)));
}

/// Text style using the selected interface typeface and text scale. Monospaced readouts keep
/// their mono family.
fn ts(size: f32, weight: f32) -> TextStyle {
    let (font, text_size, _) = LOOK.with(|c| c.get());
    // User zoom is applied at the root as a true scale, so text stays in layout units here
    // and the whole interface (including chrome and text) zooms together.
    let style = TextStyle::new(((size * text_size.factor()) * 100.0).round() / 100.0, weight);
    if style.family == Family::Sans {
        style.family(font.family())
    } else {
        style
    }
}

/// Scale a card or button corner radius by the selected corner style.
fn rr(value: f32) -> f32 {
    value * LOOK.with(|c| c.get().2.factor())
}

/// Vertical span of the response graph in dB.
const DB_VIEW: f32 = 18.0;
/// Fader geometry. Values in the tests assume a 100 pt knob travel (FADER_H - FADER_KNOB_H).
const FADER_H: f32 = 112.0;
const FADER_KNOB_H: f32 = 12.0;
const FADER_KNOB_W: f32 = 20.0;
/// Width of the pill behind a fader (and its hover target), centred in the column.
const FADER_VISUAL_W: f32 = 36.0;
const FADERS_CARD_H: f32 = 164.0;
const FADER_LABEL_H: f32 = 14.0;
/// Horizontal slider geometry in the inspector.
const SLIDER_H: f32 = 22.0;
const SLIDER_KNOB: f32 = 12.0;
/// Height of the output spectrum strip inside the response card, and of the apps card.
const VIZ_H: f32 = 22.0;
const APPS_H: f32 = 104.0;
const APP_SLIDER_W: f32 = 132.0;
const APP_KNOB: f32 = 10.0;

const DOCK_W: f32 = 52.0;
const SIDEBAR_W: f32 = 232.0;

const FREQ_TICKS: [(f32, &str); 10] = [
    (20.0, "20"),
    (50.0, "50"),
    (100.0, "100"),
    (200.0, "200"),
    (500.0, "500"),
    (1_000.0, "1k"),
    (2_000.0, "2k"),
    (5_000.0, "5k"),
    (10_000.0, "10k"),
    (20_000.0, "20k"),
];

const DB_TICKS: [(f32, &str); 5] = [
    (18.0, "+18"),
    (9.0, "+9"),
    (0.0, "0"),
    (-9.0, "-9"),
    (-18.0, "-18"),
];

// ---------------------------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Palette {
    bg: Color,
    rail: Color,
    panel: Color,
    panel_hi: Color,
    border: Color,
    border_soft: Color,
    text: Color,
    muted: Color,
    faint: Color,
    accent: Color,
    accent_text: Color,
    switch_on: Color,
    on_knob: Color,
    hover: Color,
    press: Color,
    track: Color,
    knob: Color,
    fill_neutral: Color,
    ok: Color,
    warn: Color,
    err: Color,
    knob_shadow: Color,
    edge: Color,
    grid: Color,
    grid_zero: Color,
}

fn palette(dark: bool, accent: Accent) -> Palette {
    let accent = accent.color(dark);
    let accent_text = accent.mix(if dark { Color::WHITE } else { Color::BLACK }, if dark { 0.10 } else { 0.18 });
    let switch_on = accent.mix(Color::BLACK, if dark { 0.12 } else { 0.04 });
    if dark {
        let text = oklch(0.955, 0.004, 250.0);
        Palette {
            bg: oklch(0.165, 0.008, 255.0),
            rail: oklch(0.132, 0.008, 255.0),
            panel: oklch(0.205, 0.010, 255.0),
            panel_hi: oklch(0.25, 0.011, 255.0),
            border: Color::WHITE.alpha(0.07),
            border_soft: Color::WHITE.alpha(0.045),
            text,
            muted: oklch(0.71, 0.012, 250.0),
            faint: oklch(0.59, 0.012, 250.0),
            accent,
            accent_text,
            switch_on,
            on_knob: oklch(0.99, 0.003, 80.0),
            hover: Color::WHITE.alpha(0.05),
            press: Color::WHITE.alpha(0.08),
            track: Color::WHITE.alpha(0.09),
            knob: oklch(0.965, 0.003, 250.0),
            fill_neutral: text.alpha(0.26),
            ok: oklch(0.75, 0.145, 155.0),
            warn: oklch(0.80, 0.13, 85.0),
            err: oklch(0.68, 0.19, 25.0),
            knob_shadow: Color::BLACK.alpha(0.42),
            edge: Color::BLACK.alpha(0.35),
            grid: Color::WHITE.alpha(0.055),
            grid_zero: Color::WHITE.alpha(0.16),
        }
    } else {
        let text = oklch(0.235, 0.012, 70.0);
        Palette {
            bg: oklch(0.962, 0.004, 82.0),
            rail: oklch(0.935, 0.006, 82.0),
            panel: oklch(0.995, 0.002, 80.0),
            panel_hi: oklch(0.945, 0.006, 82.0),
            border: oklch(0.3, 0.012, 75.0).alpha(0.13),
            border_soft: oklch(0.3, 0.012, 75.0).alpha(0.08),
            text,
            muted: oklch(0.47, 0.012, 72.0),
            faint: oklch(0.53, 0.012, 76.0),
            accent,
            accent_text,
            switch_on,
            on_knob: oklch(0.995, 0.002, 80.0),
            hover: Color::BLACK.alpha(0.045),
            press: Color::BLACK.alpha(0.07),
            track: Color::BLACK.alpha(0.09),
            knob: oklch(0.998, 0.001, 80.0),
            fill_neutral: text.alpha(0.22),
            ok: oklch(0.60, 0.14, 155.0),
            warn: oklch(0.67, 0.13, 78.0),
            err: oklch(0.56, 0.19, 25.0),
            knob_shadow: Color::BLACK.alpha(0.20),
            edge: Color::BLACK.alpha(0.14),
            grid: Color::BLACK.alpha(0.055),
            grid_zero: Color::BLACK.alpha(0.16),
        }
    }
}

/// Palette of the Omarchy theme, with its surfaces and text mapped onto the window's roles.
fn omarchy_palette(o: &Omarchy) -> Palette {
    let dark = o.dark;
    let text = o.text;
    Palette {
        bg: o.bg,
        rail: o.rail,
        panel: o.panel,
        panel_hi: o.panel_hi,
        border: text.alpha(if dark { 0.10 } else { 0.14 }),
        border_soft: text.alpha(if dark { 0.06 } else { 0.09 }),
        text,
        muted: o.muted,
        faint: o.faint,
        accent: o.accent,
        accent_text: o.accent.mix(if dark { Color::WHITE } else { Color::BLACK }, if dark { 0.14 } else { 0.18 }),
        switch_on: o.accent,
        on_knob: Color::WHITE,
        hover: if dark { Color::WHITE.alpha(0.05) } else { Color::BLACK.alpha(0.045) },
        press: if dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) },
        track: text.alpha(if dark { 0.10 } else { 0.08 }),
        knob: if dark { text } else { Color::WHITE },
        fill_neutral: text.alpha(0.26),
        ok: o.ok,
        warn: o.warn,
        err: o.err,
        knob_shadow: Color::BLACK.alpha(if dark { 0.42 } else { 0.20 }),
        edge: Color::BLACK.alpha(if dark { 0.35 } else { 0.14 }),
        grid: text.alpha(0.055),
        grid_zero: text.alpha(0.16),
    }
}

#[derive(Clone, Copy)]
struct Paint {
    c: Palette,
    dark: bool,
    accent_soft: Color,
    accent_wash: Color,
    accent_line: Color,
    hair: f32,
}

impl Paint {
    fn new(dark: bool, c: Palette, scale: f32) -> Paint {
        Paint {
            c,
            dark,
            accent_soft: c.accent.alpha(0.15),
            accent_wash: c.accent.alpha(0.075),
            accent_line: c.accent.alpha(0.42),
            hair: 1.0 / scale.max(0.5),
        }
    }
}

fn hex_color(value: &str) -> Color {
    rune::color::hex(value).unwrap_or(Color::WHITE)
}

/// Palette of an extra named theme, mapped onto the window's roles. The theme's own
/// light or dark variant is used; missing deep backgrounds and degenerate surfaces are
/// derived so every theme has a distinct page, card and hover surface.
fn extra_palette(pack: &crate::theme_data::ThemePack, dark: bool) -> Palette {
    use crate::theme_data::C;
    let src: &C = if dark { &pack.dark } else { &pack.light };
    let bg = hex_color(src.bg);
    let mut panel = hex_color(src.panel);
    let mut panel_hi = hex_color(src.panel_hi);
    let text = hex_color(src.text);
    let base = if src.base.is_empty() { text } else { hex_color(src.base) };
    let weak = if src.weak.is_empty() { text.mix(bg, 0.36) } else { hex_color(src.weak) };
    let accent = hex_color(src.accent);
    let rail = if src.rail.is_empty() {
        bg.mix(Color::BLACK, if dark { 0.24 } else { 0.06 })
    } else {
        hex_color(src.rail)
    };
    if dark {
        // Cards lift above the page and hover/active lifts above the card.
        if panel.luminance() <= bg.luminance() + 0.004 {
            panel = bg.mix(Color::WHITE, 0.06);
        }
        if panel_hi.luminance() <= panel.luminance() + 0.004 {
            panel_hi = panel.mix(Color::WHITE, 0.07);
        }
    } else {
        // Light themes keep cards near-white even when the source lists darker surfaces.
        if panel.luminance() <= bg.luminance() + 0.004 {
            panel = bg.mix(Color::WHITE, 0.55);
        }
        if panel_hi.luminance() >= panel.luminance() - 0.004 {
            panel_hi = panel.mix(Color::BLACK, 0.04);
        }
    }
    let accent_text = if accent.luminance() > 0.45 {
        Color::BLACK.mix(accent, 0.10)
    } else {
        Color::WHITE.mix(accent, 0.10)
    };
    Palette {
        bg,
        rail,
        panel,
        panel_hi,
        border: text.alpha(if dark { 0.10 } else { 0.14 }),
        border_soft: text.alpha(if dark { 0.06 } else { 0.09 }),
        text,
        muted: base,
        faint: weak.mix(bg, if dark { 0.22 } else { 0.18 }),
        accent,
        accent_text,
        switch_on: accent.mix(if dark { Color::BLACK } else { Color::WHITE }, if dark { 0.12 } else { 0.06 }),
        on_knob: Color::WHITE.mix(accent, 0.03),
        hover: if dark { Color::WHITE.alpha(0.05) } else { Color::BLACK.alpha(0.045) },
        press: if dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) },
        track: text.alpha(if dark { 0.10 } else { 0.08 }),
        knob: if dark { text } else { Color::WHITE },
        fill_neutral: text.alpha(0.26),
        ok: hex_color(src.ok),
        warn: hex_color(src.warn),
        err: hex_color(src.err),
        knob_shadow: Color::BLACK.alpha(if dark { 0.42 } else { 0.20 }),
        edge: Color::BLACK.alpha(if dark { 0.35 } else { 0.14 }),
        grid: text.alpha(0.055),
        grid_zero: text.alpha(0.16),
    }
}

/// The palette for a locked light/dark scheme: the selected extra theme when one is
/// chosen, otherwise the built-in palette with the chosen accent.
fn scheme_palette(s: &Refect, dark: bool) -> Palette {
    if s.theme_pack.is_empty() {
        palette(dark, s.accent)
    } else {
        extra_palette(crate::theme_data::find(&s.theme_pack), dark)
    }
}

/// The resolved palette and light/dark flag for the selected appearance.
fn resolve_palette(s: &Refect, system_dark: bool) -> (bool, Palette) {
    match s.theme_mode {
        ThemeMode::System => (system_dark, scheme_palette(s, system_dark)),
        ThemeMode::Dark => (true, scheme_palette(s, true)),
        ThemeMode::Light => (false, scheme_palette(s, false)),
        ThemeMode::Omarchy => match &s.omarchy {
            Some(o) => (o.dark, omarchy_palette(o)),
            // While the theme file is missing or mid-update, keep the built-in dark
            // palette instead of flashing the desktop's light scheme.
            None => (true, palette(true, s.accent)),
        },
    }
}

/// Resolve the appearance choice into the palette this frame paints with.
fn paint(s: &Refect, cx: &Cx<Refect>) -> Paint {
    let scale = cx.env().scale;
    let (dark, c) = resolve_palette(s, cx.system_dark());
    Paint::new(dark, c, scale)
}

/// The darker page behind cards: dark themes get a touch of black so panels read as
/// layers instead of one flat sheet.
fn page_bg(dark: bool, c: &Palette) -> Color {
    if dark {
        c.bg.mix(Color::BLACK, 0.25)
    } else {
        c.bg
    }
}

/// QML's eight-digit colour string is #AARRGGBB, while Rune's hex is #rrggbbaa.
fn qml_color(c: Color) -> String {
    let h = c.hex();
    if h.len() == 9 {
        format!("#{}{}", &h[7..9], &h[1..7])
    } else {
        h
    }
}

/// Palette, corner softness and typography for the Omarchy bar plugin.
pub fn appearance_data(s: &Refect) -> serde_json::Value {
    let system_dark = SYSTEM_DARK.with(|c| c.get());
    let (dark, c) = resolve_palette(s, system_dark);
    // Dark-on-bright or light-on-dark text for the plugin's accent-filled button.
    let ink = if c.accent.luminance() > 0.32 { c.bg.mix(Color::BLACK, 0.65) } else { c.on_knob };
    let page = page_bg(dark, &c);
    serde_json::json!({
        "dark": dark,
        "theme": s.theme_mode.key(),
        "theme_pack": s.theme_pack,
        "theme_pack_name": if s.theme_pack.is_empty() {
            "Default"
        } else {
            crate::theme_data::find(&s.theme_pack).name
        },
        "accent_choice": s.accent.key(),
        "corner": s.corner.key(),
        "corner_factor": s.corner.factor(),
        "font": s.font.key(),
        "text_size": s.text_size.key(),
        "text_scale": s.text_size.factor(),
        "user_scale": s.user_scale,
        "ui_scale": UI_SCALE.with(|c| c.get()) * USER_SCALE.with(|c| c.get()),
        "reduced_motion": REDUCED_MOTION.with(|c| c.get()),
        "colors": {
            "bg": qml_color(c.bg),
            "page": qml_color(page),
            "rail": qml_color(c.rail),
            "panel": qml_color(c.panel),
            "panel_hi": qml_color(c.panel_hi),
            "border": qml_color(c.border),
            "border_soft": qml_color(c.border_soft),
            "text": qml_color(c.text),
            "muted": qml_color(c.muted),
            "faint": qml_color(c.faint),
            "accent": qml_color(c.accent),
            "accent_text": qml_color(c.accent_text),
            "accent_soft": qml_color(c.accent.alpha(0.15)),
            "accent_wash": qml_color(c.accent.alpha(0.075)),
            "accent_line": qml_color(c.accent.alpha(0.42)),
            "switch_on": qml_color(c.switch_on),
            "on_knob": qml_color(c.on_knob),
            "hover": qml_color(c.hover),
            "press": qml_color(c.press),
            "track": qml_color(c.track),
            "knob": qml_color(c.knob),
            "fill_neutral": qml_color(c.fill_neutral),
            "ok": qml_color(c.ok),
            "warn": qml_color(c.warn),
            "err": qml_color(c.err),
            "ink": qml_color(ink)
        }
    })
}

// ---------------------------------------------------------------------------------------------
// Window
// ---------------------------------------------------------------------------------------------

pub fn view(s: &Refect, cx: &mut Cx<Refect>) -> El {
    set_look(s.font, s.text_size, s.corner);
    note_caret_input(s);
    SYSTEM_DARK.with(|c| c.set(cx.system_dark()));
    let reduced = cx.system_reduced_motion();
    REDUCED_MOTION.with(|c| c.set(reduced));
    if let Some([raw, height]) = cx.layout_size("window").filter(|sz| sz[0] > 1.0) {
        MINI_WINDOW.with(|c| c.set(raw <= MINI_WINDOW_W || height <= MINI_WINDOW_H));
        let mut r = s.resize.get();
        let mut dirty = false;
        if !r.measured {
            r.measured = true;
            r.target = raw;
            r.shown = raw;
            r.vel = 0.0;
            dirty = true;
        } else if (r.target - raw).abs() > 0.25 || (reduced && (r.shown - raw).abs() > 0.01) {
            r.target = raw;
            if reduced {
                r.shown = raw;
                r.vel = 0.0;
            }
            dirty = true;
        }
        if dirty {
            s.resize.set(r);
        }
        // During a shrink, let the real width drive breakpoints so the narrow layout never
        // stays cramped waiting for the spring; growth waits for the smoothed width.
        let break_w = if reduced { raw } else { r.shown.min(raw) };
        WINDOW_W.with(|c| c.set(break_w));
        WINDOW_MEASURED.with(|c| c.set(true));
    }
    let r = s.resize.get();
    let smoothed = if reduced { r.target } else { r.shown };
    let zoom = s.user_scale.clamp(0.75, 1.50);
    USER_SCALE.with(|c| c.set(zoom));
    let mini_scale = if is_mini_window() { 0.91 } else { 1.0 };
    UI_SCALE.with(|c| c.set(window_scale(smoothed) * mini_scale));
    let p = paint(s, cx);
    let [raw_w, raw_h] = cx.layout_size("window").filter(|sz| sz[0] > 1.0).unwrap_or([1120.0, 740.0]);
    // The dock and preset sidebar sit on the plain page colour.
    let mut window = row()
        .key("app")
        .w(raw_w / zoom)
        .h(raw_h / zoom)
        .fill(page_bg(p.dark, &p.c))
        .motion(rune::Spring::NONE)
        .scale(zoom)
        .origin(0.0, 0.0)
        .child(dock(s, p))
        .child(hair("dock-hair", p));
    if s.view == Workspace::Settings {
        // Settings replaces the preset browser with its own navigation column. The theme
        // dropdown is an anchored overlay attached at the root so it floats above the card
        // and escapes the settings list's scroll clipping.
        window = window.child(settings_pane(s, p));
        if s.show_theme_menu && s.theme_mode != ThemeMode::Omarchy {
            window = window.child(theme_menu(s, p));
        }
        return viewport_window(window);
    }
    // The sidebar stays mounted and its shell width eases between the full width and zero,
    // so opening/closing slides the pane and resizes the workspace together.
    let sidebar_w = s.sidebar.get().shown;
    if sidebar_w > 0.5 {
        window = window
            .child(
                el()
                    .key("sidebar-shell")
                    .w(sidebar_w)
                    .h_full()
                    .clip_fade(1.0, 1.0, 1.0, 1.0)
                    .transition(Transition::none())
                    .child(sidebar(s, p)),
            )
            .child(hair("side-hair", p));
    }
    window = window.child(main_pane(s, cx, p));
    viewport_window(window)
}

/// Unscaled viewport root that measures the real window and hosts the zoomed interface.
fn viewport_window(app: El) -> El {
    el().key("window")
        .w_full()
        .h_full()
        .motion(rune::Spring::NONE)
        .on_layout_tx(note_window_layout)
        .child(app)
}

fn hair(key: &str, p: Paint) -> El {
    el().key(key)
        .w(p.hair)
        .h_full()
        .fill(p.c.border)
        .a11y_hidden()
}

// ---------------------------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------------------------

fn dock(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let eq = s.view == Workspace::Eq;
    let bands = s.view == Workspace::Bands;
    let create = s.view == Workspace::Create;
    let catalog = s.view == Workspace::Catalog;
    let settings = s.view == Workspace::Settings;
    // Inactive dock glyphs sit on the theme's rail, which can be pure black in Omarchy
    // themes; lift them toward the text colour so they stay readable next to the active one.
    let idle = t.muted.mix(t.text, if p.dark { 0.38 } else { 0.16 });
    let nav = |glyph: &'static rune::Icon, color: Color| {
        ico(glyph, ICON).key("icon").color(color).a11y_hidden()
    };

    col()
        .key("dock")
        .w(sc(DOCK_W))
        .h_full()
        .fill(t.rail)
        .items_center()
        .pt(sc(13.0))
        .pb(sc(12.0))
        .gap(sc(5.0))
        .motion(rune::Spring::NONE)
        .child(canvas(mark_shape(t.accent)).key("dock-mark").size(sc(21.0), sc(19.0)).a11y_hidden())
        .child(el().key("dock-space").h(7.0))
        .child(dock_button(
            "dock-eq",
            "Equalizer",
            nav(&ic::SLIDERS, if eq { t.accent } else { idle }),
            eq,
            true,
            p,
            |s, tx| s.set_view(Workspace::Eq, tx),
        ))
        .child(dock_button(
            "dock-bands",
            "Band overview",
            nav(&ic::BULLET_LIST, if bands { t.accent } else { idle }),
            bands,
            true,
            p,
            |s, tx| s.set_view(Workspace::Bands, tx),
        ))
        .child(dock_button(
            "dock-catalog",
            "Preset library",
            nav(&ic::LIBRARY, if catalog { t.accent } else { idle }),
            catalog,
            true,
            p,
            |s, tx| s.set_view(Workspace::Catalog, tx),
        ))
        .child(dock_button(
            "dock-new",
            "New preset",
            nav(&ic::PLUS, if create { t.accent } else { idle }),
            create,
            true,
            p,
            |s, tx| s.start_new(tx),
        ))
        .child(el().key("dock-spring").grow(1.0))
        .child(dock_button(
            "dock-settings",
            "Settings",
            nav(&ic::SETTINGS_GEAR, if settings { t.accent } else { idle }),
            settings,
            true,
            p,
            |s, tx| s.set_view(Workspace::Settings, tx),
        ))
}

fn dock_button(
    key: &str,
    label: &str,
    icon: El,
    active: bool,
    enabled: bool,
    p: Paint,
    on_press: impl Fn(&mut Refect, &mut Tx) + 'static,
) -> El {
    let t = p.c;
    // A stronger wash plus an accent edge and the accent glyph make the current view
    // unmistakable even on a pure-black rail; inert buttons stay transparent.
    let fill = if active {
        t.accent.alpha(if p.dark { 0.24 } else { 0.16 })
    } else {
        Color::TRANSPARENT
    };
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(sc(36.0).clamp(32.0, 48.0), sc(36.0).clamp(32.0, 48.0))
        .radius(rr(10.0))
        .center()
        .fill(if enabled { fill } else { Color::TRANSPARENT })
        .border(p.hair, if enabled && active { p.accent_line } else { Color::TRANSPARENT })
        .hover(if enabled && !active { t.hover } else { fill })
        .press(if enabled { t.press } else { Color::TRANSPARENT })
        .motion(motion::SNAPPY)
        .press_scale(0.94)
        .on_press_tx(move |s: &mut Refect, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
        .child(icon)
}

// ---------------------------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------------------------

const ICON: f32 = 18.0;

/// Four rounded bars: a small equalizer mark, no wordmark.
fn mark_shape(color: Color) -> Shape {
    let mut s = Shape::new().view_box(21.0, 19.0);
    for (x, top) in [(3.0, 12.0), (8.0, 4.5), (13.0, 8.5), (18.0, 2.5)] {
        s = s.line([x, top], [x, 16.5], 2.6, LineCap::Round, color);
    }
    s
}

// ---------------------------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------------------------

fn sidebar(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let query = s.query_text();
    let mut list = col()
        .key("preset-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        // Fade the list's top and bottom edges while presets are scrolled out of sight.
        .scroll_edge_fade(22.0)
        .px(8.0)
        .pt(2.0)
        .pb(10.0)
        .gap(2.0);
    let mut shown = 0usize;
    for group in Group::ALL {
        let hits = s.listed(group);
        if hits.is_empty() {
            continue;
        }
        list = list.child(
            row()
                .key(format!("group-{}", group.key()))
                .w_full()
                .pl(12.0)
                .pr(10.0)
                .pt(if s.preset_compact { 8.0 } else { 12.0 })
                .pb(if s.preset_compact { 3.0 } else { 4.0 })
                .child(
                    row()
                        .h(20.0)
                        .px(8.0)
                        .gap(5.0)
                        .radius(rr(6.0))
                        .fill(p.accent_soft)
                        .border(p.hair, p.accent_line)
                        .center_y()
                        .child(
                            el().size(4.5, 4.5)
                                .radius(2.25)
                                .fill(t.accent)
                                .a11y_hidden(),
                        )
                        .child(
                            text(group.title())
                                .font(ts(10.5, 650.0).tracking(0.35))
                                .color(t.accent),
                        ),
                ),
        );
        for i in hits {
            shown += 1;
            list = list.child(preset_row(
                i,
                &s.entries[i],
                s.current == Some(i),
                s.is_entry_modified(i),
                s.preset_compact,
                p,
            ));
        }
    }
    if shown == 0 {
        let message = if !query.is_empty() {
            format!("Nothing matches \"{}\" in this view.", s.query.text.trim())
        } else {
            match s.preset_filter {
                PresetFilter::InUse => "No presets are in use yet. Open one or turn on Autoload for an output in Settings › Presets.".to_string(),
                PresetFilter::Mine => "No saved presets yet. Use New preset to build one or import a JSON preset file.".to_string(),
                PresetFilter::AutoEq => "No AutoEQ presets are installed. Open Preset library in the dock to install them.".to_string(),
                PresetFilter::All => "Open Preset library in the dock to install AutoEQ presets, or use New preset to build one.".to_string(),
            }
        };
        list = list.child(
            col()
                .key("no-matches")
                .w_full()
                .py(28.0)
                .px(10.0)
                .gap(5.0)
                .child(text("No presets found").font(type_body()).color(t.text).w_full().align(Align::Center))
                .child(text(message).font(type_label()).color(t.muted).w_full().align(Align::Center).wrap()),
        );
    }

    let search = el()
        .key("search-box")
        .role("textbox")
        .label("Search presets")
        .mx(12.0)
        .mt(14.0)
        .h(32.0)
        .pl(10.0)
        .pr(8.0)
        .gap(7.0)
        .radius(rr(10.0))
        .fill(t.panel)
        .border(p.hair, if s.query.focused { p.accent_line } else { t.border })
        .center_y()
        .child(
            ico(&ic::MAGNIFYING_GLASS, 14.0)
                .key("preset-search-icon")
                .color(if s.query.focused { t.accent } else { t.faint })
                .a11y_hidden(),
        )
        .child(
            text_input(&s.query, ts(12.5, 400.0))
                .key("preset-search")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(t.text)
                .placeholder(placeholder("Search presets…"), t.muted)
                .caret(caret_color(s, &p), t.accent.alpha(0.28))
                .on_edit(|s: &mut Refect| &mut s.query),
        );

    let filter_bar = row()
        .key("preset-filter-bar")
        .mx(12.0)
        .mt(8.0)
        .h(28.0)
        .gap(6.0)
        .center_y()
        .child(
            row()
                .key("preset-filter-toggle")
                .role("button")
                .label(format!("Preset list options, showing {}", s.preset_filter.label()))
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .px(9.0)
                .gap(7.0)
                .radius(rr(8.0))
                .fill(t.panel)
                .border(p.hair, if s.show_preset_menu { t.border } else { t.border_soft })
                .center_y()
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .press_scale(0.985)
                .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.toggle_preset_menu(tx))
                .child(
                    ico(&ic::SLIDERS, 13.0)
                        .key("icon")
                        .color(if s.show_preset_menu { t.accent } else { t.muted })
                        .a11y_hidden(),
                )
                .child(
                    text(s.preset_filter.label())
                        .key("label")
                        .font(ts(11.5, 500.0))
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                )
                .child(ico(&ic::CHEVRON_DOWN, 10.0).key("chev").color(t.faint).a11y_hidden()),
        )
        .child(
            el().key("catalog-open")
                .role("button")
                .label("Open preset library")
                .focusable(true)
                .size(28.0, 28.0)
                .radius(rr(8.0))
                .center()
                .fill(t.panel)
                .border(p.hair, t.border_soft)
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .press_scale(0.94)
                .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.set_view(Workspace::Catalog, tx))
                .child(ico(&ic::LIBRARY, 13.0).key("icon").color(t.muted).a11y_hidden()),
        );
    let filter_bar = if is_narrow_window() {
        filter_bar.child(
            el().key("sidebar-close")
                .role("button")
                .label("Hide preset sidebar")
                .focusable(true)
                .size(28.0, 28.0)
                .radius(rr(8.0))
                .center()
                .fill(t.panel)
                .border(p.hair, t.border_soft)
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .press_scale(0.94)
                .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.close_sidebar(tx))
                .child(ico(&ic::X_MARK, 12.0).key("icon").color(t.muted).a11y_hidden()),
        )
    } else {
        filter_bar
    };

    // Keep the preset list on the same plain surface as the main window.
    let mut side = col()
        .key("sidebar")
        .w_full()
        .h_full()
        .motion(motion::INSTANT)
        .transition(Transition::none())
        .fill(page_bg(p.dark, &p.c))
        .raise()
        .child(search)
        .child(filter_bar);
    if s.show_preset_menu {
        side = side.child(preset_filter_menu(s, p));
    }
    side.child(list).child(sidebar_footer(s, p))
}

/// Inline sidebar menu: which presets to show, how to sort them and how dense rows are.
fn preset_filter_menu(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let mut menu = col()
        .key("preset-filter-menu")
        .mx(12.0)
        .mt(6.0)
        .padding(8.0)
        .gap(4.0)
        .fill(t.panel)
        .radius(rr(10.0))
        .border(p.hair, t.border)
        .child(
            text("Show presets")
                .key("filter-heading")
                .font(ts(10.5, 600.0))
                .color(t.muted)
                .px(6.0)
                .pb(2.0),
        );
    for filter in PresetFilter::ALL {
        let active = s.preset_filter == filter;
        let count = s.filter_count(filter);
        menu = menu.child(
            row()
                .key(format!("preset-filter-{}", filter.key()))
                .role("radio")
                .label(filter.label())
                .checked(active)
                .focusable(true)
                .w_full()
                .h(26.0)
                .px(6.0)
                .gap(7.0)
                .radius(rr(7.0))
                .fill(Color::TRANSPARENT)
                .center_y()
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.set_preset_filter(filter, tx))
                .child(
                    ico(&ic::CHECK, 12.0)
                        .key("check")
                        .color(if active { t.accent } else { Color::TRANSPARENT })
                        .a11y_hidden(),
                )
                .child(
                    text(filter.label())
                        .font(ts(12.0, if active { 550.0 } else { 450.0 }))
                        .color(if active { t.text } else { t.muted })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                )
                .child(
                    text(count.to_string())
                        .key("count")
                        .font(ts(10.5, 500.0).mono())
                        .color(t.faint)
                        .a11y_hidden(),
                ),
        );
    }
    menu = menu
        .child(el().key("filter-sep-1").w_full().h(p.hair).my(3.0).fill(t.border_soft).a11y_hidden())
        .child(
            text("Sort by")
                .key("sort-heading")
                .font(ts(10.5, 600.0))
                .color(t.muted)
                .px(6.0)
                .pb(2.0),
        )
        .child(preset_sort_control(s, p))
        .child(el().key("filter-sep-2").w_full().h(p.hair).my(3.0).fill(t.border_soft).a11y_hidden())
        .child(
            text("Row style")
                .key("rows-heading")
                .font(ts(10.5, 600.0))
                .color(t.muted)
                .px(6.0)
                .pb(2.0),
        )
        .child(preset_density_control(s, p));
    menu
}

fn preset_sort_control(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let mut track = row()
        .key("preset-sort")
        .role("radiogroup")
        .label("Sort presets by")
        .w_full()
        .h(26.0)
        .padding(2.0)
        .gap(2.0)
        .radius(rr(8.0))
        .fill(t.track)
        .center_y();
    for sort in PresetSort::ALL {
        let on = s.preset_sort == sort;
        track = track.child(
            row()
                .key(format!("preset-sort-{}", sort.key()))
                .role("radio")
                .label(sort.label())
                .checked(on)
                .focusable(true)
                .grow(1.0)
                .h(22.0)
                .radius(rr(6.0))
                .center()
                .fill(if on { t.panel_hi } else { Color::TRANSPARENT })
                .hover(if on { t.panel_hi } else { t.hover })
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.set_preset_sort(sort, tx))
                .child(
                    text(sort.label())
                        .font(ts(10.5, if on { 550.0 } else { 450.0 }))
                        .color(if on { t.text } else { t.muted })
                        .a11y_hidden(),
                ),
        );
    }
    track
}

fn preset_density_control(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let mut track = row()
        .key("preset-density")
        .role("radiogroup")
        .label("Preset row style")
        .w_full()
        .h(26.0)
        .padding(2.0)
        .gap(2.0)
        .radius(rr(8.0))
        .fill(t.track)
        .center_y();
    for (key, label, compact) in [("compact", "Compact", true), ("detailed", "Detailed", false)] {
        let on = s.preset_compact == compact;
        track = track.child(
            row()
                .key(format!("preset-rows-{key}"))
                .role("radio")
                .label(label)
                .checked(on)
                .focusable(true)
                .grow(1.0)
                .h(22.0)
                .radius(rr(6.0))
                .center()
                .fill(if on { t.panel_hi } else { Color::TRANSPARENT })
                .hover(if on { t.panel_hi } else { t.hover })
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.set_preset_compact(compact, tx))
                .child(
                    text(label)
                        .font(ts(10.5, if on { 550.0 } else { 450.0 }))
                        .color(if on { t.text } else { t.muted })
                        .a11y_hidden(),
                ),
        );
    }
    track
}

fn type_body() -> TextStyle {
    ts(13.0, 450.0)
}

fn type_label() -> TextStyle {
    ts(11.5, 450.0)
}

fn preset_row(i: usize, e: &Entry, selected: bool, modified: bool, compact: bool, p: Paint) -> El {
    let t = p.c;
    let h = if compact { 34.0 } else { 48.0 };
    let bar_h = if compact { 16.0 } else { 22.0 };
    let mut row_el = el()
        .key(format!("preset-{i}"))
        .role("button")
        .label(format!(
            "{}, preamp {}{}",
            e.preset.name,
            fmt_db(e.preset.preamp),
            if modified { ", edited" } else { "" }
        ))
        .focusable(true)
        .w_full()
        .h(h)
        .radius(rr(if compact { 8.0 } else { 10.0 }))
        .fill(Color::TRANSPARENT)
        .hover(t.hover)
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.985)
        .on_press_tx(move |s: &mut Refect, tx| s.select_preset(i, tx))
        .child(
            el().key("bar")
                .absolute(0.0, (h - bar_h) / 2.0)
                .size(3.0, bar_h)
                .radius(1.5)
                .fill(if selected { t.accent } else { Color::TRANSPARENT })
                .a11y_hidden(),
        );
    let edit_icon = || {
        ico(&ic::PENCIL, if compact { 10.5 } else { 11.5 })
            .key(format!("preset-edited-{i}"))
            .color(t.accent)
            .a11y_hidden()
    };
    let revert = || {
        el().key(format!("preset-revert-{i}"))
            .role("button")
            .label(format!(
                "{} {}",
                if modified { "Revert edits to" } else { "No edits to revert for" },
                e.preset.name
            ))
            .focusable(modified)
            .size(if compact { 22.0 } else { 26.0 }, if compact { 22.0 } else { 26.0 })
            .radius(rr(7.0))
            .center()
            .fill(Color::TRANSPARENT)
            .hover(if modified { t.hover } else { Color::TRANSPARENT })
            .press(if modified { t.press } else { Color::TRANSPARENT })
            .motion(motion::SNAPPY)
            .press_scale(0.9)
            .on_press_tx(move |s: &mut Refect, tx: &mut Tx| {
                if s.is_entry_modified(i) {
                    s.revert_preset(i, tx);
                }
            })
            .child(
                ico(&ic::OUTLINE_ROTATE_CLOCKWISE, if compact { 11.5 } else { 12.5 })
                    .key("icon")
                    .color(if modified { t.accent } else { t.faint.alpha(0.42) })
                    .a11y_hidden(),
            )
    };
    if compact {
        row_el = row_el
            .center_y()
            .child(
                text(e.preset.name.clone())
                    .key("name")
                    .font(ts(12.5, if selected { 600.0 } else { 450.0 }))
                    .color(t.text)
                    .pl(14.0)
                    .pr(4.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        if modified {
            row_el = row_el.child(edit_icon().pr(3.0));
        }
        row_el = row_el.child(
            text(fmt_db(e.preset.preamp))
                .key("detail")
                .font(ts(10.5, 450.0).mono())
                .color(t.faint)
                .a11y_hidden(),
        );
        if modified {
            row_el = row_el.child(revert());
        }
    } else {
        row_el = row_el
            .child(
                col()
                    .key("row-text")
                    .grow(1.0)
                    .min_w(0.0)
                    .pl(14.0)
                    .pr(6.0)
                    .gap(2.0)
                    .justify_center()
                    .a11y_hidden()
                    .child(
                        text(e.preset.name.clone())
                            .key("name")
                            .font(ts(13.0, if selected { 600.0 } else { 450.0 }))
                            .color(t.text)
                            .truncate(),
                    )
                    .child(
                        text(format!("Preamp {}", fmt_db(e.preset.preamp)))
                            .key("detail")
                            .font(ts(11.0, 450.0))
                            .color(t.faint)
                            .truncate(),
                    ),
            );
        if modified {
            row_el = row_el
                .child(edit_icon().pr(2.0))
                .child(revert().pr(4.0));
        }
    }
    row_el
}

fn sidebar_footer(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let (dot, title, sub, sub_color) = match s.state {
        STATE_RUNNING => {
            let dev = short_device(&s.device);
            let dev = if dev.is_empty() { "Default output".to_string() } else { dev };
            (t.ok, dev, "48 kHz, stereo".to_string(), t.faint)
        }
        STATE_STARTING => (
            t.warn,
            "Starting audio…".to_string(),
            "Connecting to PipeWire".to_string(),
            t.faint,
        ),
        STATE_ERROR => (
            t.err,
            "Audio engine error".to_string(),
            s.error.clone().unwrap_or_else(|| "The engine stopped".to_string()),
            t.muted,
        ),
        _ => (
            t.faint,
            "Audio engine off".to_string(),
            "No output is being routed".to_string(),
            t.faint,
        ),
    };
    let full_help = if s.state == STATE_RUNNING && !s.device.is_empty() {
        format!("Output device: {}", s.device)
    } else {
        title.clone()
    };
    let mut line2 = row()
        .key("status-line2")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(sub)
                .key("status-sub")
                .font(ts(11.0, 450.0))
                .color(sub_color)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .help_when_truncated(title.clone()),
        );
    if s.state == STATE_RUNNING && s.underruns > 0 {
        line2 = line2.child(
            text(format!("{} dropouts", s.underruns))
                .key("status-xruns")
                .font(ts(11.0, 500.0))
                .color(t.warn),
        );
    }
    col()
        .key("sidebar-foot")
        .w_full()
        .child(el().key("foot-hair").w_full().h(p.hair).fill(t.border_soft).a11y_hidden())
        .child(
            col()
                .key("sidebar-status")
                .w_full()
                .px(14.0)
                .pt(9.0)
                .pb(10.0)
                .gap(4.0)
                .child(
                    row()
                        .key("status-line1")
                        .w_full()
                        .gap(7.0)
                        .center_y()
                        .child(el().key("status-dot").size(7.0, 7.0).radius(3.5).fill(dot).a11y_hidden())
                        .child(
                            text(title)
                                .key("status-title")
                                .font(ts(11.5, 550.0))
                                .color(if s.state == STATE_ERROR { t.err } else { t.muted })
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate()
                                .help_when_truncated(full_help),
                        )
                        .child(
                            el().key("rescan")
                                .role("button")
                                .label("Reload presets from disk")
                                .focusable(true)
                                .h(22.0)
                                .px(6.0)
                                .radius(rr(6.0))
                                .center()
                                .hover(t.hover)
                                .press(t.press)
                                .motion(motion::SNAPPY)
                                .on_press_tx(|s: &mut Refect, tx| s.rescan(tx))
                                .child(
                                    text("Rescan")
                                        .font(ts(11.0, 550.0))
                                        .color(t.accent_text)
                                        .a11y_hidden(),
                                ),
                        ),
                )
                .child(line2),
        )
}

/// A short, human name for a PipeWire sink node.
fn short_device(name: &str) -> String {
    let s = name
        .strip_prefix("alsa_output.")
        .or_else(|| name.strip_prefix("alsa_input."))
        .unwrap_or(name);
    if let Some((_, tail)) = s.split_once("HiFi__") {
        let tail = tail.replace("__", " ");
        let tail = tail.trim_end_matches(" sink").trim_end_matches(" source").trim();
        if !tail.is_empty() {
            return tail.to_string();
        }
    }
    for suffix in [
        ".analog-stereo",
        ".analog-surround-51",
        ".iec958-stereo",
        ".hdmi-stereo",
        ".digital-stereo",
    ] {
        if let Some(head) = s.strip_suffix(suffix) {
            return head.to_string();
        }
    }
    s.to_string()
}

// ---------------------------------------------------------------------------------------------
// Main pane
// ---------------------------------------------------------------------------------------------

fn main_pane(s: &Refect, cx: &mut Cx<Refect>, p: Paint) -> El {
    let t = p.c;
    let glow = if p.dark { 0.14 } else { 0.085 };
    let mut pane = col()
        .key("main")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .fill(page_bg(p.dark, &p.c))
        .radial_gradient(
            [0.80, 0.0],
            [sc(820.0), sc(520.0)],
            [
                (0.0, t.accent.alpha(glow)),
                (0.55, t.accent.alpha(glow * 0.34)),
                (1.0, Color::TRANSPARENT),
            ],
        )
        .padding(sc(if is_mini_window() { 10.0 } else { 16.0 }))
        .gap(sc(if is_mini_window() { 7.0 } else { 10.0 }))
        .motion(rune::Spring::NONE)
        .width_leads();
    if s.view == Workspace::Create {
        if !s.create_advanced {
            return pane
                .child(create_bar(s, p).motion(motion::INSTANT))
                .child(mini_workspace(s, p));
        }
        return pane
            .child(create_bar(s, p).motion(motion::INSTANT))
            .child(
                create_workspace(s, cx, p)
                    .motion(motion::SNAP)
                    .transition(Transition::opacity().springs(motion::pair::SNAP)),
            );
    }
    pane = pane.child(title_row(s, p));
    if s.show_title_menu && title_overflow() {
        pane = pane.child(title_menu(s, p));
    }
    if let Some(err) = &s.action_error {
        pane = pane.child(
            text(err.clone())
                .key("action-error")
                .font(ts(11.5, 500.0))
                .color(t.err)
                .w_full()
                .motion(motion::MORPH)
                .transition(Transition::offset(0.0, -4.0).combined(Transition::opacity())),
        );
    }
    if s.show_outputs {
        pane = pane.child(output_menu(s, p));
    }
    let body = match s.view {
        Workspace::Bands if is_mini_window() => mini_bands_workspace(s, p),
        Workspace::Bands => bands_view(s, cx, p),
        Workspace::Catalog => catalog_view(s, cx, p),
        _ => eq_workspace(s, cx, p),
    };
    pane.child(
        body.motion(motion::SNAP).transition(Transition::opacity().springs(motion::pair::SNAP)),
    )
}

fn create_bar(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let mut bar = col()
        .key("create-bar")
        .w_full()
        .fill(t.panel)
        .radius(rr(14.0))
        .border(p.hair, t.border)
        .padding(12.0)
        .gap(8.0)
        .child(
            row()
                .key("create-head")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text("New preset")
                        .key("create-title")
                        .font(ts(13.0, 600.0))
                        .color(t.text),
                )
                .child(
                    text("Choose a starting point, name it, and save.")
                        .key("create-sub")
                        .font(ts(11.5, 450.0))
                        .color(t.faint)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    el()
                        .key("create-advanced-toggle")
                        .role("button")
                        .label(if s.create_advanced { "Hide advanced preset controls" } else { "Show advanced preset controls" })
                        .focusable(true)
                        .h(26.0)
                        .px(9.0)
                        .radius(rr(8.0))
                        .center()
                        .fill(if s.create_advanced { p.accent_soft } else { Color::TRANSPARENT })
                        .hover(t.hover)
                        .press(t.press)
                        .motion(motion::SNAPPY)
                        .on_press_tx(|s: &mut Refect, tx| s.toggle_create_advanced(tx))
                        .child(
                            text(if s.create_advanced { "Simple" } else { "Advanced" })
                                .font(ts(10.5, 550.0))
                                .color(if s.create_advanced { t.accent } else { t.muted })
                                .a11y_hidden(),
                        ),
                ),
        )
        .child(
            row()
                .key("create-controls")
                .w_full()
                .flex_wrap()
                .gaps(6.0, 8.0)
                .items_center()
                .child(
                    el().key("new-name-box")
                        .role("textbox")
                        .label("Preset name")
                        .w(208.0)
                        .min_w(140.0)
                        .shrink()
                        .h(34.0)
                        .px(10.0)
                        .radius(rr(10.0))
                        .fill(t.bg)
                        .border(p.hair, if s.new_name.focused { p.accent_line } else { t.border })
                        .center_y()
                        .child(
                            text_input(&s.new_name, ts(13.0, 450.0))
                                .key("new-name")
                                .single_line()
                                .grow(1.0)
                                .min_w(0.0)
                                .color(t.text)
                                .placeholder(placeholder("Preset name…"), t.muted)
                                .caret(caret_color(s, &p), t.accent.alpha(0.28))
                                .on_edit(|s: &mut Refect| &mut s.new_name),
                        ),
                )
                .child(ghost_button("new-flat", "Start flat", p, |s, tx| s.new_from_flat(tx)))
                .child(ghost_button("new-copy", "Copy current", p, |s, tx| s.new_copy_current(tx)))
                .child(ghost_button("new-import", "Import JSON", p, |s, tx| s.request_import(tx)))
                .child(setting_button("new-save", "Save preset", p, |s, tx| s.save_new(tx)))
                .child(ghost_button("new-cancel", "Cancel", p, |s, tx| s.cancel_new(tx))),
        );
    if let Some(err) = &s.new_error {
        bar = bar.child(
            text(err.clone())
                .key("new-error")
                .font(ts(11.5, 500.0))
                .color(t.err)
                .w_full(),
        );
    } else if let Some(note) = &s.new_note {
        bar = bar.child(
            row()
                .key("new-note-row")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(ico(&ic::CHECK, 12.0).key("new-note-icon").color(t.ok).a11y_hidden())
                .child(
                    text(note.clone())
                        .key("new-note")
                        .font(ts(11.5, 500.0))
                        .color(t.muted)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }
    bar
}

fn create_workspace(s: &Refect, cx: &mut Cx<Refect>, p: Paint) -> El {
    col()
        .key("create-workspace")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(curve_card(s, cx, p))
        .child(faders_card(s, p))
}

fn title_row(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let current = s.current.and_then(|i| s.entries.get(i));
    let group = current.map(|e| e.group.title()).unwrap_or("Custom");
    let modified = s.is_modified();
    let overflow = title_overflow();
    let output = output_label_of(s, &s.output);
    let can_cycle = s.outputs.len() > 1;

    let mut left = row()
        .key("title-left")
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .center_y();
    left = left.child(sidebar_toggle_button(s, p));
    left = left
        .child(
            text(s.preset.name.clone())
                .key("preset-title")
                .font(ts(17.0, 600.0).tracking(-0.15))
                .color(t.text)
                .truncate()
                .help_when_truncated(s.preset.name.clone())
                .min_w(0.0)
                .shrink(),
        )
        .child(
            row()
                .key("preset-group-chip")
                .h(20.0)
                .px(7.0)
                .gap(4.5)
                .radius(rr(6.0))
                .fill(p.accent_soft)
                .border(p.hair, p.accent_line)
                .center_y()
                .child(
                    el().key("preset-group-dot")
                        .size(4.0, 4.0)
                        .radius(2.0)
                        .fill(t.accent)
                        .a11y_hidden(),
                )
                .child(
                    text(group)
                        .key("preset-group")
                        .font(ts(10.0, 650.0).tracking(0.25))
                        .color(t.accent),
                ),
        );
    if modified {
        left = left.child(
            ico(&ic::PENCIL, 12.5)
                .key("title-edited-icon")
                .color(t.accent)
                .a11y_hidden(),
        );
    }

    let output_button = row()
        .key("output-switch")
        .role("button")
        .label(format!("Output device: {output}"))
        .focusable(true)
        .h(sc(28.0).clamp(26.0, 38.0))
        .px(sc(9.0))
        .gap(sc(6.0))
        .radius(rr(8.0))
        .center_y()
        .fill(if s.show_outputs { p.accent_soft } else { Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.96)
        .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.toggle_output_menu(tx))
        .child(
            ico(&ic::OUTLINE_AUDIO, 15.0)
                .key("icon")
                .color(if s.show_outputs { t.accent } else { t.muted })
                .a11y_hidden(),
        )
        .child(
            text(output)
                .key("output-label")
                .font(ts(11.5, 500.0))
                .color(if s.show_outputs { t.text } else { t.muted })
                .max_w(if overflow { 110.0 } else { 150.0 })
                .truncate()
                .a11y_hidden(),
        )
        .child(
            ico(&ic::CHEVRON_DOWN, 10.0)
                .key("chev")
                .color(if s.show_outputs { t.accent } else { t.faint })
                .a11y_hidden(),
        );

    let mut bar = row()
        .key("main-title")
        .w_full()
        .h(sc(34.0).clamp(30.0, 46.0))
        .px(sc(14.0))
        .gap(sc(9.0))
        .center_y()
        .motion(motion::INSTANT)
        .width_leads()
        .child(left);

    if overflow {
        bar = bar
            .child(bypass_control(s, p))
            .child(output_button)
            .child(title_menu_button(s, p));
    } else {
        if modified {
            let mut actions = row().key("title-actions").gap(6.0).center_y();
            actions = actions.child(ghost_button("title-reset", "Reset", p, |s, tx| s.reset_preset(tx)));
            match current.map(|e| e.group) {
                Some(Group::Saved) => {
                    actions = actions.child(setting_button("title-save", "Save changes", p, |s, tx| s.update_saved(tx)));
                }
                Some(Group::AutoEq) => {
                    actions = actions.child(ghost_button("title-copy", "Save copy", p, |s, tx| s.duplicate_current(tx)));
                }
                None => {}
            }
            bar = bar.child(actions);
        }
        bar = bar
            .child(bypass_control(s, p))
            .child(next_output_button("output-next", can_cycle, p))
            .child(output_button);
    }
    bar
}

fn sidebar_toggle_button(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let active = if is_narrow_window() { s.sidebar_open } else { s.sidebar_pinned };
    el().key("sidebar-toggle")
        .role("button")
        .label(if active { "Hide preset sidebar" } else { "Show preset sidebar" })
        .checked(active)
        .focusable(true)
        .size(28.0, 28.0)
        .radius(rr(8.0))
        .center()
        .fill(if active { p.accent_soft } else { Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.92)
        .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.toggle_sidebar(tx))
        .child(
            ico(&ic::PANEL_LEFT, 14.0)
                .key("icon")
                .color(if active { t.accent } else { t.muted })
                .a11y_hidden(),
        )
}

fn title_menu_button(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let active = s.show_title_menu;
    el().key("title-menu-toggle")
        .role("button")
        .label("More title actions")
        .checked(active)
        .focusable(true)
        .size(28.0, 28.0)
        .radius(rr(8.0))
        .center()
        .fill(if active { p.accent_soft } else { Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.92)
        .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.toggle_title_menu(tx))
        .child(
            ico(&ic::ELLIPSIS, 15.0)
                .key("icon")
                .color(if active { t.accent } else { t.muted })
                .a11y_hidden(),
        )
}

fn next_output_button(key: &str, can_cycle: bool, p: Paint) -> El {
    let t = p.c;
    el().key(key)
        .role("button")
        .label("Switch to the next output device")
        .focusable(true)
        .size(28.0, 28.0)
        .radius(rr(8.0))
        .center()
        .fill(Color::TRANSPARENT)
        .hover(t.hover)
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.92)
        .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.cycle_output(tx))
        .child(
            ico(&ic::OUTLINE_ROTATE_CLOCKWISE, 14.0)
                .key("icon")
                .color(if can_cycle { t.muted } else { t.faint })
                .a11y_hidden(),
        )
}

/// Overflow menu for the title bar on narrow windows.
fn title_menu(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let current = s.current.and_then(|i| s.entries.get(i));
    let modified = s.is_modified();
    let can_cycle = s.outputs.len() > 1;
    let mut actions = row()
        .key("title-menu-actions")
        .w_full()
        .flex_wrap()
        .gaps(6.0, 8.0)
        .center_y();
    if modified {
        actions = actions.child(ghost_button("title-reset", "Reset", p, |s, tx| s.reset_preset(tx)));
        match current.map(|e| e.group) {
            Some(Group::Saved) => {
                actions = actions.child(setting_button("title-save", "Save changes", p, |s, tx| s.update_saved(tx)));
            }
            Some(Group::AutoEq) => {
                actions = actions.child(ghost_button("title-copy", "Save copy", p, |s, tx| s.duplicate_current(tx)));
            }
            None => {}
        }
    }
    actions = actions.child(ghost_button(
        "title-menu-next-output",
        if can_cycle { "Next output" } else { "Only output" },
        p,
        |s, tx| s.cycle_output(tx),
    ));
    let mut menu = col()
        .key("title-menu")
        .w_full()
        .fill(t.panel)
        .radius(rr(12.0))
        .border(p.hair, t.border)
        .padding(8.0)
        .gap(6.0)
        .transition(Transition::offset(0.0, -4.0).combined(Transition::opacity()))
        .child(actions);
    if !s.outputs.is_empty() {
        let mut devices = row()
            .key("title-menu-outputs")
            .w_full()
            .flex_wrap()
            .gaps(5.0, 6.0)
            .center_y();
        for (i, d) in s.outputs.iter().enumerate() {
            let selected = d.name == s.output || (s.output.is_empty() && d.name == s.device);
            devices = devices.child(
                row()
                    .key(format!("title-menu-output-{i}"))
                    .role("radio")
                    .label(d.label.clone())
                    .checked(selected)
                    .focusable(true)
                    .h(26.0)
                    .px(8.0)
                    .gap(6.0)
                    .radius(rr(7.0))
                    .center_y()
                    .fill(if selected { t.panel_hi } else { Color::TRANSPARENT })
                    .border(p.hair, if selected { t.border } else { t.border_soft })
                    .hover(t.hover)
                    .press(t.press)
                    .motion(motion::SNAPPY)
                    .press_scale(0.96)
                    .on_press_tx(move |s: &mut Refect, tx: &mut Tx| {
                        s.select_output(i, tx);
                        s.close_title_menu(tx);
                    })
                    .child(
                        el().key("dot")
                            .size(6.0, 6.0)
                            .radius(3.0)
                            .fill(if selected { t.accent } else { Color::TRANSPARENT })
                            .border(p.hair, if selected { t.accent } else { t.faint })
                            .a11y_hidden(),
                    )
                    .child(
                        text(d.label.clone())
                            .key("label")
                            .font(ts(11.0, if selected { 550.0 } else { 450.0 }))
                            .color(if selected { t.text } else { t.muted })
                            .max_w(170.0)
                            .truncate()
                            .a11y_hidden(),
                    ),
            );
        }
        menu = menu
            .child(
                text("Output device")
                    .key("title-menu-output-heading")
                    .font(ts(10.5, 600.0))
                    .color(t.muted)
                    .px(2.0),
            )
            .child(devices);
    }
    menu
}

/// Top-bar bypass control: a status pill whose dot, tint and label animate between On and
/// Bypassed when clicked or when the settings switch flips it.
fn bypass_control(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let bypassed = s.bypass;
    let tint = if bypassed { t.warn } else { t.ok };
    let status_key = if bypassed { "top-bypass-bypassed" } else { "top-bypass-on" };
    let label = if bypassed { "Bypassed" } else { "On" };
    row()
        .key("top-bypass")
        .role("button")
        .label(if bypassed { "Equalizer bypassed. Turn equalizer on." } else { "Equalizer on. Bypass equalizer." })
        .focusable(true)
        .h(28.0)
        .px(9.0)
        .gap(6.0)
        .radius(rr(8.0))
        .center_y()
        .fill(if bypassed { t.warn.alpha(0.14) } else { Color::TRANSPARENT })
        .border(p.hair, if bypassed { t.warn.alpha(0.35) } else { t.border_soft })
        .hover(if bypassed { t.warn.alpha(0.20) } else { t.hover })
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.96)
        .on_press_tx(|s: &mut Refect, tx: &mut Tx| {
            s.toggle_bypass();
            tx.instant();
        })
        .child(
            el().key("top-bypass-dot")
                .size(7.0, 7.0)
                .radius(3.5)
                .fill(tint)
                .motion(motion::SNAPPY)
                .a11y_hidden(),
        )
        .child(
            row()
                .key(status_key)
                .transition(Transition::offset(0.0, 5.0).combined(Transition::opacity()))
                .child(
                    text(label)
                        .key("top-bypass-label")
                        .font(ts(11.5, 600.0))
                        .color(if bypassed { t.warn } else { t.text })
                        .a11y_hidden(),
                ),
        )
}

fn output_label_of(s: &Refect, name: &str) -> String {
    if name.is_empty() {
        return "Output".into();
    }
    s.outputs
        .iter()
        .find(|o| o.name == name)
        .map(|o| o.label.clone())
        .unwrap_or_else(|| short_device(name))
}

/// The compact output switcher: built-in speakers, HDMI, USB and Bluetooth devices.
fn output_menu(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let mut options = row().key("output-options").gap(6.0).flex_wrap().min_w(0.0);
    if s.outputs.is_empty() {
        options = options.child(
            text("No output devices found")
                .key("output-empty")
                .font(ts(12.0, 450.0))
                .color(t.muted),
        );
    } else {
        for (i, d) in s.outputs.iter().enumerate() {
            let selected = d.name == s.output;
            options = options.child(
                row()
                    .key(format!("output-device-{i}"))
                    .role("radio")
                    .label(d.label.clone())
                    .checked(selected)
                    .focusable(true)
                    .h(28.0)
                    .px(10.0)
                    .gap(7.0)
                    .radius(rr(8.0))
                    .center_y()
                    .fill(if selected { t.panel_hi } else { t.panel })
                    .border(p.hair, if selected { t.border } else { t.border_soft })
                    .hover(t.hover)
                    .press(t.press)
                    .motion(motion::SNAPPY)
                    .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.select_output(i, tx))
                    .child(
                        el().key("dot")
                            .size(6.0, 6.0)
                            .radius(3.0)
                            .fill(if selected { t.accent } else { Color::TRANSPARENT })
                            .border(p.hair, if selected { t.accent } else { t.faint })
                            .a11y_hidden(),
                    )
                    .child(
                        text(d.label.clone())
                            .key("label")
                            .font(ts(12.0, if selected { 550.0 } else { 450.0 }))
                            .color(if selected { t.text } else { t.muted })
                            .max_w(190.0)
                            .truncate()
                            .a11y_hidden(),
                    ),
            );
        }
    }
    col()
        .key("output-menu")
        .w_full()
        .fill(t.panel)
        .radius(rr(12.0))
        .border(p.hair, t.border)
        .padding(9.0)
        .gap(7.0)
        .motion(motion::MORPH)
        .transition(Transition::offset(0.0, -5.0).combined(Transition::opacity()))
        .child(
            row()
                .key("output-menu-head")
                .w_full()
                .h(16.0)
                .gap(8.0)
                .center_y()
                .child(
                    text("Output device")
                        .key("output-menu-title")
                        .font(ts(11.0, 600.0))
                        .color(t.muted),
                )
                .child(
                    text("Equalized audio plays here")
                        .key("output-menu-sub")
                        .font(ts(11.0, 450.0))
                        .color(t.faint),
                )
                .child(el().key("output-menu-spring").grow(1.0))
                .child(
                    el().key("output-menu-close")
                        .role("button")
                        .label("Close output switcher")
                        .focusable(true)
                        .h(18.0)
                        .px(6.0)
                        .radius(rr(5.0))
                        .center()
                        .hover(t.hover)
                        .press(t.press)
                        .motion(motion::SNAPPY)
                        .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.close_output_menu(tx))
                        .child(
                            text("Done")
                                .font(ts(10.5, 550.0))
                                .color(t.muted)
                                .a11y_hidden(),
                        ),
                ),
        )
        .child(options)
        .child(
            row()
                .key("output-auto-row")
                .w_full()
                .gap(10.0)
                .pt(2.0)
                .center_y()
                .child(
                    col()
                        .key("output-auto-text")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text("Follow system default")
                                .key("title")
                                .font(ts(11.5, 500.0))
                                .color(t.text),
                        )
                        .child(
                            text("Switch automatically when the default output changes")
                                .key("sub")
                                .font(ts(10.5, 450.0))
                                .color(t.faint)
                                .truncate(),
                        ),
                )
                .child(switch(
                    "output-auto",
                    "Follow system default output",
                    s.auto_output,
                    p,
                    |s, tx| s.toggle_auto_output(tx),
                )),
        )
}



fn catalog_view(s: &Refect, _cx: &mut Cx<Refect>, p: Paint) -> El {
    let t = p.c;
    let q = s.catalog_query.text.trim().to_lowercase();
    let installed = s
        .entries
        .iter()
        .filter(|e| e.group == Group::AutoEq && s.installed.contains(&e.preset.name))
        .count();
    let online_matches: Vec<&OnlineCatalogEntry> = s.online_catalog.iter()
        .filter(|entry| q.is_empty() || entry.search.contains(&q))
        .collect();
    let mut list = col()
        .key("catalog-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_edge_fade(18.0)
        .gap(5.0)
        .pr(6.0);
    let mut shown = 0usize;
    for (i, e) in s.entries.iter().enumerate().filter(|(_, e)| e.group == Group::AutoEq) {
        if !q.is_empty() && !e.preset.name.to_lowercase().contains(&q) {
            continue;
        }
        shown += 1;
        let on = s.installed.contains(&e.preset.name);
        let modified = s.is_entry_modified(i);
        let action = if on {
            ghost_button(format!("catalog-remove-{i}"), "Remove", p, move |s, tx| {
                s.toggle_installed(i, tx)
            })
        } else {
            setting_button(format!("catalog-install-{i}"), "Install", p, move |s, tx| {
                s.toggle_installed(i, tx)
            })
        };
        let mut item = row()
            .key(format!("catalog-row-{i}"))
            .w_full()
            .h(if is_mini_window() { 36.0 } else { 48.0 })
            .px(if is_mini_window() { 9.0 } else { 12.0 })
            .gap(10.0)
            .radius(rr(10.0))
            .fill(t.panel)
            .border(p.hair, if on { t.border } else { t.border_soft })
            .center_y()
            .child(
                text(e.preset.name.clone())
                    .key("name")
                    .font(ts(13.0, if on { 550.0 } else { 450.0 }))
                    .color(if on { t.text } else { t.muted })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        if modified {
            item = item.child(
                ico(&ic::PENCIL, 11.5)
                    .key("edited-icon")
                    .color(t.accent)
                    .a11y_hidden(),
            );
        }
        item = item
            .child(
                text(format!("Preamp {}", fmt_db(e.preset.preamp)))
                    .key("detail")
                    .font(ts(10.5, 450.0).mono())
                    .color(t.faint)
                    .a11y_hidden(),
            )
            .child(action);
        list = list.child(item);
    }
    let online_cap = s.online_catalog_limit;
    list = list.child(
        row()
            .key("online-catalog-head")
            .w_full()
            .h(30.0)
            .gap(8.0)
            .center_y()
            .child(text("Community headphone library").font(ts(12.0, 600.0)).color(t.text))
            .child(el().grow(1.0))
            .child(text(if s.online_catalog_loading {
                "Loading…".to_string()
            } else if s.online_catalog_loaded && s.online_catalog_error.is_none() {
                format!("{} profiles", s.online_catalog.len())
            } else {
                "Connect to load".to_string()
            }).font(ts(10.5, 500.0)).color(t.faint))
            .child(if s.online_catalog_error.is_some() {
                ghost_button("online-catalog-retry", "Retry", p, |s, _tx| s.refresh_online_catalog())
            } else {
                el().size(1.0, 1.0).a11y_hidden()
            }),
    );
    for (i, entry) in online_matches.iter().take(online_cap).enumerate() {
        let entry = (*entry).clone();
        let saved_name = s.entries.iter().find(|saved| {
            saved.group == Group::Saved && saved.preset.name.eq_ignore_ascii_case(&entry.name)
        }).map(|saved| saved.preset.name.clone());
        let is_downloading = s.online_download_name.as_deref().is_some_and(|name| name == entry.name);
        let action = if let Some(name) = saved_name {
            ghost_button(format!("online-remove-{i}"), "Remove", p, move |s, tx| {
                s.remove_online_preset(&name, tx)
            })
        } else if is_downloading {
            ghost_button(format!("online-download-{i}"), "Downloading…", p, |_, _| {})
        } else {
            let download = entry.clone();
            setting_button(format!("online-download-{i}"), "Install", p, move |s, _tx| {
                s.download_online_preset(download.clone())
            })
        };
        list = list.child(
            row()
                .key(format!("online-row-{}-{i}", entry.id))
                .w_full()
                .h(if is_mini_window() { 38.0 } else { 48.0 })
                .px(if is_mini_window() { 8.0 } else { 10.0 })
                .gap(8.0)
                .radius(rr(9.0))
                .fill(t.panel)
                .border(p.hair, t.border_soft)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text(entry.name).font(ts(11.5, 520.0)).color(t.text).truncate())
                        .child(text(format!("{} · {}", entry.creator, entry.details))
                            .font(ts(9.5, 450.0)).color(t.faint).truncate()),
                )
                .child(action),
        );
    }
    if s.online_catalog.is_empty() && s.online_catalog_error.is_none() && !s.online_catalog_loading {
        list = list.child(text("The online catalog loads when this page opens.")
            .font(ts(10.5, 450.0)).color(t.faint).w_full().py(4.0));
    }
    if s.online_catalog_loading {
        list = list.child(text("Loading the downloadable catalog from GitHub…")
            .font(ts(10.5, 450.0)).color(t.faint).w_full().py(4.0));
    }
    if let Some(error) = &s.online_catalog_error {
        list = list.child(text(format!("Online catalog: {error}"))
            .font(ts(10.5, 450.0)).color(t.warn).w_full().wrap());
    }
    if online_matches.len() > online_cap {
        let remaining = online_matches.len() - online_cap;
        list = list.child(
            col()
                .key("online-catalog-more")
                .w_full()
                .gap(4.0)
                .py(8.0)
                .child(text(format!("Showing {online_cap} of {} matches · {remaining} more available", online_matches.len()))
                    .font(ts(10.5, 450.0)).color(t.faint).w_full().align(Align::Center))
                .child(setting_button("online-catalog-show-more", "Load 100 more", p, |s, _tx| {
                    s.show_more_online_catalog();
                }))
        );
    }
    if shown == 0 && online_matches.is_empty() && !s.online_catalog_loading {
        list = list.child(
            col()
                .key("catalog-empty")
                .w_full()
                .py(28.0)
                .px(10.0)
                .gap(5.0)
                .child(text("No presets match").font(type_body()).color(t.text).w_full().align(Align::Center))
                .child(
                    text(format!("Nothing matches '{}' in the AutoEQ catalog.", s.catalog_query.text.trim()))
                        .font(type_label())
                        .color(t.muted)
                        .w_full()
                        .align(Align::Center)
                        .wrap(),
                ),
        );
    }
    let search = row()
        .key("catalog-search-box")
        .role("textbox")
        .label("Search community presets")
        .w_full()
        .max_w(440.0)
        .h(32.0)
        .pl(10.0)
        .pr(8.0)
        .gap(7.0)
        .radius(rr(10.0))
        .fill(t.panel)
        .border(p.hair, if s.catalog_query.focused { p.accent_line } else { t.border })
        .center_y()
        .child(
            ico(&ic::MAGNIFYING_GLASS, 14.0)
                .key("catalog-search-icon")
                .color(if s.catalog_query.focused { t.accent } else { t.faint })
                .a11y_hidden(),
        )
        .child(
            text_input(&s.catalog_query, ts(12.5, 400.0))
                .key("catalog-search")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(t.text)
                .placeholder(placeholder("Search 12,000+ community presets…"), t.muted)
                .caret(caret_color(s, &p), t.accent.alpha(0.28))
                .on_edit(|s: &mut Refect| &mut s.catalog_query),
        );
    col()
        .key("catalog-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(if is_mini_window() { 7.0 } else { 14.0 })
        .motion(motion::SNAP)
        .child(
            row()
                .key("catalog-head")
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    col()
                        .key("catalog-head-text")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            text("Preset library")
                                .key("catalog-title")
                                .font(ts(18.0, 600.0).tracking(-0.15))
                                .color(t.text),
                        )
                        .child(if is_mini_window() {
                            text("MINI · PRESET LIBRARY").key("catalog-sub-mini").font(ts(9.5, 600.0).tracking(0.5)).color(t.faint)
                        } else {
                            text("Install AutoEQ corrections to show them in Refect and the Omarchy plugin. Removed presets stay in the catalog.")
                                .key("catalog-sub")
                                .font(ts(12.0, 450.0))
                                .color(t.muted)
                                .wrap()
                        }),
                )
                .child(
                    row()
                        .key("catalog-count")
                        .h(24.0)
                        .px(9.0)
                        .gap(5.0)
                        .radius(rr(8.0))
                        .fill(p.accent_soft)
                        .border(p.hair, p.accent_line)
                        .center_y()
                        .child(
                            text(format!("{installed} installed"))
                                .font(ts(11.0, 550.0))
                                .color(t.accent)
                                .a11y_hidden(),
                        ),
                ),
        )
        .child(search)
        .child(list)
}

fn eq_workspace(s: &Refect, cx: &mut Cx<Refect>, p: Paint) -> El {
    if is_mini_window() {
        return mini_workspace(s, p);
    }
    col()
        .key("eq-workspace")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(sc(if is_mini_window() { 7.0 } else { 10.0 }))
        .motion(motion::INSTANT)
        .child(curve_card(s, cx, p))
        .child(faders_card(s, p))
        .child(apps_card(s, p))
}

/// A real compact window mode for tiled layouts: show the active preset and a few
/// useful values, with quick band selection, instead of shrinking the full editor.
fn mini_workspace(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let band = s.preset.bands.get(s.selected);
    let mut selectors = row().key("mini-band-selectors").w_full().gap(4.0).center_y();
    for i in 0..s.preset.bands.len() {
        let selected = i == s.selected;
        selectors = selectors.child(
            el()
                .key(format!("mini-band-{i}"))
                .role("button")
                .label(format!("Select band {}", i + 1))
                .focusable(true)
                .size(26.0, 24.0)
                .radius(rr(7.0))
                .center()
                .fill(if selected { p.accent_soft } else { Color::TRANSPARENT })
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.open_band(i, tx))
                .child(
                    text(format!("{}", i + 1))
                        .font(ts(10.5, if selected { 650.0 } else { 500.0 }).mono())
                        .color(if selected { t.accent } else { t.faint })
                        .a11y_hidden(),
                ),
        );
    }

    let info_cell = |key: &str, label: &str, value: String| {
        col()
            .key(key.to_string())
            .grow(1.0)
            .min_w(0.0)
            .gap(3.0)
            .child(text(label).font(ts(10.0, 500.0)).color(t.faint))
            .child(text(value).font(ts(13.0, 600.0).mono()).color(t.text).truncate())
    };

    col()
        .key("mini-workspace")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .motion(motion::INSTANT)
        .child(
            col()
                .key("mini-summary-card")
                .w_full()
                .gap(8.0)
                .padding(12.0)
                .fill(t.panel)
                .radius(rr(12.0))
                .border(p.hair, t.border)
                .child(
                    row()
                        .key("mini-summary-head")
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(text("MINI · CURRENT PRESET").font(ts(9.5, 650.0).tracking(0.6)).color(t.faint))
                        .child(el().key("mini-head-space").grow(1.0))
                        .child(text(if s.bypass { "Bypassed" } else { "Equalizer on" })
                            .font(ts(10.5, 550.0)).color(if s.bypass { t.muted } else { t.accent }))
                )
                .child(
                    text(s.preset.name.clone())
                        .key("mini-preset-name")
                        .font(ts(18.0, 620.0).tracking(-0.2))
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    row()
                        .key("mini-summary-values")
                        .w_full()
                        .gap(14.0)
                        .child(info_cell("mini-preamp", "PREAMP", fmt_db(s.preset.preamp)))
                        .child(info_cell("mini-frequency", "FREQUENCY", band.map(|b| fmt_freq(b.freq)).unwrap_or_else(|| "—".into())))
                        .child(info_cell("mini-gain", "GAIN", band.map(|b| fmt_db(b.gain)).unwrap_or_else(|| "—".into())))
                        .child(info_cell("mini-q", "Q", band.map(|b| format!("{:.2}", b.q)).unwrap_or_else(|| "—".into())))
                ),
        )
        .child(
            row()
                .key("mini-band-card")
                .w_full()
                .gap(10.0)
                .padding(8.0)
                .fill(t.panel)
                .radius(rr(11.0))
                .border(p.hair, t.border)
                .center_y()
                .child(text("BAND").font(ts(9.5, 650.0).tracking(0.5)).color(t.faint))
                .child(selectors),
        )
        .child(
            row()
                .key("mini-output-card")
                .w_full()
                .gap(8.0)
                .padding(10.0)
                .fill(t.panel)
                .radius(rr(11.0))
                .border(p.hair, t.border)
                .center_y()
                .child(ico(&ic::OUTLINE_AUDIO, 14.0).color(t.accent).a11y_hidden())
                .child(text(output_label_of(s, &s.output)).font(ts(11.5, 550.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(match s.apps.len() { 0 => "No apps".into(), 1 => "1 app playing".into(), n => format!("{n} apps playing") })
                    .font(ts(10.5, 500.0)).color(t.muted)),
        )
}

fn mini_bands_workspace(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let mut rows = col()
        .key("mini-bands-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_edge_fade(12.0)
        .gap(3.0);
    for (i, band) in s.preset.bands.iter().enumerate() {
        let selected = i == s.selected;
        rows = rows.child(
            row()
                .key(format!("mini-band-row-{i}"))
                .role("button")
                .label(format!("Band {}, {}, {}, {}", i + 1, kind_label(band.kind), fmt_freq(band.freq), fmt_db(band.gain)))
                .focusable(true)
                .w_full()
                .h(32.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(rr(8.0))
                .fill(if selected { p.accent_soft } else { t.panel })
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.open_band(i, tx))
                .child(text(format!("{:02}", i + 1)).font(ts(10.5, 600.0).mono()).color(if selected { t.accent } else { t.faint }).w(26.0))
                .child(text(kind_label(band.kind)).font(ts(11.0, 500.0)).color(t.muted).w(78.0).truncate())
                .child(text(fmt_freq(band.freq)).font(ts(11.0, 500.0).mono()).color(t.text).grow(1.0).min_w(0.0))
                .child(text(fmt_db(band.gain)).font(ts(11.0, 550.0).mono()).color(if selected { t.accent } else { t.text }).w(48.0).align(Align::End))
                .child(text(format!("Q {:.2}", band.q)).font(ts(10.0, 450.0).mono()).color(t.faint).w(48.0).align(Align::End)),
        );
    }
    col()
        .key("mini-bands-workspace")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(7.0)
        .child(
            row()
                .key("mini-bands-head")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("MINI · BAND OVERVIEW").font(ts(9.5, 650.0).tracking(0.6)).color(t.faint))
                .child(el().key("mini-bands-spring").grow(1.0))
                .child(text(format!("{} filters", s.preset.bands.len())).font(ts(10.5, 500.0)).color(t.muted)),
        )
        .child(rows)
}

// --- Response curve ----------------------------------------------------------------------------

fn curve_card(s: &Refect, cx: &mut Cx<Refect>, p: Paint) -> El {
    let t = p.c;
    let [pw, ph] = cx.layout_size("plot").unwrap_or([640.0, 240.0]);
    let pw = pw.max(60.0);
    let ph = ph.max(40.0);
    let last = s.preset.bands.len().saturating_sub(1);
    let selected = s.selected.min(last);
    let band = &s.preset.bands[selected];
    let shape = curve_shape(&s.preset, selected, pw, ph, p, s.show_grid, s.show_preamp, s.fill_curve);
    let mut plot = el()
        .key("plot")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .label("Response curve. Drag a band point to change its frequency and gain.")
        .on_drag(plot_drag)
        .child(canvas(shape).key("plot-canvas").absolute(0.0, 0.0).size(pw, ph).a11y_hidden());
    for (i, b) in s.preset.bands.iter().enumerate() {
        if b.kind == BandKind::Off {
            continue;
        }
        let (x, y) = band_point(b, pw, ph);
        let sel = i == selected;
        let size = if sel { 14.0 } else { 11.0 };
        if sel {
            plot = plot.child(
                el().key("handle-halo")
                    .absolute(x - 12.0, y - 12.0)
                    .size(24.0, 24.0)
                    .radius(12.0)
                    .fill(t.accent.alpha(0.16))
                    .a11y_hidden(),
            );
        }
        plot = plot.child(
            el().key(format!("handle-{i}"))
                .absolute(x - size / 2.0, y - size / 2.0)
                .size(size, size)
                .radius(size / 2.0)
                .fill(if sel { t.accent } else { t.panel })
                .border(
                    if sel { 2.2 } else { 1.8 },
                    if sel { t.panel } else { t.accent.alpha(0.85) },
                )
                .shadow(0.0, 1.5, t.knob_shadow)
                .a11y_hidden(),
        );
    }

    let mut readout = row()
        .key("curve-readout")
        .gap(10.0)
        .center_y()
        .child(
            text(format!("Band {}", selected + 1))
                .key("readout-band")
                .font(ts(11.5, 500.0))
                .color(t.faint),
        );
    if band.kind == BandKind::Off {
        readout = readout.child(
            text("Off")
                .key("readout-off")
                .font(ts(11.0, 500.0))
                .color(t.muted),
        );
    } else {
        for (key, value) in [
            ("readout-freq", fmt_freq(band.freq)),
            ("readout-gain", fmt_db(band.gain)),
            ("readout-q", format!("Q {:.2}", band.q)),
        ] {
            readout = readout.child(
                text(value)
                    .key(key)
                    .font(ts(11.0, 500.0).mono())
                    .color(t.muted),
            );
        }
    }

    let header = row()
        .key("curve-head")
        .w_full()
        .h(20.0)
        .gap(8.0)
        .center_y()
        .child(
            text("Response")
                .key("curve-title")
                .font(ts(11.5, 600.0))
                .color(t.muted),
        )
        .child(el().key("head-spring").grow(1.0))
        .child(readout);

    let mut y_axis = col().key("y-axis").w(30.0).h_full();
    for (db, label) in DB_TICKS {
        let y = y_of(db, ph);
        y_axis = y_axis.child(
            text(label)
                .key(format!("db-{label}"))
                .absolute(0.0, (y - 6.0).clamp(0.0, (ph - 12.0).max(0.0)))
                .w(26.0)
                .font(ts(10.5, 500.0).mono())
                .color(if db == 0.0 { t.muted } else { t.faint })
                .align(Align::End)
                .a11y_hidden(),
        );
    }

    let mut x_axis = el().key("x-axis").grow(1.0).min_w(0.0).h(14.0);
    for (f, label) in FREQ_TICKS {
        let x = freq_to_norm(f) * pw;
        let left = (x - 15.0).clamp(0.0, (pw - 30.0).max(0.0));
        x_axis = x_axis.child(
            text(label)
                .key(format!("hz-{label}"))
                .absolute(left, 0.0)
                .w(30.0)
                .font(ts(10.5, 500.0).mono())
                .color(t.faint)
                .align(Align::Center)
                .a11y_hidden(),
        );
    }

    let mut card = col()
        .key("curve-card")
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(120.0)
        .fill(t.panel)
        .radius(rr(14.0))
        .border(p.hair, t.border)
        .padding(if is_mini_window() { 8.0 } else { 12.0 })
        .gap(if is_mini_window() { 4.0 } else { 6.0 })
        .child(header)
        .child(
            row()
                .key("plot-row")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(6.0)
                .child(y_axis)
                .child(plot),
        )
        .child(
            row()
                .key("x-row")
                .w_full()
                .h(14.0)
                .child(el().key("x-spacer").w(36.0))
                .child(x_axis),
        )
    ;
    if s.show_spectrum && !is_mini_window() {
        card = card
            .child(el().key("viz-hair").w_full().h(p.hair).fill(t.border_soft).a11y_hidden())
            .child(spectrum_strip(s, cx, p));
    }
    card
}

fn y_of(db: f32, h: f32) -> f32 {
    (1.0 - (db.clamp(-DB_VIEW, DB_VIEW) + DB_VIEW) / (2.0 * DB_VIEW)) * h
}

fn band_point(b: &Band, w: f32, h: f32) -> (f32, f32) {
    (freq_to_norm(b.freq) * w, y_of(b.gain, h))
}

fn curve_shape(preset: &Preset, selected: usize, w: f32, h: f32, p: Paint, show_grid: bool, show_preamp: bool, fill_curve: bool) -> Shape {
    let t = p.c;
    let mut shape = Shape::new().view_box(w, h);
    if show_grid {
        for (f, _) in FREQ_TICKS {
            let x = freq_to_norm(f) * w;
            shape = shape.line([x, 0.0], [x, h], 0.55, LineCap::Butt, t.grid);
        }
        for (db, _) in DB_TICKS {
            if db == 0.0 {
                continue;
            }
            let y = y_of(db, h);
            shape = shape.line([0.0, y], [w, y], 0.55, LineCap::Butt, t.grid);
        }
    }
    let zero = y_of(0.0, h);
    shape = shape.line([0.0, zero], [w, zero], 0.7, LineCap::Butt, t.grid_zero);
    if show_preamp && preset.preamp.abs() > 0.05 {
        // Dashed preamp reference so the curve and its headroom target read separately.
        let y = y_of(preset.preamp, h);
        let mut x = 0.0;
        while x < w {
            let end = (x + 6.0).min(w);
            shape = shape.line([x, y], [end, y], 0.65, LineCap::Butt, p.accent_line);
            x += 11.0;
        }
    }
    if let Some(b) = preset.bands.get(selected) {
        if b.kind != BandKind::Off {
            let x = freq_to_norm(b.freq) * w;
            shape = shape.line([x, 0.0], [x, h], 0.65, LineCap::Butt, t.accent.alpha(0.14));
        }
    }
    // Cache the 720-point DSP response keyed by preset values so window resizing and
    // spectrum ticks only rescale the cached coordinates instead of re-evaluating biquads.
    thread_local! {
        static CURVE_CACHE: RefCell<Option<(u64, Vec<f32>, Vec<f32>)>> = const { RefCell::new(None) };
    }
    let curve_key = {
        let mut k = 0xcbf29ce484222325u64;
        let mix = |k: &mut u64, v: u64| {
            *k ^= v;
            *k = k.wrapping_mul(0x100000001b3);
        };
        mix(&mut k, preset.preamp.to_bits() as u64);
        for b in &preset.bands {
            mix(&mut k, b.kind as u64);
            mix(&mut k, b.freq.to_bits() as u64);
            mix(&mut k, b.gain.to_bits() as u64);
            mix(&mut k, b.q.to_bits() as u64);
        }
        k
    };
    shape = CURVE_CACHE.with(|cache| {
        let mut slot = cache.borrow_mut();
        let hit = slot.as_ref().is_some_and(|(cached, _, _)| *cached == curve_key);
        if !hit {
            let n = 720;
            let freqs: Vec<f32> = (0..n)
                .map(|i| FREQ_RANGE.0 * (FREQ_RANGE.1 / FREQ_RANGE.0).powf(i as f32 / (n - 1) as f32))
                .collect();
            let dbs = response(preset, &freqs, refect_audio::SAMPLE_RATE as f32);
            let nx: Vec<f32> = freqs.iter().map(|&f| freq_to_norm(f)).collect();
            *slot = Some((curve_key, nx, dbs));
        }
        let (_, norm_x, dbs) = slot.as_ref().unwrap();
        let pts: Vec<[f32; 2]> = norm_x
            .iter()
            .zip(dbs.iter())
            .map(|(&xn, &db)| [xn * w, y_of(db, h)])
            .collect();
        if fill_curve {
            // Split the area under the curve by sign: boosts get a stronger wash than cuts.
            let n = dbs.len();
            let mut start = 0usize;
            while start < n {
                let positive = dbs[start] >= 0.0;
                let mut run: Vec<[f32; 2]> = Vec::new();
                let first_x = if start > 0 && ((dbs[start - 1] >= 0.0) != positive) {
                    let denom = dbs[start] - dbs[start - 1];
                    let f = if denom.abs() < 1e-6 { 0.0 } else { (-dbs[start - 1] / denom).clamp(0.0, 1.0) };
                    let x = pts[start - 1][0] + f * (pts[start][0] - pts[start - 1][0]);
                    run.push([x, zero]);
                    x
                } else {
                    run.push(pts[start]);
                    pts[start][0]
                };
                let mut end = start + 1;
                while end < n && (dbs[end] >= 0.0) == positive {
                    run.push(pts[end]);
                    end += 1;
                }
                let last_x = if end < n {
                    let denom = dbs[end] - dbs[end - 1];
                    let f = if denom.abs() < 1e-6 { 0.0 } else { (-dbs[end - 1] / denom).clamp(0.0, 1.0) };
                    let x = pts[end - 1][0] + f * (pts[end][0] - pts[end - 1][0]);
                    run.push([x, zero]);
                    x
                } else {
                    pts[n - 1][0]
                };
                if last_x > first_x + 0.01 {
                    run.push([last_x, zero]);
                    run.push([first_x, zero]);
                    shape = shape.fill(run, t.accent.alpha(if positive { 0.13 } else { 0.06 }));
                }
                start = end;
            }
        }
        shape.stroke(pts, 1.15, t.accent)
    });
    shape
}

fn spectrum_strip(s: &Refect, cx: &mut Cx<Refect>, p: Paint) -> El {
    let t = p.c;
    let [vw, vh] = cx.layout_size("viz").unwrap_or([600.0, VIZ_H]);
    let vw = vw.max(40.0);
    let vh = vh.max(8.0);
    let shape = spectrum_shape(&s.spectrum, vw, vh, p, s.viz);
    row()
        .key("viz-strip")
        .w_full()
        .h(VIZ_H)
        .gap(8.0)
        .center_y()
        .child(
            text("Spectrum")
                .key("viz-label")
                .font(ts(10.5, 600.0))
                .color(t.faint)
                .w(58.0),
        )
        .child(
            el().key("viz")
                .grow(1.0)
                .min_w(0.0)
                .h(VIZ_H)
                .child(
                    canvas(shape)
                        .key("viz-canvas")
                        .absolute(0.0, 0.0)
                        .size(vw, vh)
                        .a11y_hidden(),
                ),
        )
}

fn spectrum_shape(levels: &[f32], w: f32, h: f32, p: Paint, style: VizStyle) -> Shape {
    let t = p.c;
    let n = levels.len().max(1);
    let mut shape = Shape::new().view_box(w, h);
    shape = shape.line([0.0, h - 0.5], [w, h - 0.5], 0.7, LineCap::Butt, t.border_soft);
    match style {
        VizStyle::Bars | VizStyle::Mirror => {
            // Thin bars centred in equal slots: the gap carries most of each slot.
            let slot = w / n as f32;
            let bw = (slot * 0.27).clamp(1.0, 6.5);
            let mirror = style == VizStyle::Mirror;
            for (i, &level) in levels.iter().enumerate() {
                let norm = level.clamp(0.0, 1.0);
                let x = i as f32 * slot + (slot - bw) / 2.0;
                let bar_h = (norm * (h - 1.5)).max(1.5);
                let y = if mirror { (h - bar_h) / 2.0 } else { h - bar_h };
                let color = if norm > 0.012 { t.accent.alpha(0.72) } else { t.accent.alpha(0.16) };
                shape = shape.fill(vec![[x, y], [x + bw, y], [x + bw, y + bar_h], [x, y + bar_h]], color);
            }
        }
        VizStyle::Line => {
            let mut pts: Vec<[f32; 2]> = Vec::with_capacity(n);
            for (i, &level) in levels.iter().enumerate() {
                let norm = level.clamp(0.0, 1.0);
                let x = if n <= 1 { w / 2.0 } else { i as f32 / (n - 1) as f32 * w };
                let y = h - 2.0 - norm * (h - 5.0);
                pts.push([x, y]);
            }
            let mut area = Vec::with_capacity(n + 2);
            area.push([0.0, h]);
            area.extend(pts.iter().copied());
            area.push([w, h]);
            shape = shape.fill(area, t.accent.alpha(0.10));
            if !pts.is_empty() {
                shape = shape.stroke(pts, 0.95, t.accent.alpha(0.85));
            }
        }
    }
    shape
}

fn plot_drag(s: &mut Refect, d: &mut Drag, tx: &mut Tx) {
    let w = d.w.max(1.0);
    let h = d.h.max(1.0);
    match d.phase {
        Phase::Down => {
            let nearest = s
                .preset
                .bands
                .iter()
                .enumerate()
                .filter(|(_, b)| b.kind != BandKind::Off)
                .map(|(i, b)| {
                    let (bx, by) = band_point(b, w, h);
                    (i, ((bx - d.x).powi(2) + (by - d.y).powi(2)).sqrt())
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            s.drag_band_origin = None;
            d.data = -1.0;
            if let Some((i, dist)) = nearest {
                s.select_band(i);
                if dist <= 26.0 {
                    s.drag_band_origin = Some((i, s.preset.bands[i]));
                    d.data = i as f32;
                }
            }
            tx.instant();
        }
        Phase::Move if d.data >= 0.0 => {
            let i = d.data as usize;
            if i < s.preset.bands.len() {
                let freq = round_freq(norm_to_freq((d.x / w).clamp(0.0, 1.0)));
                let gain = round1(norm_to_db(1.0 - (d.y / h).clamp(0.0, 1.0), (-DB_VIEW, DB_VIEW)));
                s.edit_band(i, tx, |b| {
                    b.freq = freq;
                    b.gain = gain;
                });
            }
        }
        Phase::Up => {
            if let Some((i, orig)) = s.drag_band_origin.take() {
                if d.cancelled() {
                    s.edit_band(i, tx, |b| *b = orig);
                }
            }
        }
        _ => {}
    }
}

// --- Faders ------------------------------------------------------------------------------------

struct Fader<'a> {
    key: &'a str,
    caption: &'a str,
    a11y_label: String,
    a11y_value: String,
    value_text: String,
    value: f32,
    min: f32,
    max: f32,
    norm: f32,
    selected: bool,
    muted: bool,
}

fn faders_card(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let mut faders = row()
        .key("faders")
        .w_full()
        .h(if is_mini_window() { 156.0 } else { FADERS_CARD_H })
        .fill(t.panel)
        .radius(rr(14.0))
        .border(p.hair, t.border)
        .padding(10.0)
        .gap(4.0);

    let preamp = s.preset.preamp;
    faders = faders.child(fader_column(
        Fader {
            key: "preamp",
            caption: "Pre",
            a11y_label: "Preamp gain".into(),
            a11y_value: fmt_db(preamp),
            value_text: fmt_signed(preamp),
            value: preamp,
            min: PREAMP_RANGE.0,
            max: PREAMP_RANGE.1,
            norm: db_to_norm(preamp, PREAMP_RANGE),
            selected: false,
            muted: false,
        },
        p,
        move |s: &mut Refect, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Down => {
                let orig = s.preset.preamp;
                let kc = knob_center(orig, PREAMP_RANGE, d.h);
                let grab = if (d.y - kc).abs() <= FADER_KNOB_H / 2.0 + 2.0 {
                    d.y - kc
                } else {
                    0.0
                };
                s.drag_gain_origin = orig;
                s.drag_grab = grab;
                if grab == 0.0 {
                    let g = gain_from_y(d.y, 0.0, d.h, PREAMP_RANGE);
                    s.set_preamp(g, tx);
                }
            }
            Phase::Move => {
                let g = gain_from_y(d.y, s.drag_grab, d.h, PREAMP_RANGE);
                s.set_preamp(g, tx);
            }
            Phase::Up => {
                if d.cancelled() {
                    let o = s.drag_gain_origin;
                    s.set_preamp(o, tx);
                }
            }
        },
        |s: &mut Refect, tx: &mut Tx| s.set_preamp(0.0, tx),
        |s: &mut Refect, steps: i32, tx: &mut Tx| {
            let g = round1((s.preset.preamp + steps as f32 * 0.5).clamp(PREAMP_RANGE.0, PREAMP_RANGE.1));
            s.set_preamp(g, tx);
        },
    ));
    faders = faders.child(
        col()
            .key("fader-sep-col")
            .pt(FADER_LABEL_H + 2.0)
            .child(
                el().key("fader-sep")
                    .w(p.hair)
                    .h(FADER_H)
                    .fill(t.border_soft)
                    .a11y_hidden(),
            ),
    );

    for i in 0..BANDS {
        let b = &s.preset.bands[i];
        let muted = b.kind == BandKind::Off;
        faders = faders.child(fader_column(
            Fader {
                key: &format!("fader-{i}"),
                caption: &fmt_freq_short(b.freq),
                a11y_label: format!("Band {} gain", i + 1),
                a11y_value: format!("{}, {}", fmt_db(b.gain), fmt_freq(b.freq)),
                value_text: fmt_signed(b.gain),
                value: b.gain,
                min: GAIN_RANGE.0,
                max: GAIN_RANGE.1,
                norm: db_to_norm(b.gain, GAIN_RANGE),
                selected: i == s.selected,
                muted,
            },
            p,
            move |s: &mut Refect, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => {
                    s.select_band(i);
                    let orig = s.preset.bands[i].gain;
                    let kc = knob_center(orig, GAIN_RANGE, d.h);
                    let grab = if (d.y - kc).abs() <= FADER_KNOB_H / 2.0 + 2.0 {
                        d.y - kc
                    } else {
                        0.0
                    };
                    s.drag_gain_origin = orig;
                    s.drag_grab = grab;
                    if grab == 0.0 {
                        let g = gain_from_y(d.y, 0.0, d.h, GAIN_RANGE);
                        s.edit_band(i, tx, |b| b.gain = g);
                    }
                    tx.instant();
                }
                Phase::Move => {
                    let g = gain_from_y(d.y, s.drag_grab, d.h, GAIN_RANGE);
                    s.edit_band(i, tx, |b| b.gain = g);
                }
                Phase::Up => {
                    if d.cancelled() {
                        let o = s.drag_gain_origin;
                        s.edit_band(i, tx, |b| b.gain = o);
                    }
                }
            },
            move |s: &mut Refect, tx: &mut Tx| s.edit_band(i, tx, |b| b.gain = 0.0),
            move |s: &mut Refect, steps: i32, tx: &mut Tx| {
                let cur = s.preset.bands[i].gain;
                s.edit_band(i, tx, |b| {
                    b.gain = round1((cur + steps as f32 * 0.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1));
                });
            },
        ));
    }
    faders
}

fn fader_column<F, D, S2>(f: Fader<'_>, p: Paint, on_drag: F, on_double: D, on_step: S2) -> El
where
    F: Fn(&mut Refect, &mut Drag, &mut Tx) + 'static,
    D: Fn(&mut Refect, &mut Tx) + 'static,
    S2: Fn(&mut Refect, i32, &mut Tx) + 'static,
{
    let t = p.c;
    let caption = f.caption.to_string();
    let knob_fill = if f.muted {
        t.faint
    } else if f.selected {
        t.accent
    } else {
        t.knob
    };
    let fill = if f.muted {
        t.faint
    } else if f.selected {
        t.accent
    } else {
        t.fill_neutral
    };
    let caption_color = if f.muted {
        t.faint
    } else if f.selected {
        t.text
    } else {
        t.muted
    };
    let value_color = if f.muted {
        t.faint
    } else if f.selected {
        t.accent_text
    } else {
        t.muted
    };
    // The highlight is a compact pill around the track, not a box over the whole column.
    let pill = if f.selected {
        if f.muted {
            t.hover
        } else {
            p.accent_wash
        }
    } else {
        Color::TRANSPARENT
    };
    let pill_hover = if f.selected { pill } else { t.hover };
    // Same hairline outline as the Reset ghost button, so the selected fader
    // reads as a highlighted control rather than a tinted track.
    let pill_border = if f.selected { t.border } else { Color::TRANSPARENT };
    // A column so items_center() centres the fader visual horizontally in the column.
    let area = col()
        .key(f.key)
        .role("slider")
        .label(f.a11y_label)
        .range_value(f.value as f64, f.min as f64, f.max as f64)
        .range_step(0.5)
        .a11y_value(f.a11y_value)
        .focusable(true)
        .w_full()
        .h(FADER_H)
        .items_center()
        .on_drag(on_drag)
        .on_double_press_tx(on_double)
        .on_step(on_step)
        .child(fader_visual(f.norm, p, knob_fill, fill, pill, pill_hover, pill_border));
    col()
        .key(format!("{}-col", f.key))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(f.value_text)
                .key("value")
                .font(ts(11.0, 550.0).mono())
                .color(value_color)
                .w_full()
                .h(FADER_LABEL_H)
                .align(Align::Center)
                .max_lines(1)
                .a11y_hidden(),
        )
        .child(area)
        .child(
            text(caption)
                .key("caption")
                .font(ts(10.5, 500.0).mono())
                .color(caption_color)
                .w_full()
                .h(FADER_LABEL_H)
                .align(Align::Center)
                .max_lines(1)
                .a11y_hidden(),
        )
}

fn fader_visual(
    norm: f32,
    p: Paint,
    knob_fill: Color,
    fill_color: Color,
    pill: Color,
    pill_hover: Color,
    pill_border: Color,
) -> El {
    let t = p.c;
    let w = FADER_VISUAL_W;
    let travel = FADER_H - FADER_KNOB_H;
    let zero_center = FADER_KNOB_H / 2.0 + travel / 2.0;
    let knob_top = (1.0 - norm.clamp(0.0, 1.0)) * travel;
    let knob_center = knob_top + FADER_KNOB_H / 2.0;
    let (fill_top, fill_h) = if knob_center <= zero_center {
        (knob_center, zero_center - knob_center)
    } else {
        (zero_center, knob_center - zero_center)
    };
    let track_w = 3.0;
    let track_left = (w - track_w) / 2.0;
    let knob_left = (w - FADER_KNOB_W) / 2.0;
    let zero_w = 13.0;
    col()
        .key("fader-visual")
        .w(w)
        .h(FADER_H)
        .radius(14.0)
        .fill(pill)
        .border(p.hair, pill_border)
        .hover(pill_hover)
        .motion(motion::SNAPPY)
        .a11y_hidden()
        .child(
            el().key("zero")
                .absolute((w - zero_w) / 2.0, zero_center - p.hair / 2.0)
                .size(zero_w, p.hair)
                .fill(t.border)
                .a11y_hidden(),
        )
        .child(
            el().key("track")
                .absolute(track_left, 0.0)
                .size(track_w, FADER_H)
                .radius(track_w / 2.0)
                .fill(t.track)
                .a11y_hidden(),
        )
        .child(
            el().key("fill")
                .absolute(track_left, fill_top)
                .size(track_w, fill_h.max(0.0))
                .radius(track_w / 2.0)
                .fill(if fill_h > 0.2 { fill_color } else { Color::TRANSPARENT })
                .a11y_hidden(),
        )
        .child(
            el().key("knob")
                .absolute(knob_left, knob_top)
                .size(FADER_KNOB_W, FADER_KNOB_H)
                .radius(6.0)
                .fill(knob_fill)
                .shadow(1.0, 2.0, t.knob_shadow)
                .shadow(0.0, 0.5, t.edge)
                .a11y_hidden(),
        )
}

/// Pointer y (local to the fader) to gain: maps the knob centre, clamped to the track.
fn gain_from_y(y: f32, grab: f32, h: f32, range: (f32, f32)) -> f32 {
    let travel = (h - FADER_KNOB_H).max(1.0);
    let center = (y - grab).clamp(FADER_KNOB_H / 2.0, FADER_KNOB_H / 2.0 + travel);
    let norm = 1.0 - (center - FADER_KNOB_H / 2.0) / travel;
    round1(range.0 + norm * (range.1 - range.0))
}

fn knob_center(gain: f32, range: (f32, f32), h: f32) -> f32 {
    let travel = (h - FADER_KNOB_H).max(1.0);
    FADER_KNOB_H / 2.0 + (1.0 - db_to_norm(gain, range)) * travel
}

// --- Playing apps ------------------------------------------------------------------------------

fn apps_card(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let n = s.apps.len();
    let count = match n {
        0 => "None".to_string(),
        1 => "1 app".to_string(),
        _ => format!("{n} apps"),
    };
    let header = row()
        .key("apps-head")
        .w_full()
        .h(18.0)
        .gap(8.0)
        .center_y()
        .child(
            text("Playing now")
                .key("apps-title")
                .font(ts(11.5, 600.0))
                .color(t.muted),
        )
        .child(
            text(count)
                .key("apps-count")
                .font(ts(11.0, 500.0))
                .color(t.faint),
        )
        .child(el().key("apps-spring").grow(1.0));

    let body = if s.apps.is_empty() {
        let mut empty = col()
            .key("apps-empty")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .justify_center()
            .gap(2.0)
            .child(
                text("Nothing playing")
                    .key("apps-empty-title")
                    .font(ts(12.0, 500.0))
                    .color(t.muted),
            );
        if !is_mini_window() {
            empty = empty.child(
                text("Start audio in any app and it routes through Refect.")
                    .key("apps-empty-hint")
                    .font(ts(11.0, 450.0))
                    .color(t.faint),
            );
        }
        empty
    } else {
        let mut list = col()
            .key("apps-list")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(4.0);
        for app in &s.apps {
            let id = app.id;
            let pct = (app.volume.clamp(0.0, 1.0) * 100.0).round() as i32;
            let dim = app.mute;
            list = list.child(
                row()
                    .key(format!("app-{id}"))
                    .w_full()
                    .h(28.0)
                    .gap(10.0)
                    .center_y()
                    .child(
                        el().key("dot")
                            .size(6.0, 6.0)
                            .radius(3.0)
                            .fill(if dim { t.faint } else { t.ok })
                            .a11y_hidden(),
                    )
                    .child(
                        text(app.name.clone())
                            .key("name")
                            .font(ts(12.5, 500.0))
                            .color(if dim { t.muted } else { t.text })
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(app_slider(id, &app.name, app.volume, dim, p))
                    .child(
                        text(format!("{pct}%"))
                            .key("pct")
                            .font(ts(11.0, 500.0).mono())
                            .color(t.muted)
                            .w(34.0)
                            .align(Align::End)
                            .a11y_hidden(),
                    )
                    .child(
                        el().key(format!("app-mute-{id}"))
                            .role("button")
                            .label(if dim { "Unmute app" } else { "Mute app" })
                            .focusable(true)
                            .h(24.0)
                            .px(8.0)
                            .radius(rr(7.0))
                            .center()
                            .fill(if dim { p.accent_soft } else { Color::TRANSPARENT })
                            .hover(if dim { p.accent_soft } else { t.hover })
                            .press(t.press)
                            .motion(motion::SNAPPY)
                            .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.toggle_app_mute(id, tx))
                            .child(
                                text(if dim { "Unmute" } else { "Mute" })
                                    .font(ts(11.0, 550.0))
                                    .color(if dim { t.accent_text } else { t.muted })
                                    .a11y_hidden(),
                            ),
                    ),
            );
        }
        list
    };

    col()
        .key("apps-card")
        .w_full()
        .h(if is_mini_window() { 58.0 } else { APPS_H })
        .fill(t.panel)
        .radius(rr(14.0))
        .border(p.hair, t.border)
        .padding(if is_mini_window() { 7.0 } else { 10.0 })
        .gap(if is_mini_window() { 3.0 } else { 6.0 })
        .child(header)
        .child(body)
}

fn app_slider(id: u32, name: &str, volume: f32, muted: bool, p: Paint) -> El {
    let t = p.c;
    let w = APP_SLIDER_W;
    let h = 18.0;
    let k = APP_KNOB;
    let bar = 3.0;
    let v = volume.clamp(0.0, 1.0);
    let travel = (w - k).max(1.0);
    let knob_x = v * travel;
    let fill_w = k / 2.0 + v * travel;
    let accent = if muted { t.faint } else { t.accent };
    let label = format!("{name} volume");
    let pct = (v * 100.0).round() as i32;
    el().key(format!("app-vol-{id}"))
        .role("slider")
        .label(label)
        .range_value(v as f64, 0.0, 1.0)
        .range_step(0.01)
        .a11y_value(format!("{pct}%"))
        .size(w, h)
        .radius(rr(6.0))
        .on_drag(move |s: &mut Refect, d: &mut Drag, tx: &mut Tx| {
            let travel = (d.w - k).max(1.0);
            let to_v = move |x: f32| ((x - k / 2.0) / travel).clamp(0.0, 1.0);
            match d.phase {
                Phase::Down => {
                    d.data = v;
                    let knob = k / 2.0 + v * travel;
                    if (d.x - knob).abs() > k / 2.0 + 2.0 {
                        s.set_app_volume(id, to_v(d.x), tx);
                    }
                }
                Phase::Move => {
                    let knob = k / 2.0 + d.data * travel;
                    let grab = if (d.start_x - knob).abs() <= k / 2.0 + 2.0 {
                        d.start_x - knob
                    } else {
                        0.0
                    };
                    s.set_app_volume(id, to_v(d.x - grab), tx);
                }
                Phase::Up => {
                    if d.cancelled() {
                        s.set_app_volume(id, d.data, tx);
                    }
                }
            }
        })
        .on_step(move |s: &mut Refect, steps: i32, tx: &mut Tx| {
            let cur = s.apps.iter().find(|a| a.id == id).map(|a| a.volume).unwrap_or(0.0);
            s.set_app_volume(id, (cur + steps as f32 * 0.02).clamp(0.0, 1.0), tx);
        })
        .child(
            el().key("track")
                .size(w, bar)
                .absolute(0.0, (h - bar) / 2.0)
                .radius(bar / 2.0)
                .fill(t.track)
                .a11y_hidden(),
        )
        .child(
            el().key("fill")
                .size(fill_w, bar)
                .absolute(0.0, (h - bar) / 2.0)
                .radius(bar / 2.0)
                .fill(accent)
                .a11y_hidden(),
        )
        .child(
            el().key("knob")
                .size(k, k)
                .absolute(knob_x, (h - k) / 2.0)
                .radius(k / 2.0)
                .fill(t.knob)
                .shadow(1.0, 2.0, t.knob_shadow)
                .shadow(0.0, 0.5, t.edge)
                .a11y_hidden(),
        )
}

// --- Band inspector ----------------------------------------------------------------------------

fn inspector_card(s: &Refect, cx: &mut Cx<Refect>, p: Paint) -> El {
    let t = p.c;
    let last = s.preset.bands.len().saturating_sub(1);
    let i = s.selected.min(last);
    let b = &s.preset.bands[i];
    let on = b.kind != BandKind::Off;

    let mut chips = row()
        .key("kind-chips")
        .role("radiogroup")
        .label("Filter type")
        .gap(3.0)
        .center_y()
        .min_w(0.0);
    for kind in BandKind::ALL {
        let active = b.kind == kind;
        let label = kind_label(kind);
        chips = chips.child(
            el().key(format!("chip-{}", kind_key(kind)))
                .role("radio")
                .label(label)
                .checked(active)
                .focusable(true)
                .h(22.0)
                .px(6.5)
                .radius(rr(7.0))
                .center()
                .fill(if active { p.accent_soft } else { Color::TRANSPARENT })
                .hover(if active { p.accent_soft } else { t.hover })
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx| s.edit_band(i, tx, |b| b.kind = kind))
                .child(
                    text(label)
                        .font(ts(11.5, 500.0))
                        .color(if active { t.accent_text } else { t.muted })
                        .a11y_hidden(),
                ),
        );
    }
    let row1 = row()
        .key("insp-row1")
        .w_full()
        .h(24.0)
        .gap(8.0)
        .center_y()
        .child(
            text(format!("Band {}", i + 1))
                .key("band-title")
                .font(ts(12.5, 600.0))
                .color(t.text),
        )
        .child(el().key("insp-spring").grow(1.0))
        .child(
            text("On")
                .key("on-label")
                .font(ts(11.5, 500.0))
                .color(t.muted),
        )
        .child(switch("band-on", "Band enabled", on, p, move |s, tx| {
            s.set_on(i, !on, tx)
        }));
    // Filter chips sit on their own full-width line so the On switch never clips at the
    // minimum window width.
    let chips_row = row()
        .key("insp-chips")
        .w_full()
        .h(22.0)
        .gap(8.0)
        .center_y()
        .child(chips);

    let slider_w = cx
        .layout_size("insp-slider-freq")
        .map_or(120.0, |[w, _]| w);
    let slider_w = slider_w.max(48.0);
    let accent = if on { t.accent } else { t.faint };

    let row2 = row()
        .key("insp-row2")
        .w_full()
        .h(SLIDER_H)
        .gap(14.0)
        .center_y()
        .opacity(if on { 1.0 } else { 0.5 })
        .child(hslider(
            Slider {
                name: "freq",
                label: "Freq",
                a11y: "Band frequency",
                value_text: fmt_freq(b.freq),
                v: freq_to_norm(b.freq),
                width: slider_w,
                range: (FREQ_RANGE.0 as f64, FREQ_RANGE.1 as f64),
                step: 0.005,
                accent,
            },
            p,
            move |s, v, tx| {
                let f = round_freq(norm_to_freq(v));
                s.edit_band(i, tx, |b| b.freq = f);
            },
            move |s, steps, tx| {
                let v = (freq_to_norm(s.preset.bands[i].freq) + steps as f32 * 0.005).clamp(0.0, 1.0);
                let f = round_freq(norm_to_freq(v));
                s.edit_band(i, tx, |b| b.freq = f);
            },
        ))
        .child(hslider(
            Slider {
                name: "gain",
                label: "Gain",
                a11y: "Band gain",
                value_text: fmt_db(b.gain),
                v: db_to_norm(b.gain, GAIN_RANGE),
                width: slider_w,
                range: (GAIN_RANGE.0 as f64, GAIN_RANGE.1 as f64),
                step: 0.5,
                accent,
            },
            p,
            move |s, v, tx| {
                let g = round1(norm_to_db(v, GAIN_RANGE));
                s.edit_band(i, tx, |b| b.gain = g);
            },
            move |s, steps, tx| {
                let cur = s.preset.bands[i].gain;
                s.edit_band(i, tx, |b| {
                    b.gain = round1((cur + steps as f32 * 0.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1));
                });
            },
        ))
        .child(hslider(
            Slider {
                name: "q",
                label: "Q",
                a11y: "Band Q",
                value_text: format!("{:.2}", b.q),
                v: q_to_norm(b.q),
                width: slider_w,
                range: (Q_RANGE.0 as f64, Q_RANGE.1 as f64),
                step: 0.02,
                accent,
            },
            p,
            move |s, v, tx| {
                let q = (norm_to_q(v) * 100.0).round() / 100.0;
                s.edit_band(i, tx, |b| b.q = q);
            },
            move |s, steps, tx| {
                let v = (q_to_norm(s.preset.bands[i].q) + steps as f32 * 0.02).clamp(0.0, 1.0);
                let q = (norm_to_q(v) * 100.0).round() / 100.0;
                s.edit_band(i, tx, |b| b.q = q);
            },
        ));

    col()
        .key("inspector")
        .w_full()
        .h(102.0)
        .fill(t.panel)
        .radius(rr(14.0))
        .border(p.hair, t.border)
        .padding(10.0)
        .gap(7.0)
        .justify_center()
        .child(row1)
        .child(chips_row)
        .child(row2)
}

/// Switch knob corner radius: fully round under the Round corner style, otherwise scaled with it.
pub(crate) fn knob_radius(k: f32, style: CornerStyle) -> f32 {
    match style {
        CornerStyle::Round => k / 2.0,
        _ => 4.0 * style.factor(),
    }
}

fn switch(
    key: &str,
    label: &str,
    on: bool,
    p: Paint,
    flip: impl Fn(&mut Refect, &mut Tx) + 'static,
) -> El {
    let t = p.c;
    let (w, h, k) = (34.0, 20.0, 14.0);
    let inset = (h - k) / 2.0;
    el().key(key)
        .role("switch")
        .label(label)
        .checked(on)
        .focusable(true)
        .size(w, h)
        .radius(rr(6.0))
        .fill(if on { t.switch_on } else { t.track })
        .motion(motion::SNAPPY)
        .on_press_tx(flip)
        .child(
            el().key("knob")
                .size(k, k)
                .absolute(if on { w - k - inset } else { inset }, inset)
                .radius(knob_radius(k, LOOK.with(|c| c.get().2)))
                .fill(if on { t.on_knob } else { t.knob })
                .shadow(0.0, 1.5, t.knob_shadow)
                .shadow(0.0, 0.5, t.edge)
                .a11y_hidden(),
        )
}

struct Slider<'a> {
    name: &'a str,
    label: &'a str,
    a11y: &'a str,
    value_text: String,
    v: f32,
    width: f32,
    range: (f64, f64),
    step: f64,
    accent: Color,
}

fn hslider<D, S2>(sp: Slider<'_>, p: Paint, on_v: D, on_step: S2) -> El
where
    D: Fn(&mut Refect, f32, &mut Tx) + 'static,
    S2: Fn(&mut Refect, i32, &mut Tx) + 'static,
{
    let t = p.c;
    let k = SLIDER_KNOB;
    let bar = 3.0;
    let h = SLIDER_H;
    let w = sp.width.max(k + 8.0);
    let travel = (w - k).max(1.0);
    let knob_x = sp.v * travel;
    let fill_w = k / 2.0 + sp.v * travel;
    let v = sp.v;
    let accent = sp.accent;

    let on_drag = move |s: &mut Refect, d: &mut Drag, tx: &mut Tx| {
        let travel = (d.w - k).max(1.0);
        let to_v = move |x: f32| ((x - k / 2.0) / travel).clamp(0.0, 1.0);
        match d.phase {
            Phase::Down => {
                d.data = v;
                let knob = k / 2.0 + v * travel;
                if (d.x - knob).abs() > k / 2.0 + 2.0 {
                    on_v(s, to_v(d.x), tx);
                }
                tx.instant();
            }
            Phase::Move => {
                let knob = k / 2.0 + d.data * travel;
                let grab = if (d.start_x - knob).abs() <= k / 2.0 + 2.0 {
                    d.start_x - knob
                } else {
                    0.0
                };
                on_v(s, to_v(d.x - grab), tx);
                tx.instant();
            }
            Phase::Up => {
                if d.cancelled() {
                    on_v(s, d.data, tx);
                }
            }
        }
    };

    let slider = el()
        .key(format!("insp-slider-{}", sp.name))
        .role("slider")
        .label(sp.a11y)
        .range_value(sp.v as f64, sp.range.0, sp.range.1)
        .range_step(sp.step)
        .a11y_value(sp.value_text.clone())
        .grow(1.0)
        .min_w(48.0)
        .h(h)
        .radius(6.0)
        .on_drag(on_drag)
        .on_step(on_step)
        .child(
            el().key("track")
                .size(w, bar)
                .absolute(0.0, (h - bar) / 2.0)
                .radius(bar / 2.0)
                .fill(t.track)
                .a11y_hidden(),
        )
        .child(
            el().key("fill")
                .size(fill_w, bar)
                .absolute(0.0, (h - bar) / 2.0)
                .radius(bar / 2.0)
                .fill(accent)
                .a11y_hidden(),
        )
        .child(
            el().key("knob")
                .size(k, k)
                .absolute(knob_x, (h - k) / 2.0)
                .radius(k / 2.0)
                .fill(t.knob)
                .shadow(1.0, 2.0, t.knob_shadow)
                .shadow(0.0, 0.5, t.edge)
                .a11y_hidden(),
        );

    row()
        .key(format!("insp-{}", sp.name))
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(
            text(sp.label)
                .font(ts(11.5, 500.0))
                .color(t.muted)
                .w(32.0),
        )
        .child(slider)
        .child(
            text(sp.value_text.clone())
                .key("value")
                .font(ts(11.0, 500.0).mono())
                .color(t.text)
                .w(64.0)
                .align(Align::End)
                .max_lines(1)
                .a11y_hidden(),
        )
}

// --- Band overview -----------------------------------------------------------------------------

fn bands_view(s: &Refect, cx: &mut Cx<Refect>, p: Paint) -> El {
    let t = p.c;
    let head = row()
        .key("bands-head")
        .w_full()
        .h(30.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .child(head_cell("head-band", "Band", 40.0, Align::Start, t.faint))
        .child(head_cell("head-filter", "Filter", 116.0, Align::Start, t.faint))
        .child(el().key("head-spring").grow(1.0))
        .child(head_cell("head-freq", "Frequency", 92.0, Align::End, t.faint))
        .child(head_cell("head-gain", "Gain", 78.0, Align::End, t.faint))
        .child(head_cell("head-q", "Q", 46.0, Align::End, t.faint));
    let mut list = col().key("bands-list").w_full().gap(2.0);
    for (i, b) in s.preset.bands.iter().enumerate() {
        let sel = i == s.selected;
        let off = b.kind == BandKind::Off;
        let tone = if off {
            t.faint
        } else if sel {
            t.text
        } else {
            t.muted
        };
        list = list.child(
            row()
                .key(format!("band-row-{i}"))
                .role("button")
                .label(format!(
                    "Band {}, {}, {}, {}, Q {:.2}",
                    i + 1,
                    kind_label(b.kind),
                    fmt_freq(b.freq),
                    fmt_db(b.gain),
                    b.q
                ))
                .focusable(true)
                .w_full()
                .h(34.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(rr(8.0))
                .fill(Color::TRANSPARENT)
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx| s.open_band(i, tx))
                .child(
                    text(format!("{}", i + 1))
                        .key("num")
                        .font(ts(11.5, 550.0).mono())
                        .color(if sel { t.accent_text } else { t.faint })
                        .w(40.0),
                )
                .child(
                    text(kind_label(b.kind))
                        .key("kind")
                        .font(ts(12.0, if sel { 550.0 } else { 450.0 }))
                        .color(tone)
                        .w(116.0)
                        .truncate(),
                )
                .child(el().key("spring").grow(1.0))
                .child(
                    text(fmt_freq(b.freq))
                        .key("freq")
                        .font(ts(11.5, 500.0).mono())
                        .color(tone)
                        .w(92.0)
                        .align(Align::End),
                )
                .child(
                    text(fmt_db(b.gain))
                        .key("gain")
                        .font(ts(11.5, 500.0).mono())
                        .color(tone)
                        .w(78.0)
                        .align(Align::End),
                )
                .child(
                    text(format!("{:.2}", b.q))
                        .key("q")
                        .font(ts(11.5, 500.0).mono())
                        .color(tone)
                        .w(46.0)
                        .align(Align::End),
                ),
        );
    }
    let panel = col()
        .key("bands-panel")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.panel)
        .radius(rr(14.0))
        .border(p.hair, t.border)
        .padding(8.0)
        .child(head)
        .child(el().key("bands-hair").w_full().h(p.hair).fill(t.border_soft).a11y_hidden())
        .child(list)
        .child(el().key("bands-spring").grow(1.0))
        .child(
            text("Select a band to edit its filter type, frequency, gain and Q above.")
                .key("bands-hint")
                .font(ts(11.5, 450.0))
                .color(t.faint)
                .px(10.0)
                .pb(4.0),
        );
    col()
        .key("bands-workspace")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(inspector_card(s, cx, p))
        .child(panel)
}

fn head_cell(key: &str, label: &str, w: f32, align: Align, color: Color) -> El {
    text(label)
        .key(key)
        .font(ts(10.5, 600.0))
        .color(color)
        .w(w)
        .align(align)
}

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

fn settings_pane(s: &Refect, p: Paint) -> El {
    // A column so items_center() centres the capped content column in the window.
    col()
        .key("settings-pane")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(page_bg(p.dark, &p.c).alpha(0.74))
        .items_center()
        .motion(motion::SNAP)
        .transition(Transition::opacity().springs(motion::pair::SNAP))
        .child(
            col()
                .key("settings-inner")
                .w_full()
                .max_w(920.0)
                .h_full()
                .px(sc(28.0))
                .pt(sc(24.0))
                .pb(sc(18.0))
                .motion(motion::INSTANT)
                .child(settings_header(p))
                .child(settings_body(s, p)),
        )
}

fn settings_header(p: Paint) -> El {
    let t = p.c;
    row()
        .key("settings-head")
        .w_full()
        .gap(28.0)
        .child(
            col()
                .key("settings-head-left")
                .w(232.0)
                .shrink()
                .items_start()
                .child(
                    row()
                        .key("settings-back")
                        .role("button")
                        .label("Back to app")
                        .focusable(true)
                        .h(26.0)
                        .px(8.0)
                        .gap(6.0)
                        .radius(rr(8.0))
                        .center_y()
                        .hover(t.hover)
                        .press(t.press)
                        .motion(motion::SNAPPY)
                        .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.close_settings(tx))
                        .child(ico(&ic::OUTLINE_ARROW_LEFT, 14.0).key("back-icon").color(t.muted).a11y_hidden())
                        .child(
                            text("Back to app")
                                .font(ts(12.5, 450.0))
                                .color(t.muted)
                                .a11y_hidden(),
                        ),
                ),
        )
        .child(
            col()
                .key("settings-head-main")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Preferences")
                        .key("settings-title")
                        .font(ts(19.0, 600.0).tracking(-0.2))
                        .color(t.text),
                )
                .child(
                    text("Audio, equalizer display, and preset behavior.")
                        .key("settings-sub")
                        .font(ts(12.0, 450.0))
                        .color(t.muted),
                ),
        )
}

fn settings_body(s: &Refect, p: Paint) -> El {
    let t = p.c;
    row()
        .key("settings-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(28.0)
        .child(settings_nav(s, p))
        .child(
            col()
                .key("settings-main")
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .gap(10.0)
                .pt(16.0)
                .child(
                    text(settings_tab_label(s.settings_tab))
                        .key(format!("settings-section-{}", settings_tab_key(s.settings_tab)))
                        .font(ts(13.5, 600.0))
                        .color(t.text)
                        .px(4.0)
                        .motion(motion::SNAP)
                        .transition(Transition::opacity().springs(motion::pair::SNAP)),
                )
                .child(settings_rows_panel(s, p)),
        )
}

fn settings_nav(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let mut nav = col()
        .key("settings-nav")
        .role("tablist")
        .label("Settings sections")
        .w(232.0)
        .shrink()
        .gap(2.0)
        .pt(36.0);
    for tab in SettingsTab::ALL {
        let active = s.settings_tab == tab;
        let ink = if active { t.text } else { t.muted };
        let glyph = match tab {
            SettingsTab::Audio => &ic::OUTLINE_AUDIO,
            SettingsTab::Appearance => &ic::APPEARANCE,
            SettingsTab::Equalizer => &ic::SLIDERS,
            SettingsTab::Presets => &ic::BULLET_LIST,
            SettingsTab::About => &ic::INFO,
        };
        let icon = ico(glyph, ICON).key("icon").color(ink).a11y_hidden();
        let label = settings_tab_label(tab);
        nav = nav.child(
            row()
                .key(format!("settings-tab-{}", settings_tab_key(tab)))
                .role("tab")
                .label(label)
                .checked(active)
                .focusable(true)
                .w_full()
                .h(36.0)
                .px(10.0)
                .gap(10.0)
                .radius(rr(9.0))
                .center_y()
                .fill(Color::TRANSPARENT)
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.set_settings_tab(tab, tx))
                .child(icon)
                .child(
                    text(label)
                        .font(ts(13.0, if active { 550.0 } else { 450.0 }))
                        .color(if active { t.text } else { t.muted })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                ),
        );
    }
    nav
}

fn settings_tab_label(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Audio => "Audio",
        SettingsTab::Appearance => "Appearance",
        SettingsTab::Equalizer => "Equalizer",
        SettingsTab::Presets => "Presets",
        SettingsTab::About => "About",
    }
}

fn settings_tab_key(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Audio => "audio",
        SettingsTab::Appearance => "appearance",
        SettingsTab::Equalizer => "equalizer",
        SettingsTab::Presets => "presets",
        SettingsTab::About => "about",
    }
}

fn settings_rows_panel(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let rows = match s.settings_tab {
        SettingsTab::Audio => audio_rows(s, p),
        SettingsTab::Appearance => appearance_rows(s, p),
        SettingsTab::Equalizer => equalizer_rows(s, p),
        SettingsTab::Presets => preset_rows(s, p),
        SettingsTab::About => about_rows(s, p),
    };
    let mut list = col()
        .key(format!("settings-card-{}", settings_tab_key(s.settings_tab)))
        .w_full()
        .fill(t.panel)
        .radius(rr(14.0))
        .border(p.hair, t.border)
        .motion(motion::SNAP)
        .transition(Transition::opacity().springs(motion::pair::SNAP));
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            list = list.child(
                row()
                    .key(format!("settings-sep-{i}"))
                    .w_full()
                    .px(16.0)
                    .child(el().key("line").w_full().h(p.hair).fill(t.border_soft).a11y_hidden()),
            );
        }
        list = list.child(r);
    }
    // The settings card can grow taller than a minimum-height window, so it scrolls
    // inside the bounded settings column.
    col()
        .key("settings-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_edge_fade(12.0)
        .child(list)
}

fn setting_row(key: &str, title: &str, desc: &str, control: El, p: Paint) -> El {
    let t = p.c;
    row()
        .key(format!("setting-row-{key}"))
        .w_full()
        .min_h(58.0)
        .px(16.0)
        .py(11.0)
        .gap(16.0)
        .center_y()
        .child(
            col()
                .key("text")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title)
                        .key("title")
                        .font(ts(13.0, 550.0))
                        .color(t.text)
                        .w_full()
                        .truncate(),
                )
                .child(
                    text(desc)
                        .key("desc")
                        .font(ts(11.5, 450.0))
                        .color(t.muted)
                        .w_full()
                        .wrap(),
                ),
        )
        .child(el().key("ctrl").shrink().child(control))
}

fn setting_value(key: &str, value: &str, color: Color) -> El {
    text(value.to_string())
        .key(key)
        .font(ts(12.5, 500.0))
        .color(color)
        .max_w(240.0)
        .truncate()
        .a11y_hidden()
}

fn setting_status(key: &str, label: &str, dot: Color, p: Paint) -> El {
    let t = p.c;
    row()
        .key(key)
        .gap(7.0)
        .center_y()
        .a11y_hidden()
        .child(el().key("dot").size(6.0, 6.0).radius(3.0).fill(dot))
        .child(text(label.to_string()).font(ts(12.5, 500.0)).color(t.text))
}

fn setting_button(
    key: impl Into<String>,
    label: &str,
    p: Paint,
    on_press: impl Fn(&mut Refect, &mut Tx) + 'static,
) -> El {
    let t = p.c;
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.0)
        .px(11.0)
        .radius(rr(8.0))
        .center()
        .fill(p.accent_soft)
        .hover(t.accent.alpha(0.24))
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.96)
        .on_press_tx(on_press)
        .child(
            text(label.to_string())
                .font(ts(12.0, 550.0))
                .color(t.accent_text)
                .a11y_hidden(),
        )
}

fn ghost_button(
    key: impl Into<String>,
    label: &str,
    p: Paint,
    on_press: impl Fn(&mut Refect, &mut Tx) + 'static,
) -> El {
    let t = p.c;
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.0)
        .px(11.0)
        .radius(rr(8.0))
        .center()
        .fill(Color::TRANSPARENT)
        .border(p.hair, t.border)
        .hover(t.hover)
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.96)
        .on_press_tx(on_press)
        .child(
            text(label.to_string())
                .font(ts(12.0, 500.0))
                .color(t.text)
                .a11y_hidden(),
        )
}

fn audio_rows(s: &Refect, p: Paint) -> Vec<El> {
    let t = p.c;
    let (state_label, state_dot) = match s.state {
        STATE_RUNNING => ("Running", t.ok),
        STATE_STARTING => ("Starting", t.warn),
        STATE_ERROR => ("Error", t.err),
        _ => ("Off", t.faint),
    };
    let device = output_label_of(s, &s.output);
    let device_control = row()
        .key("setting-device-control")
        .gap(8.0)
        .center_y()
        .child(setting_value("setting-device", &device, t.text))
        .child(setting_button("setting-output-choose", "Switch", p, |s, tx| {
            if s.view == Workspace::Settings {
                s.view = Workspace::Eq;
            }
            s.show_outputs = true;
            tx.instant();
        }));
    vec![
        setting_row(
            "engine",
            "Audio engine",
            "PipeWire routes your default output through Refect while the app runs.",
            setting_status("setting-engine-status", state_label, state_dot, p),
            p,
        ),
        setting_row(
            "device",
            "Output device",
            "Equalized audio plays into the built-in speakers, HDMI, USB or Bluetooth output you pick. Cycle quickly with the arrow button beside the output switcher.",
            device_control,
            p,
        ),
        setting_row(
            "auto-output",
            "Automatic output switching",
            "Follow the system default output automatically when it changes or hardware is plugged in.",
            switch("setting-auto-output", "Automatic output switching", s.auto_output, p, |s, tx| {
                s.toggle_auto_output(tx)
            }),
            p,
        ),
        setting_row(
            "bypass",
            "Bypass equalizer",
            "Pass audio through unchanged without losing your edits.",
            switch("setting-bypass", "Bypass equalizer", s.bypass, p, |s, tx| {
                s.toggle_bypass();
                tx.instant();
            }),
            p,
        ),
    ]
}

fn appearance_rows(s: &Refect, p: Paint) -> Vec<El> {
    let mut rows = vec![setting_row(
        "theme",
        "Color scheme",
        "Follow the desktop's light or dark preference, lock light or dark, or follow the theme selected in Omarchy.",
        theme_control(s, p),
        p,
    )];
    if s.theme_mode != ThemeMode::Omarchy {
        let desc = format!(
            "Choose one of {} extra color themes with its own light and dark palette, or keep Default to use your accent color.",
            crate::theme_data::THEMES.len()
        );
        rows.push(setting_row(
            "theme-pack",
            "Theme",
            &desc,
            theme_picker_control(s, p),
            p,
        ));
    }
    rows.extend([
        setting_row(
            "accent",
            "Accent color",
            "Tint switches, selected filters and highlights across the window.",
            accent_control(s, p),
            p,
        ),
        setting_row(
            "font",
            "Interface font",
            "Typeface for labels, preset names and controls. Numeric readouts stay mono.",
            font_control(s, p),
            p,
        ),
        setting_row(
            "text-size",
            "Text size",
            "Scale the interface text up or down without changing the layout.",
            text_size_control(s, p),
            p,
        ),
        setting_row(
            "corner",
            "Corner radius",
            "Soften or sharpen cards, buttons, fields and switches. Switch knobs turn fully round with Round.",
            corner_control(s, p),
            p,
        ),
        setting_row(
            "sidebar-animation",
            "Animated sidebar",
            "Glide the preset sidebar open and closed instead of snapping it between widths.",
            switch("setting-sidebar-animation", "Animated sidebar", s.sidebar_animation, p, |s, tx| {
                s.set_sidebar_animation(!s.sidebar_animation, tx)
            }),
            p,
        ),
    ]);
    if s.theme_mode == ThemeMode::Omarchy {
        rows.push(omarchy_row(s, p));
    }
    rows.push(setting_row(
        "reset-look",
        "Reset appearance",
        "Return theme, accent, font, text size, corners and graph display to their defaults.",
        ghost_button("setting-reset-look", "Reset", p, |s, tx| s.reset_look(tx)),
        p,
    ));
    rows
}

fn theme_control(s: &Refect, p: Paint) -> El {
    let options: Vec<(&'static str, &'static str, bool)> = ThemeMode::ALL
        .into_iter()
        .map(|m| (m.key(), m.label(), s.theme_mode == m))
        .collect();
    segmented("setting-theme", "Theme", &options, p, |s, i, tx| s.set_theme_mode(ThemeMode::ALL[i], tx))
}

/// Width, height and five colour bands of a theme preview strip: page, card, raised
/// surface and two syntax accents, matching the compact theme pickers of code editors.
fn theme_strip_colors(pack: Option<&crate::theme_data::ThemePack>, dark: bool, p: Paint) -> [Color; 5] {
    match pack {
        None => [p.c.bg, p.c.panel, p.c.panel_hi, p.c.accent, p.c.ok],
        Some(pack) => {
            let pal = extra_palette(pack, dark);
            let src = if dark { &pack.dark } else { &pack.light };
            let t1 = if src.tint1.is_empty() { pal.accent } else { hex_color(src.tint1) };
            let t2 = if src.tint2.is_empty() { pal.ok } else { hex_color(src.tint2) };
            [pal.bg, pal.panel, pal.panel_hi, t1, t2]
        }
    }
}

fn theme_strip(key: &str, colors: [Color; 5]) -> El {
    let widths = [7.0, 21.0, 4.0, 2.0, 2.0];
    let mut strip = row()
        .key(key)
        .size(36.0, 11.0)
        .radius(rr(3.0))
        .clip_rounded(rr(3.0))
        .a11y_hidden();
    for (i, (w, color)) in widths.into_iter().zip(colors).enumerate() {
        strip = strip
            .child(el().key(format!("{key}-{i}")).w(w).h_full().fill(color).a11y_hidden());
    }
    strip
}

fn theme_picker_name(s: &Refect) -> String {
    if s.theme_pack.is_empty() {
        "Default".to_string()
    } else {
        crate::theme_data::find(&s.theme_pack).name.to_string()
    }
}

/// Compact theme dropdown trigger: preview strip, theme name and a chevron that turns
/// while the searchable theme list is open.
fn theme_picker_control(s: &Refect, p: Paint) -> El {
    let t = p.c;
    let pack = if s.theme_pack.is_empty() {
        None
    } else {
        Some(crate::theme_data::find(&s.theme_pack))
    };
    let colors = theme_strip_colors(pack, p.dark, p);
    let name = theme_picker_name(s);
    let open = s.show_theme_menu;
    row()
        .key("setting-theme-picker")
        .role("button")
        .label(format!("Theme: {name}. Open theme picker"))
        .focusable(true)
        .h(32.0)
        .pl(8.0)
        .pr(7.0)
        .gap(8.0)
        .radius(rr(8.0))
        .center_y()
        .fill(if open { t.panel_hi } else { t.track })
        .border(p.hair, if open { t.accent } else { t.border })
        .hover(t.hover)
        .press(t.press)
        .motion(motion::SNAPPY)
        .press_scale(0.97)
        .on_press_tx(|s: &mut Refect, tx: &mut Tx| s.toggle_theme_menu(tx))
        .child(theme_strip("theme-strip-current", colors))
        .child(
            text(name)
                .key("label")
                .font(ts(12.0, 500.0))
                .color(t.text)
                .max_w(128.0)
                .truncate()
                .a11y_hidden(),
        )
        .child(
            ico(&ic::CHEVRON_DOWN, 11.0)
                .key("chev")
                .color(if open { t.text } else { t.muted })
                .rotate(if open { std::f32::consts::PI } else { 0.0 })
                .a11y_hidden(),
        )
}

/// Floating theme picker opened from the Theme row: a search box above a scrollable
/// list of themes, each shown with a colour preview strip. Anchored to the trigger at
/// the window root so it overlays the settings rows below without clipping.
fn theme_menu(s: &Refect, p: Paint) -> El {
    use crate::theme_data::ThemePack;
    let t = p.c;
    let q = s.theme_query.text.trim().to_lowercase();
    let active_id = if s.theme_pack.is_empty() {
        ""
    } else {
        crate::theme_data::find(&s.theme_pack).id
    };
    let mut options: Vec<Option<&'static ThemePack>> = Vec::new();
    if q.is_empty() || "default".contains(&q) {
        options.push(None);
    }
    for pack in crate::theme_data::THEMES {
        if q.is_empty() || pack.name.to_lowercase().contains(&q) || pack.id.contains(&q) {
            options.push(Some(pack));
        }
    }
    let mut list = col()
        .key("theme-option-list")
        .w_full()
        .shrink()
        .min_h(0.0)
        .max_h(288.0)
        .gap(1.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_edge_fade(8.0);
    let mut shown = 0usize;
    for opt in options {
        shown += 1;
        let (id, name, colors, on) = match opt {
            None => (
                "default".to_string(),
                "Default".to_string(),
                theme_strip_colors(None, p.dark, p),
                active_id.is_empty(),
            ),
            Some(pack) => (
                pack.id.to_string(),
                pack.name.to_string(),
                theme_strip_colors(Some(pack), p.dark, p),
                pack.id == active_id,
            ),
        };
        let press_id = id.clone();
        list = list.child(
            row()
                .key(format!("theme-option-{id}"))
                .role("radio")
                .label(format!("{name} theme"))
                .checked(on)
                .focusable(true)
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(9.0)
                .radius(rr(7.0))
                .center_y()
                .fill(if on { t.panel_hi } else { Color::TRANSPARENT })
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .press_scale(0.985)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.set_theme_pack(&press_id, tx))
                .child(theme_strip(&format!("theme-strip-{id}"), colors))
                .child(
                    text(name)
                        .key("label")
                        .font(ts(12.5, if on { 550.0 } else { 450.0 }))
                        .color(if on { t.text } else { t.muted })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                )
                .child(
                    ico(&ic::CHECK, 12.0)
                        .key("check")
                        .color(if on { t.accent } else { Color::TRANSPARENT })
                        .a11y_hidden(),
                ),
        );
    }
    if shown == 0 {
        list = list.child(
            row()
                .key("theme-no-matches")
                .w_full()
                .h(46.0)
                .px(8.0)
                .center_y()
                .child(
                    text(format!("No themes match \"{}\"", s.theme_query.text.trim()))
                        .font(ts(12.0, 450.0))
                        .color(t.muted)
                        .truncate()
                        .a11y_hidden(),
                ),
        );
    }
    let search = row()
        .key("theme-search-box")
        .role("textbox")
        .label("Search themes")
        .w_full()
        .h(32.0)
        .px(9.0)
        .gap(7.0)
        .radius(rr(8.0))
        .fill(t.track)
        .border(p.hair, if s.theme_query.focused { p.accent_line } else { t.border_soft })
        .center_y()
        .child(
            ico(&ic::MAGNIFYING_GLASS, 14.0)
                .key("theme-search-icon")
                .color(if s.theme_query.focused { t.accent } else { t.faint })
                .a11y_hidden(),
        )
        .child(
            text_input(&s.theme_query, ts(12.5, 400.0))
                .key("theme-search")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(t.text)
                .placeholder(placeholder("Search themes"), t.muted)
                .caret(caret_color(s, &p), t.accent.alpha(0.28))
                .on_edit(|s: &mut Refect| &mut s.theme_query),
        );
    let menu_fill = t.rail.mix(t.panel, 0.72);
    col()
        .key("theme-menu")
        .w(304.0)
        .shrink()
        .min_h(0.0)
        .anchored_fit("setting-theme-picker", rune::Side::Bottom, Align::End, 6.0)
        .fill(menu_fill)
        .radius(rr(12.0))
        .border(p.hair, t.border)
        .box_shadow(Shadow {
            x: 0.0,
            y: 12.0,
            blur: 36.0,
            spread: 0.0,
            color: Color::BLACK.alpha(if p.dark { 0.48 } else { 0.18 }),
            inset: false,
        })
        .padding(6.0)
        .gap(6.0)
        .motion(motion::MORPH)
        .transition(Transition::offset(0.0, -5.0).combined(Transition::opacity()))
        .child(search)
        .child(list)
}

fn font_control(s: &Refect, p: Paint) -> El {
    let options: Vec<(&'static str, &'static str, bool)> = UiFont::ALL
        .into_iter()
        .map(|f| (f.key(), f.label(), s.font == f))
        .collect();
    segmented("setting-font", "Interface font", &options, p, |s, i, tx| {
        s.change_look(tx, |s| s.font = UiFont::ALL[i])
    })
}

fn text_size_control(s: &Refect, p: Paint) -> El {
    let options: Vec<(&'static str, &'static str, bool)> = TextSize::ALL
        .into_iter()
        .map(|t| (t.key(), t.label(), s.text_size == t))
        .collect();
    segmented("setting-text-size", "Text size", &options, p, |s, i, tx| {
        s.change_look(tx, |s| s.text_size = TextSize::ALL[i])
    })
}

fn corner_control(s: &Refect, p: Paint) -> El {
    let options: Vec<(&'static str, &'static str, bool)> = CornerStyle::ALL
        .into_iter()
        .map(|c| (c.key(), c.label(), s.corner == c))
        .collect();
    segmented("setting-corner", "Corner radius", &options, p, |s, i, tx| {
        s.change_look(tx, |s| s.corner = CornerStyle::ALL[i])
    })
}

fn viz_control(s: &Refect, p: Paint) -> El {
    let options: Vec<(&'static str, &'static str, bool)> = VizStyle::ALL
        .into_iter()
        .map(|v| (v.key(), v.label(), s.viz == v))
        .collect();
    segmented("setting-viz", "Spectrum style", &options, p, |s, i, tx| {
        s.change_look(tx, |s| s.viz = VizStyle::ALL[i])
    })
}

fn accent_control(s: &Refect, p: Paint) -> El {
    let t = p.c;
    if s.theme_mode == ThemeMode::Omarchy {
        let swatch = s.omarchy.as_ref().map(|o| o.accent).unwrap_or(t.accent);
        return row()
            .key("setting-accent")
            .gap(8.0)
            .center_y()
            .a11y_hidden()
            .child(el().key("swatch").size(18.0, 18.0).radius(9.0).fill(swatch))
            .child(text("From Omarchy").font(ts(12.0, 500.0)).color(t.muted));
    }
    if !s.theme_pack.is_empty() {
        let pack = crate::theme_data::find(&s.theme_pack);
        return row()
            .key("setting-accent")
            .gap(8.0)
            .center_y()
            .a11y_hidden()
            .child(el().key("swatch").size(18.0, 18.0).radius(9.0).fill(t.accent))
            .child(
                text(format!("From {}", pack.name))
                    .font(ts(12.0, 500.0))
                    .color(t.muted),
            );
    }
    let mut swatches = row().key("setting-accent").role("radiogroup").label("Accent color").gap(6.0).center_y();
    for accent in Accent::ALL {
        let selected = s.accent == accent;
        swatches = swatches.child(
            el().key(format!("setting-accent-{}", accent.key()))
                .role("radio")
                .label(accent.label())
                .checked(selected)
                .focusable(true)
                .size(26.0, 26.0)
                .radius(13.0)
                .center()
                .border(1.5, if selected { t.text } else { Color::TRANSPARENT })
                .hover(t.hover)
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| s.set_accent(accent, tx))
                .child(
                    el().key("dot")
                        .size(16.0, 16.0)
                        .radius(8.0)
                        .fill(accent.color(p.dark))
                        .a11y_hidden(),
                ),
        );
    }
    swatches
}

fn omarchy_row(s: &Refect, p: Paint) -> El {
    let t = p.c;
    match &s.omarchy {
        Some(o) => setting_row(
            "omarchy",
            "Omarchy theme",
            &format!("Following \"{}\" from Omarchy.", o.pretty()),
            setting_button("setting-omarchy-reload", "Reload", p, |s, tx| {
                s.refresh_omarchy();
                tx.instant();
            }),
            p,
        ),
        None => setting_row(
            "omarchy",
            "Omarchy theme",
            "No Omarchy theme found at ~/.local/state/omarchy/current.",
            setting_status("setting-omarchy-status", "Not found", t.err, p),
            p,
        ),
    }
}

/// A row of mutually exclusive options on a recessed track.
fn segmented(
    key: &str,
    label: &str,
    options: &[(&'static str, &'static str, bool)],
    p: Paint,
    choose: fn(&mut Refect, usize, &mut Tx),
) -> El {
    let t = p.c;
    let mut track = row()
        .key(key)
        .role("radiogroup")
        .label(label)
        .h(28.0)
        .padding(3.0)
        .gap(2.0)
        .radius(rr(8.0))
        .fill(t.track)
        .center_y();
    for (i, &(opt_key, label, on)) in options.iter().enumerate() {
        track = track.child(
            row()
                .key(format!("{key}-{opt_key}"))
                .role("radio")
                .label(label)
                .checked(on)
                .focusable(true)
                .h(22.0)
                .px(9.0)
                .radius(rr(6.0))
                .center()
                .fill(if on { t.panel_hi } else { Color::TRANSPARENT })
                .hover(if on { t.panel_hi } else { t.hover })
                .press(t.press)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut Refect, tx: &mut Tx| choose(s, i, tx))
                .child(
                    text(label)
                        .font(ts(12.0, if on { 550.0 } else { 450.0 }))
                        .color(if on { t.text } else { t.muted })
                        .a11y_hidden(),
                ),
        );
    }
    track
}

fn equalizer_rows(s: &Refect, p: Paint) -> Vec<El> {
    vec![
        setting_row(
            "grid",
            "Response grid",
            "Draw frequency and gain guides behind the response curve.",
            switch("setting-grid", "Response grid", s.show_grid, p, |s, tx| {
                s.change_look(tx, |s| s.show_grid = !s.show_grid)
            }),
            p,
        ),
        setting_row(
            "preamp-line",
            "Preamp line",
            "Mark the preamp level across the response curve.",
            switch("setting-preamp-line", "Preamp line", s.show_preamp, p, |s, tx| {
                s.change_look(tx, |s| s.show_preamp = !s.show_preamp)
            }),
            p,
        ),
        setting_row(
            "curve-fill",
            "Curve fill",
            "Tint the area between the response and the 0 dB line.",
            switch("setting-curve-fill", "Curve fill", s.fill_curve, p, |s, tx| {
                s.change_look(tx, |s| s.fill_curve = !s.fill_curve)
            }),
            p,
        ),
        setting_row(
            "spectrum",
            "Live spectrum",
            "Show the moving output spectrum strip under the response curve.",
            switch("setting-spectrum", "Live spectrum", s.show_spectrum, p, |s, tx| {
                s.change_look(tx, |s| s.show_spectrum = !s.show_spectrum)
            }),
            p,
        ),
        setting_row(
            "viz",
            "Spectrum style",
            "Draw the live spectrum as rising bars, a smooth line or mirrored bars.",
            viz_control(s, p),
            p,
        ),
        setting_row(
            "auto-preamp",
            "Auto preamp",
            "Trim preamp automatically so the loudest point of the response stays at 0 dB and never clips.",
            switch("setting-auto-preamp", "Auto preamp", s.auto_preamp, p, |s, tx| s.toggle_auto_preamp(tx)),
            p,
        ),
    ]
}

fn preset_rows(s: &Refect, p: Paint) -> Vec<El> {
    let t = p.c;
    let installed_count = s.entries.iter().filter(|e| s.is_installed(e)).count();
    let count = format!("{installed_count} installed");
    let output = output_label_of(s, &s.output);
    let opened = s.preset.name.as_str();
    let linked = s.autoload.get(&s.output).cloned();
    // The switch describes the open preset for this output: on means the
    // current output autoloads it. Turning it on replaces any other preset
    // already autoloaded for that output; turning it off clears the pairing.
    let autoload_on = linked
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case(opened));
    let autoload_desc = match linked.as_deref() {
        Some(name) if autoload_on => format!(
            "Autoloads {} when this output becomes the active playback device.",
            name
        ),
        Some(name) => format!(
            "This output autoloads {name}. Turn on to autoload the open preset ({opened}) instead."
        ),
        None => format!(
            "Load the open preset ({opened}) automatically when this output becomes the active playback device."
        ),
    };
    let autoload_control = switch("setting-autoload", "Autoload open preset", autoload_on, p, |s, tx| {
        let on = s
            .autoload
            .get(&s.output)
            .is_some_and(|name| name.eq_ignore_ascii_case(&s.preset.name));
        if on {
            s.unlink_current_output(tx);
        } else {
            s.link_current_output(tx);
        }
    });
    let link_count = s.autoload.len();
    let links_desc = if link_count == 0 {
        "No output has an autoloaded preset yet.".to_string()
    } else {
        let mut pairs: Vec<String> = s
            .autoload
            .iter()
            .take(3)
            .map(|(dev, preset)| format!("{} → {}", output_label_of(s, dev), preset))
            .collect();
        if link_count > 3 {
            pairs.push(format!("+{} more", link_count - 3));
        }
        pairs.join(" · ")
    };
    let links_control = if link_count == 0 {
        setting_value("setting-autoload-none", "None", t.muted)
    } else {
        ghost_button("setting-autoload-clear", "Clear all", p, |s, tx| s.clear_autoload(tx))
    };
    let current_entry = s.current.and_then(|i| s.entries.get(i));
    let current_desc = match current_entry {
        Some(e) => format!("{} · {}{}", e.preset.name, e.group.title(), if s.is_modified() { " · edited" } else { "" }),
        None => "No library preset open; the equalizer is on Flat.".to_string(),
    };
    let current_control = match current_entry.map(|e| e.group) {
        Some(Group::Saved) => row()
            .key("setting-current-control")
            .gap(6.0)
            .center_y()
            .child(setting_button("setting-current-update", "Save changes", p, |s, tx| s.update_saved(tx)))
            .child(ghost_button("setting-current-delete", "Delete", p, |s, tx| s.delete_current(tx))),
        Some(Group::AutoEq) => ghost_button("setting-current-copy", "Duplicate", p, |s, tx| s.duplicate_current(tx)),
        None => setting_value("setting-current-none", "Flat", t.muted),
    };
    vec![
        setting_row(
            "new",
            "Create a preset",
            "Open the New preset tab to shape a response, import a JSON preset file, or save it to My presets.",
            setting_button("setting-new-preset", "New preset", p, |s, tx| s.start_new(tx)),
            p,
        ),
        setting_row(
            "current",
            "Current preset",
            &current_desc,
            current_control,
            p,
        ),
        setting_row(
            "library",
            "Preset library",
            "Install or remove bundled AutoEQ corrections. Removed presets stay in the catalog and are hidden in the app and plugin.",
            setting_button("setting-open-library", "Browse presets", p, |s, tx| s.set_view(Workspace::Catalog, tx)),
            p,
        ),
        setting_row(
            "folders",
            "Reload presets",
            "Scan bundled AutoEQ choices plus JSON files in ~/.config/refect/presets.",
            setting_button("setting-rescan", "Rescan", p, |s, tx| s.rescan(tx)),
            p,
        ),
        setting_row(
            "count",
            "Installed presets",
            "Selections currently listed in the sidebar and plugin: installed AutoEQ and My presets.",
            setting_value("setting-count", &count, t.text),
            p,
        ),
        setting_row(
            "format",
            "Preset format",
            "Plain JSON presets saved in ~/.config/refect/presets; imported exports load as-is.",
            setting_value("setting-preset-format", "JSON", t.text),
            p,
        ),
        setting_row(
            "autoload",
            &format!("Autoload for {output}"),
            &autoload_desc,
            autoload_control,
            p,
        ),
        setting_row(
            "autoload-links",
            "Autoloaded outputs",
            &links_desc,
            links_control,
            p,
        ),
    ]
}

fn about_rows(s: &Refect, p: Paint) -> Vec<El> {
    let t = p.c;
    let update_control = match &s.update_state {
        crate::updates::State::Available(release) => {
            let label = format!("Install {}", release.version);
            setting_button("setting-install-update", &label, p, |s, tx| s.install_available_update(tx))
        }
        crate::updates::State::Checking => setting_status("setting-update-status", "Checking…", t.muted, p),
        crate::updates::State::Installing(_) => setting_status("setting-update-status", "Installing…", t.muted, p),
        crate::updates::State::Installed(_) => setting_status("setting-update-status", "Restart required", t.ok, p),
        crate::updates::State::Idle | crate::updates::State::Current | crate::updates::State::Error(_) => {
            setting_button("setting-check-updates", "Check for updates", p, |s, tx| s.check_for_updates(tx))
        }
    };
    let update_desc = match &s.update_state {
        crate::updates::State::Available(release) if !release.notes.trim().is_empty() => {
            let summary = release.notes.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
            format!("{}. {}", s.update_state.message(), summary)
        }
        _ => s.update_state.message(),
    };
    vec![
        setting_row(
            "version",
            "Refect",
            "A desktop equalizer for shaping system audio.",
            setting_value("setting-version", env!("CARGO_PKG_VERSION"), t.text),
            p,
        ),
        setting_row("updates", "App updates", &update_desc, update_control, p),
        setting_row(
            "format",
            "Audio format",
            "Stereo biquad filters process the captured stream in real time.",
            setting_value("setting-format", "48 kHz, stereo", t.text),
            p,
        ),
        setting_row(
            "storage",
            "Config folder",
            "JSON presets saved in this folder appear under My presets in the sidebar.",
            setting_value("setting-storage", crate::prefs::config_folder(), t.text),
            p,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------
// Formatting and labels
// ---------------------------------------------------------------------------------------------

fn fmt_signed(v: f32) -> String {
    if v.abs() < 0.05 {
        "0.0".into()
    } else {
        format!("{:+.1}", v)
    }
}

fn fmt_db(v: f32) -> String {
    format!("{} dB", fmt_signed(v))
}

fn fmt_freq(f: f32) -> String {
    if f < 999.5 {
        format!("{:.0} Hz", f.max(0.0))
    } else {
        format!("{:.2} kHz", f / 1000.0)
    }
}

fn fmt_freq_short(f: f32) -> String {
    if f < 999.5 {
        format!("{:.0}", f.max(0.0))
    } else if f < 9_999.5 {
        format!("{:.2}k", f / 1000.0)
    } else {
        format!("{:.1}k", f / 1000.0)
    }
}

fn kind_label(kind: BandKind) -> &'static str {
    match kind {
        BandKind::Off => "Off",
        BandKind::Peaking => "Bell",
        BandKind::LowShelf => "Low shelf",
        BandKind::HighShelf => "High shelf",
        BandKind::LowPass => "Low pass",
        BandKind::HighPass => "High pass",
        BandKind::BandPass => "Bandpass",
        BandKind::Notch => "Notch",
        BandKind::AllPass => "Allpass",
    }
}

fn kind_key(kind: BandKind) -> &'static str {
    match kind {
        BandKind::Off => "off",
        BandKind::Peaking => "bell",
        BandKind::LowShelf => "loshelf",
        BandKind::HighShelf => "hishelf",
        BandKind::LowPass => "lowpass",
        BandKind::HighPass => "highpass",
        BandKind::BandPass => "bandpass",
        BandKind::Notch => "notch",
        BandKind::AllPass => "allpass",
    }
}
