//! Refect: a parametric equalizer for system audio, built with Rune.
//!
//! The window is a three-part sketch: a preset browser on the left, and on the right a
//! response curve above ten gain faders, a band inspector and a status bar. The DSP and the
//! PipeWire engine live in their own crates so the interface only edits a `Preset`.

mod autoeq_data;
mod ctl;
mod icons;
mod prefs;
mod presets;
mod view;

use prefs::{
    Accent, CornerStyle, Omarchy, Prefs, PresetFilter, PresetSort, TextSize, ThemeMode, UiFont, VizStyle,
};
use presets::{flat, Entry, Group, BANDS};
use refect_audio::system::{self, AppStream, OutputDevice};
use refect_audio::{Handle, Status, SINK_NAME, SPECTRUM_BARS};
use refect_dsp::{response, Band, BandKind, Preset};
use rune::{AppSpec, FileDialogOptions, FileDialogResult, TextEdit, Tx};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

/// Which panel fills the workspace: the equalizer, the band overview table, a new-preset
/// editor or settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Workspace {
    Eq,
    Bands,
    Create,
    Settings,
}

/// Sections of the settings page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Audio,
    Appearance,
    Equalizer,
    Presets,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 5] = [
        SettingsTab::Audio,
        SettingsTab::Appearance,
        SettingsTab::Equalizer,
        SettingsTab::Presets,
        SettingsTab::About,
    ];
}

/// Fader and inspector ranges. AutoEQ presets reach -20 dB on a single band, so +-24 dB keeps
/// every imported correction intact.
pub const PREAMP_RANGE: (f32, f32) = (-24.0, 24.0);
pub const GAIN_RANGE: (f32, f32) = (-24.0, 24.0);
pub const FREQ_RANGE: (f32, f32) = (20.0, 20_000.0);
pub const Q_RANGE: (f32, f32) = (0.1, 20.0);

/// Engine display states. 0..=2 mirror `refect_audio::Status::state`; 3 means no engine runs
/// (unit tests and `--no-audio`).
pub const STATE_STARTING: u32 = 0;
pub const STATE_RUNNING: u32 = 1;
pub const STATE_ERROR: u32 = 2;
pub const STATE_DISABLED: u32 = 3;

/// What to restore when leaving a new-preset draft without saving.
struct NewBackup {
    current: Option<usize>,
    preset: Preset,
    selected: usize,
    last_kind: [BandKind; BANDS],
    from: Workspace,
}

pub struct Refect {
    engine: Option<Handle>,
    pub entries: Vec<Entry>,
    /// Index into `entries` of the preset the working copy came from; None after an edit-less rescan.
    pub current: Option<usize>,
    /// The working copy: what the curve, faders and the engine use.
    pub preset: Preset,
    pub selected: usize,
    /// Last non-Off kind of each band, so switching a band off and on restores its filter type.
    pub last_kind: [BandKind; BANDS],
    pub bypass: bool,
    pub query: TextEdit,
    /// Scratch for the active gain drag: value before the press, and pointer offset from its knob.
    pub drag_gain_origin: f32,
    pub drag_grab: f32,
    /// Scratch for the active curve drag: the band and its values before the press.
    pub drag_band_origin: Option<(usize, Band)>,
    pub state: u32,
    pub error: Option<String>,
    pub underruns: u64,
    /// Name of the output device equalized audio is played into.
    pub device: String,
    /// Hardware outputs (built-in speakON, HDMI, USB, Bluetooth) for the switcher.
    pub outputs: Vec<OutputDevice>,
    /// Currently selected output device name.
    pub output: String,
    /// Whether the output switcher menu is open under the title bar.
    pub show_outputs: bool,
    /// Real application audio streams currently connected.
    pub apps: Vec<AppStream>,
    /// Live output spectrum levels for the visualizer.
    pub spectrum: [f32; SPECTRUM_BARS],
    /// Monotonic timestamp (seconds) of the last system refresh in poll.
    pub last_refresh: f64,
    pub view: Workspace,
    /// Where "Back to app" returns when leaving settings.
    pub return_to: Workspace,
    pub settings_tab: SettingsTab,
    /// Appearance choices: palette source and accent for the built-in palettes.
    pub theme_mode: ThemeMode,
    pub accent: Accent,
    /// The Omarchy theme palette, read when Omarchy mode is selected.
    pub omarchy: Option<Omarchy>,
    /// True only for a real run, so tests and snapshots never rewrite the user's settings.
    pub persist: bool,
    /// Appearance and display preferences.
    pub font: UiFont,
    pub text_size: TextSize,
    pub corner: CornerStyle,
    pub show_grid: bool,
    pub show_preamp: bool,
    pub fill_curve: bool,
    pub show_spectrum: bool,
    pub viz: VizStyle,
    /// Trim preamp after band edits so response peaks stay at 0 dB.
    pub auto_preamp: bool,
    /// Output device name -> preset name loaded when that device becomes active.
    pub autoload: BTreeMap<String, String>,
    /// Sidebar preset-list customization: filter, order and compact rows.
    pub preset_filter: PresetFilter,
    pub preset_sort: PresetSort,
    pub preset_compact: bool,
    pub show_preset_menu: bool,
    /// Follow the system default output automatically when it changes.
    pub auto_output: bool,
    /// Error from an action in the equalizer title bar (update/delete a saved preset).
    pub action_error: Option<String>,
    /// Draft name and validation message for the New preset workspace.
    pub new_name: TextEdit,
    pub new_error: Option<String>,
    /// Confirmation shown under the New preset bar, for example after importing a JSON file.
    pub new_note: Option<String>,
    new_backup: Option<NewBackup>,
    /// Local control socket requests from `refect-cli`.
    pub ctl: Option<std::sync::mpsc::Receiver<ctl::Request>>,
    /// PipeWire/Pulse event generation, bumped by `system::change_watcher`.
    pub changes: Option<std::sync::Arc<std::sync::atomic::AtomicU64>>,
    /// Last change generation handled by `poll`.
    pub seen_change: u64,
}

impl Refect {
    /// Build the interface state. With `audio`, the engine starts and claims the default sink.
    pub fn new(audio: bool) -> Refect {
        let entries = presets::load_library();
        let preset = flat("Flat");
        let current = None;
        let mut s = Refect {
            engine: None,
            entries,
            current,
            selected: default_selected(&preset),
            last_kind: default_last_kind(&preset),
            bypass: false,
            query: TextEdit::new(""),
            drag_gain_origin: 0.0,
            drag_grab: 0.0,
            drag_band_origin: None,
            preset,
            state: STATE_DISABLED,
            error: None,
            underruns: 0,
            device: String::new(),
            outputs: Vec::new(),
            output: String::new(),
            show_outputs: false,
            apps: Vec::new(),
            spectrum: [0.0; SPECTRUM_BARS],
            last_refresh: -1.0,
            view: Workspace::Eq,
            return_to: Workspace::Eq,
            settings_tab: SettingsTab::Audio,
            theme_mode: ThemeMode::System,
            accent: Accent::Amber,
            omarchy: None,
            persist: false,
            font: UiFont::default(),
            text_size: TextSize::default(),
            corner: CornerStyle::default(),
            show_grid: true,
            show_preamp: true,
            fill_curve: true,
            show_spectrum: true,
            viz: VizStyle::default(),
            auto_preamp: false,
            autoload: BTreeMap::new(),
            preset_filter: PresetFilter::default(),
            preset_sort: PresetSort::default(),
            preset_compact: true,
            show_preset_menu: false,
            auto_output: true,
            action_error: None,
            new_name: TextEdit::new(""),
            new_error: None,
            new_note: None,
            new_backup: None,
            ctl: None,
            changes: None,
            seen_change: 0,
        };
        if audio {
            s.ctl = ctl::start();
            let changes = system::change_watcher();
            s.seen_change = changes.load(std::sync::atomic::Ordering::Relaxed);
            s.changes = Some(changes);
            let handle = Handle::spawn();
            let device = handle.device();
            s.output = device.clone();
            s.device = device;
            s.state = STATE_STARTING;
            handle.set_preset(&s.preset);
            s.engine = Some(handle);
        }
        s
    }

    /// Snapshot-only stand-in for a running engine, so screenshots show the real status bar.
    fn preview_running(&mut self) {
        self.state = STATE_RUNNING;
        self.underruns = 0;
        self.outputs = system::list_outputs();
        let default = system::default_sink();
        let device = self
            .outputs
            .iter()
            .find(|o| o.name == default)
            .or_else(|| self.outputs.iter().find(|o| o.running))
            .or_else(|| self.outputs.first())
            .map(|o| o.name.clone())
            .unwrap_or_else(|| "alsa_output.default".into());
        self.output = device.clone();
        self.device = device;
    }

    fn apply_preset(&self) {
        if let Some(h) = &self.engine {
            h.set_preset(&self.preset);
        }
    }

    fn push_band(&self, i: usize) {
        if let (Some(h), Some(b)) = (&self.engine, self.preset.bands.get(i)) {
            h.set_band(i, b);
        }
    }

    fn after_preset_change(&mut self) {
        self.selected = default_selected(&self.preset);
        self.last_kind = default_last_kind(&self.preset);
        self.drag_band_origin = None;
        self.apply_preset();
        if self.auto_preamp {
            self.recalc_preamp();
        }
    }

    fn select_entry(&mut self, i: usize) {
        let Some(e) = self.entries.get(i) else { return };
        self.current = Some(i);
        self.preset = e.preset.clone();
        self.action_error = None;
        self.after_preset_change();
    }

    fn select_by_name(&mut self, name: &str) {
        if let Some(i) = self.entries.iter().position(|e| e.preset.name == name) {
            self.select_entry(i);
        }
    }

    pub fn select_preset(&mut self, i: usize, tx: &mut Tx) {
        self.select_entry(i);
        tx.instant();
    }

    /// Restore the selected preset's original values, discarding edits to the working copy.
    pub fn reset_preset(&mut self, tx: &mut Tx) {
        if let Some(i) = self.current {
            self.select_entry(i);
            self.action_error = None;
            tx.instant();
        }
    }

    pub fn select_band(&mut self, i: usize) {
        if i < self.preset.bands.len() {
            self.selected = i;
        }
    }

    /// Select a band in the band overview, where the detail inspector now lives.
    pub fn open_band(&mut self, i: usize, tx: &mut Tx) {
        self.select_band(i);
        tx.instant();
    }

    pub fn toggle_output_menu(&mut self, tx: &mut Tx) {
        self.show_outputs = !self.show_outputs;
        tx.instant();
    }

    pub fn toggle_preset_menu(&mut self, tx: &mut Tx) {
        self.show_preset_menu = !self.show_preset_menu;
        tx.instant();
    }

    pub fn close_preset_menu(&mut self, tx: &mut Tx) {
        if self.show_preset_menu {
            self.show_preset_menu = false;
            tx.instant();
        }
    }

    pub fn set_preset_filter(&mut self, filter: PresetFilter, tx: &mut Tx) {
        if self.preset_filter != filter {
            self.preset_filter = filter;
            self.save_prefs();
            tx.instant();
        }
    }

    pub fn set_preset_sort(&mut self, sort: PresetSort, tx: &mut Tx) {
        if self.preset_sort != sort {
            self.preset_sort = sort;
            self.save_prefs();
            tx.instant();
        }
    }

    pub fn set_preset_compact(&mut self, compact: bool, tx: &mut Tx) {
        if self.preset_compact != compact {
            self.preset_compact = compact;
            self.save_prefs();
            tx.instant();
        }
    }

    /// A preset counts as used when it is open or linked to an output's autoload.
    pub fn is_preset_used(&self, e: &Entry) -> bool {
        self.autoload.values().any(|name| name.eq_ignore_ascii_case(&e.preset.name))
            || self
                .current
                .and_then(|i| self.entries.get(i))
                .is_some_and(|c| c.group == e.group && c.preset.name == e.preset.name)
    }

    pub fn matches_filter(&self, e: &Entry) -> bool {
        match self.preset_filter {
            PresetFilter::All => true,
            PresetFilter::InUse => self.is_preset_used(e),
            PresetFilter::Mine => e.group == Group::Saved,
            PresetFilter::AutoEq => e.group == Group::AutoEq,
        }
    }

    pub fn filter_count(&self, filter: PresetFilter) -> usize {
        match filter {
            PresetFilter::All => self.entries.len(),
            PresetFilter::InUse => self.entries.iter().filter(|e| self.is_preset_used(e)).count(),
            PresetFilter::Mine => self.entries.iter().filter(|e| e.group == Group::Saved).count(),
            PresetFilter::AutoEq => self.entries.iter().filter(|e| e.group == Group::AutoEq).count(),
        }
    }

    /// Indices of one group's entries that pass the search and filter, in the chosen order.
    pub fn listed(&self, group: Group) -> Vec<usize> {
        let mut hits: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.group == group && self.matches(e) && self.matches_filter(e))
            .map(|(i, _)| i)
            .collect();
        let name = |i: usize| self.entries[i].preset.name.to_lowercase();
        match self.preset_sort {
            PresetSort::Library => {}
            PresetSort::Name => hits.sort_by(|&a, &b| name(a).cmp(&name(b)).then_with(|| a.cmp(&b))),
            PresetSort::Preamp => hits.sort_by(|&a, &b| {
                self.entries[a]
                    .preset
                    .preamp
                    .total_cmp(&self.entries[b].preset.preamp)
                    .then_with(|| name(a).cmp(&name(b)))
                    .then_with(|| a.cmp(&b))
            }),
        }
        hits
    }

    /// Follow the system default output automatically when it changes.
    pub fn set_auto_output(&mut self, on: bool, tx: &mut Tx) {
        if self.auto_output != on {
            self.auto_output = on;
            self.save_prefs();
            tx.instant();
        }
    }

    /// Turn automatic output switching on or off, whichever it is not now.
    pub fn toggle_auto_output(&mut self, tx: &mut Tx) {
        self.set_auto_output(!self.auto_output, tx);
    }

    /// Pick the engine's hardware output from the system default sink, the playback stream's
    /// sink and the device in use. Automatic mode follows a new hardware default or moved
    /// playback stream; manual mode keeps the chosen device while it still exists.
    pub fn next_output(&self, default_sink: &str, playback: Option<&str>) -> Option<String> {
        let known = |name: &str| !name.is_empty() && self.outputs.iter().any(|o| o.name == name);
        let playback = playback.filter(|p| known(p));
        if self.auto_output {
            if known(default_sink) {
                return Some(default_sink.to_string());
            }
            if let Some(p) = playback {
                if p != self.output || !known(&self.output) {
                    return Some(p.to_string());
                }
            }
        }
        if known(&self.output) {
            return Some(self.output.clone());
        }
        if let Some(p) = playback {
            return Some(p.to_string());
        }
        if known(default_sink) {
            return Some(default_sink.to_string());
        }
        self.outputs
            .iter()
            .find(|o| o.running)
            .or_else(|| self.outputs.first())
            .map(|o| o.name.clone())
    }

    /// Switch to the next hardware output in the list, wrapping around.
    pub fn cycle_output(&mut self, tx: &mut Tx) {
        if self.outputs.len() < 2 {
            return;
        }
        let current = self
            .outputs
            .iter()
            .position(|o| o.name == self.output)
            .unwrap_or(self.outputs.len() - 1);
        let next = (current + 1) % self.outputs.len();
        let _ = self.switch_output(next, tx);
    }

    pub fn close_output_menu(&mut self, tx: &mut Tx) {
        if self.show_outputs {
            self.show_outputs = false;
            tx.instant();
        }
    }

    /// Switch the equalized playback stream to another hardware output.
    pub fn switch_output(&mut self, i: usize, tx: &mut Tx) -> Result<(), String> {
        let Some(dev) = self.outputs.get(i).cloned() else {
            return Err("no such output device".into());
        };
        if let Some(h) = &self.engine {
            if let Err(e) = h.set_device(&dev.name) {
                let message = format!("Could not switch output: {e}");
                self.error = Some(message.clone());
                return Err(message);
            }
            self.error = None;
            let _ = system::set_default_sink(SINK_NAME);
        }
        self.output = dev.name.clone();
        self.device = dev.name.clone();
        self.action_error = None;
        self.apply_autoload_for(&dev.name);
        self.show_outputs = false;
        tx.instant();
        Ok(())
    }

    pub fn select_output(&mut self, i: usize, tx: &mut Tx) {
        let _ = self.switch_output(i, tx);
    }

    pub fn set_app_volume(&mut self, id: u32, volume: f32, tx: &mut Tx) {
        let v = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 0.0 };
        if let Some(app) = self.apps.iter_mut().find(|a| a.id == id) {
            app.volume = v;
        }
        if self.engine.is_some() {
            let _ = system::set_app_volume(id, v);
        }
        tx.instant();
    }

    pub fn toggle_app_mute(&mut self, id: u32, tx: &mut Tx) {
        let mut next = None;
        if let Some(app) = self.apps.iter_mut().find(|a| a.id == id) {
            app.mute = !app.mute;
            next = Some(app.mute);
        }
        if let (Some(mute), true) = (next, self.engine.is_some()) {
            let _ = system::set_app_mute(id, mute);
        }
        tx.instant();
    }

    pub fn set_view(&mut self, view: Workspace, tx: &mut Tx) {
        if self.view == Workspace::Create && view != Workspace::Create && view != Workspace::Settings {
            self.abandon_new();
        }
        if self.view != view {
            if view == Workspace::Settings {
                self.return_to = self.view;
            }
            self.view = view;
            tx.instant();
        }
    }

    fn begin_new(&mut self) {
        if self.new_backup.is_some() {
            self.view = Workspace::Create;
            return;
        }
        self.new_backup = Some(NewBackup {
            current: self.current,
            preset: self.preset.clone(),
            selected: self.selected,
            last_kind: self.last_kind,
            from: self.view,
        });
        self.current = None;
        self.preset = flat("Flat");
        self.after_preset_change();
        self.new_name = TextEdit::new("");
        self.new_error = None;
        self.new_note = None;
        self.view = Workspace::Create;
    }

    pub fn start_new(&mut self, tx: &mut Tx) {
        if self.view != Workspace::Create {
            self.begin_new();
            tx.instant();
        }
    }

    /// Empty the new-preset draft back to a flat response.
    pub fn new_from_flat(&mut self, tx: &mut Tx) {
        self.current = None;
        self.preset = flat("Flat");
        self.after_preset_change();
        self.new_error = None;
        self.new_note = None;
        tx.instant();
    }

    /// Seed the new-preset draft with the preset that was open before starting.
    pub fn new_copy_current(&mut self, tx: &mut Tx) {
        if let Some(backup) = &self.new_backup {
            self.current = None;
            self.preset = backup.preset.clone();
            self.after_preset_change();
            self.new_error = None;
            self.new_note = None;
            tx.instant();
        }
    }

    /// Ask for a preset JSON file to load into the New preset draft.
    pub fn request_import(&mut self, tx: &mut Tx) {
        self.new_error = None;
        let options = FileDialogOptions {
            title: "Import preset JSON".into(),
            ..Default::default()
        }
        .filter("Preset JSON", &["json"])
        .filter("All files", &["*"]);
        tx.open_file(options, |s: &mut Refect, result: FileDialogResult, tx: &mut Tx| {
            s.finish_import(result, tx)
        });
    }

    fn finish_import(&mut self, result: FileDialogResult, tx: &mut Tx) {
        match result {
            Ok(Some(path)) => self.import_file(&path, tx),
            Ok(None) => {}
            Err(e) => {
                self.new_error = Some(format!("Could not open the file picker: {e}"));
                tx.instant();
            }
        }
    }

    /// Load a JSON preset file into the New preset draft for review and saving.
    pub fn import_file(&mut self, path: &Path, tx: &mut Tx) {
        match presets::read_import(path) {
            Ok(preset) => {
                let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("preset.json");
                let name = preset.name.clone();
                self.current = None;
                self.preset = preset;
                self.after_preset_change();
                self.new_name = TextEdit::new(name.clone());
                self.new_error = None;
                self.new_note = Some(format!(
                    "Imported \"{name}\" from {file}. Review the bands, then Save preset."
                ));
            }
            Err(e) => {
                self.new_note = None;
                self.new_error = Some(format!("Could not import {}: {e}", path.display()));
            }
        }
        tx.instant();
    }

    fn abandon_new(&mut self) {
        if let Some(backup) = self.new_backup.take() {
            self.current = backup.current;
            self.preset = backup.preset;
            self.selected = backup.selected;
            self.last_kind = backup.last_kind;
            self.apply_preset();
            if self.view == Workspace::Create {
                self.view = backup.from;
            }
        }
        self.new_name = TextEdit::new("");
        self.new_error = None;
        self.new_note = None;
    }

    pub fn cancel_new(&mut self, tx: &mut Tx) {
        self.abandon_new();
        if self.view == Workspace::Create {
            self.view = Workspace::Eq;
        }
        tx.instant();
    }

    /// Save the draft into ~/.config/refect/presets and open it as the active preset.
    pub fn save_new(&mut self, tx: &mut Tx) {
        let name = self.new_name.text.trim().to_string();
        if name.is_empty() {
            self.new_error = Some("Give your preset a name first.".into());
            tx.instant();
            return;
        }
        if let Some(other) = self
            .entries
            .iter()
            .find(|e| e.group != presets::Group::Saved && e.preset.name.eq_ignore_ascii_case(&name))
        {
            self.new_error = Some(format!(
                "An {} preset is already named \"{}\". Choose another name.",
                other.group.title(),
                other.preset.name
            ));
            tx.instant();
            return;
        }
        let mut preset = self.preset.clone();
        preset.name = name;
        let preset = presets::normalize(preset);
        match presets::save_preset(&preset) {
            Ok(_) => {
                self.entries = presets::load_library();
                let found = self.entries.iter().position(|e| {
                    e.group == presets::Group::Saved && e.preset.name.eq_ignore_ascii_case(&preset.name)
                });
                match found {
                    Some(i) => {
                        self.new_backup = None;
                        self.new_name = TextEdit::new("");
                        self.new_error = None;
                        self.new_note = None;
                        self.view = Workspace::Eq;
                        self.select_entry(i);
                    }
                    None => self.new_error = Some("Saved preset was not found after rescanning.".into()),
                }
            }
            Err(e) => self.new_error = Some(format!("Could not save preset: {e}")),
        }
        tx.instant();
    }

    /// Overwrite the saved preset the working copy came from with its current edits.
    pub fn update_saved(&mut self, tx: &mut Tx) {
        let Some(i) = self.current else { return };
        let Some(entry) = self.entries.get(i).filter(|e| e.group == Group::Saved).cloned() else { return };
        let mut preset = self.preset.clone();
        preset.name = entry.preset.name.clone();
        let preset = presets::normalize(preset);
        match presets::save_preset(&preset) {
            Ok(_) => {
                self.entries = presets::load_library();
                if let Some(j) = self
                    .entries
                    .iter()
                    .position(|e| e.group == Group::Saved && e.preset.name.eq_ignore_ascii_case(&preset.name))
                {
                    self.current = Some(j);
                    self.preset = self.entries[j].preset.clone();
                    self.after_preset_change();
                }
                self.action_error = None;
            }
            Err(e) => self.action_error = Some(format!("Could not save changes: {e}")),
        }
        tx.instant();
    }

    /// Delete the saved preset that is currently open. Bundled AutoEQ presets stay read-only.
    pub fn delete_current(&mut self, tx: &mut Tx) {
        let Some(i) = self.current else { return };
        let Some(entry) = self.entries.get(i).filter(|e| e.group == Group::Saved).cloned() else { return };
        match presets::delete_saved(&entry.preset.name) {
            Ok(_) => {
                self.entries = presets::load_library();
                if self.autoload.values().any(|p| p.eq_ignore_ascii_case(&entry.preset.name)) {
                    self.autoload.retain(|_, p| !p.eq_ignore_ascii_case(&entry.preset.name));
                    self.save_prefs();
                }
                self.current = None;
                self.preset = flat("Flat");
                self.after_preset_change();
                self.action_error = None;
            }
            Err(e) => self.action_error = Some(format!("Could not delete \"{}\": {e}", entry.preset.name)),
        }
        tx.instant();
    }

    /// Open a New preset draft seeded with the current working copy, ready to save under a new name.
    pub fn duplicate_current(&mut self, tx: &mut Tx) {
        if self.view == Workspace::Create {
            return;
        }
        self.begin_new();
        self.new_copy_current(tx);
        self.new_note = Some("Copied the current sound. Give it a name, then Save preset.".into());
    }

    /// Apply a look preference and persist it when running for real.
    pub fn change_look(&mut self, tx: &mut Tx, f: impl FnOnce(&mut Refect)) {
        f(self);
        self.save_prefs();
        tx.instant();
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode, tx: &mut Tx) {
        if self.theme_mode == mode {
            return;
        }
        self.theme_mode = mode;
        if mode == ThemeMode::Omarchy {
            self.refresh_omarchy();
        }
        self.save_prefs();
        tx.instant();
    }

    pub fn set_accent(&mut self, accent: Accent, tx: &mut Tx) {
        if self.accent != accent {
            self.accent = accent;
            self.save_prefs();
            tx.instant();
        }
    }

    /// Re-read the palette of the theme Omarchy currently has selected.
    pub fn refresh_omarchy(&mut self) {
        self.omarchy = Omarchy::load();
    }

    fn load_prefs(&mut self) {
        let p = prefs::load();
        self.theme_mode = p.theme;
        self.accent = p.accent;
        self.font = p.font;
        self.text_size = p.text_size;
        self.corner = p.corner;
        self.show_grid = p.show_grid;
        self.show_preamp = p.show_preamp;
        self.fill_curve = p.fill_curve;
        self.show_spectrum = p.show_spectrum;
        self.viz = p.viz;
        self.auto_preamp = p.auto_preamp;
        self.autoload = p.autoload;
        self.auto_output = p.auto_output;
        self.preset_filter = p.preset_filter;
        self.preset_sort = p.preset_sort;
        self.preset_compact = p.preset_compact;
        if self.theme_mode == ThemeMode::Omarchy {
            self.refresh_omarchy();
        }
    }

    fn save_prefs(&self) {
        if self.persist {
            prefs::save(&Prefs {
                theme: self.theme_mode,
                accent: self.accent,
                font: self.font,
                text_size: self.text_size,
                corner: self.corner,
                show_grid: self.show_grid,
                show_preamp: self.show_preamp,
                fill_curve: self.fill_curve,
                show_spectrum: self.show_spectrum,
                viz: self.viz,
                auto_preamp: self.auto_preamp,
                autoload: self.autoload.clone(),
                auto_output: self.auto_output,
                preset_filter: self.preset_filter,
                preset_sort: self.preset_sort,
                preset_compact: self.preset_compact,
            });
        }
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab, tx: &mut Tx) {
        if self.settings_tab != tab {
            self.settings_tab = tab;
            tx.instant();
        }
    }

    /// Leave settings for the workspace they were opened from.
    pub fn close_settings(&mut self, tx: &mut Tx) {
        if self.view == Workspace::Settings {
            self.view = self.return_to;
            tx.instant();
        }
    }

    /// True when the working copy differs from the saved preset it came from.
    pub fn is_modified(&self) -> bool {
        self.current
            .and_then(|i| self.entries.get(i))
            .is_some_and(|e| e.preset != self.preset)
    }

    /// Change one band (frequency, gain, Q or type), clamp it to the supported ranges and push it
    /// to the engine. Non-Off kinds are remembered for the band's on/off switch.
    pub fn edit_band(&mut self, i: usize, tx: &mut Tx, f: impl FnOnce(&mut Band)) {
        let Some(slot) = self.preset.bands.get_mut(i) else { return };
        f(slot);
        slot.freq = if slot.freq.is_finite() { slot.freq.clamp(FREQ_RANGE.0, FREQ_RANGE.1) } else { 1_000.0 };
        slot.gain = if slot.gain.is_finite() { slot.gain.clamp(GAIN_RANGE.0, GAIN_RANGE.1) } else { 0.0 };
        slot.q = if slot.q.is_finite() { slot.q.clamp(Q_RANGE.0, Q_RANGE.1) } else { refect_dsp::DEFAULT_Q };
        if slot.kind != BandKind::Off {
            self.last_kind[i] = slot.kind;
        }
        self.push_band(i);
        if self.auto_preamp {
            self.recalc_preamp();
        }
        tx.instant();
    }

    pub fn set_preamp(&mut self, db: f32, tx: &mut Tx) {
        let db = if db.is_finite() { db.clamp(PREAMP_RANGE.0, PREAMP_RANGE.1) } else { 0.0 };
        if self.auto_preamp {
            // A manual preamp move takes over from the automatic trim.
            self.auto_preamp = false;
            self.save_prefs();
        }
        self.preset.preamp = db;
        if let Some(h) = &self.engine {
            h.set_preamp(db);
        }
        tx.instant();
    }

    pub fn set_on(&mut self, i: usize, on: bool, tx: &mut Tx) {
        let kind = self.preset.bands.get(i).map(|b| b.kind).unwrap_or(BandKind::Off);
        if on {
            if kind == BandKind::Off {
                let remembered = self.last_kind.get(i).copied().unwrap_or(BandKind::Peaking);
                let kind = if remembered == BandKind::Off { BandKind::Peaking } else { remembered };
                self.edit_band(i, tx, |b| b.kind = kind);
            }
        } else if kind != BandKind::Off {
            self.edit_band(i, tx, |b| b.kind = BandKind::Off);
        }
    }

    pub fn toggle_bypass(&mut self) {
        self.bypass = !self.bypass;
        if let Some(h) = &self.engine {
            h.set_bypass(self.bypass);
        }
    }

    /// Preamp that puts the loudest point of the current response at 0 dB, like a
    /// clip guard: boosts trim the preamp down, cuts leave it at 0 dB.
    pub fn auto_preamp_target(&self) -> f32 {
        let freqs: Vec<f32> = (0..=200)
            .map(|i| 20.0 * 1000f32.powf(i as f32 / 200.0))
            .collect();
        let mut probe = self.preset.clone();
        probe.preamp = 0.0;
        let peak = response(&probe, &freqs, refect_audio::SAMPLE_RATE as f32)
            .into_iter()
            .fold(f32::NEG_INFINITY, f32::max);
        let target = if peak.is_finite() { -peak.max(0.0) } else { 0.0 };
        round1(target.clamp(PREAMP_RANGE.0, PREAMP_RANGE.1))
    }

    pub fn recalc_preamp(&mut self) {
        let target = self.auto_preamp_target();
        if (self.preset.preamp - target).abs() > 0.05 {
            self.preset.preamp = target;
            if let Some(h) = &self.engine {
                h.set_preamp(target);
            }
        }
    }

    pub fn toggle_auto_preamp(&mut self, tx: &mut Tx) {
        self.auto_preamp = !self.auto_preamp;
        if self.auto_preamp {
            self.recalc_preamp();
        }
        self.save_prefs();
        tx.instant();
    }

    /// Link one output device to a preset name, or remove the link when preset is None.
    pub fn set_autoload(&mut self, output: &str, preset: Option<&str>, tx: &mut Tx) {
        if output.is_empty() {
            return;
        }
        match preset {
            Some(name) if !name.trim().is_empty() => {
                self.autoload.insert(output.to_string(), name.trim().to_string());
            }
            _ => {
                self.autoload.remove(output);
            }
        }
        self.save_prefs();
        tx.instant();
    }

    /// Link the open preset to the current output, the way EasyEffects autoload profiles work.
    pub fn link_current_output(&mut self, tx: &mut Tx) {
        if !self.output.is_empty() {
            let output = self.output.clone();
            let name = self.preset.name.clone();
            self.set_autoload(&output, Some(&name), tx);
        }
    }

    pub fn unlink_current_output(&mut self, tx: &mut Tx) {
        if !self.output.is_empty() {
            let output = self.output.clone();
            self.set_autoload(&output, None, tx);
        }
    }

    /// Remove every output-to-preset autoload link.
    pub fn clear_autoload(&mut self, tx: &mut Tx) {
        if !self.autoload.is_empty() {
            self.autoload.clear();
            self.save_prefs();
            tx.instant();
        }
    }

    /// Load the preset linked to an output when routing moves to or starts on it.
    pub fn apply_autoload_for(&mut self, output: &str) -> bool {
        let Some(name) = self.autoload.get(output).cloned() else { return false };
        if let Some(i) = self.entries.iter().position(|e| e.preset.name == name) {
            self.select_entry(i);
            true
        } else if name.eq_ignore_ascii_case("Flat") {
            self.current = None;
            self.preset = flat("Flat");
            self.after_preset_change();
            true
        } else {
            false
        }
    }

    /// Restore the default look and graph display settings.
    pub fn reset_look(&mut self, tx: &mut Tx) {
        self.change_look(tx, |s| {
            let d = Prefs::defaults();
            s.theme_mode = d.theme;
            s.accent = d.accent;
            s.font = d.font;
            s.text_size = d.text_size;
            s.corner = d.corner;
            s.show_grid = d.show_grid;
            s.show_preamp = d.show_preamp;
            s.fill_curve = d.fill_curve;
            s.show_spectrum = d.show_spectrum;
            s.viz = d.viz;
        });
    }

    /// Re-read the built-in list and the preset folders, keeping the current preset selected.
    pub fn rescan(&mut self, tx: &mut Tx) {
        let prior = self.current.and_then(|i| self.entries.get(i)).map(|e| (e.group, e.preset.name.clone()));
        self.entries = presets::load_library();
        self.current = prior.and_then(|(group, name)| {
            self.entries.iter().position(|e| e.group == group && e.preset.name == name)
        });
        tx.instant();
    }

    pub fn query_text(&self) -> String {
        self.query.text.trim().to_lowercase()
    }

    pub fn matches(&self, e: &Entry) -> bool {
        let q = self.query_text();
        q.is_empty() || e.preset.name.to_lowercase().contains(&q) || e.group.title().to_lowercase().contains(&q)
    }
}

/// The most significant active band (largest |gain|); for a flat preset the band nearest 1 kHz.
fn default_selected(preset: &Preset) -> usize {
    let active = preset
        .bands
        .iter()
        .enumerate()
        .filter(|(_, b)| b.kind != BandKind::Off)
        .max_by(|(_, a), (_, b)| a.gain.abs().total_cmp(&b.gain.abs()));
    if let Some((i, b)) = active {
        if b.gain.abs() >= 0.05 {
            return i;
        }
    }
    preset
        .bands
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (a.freq - 1_000.0).abs().total_cmp(&(b.freq - 1_000.0).abs()))
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn default_last_kind(preset: &Preset) -> [BandKind; BANDS] {
    std::array::from_fn(|i| match preset.bands.get(i).map(|b| b.kind).unwrap_or(BandKind::Off) {
        BandKind::Off => BandKind::Peaking,
        kind => kind,
    })
}

pub fn db_to_norm(db: f32, range: (f32, f32)) -> f32 {
    ((db - range.0) / (range.1 - range.0)).clamp(0.0, 1.0)
}

pub fn norm_to_db(norm: f32, range: (f32, f32)) -> f32 {
    range.0 + norm.clamp(0.0, 1.0) * (range.1 - range.0)
}

/// 20 Hz..20 kHz on a log axis, normalised to 0..1.
pub fn freq_to_norm(freq: f32) -> f32 {
    ((freq / FREQ_RANGE.0).log10() / (FREQ_RANGE.1 / FREQ_RANGE.0).log10()).clamp(0.0, 1.0)
}

pub fn norm_to_freq(norm: f32) -> f32 {
    FREQ_RANGE.0 * 10f32.powf(norm.clamp(0.0, 1.0) * (FREQ_RANGE.1 / FREQ_RANGE.0).log10())
}

/// Q on a log axis, normalised to 0..1.
pub fn q_to_norm(q: f32) -> f32 {
    ((q / Q_RANGE.0).log10() / (Q_RANGE.1 / Q_RANGE.0).log10()).clamp(0.0, 1.0)
}

pub fn norm_to_q(norm: f32) -> f32 {
    Q_RANGE.0 * 10f32.powf(norm.clamp(0.0, 1.0) * (Q_RANGE.1 / Q_RANGE.0).log10())
}

pub fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

pub fn round_freq(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn init() -> Refect {
    let args: Vec<String> = std::env::args().collect();
    let snap = args.iter().any(|a| a == "--snap");
    let no_audio = args.iter().any(|a| a == "--no-audio");
    let real = !snap && !no_audio;
    let mut s = Refect::new(real);
    s.persist = real;
    if real {
        s.load_prefs();
        let output = s.output.clone();
        s.apply_autoload_for(&output);
    }
    if snap {
        // Headless snapshots should not take over the sound card; show what a running engine looks like.
        s.preview_running();
    }
    s
}

/// Refresh the status bar, spectrum and per-app mixer, and answer `refect-cli` requests.
/// While running, the engine is polled at visualizer speed; hardware hotplug events from
/// `system::change_watcher` and a short periodic rescan keep devices and app streams fresh.
fn poll(s: &mut Refect, t: f64, tx: &mut Tx) -> bool {
    let mut changed = ctl::serve(s, tx);
    if s.theme_mode == ThemeMode::Omarchy {
        // Omarchy copies the selected theme into place, so a new selection shows up here.
        let next = Omarchy::load();
        if s.omarchy != next {
            s.omarchy = next;
            changed = true;
        }
        tx.wake_after(Duration::from_millis(1_000));
    }
    let Some(h) = &s.engine else {
        sync_tray(s);
        return changed;
    };
    let spectrum = h.spectrum();
    if spectrum != s.spectrum {
        s.spectrum = spectrum;
        changed = true;
    }
    let Status { state, error, underruns } = h.status();
    changed |= state != s.state || underruns != s.underruns || error != s.error;
    s.state = state;
    s.underruns = underruns;
    s.error = error;
    let event = s.changes.as_ref().map(|counter| {
        let next = counter.load(std::sync::atomic::Ordering::Relaxed);
        let fresh = next != s.seen_change;
        if fresh {
            s.seen_change = next;
        }
        fresh
    }).unwrap_or(false);
    if s.state == STATE_RUNNING && (event || s.last_refresh < 0.0 || t - s.last_refresh >= 0.5) {
        s.last_refresh = t;
        // Read the default sink before resetting it: a hardware sink chosen in the system mixer
        // is how automatic output switching hears about a new device or a profile change.
        let default_before = system::default_sink();
        let mut snap = system::snapshot();
        if !snap.outputs.is_empty() && snap.outputs != s.outputs {
            s.outputs = snap.outputs.clone();
            changed = true;
        }
        // Follow a new hardware default or a moved playback stream while automatic switching is
        // on; otherwise keep the chosen device until it disappears, then fall back to a usable one.
        let next_output = s.next_output(&default_before, snap.playback_sink.as_deref());
        if let Some(next) = next_output {
            if next != s.output {
                if h.device() != next {
                    let _ = h.set_device(&next);
                }
                s.output = next.clone();
                s.device = next.clone();
                s.apply_autoload_for(&next);
                changed = true;
            }
        }
        // Keep the system default on Refect so new app streams are equalized.
        if default_before != SINK_NAME {
            let _ = system::set_default_sink(SINK_NAME);
        }
        // Move any stray real app streams onto Refect, then read their fresh state.
        let stray: Vec<u32> = snap
            .apps
            .iter()
            .filter(|a| a.sink != SINK_NAME)
            .map(|a| a.id)
            .collect();
        if !stray.is_empty() {
            for id in stray {
                let _ = system::move_sink_input(id, SINK_NAME);
            }
            snap = system::snapshot();
            if !snap.outputs.is_empty() && snap.outputs != s.outputs {
                s.outputs = snap.outputs.clone();
                changed = true;
            }
        }
        if snap.apps != s.apps {
            s.apps = snap.apps;
            changed = true;
        }
    }
    match s.state {
        STATE_STARTING => tx.wake_after(Duration::from_millis(100)),
        STATE_RUNNING => {
            let active = s.spectrum.iter().any(|v| *v > 0.006);
            tx.wake_after(Duration::from_millis(if active { 40 } else { 120 }));
        }
        _ => {}
    }
    sync_tray(s);
    changed
}

mod scenes {
    use super::*;
    use rune::TextEdit;

    pub fn hd600(s: &mut Refect) {
        s.select_by_name("Sennheiser HD 600");
    }

    pub fn bass_boost(s: &mut Refect) {
        s.select_by_name("Meze 99 Classics");
    }

    pub fn edited(s: &mut Refect) {
        hd600(s);
        s.preset.bands[0].gain += 1.0;
        s.after_preset_change();
    }

    pub fn bypassed(s: &mut Refect) {
        s.select_by_name("Sennheiser HD 650");
        s.bypass = true;
    }

    pub fn search(s: &mut Refect) {
        hd600(s);
        s.query = TextEdit::new("sony");
    }

    pub fn muted_band(s: &mut Refect) {
        s.select_by_name("Sennheiser HD 600");
        s.selected = 5;
        s.last_kind[5] = BandKind::HighShelf;
        s.preset.bands[5].kind = BandKind::Off;
    }

    pub fn bands(s: &mut Refect) {
        hd600(s);
        s.view = Workspace::Bands;
    }

    pub fn create(s: &mut Refect) {
        hd600(s);
        s.begin_new();
        if let Some(backup) = &s.new_backup {
            s.preset = backup.preset.clone();
        }
        s.preset.bands[2].gain += 2.0;
        s.after_preset_change();
        s.selected = 2;
        s.new_name = TextEdit::new("My HD 600");
    }

    pub fn create_large_mono(s: &mut Refect) {
        create(s);
        s.font = UiFont::Mono;
        s.text_size = TextSize::Large;
        s.corner = CornerStyle::Sharp;
    }

    pub fn settings_large_mono(s: &mut Refect) {
        settings_appearance(s);
        s.font = UiFont::Mono;
        s.text_size = TextSize::Large;
        s.corner = CornerStyle::Sharp;
    }

    pub fn settings(s: &mut Refect) {
        hd600(s);
        s.view = Workspace::Settings;
        s.return_to = Workspace::Eq;
        s.settings_tab = SettingsTab::Audio;
    }

    pub fn settings_appearance(s: &mut Refect) {
        settings(s);
        s.settings_tab = SettingsTab::Appearance;
    }

    pub fn appearance_omarchy(s: &mut Refect) {
        omarchy(s);
        s.view = Workspace::Settings;
        s.return_to = Workspace::Eq;
        s.settings_tab = SettingsTab::Appearance;
    }

    pub fn omarchy(s: &mut Refect) {
        hd600(s);
        s.theme_mode = ThemeMode::Omarchy;
        s.refresh_omarchy();
    }

    pub fn settings_eq(s: &mut Refect) {
        settings(s);
        s.settings_tab = SettingsTab::Equalizer;
    }

    pub fn settings_round(s: &mut Refect) {
        settings_eq(s);
        s.theme_mode = ThemeMode::Dark;
        s.accent = Accent::Blue;
        s.font = UiFont::Poppins;
        s.corner = CornerStyle::Round;
    }

    pub fn settings_presets(s: &mut Refect) {
        settings(s);
        s.settings_tab = SettingsTab::Presets;
    }

    pub fn settings_about(s: &mut Refect) {
        settings(s);
        s.settings_tab = SettingsTab::About;
    }

    /// A demo scene for snapshot checks of the apps mixer and spectrum, without playing audio.
    pub fn playing(s: &mut Refect) {
        hd600(s);
        s.apps = vec![
            AppStream {
                id: 1,
                name: "Firefox".into(),
                detail: "Night Drive — YouTube".into(),
                volume: 0.78,
                mute: false,
                sink: SINK_NAME.into(),
            },
            AppStream {
                id: 2,
                name: "Spotify".into(),
                detail: "Midnight City".into(),
                volume: 0.42,
                mute: true,
                sink: SINK_NAME.into(),
            },
        ];
        s.spectrum = std::array::from_fn(|i| {
            let bump = (-((i as f32 - 8.0) * (i as f32 - 8.0)) / 55.0).exp();
            let ripple = 0.78 + 0.22 * (i as f32 * 1.7).sin();
            (0.12 + 0.78 * bump * ripple).clamp(0.0, 1.0)
        });
    }

    pub fn outputs(s: &mut Refect) {
        hd600(s);
        playing(s);
        s.show_outputs = true;
    }

    pub fn preset_menu(s: &mut Refect) {
        hd600(s);
        s.show_preset_menu = true;
    }

    pub fn preset_used(s: &mut Refect) {
        hd600(s);
        s.autoload.insert("alsa_output.default".into(), "Sennheiser HD 600".into());
        s.preset_filter = PresetFilter::InUse;
        s.show_preset_menu = true;
    }
}

thread_local! {
    /// System tray icon, kept on the UI thread for as long as the app runs.
    static TRAY: std::cell::RefCell<Option<rune::Tray>> = const { std::cell::RefCell::new(None) };
    static TRAY_STATE: std::cell::RefCell<(String, bool)> = const { std::cell::RefCell::new((String::new(), false)) };
}

/// Tray menu: open the window, toggle bypass, or quit Refect.
fn tray_menu(bypassed: bool) -> Vec<rune::TrayItem> {
    vec![
        rune::TrayItem::action("open", "Open Refect"),
        rune::TrayItem::action("bypass", if bypassed { "Turn bypass off" } else { "Bypass equalizer" }),
        rune::TrayItem::Separator,
        rune::TrayItem::action("quit", "Quit Refect"),
    ]
}

fn tray_spec(bypassed: bool) -> rune::TraySpec {
    const PIXELS: &[u8] = include_bytes!("../assets/icons/refect/refect-tray-32.rgba");
    let icon = rune::TrayIcon::rgba(32, 32, PIXELS.to_vec());
    rune::TraySpec::new("refect", "Refect", icon)
        .tooltip("Refect equalizer")
        .menu(tray_menu(bypassed))
}

/// Install the tray icon; clicks open the window or run the bypass/quit actions.
fn start_tray(handle: rune::AppHandle<Refect>) -> Result<(), String> {
    let tray = rune::Tray::new(tray_spec(false), move |event| match event {
        rune::TrayEvent::Activate { token } => match token {
            Some(token) => handle.activate(token),
            None => handle.open(),
        },
        rune::TrayEvent::Menu(id) => match id.as_str() {
            "open" => handle.open(),
            "bypass" => handle.update(|s, tx| {
                s.toggle_bypass();
                tx.instant();
            }),
            "quit" => handle.quit(),
            _ => {}
        },
        _ => {}
    })
    .map_err(|e| e.to_string())?;
    TRAY.with(|t| *t.borrow_mut() = Some(tray));
    Ok(())
}

/// Keep the tray tooltip and bypass menu label in step with the window.
fn sync_tray(s: &Refect) {
    let changed = TRAY_STATE.with(|st| {
        let mut st = st.borrow_mut();
        if st.0 == s.preset.name && st.1 == s.bypass {
            false
        } else {
            st.0 = s.preset.name.clone();
            st.1 = s.bypass;
            true
        }
    });
    if !changed {
        return;
    }
    let tooltip = format!(
        "Refect — {} ({})",
        s.preset.name,
        if s.bypass { "bypassed" } else { "on" }
    );
    TRAY.with(|t| {
        if let Some(tray) = t.borrow().as_ref() {
            tray.set_tooltip(tooltip);
            tray.set_menu(tray_menu(s.bypass));
        }
    });
}

fn main() {
    rune::set_app_id("refect");
    let _ = rune::set_app_icon(include_bytes!("../assets/icons/refect/refect-256.png").to_vec());
    let app = rune::App::new(AppSpec::<Refect> {
        scenes: &[
            ("flat", |_| {}),
            ("hd600", scenes::hd600),
            ("bass-boost", scenes::bass_boost),
            ("edited", scenes::edited),
            ("bypassed", scenes::bypassed),
            ("search", scenes::search),
            ("muted-band", scenes::muted_band),
            ("bands", scenes::bands),
            ("create", scenes::create),
            ("settings", scenes::settings),
            ("settings-appearance", scenes::settings_appearance),
            ("create-large-mono", scenes::create_large_mono),
            ("settings-large-mono", scenes::settings_large_mono),
            ("settings-round", scenes::settings_round),
            ("appearance-omarchy", scenes::appearance_omarchy),
            ("omarchy", scenes::omarchy),
            ("settings-eq", scenes::settings_eq),
            ("settings-presets", scenes::settings_presets),
            ("settings-about", scenes::settings_about),
            ("playing", scenes::playing),
            ("outputs", scenes::outputs),
            ("preset-menu", scenes::preset_menu),
            ("preset-used", scenes::preset_used),
        ],
        min_size: Some((1000.0, 640.0)),
        poll: Some(poll),
        ..AppSpec::new("Refect", (1120.0, 740.0), init, view::view)
    })
    .keep_running();
    if !rune::is_headless() {
        if let Err(e) = start_tray(app.handle()) {
            eprintln!("refect: system tray unavailable: {e}");
        }
    }
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    fn app() -> Runtime<Refect> {
        let mut rt = Runtime::new(Refect::new(false), view::view, (1120.0, 740.0), Env { system_dark: true, scale: 1.0 });
        // First frame lays the window out; layout reads (curve plot, inspector sliders) settle in it.
        rt.frame(0.0);
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<Refect>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    fn idx(rt: &Runtime<Refect>, name: &str) -> usize {
        rt.state.entries.iter().position(|e| e.preset.name == name).unwrap_or_else(|| panic!("no preset {name}"))
    }

    #[test]
    fn the_layout_has_every_region_and_starts_from_the_flat_equalizer() {
        let rt = app();
        for key in [
            "dock",
            "sidebar",
            "preset-list",
            "preset-search",
            "curve-card",
            "plot",
            "viz",
            "faders",
            "preamp",
            "fader-0",
            "fader-9",
            "apps-card",
            "apps-empty",
            "output-switch",
            "sidebar-foot",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert!(rt.find("inspector").is_none(), "band detail lives in the bands workspace");
        assert_eq!(rt.state.preset.name, "Flat");
        assert_eq!(rt.state.current, None, "no built-in preset is selected at startup");
        assert_eq!(rt.state.preset.bands.len(), BANDS);
        assert!(rt.find("group-builtin").is_none(), "built-in preset group is gone");
        assert!(rt.find("group-easyeffects").is_none(), "EasyEffects preset group is gone");
        assert!(rt.find("dock-new").is_some(), "the New preset tab is in the dock");
    }

    #[test]
    fn clicking_a_preset_loads_it_and_selects_its_biggest_correction() {
        let mut rt = app();
        let i = idx(&rt, "Sennheiser HD 600");
        click(&mut rt, &format!("preset-{i}"));
        assert_eq!(rt.state.current, Some(i));
        assert_eq!(rt.state.preset.name, "Sennheiser HD 600");
        assert!((rt.state.preset.preamp + 6.3).abs() < 1e-4);
        assert_eq!(rt.state.preset.bands.len(), 10);
        // HD 600's strongest filter is its +6.5 dB low shelf at 105 Hz in band 0.
        assert_eq!(rt.state.selected, 0);
        assert!((rt.state.preset.bands[0].gain - 6.5).abs() < 1e-4);
        assert_eq!(rt.state.preset.bands[0].kind, BandKind::LowShelf);
        // The band overview now carries the detail inspector, editing that band.
        click(&mut rt, "dock-bands");
        assert_eq!(rt.state.view, Workspace::Bands);
        assert!(rt.find("inspector").is_some());
        let (x, y) = rt.find("insp-slider-gain").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x - 15.0, y);
        rt.pointer_up(x - 15.0, y);
        rt.frame(0.0);
        assert!(rt.state.preset.bands[0].gain < 6.5, "dragging the gain slider left lowers gain: {}", rt.state.preset.bands[0].gain);
        // Reset brings the preset's own values back.
        rt.update(|s, tx| s.reset_preset(tx));
        rt.frame(0.0);
        assert!((rt.state.preset.bands[0].gain - 6.5).abs() < 1e-4);
    }

    #[test]
    fn typing_in_search_filters_the_preset_list_by_name_and_group() {
        let mut rt = app();
        let hd600 = idx(&rt, "Sennheiser HD 600");
        let other = idx(&rt, "AKG K371");
        let (x, y) = rt.find("preset-search").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.paste("hd 6");
        rt.frame(0.0);
        assert_eq!(rt.state.query.text, "hd 6");
        assert!(rt.find(&format!("preset-{hd600}")).is_some(), "HD 600 should match");
        assert!(rt.find(&format!("preset-{other}")).is_none(), "AKG K371 should be filtered out");
        // Group names match too.
        rt.update(|s, _| s.query = TextEdit::new("autoeq"));
        rt.frame(0.0);
        assert!(rt.find(&format!("preset-{hd600}")).is_some());
        assert!(rt.find(&format!("preset-{other}")).is_some());
        // No match shows the empty state.
        rt.update(|s, _| s.query = TextEdit::new("zzzz-no-such-preset"));
        rt.frame(0.0);
        assert!(rt.find("no-matches").is_some());
    }

    #[test]
    fn dragging_a_fader_changes_that_band_gain_and_selects_it() {
        let mut rt = app();
        let (x, y) = rt.find("fader-5").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x, y - 25.0);
        rt.pointer_up(x, y - 25.0);
        rt.frame(0.0);
        assert_eq!(rt.state.selected, 5);
        // 25 pt up a 100 pt travel across 48 dB is +12 dB.
        assert!((rt.state.preset.bands[5].gain - 12.0).abs() < 0.2, "{}", rt.state.preset.bands[5].gain);
        // Escape during a drag puts the original gain back.
        rt.pointer_down(x, y);
        rt.pointer_move(x, y + 20.0);
        rt.frame(1.0 / 60.0);
        let mid = rt.state.preset.bands[5].gain;
        assert!(mid < 12.0, "dragging down lowered gain to {mid}");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!((rt.state.preset.bands[5].gain - 12.0).abs() < 0.2, "cancel restores {}", rt.state.preset.bands[5].gain);
        rt.pointer_up(x, y + 20.0);
        rt.frame(0.0);
        assert!((rt.state.preset.bands[5].gain - 12.0).abs() < 0.2);
    }

    #[test]
    fn double_clicking_a_fader_resets_its_band_to_zero() {
        let mut rt = app();
        rt.update(|s, tx| s.edit_band(2, tx, |b| b.gain = 6.0));
        rt.frame(0.0);
        let (x, y) = rt.find("fader-2").unwrap();
        // Double-click off-centre: the single-click jump would leave a non-zero gain, the double press zeroes it.
        let (px, py) = (x, y - 22.0);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(0.05);
        assert!(rt.state.preset.bands[2].gain > 6.0, "first click jumped to {}", rt.state.preset.bands[2].gain);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(0.05);
        assert_eq!(rt.state.preset.bands[2].gain, 0.0);
    }

    #[test]
    fn dragging_the_preamp_fader_changes_preamp() {
        let mut rt = app();
        let (x, y) = rt.find("preamp").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x, y + 20.0);
        rt.pointer_up(x, y + 20.0);
        rt.frame(0.0);
        // Knob travel is 100 pt for 48 dB; 20 pt down is -9.6 dB.
        assert!((rt.state.preset.preamp + 9.6).abs() < 0.3, "{}", rt.state.preset.preamp);
    }

    #[test]
    fn dragging_the_curve_moves_the_nearest_band_and_cancel_restores_it() {
        let mut rt = app();
        let (rect, _) = rt.presented("plot").expect("plot is laid out");
        let [px, py, pw, ph] = rect;
        let band = rt.state.preset.bands[5].clone();
        let bx = px + freq_to_norm(band.freq) * pw;
        let by = py + (1.0 - (band.gain.clamp(-18.0, 18.0) + 18.0) / 36.0) * ph;
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        assert_eq!(rt.state.selected, 5, "pressing a handle selects its band");
        rt.pointer_move(bx + 0.08 * pw, by - ph / 6.0);
        rt.frame(0.0);
        let moved = rt.state.preset.bands[5].clone();
        assert!(moved.freq > band.freq, "right moves frequency up: {} -> {}", band.freq, moved.freq);
        assert!(moved.gain > 4.0, "up raises gain: {}", moved.gain);
        // Escape cancels the drag.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.preset.bands[5].freq, band.freq);
        assert_eq!(rt.state.preset.bands[5].gain, band.gain);
        rt.pointer_up(bx + 0.08 * pw, by - ph / 6.0);
        rt.frame(0.0);
        assert_eq!(rt.state.preset.bands[5].gain, band.gain);
    }

    #[test]
    fn inspector_chips_and_switch_change_the_selected_bands_type() {
        let mut rt = app();
        click(&mut rt, "dock-bands");
        rt.update(|s, _| s.selected = 3);
        rt.frame(0.0);
        click(&mut rt, "chip-hishelf");
        assert_eq!(rt.state.preset.bands[3].kind, BandKind::HighShelf);
        click(&mut rt, "band-on");
        assert_eq!(rt.state.preset.bands[3].kind, BandKind::Off, "the switch turns the band off");
        click(&mut rt, "band-on");
        assert_eq!(rt.state.preset.bands[3].kind, BandKind::HighShelf, "and restores the last type");
        click(&mut rt, "chip-lowpass");
        assert_eq!(rt.state.preset.bands[3].kind, BandKind::LowPass);
        assert_eq!(rt.state.selected, 3);
    }

    #[test]
    fn inspector_sliders_edit_frequency_gain_and_q() {
        let mut rt = app();
        click(&mut rt, "dock-bands");
        rt.update(|s, _| s.selected = 5);
        rt.frame(0.0);
        let before = rt.state.preset.bands[5].clone();
        assert_eq!(before.freq, 1000.0);

        let (x, y) = rt.find("insp-slider-freq").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 20.0, y);
        rt.pointer_up(x + 20.0, y);
        rt.frame(0.0);
        assert!(rt.state.preset.bands[5].freq > 1200.0, "freq {}", rt.state.preset.bands[5].freq);
        assert!(rt.state.preset.bands[5].freq <= 20_000.0);

        let (x, y) = rt.find("insp-slider-gain").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 30.0, y);
        rt.pointer_up(x + 30.0, y);
        rt.frame(0.0);
        assert!(rt.state.preset.bands[5].gain > 9.0, "gain {}", rt.state.preset.bands[5].gain);

        let (x, y) = rt.find("insp-slider-q").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 2_000.0, y);
        rt.pointer_up(x + 2_000.0, y);
        rt.frame(0.0);
        assert!((rt.state.preset.bands[5].q - Q_RANGE.1).abs() < 1e-3, "q {}", rt.state.preset.bands[5].q);
        // The curve and fader readouts update from the same state; the band is still selected.
        assert_eq!(rt.state.selected, 5);
    }

    #[test]
    fn top_bar_bypass_animates_status_and_reset_work() {
        let mut rt = app();
        let i = idx(&rt, "Sennheiser HD 650");
        click(&mut rt, &format!("preset-{i}"));
        assert!(!rt.state.bypass);
        assert!(rt.find("top-bypass").is_some(), "bypass lives in the top bar");
        assert!(rt.find("top-bypass-on").is_some());
        assert!(rt.find("dock-bypass").is_none(), "dock power button is gone");
        assert!(rt.find("dock-reset").is_none(), "dock reset icon is gone");
        assert!(rt.find("flag-bypassed").is_none(), "bypass status is not a title flag");
        click(&mut rt, "top-bypass");
        assert!(rt.state.bypass);
        assert!(rt.find("top-bypass-bypassed").is_some());
        click(&mut rt, "top-bypass");
        assert!(!rt.state.bypass);
        assert!(rt.find("top-bypass-on").is_some());
        // Reset does nothing while the preset is unedited.
        rt.update(|s, tx| s.reset_preset(tx));
        assert!(!rt.state.is_modified());
        rt.update(|s, tx| s.edit_band(0, tx, |b| b.gain = 1.0));
        rt.frame(0.0);
        assert!(rt.state.is_modified());
        rt.update(|s, tx| s.reset_preset(tx));
        rt.frame(0.0);
        assert!((rt.state.preset.bands[0].gain - 6.4).abs() < 1e-4, "{}", rt.state.preset.bands[0].gain);
    }

    #[test]
    fn dock_switches_workspaces_and_bands_open_in_the_equalizer() {
        let mut rt = app();
        click(&mut rt, "dock-bands");
        assert_eq!(rt.state.view, Workspace::Bands);
        assert!(rt.find("bands-panel").is_some());
        // Clicking a band row selects it and goes back to the equalizer.
        let i = idx(&rt, "Sennheiser HD 600");
        click(&mut rt, &format!("preset-{i}"));
        click(&mut rt, "dock-bands");
        click(&mut rt, "band-row-3");
        assert_eq!(rt.state.view, Workspace::Bands, "band detail stays in the bands workspace");
        assert_eq!(rt.state.selected, 3);
        assert!(rt.find("inspector").is_some());
        // Equalizer dock tile returns to the clean equalizer screen.
        click(&mut rt, "dock-eq");
        assert_eq!(rt.state.view, Workspace::Eq);
        assert!(rt.find("inspector").is_none());
        assert!(rt.find("apps-card").is_some());
    }

    #[test]
    fn apps_card_mutes_and_turns_down_an_app() {
        let mut rt = app();
        rt.update(|s, _| {
            s.apps = vec![AppStream {
                id: 7,
                name: "Firefox".into(),
                detail: "Night Drive — YouTube".into(),
                volume: 0.5,
                mute: false,
                sink: SINK_NAME.into(),
            }];
        });
        rt.frame(0.0);
        rt.frame(0.2);
        assert!(rt.find("apps-empty").is_none());
        click(&mut rt, "app-mute-7");
        assert!(rt.state.apps[0].mute);
        click(&mut rt, "app-mute-7");
        assert!(!rt.state.apps[0].mute);

        let (x, y) = rt.find("app-vol-7").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x + 40.0, y);
        rt.pointer_up(x + 40.0, y);
        rt.frame(0.0);
        assert!(rt.state.apps[0].volume > 0.7, "volume {}", rt.state.apps[0].volume);
        // Escape during a drag restores the starting volume.
        rt.pointer_down(x, y);
        rt.pointer_move(x - 30.0, y);
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x - 30.0, y);
        rt.frame(0.0);
        assert!((rt.state.apps[0].volume - 0.83).abs() < 0.12, "cancel restores {}", rt.state.apps[0].volume);
    }

    #[test]
    fn output_switcher_lists_and_selects_devices() {
        let mut rt = app();
        rt.update(|s, _| {
            s.outputs = vec![
                OutputDevice {
                    name: "speaker".into(),
                    label: "Built-in Speaker".into(),
                    detail: "Speakers".into(),
                    running: true,
                },
                OutputDevice {
                    name: "hdmi".into(),
                    label: "HDMI 1".into(),
                    detail: "HDMI".into(),
                    running: false,
                },
            ];
            s.output = "speaker".into();
            s.device = "speaker".into();
        });
        rt.frame(0.0);
        assert_eq!(rt.state.output, "speaker");
        click(&mut rt, "output-switch");
        assert!(rt.state.show_outputs);
        assert!(rt.find("output-device-0").is_some());
        assert!(rt.find("output-device-1").is_some());
        click(&mut rt, "output-device-1");
        assert_eq!(rt.state.output, "hdmi");
        assert_eq!(rt.state.device, "hdmi");
        assert!(!rt.state.show_outputs);
        assert!(rt.find("output-menu").is_none());
        // Opening and closing with Done leaves the selection untouched.
        click(&mut rt, "output-switch");
        click(&mut rt, "output-menu-close");
        assert!(!rt.state.show_outputs);
        assert_eq!(rt.state.output, "hdmi");
    }

    #[test]
    fn settings_page_switches_sections_and_applies_preferences() {
        let mut rt = app();
        click(&mut rt, "dock-settings");
        assert_eq!(rt.state.view, Workspace::Settings);
        assert!(rt.find("settings-pane").is_some());
        assert!(rt.find("sidebar").is_none(), "settings take over the preset sidebar");
        assert_eq!(rt.state.settings_tab, SettingsTab::Audio);
        assert!(rt.find("setting-bypass").is_some());
        click(&mut rt, "setting-bypass");
        assert!(rt.state.bypass, "the settings switch mirrors the top-bar bypass control");
        // Equalizer display preferences.
        click(&mut rt, "settings-tab-equalizer");
        assert_eq!(rt.state.settings_tab, SettingsTab::Equalizer);
        for key in ["setting-grid", "setting-preamp-line", "setting-curve-fill"] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        click(&mut rt, "setting-grid");
        assert!(!rt.state.show_grid);
        click(&mut rt, "setting-preamp-line");
        assert!(!rt.state.show_preamp);
        click(&mut rt, "setting-curve-fill");
        assert!(!rt.state.fill_curve);
        click(&mut rt, "setting-spectrum");
        assert!(!rt.state.show_spectrum);
        click(&mut rt, "setting-spectrum");
        assert!(rt.state.show_spectrum);
        for key in ["setting-viz-bars", "setting-viz-line", "setting-viz-mirror"] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        click(&mut rt, "setting-viz-line");
        assert_eq!(rt.state.viz, VizStyle::Line);
        click(&mut rt, "setting-viz-mirror");
        assert_eq!(rt.state.viz, VizStyle::Mirror);
        // Presets rescan action and editable counts.
        click(&mut rt, "settings-tab-presets");
        assert_eq!(rt.state.settings_tab, SettingsTab::Presets);
        let before = rt.state.entries.len();
        click(&mut rt, "setting-rescan");
        assert!(before > 0 && rt.state.entries.len() > 0, "rescan keeps the library");
        assert!(rt.state.entries.iter().any(|e| e.preset.name == "Sennheiser HD 600"));
        click(&mut rt, "settings-tab-about");
        assert_eq!(rt.state.settings_tab, SettingsTab::About);
        // Back returns to whichever workspace opened settings.
        click(&mut rt, "settings-back");
        assert_eq!(rt.state.view, Workspace::Eq);
        assert!(rt.find("sidebar").is_some());
        click(&mut rt, "dock-bands");
        click(&mut rt, "dock-settings");
        click(&mut rt, "settings-back");
        assert_eq!(rt.state.view, Workspace::Bands);
    }

    #[test]
    fn appearance_settings_switch_theme_and_accent() {
        let mut rt = app();
        click(&mut rt, "dock-settings");
        click(&mut rt, "settings-tab-appearance");
        assert_eq!(rt.state.settings_tab, SettingsTab::Appearance);
        for key in [
            "setting-theme-system",
            "setting-theme-dark",
            "setting-theme-light",
            "setting-theme-omarchy",
            "setting-accent-amber",
            "setting-accent-blue",
            "setting-accent-teal",
            "setting-accent-rose",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert_eq!(rt.state.theme_mode, ThemeMode::System);
        click(&mut rt, "setting-theme-light");
        assert_eq!(rt.state.theme_mode, ThemeMode::Light);
        click(&mut rt, "setting-theme-dark");
        assert_eq!(rt.state.theme_mode, ThemeMode::Dark);
        click(&mut rt, "setting-accent-blue");
        assert_eq!(rt.state.accent, Accent::Blue);
        click(&mut rt, "setting-accent-rose");
        assert_eq!(rt.state.accent, Accent::Rose);
        // Omarchy replaces the accent swatches with the theme's own accent.
        click(&mut rt, "setting-theme-omarchy");
        assert_eq!(rt.state.theme_mode, ThemeMode::Omarchy);
        assert!(rt.find("setting-accent-blue").is_none());
        if rt.state.omarchy.is_some() {
            assert!(rt.find("setting-omarchy-reload").is_some());
        } else {
            assert!(rt.find("setting-omarchy-status").is_some());
        }
        // Tests run with persist off, so they never touch the user's settings file.
        assert!(!rt.state.persist);
    }

    #[test]
    fn rescan_keeps_the_selected_preset() {
        let mut rt = app();
        let i = idx(&rt, "Sennheiser HD 600");
        click(&mut rt, &format!("preset-{i}"));
        rt.update(|s, tx| s.rescan(tx));
        rt.frame(0.0);
        assert_eq!(rt.state.current.map(|i| rt.state.entries[i].preset.name.clone()).as_deref(), Some("Sennheiser HD 600"));
        assert_eq!(rt.state.preset.name, "Sennheiser HD 600");
    }

    #[test]
    fn new_preset_tab_drafts_from_current_or_flat_and_cancel_restores() {
        let mut rt = app();
        let hd = idx(&rt, "Sennheiser HD 600");
        click(&mut rt, &format!("preset-{hd}"));
        let before = rt.state.preset.clone();
        click(&mut rt, "dock-new");
        assert_eq!(rt.state.view, Workspace::Create);
        assert!(rt.find("create-bar").is_some());
        assert!(rt.find("new-name").is_some());
        assert!(rt.find("new-save").is_some());
        assert!(rt.find("faders").is_some());
        assert!(rt.find("apps-card").is_none());
        assert_eq!(rt.state.current, None, "the draft is not a saved entry yet");
        assert!(rt.state.preset.bands.iter().all(|b| b.gain == 0.0));
        // Copy current seeds the draft with the preset that was open before.
        click(&mut rt, "new-copy");
        assert_eq!(rt.state.preset.bands, before.bands);
        assert_eq!(rt.state.current, None);
        // Start flat empties the draft again without touching the saved preset.
        click(&mut rt, "new-flat");
        assert!(rt.state.preset.bands.iter().all(|b| b.gain == 0.0));
        rt.update(|s, tx| s.edit_band(1, tx, |b| b.gain = 3.0));
        rt.frame(0.0);
        // Saving without a name reports an error and stays on the tab.
        click(&mut rt, "new-save");
        assert_eq!(rt.state.view, Workspace::Create);
        assert!(rt.find("new-error").is_some());
        // Reusing an AutoEQ name is refused inline.
        let (x, y) = rt.find("new-name").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.paste("Sennheiser HD 600");
        rt.frame(0.0);
        assert_eq!(rt.state.new_name.text, "Sennheiser HD 600");
        click(&mut rt, "new-save");
        assert_eq!(rt.state.view, Workspace::Create);
        assert!(rt.state.new_error.as_deref().unwrap_or("").contains("AutoEQ"));
        // Cancel discards the draft and restores the preset that was open before.
        click(&mut rt, "new-cancel");
        assert_eq!(rt.state.view, Workspace::Eq);
        assert_eq!(rt.state.current, Some(hd));
        assert_eq!(rt.state.preset, before);
    }

    #[test]
    fn new_preset_tab_saves_a_named_draft_to_my_presets() {
        let mut rt = app();
        click(&mut rt, "dock-new");
        rt.update(|s, tx| {
            s.edit_band(0, tx, |b| {
                b.kind = BandKind::LowShelf;
                b.gain = 4.0;
            })
        });
        rt.frame(0.0);
        let name = format!("UI Draft Test {}", std::process::id());
        let (x, y) = rt.find("new-name").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.paste(&name);
        rt.frame(0.0);
        assert_eq!(rt.state.new_name.text, name);
        click(&mut rt, "new-save");
        let saved = rt
            .state
            .entries
            .iter()
            .find(|e| e.preset.name == name)
            .expect("saved preset appears in the library");
        assert_eq!(saved.group, presets::Group::Saved);
        assert_eq!(rt.state.view, Workspace::Eq);
        assert_eq!(
            rt.state.current.and_then(|i| rt.state.entries.get(i)).map(|e| e.preset.name.as_str()),
            Some(name.as_str())
        );
        assert_eq!(rt.state.preset.name, name);
        assert_eq!(rt.state.preset.bands[0].kind, BandKind::LowShelf);
        assert!((rt.state.preset.bands[0].gain - 4.0).abs() < 1e-4);
        assert!(rt.find("group-saved").is_some(), "saved preset is listed under My presets");
        let _ = presets::delete_saved(&name);
    }

    #[test]
    fn appearance_settings_choose_font_size_and_corner_style() {
        let mut rt = app();
        click(&mut rt, "dock-settings");
        click(&mut rt, "settings-tab-appearance");
        for key in [
            "setting-font-sans",
            "setting-font-poppins",
            "setting-font-noto",
            "setting-font-mono",
            "setting-text-size-small",
            "setting-text-size-default",
            "setting-text-size-large",
            "setting-corner-sharp",
            "setting-corner-default",
            "setting-corner-round",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert_eq!(rt.state.font, UiFont::Sans);
        click(&mut rt, "setting-font-poppins");
        assert_eq!(rt.state.font, UiFont::Poppins);
        click(&mut rt, "setting-font-mono");
        assert_eq!(rt.state.font, UiFont::Mono);
        click(&mut rt, "setting-text-size-large");
        assert_eq!(rt.state.text_size, TextSize::Large);
        click(&mut rt, "setting-text-size-small");
        assert_eq!(rt.state.text_size, TextSize::Small);
        click(&mut rt, "setting-corner-round");
        assert_eq!(rt.state.corner, CornerStyle::Round);
        click(&mut rt, "setting-corner-sharp");
        assert_eq!(rt.state.corner, CornerStyle::Sharp);
        assert!(!rt.state.persist);
    }

    #[test]
    fn switch_knob_is_fully_round_only_in_round_style() {
        assert_eq!(view::knob_radius(14.0, CornerStyle::Round), 7.0);
        assert!(view::knob_radius(14.0, CornerStyle::Sharp) < 4.0);
        assert_eq!(view::knob_radius(14.0, CornerStyle::Default), 4.0);
    }

    #[test]
    fn auto_preamp_trims_the_loudest_response_peak_and_settings_toggle_it() {
        let mut rt = app();
        let hd = idx(&rt, "Sennheiser HD 600");
        click(&mut rt, &format!("preset-{hd}"));
        let peak = rt.state.auto_preamp_target();
        assert!(peak < -5.0 && peak > -8.0, "HD 600 target {peak}");
        click(&mut rt, "dock-settings");
        click(&mut rt, "settings-tab-equalizer");
        assert!(rt.find("setting-auto-preamp").is_some());
        assert!(!rt.state.auto_preamp);
        click(&mut rt, "setting-auto-preamp");
        assert!(rt.state.auto_preamp);
        assert!((rt.state.preset.preamp - peak).abs() < 0.11, "preamp {} target {peak}", rt.state.preset.preamp);
        // Editing the response recomputes the guard.
        rt.update(|s, tx| s.edit_band(0, tx, |b| b.gain = 12.0));
        rt.frame(0.0);
        let target = rt.state.auto_preamp_target();
        assert!((rt.state.preset.preamp - target).abs() < 0.11, "preamp {} target {}", rt.state.preset.preamp, target);
        // A manual preamp move turns auto mode back off.
        click(&mut rt, "settings-tab-equalizer");
        let (x, y) = rt.find("setting-auto-preamp").unwrap();
        assert!(x > 0.0 || y > 0.0);
        rt.update(|s, tx| s.set_preamp(1.0, tx));
        rt.frame(0.0);
        assert!(!rt.state.auto_preamp);
        assert!((rt.state.preset.preamp - 1.0).abs() < 1e-4);
    }

    #[test]
    fn autoload_links_current_output_and_applies_when_switching_outputs() {
        let mut rt = app();
        rt.update(|s, _| {
            s.outputs = vec![
                OutputDevice { name: "speaker".into(), label: "Built-in Speaker".into(), detail: "Speakers".into(), running: true },
                OutputDevice { name: "hdmi".into(), label: "HDMI 1".into(), detail: "HDMI".into(), running: true },
            ];
            s.output = "speaker".into();
            s.device = "speaker".into();
        });
        rt.frame(0.0);
        let hd = idx(&rt, "Sennheiser HD 600");
        click(&mut rt, &format!("preset-{hd}"));
        click(&mut rt, "dock-settings");
        click(&mut rt, "settings-tab-presets");
        assert!(rt.find("setting-autoload").is_some());
        click(&mut rt, "setting-autoload");
        assert_eq!(rt.state.autoload.get("speaker").map(String::as_str), Some("Sennheiser HD 600"));
        // The same switch turns autoload off again for the current output.
        click(&mut rt, "setting-autoload");
        assert!(rt.state.autoload.is_empty());
        click(&mut rt, "setting-autoload");
        assert_eq!(rt.state.autoload.get("speaker").map(String::as_str), Some("Sennheiser HD 600"));
        // Selecting another preset leaves the link, and switching to speaker applies it.
        let akg = idx(&rt, "AKG K371");
        click(&mut rt, "dock-eq");
        click(&mut rt, &format!("preset-{akg}"));
        rt.update(|s, tx| { s.switch_output(1, tx).unwrap(); });
        rt.frame(0.0);
        rt.update(|s, tx| { s.switch_output(0, tx).unwrap(); });
        rt.frame(0.0);
        assert_eq!(rt.state.preset.name, "Sennheiser HD 600");
        // Unlink removes just the current output's link; clear removes all.
        rt.update(|s, tx| s.unlink_current_output(tx));
        assert!(rt.state.autoload.is_empty());
        rt.update(|s, tx| s.set_autoload("speaker", Some("Sennheiser HD 600"), tx));
        rt.update(|s, tx| s.set_autoload("hdmi", Some("AKG K371"), tx));
        rt.update(|s, tx| s.clear_autoload(tx));
        assert!(rt.state.autoload.is_empty());
    }

    #[test]
    fn settings_reset_appearance_restores_defaults() {
        let mut rt = app();
        click(&mut rt, "dock-settings");
        click(&mut rt, "settings-tab-appearance");
        click(&mut rt, "setting-font-mono");
        click(&mut rt, "setting-text-size-large");
        click(&mut rt, "setting-corner-round");
        click(&mut rt, "setting-accent-amber");
        click(&mut rt, "settings-tab-equalizer");
        click(&mut rt, "setting-grid");
        click(&mut rt, "settings-tab-appearance");
        assert!(rt.find("setting-reset-look").is_some());
        click(&mut rt, "setting-reset-look");
        assert_eq!(rt.state.font, UiFont::Sans);
        assert_eq!(rt.state.text_size, TextSize::Default);
        assert_eq!(rt.state.corner, CornerStyle::Default);
        assert_eq!(rt.state.accent, Accent::default());
        assert!(rt.state.show_grid);
    }

    #[test]
    fn new_preset_tab_imports_a_json_file_into_the_draft() {
        let mut rt = app();
        let dir = std::env::temp_dir();
        let name = format!("Imported Warmth {}", std::process::id());
        let good = dir.join(format!("refect-import-{}.json", std::process::id()));
        let bad = dir.join(format!("refect-import-bad-{}.json", std::process::id()));
        std::fs::write(
            &good,
            format!(
                r#"{{"name":"{}","preamp":-2.0,"bands":[{{"freq":105.0,"gain":4.5,"q":0.7,"kind":"LowShelf"}}]}}"#,
                name
            ),
        )
        .unwrap();
        std::fs::write(&bad, "{ nope").unwrap();

        click(&mut rt, "dock-new");
        click(&mut rt, "new-import");
        let (kind, options) = rt.file_dialog().expect("import opens a file picker");
        assert_eq!(kind, rune::FileDialogKind::Open);
        assert!(options.title.to_lowercase().contains("import"));
        assert!(options.filters.iter().any(|(_, exts)| exts.iter().any(|e| e == "json")));
        rt.resolve_file_dialog(Some(good.clone())).unwrap();
        rt.frame(0.0);
        rt.frame(0.0);
        assert_eq!(rt.state.preset.name, name);
        assert_eq!(rt.state.preset.bands.len(), BANDS);
        assert_eq!(rt.state.preset.bands[0].kind, BandKind::LowShelf);
        assert!((rt.state.preset.bands[0].gain - 4.5).abs() < 1e-4);
        assert!((rt.state.preset.preamp + 2.0).abs() < 1e-4);
        assert_eq!(rt.state.new_name.text, name);
        assert!(rt.state.new_error.is_none());
        assert!(rt.find("new-note").is_some(), "import confirms what was loaded");

        // Saving the imported draft adds it to My presets.
        click(&mut rt, "new-save");
        assert_eq!(rt.state.view, Workspace::Eq);
        assert!(
            rt.state.entries.iter().any(|e| e.preset.name == name && e.group == presets::Group::Saved),
            "imported draft saves into My presets"
        );
        let _ = presets::delete_saved(&name);

        // An invalid file reports an error inline and stays in the New preset tab.
        click(&mut rt, "dock-new");
        click(&mut rt, "new-import");
        rt.resolve_file_dialog(Some(bad.clone())).unwrap();
        rt.frame(0.0);
        rt.frame(0.0);
        assert_eq!(rt.state.view, Workspace::Create);
        assert!(rt.state.new_error.as_deref().unwrap_or("").contains("Could not import"));
        assert!(rt.find("new-error").is_some());
        click(&mut rt, "new-cancel");
        let _ = std::fs::remove_file(&good);
        let _ = std::fs::remove_file(&bad);
    }

    #[test]
    fn preset_list_filter_menu_filters_and_sorts_presets() {
        let mut rt = app();
        let hd = idx(&rt, "Sennheiser HD 600");
        let akg = idx(&rt, "AKG K371");
        click(&mut rt, "preset-filter-toggle");
        for key in [
            "preset-filter-all",
            "preset-filter-in-use",
            "preset-filter-mine",
            "preset-filter-autoeq",
            "preset-sort-library",
            "preset-sort-name",
            "preset-sort-preamp",
            "preset-rows-compact",
            "preset-rows-detailed",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert_eq!(rt.state.preset_filter, PresetFilter::All);

        // Nothing counts as used until a preset is open or linked to an output.
        click(&mut rt, "preset-filter-in-use");
        assert_eq!(rt.state.preset_filter, PresetFilter::InUse);
        assert!(rt.find(&format!("preset-{hd}")).is_none());
        assert!(rt.find("no-matches").is_some());
        rt.update(|s, _| {
            s.autoload.insert("speaker".into(), "Sennheiser HD 600".into());
        });
        rt.frame(0.0);
        assert!(rt.find(&format!("preset-{hd}")).is_some(), "linked preset counts as used");
        assert!(rt.find(&format!("preset-{akg}")).is_none());

        // My presets hides AutoEQ entries; AutoEQ restores them.
        click(&mut rt, "preset-filter-mine");
        assert!(rt.find(&format!("preset-{hd}")).is_none());
        click(&mut rt, "preset-filter-autoeq");
        assert!(rt.find(&format!("preset-{hd}")).is_some());

        // Sorting reorders by name and preamp; row density is stored.
        click(&mut rt, "preset-sort-name");
        let names: Vec<String> = rt
            .state
            .listed(presets::Group::AutoEq)
            .iter()
            .map(|&i| rt.state.entries[i].preset.name.to_lowercase())
            .collect();
        assert!(names.windows(2).all(|w| w[0] <= w[1]), "not sorted by name: {names:?}");
        click(&mut rt, "preset-sort-preamp");
        let preamps: Vec<f32> = rt
            .state
            .listed(presets::Group::AutoEq)
            .iter()
            .map(|&i| rt.state.entries[i].preset.preamp)
            .collect();
        assert!(preamps.windows(2).all(|w| w[0] <= w[1]), "not sorted by preamp: {preamps:?}");
        assert!(rt.state.preset_compact);
        click(&mut rt, "preset-rows-detailed");
        assert!(!rt.state.preset_compact);
        click(&mut rt, "preset-rows-compact");
        assert!(rt.state.preset_compact);

        click(&mut rt, "preset-filter-all");
        assert_eq!(rt.state.preset_filter, PresetFilter::All);
        assert!(rt.find(&format!("preset-{akg}")).is_some());
    }

    #[test]
    fn saved_presets_can_be_updated_duplicated_and_deleted() {
        let mut rt = app();
        let name = format!("UI Edit Test {}", std::process::id());
        presets::save_preset(&flat(&name)).expect("seed saved preset");
        rt.update(|s, tx| s.rescan(tx));
        rt.frame(0.0);
        let i = idx(&rt, &name);
        // Filter to saved presets so the newly seeded row is in view.
        click(&mut rt, "preset-filter-toggle");
        click(&mut rt, "preset-filter-mine");
        click(&mut rt, &format!("preset-{i}"));
        rt.update(|s, tx| {
            s.edit_band(0, tx, |b| {
                b.kind = BandKind::LowShelf;
                b.gain = 4.0;
            })
        });
        rt.frame(0.0);
        assert!(rt.state.is_modified());
        assert!(rt.find("title-save").is_some());
        assert!(rt.find("title-reset").is_some());
        click(&mut rt, "title-save");
        assert!(!rt.state.is_modified(), "save changes clears the edited flag");
        let reloaded = presets::saved_entries()
            .into_iter()
            .find(|e| e.preset.name == name)
            .expect("saved file updated");
        assert_eq!(reloaded.preset.bands[0].kind, BandKind::LowShelf);
        assert!((reloaded.preset.bands[0].gain - 4.0).abs() < 1e-4);

        click(&mut rt, "dock-settings");
        click(&mut rt, "settings-tab-presets");
        assert!(rt.find("setting-current-update").is_some());
        assert!(rt.find("setting-current-delete").is_some());
        rt.update(|s, _| {
            s.autoload.insert("Built-in Speaker".into(), name.clone());
        });
        rt.frame(0.0);
        click(&mut rt, "setting-current-delete");
        assert_eq!(rt.state.current, None);
        assert_eq!(rt.state.preset.name, "Flat");
        assert!(rt.state.entries.iter().all(|e| e.preset.name != name), "deleted preset is gone");
        assert!(rt.state.autoload.is_empty(), "deleting a preset removes its autoload links");

        // AutoEQ presets stay read-only but can seed a duplicate draft.
        let hd = idx(&rt, "Sennheiser HD 600");
        click(&mut rt, "dock-eq");
        click(&mut rt, "preset-filter-all");
        click(&mut rt, "preset-filter-toggle");
        click(&mut rt, &format!("preset-{hd}"));
        click(&mut rt, "dock-settings");
        click(&mut rt, "settings-tab-presets");
        assert!(rt.find("setting-current-copy").is_some());
        click(&mut rt, "setting-current-copy");
        assert_eq!(rt.state.view, Workspace::Create);
        assert_eq!(rt.state.preset.name, "Sennheiser HD 600");
        assert!(rt.state.new_note.is_some());
        click(&mut rt, "new-cancel");
        assert_eq!(rt.state.view, Workspace::Settings, "cancel returns to where Duplicate was opened");
        assert_eq!(rt.state.preset.name, "Sennheiser HD 600");
        click(&mut rt, "settings-back");
        assert_eq!(rt.state.view, Workspace::Eq);
        let _ = presets::delete_saved(&name);
    }

    #[test]
    fn output_switching_cycles_and_follows_the_system_default() {
        let mut rt = app();
        let dev = |name: &str, label: &str| OutputDevice {
            name: name.into(),
            label: label.into(),
            detail: label.into(),
            running: true,
        };
        rt.update(|s, _| {
            s.outputs = vec![dev("speaker", "Built-in Speaker"), dev("hdmi", "HDMI 1"), dev("usb", "USB DAC")];
            s.output = "speaker".into();
            s.device = "speaker".into();
            s.auto_output = true;
        });
        rt.frame(0.0);
        // Automatic mode follows a new hardware default sink.
        assert_eq!(rt.state.next_output("hdmi", Some("speaker")).as_deref(), Some("hdmi"));
        // It also follows Refect's playback stream moved to another hardware sink.
        assert_eq!(rt.state.next_output(SINK_NAME, Some("usb")).as_deref(), Some("usb"));
        // With automatic switching off, the chosen device stays.
        rt.update(|s, _| s.auto_output = false);
        assert_eq!(rt.state.next_output("hdmi", Some("usb")).as_deref(), Some("speaker"));
        // If the chosen device vanishes, it falls back to the playback stream, then the default.
        rt.update(|s, _| s.output = "gone".into());
        assert_eq!(rt.state.next_output("hdmi", Some("speaker")).as_deref(), Some("speaker"));
        assert_eq!(rt.state.next_output("hdmi", None).as_deref(), Some("hdmi"));
        rt.update(|s, _| s.output = "speaker".into());

        // The top-bar cycle button walks through outputs and wraps around.
        assert!(rt.find("output-next").is_some());
        click(&mut rt, "output-next");
        assert_eq!(rt.state.output, "hdmi");
        click(&mut rt, "output-next");
        assert_eq!(rt.state.output, "usb");
        click(&mut rt, "output-next");
        assert_eq!(rt.state.output, "speaker");

        // The switcher exposes automatic switching and the settings switch toggles it.
        click(&mut rt, "output-switch");
        assert!(rt.find("output-auto").is_some());
        click(&mut rt, "output-auto");
        assert!(rt.state.auto_output);
        click(&mut rt, "dock-settings");
        assert!(rt.find("setting-auto-output").is_some());
        click(&mut rt, "setting-auto-output");
        assert!(!rt.state.auto_output);
    }

    #[test]
    fn unit_ranges_round_trip() {
        for f in [20.0, 100.0, 1_000.0, 8_450.0, 20_000.0] {
            assert!((norm_to_freq(freq_to_norm(f)) - f).abs() < f * 0.001 + 0.01, "{f}");
        }
        for q in [0.1, 0.7, 6.0, 20.0] {
            assert!((norm_to_q(q_to_norm(q)) - q).abs() < q * 0.002, "{q}");
        }
        for g in [-24.0, -6.5, 0.0, 12.0, 24.0] {
            assert!((norm_to_db(db_to_norm(g, GAIN_RANGE), GAIN_RANGE) - g).abs() < 1e-4, "{g}");
        }
    }
}
