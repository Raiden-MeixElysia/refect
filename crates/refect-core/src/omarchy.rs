//! The theme Omarchy has selected.

use crate::color::{Color, hex, oklch};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq)]
pub struct Omarchy {
    pub dark: bool,
    pub bg: Color,
    pub rail: Color,
    pub panel: Color,
    pub panel_hi: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    /// Missing when the theme names none.
    pub accent: Option<Color>,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
}

/// Where Omarchy keeps its theme file: its state folder, then its older place in the config folder.
fn colors_files() -> [PathBuf; 2] {
    let dir = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = dir("HOME").unwrap_or_default();
    let file = |root: PathBuf| root.join("omarchy/current/theme/colors.toml");
    let state = file(dir("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local/state")));
    [state, file(home.join(".config"))]
}

/// Where each theme file really is, its size and when it was written.
pub type Stamp = [(PathBuf, Option<(u64, SystemTime)>); 2];

/// Changes whenever another theme is selected or its file is rewritten.
pub fn stamp() -> Stamp {
    colors_files().map(|path| {
        let real = path.canonicalize().unwrap_or(path);
        let meta = real.metadata().ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
        (real, meta)
    })
}

/// The first theme file that can be used; when none can, what is wrong with the first.
pub fn load() -> Result<Omarchy, String> {
    first_of(&colors_files())
}

fn first_of([state, config]: &[PathBuf; 2]) -> Result<Omarchy, String> {
    load_from(state).or_else(|error| load_from(config).map_err(|_| error))
}

fn load_from(path: &Path) -> Result<Omarchy, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read Omarchy theme at {}: {e}.", path.display()))?;
    parse(&text).ok_or_else(|| format!("Omarchy theme at {} has no valid background color.", path.display()))
}

fn parse(text: &str) -> Option<Omarchy> {
    let mut mode = None;
    let mut colors = HashMap::new();
    for (key, value) in text.lines().filter(|line| !line.trim_start().starts_with('#')).filter_map(|line| line.split_once('=')) {
        let (key, value) = (key.trim(), value.trim().trim_matches('"'));
        if key == "mode" {
            mode = Some(value == "dark");
        } else if let Some(color) = hex(value) {
            colors.insert(key, color);
        }
    }
    let get = |key: &str| colors.get(key).copied();
    let bg = get("background")?;
    let dark = mode.unwrap_or_else(|| bg.luminance() < 0.3);
    let text = get("foreground").unwrap_or(if dark { Color::WHITE } else { Color::BLACK });
    let panel = if dark {
        get("lighter_background").unwrap_or_else(|| bg.mix(text, 0.05))
    } else {
        bg.mix(Color::WHITE, 0.55)
    };
    Some(Omarchy {
        dark,
        bg,
        rail: get("darker_background").unwrap_or_else(|| bg.mix(Color::BLACK, 0.12)),
        panel,
        panel_hi: panel.mix(text, if dark { 0.06 } else { 0.05 }),
        text,
        muted: text.mix(bg, if dark { 0.34 } else { 0.30 }),
        faint: text.mix(bg, if dark { 0.52 } else { 0.46 }),
        accent: get("accent"),
        ok: get("green").unwrap_or(oklch(0.70, 0.14, 155.0)),
        warn: get("yellow").unwrap_or(oklch(0.78, 0.13, 85.0)),
        err: get("red").unwrap_or(oklch(0.62, 0.19, 25.0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_file_becomes_a_palette() {
        let theme = parse("# colours\nmode = \"dark\"\nbackground = \"#101418\"\nforeground = \"#e0e0e0\"\naccent = \"#7aa2f7\"\n").unwrap();
        assert!(theme.dark);
        assert_eq!(theme.bg.qml(), "#ff101418");
        assert_eq!(theme.accent.unwrap().qml(), "#ff7aa2f7");
        assert!(!parse("background = \"#fafafa\"").unwrap().dark);
    }

    #[test]
    fn a_missing_or_colourless_file_is_named() {
        let dir = std::env::temp_dir().join(format!("refect-omarchy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("colors.toml");
        assert!(load_from(&path).unwrap_err().starts_with("Could not read Omarchy theme at "));
        std::fs::write(&path, "accent = \"#ffffff\"").unwrap();
        assert!(load_from(&path).unwrap_err().ends_with("has no valid background color."));
        let older = dir.join("older.toml");
        assert!(first_of(&[path.clone(), older.clone()]).unwrap_err().contains("colors.toml"));
        std::fs::write(&older, "background = \"#101418\"").unwrap();
        assert!(first_of(&[path, older]).unwrap().dark);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
