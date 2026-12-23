//! The shared appearance against the one this view paints.

use crate::{Refect, theme_data, view};
use crate::prefs::{Accent, CornerStyle, Omarchy, TextSize, ThemeMode, UiFont};
use refect_core::appearance::{Surroundings, data};
use refect_core::settings::Settings;

fn same(s: &Refect) {
    let settings: Settings = serde_json::from_value(serde_json::json!({
        "theme": s.theme_mode.key(),
        "theme_pack": s.theme_pack,
        "accent": s.accent.key(),
        "font": s.font.key(),
        "text_size": s.text_size.key(),
        "corner": s.corner.key(),
    }))
    .unwrap();
    let omarchy = refect_core::omarchy::load().ok();
    let around = Surroundings { system_dark: false, reduced_motion: false };
    assert_eq!(data(&settings, omarchy.as_ref(), around), view::appearance_data(s));
}

#[test]
fn the_shared_appearance_matches_this_view() {
    let dir = std::env::temp_dir().join(format!("refect-parity-{}", std::process::id()));
    let theme = dir.join("omarchy/current/theme");
    std::fs::create_dir_all(&theme).unwrap();
    unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };
    let mut s = Refect::new(false);
    let packs = std::iter::once("").chain(theme_data::THEMES.iter().map(|t| t.id));
    for pack in packs {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            for accent in Accent::ALL {
                (s.theme_pack, s.theme_mode, s.accent) = (pack.into(), mode, accent);
                same(&s);
            }
        }
    }
    for (corner, (size, font)) in CornerStyle::ALL.into_iter().zip(TextSize::ALL.into_iter().zip(UiFont::ALL)) {
        (s.corner, s.text_size, s.font) = (corner, size, font);
        same(&s);
    }
    s.theme_mode = ThemeMode::Omarchy;
    for colors in ["background = \"#101418\"", "mode = \"light\"\nbackground = \"#fafafa\"\naccent = \"#7aa2f7\"\ngreen = \"#33aa55\"", "broken"] {
        std::fs::write(theme.join("colors.toml"), colors).unwrap();
        s.omarchy = Omarchy::load();
        same(&s);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
