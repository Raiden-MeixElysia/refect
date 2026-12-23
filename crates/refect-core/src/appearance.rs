//! The palette behind the selected appearance, shared with `refect-cli` and the Omarchy panel.

use crate::color::{Color, hex, oklch};
use crate::omarchy::Omarchy;
use crate::settings::{Accent, CornerStyle, Settings, TextSize, ThemeMode};
use crate::themes::{self, ThemePack};
use serde_json::{Value, json};

/// What only the window knows about its surroundings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surroundings {
    pub system_dark: bool,
    pub reduced_motion: bool,
}

pub struct Palette {
    pub bg: Color,
    pub rail: Color,
    pub panel: Color,
    pub panel_hi: Color,
    pub border: Color,
    pub border_soft: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub switch_on: Color,
    pub on_knob: Color,
    pub hover: Color,
    pub press: Color,
    pub track: Color,
    pub knob: Color,
    pub fill_neutral: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
}

fn accent_color(accent: Accent, dark: bool) -> Color {
    match (accent, dark) {
        (Accent::Amber, true) => oklch(0.80, 0.118, 76.0),
        (Accent::Amber, false) => oklch(0.56, 0.135, 64.0),
        (Accent::Blue, true) => oklch(0.72, 0.135, 255.0),
        (Accent::Blue, false) => oklch(0.52, 0.150, 255.0),
        (Accent::Teal, true) => oklch(0.76, 0.115, 178.0),
        (Accent::Teal, false) => oklch(0.50, 0.100, 182.0),
        (Accent::Rose, true) => oklch(0.74, 0.140, 15.0),
        (Accent::Rose, false) => oklch(0.56, 0.170, 15.0),
    }
}

fn builtin(accent: Accent, dark: bool) -> Palette {
    let accent = accent_color(accent, dark);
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
            accent_text: accent.mix(Color::WHITE, 0.10),
            switch_on: accent.mix(Color::BLACK, 0.12),
            on_knob: oklch(0.99, 0.003, 80.0),
            hover: Color::WHITE.alpha(0.05),
            press: Color::WHITE.alpha(0.08),
            track: Color::WHITE.alpha(0.09),
            knob: oklch(0.965, 0.003, 250.0),
            fill_neutral: text.alpha(0.26),
            ok: oklch(0.75, 0.145, 155.0),
            warn: oklch(0.80, 0.13, 85.0),
            err: oklch(0.68, 0.19, 25.0),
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
            accent_text: accent.mix(Color::BLACK, 0.18),
            switch_on: accent.mix(Color::BLACK, 0.04),
            on_knob: oklch(0.995, 0.002, 80.0),
            hover: Color::BLACK.alpha(0.045),
            press: Color::BLACK.alpha(0.07),
            track: Color::BLACK.alpha(0.09),
            knob: oklch(0.998, 0.001, 80.0),
            fill_neutral: text.alpha(0.22),
            ok: oklch(0.60, 0.14, 155.0),
            warn: oklch(0.67, 0.13, 78.0),
            err: oklch(0.56, 0.19, 25.0),
        }
    }
}

fn from_omarchy(o: &Omarchy) -> Palette {
    let (dark, text) = (o.dark, o.text);
    let accent = o.accent.unwrap_or_else(|| accent_color(Accent::Amber, dark));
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
        accent,
        accent_text: if dark { accent.mix(Color::WHITE, 0.14) } else { accent.mix(Color::BLACK, 0.18) },
        switch_on: accent,
        on_knob: Color::WHITE,
        hover: if dark { Color::WHITE.alpha(0.05) } else { Color::BLACK.alpha(0.045) },
        press: if dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) },
        track: text.alpha(if dark { 0.10 } else { 0.08 }),
        knob: if dark { text } else { Color::WHITE },
        fill_neutral: text.alpha(0.26),
        ok: o.ok,
        warn: o.warn,
        err: o.err,
    }
}

/// A named theme, with surfaces it does not tell apart pulled apart.
fn from_pack(pack: &ThemePack, dark: bool) -> Palette {
    let src = if dark { &pack.dark } else { &pack.light };
    let color = |text: &str| hex(text).unwrap_or_else(|| panic!("theme {} has the colour {text:?}", pack.id));
    let or = |text: &str, missing: Color| if text.is_empty() { missing } else { color(text) };
    let (bg, text, accent) = (color(src.bg), color(src.text), color(src.accent));
    let mut panel = color(src.panel);
    let mut panel_hi = color(src.panel_hi);
    if panel.luminance() <= bg.luminance() + 0.004 {
        panel = bg.mix(Color::WHITE, if dark { 0.06 } else { 0.55 });
    }
    if dark && panel_hi.luminance() <= panel.luminance() + 0.004 {
        panel_hi = panel.mix(Color::WHITE, 0.07);
    }
    if !dark && panel_hi.luminance() >= panel.luminance() - 0.004 {
        panel_hi = panel.mix(Color::BLACK, 0.04);
    }
    let weak = or(src.weak, text.mix(bg, 0.36));
    Palette {
        bg,
        rail: or(src.rail, bg.mix(Color::BLACK, if dark { 0.24 } else { 0.06 })),
        panel,
        panel_hi,
        border: text.alpha(if dark { 0.10 } else { 0.14 }),
        border_soft: text.alpha(if dark { 0.06 } else { 0.09 }),
        text,
        muted: or(src.base, text),
        faint: weak.mix(bg, if dark { 0.22 } else { 0.18 }),
        accent,
        accent_text: if accent.luminance() > 0.45 { Color::BLACK.mix(accent, 0.10) } else { Color::WHITE.mix(accent, 0.10) },
        switch_on: if dark { accent.mix(Color::BLACK, 0.12) } else { accent.mix(Color::WHITE, 0.06) },
        on_knob: Color::WHITE.mix(accent, 0.03),
        hover: if dark { Color::WHITE.alpha(0.05) } else { Color::BLACK.alpha(0.045) },
        press: if dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) },
        track: text.alpha(if dark { 0.10 } else { 0.08 }),
        knob: if dark { text } else { Color::WHITE },
        fill_neutral: text.alpha(0.26),
        ok: color(src.ok),
        warn: color(src.warn),
        err: color(src.err),
    }
}

/// The window behind everything else is a little deeper than the theme when dark.
fn page(c: &Palette, dark: bool) -> Color {
    if dark { c.bg.mix(Color::BLACK, 0.25) } else { c.bg }
}

/// The accents of the built-in look, by the name they are saved under.
pub fn accents(dark: bool) -> Value {
    let all = [Accent::Amber, Accent::Blue, Accent::Teal, Accent::Rose];
    all.map(|accent| json!({"id": accent, "color": accent_color(accent, dark).qml()})).into_iter().collect()
}

/// Every theme's id, name and five preview colors; the first is the built-in look.
pub fn previews(accent: Accent, dark: bool) -> Value {
    let c = builtin(accent, dark);
    let preview = |id: &str, name: &str, colors: [Color; 5]| json!({"id": id, "name": name, "colors": colors.map(Color::qml).to_vec()});
    let own = preview("", "", [page(&c, dark), c.panel, c.panel_hi, c.accent, c.ok]);
    let packs = themes::THEMES.iter().map(|pack| {
        let c = from_pack(pack, dark);
        let src = if dark { &pack.dark } else { &pack.light };
        let tint = |text: &str| hex(text).unwrap_or_else(|| panic!("theme {} has the tint {text:?}", pack.id));
        preview(pack.id, pack.name, [page(&c, dark), c.panel, c.panel_hi, tint(src.tint1), tint(src.tint2)])
    });
    std::iter::once(own).chain(packs).collect()
}

/// Why the saved theme cannot be shown, if it cannot.
pub fn theme_error(settings: &Settings) -> Option<String> {
    let id = &settings.theme_pack;
    (!id.is_empty() && themes::find(id).is_none()).then(|| format!("Could not find saved theme {id}."))
}

/// Whether the look is dark, and its palette; `omarchy` is missing while its theme cannot be read.
pub fn resolve(settings: &Settings, omarchy: Option<&Omarchy>, system_dark: bool) -> (bool, Palette) {
    let dark = match (settings.theme, omarchy) {
        (ThemeMode::Omarchy, Some(o)) => return (o.dark, from_omarchy(o)),
        (ThemeMode::Omarchy, None) => return (true, builtin(settings.accent, true)),
        (ThemeMode::System, _) => system_dark,
        (ThemeMode::Dark, _) => true,
        (ThemeMode::Light, _) => false,
    };
    let palette = match themes::find(&settings.theme_pack) {
        Some(pack) => from_pack(pack, dark),
        None => builtin(settings.accent, dark),
    };
    (dark, palette)
}

/// The appearance JSON of `refect-cli` and `status.json`.
pub fn data(settings: &Settings, omarchy: Option<&Omarchy>, around: Surroundings) -> Value {
    let (dark, c) = resolve(settings, omarchy, around.system_dark);
    let pack = themes::find(&settings.theme_pack);
    let ink = if c.accent.luminance() > 0.32 { c.bg.mix(Color::BLACK, 0.65) } else { c.on_knob };
    let page = page(&c, dark);
    let corner_factor = match settings.corner {
        CornerStyle::Sharp => 0.4f32,
        CornerStyle::Default => 1.0,
        CornerStyle::Round => 1.5,
    };
    let text_scale = match settings.text_size {
        TextSize::Small => 0.94f32,
        TextSize::Default => 1.0,
        TextSize::Large => 1.06,
    };
    json!({
        "dark": dark,
        "theme": settings.theme,
        "theme_pack": pack.map_or("", |p| p.id),
        "theme_pack_name": pack.map_or("Default", |p| p.name),
        "accent_choice": settings.accent,
        "corner": settings.corner,
        "corner_factor": corner_factor,
        "font": settings.font,
        "text_size": settings.text_size,
        "text_scale": text_scale,
        "user_scale": settings.user_scale,
        "ui_scale": settings.user_scale,
        "reduced_motion": around.reduced_motion,
        "colors": {
            "bg": c.bg.qml(),
            "page": page.qml(),
            "rail": c.rail.qml(),
            "panel": c.panel.qml(),
            "panel_hi": c.panel_hi.qml(),
            "border": c.border.qml(),
            "border_soft": c.border_soft.qml(),
            "text": c.text.qml(),
            "muted": c.muted.qml(),
            "faint": c.faint.qml(),
            "accent": c.accent.qml(),
            "accent_text": c.accent_text.qml(),
            "accent_soft": c.accent.alpha(0.15).qml(),
            "accent_wash": c.accent.alpha(0.075).qml(),
            "accent_line": c.accent.alpha(0.42).qml(),
            "switch_on": c.switch_on.qml(),
            "on_knob": c.on_knob.qml(),
            "hover": c.hover.qml(),
            "press": c.press.qml(),
            "track": c.track.qml(),
            "knob": c.knob.qml(),
            "fill_neutral": c.fill_neutral.qml(),
            "ok": c.ok.qml(),
            "warn": c.warn.qml(),
            "err": c.err.qml(),
            "ink": ink.qml(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const AROUND: Surroundings = Surroundings { system_dark: true, reduced_motion: false };

    #[test]
    fn every_theme_resolves_in_light_and_dark() {
        for pack in themes::THEMES {
            for theme in [ThemeMode::Dark, ThemeMode::Light] {
                let settings = Settings { theme, theme_pack: pack.id.into(), ..Settings::default() };
                assert_eq!(theme_error(&settings), None);
                let data = data(&settings, None, AROUND);
                assert_eq!(data["theme_pack_name"], pack.name);
                assert_eq!(data["dark"], theme == ThemeMode::Dark);
                assert!(data["colors"].as_object().unwrap().values().all(|c| c.as_str().unwrap().len() == 9));
            }
        }
    }

    #[test]
    fn the_accent_tints_are_the_accent_made_transparent() {
        let colors = &data(&Settings::default(), None, AROUND)["colors"];
        let accent = &colors["accent"].as_str().unwrap()[3..];
        for (tint, alpha) in [("accent_soft", "26"), ("accent_wash", "13"), ("accent_line", "6b")] {
            assert_eq!(colors[tint].as_str().unwrap().to_lowercase(), format!("#{alpha}{accent}").to_lowercase());
        }
    }

    #[test]
    fn every_theme_has_a_preview_in_light_and_dark() {
        for dark in [false, true] {
            let previews = previews(Accent::Blue, dark);
            assert_eq!(previews.as_array().unwrap().len(), 47);
            for preview in previews.as_array().unwrap() {
                let theme = if dark { ThemeMode::Dark } else { ThemeMode::Light };
                let pack = preview["id"].as_str().unwrap();
                let settings = Settings { theme, theme_pack: pack.into(), accent: Accent::Blue, ..Settings::default() };
                assert_eq!(preview["colors"][0], data(&settings, None, AROUND)["colors"]["page"], "{pack}");
            }
            assert_eq!(accents(dark)[1], json!({"id": "blue", "color": previews[0]["colors"][3]}));
        }
    }

    #[test]
    fn an_unknown_theme_is_named_and_shows_the_default_look() {
        let settings = Settings { theme_pack: "gone".into(), ..Settings::default() };
        assert_eq!(theme_error(&settings).unwrap(), "Could not find saved theme gone.");
        assert_eq!(data(&settings, None, AROUND)["theme_pack_name"], "Default");
    }
}
