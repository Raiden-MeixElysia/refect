//! Saved appearance preferences and the palette of the current Omarchy theme.

use rune::tok::Family;
use rune::{color::hex, oklch, Color};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Which palette the window uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    /// Follow the desktop's light or dark preference.
    #[default]
    System,
    Dark,
    Light,
    /// Follow the theme selected in Omarchy.
    Omarchy,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 4] = [ThemeMode::System, ThemeMode::Dark, ThemeMode::Light, ThemeMode::Omarchy];

    pub fn key(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
            ThemeMode::Omarchy => "omarchy",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Dark => "Dark",
            ThemeMode::Light => "Light",
            ThemeMode::Omarchy => "Omarchy",
        }
    }

    fn from_key(s: &str) -> Option<ThemeMode> {
        ThemeMode::ALL.into_iter().find(|m| m.key() == s)
    }
}

/// Accent choice for the built-in palettes. Omarchy mode takes its accent from the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Amber,
    Blue,
    Teal,
    Rose,
}

impl Accent {
    pub const ALL: [Accent; 4] = [Accent::Amber, Accent::Blue, Accent::Teal, Accent::Rose];

    pub fn key(self) -> &'static str {
        match self {
            Accent::Amber => "amber",
            Accent::Blue => "blue",
            Accent::Teal => "teal",
            Accent::Rose => "rose",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Accent::Amber => "Amber",
            Accent::Blue => "Blue",
            Accent::Teal => "Teal",
            Accent::Rose => "Rose",
        }
    }

    pub fn color(self, dark: bool) -> Color {
        match (self, dark) {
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

    fn from_key(s: &str) -> Option<Accent> {
        Accent::ALL.into_iter().find(|a| a.key() == s)
    }
}

/// Interface typeface choices. Mono keeps tabular figures for readouts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiFont {
    #[default]
    Sans,
    Poppins,
    Noto,
    Mono,
}

impl UiFont {
    pub const ALL: [UiFont; 4] = [UiFont::Sans, UiFont::Poppins, UiFont::Noto, UiFont::Mono];

    pub fn key(self) -> &'static str {
        match self {
            UiFont::Sans => "sans",
            UiFont::Poppins => "poppins",
            UiFont::Noto => "noto",
            UiFont::Mono => "mono",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            UiFont::Sans => "Sans",
            UiFont::Poppins => "Poppins",
            UiFont::Noto => "Noto",
            UiFont::Mono => "Mono",
        }
    }

    pub fn family(self) -> Family {
        match self {
            UiFont::Sans => Family::Sans,
            UiFont::Poppins => Family::Named("Poppins"),
            UiFont::Noto => Family::Named("Noto Sans"),
            UiFont::Mono => Family::Mono,
        }
    }

    fn from_key(s: &str) -> Option<UiFont> {
        UiFont::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// Global text scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextSize {
    Small,
    #[default]
    Default,
    Large,
}

impl TextSize {
    pub const ALL: [TextSize; 3] = [TextSize::Small, TextSize::Default, TextSize::Large];

    pub fn key(self) -> &'static str {
        match self {
            TextSize::Small => "small",
            TextSize::Default => "default",
            TextSize::Large => "large",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TextSize::Small => "Small",
            TextSize::Default => "Default",
            TextSize::Large => "Large",
        }
    }

    pub fn factor(self) -> f32 {
        match self {
            TextSize::Small => 0.94,
            TextSize::Default => 1.0,
            TextSize::Large => 1.06,
        }
    }

    fn from_key(s: &str) -> Option<TextSize> {
        TextSize::ALL.into_iter().find(|t| t.key() == s)
    }
}

/// Corner softness for cards, buttons and inputs. Circular knobs and dots stay round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CornerStyle {
    Sharp,
    #[default]
    Default,
    Round,
}

impl CornerStyle {
    pub const ALL: [CornerStyle; 3] = [CornerStyle::Sharp, CornerStyle::Default, CornerStyle::Round];

    pub fn key(self) -> &'static str {
        match self {
            CornerStyle::Sharp => "sharp",
            CornerStyle::Default => "default",
            CornerStyle::Round => "round",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CornerStyle::Sharp => "Sharp",
            CornerStyle::Default => "Default",
            CornerStyle::Round => "Round",
        }
    }

    pub fn factor(self) -> f32 {
        match self {
            CornerStyle::Sharp => 0.4,
            CornerStyle::Default => 1.0,
            CornerStyle::Round => 1.5,
        }
    }

    fn from_key(s: &str) -> Option<CornerStyle> {
        CornerStyle::ALL.into_iter().find(|c| c.key() == s)
    }
}

/// Shape drawn in the live spectrum strip under the response curve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VizStyle {
    #[default]
    Bars,
    Line,
    Mirror,
}

impl VizStyle {
    pub const ALL: [VizStyle; 3] = [VizStyle::Bars, VizStyle::Line, VizStyle::Mirror];

    pub fn key(self) -> &'static str {
        match self {
            VizStyle::Bars => "bars",
            VizStyle::Line => "line",
            VizStyle::Mirror => "mirror",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VizStyle::Bars => "Bars",
            VizStyle::Line => "Line",
            VizStyle::Mirror => "Mirror",
        }
    }

    fn from_key(s: &str) -> Option<VizStyle> {
        VizStyle::ALL.into_iter().find(|v| v.key() == s)
    }
}

/// Which presets the sidebar lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresetFilter {
    #[default]
    All,
    /// The preset in use and any preset linked to an output.
    InUse,
    Mine,
    AutoEq,
}

impl PresetFilter {
    pub const ALL: [PresetFilter; 4] = [PresetFilter::All, PresetFilter::InUse, PresetFilter::Mine, PresetFilter::AutoEq];

    pub fn key(self) -> &'static str {
        match self {
            PresetFilter::All => "all",
            PresetFilter::InUse => "in-use",
            PresetFilter::Mine => "mine",
            PresetFilter::AutoEq => "autoeq",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PresetFilter::All => "All presets",
            PresetFilter::InUse => "Only used",
            PresetFilter::Mine => "My presets",
            PresetFilter::AutoEq => "AutoEQ",
        }
    }

    pub fn from_key(s: &str) -> Option<PresetFilter> {
        PresetFilter::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// How the sidebar orders presets within each group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresetSort {
    #[default]
    Library,
    Name,
    Preamp,
}

impl PresetSort {
    pub const ALL: [PresetSort; 3] = [PresetSort::Library, PresetSort::Name, PresetSort::Preamp];

    pub fn key(self) -> &'static str {
        match self {
            PresetSort::Library => "library",
            PresetSort::Name => "name",
            PresetSort::Preamp => "preamp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PresetSort::Library => "Library",
            PresetSort::Name => "A–Z",
            PresetSort::Preamp => "Preamp",
        }
    }

    pub fn from_key(s: &str) -> Option<PresetSort> {
        PresetSort::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// Everything saved in ~/.config/refect/settings.json.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prefs {
    pub theme: ThemeMode,
    /// Selected extra theme id, or empty for the default palette and accent.
    pub theme_pack: String,
    pub accent: Accent,
    pub font: UiFont,
    pub text_size: TextSize,
    pub user_scale: f32,
    pub corner: CornerStyle,
    pub show_grid: bool,
    pub show_preamp: bool,
    pub fill_curve: bool,
    pub show_spectrum: bool,
    pub viz: VizStyle,
    /// Keep the preamp trimmed so the loudest response peak stays at 0 dB.
    pub auto_preamp: bool,
    /// Output device name -> preset name loaded when that device becomes active.
    pub autoload: BTreeMap<String, String>,
    /// Follow the system default output when it changes or hardware is plugged in.
    pub auto_output: bool,
    /// Sidebar preset-list filter, order and row density.
    pub preset_filter: PresetFilter,
    pub preset_sort: PresetSort,
    pub preset_compact: bool,
    /// Bundled AutoEQ presets the user installed from the preset library.
    pub installed: BTreeSet<String>,
    /// Keep the left preset sidebar docked in wide windows; narrow windows always use a drawer.
    pub sidebar_pinned: bool,
    /// Soft blurred shadow behind text.
    pub text_shadow: bool,
    /// Glide the preset sidebar open/closed instead of snapping it.
    pub sidebar_animation: bool,
}

impl Prefs {
    pub fn defaults() -> Prefs {
        Prefs {
            theme: ThemeMode::default(),
            // Vercel's restrained black/white palette with the soft blue accent is the
            // first-run look; Default remains available in the picker for accent colors.
            theme_pack: "vercel".into(),
            accent: Accent::default(),
            font: UiFont::default(),
            text_size: TextSize::default(),
            user_scale: 1.0,
            corner: CornerStyle::default(),
            show_grid: true,
            show_preamp: true,
            fill_curve: true,
            show_spectrum: true,
            viz: VizStyle::default(),
            auto_preamp: false,
            autoload: BTreeMap::new(),
            auto_output: true,
            preset_filter: PresetFilter::All,
            preset_sort: PresetSort::Library,
            preset_compact: true,
            installed: BTreeSet::new(),
            sidebar_pinned: true,
            text_shadow: true,
            sidebar_animation: true,
        }
    }
}

/// The subset of an Omarchy theme palette the window needs, already resolved into colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Omarchy {
    pub name: String,
    pub dark: bool,
    pub bg: Color,
    pub rail: Color,
    pub panel: Color,
    pub panel_hi: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
}

impl Omarchy {
    /// "arc-omarchy" as "Arc Omarchy".
    pub fn pretty(&self) -> String {
        self.name
            .split('-')
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Read the theme Omarchy currently points at. None when the theme files are absent.
    pub fn load() -> Option<Omarchy> {
        for root in roots() {
            let current = root.join("current");
            let colors = current.join("theme").join("colors.toml");
            let Ok(text) = std::fs::read_to_string(&colors) else { continue };
            let name = std::fs::read_to_string(current.join("theme.name"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "omarchy".into());
            if let Some(theme) = parse(&text, name) {
                return Some(theme);
            }
        }
        None
    }
}

/// A cheap fingerprint of the files [`Omarchy::load`] reads. Polling compares this
/// before parsing TOML so an unchanged theme costs a few metadata checks, not a file
/// read and parse on every frame.
pub fn omarchy_stamp() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for root in roots() {
        let current = root.join("current");
        let _ = std::fs::read_link(&current).map(|target| target.hash(&mut h));
        for path in [current.join("theme").join("colors.toml"), current.join("theme.name")] {
            path.hash(&mut h);
            if let Ok(meta) = std::fs::metadata(&path) {
                meta.len().hash(&mut h);
                if let Ok(modified) = meta.modified() {
                    modified.hash(&mut h);
                }
            }
        }
    }
    h.finish()
}

/// Omarchy's state directory, then its older config location.
fn roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".local").join("state")));
    if let Some(state) = state {
        out.push(state.join("omarchy"));
    }
    if let Some(home) = home() {
        out.push(home.join(".config").join("omarchy"));
    }
    out
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn parse(text: &str, name: String) -> Option<Omarchy> {
    let mut mode = None;
    let mut colors = std::collections::HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        let value = value.trim().trim_matches('"');
        if key == "mode" {
            mode = Some(value == "dark");
            continue;
        }
        if let Some(c) = hex(value) {
            colors.insert(key, c);
        }
    }
    let get = |k: &str| colors.get(k).copied();
    let bg = get("background")?;
    let dark = mode.unwrap_or_else(|| bg.luminance() < 0.3);
    let text = get("foreground").unwrap_or(if dark { Color::WHITE } else { Color::BLACK });
    let muted = text.mix(bg, if dark { 0.34 } else { 0.30 });
    let faint = text.mix(bg, if dark { 0.52 } else { 0.46 });
    let panel = if dark {
        get("lighter_background").unwrap_or_else(|| bg.mix(text, 0.05))
    } else {
        bg.mix(Color::WHITE, 0.55)
    };
    let rail = get("darker_background").unwrap_or_else(|| bg.mix(Color::BLACK, 0.12));
    let panel_hi = panel.mix(text, if dark { 0.06 } else { 0.05 });
    let accent = get("accent").unwrap_or_else(|| Accent::Amber.color(dark));
    Some(Omarchy {
        name,
        dark,
        bg,
        rail,
        panel,
        panel_hi,
        text,
        muted,
        faint,
        accent,
        ok: get("green").unwrap_or(oklch(0.70, 0.14, 155.0)),
        warn: get("yellow").unwrap_or(oklch(0.78, 0.13, 85.0)),
        err: get("red").unwrap_or(oklch(0.62, 0.19, 25.0)),
    })
}

fn settings_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir).join("refect").join("settings.json"));
    }
    home().map(|h| h.join(".config").join("refect").join("settings.json"))
}

/// Path of the atomic status snapshot shared with the Omarchy panel, under
/// `$XDG_CACHE_HOME/refect/status.json` or `~/.cache/refect/status.json`.
pub fn status_path() -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".cache")))?;
    Some(cache.join("refect").join("status.json"))
}

/// Read saved appearance preferences. Missing or malformed files fall back to defaults.
pub fn load() -> Prefs {
    let mut prefs = Prefs::defaults();
    let Some(path) = settings_path() else { return prefs };
    let Ok(text) = std::fs::read_to_string(path) else { return prefs };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return prefs };
    if let Some(theme) = value.get("theme").and_then(|v| v.as_str()).and_then(ThemeMode::from_key) {
        prefs.theme = theme;
    }
    if let Some(pack) = value.get("theme_pack").and_then(|v| v.as_str()) {
        prefs.theme_pack = pack.to_string();
    }
    if let Some(accent) = value.get("accent").and_then(|v| v.as_str()).and_then(Accent::from_key) {
        prefs.accent = accent;
    }
    if let Some(font) = value.get("font").and_then(|v| v.as_str()).and_then(UiFont::from_key) {
        prefs.font = font;
    }
    if let Some(size) = value.get("text_size").and_then(|v| v.as_str()).and_then(TextSize::from_key) {
        prefs.text_size = size;
    }
    if let Some(scale) = value.get("user_scale").and_then(|v| v.as_f64()) {
        if scale.is_finite() {
            prefs.user_scale = (scale as f32).clamp(0.75, 1.50);
        }
    }
    if let Some(corner) = value.get("corner").and_then(|v| v.as_str()).and_then(CornerStyle::from_key) {
        prefs.corner = corner;
    }
    if let Some(viz) = value.get("viz").and_then(|v| v.as_str()).and_then(VizStyle::from_key) {
        prefs.viz = viz;
    }
    if let Some(v) = value.get("show_grid").and_then(|v| v.as_bool()) { prefs.show_grid = v; }
    if let Some(v) = value.get("show_preamp").and_then(|v| v.as_bool()) { prefs.show_preamp = v; }
    if let Some(v) = value.get("fill_curve").and_then(|v| v.as_bool()) { prefs.fill_curve = v; }
    if let Some(v) = value.get("show_spectrum").and_then(|v| v.as_bool()) { prefs.show_spectrum = v; }
    if let Some(v) = value.get("auto_preamp").and_then(|v| v.as_bool()) { prefs.auto_preamp = v; }
    if let Some(map) = value.get("autoload").and_then(|v| v.as_object()) {
        for (device, preset) in map {
            if let Some(preset) = preset.as_str() {
                prefs.autoload.insert(device.clone(), preset.to_string());
            }
        }
    }
    if let Some(v) = value.get("auto_output").and_then(|v| v.as_bool()) { prefs.auto_output = v; }
    if let Some(f) = value.get("preset_filter").and_then(|v| v.as_str()).and_then(PresetFilter::from_key) {
        prefs.preset_filter = f;
    }
    if let Some(s) = value.get("preset_sort").and_then(|v| v.as_str()).and_then(PresetSort::from_key) {
        prefs.preset_sort = s;
    }
    if let Some(v) = value.get("preset_compact").and_then(|v| v.as_bool()) { prefs.preset_compact = v; }
    if let Some(list) = value.get("installed_presets").and_then(|v| v.as_array()) {
        for name in list.iter().filter_map(|v| v.as_str()) {
            prefs.installed.insert(name.to_string());
        }
    }
    if let Some(v) = value.get("sidebar_pinned").and_then(|v| v.as_bool()) { prefs.sidebar_pinned = v; }
    if let Some(v) = value.get("text_shadow").and_then(|v| v.as_bool()) { prefs.text_shadow = v; }
    if let Some(v) = value.get("sidebar_animation").and_then(|v| v.as_bool()) { prefs.sidebar_animation = v; }
    prefs
}

pub fn save(p: &Prefs) {
    let Some(path) = settings_path() else { return };
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let value = serde_json::json!({
        "theme": p.theme.key(),
        "theme_pack": p.theme_pack,
        "accent": p.accent.key(),
        "font": p.font.key(),
        "text_size": p.text_size.key(),
        "user_scale": p.user_scale,
        "corner": p.corner.key(),
        "show_grid": p.show_grid,
        "show_preamp": p.show_preamp,
        "fill_curve": p.fill_curve,
        "show_spectrum": p.show_spectrum,
        "viz": p.viz.key(),
        "auto_preamp": p.auto_preamp,
        "autoload": p.autoload,
        "auto_output": p.auto_output,
        "preset_filter": p.preset_filter.key(),
        "preset_sort": p.preset_sort.key(),
        "preset_compact": p.preset_compact,
        "installed_presets": p.installed.iter().collect::<Vec<_>>(),
        "sidebar_pinned": p.sidebar_pinned,
        "text_shadow": p.text_shadow,
        "sidebar_animation": p.sidebar_animation,
    });
    let _ = std::fs::write(path, format!("{value}
"));
}

/// Config folder shown in About and used by preset saving.
pub fn config_folder() -> &'static str {
    "~/.config/refect"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omarchy_colors_parse_into_a_palette() {
        let text = r##"
mode = "dark"
accent = "#457df3"
background = "#111111"
darker_background = "#090909"
lighter_background = "#171717"
foreground = "#f0f0ee"
green = "#00ff00"
red = "#ff0000"
"##;
        let o = parse(text, "arc-omarchy".into()).expect("palette");
        assert!(o.dark);
        assert_eq!(o.pretty(), "Arc Omarchy");
        assert!(o.panel_hi != o.panel);
        assert!(o.muted != o.text);
    }

    #[test]
    fn appearance_keys_round_trip() {
        for theme in ThemeMode::ALL {
            assert_eq!(ThemeMode::from_key(theme.key()), Some(theme));
        }
        for accent in Accent::ALL {
            assert_eq!(Accent::from_key(accent.key()), Some(accent));
        }
        for font in UiFont::ALL {
            assert_eq!(UiFont::from_key(font.key()), Some(font));
        }
        for size in TextSize::ALL {
            assert_eq!(TextSize::from_key(size.key()), Some(size));
        }
        for corner in CornerStyle::ALL {
            assert_eq!(CornerStyle::from_key(corner.key()), Some(corner));
        }
        for viz in VizStyle::ALL {
            assert_eq!(VizStyle::from_key(viz.key()), Some(viz));
        }
        assert_eq!(Prefs::defaults().font, UiFont::Sans);
        assert_eq!(Prefs::defaults().theme_pack, "vercel");
        assert!(Prefs::defaults().show_spectrum);
        assert!(!Prefs::defaults().auto_preamp);
        assert!(Prefs::defaults().autoload.is_empty());
        assert!(Prefs::defaults().auto_output);
        assert!(Prefs::defaults().preset_compact);
        assert!(Prefs::defaults().installed.is_empty(), "AutoEQ presets install on demand");
        assert!(Prefs::defaults().sidebar_pinned, "the preset sidebar is docked by default");
        for filter in PresetFilter::ALL {
            assert_eq!(PresetFilter::from_key(filter.key()), Some(filter));
        }
        for sort in PresetSort::ALL {
            assert_eq!(PresetSort::from_key(sort.key()), Some(sort));
        }
    }
}
