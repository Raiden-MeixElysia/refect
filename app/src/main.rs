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
mod theme_data;
mod updates;
mod view;

use prefs::{
    Accent, CornerStyle, Omarchy, Prefs, PresetFilter, PresetSort, TextSize, ThemeMode, UiFont, VizStyle,
};
use presets::{flat, Entry, Group, BANDS};
use refect_audio::system::{self, AppStream, OutputDevice};
use refect_audio::{Handle, Status, SINK_NAME, SPECTRUM_BARS};
use refect_dsp::{response, Band, BandKind, Preset};
use rune::{AppSpec, FileDialogOptions, FileDialogResult, TextEdit, Tx};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

/// Which panel fills the workspace: the equalizer, the band overview table, a new-preset
/// editor or settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Workspace {
    Eq,
    Bands,
    Create,
    Catalog,
    Settings,
}

/// Small metadata row from the online catalog index. Preset values are fetched only
/// when a user installs a row, so the 12k-entry library stays out of the app bundle.
#[derive(Clone, Debug)]
pub(crate) struct OnlineCatalogEntry {
    pub id: String,
    pub name: String,
    pub creator: String,
    pub details: String,
    pub path: String,
    /// Cached search text keeps per-frame filtering from allocating lowercase strings.
    pub search: String,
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

/// Spring state for the window's responsive layout: the real viewport width is the target,
/// shown glides to it so scale and breakpoint changes feel animated instead of snapping.
#[derive(Clone, Copy, Debug)]
pub struct ResizeAnim {
    pub target: f32,
    pub shown: f32,
    pub vel: f32,
    pub last_t: f64,
    pub measured: bool,
}

impl Default for ResizeAnim {
    fn default() -> Self {
        Self { target: 1120.0, shown: 1120.0, vel: 0.0, last_t: 0.0, measured: false }
    }
}

/// Blink state for the focused text field's caret. `epoch` is the poll clock time the
/// current on-phase started; `signature` identifies the focused field's text, selection
/// and preedit so edits and focus changes restart the visible phase.
#[derive(Clone, Copy, Debug)]
pub struct CaretBlink {
    pub visible: bool,
    pub signature: u64,
    pub epoch: Option<f64>,
}

impl Default for CaretBlink {
    fn default() -> Self {
        Self { visible: true, signature: 0, epoch: None }
    }
}

/// Spring state for the preset sidebar's open/close width. The real target is the full
/// sidebar width or zero; `shown` glides between them so the pane and the main workspace
/// resize together instead of snapping.
#[derive(Clone, Copy, Debug)]
pub struct SidebarAnim {
    pub target: f32,
    pub shown: f32,
    pub vel: f32,
    pub last_t: f64,
    pub measured: bool,
}

impl Default for SidebarAnim {
    fn default() -> Self {
        Self { target: 0.0, shown: 0.0, vel: 0.0, last_t: 0.0, measured: false }
    }
}

pub struct Refect {
    engine: Option<Handle>,
    /// Animated window width for responsive scale and narrow/title breakpoints.
    pub resize: Cell<ResizeAnim>,
    /// Animated width of the preset sidebar (full width when open, zero when closed).
    pub sidebar: Cell<SidebarAnim>,
    pub entries: Vec<Entry>,
    /// Index into `entries` of the preset the working copy came from; None after an edit-less rescan.
    pub current: Option<usize>,
    /// The working copy: what the curve, faders and the engine use.
    pub preset: Preset,
    pub selected: usize,
    /// Last non-Off kind of each band, so switching a band off and on restores its filter type.
    pub last_kind: [BandKind; BANDS],
    pub bypass: bool,
    /// Shared blink phase for the focused text field's caret (updates through a `Cell` so the
    /// view can restart the visible phase the moment focus or text changes).
    pub caret: Cell<CaretBlink>,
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
    pub view: Workspace,
    /// Where "Back to app" returns when leaving settings.
    pub return_to: Workspace,
    pub settings_tab: SettingsTab,
    /// Appearance choices: palette source and accent for the built-in palettes.
    pub theme_mode: ThemeMode,
    /// Selected extra theme id, or empty for the default palette and accent.
    pub theme_pack: String,
    /// Whether the extra-theme dropdown is open, and its search query.
    pub show_theme_menu: bool,
    pub theme_query: TextEdit,
    pub accent: Accent,
    /// The Omarchy theme palette, read when Omarchy mode is selected.
    pub omarchy: Option<Omarchy>,
    /// True only for a real run, so tests and snapshots never rewrite the user's settings.
    pub persist: bool,
    /// Appearance and display preferences.
    pub font: UiFont,
    pub text_size: TextSize,
    pub user_scale: f32,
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
    /// Bundled AutoEQ presets installed by the user; My presets are always visible.
    pub installed: BTreeSet<String>,
    /// Per-preset unsaved working copies, kept while switching between presets.
    pub drafts: BTreeMap<(Group, String), Preset>,
    /// Search query in the preset library (catalog) workspace.
    pub catalog_query: TextEdit,
    /// Name-and-attribution index fetched from the project catalog on demand.
    pub(crate) online_catalog: Vec<OnlineCatalogEntry>,
    pub online_catalog_loaded: bool,
    pub online_catalog_loading: bool,
    pub online_catalog_error: Option<String>,
    /// Number of online results to render in the library; grow in batches to keep large
    /// catalogs responsive while letting the user browse beyond the first screen.
    pub online_catalog_limit: usize,
    online_catalog_rx: Option<std::sync::mpsc::Receiver<Result<Vec<OnlineCatalogEntry>, String>>>,
    online_download_rx: Option<std::sync::mpsc::Receiver<Result<Preset, String>>>,
    pub online_download_name: Option<String>,
    pub(crate) update_state: updates::State,
    update_check_rx: Option<std::sync::mpsc::Receiver<Result<Option<updates::Release>, String>>>,
    update_install_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Narrow-window sidebar drawer state and title action overflow menu.
    pub sidebar_open: bool,
    /// Wide-window sidebar visibility, persisted in settings.json.
    pub sidebar_pinned: bool,
    /// Glide the preset sidebar open/closed instead of snapping it.
    pub sidebar_animation: bool,
    pub show_title_menu: bool,
    /// Last plugin sync signature written to the state file.
    pub last_publish: String,
    /// Follow the system default output automatically when it changes.
    pub auto_output: bool,
    /// Error from an action in the equalizer title bar (update/delete a saved preset).
    pub action_error: Option<String>,
    /// Draft name and validation message for the New preset workspace.
    pub new_name: TextEdit,
    /// Show full curve and filter controls while building a preset.
    pub create_advanced: bool,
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
    /// Latest audio snapshots produced off the UI thread by the background sync worker.
    pub snapshot_rx: Option<std::sync::mpsc::Receiver<system::Snapshot>>,
}

const ONLINE_CATALOG_BASE: &str =
    "https://raw.githubusercontent.com/wixisse/refect/main/catalog/opra";
const ONLINE_CATALOG_URL: &str = "https://raw.githubusercontent.com/wixisse/refect/main/catalog/opra/index.json";

fn online_catalog_cache_path() -> std::path::PathBuf {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".cache")))
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp"));
    cache.join("refect/catalog-index.json")
}

fn fetch_text(url: &str) -> Result<String, String> {
    let response = ureq::get(url)
        .call()
        .map_err(|error| format!("download failed: {error}"))?;
    let text = response
        .into_body()
        .read_to_string()
        .map_err(|error| format!("could not read download: {error}"))?;
    if text.len() > 32 * 1024 * 1024 {
        return Err("catalog response is larger than 32 MiB".into());
    }
    Ok(text)
}

fn parse_online_catalog(text: &str) -> Result<Vec<OnlineCatalogEntry>, String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| format!("online catalog JSON is invalid: {error}"))?;
    let rows = value
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .ok_or("online catalog has no entries array")?;
    if rows.len() > 100_000 {
        return Err("online catalog contains too many entries".into());
    }
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let field = |key: &str| row.get(key).and_then(serde_json::Value::as_str);
        let (Some(id), Some(name), Some(vendor), Some(product), Some(creator), Some(details), Some(path)) = (
            field("id"), field("name"), field("vendor"), field("product"), field("creator"), field("details"), field("path"),
        ) else { continue };
        let (vendor, product, creator, details) = (vendor.to_string(), product.to_string(), creator.to_string(), details.to_string());
        let search = format!("{} {} {} {}", name.to_lowercase(), vendor.to_lowercase(), product.to_lowercase(), format!("{} {}", creator, details).to_lowercase());
        entries.push(OnlineCatalogEntry {
            id: id.to_string(),
            name: name.to_string(),
            creator,
            details,
            path: path.to_string(),
            search,
        });
    }
    if entries.is_empty() && !rows.is_empty() {
        return Err("online catalog entries do not match the supported schema".into());
    }
    Ok(entries)
}

fn poll_online_catalog(s: &mut Refect, tx: &mut Tx) -> bool {
    use std::sync::mpsc::TryRecvError;
    let mut changed = false;
    let catalog = s.online_catalog_rx.as_ref().and_then(|rx| match rx.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Disconnected) => Some(Err("catalog download worker stopped".into())),
        Err(TryRecvError::Empty) => None,
    });
    if let Some(result) = catalog {
        s.online_catalog_rx = None;
        s.online_catalog_loading = false;
        s.online_catalog_loaded = true;
        match result {
            Ok(entries) => {
                s.online_catalog = entries;
                s.online_catalog_error = None;
            }
            Err(error) => s.online_catalog_error = Some(error),
        }
        changed = true;
    }

    let downloaded = s.online_download_rx.as_ref().and_then(|rx| match rx.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Disconnected) => Some(Err("preset download worker stopped".into())),
        Err(TryRecvError::Empty) => None,
    });
    if let Some(result) = downloaded {
        s.online_download_rx = None;
        let expected_name = s.online_download_name.take().unwrap_or_default();
        match result {
            Ok(preset) => {
                if !s.entries.iter().any(|entry| entry.preset.name.eq_ignore_ascii_case(&expected_name)) {
                    match presets::save_preset(&preset) {
                        Ok(_) => {
                            s.entries = presets::load_library();
                            s.online_catalog_error = None;
                        }
                        Err(error) => s.online_catalog_error = Some(format!("Could not save preset: {error}")),
                    }
                }
            }
            Err(error) => s.online_catalog_error = Some(format!("Could not download preset: {error}")),
        }
        changed = true;
        tx.instant();
    }
    changed
}

fn poll_updates(s: &mut Refect, tx: &mut Tx) -> bool {
    use std::sync::mpsc::TryRecvError;
    let mut changed = false;
    if let Some(rx) = &s.update_check_rx {
        match rx.try_recv() {
            Ok(result) => {
                s.update_check_rx = None;
                if let Ok(release) = &result { updates::cache_success(release); }
                s.update_state = match result {
                    Ok(Some(release)) => updates::State::Available(release),
                    Ok(None) => updates::State::Current,
                    Err(error) => updates::State::Error(error),
                };
                changed = true;
            }
            Err(TryRecvError::Empty) => tx.wake_after(Duration::from_millis(180)),
            Err(TryRecvError::Disconnected) => {
                s.update_check_rx = None;
                s.update_state = updates::State::Error("update check worker stopped".into());
                changed = true;
            }
        }
    }
    if let Some(rx) = &s.update_install_rx {
        match rx.try_recv() {
            Ok(result) => {
                s.update_install_rx = None;
                s.update_state = match result {
                    Ok(version) => updates::State::Installed(version),
                    Err(error) => updates::State::Error(error),
                };
                changed = true;
            }
            Err(TryRecvError::Empty) => tx.wake_after(Duration::from_millis(180)),
            Err(TryRecvError::Disconnected) => {
                s.update_install_rx = None;
                s.update_state = updates::State::Error("update download worker stopped".into());
                changed = true;
            }
        }
    }
    if changed { tx.instant(); }
    changed
}

impl Refect {
    /// Build the interface state. With `audio`, the engine starts and claims the default sink.
    pub fn new(audio: bool) -> Refect {
        let entries = presets::load_library();
        let preset = flat("Flat");
        let current = None;
        let mut s = Refect {
            engine: None,
            resize: Cell::new(ResizeAnim::default()),
            sidebar: Cell::new(SidebarAnim::default()),
            entries,
            current,
            selected: default_selected(&preset),
            last_kind: default_last_kind(&preset),
            bypass: false,
            caret: Cell::new(CaretBlink::default()),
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
            view: Workspace::Eq,
            return_to: Workspace::Eq,
            settings_tab: SettingsTab::Audio,
            theme_mode: ThemeMode::System,
            theme_pack: "vercel".into(),
            show_theme_menu: false,
            theme_query: TextEdit::new(""),
            accent: Accent::Amber,
            omarchy: None,
            persist: false,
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
            preset_filter: PresetFilter::default(),
            preset_sort: PresetSort::default(),
            preset_compact: true,
            show_preset_menu: false,
            installed: BTreeSet::new(),
            drafts: BTreeMap::new(),
            catalog_query: TextEdit::new(""),
            online_catalog: Vec::new(),
            online_catalog_loaded: false,
            online_catalog_loading: false,
            online_catalog_error: None,
            online_catalog_limit: 100,
            online_catalog_rx: None,
            online_download_rx: None,
            online_download_name: None,
            update_state: updates::State::Idle,
            update_check_rx: None,
            update_install_rx: None,
            sidebar_open: false,
            sidebar_pinned: true,
            sidebar_animation: true,
            show_title_menu: false,
            last_publish: String::new(),
            auto_output: true,
            action_error: None,
            new_name: TextEdit::new(""),
            create_advanced: false,
            new_error: None,
            new_note: None,
            new_backup: None,
            ctl: None,
            changes: None,
            seen_change: 0,
            snapshot_rx: None,
        };
        if audio {
            s.ctl = ctl::start();
            let changes = system::change_watcher();
            s.seen_change = changes.load(std::sync::atomic::Ordering::Relaxed);
            s.changes = Some(changes.clone());
            // Keep every blocking PulseAudio/PipeWire query and route-fix off the UI thread.
            // The worker wakes immediately on pactl subscribe events (hotplug, card profile,
            // new app streams) and otherwise rescans a few times a second.
            let (snap_tx, snap_rx) = std::sync::mpsc::channel();
            s.snapshot_rx = Some(snap_rx);
            let _ = std::thread::Builder::new()
                .name("refect-audio-sync".into())
                .spawn(move || loop {
                    let snap = system::sync_snapshot();
                    if snap_tx.send(snap).is_err() {
                        break;
                    }
                    let seen = changes.load(std::sync::atomic::Ordering::Relaxed);
                    let started = std::time::Instant::now();
                    loop {
                        if changes.load(std::sync::atomic::Ordering::Relaxed) != seen
                            || started.elapsed() >= Duration::from_secs(5)
                        {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(80));
                    }
                });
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

    fn entry_key(e: &Entry) -> (Group, String) {
        (e.group, e.preset.name.clone())
    }

    /// True when the working copy has real user edits relative to `saved`.
    /// While `auto_preamp` is active, an automatic clip-guard trim alone does not count
    /// as editing the preset — otherwise clicking any preset would immediately mark it edited.
    fn has_user_edits(&self, saved: &Preset, working: &Preset) -> bool {
        if saved.bands != working.bands {
            return true;
        }
        if self.auto_preamp {
            return false;
        }
        (saved.preamp - working.preamp).abs() > 0.001
    }

    /// Keep unsaved edits of the preset we are leaving, so returning to it restores them.
    fn stash_current_draft(&mut self) {
        let Some(i) = self.current else { return };
        let Some(e) = self.entries.get(i).cloned() else { return };
        let key = Self::entry_key(&e);
        if self.has_user_edits(&e.preset, &self.preset) {
            self.drafts.insert(key, self.preset.clone());
        } else {
            self.drafts.remove(&key);
        }
    }

    fn select_entry(&mut self, i: usize) {
        let Some(e) = self.entries.get(i).cloned() else { return };
        if self.current != Some(i) {
            self.stash_current_draft();
        }
        let key = Self::entry_key(&e);
        self.current = Some(i);
        self.preset = self.drafts.get(&key).cloned().unwrap_or_else(|| e.preset.clone());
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
        self.sidebar_open = false;
        self.show_title_menu = false;
        tx.instant();
    }

    /// Restore the selected preset's original values, discarding edits to the working copy.
    pub fn reset_preset(&mut self, tx: &mut Tx) {
        if let Some(i) = self.current {
            if let Some(e) = self.entries.get(i).cloned() {
                self.drafts.remove(&Self::entry_key(&e));
                self.current = Some(i);
                self.preset = e.preset.clone();
                self.action_error = None;
                self.after_preset_change();
                tx.instant();
            }
        }
    }

    /// Revert one preset's unsaved edits, leaving every other preset's draft untouched.
    pub fn revert_preset(&mut self, i: usize, tx: &mut Tx) {
        let Some(e) = self.entries.get(i).cloned() else { return };
        self.drafts.remove(&Self::entry_key(&e));
        if self.current == Some(i) {
            self.preset = e.preset.clone();
            self.action_error = None;
            self.after_preset_change();
        }
        tx.instant();
    }

    /// True when a preset has unsaved edits (either open or stashed as a draft).
    pub fn is_entry_modified(&self, i: usize) -> bool {
        if self.current == Some(i) {
            return self.is_modified();
        }
        self.entries.get(i).is_some_and(|e| self.drafts.contains_key(&Self::entry_key(e)))
    }

    pub fn is_installed(&self, e: &Entry) -> bool {
        e.group == Group::Saved || self.installed.contains(&e.preset.name)
    }

    /// Install or remove a bundled AutoEQ preset. Saved presets are never affected.
    pub fn set_installed(&mut self, name: &str, on: bool, tx: &mut Tx) {
        let Some(e) = self
            .entries
            .iter()
            .find(|e| e.group == Group::AutoEq && e.preset.name.eq_ignore_ascii_case(name.trim()))
            .cloned()
        else {
            return;
        };
        let changed = if on {
            self.installed.insert(e.preset.name.clone())
        } else {
            self.installed.remove(&e.preset.name)
        };
        if !changed {
            return;
        }
        if !on {
            self.drafts.remove(&Self::entry_key(&e));
            if self
                .current
                .and_then(|i| self.entries.get(i))
                .is_some_and(|c| c.group == Group::AutoEq && c.preset.name == e.preset.name)
            {
                self.current = None;
                self.preset = flat("Flat");
                self.after_preset_change();
            }
            self.autoload.retain(|_, p| !p.eq_ignore_ascii_case(&e.preset.name));
        }
        self.save_prefs();
        tx.instant();
    }

    /// Toggle install state for a catalog entry shown in the preset library.
    pub fn toggle_installed(&mut self, i: usize, tx: &mut Tx) {
        let Some(e) = self.entries.get(i).cloned() else { return };
        if e.group != Group::AutoEq {
            return;
        }
        let on = !self.installed.contains(&e.preset.name);
        self.set_installed(&e.preset.name, on, tx);
    }

    pub fn start_online_catalog(&mut self) {
        if self.online_catalog_loaded || self.online_catalog_loading {
            return;
        }
        self.online_catalog_loading = true;
        let (send, receive) = std::sync::mpsc::channel();
        self.online_catalog_rx = Some(receive);
        std::thread::spawn(move || {
            let cache = online_catalog_cache_path();
            let loaded = fetch_text(ONLINE_CATALOG_URL).and_then(|text| {
                if let Some(parent) = cache.parent() {
                    let _ = std::fs::create_dir_all(parent);
                    let tmp = cache.with_extension("json.tmp");
                    if std::fs::write(&tmp, &text).is_ok() {
                        let _ = std::fs::rename(&tmp, &cache);
                    }
                }
                parse_online_catalog(&text)
            });
            let result = loaded.or_else(|network_error| {
                std::fs::read_to_string(&cache)
                    .map_err(|error| format!("{network_error}; cached catalog unavailable: {error}"))
                    .and_then(|text| parse_online_catalog(&text))
            });
            let _ = send.send(result);
        });
    }

    pub fn refresh_online_catalog(&mut self) {
        self.online_catalog_loaded = false;
        self.online_catalog_error = None;
        self.online_catalog_limit = 100;
        self.start_online_catalog();
    }

    pub fn show_more_online_catalog(&mut self) {
        self.online_catalog_limit = self.online_catalog_limit.saturating_add(100);
    }

    pub fn check_for_updates(&mut self, tx: &mut Tx) {
        if self.update_check_rx.is_some() || self.update_install_rx.is_some() { return; }
        self.update_state = updates::State::Checking;
        let (send, receive) = std::sync::mpsc::channel();
        self.update_check_rx = Some(receive);
        std::thread::spawn(move || { let _ = send.send(updates::check()); });
        tx.instant();
    }

    fn check_updates_on_start(&mut self) {
        if let Some(cached) = updates::cached() {
            self.update_state = cached;
            return;
        }
        self.update_state = updates::State::Checking;
        let (send, receive) = std::sync::mpsc::channel();
        self.update_check_rx = Some(receive);
        std::thread::spawn(move || { let _ = send.send(updates::check()); });
    }

    pub fn install_available_update(&mut self, tx: &mut Tx) {
        let updates::State::Available(release) = self.update_state.clone() else { return; };
        if self.update_install_rx.is_some() { return; }
        self.update_state = updates::State::Installing(release.version.clone());
        let (send, receive) = std::sync::mpsc::channel();
        self.update_install_rx = Some(receive);
        std::thread::spawn(move || {
            let result = updates::install(&release).map(|()| release.version);
            let _ = send.send(result);
        });
        tx.instant();
    }

    pub(crate) fn download_online_preset(&mut self, row: OnlineCatalogEntry) {
        if self.online_download_rx.is_some() {
            return;
        }
        self.online_catalog_error = None;
        self.online_download_name = Some(row.name.clone());
        let (send, receive) = std::sync::mpsc::channel();
        self.online_download_rx = Some(receive);
        let url = format!("{ONLINE_CATALOG_BASE}/{}", row.path);
        let expected_name = row.name;
        std::thread::spawn(move || {
            let result = fetch_text(&url).and_then(|text| {
                let mut preset = refect_dsp::preset::parse_any(&text, &expected_name)?;
                preset.name = expected_name;
                Ok(presets::normalize(preset))
            });
            let _ = send.send(result);
        });
    }

    pub fn remove_online_preset(&mut self, name: &str, tx: &mut Tx) {
        let Some(entry) = self.entries.iter().find(|entry| {
            entry.group == Group::Saved && entry.preset.name.eq_ignore_ascii_case(name)
        }).cloned() else { return };
        match presets::delete_saved(&entry.preset.name) {
            Ok(_) => {
                self.drafts.remove(&Self::entry_key(&entry));
                self.autoload.retain(|_, linked| !linked.eq_ignore_ascii_case(&entry.preset.name));
                if self.current.and_then(|i| self.entries.get(i)).is_some_and(|current| {
                    current.group == Group::Saved && current.preset.name == entry.preset.name
                }) {
                    self.current = None;
                    self.preset = flat("Flat");
                    self.after_preset_change();
                }
                self.entries = presets::load_library();
                self.save_prefs();
                self.online_catalog_error = None;
            }
            Err(error) => self.online_catalog_error = Some(format!("Could not remove preset: {error}")),
        }
        tx.instant();
    }

    pub fn toggle_sidebar(&mut self, tx: &mut Tx) {
        if view::is_narrow_window() {
            self.sidebar_open = !self.sidebar_open;
        } else {
            self.sidebar_pinned = !self.sidebar_pinned;
            self.sidebar_open = false;
            self.save_prefs();
        }
        self.show_title_menu = false;
        tx.animated();
    }

    pub fn close_sidebar(&mut self, tx: &mut Tx) {
        if self.sidebar_open {
            self.sidebar_open = false;
            tx.animated();
        }
    }

    pub fn toggle_title_menu(&mut self, tx: &mut Tx) {
        self.show_title_menu = !self.show_title_menu;
        tx.instant();
    }

    pub fn close_title_menu(&mut self, tx: &mut Tx) {
        if self.show_title_menu {
            self.show_title_menu = false;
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
        let visible = || self.entries.iter().filter(|e| self.is_installed(e));
        match filter {
            PresetFilter::All => visible().count(),
            PresetFilter::InUse => visible().filter(|e| self.is_preset_used(e)).count(),
            PresetFilter::Mine => visible().filter(|e| e.group == Group::Saved).count(),
            PresetFilter::AutoEq => visible().filter(|e| e.group == Group::AutoEq).count(),
        }
    }

    /// Indices of one group's entries that pass the search and filter, in the chosen order.
    pub fn listed(&self, group: Group) -> Vec<usize> {
        let mut hits: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.group == group && self.is_installed(e) && self.matches(e) && self.matches_filter(e))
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
            self.show_theme_menu = false;
            self.view = view;
            tx.animated();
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
        self.create_advanced = false;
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

    pub fn toggle_create_advanced(&mut self, tx: &mut Tx) {
        self.create_advanced = !self.create_advanced;
        tx.instant();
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
        self.create_advanced = false;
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
                self.drafts.remove(&Self::entry_key(&entry));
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
                self.drafts.remove(&Self::entry_key(&entry));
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
        self.show_theme_menu = false;
        self.theme_query = TextEdit::new("");
        if self.theme_mode == mode {
            tx.instant();
            return;
        }
        self.theme_mode = mode;
        if mode == ThemeMode::Omarchy {
            self.refresh_omarchy();
        }
        self.save_prefs();
        tx.instant();
    }

    /// Pick an extra theme, or pass an empty id to return to the default palette.
    pub fn set_theme_pack(&mut self, id: &str, tx: &mut Tx) {
        let pack = crate::theme_data::canonical(id);
        let changed = self.theme_pack != pack;
        self.theme_pack = pack;
        self.show_theme_menu = false;
        self.theme_query = TextEdit::new("");
        if changed {
            self.save_prefs();
        }
        tx.instant();
    }

    pub fn set_sidebar_animation(&mut self, on: bool, tx: &mut Tx) {
        self.change_look(tx, |s| s.sidebar_animation = on);
    }

    pub fn toggle_theme_menu(&mut self, tx: &mut Tx) {
        if self.theme_mode == ThemeMode::Omarchy {
            return;
        }
        self.show_theme_menu = !self.show_theme_menu;
        self.theme_query = TextEdit::new("");
        if self.show_theme_menu {
            // Bring the selected theme into view when the dropdown lists all 46 themes.
            let key = if self.theme_pack.is_empty() {
                "theme-option-default".to_string()
            } else {
                format!("theme-option-{}", crate::theme_data::find(&self.theme_pack).id)
            };
            tx.scroll_center(key);
        }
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
        self.theme_pack = crate::theme_data::canonical(&p.theme_pack);
        self.accent = p.accent;
        self.font = p.font;
        self.text_size = p.text_size;
        self.user_scale = p.user_scale;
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
        self.installed = p.installed;
        self.sidebar_pinned = p.sidebar_pinned;
        self.sidebar_animation = p.sidebar_animation;
        self.installed.retain(|name| {
            self.entries.iter().any(|e| e.group == Group::AutoEq && &e.preset.name == name)
        });
        if self.theme_mode == ThemeMode::Omarchy {
            self.refresh_omarchy();
        }
    }

    fn save_prefs(&self) {
        if self.persist {
            prefs::save(&Prefs {
                theme: self.theme_mode,
                theme_pack: self.theme_pack.clone(),
                accent: self.accent,
                font: self.font,
                text_size: self.text_size,
                user_scale: self.user_scale,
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
                installed: self.installed.clone(),
                sidebar_pinned: self.sidebar_pinned,
                sidebar_animation: self.sidebar_animation,
            });
        }
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab, tx: &mut Tx) {
        if self.settings_tab != tab {
            self.settings_tab = tab;
            tx.animated();
        }
    }

    /// Leave settings for the workspace they were opened from.
    pub fn close_settings(&mut self, tx: &mut Tx) {
        if self.view == Workspace::Settings {
            self.show_theme_menu = false;
            self.theme_query = TextEdit::new("");
            self.view = self.return_to;
            tx.instant();
        }
    }

    /// True when the working copy differs from the saved preset it came from.
    pub fn is_modified(&self) -> bool {
        self.current
            .and_then(|i| self.entries.get(i))
            .is_some_and(|e| self.has_user_edits(&e.preset, &self.preset))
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

    pub fn step_scale(&mut self, delta: f32, tx: &mut Tx) {
        let next = ((self.user_scale + delta) * 20.0).round() / 20.0;
        self.change_look(tx, |s| s.user_scale = next.clamp(0.75, 1.50));
    }

    pub fn reset_scale(&mut self, tx: &mut Tx) {
        self.change_look(tx, |s| s.user_scale = 1.0);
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
        if let Some(i) = self.entries.iter().position(|e| e.preset.name == name && self.is_installed(e)) {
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
            s.theme_pack = d.theme_pack;
            s.show_theme_menu = false;
            s.theme_query = TextEdit::new("");
            s.accent = d.accent;
            s.font = d.font;
            s.text_size = d.text_size;
            s.user_scale = d.user_scale;
            s.corner = d.corner;
            s.sidebar_animation = d.sidebar_animation;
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
        s.check_updates_on_start();
    }
    if snap {
        // Headless snapshots show the bundled AutoEQ presets installed and a running engine.
        for e in &s.entries {
            if e.group == Group::AutoEq {
                s.installed.insert(e.preset.name.clone());
            }
        }
        s.preview_running();
    }
    s
}

/// Publish the same status envelope the CLI returns to a watched cache file so the Omarchy
/// panel reflects changes instantly instead of waiting for its next CLI poll. Only writes
/// when the serialized state actually changed, atomically through a temporary file.
fn publish_status(s: &mut Refect) {
    if !s.persist {
        return;
    }
    let Some(path) = crate::prefs::status_path() else { return };
    let envelope = serde_json::json!({"ok": true, "data": ctl::status_data(s)}).to_string();
    if envelope == s.last_publish {
        return;
    }
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = dir.join(format!(".status-{}.tmp", std::process::id()));
    if std::fs::write(&tmp, envelope.as_bytes()).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
        s.last_publish = envelope;
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Refresh the status bar, spectrum and per-app mixer, and answer `refect-cli` requests.
/// Blocking PulseAudio/PipeWire work runs on the background sync worker; `poll` only drains
/// its latest snapshot so a stalled `pactl` can never hold up a frame.
fn poll(s: &mut Refect, t: f64, tx: &mut Tx) -> bool {
    let mut changed = view::step_resize(s, t, tx)
        | view::step_sidebar(s, t, tx)
        | view::step_caret_blink(s, t, tx)
        | ctl::serve(s, tx);
    changed |= poll_updates(s, tx);
    if s.persist && s.view == Workspace::Catalog && !s.online_catalog_loaded {
        s.start_online_catalog();
    }
    changed |= poll_online_catalog(s, tx);
    // A drawer or overflow menu belongs to the narrow layout only. Close it when the
    // window grows so it does not reappear later as a stale open panel.
    if s.sidebar_open && crate::view::is_wide_measured() {
        s.sidebar_open = false;
        changed = true;
    }
    if s.show_title_menu && crate::view::title_fits_measured() {
        s.show_title_menu = false;
        changed = true;
    }
    if s.theme_mode == ThemeMode::Omarchy {
        // Omarchy swaps the current theme directory in place. Only parse the theme files
        // when their fingerprint changes, so an unchanged theme costs a few stat calls.
        let stamp = crate::prefs::omarchy_stamp();
        let was = OMARCHY_STAMP.with(|c| c.replace(stamp));
        if was != stamp {
            let next = Omarchy::load();
            if s.omarchy != next {
                s.omarchy = next;
                changed = true;
            }
        }
        tx.wake_after(Duration::from_millis(750));
    }
    let Some(h) = &s.engine else {
        sync_tray(s);
        publish_if_due(s, t, changed);
        return changed;
    };
    let spectrum = h.spectrum();
    let spectrum_changed = spectrum
        .iter()
        .zip(s.spectrum.iter())
        .any(|(a, b)| (a - b).abs() > 0.004);
    let state_changed = changed;
    if spectrum_changed {
        s.spectrum = spectrum;
        changed = true;
    }
    let Status { state, error, underruns } = h.status();
    let engine_changed = state != s.state || underruns != s.underruns || error != s.error;
    changed |= engine_changed;
    let mut state_changed = state_changed || engine_changed;
    s.state = state;
    s.underruns = underruns;
    s.error = error;
    // Keep only the newest snapshot the worker produced since the previous frame.
    let mut latest = None;
    if let Some(rx) = &s.snapshot_rx {
        while let Ok(snap) = rx.try_recv() {
            latest = Some(snap);
        }
    }
    if let Some(snap) = latest {
        if !snap.outputs.is_empty() && snap.outputs != s.outputs {
            s.outputs = snap.outputs.clone();
            changed = true;
            state_changed = true;
        }
        // Follow a new hardware default or a moved playback stream while automatic switching is
        // on; otherwise keep the chosen device until it disappears, then fall back to a usable one.
        let next_output = s.next_output(&snap.default_sink, snap.playback_sink.as_deref());
        if let Some(next) = next_output {
            if next != s.output {
                if h.device() != next {
                    let _ = h.set_device(&next);
                }
                s.output = next.clone();
                s.device = next.clone();
                s.apply_autoload_for(&next);
                changed = true;
                state_changed = true;
            }
        }
        if snap.apps != s.apps {
            s.apps = snap.apps;
            changed = true;
            state_changed = true;
        }
    }
    match s.state {
        STATE_STARTING => tx.wake_after(Duration::from_millis(80)),
        STATE_RUNNING => {
            // 30 fps while audio is active keeps spectrum bars fluid without starving input
            // or rebuilding the full view tree at 60+ fps.
            let peak = s.spectrum.iter().copied().fold(0.0f32, f32::max);
            let ms = if peak > 0.002 { 33 } else { 250 };
            tx.wake_after(Duration::from_millis(ms));
        }
        _ => {}
    }
    sync_tray(s);
    publish_if_due(s, t, state_changed);
    changed
}

thread_local! {
    /// Fingerprint of the Omarchy theme files last parsed by `poll`.
    static OMARCHY_STAMP: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Clock time of the last status mirror write, for throttling between real changes.
    static LAST_PUBLISH: std::cell::Cell<f64> = const { std::cell::Cell::new(-10.0) };
}

/// Mirror status for the Omarchy plugin. Immediate when something real changed; otherwise
/// at most once per second so idle frames never allocate and serialize JSON unnecessarily.
fn publish_if_due(s: &mut Refect, t: f64, changed: bool) {
    let due = LAST_PUBLISH.with(|c| t - c.get() >= 1.0);
    if changed || due {
        publish_status(s);
        LAST_PUBLISH.with(|c| c.set(t));
    }
}

mod scenes {
    use super::*;
    use rune::TextEdit;

    pub fn hd600(s: &mut Refect) {
        s.select_by_name("Sennheiser HD 600");
    }

    /// Narrow window with the sidebar collapsed into the dock.
    pub fn narrow(s: &mut Refect) {
        hd600(s);
    }

    /// Narrow window with the floating preset drawer open.
    pub fn narrow_drawer(s: &mut Refect) {
        hd600(s);
        s.sidebar_open = true;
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

    pub fn appearance_themes(s: &mut Refect) {
        settings_appearance(s);
        s.theme_pack = "amoled".into();
        s.show_theme_menu = true;
    }

    pub fn themes_matrix(s: &mut Refect) {
        hd600(s);
        s.theme_pack = "matrix".into();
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

    pub fn catalog(s: &mut Refect) {
        s.view = Workspace::Catalog;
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
    static TRAY_HANDLE: std::cell::RefCell<Option<rune::AppHandle<Refect>>> = const { std::cell::RefCell::new(None) };
    static TRAY_STATE: std::cell::RefCell<(String, bool, String)> = const { std::cell::RefCell::new((String::new(), false, String::new())) };
}

/// Tray menu: open the window, toggle bypass, or quit Refect.
fn tray_menu(bypassed: bool, update: Option<&str>) -> Vec<rune::TrayItem> {
    let mut items = vec![
        rune::TrayItem::action("open", "Open Refect"),
        rune::TrayItem::action("bypass", if bypassed { "Turn bypass off" } else { "Bypass equalizer" }),
    ];
    if let Some(version) = update {
        items.push(rune::TrayItem::Separator);
        items.push(rune::TrayItem::action("update", format!("Update available · {version}")));
    }
    items.push(rune::TrayItem::Separator);
    items.push(rune::TrayItem::action("quit", "Quit Refect"));
    items
}

fn tray_spec(bypassed: bool, update: Option<&str>) -> rune::TraySpec {
    const PIXELS: &[u8] = include_bytes!("../assets/icons/refect/refect-tray-32.rgba");
    let mut pixels = PIXELS.to_vec();
    if update.is_some() {
        // A small amber notification dot in the tray icon mirrors the update action.
        for y in 22usize..31 {
            for x in 22usize..31 {
                let dx = x as isize - 26;
                let dy = y as isize - 26;
                if dx * dx + dy * dy <= 16 {
                    let offset = (y * 32 + x) * 4;
                    pixels[offset..offset + 4].copy_from_slice(&[255, 116, 62, 255]);
                }
            }
        }
    }
    let icon = rune::TrayIcon::rgba(32, 32, pixels);
    let tooltip = update.map(|version| format!("Refect · Update available: {version}"))
        .unwrap_or_else(|| "Refect equalizer".into());
    rune::TraySpec::new("refect", "Refect", icon)
        .tooltip(tooltip)
        .menu(tray_menu(bypassed, update))
}

/// Install the tray icon; clicks open the window or run the bypass/quit actions.
fn replace_tray(handle: rune::AppHandle<Refect>, bypassed: bool, update: Option<String>) -> Result<(), String> {
    TRAY.with(|tray| { tray.borrow_mut().take(); });
    let tray = rune::Tray::new(tray_spec(bypassed, update.as_deref()), move |event| match event {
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
            "update" => handle.update(|s, tx| {
                s.set_view(Workspace::Settings, tx);
                s.set_settings_tab(SettingsTab::About, tx);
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

fn start_tray(handle: rune::AppHandle<Refect>) -> Result<(), String> {
    TRAY_HANDLE.with(|slot| *slot.borrow_mut() = Some(handle.clone()));
    replace_tray(handle, false, None)
}

/// Keep the tray tooltip and bypass menu label in step with the window.
fn sync_tray(s: &Refect) {
    let update = s.update_state.available_version().unwrap_or("").to_string();
    let badge_changed = TRAY_STATE.with(|st| !st.borrow().2.is_empty() != !update.is_empty());
    let changed = TRAY_STATE.with(|st| {
        let mut st = st.borrow_mut();
        if st.0 == s.preset.name && st.1 == s.bypass && st.2 == update {
            false
        } else {
            st.0 = s.preset.name.clone();
            st.1 = s.bypass;
            st.2 = update.clone();
            true
        }
    });
    if !changed {
        return;
    }
    let mut tooltip = format!(
        "Refect — {} ({})",
        s.preset.name,
        if s.bypass { "bypassed" } else { "on" }
    );
    if !update.is_empty() { tooltip.push_str(&format!(" · Update available: {update}")); }
    if badge_changed {
        TRAY_HANDLE.with(|handle| {
            if let Some(handle) = handle.borrow().as_ref() {
                let _ = replace_tray(handle.clone(), s.bypass, (!update.is_empty()).then_some(update.clone()));
            }
        });
    } else {
        TRAY.with(|t| {
            if let Some(tray) = t.borrow().as_ref() {
                tray.set_tooltip(tooltip);
                tray.set_menu(tray_menu(s.bypass, (!update.is_empty()).then_some(update.as_str())));
            }
        });
    }
}

fn on_key(s: &mut Refect, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    let mod_held = ev.mods.ctrl || ev.mods.cmd;
    if !mod_held {
        return false;
    }
    let ch = match &ev.key {
        rune::Key::Command(c) => Some(*c),
        rune::Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
        _ => None,
    };
    match ch {
        Some('+') | Some('=') => {
            s.step_scale(0.10, tx);
            true
        }
        Some('-') | Some('_') => {
            s.step_scale(-0.10, tx);
            true
        }
        Some('0') => {
            s.reset_scale(tx);
            true
        }
        _ => false,
    }
}

fn main() {
    // Only one Refect process: a second launch exits instead of adding another tray icon.
    let args: Vec<String> = std::env::args().collect();
    let snapshot_run = rune::is_headless() || args.iter().any(|a| a == "--snap");
    if !snapshot_run && std::os::unix::net::UnixStream::connect(ctl::socket_path()).is_ok() {
        eprintln!("refect: already running");
        return;
    }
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
            ("appearance-themes", scenes::appearance_themes),
            ("themes-matrix", scenes::themes_matrix),
            ("omarchy", scenes::omarchy),
            ("settings-eq", scenes::settings_eq),
            ("settings-presets", scenes::settings_presets),
            ("catalog", scenes::catalog),
            ("settings-about", scenes::settings_about),
            ("playing", scenes::playing),
            ("outputs", scenes::outputs),
            ("preset-menu", scenes::preset_menu),
            ("preset-used", scenes::preset_used),
            ("narrow", scenes::narrow),
            ("narrow-drawer", scenes::narrow_drawer),
        ],
        min_size: Some((1000.0, 640.0)),
        poll: Some(poll),
        on_key: Some(on_key),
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

    fn app_at(width: f32, height: f32, install_all: bool) -> Runtime<Refect> {
        let mut state = Refect::new(false);
        if install_all {
            state.installed = state
                .entries
                .iter()
                .filter(|e| e.group == Group::AutoEq)
                .map(|e| e.preset.name.clone())
                .collect();
        }
        let mut rt = Runtime::new(state, view::view, (width, height), Env { system_dark: true, scale: 1.0 });
        // First frame lays the window out; layout reads (curve plot, inspector sliders) settle in it.
        rt.frame(0.0);
        rt.frame(0.0);
        rt
    }

    fn app() -> Runtime<Refect> {
        app_at(1120.0, 740.0, true)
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

    /// Test stand-in for the app's poll loop: the headless Runtime has no poll callback, so
    /// advance the resize and sidebar springs at virtual clock time `now` before the frame.
    fn pump(rt: &mut Runtime<Refect>, now: &mut f64, dt: f64) {
        *now += dt;
        let t = *now;
        rt.update(|s, tx| {
            view::step_resize(s, t, tx);
            view::step_sidebar(s, t, tx);
        });
        rt.frame(dt);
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
    fn search_box_chrome_focuses_each_field_and_the_caret_blinks() {
        let mut rt = app();
        // The magnifying glass lives in the textbox container, so pressing it focuses the
        // field just like pressing the text area.
        let (x, y) = rt.find("preset-search-icon").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.query.focused, "preset search focuses from its icon");
        rt.paste("hd");
        rt.frame(0.0);
        assert_eq!(rt.state.query.text, "hd");

        // Caret phase: visible after focus/edit, off at the midpoint, then back on.
        let visible = |rt: &Runtime<Refect>| rt.state.caret.get().visible;
        rt.update(|s, tx| {
            view::step_caret_blink(s, 0.0, tx);
        });
        assert!(visible(&rt));
        rt.frame(0.0);
        rt.update(|s, tx| {
            view::step_caret_blink(s, 0.30, tx);
        });
        assert!(visible(&rt), "caret stays visible through the long on phase");
        rt.update(|s, tx| {
            view::step_caret_blink(s, 0.60, tx);
        });
        assert!(!visible(&rt), "caret turns off in the hidden phase");
        rt.frame(0.0);
        assert!(!visible(&rt), "a normal frame keeps the hidden phase");
        rt.update(|s, tx| {
            view::step_caret_blink(s, 1.05, tx);
        });
        assert!(visible(&rt), "caret comes back on the next cycle");
        // Editing restarts the visible phase immediately in the view.
        rt.update(|s, tx| {
            view::step_caret_blink(s, 1.60, tx);
        });
        assert!(!visible(&rt));
        rt.paste(" 6");
        rt.frame(0.0);
        assert!(visible(&rt), "typing restarts the visible phase");
        // Reduced motion keeps the caret solid.
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.update(|s, tx| {
            view::step_caret_blink(s, 5.0, tx);
        });
        assert!(visible(&rt));

        // Catalog search: pressing the icon focuses the field, and typing filters it.
        rt.set_system_reduced_motion(false);
        click(&mut rt, "dock-catalog");
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        let (x, y) = rt.find("catalog-search-icon").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.catalog_query.focused, "catalog search focuses from its icon");
        rt.paste("hd 600");
        rt.frame(0.0);
        assert_eq!(rt.state.catalog_query.text, "hd 600");

        // Theme search: pressing the icon inside the dropdown focuses it too.
        click(&mut rt, "dock-settings");
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        click(&mut rt, "settings-tab-appearance");
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        click(&mut rt, "setting-theme-picker");
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        let (x, y) = rt.find("theme-search-icon").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.theme_query.focused, "theme search focuses from its icon");
        rt.paste("drac");
        rt.frame(0.0);
        assert_eq!(rt.state.theme_query.text, "drac");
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
            "setting-theme-picker",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert_eq!(rt.state.theme_mode, ThemeMode::System);
        assert_eq!(rt.state.theme_pack, "vercel", "Vercel is the first-run theme");
        assert_eq!(view::appearance_data(&rt.state)["theme_pack_name"], "Vercel");
        assert!(rt.find("setting-accent-amber").is_none(), "Vercel supplies its own accent");
        assert!(rt.find("theme-menu").is_none(), "theme menu starts closed");
        click(&mut rt, "setting-theme-light");
        assert_eq!(rt.state.theme_mode, ThemeMode::Light);
        click(&mut rt, "setting-theme-dark");
        assert_eq!(rt.state.theme_mode, ThemeMode::Dark);
        // Default restores the built-in palettes and the accent swatches.
        click(&mut rt, "setting-theme-picker");
        assert!(rt.state.show_theme_menu, "picker opens");
        rt.update(|s, _| s.theme_query = TextEdit::new("default"));
        rt.frame(0.0);
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        click(&mut rt, "theme-option-default");
        assert!(rt.state.theme_pack.is_empty());
        for key in ["setting-accent-amber", "setting-accent-blue", "setting-accent-teal", "setting-accent-rose"] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        click(&mut rt, "setting-accent-blue");
        assert_eq!(rt.state.accent, Accent::Blue);
        click(&mut rt, "setting-accent-rose");
        assert_eq!(rt.state.accent, Accent::Rose);
        // Omarchy replaces the accent swatches with the theme's own accent and hides extras.
        click(&mut rt, "setting-theme-omarchy");
        assert_eq!(rt.state.theme_mode, ThemeMode::Omarchy);
        assert!(rt.find("setting-accent-blue").is_none());
        assert!(rt.find("setting-theme-picker").is_none());
        if rt.state.omarchy.is_some() {
            assert!(rt.find("setting-omarchy-reload").is_some());
        } else {
            assert!(rt.find("setting-omarchy-status").is_some());
        }
        // Extra themes open from a compact dropdown with search and a preview strip per row.
        click(&mut rt, "setting-theme-system");
        assert_eq!(rt.state.theme_mode, ThemeMode::System);
        assert!(rt.find("theme-menu").is_none());
        click(&mut rt, "setting-theme-picker");
        assert!(rt.state.show_theme_menu);
        assert!(rt.find("theme-menu").is_some());
        assert!(rt.find("theme-search").is_some());
        assert!(rt.find("theme-option-default").is_some());
        assert!(rt.find("theme-option-dracula").is_some(), "extra themes are listed");
        rt.update(|s, _| s.theme_query = TextEdit::new("drac"));
        rt.frame(0.0);
        assert!(rt.find("theme-option-dracula").is_some());
        assert!(rt.find("theme-option-material").is_none());
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        click(&mut rt, "theme-option-dracula");
        assert_eq!(rt.state.theme_pack, "dracula");
        assert!(!rt.state.show_theme_menu, "picking a theme closes the dropdown");
        assert!(rt.find("theme-menu").is_none());
        assert!(rt.find("setting-accent-blue").is_none(), "theme supplies its own accent");
        let look = view::appearance_data(&rt.state);
        assert_eq!(look["theme"], "system");
        assert_eq!(look["theme_pack"], "dracula");
        assert_eq!(look["theme_pack_name"], "Dracula");
        // Reopen and search for something that does not exist.
        click(&mut rt, "setting-theme-picker");
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        rt.update(|s, _| s.theme_query = TextEdit::new("zzzz-no-theme"));
        rt.frame(0.0);
        assert!(rt.find("theme-no-matches").is_some());
        assert!(rt.find("theme-option-default").is_none());
        // Clearing the query lists everything again; Default restores custom accents.
        rt.update(|s, _| s.theme_query = TextEdit::new(""));
        rt.frame(0.0);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        click(&mut rt, "theme-option-default");
        assert!(rt.state.theme_pack.is_empty());
        assert!(rt.find("setting-accent-blue").is_some());
        assert_eq!(view::appearance_data(&rt.state)["theme_pack_name"], "Default");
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
        // Vercel supplies the accent until the built-in Default palette is chosen.
        click(&mut rt, "setting-theme-picker");
        rt.update(|s, _| s.theme_query = TextEdit::new("default"));
        rt.frame(0.0);
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        click(&mut rt, "theme-option-default");
        click(&mut rt, "setting-accent-amber");
        click(&mut rt, "settings-tab-equalizer");
        click(&mut rt, "setting-grid");
        click(&mut rt, "settings-tab-appearance");
        assert!(rt.find("setting-reset-look").is_some());
        click(&mut rt, "setting-reset-look");
        assert_eq!(rt.state.font, UiFont::Sans);
        assert_eq!(rt.state.text_size, TextSize::Default);
        assert_eq!(rt.state.corner, CornerStyle::Default);
        assert_eq!(rt.state.theme_pack, "vercel", "Reset restores the Vercel first-run theme");
        assert_eq!(rt.state.accent, Accent::default());
        assert!(rt.find("setting-accent-amber").is_none(), "Vercel supplies its own accent");
        assert!(rt.state.show_grid);
        // Default in the theme picker restores the built-in palette and accent swatches.
        click(&mut rt, "setting-theme-picker");
        rt.update(|s, _| s.theme_query = TextEdit::new("default"));
        rt.frame(0.0);
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        click(&mut rt, "theme-option-default");
        assert!(rt.state.theme_pack.is_empty());
        for key in ["setting-accent-amber", "setting-accent-blue", "setting-accent-teal", "setting-accent-rose"] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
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
    fn fresh_library_starts_empty_and_catalog_installs_and_removes() {
        let mut rt = app_at(1120.0, 740.0, false);
        let hd = rt
            .state
            .entries
            .iter()
            .position(|e| e.preset.name == "Sennheiser HD 600")
            .unwrap();
        assert!(rt.state.installed.is_empty(), "bundled AutoEQ presets are not preinstalled");
        assert!(rt.find(&format!("preset-{hd}")).is_none(), "uninstalled preset is hidden from the sidebar");
        assert_eq!(rt.state.filter_count(PresetFilter::AutoEq), 0);

        click(&mut rt, "dock-catalog");
        assert_eq!(rt.state.view, Workspace::Catalog);
        assert!(rt.find("catalog-view").is_some());
        assert!(rt.find(&format!("catalog-install-{hd}")).is_some());
        click(&mut rt, &format!("catalog-install-{hd}"));
        assert!(rt.state.installed.contains("Sennheiser HD 600"));
        assert!(rt.find(&format!("catalog-remove-{hd}")).is_some(), "install button becomes remove");

        click(&mut rt, "dock-eq");
        assert!(rt.find(&format!("preset-{hd}")).is_some(), "installed preset appears in the sidebar");
        click(&mut rt, &format!("preset-{hd}"));
        assert_eq!(rt.state.current, Some(hd));

        // Removing the open preset returns the equalizer to neutral Flat and hides it again.
        click(&mut rt, "dock-catalog");
        click(&mut rt, &format!("catalog-remove-{hd}"));
        assert_eq!(rt.state.current, None);
        assert_eq!(rt.state.preset.name, "Flat");
        click(&mut rt, "dock-eq");
        assert!(rt.find(&format!("preset-{hd}")).is_none());
    }

    #[test]
    fn edited_presets_keep_per_preset_drafts_and_revert_individually() {
        let mut rt = app();
        let hd = idx(&rt, "Sennheiser HD 600");
        let akg = idx(&rt, "AKG K371");
        // Unmodified rows show neither an edited mark nor a revert control.
        assert!(rt.find(&format!("preset-edited-{akg}")).is_none());
        assert!(rt.find(&format!("preset-revert-{akg}")).is_none());
        click(&mut rt, &format!("preset-{hd}"));
        rt.update(|s, tx| s.edit_band(0, tx, |b| b.gain = 1.0));
        rt.frame(0.0);
        assert!(rt.state.is_modified());
        assert!(rt.find(&format!("preset-edited-{hd}")).is_some(), "edited icon sits on the preset row");
        assert!(rt.find("title-edited-icon").is_some(), "title keeps the name and shows an edited icon");
        assert!(rt.find(&format!("preset-revert-{hd}")).is_some());

        // Switching away keeps the draft for the edited preset.
        click(&mut rt, &format!("preset-{akg}"));
        assert!(!rt.state.is_modified());
        assert!(rt.find(&format!("preset-edited-{hd}")).is_some());
        click(&mut rt, &format!("preset-{hd}"));
        assert!(rt.state.is_modified());
        assert!((rt.state.preset.bands[0].gain - 1.0).abs() < 1e-4);

        // Reverting that row restores only that preset.
        click(&mut rt, &format!("preset-revert-{hd}"));
        assert!(!rt.state.is_modified());
        assert!((rt.state.preset.bands[0].gain - 6.5).abs() < 1e-4, "{}", rt.state.preset.bands[0].gain);
        assert!(rt.find(&format!("preset-edited-{hd}")).is_none());
        assert!(rt.find(&format!("preset-revert-{hd}")).is_none(), "revert disappears after reverting");
    }

    #[test]
    fn narrow_window_collapses_sidebar_and_moves_title_actions_into_a_menu() {
        let mut rt = app_at(1000.0, 640.0, true);
        assert!(rt.find("sidebar").is_none(), "sidebar auto-collapses in a narrow window");
        assert!(rt.find("sidebar-toggle").is_some());
        assert!(rt.find("title-menu-toggle").is_some());
        assert!(rt.find("output-next").is_none(), "secondary title actions move into the overflow menu");
        assert!(rt.find("title-reset").is_none());

        let mut now = 0.0;
        click(&mut rt, "sidebar-toggle");
        for _ in 0..40 {
            pump(&mut rt, &mut now, 1.0 / 60.0);
        }
        assert!(rt.find("sidebar").is_some(), "sidebar opens as a drawer on demand");
        click(&mut rt, "sidebar-close");
        for _ in 0..40 {
            pump(&mut rt, &mut now, 1.0 / 60.0);
        }
        assert!(rt.find("sidebar").is_none());

        let hd = idx(&rt, "Sennheiser HD 600");
        rt.update(|s, tx| s.select_preset(hd, tx));
        rt.update(|s, tx| s.edit_band(0, tx, |b| b.gain = 1.0));
        rt.frame(0.0);
        click(&mut rt, "title-menu-toggle");
        assert!(rt.find("title-menu").is_some());
        assert!(rt.find("title-reset").is_some());
        assert!(rt.find("title-copy").is_some());
        assert!(rt.find("title-menu-next-output").is_some());
        click(&mut rt, "title-reset");
        assert!(!rt.state.is_modified());
    }

    #[test]
    fn sidebar_animation_glides_and_respects_reduced_motion() {
        let mut rt = app();
        let mut now = 0.0;
        let start = rt.presented("sidebar-shell").expect("wide sidebar shell").0[2];
        assert!((start - 232.0).abs() < 0.5, "wide sidebar starts open: {start}");
        rt.update(|s, tx| s.toggle_sidebar(tx));
        pump(&mut rt, &mut now, 1.0 / 60.0);
        let a = rt.state.sidebar.get().shown;
        assert!(a > 0.0 && a < start, "closing glides instead of snapping: {a}");
        pump(&mut rt, &mut now, 1.0 / 60.0);
        let b = rt.state.sidebar.get().shown;
        assert!(b > 0.0 && b < a, "closing continues smoothly: {b}");
        for _ in 0..60 {
            pump(&mut rt, &mut now, 1.0 / 60.0);
        }
        assert!(rt.state.sidebar.get().shown.abs() < 0.05, "sidebar settles closed");
        assert!(rt.find("sidebar").is_none(), "sidebar leaves the layout once closed");
        rt.update(|s, tx| s.toggle_sidebar(tx));
        pump(&mut rt, &mut now, 1.0 / 60.0);
        let c = rt.state.sidebar.get().shown;
        assert!(c > 0.0 && c < 232.0, "opening glides too: {c}");
        for _ in 0..60 {
            pump(&mut rt, &mut now, 1.0 / 60.0);
        }
        let open = rt.state.sidebar.get().shown;
        assert!((open - 232.0).abs() < 0.05, "sidebar settles open: {open}");

        // Narrow drawer slides open and closed, and disabling animation snaps.
        let mut nr = app_at(1000.0, 640.0, true);
        let mut nnow = 0.0;
        assert!(nr.find("sidebar").is_none());
        nr.update(|s, tx| s.toggle_sidebar(tx));
        pump(&mut nr, &mut nnow, 1.0 / 60.0);
        let d = nr.state.sidebar.get().shown;
        assert!(d > 0.0 && d < 232.0, "drawer slides in: {d}");
        nr.update(|s, tx| s.set_sidebar_animation(false, tx));
        nr.update(|s, tx| s.close_sidebar(tx));
        pump(&mut nr, &mut nnow, 1.0 / 60.0);
        assert!(nr.state.sidebar.get().shown.abs() < 0.01, "animation off snaps closed");
        nr.update(|s, tx| s.set_sidebar_animation(true, tx));
        nr.set_system_reduced_motion(true);
        nr.frame(0.0);
        nr.update(|s, tx| s.toggle_sidebar(tx));
        pump(&mut nr, &mut nnow, 1.0 / 60.0);
        assert!((nr.state.sidebar.get().shown - 232.0).abs() < 0.01, "reduced motion snaps open");
    }

    #[test]
    fn largest_zoom_scales_sidebar_chrome_and_footer_without_clipping() {
        let mut rt = app();
        rt.update(|s, _| s.user_scale = 1.50);
        rt.frame(0.0);
        rt.frame(0.0);
        let shell = rt.presented("sidebar-shell").expect("open sidebar shell").0;
        let side = rt.presented("sidebar").expect("open sidebar").0;
        assert!((shell[2] - 348.0).abs() < 1.0, "sidebar shell zooms with the interface: {shell:?}");
        assert!((shell[2] - side[2]).abs() < 0.5, "sidebar fills its zoomed shell: {shell:?} vs {side:?}");
        let search = rt.presented("search-box").expect("search box").0;
        let row = rt.presented(&format!("preset-{}", idx(&rt, "Sennheiser HD 600"))).expect("preset row").0;
        let foot = rt.presented("sidebar-foot").expect("sidebar footer").0;
        assert!(search[3] > 42.0, "search field scales with its text: {search:?}");
        assert!(row[3] > 46.0, "preset rows scale with their text: {row:?}");
        assert!(
            foot[0] >= shell[0] && foot[0] + foot[2] <= shell[0] + shell[2] + 0.5,
            "footer stays inside the sidebar: {foot:?} in {shell:?}"
        );
        let title = rt.presented("status-title").expect("status title").0;
        let rescan = rt.presented("rescan").expect("rescan button").0;
        assert!(title[0] + title[2] <= rescan[0] + 0.5, "footer title and Rescan do not overlap");
    }

    #[test]
    fn resize_spring_glides_layout_and_reduced_motion_snaps() {
        let mut rt = app_at(1200.0, 740.0, true);
        let mut now = 0.0;
        let r = rt.state.resize.get();
        assert!(r.measured && (r.shown - 1200.0).abs() < 0.1, "{r:?}");
        assert!(rt.find("sidebar").is_some());
        assert!(rt.find("title-menu-toggle").is_none());

        // Shrinking across the narrow breakpoint switches to the compact layout immediately,
        // while the responsive scale spring glides down toward the new width.
        rt.set_viewport((1000.0, 740.0), 1.0);
        for _ in 0..3 {
            pump(&mut rt, &mut now, 1.0 / 60.0);
        }
        let shrunk = rt.state.resize.get();
        assert!((shrunk.target - 1000.0).abs() < 0.1, "{shrunk:?}");
        assert!(shrunk.shown < 1200.0 && shrunk.shown > 1000.0, "scale still gliding: {shrunk:?}");
        assert!(rt.find("title-menu-toggle").is_some(), "narrow breakpoint applies during the shrink");
        for _ in 0..60 {
            pump(&mut rt, &mut now, 1.0 / 60.0);
        }
        let settled = rt.state.resize.get();
        assert!((settled.shown - 1000.0).abs() < 0.05, "{settled:?}");
        assert!(rt.find("sidebar").is_none(), "sidebar finishes collapsing");

        // Growing animates the scale and the wide breakpoint/sidebar back in.
        rt.set_viewport((1200.0, 740.0), 1.0);
        let mut saw_mid = false;
        for _ in 0..60 {
            pump(&mut rt, &mut now, 1.0 / 60.0);
            let shown = rt.state.resize.get().shown;
            if shown > 1001.0 && shown < 1199.0 {
                saw_mid = true;
            }
        }
        assert!(saw_mid, "responsive scale glides through intermediate widths");
        let grown = rt.state.resize.get();
        assert!((grown.shown - 1200.0).abs() < 0.05, "{grown:?}");
        assert!(rt.find("sidebar").is_some(), "sidebar returns in the wide layout");
        assert!(rt.find("title-menu-toggle").is_none());

        // Reduced motion jumps directly to the new width and breakpoint.
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.set_viewport((1000.0, 740.0), 1.0);
        for _ in 0..3 {
            pump(&mut rt, &mut now, 1.0 / 60.0);
        }
        let jumped = rt.state.resize.get();
        assert!((jumped.shown - 1000.0).abs() < 0.05, "reduced motion snaps: {jumped:?}");
        assert!(rt.find("title-menu-toggle").is_some());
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
