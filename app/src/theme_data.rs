//! Theme lookups for the Rune view.

pub use refect_core::themes::{C, THEMES, ThemePack};

/// Look up a theme pack by id, falling back to the first extra theme.
pub fn find(id: &str) -> &'static ThemePack {
    refect_core::themes::find(id).unwrap_or(&THEMES[0])
}

/// The stored theme id, or empty when no theme has it.
pub fn canonical(id: &str) -> String {
    refect_core::themes::find(id).map(|t| t.id.to_string()).unwrap_or_default()
}
