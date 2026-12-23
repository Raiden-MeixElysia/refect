//! Preferences saved in `settings.json`.

use crate::paths::write_atomic;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::Path;

pub const SCALE_RANGE: (f32, f32) = (0.75, 1.5);

/// Declares a setting's choices, each saved under its kebab-case name.
macro_rules! choices {
    ($($name:ident { $first:ident $(, $rest:ident)* })*) => {$(
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { #[default] $first $(, $rest)* }
    )*};
}

choices! {
    ThemeMode { System, Dark, Light, Omarchy }
    Accent { Amber, Blue, Teal, Rose }
    UiFont { Sans, Poppins, Noto, Mono }
    TextSize { Default, Small, Large }
    CornerStyle { Default, Sharp, Round }
    VizStyle { Bars, Line, Mirror }
    PresetSort { Library, Name, Preamp }
}

/// Which presets the list shows; `InUse` covers the open preset and those linked to an output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PresetFilter {
    #[default]
    All,
    InUse,
    Mine,
    #[serde(rename = "autoeq")]
    AutoEq,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    /// A named theme's id, or empty for the default palette.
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
    /// Keeps the loudest point of the response at 0 dB.
    pub auto_preamp: bool,
    /// Output device name to the preset it loads.
    pub autoload: BTreeMap<String, String>,
    /// Follows the system's default output.
    pub auto_output: bool,
    pub preset_filter: PresetFilter,
    pub preset_sort: PresetSort,
    pub preset_compact: bool,
    /// Names of the bundled AutoEQ presets the user installed.
    #[serde(rename = "installed_presets")]
    pub installed: BTreeSet<String>,
    pub sidebar_pinned: bool,
    pub sidebar_animation: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            theme: ThemeMode::default(),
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
            preset_filter: PresetFilter::default(),
            preset_sort: PresetSort::default(),
            preset_compact: true,
            installed: BTreeSet::new(),
            sidebar_pinned: true,
            sidebar_animation: true,
        }
    }
}

impl Settings {
    /// Reads `path`; a file that does not exist yet gives the defaults.
    pub fn load(path: &Path) -> Result<Settings, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(format!("Could not read settings at {}: {e}.", path.display())),
        };
        let mut settings: Settings = serde_json::from_str(&text)
            .and_then(|object: Map<String, Value>| serde_json::from_value(Value::Object(object)))
            .map_err(|e| format!("Invalid settings in {}: {e}.", path.display()))?;
        settings.user_scale = settings.user_scale.clamp(SCALE_RANGE.0, SCALE_RANGE.1);
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let failed = |cause: String| format!("Could not save settings to {}: {cause}.", path.display());
        let text = serde_json::to_string(self).map_err(|e| failed(e.to_string()))?;
        write_atomic(path, &(text + "\n")).map_err(|e| failed(e.to_string()))
    }

    /// Restores the default look, keeping presets, outputs and the sidebar as they are.
    pub fn reset_look(&mut self) {
        *self = Settings {
            auto_preamp: self.auto_preamp,
            autoload: std::mem::take(&mut self.autoload),
            auto_output: self.auto_output,
            preset_filter: self.preset_filter,
            preset_sort: self.preset_sort,
            preset_compact: self.preset_compact,
            installed: std::mem::take(&mut self.installed),
            sidebar_pinned: self.sidebar_pinned,
            ..Settings::default()
        };
    }
}
