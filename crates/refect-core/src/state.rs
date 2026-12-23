//! The equalizer's state: the open preset, its unsaved edits, bypass, preamp guard and output links.

use crate::presets::{
    BANDS, Entry, GAIN_RANGE, Group, Library, autoeq_entries, clamp_band, finite, flat, free_file, library_in, normalize, parse_import, remove_preset,
    save_preset_in, write_preset,
};
use crate::paths::write_atomic;
use crate::settings::{PresetFilter, PresetSort, Settings};
use refect_dsp::preset::to_easyeffects;
use refect_dsp::{Band, BandKind, Preset, SAMPLE_RATE, response};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What identifies a preset; saved ones may share a name, so their file does.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Bundled(String),
    Saved(PathBuf),
}

impl Key {
    fn of(e: &Entry) -> Key {
        match &e.path {
            Some(path) => Key::Saved(path.clone()),
            None => Key::Bundled(e.preset.name.clone()),
        }
    }
}

/// What an output's link opens.
#[derive(PartialEq)]
enum Linked {
    Entry(usize),
    Flat,
}

/// What was open before a new preset was started.
struct Origin {
    current: Option<usize>,
    is_flat: bool,
    preset: Preset,
    selected: usize,
    last_kind: [BandKind; BANDS],
}

impl Origin {
    fn new(current: Option<usize>, preset: Preset) -> Origin {
        Origin { current, is_flat: current.is_none(), selected: loudest_band(&preset), last_kind: active_kinds(&preset), preset }
    }
}

pub struct State {
    dir: PathBuf,
    settings: Settings,
    settings_error: Option<String>,
    entries: Vec<Entry>,
    library_errors: Vec<String>,
    current: Option<usize>,
    /// The built-in flat response is open, not a new preset or one whose file is gone.
    is_flat: bool,
    preset: Preset,
    /// How often another preset was opened.
    opened: u64,
    drafts: BTreeMap<Key, Preset>,
    origin: Option<Origin>,
    selected: usize,
    last_kind: [BandKind; BANDS],
    bypass: bool,
    output: String,
}

impl State {
    /// Loads settings and presets from `dir`; whatever could not be read is in `errors`.
    pub fn open(dir: PathBuf) -> State {
        let (mut settings, settings_error) = match Settings::load(&dir.join("settings.json")) {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error)),
        };
        let library = library_in(&dir.join("presets"))
            .unwrap_or_else(|error| Library { entries: autoeq_entries(), errors: vec![error] });
        settings.installed.retain(|name| {
            library.entries.iter().any(|e| e.group == Group::AutoEq && e.preset.name == *name)
        });
        let preset = flat("Flat");
        State {
            dir,
            settings,
            settings_error,
            entries: library.entries,
            library_errors: library.errors,
            current: None,
            is_flat: true,
            selected: loudest_band(&preset),
            last_kind: active_kinds(&preset),
            preset,
            opened: 0,
            drafts: BTreeMap::new(),
            origin: None,
            bypass: false,
            output: String::new(),
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// The working copy the engine plays, with its unsaved edits.
    pub fn preset(&self) -> &Preset {
        &self.preset
    }

    /// What opening this preset gives: with its unsaved edits.
    pub fn as_opened(&self, i: usize) -> &Preset {
        if self.current == Some(i) {
            return &self.preset;
        }
        self.drafts.get(&self.key(i)).unwrap_or(&self.entries[i].preset)
    }

    /// Changes whenever another preset is opened, and stays while this one is edited, saved or reverted.
    pub fn opened(&self) -> u64 {
        self.opened
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn bypass(&self) -> bool {
        self.bypass
    }

    pub fn output(&self) -> &str {
        &self.output
    }

    pub fn is_creating(&self) -> bool {
        self.origin.is_some()
    }

    /// Settings and preset files that could not be read.
    pub fn errors(&self) -> impl Iterator<Item = &str> {
        self.settings_error.iter().chain(&self.library_errors).map(String::as_str)
    }

    /// Saves changed settings, then applies them; a file that failed to load is never overwritten.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut next = self.settings.clone();
        change(&mut next);
        if next == self.settings {
            return Ok(());
        }
        if let Some(error) = &self.settings_error {
            return Err(error.clone());
        }
        next.save(&self.dir.join("settings.json"))?;
        self.settings = next;
        Ok(())
    }

    fn key(&self, i: usize) -> Key {
        Key::of(&self.entries[i])
    }

    fn position(&self, key: &Key) -> Option<usize> {
        self.entries.iter().position(|e| Key::of(e) == *key)
    }

    fn bundled(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.group == Group::AutoEq && e.preset.name.eq_ignore_ascii_case(name.trim()))
    }

    fn open_preset(&mut self, current: Option<usize>, preset: Preset) {
        self.opened += 1;
        self.set_preset(current, preset);
    }

    fn open_flat(&mut self) {
        self.open_preset(None, flat("Flat"));
        self.is_flat = true;
    }

    /// Replaces the open preset's values.
    fn set_preset(&mut self, current: Option<usize>, preset: Preset) {
        self.current = current;
        self.is_flat = false;
        self.preset = preset;
        self.selected = loudest_band(&self.preset);
        self.last_kind = active_kinds(&self.preset);
        self.guard_preamp();
    }

    /// While the preamp guard is on, its own trim does not count as an edit.
    fn differs(&self, saved: &Preset, working: &Preset) -> bool {
        saved.bands != working.bands
            || (!self.settings.auto_preamp && (saved.preamp - working.preamp).abs() > 0.001)
    }

    fn stash_draft(&mut self) {
        let Some(i) = self.current else { return };
        let key = self.key(i);
        if self.is_modified(i) {
            self.drafts.insert(key, self.preset.clone());
        } else {
            self.drafts.remove(&key);
        }
    }

    pub fn is_modified(&self, i: usize) -> bool {
        if self.current == Some(i) {
            self.differs(&self.entries[i].preset, &self.preset)
        } else {
            self.entries.get(i).is_some_and(|_| self.drafts.contains_key(&self.key(i)))
        }
    }

    /// Opens a preset with its unsaved edits, keeping those of the one being left.
    pub fn select(&mut self, i: usize) {
        if i >= self.entries.len() {
            return;
        }
        self.stash_draft();
        self.origin = None;
        let preset = self.as_opened(i).clone();
        self.open_preset(Some(i), preset);
    }

    /// Drops one preset's unsaved edits.
    pub fn revert(&mut self, i: usize) {
        if i >= self.entries.len() {
            return;
        }
        self.drafts.remove(&self.key(i));
        let saved = &self.entries[i].preset;
        if let Some(o) = self.origin.as_mut().filter(|o| o.current == Some(i)) {
            *o = Origin::new(Some(i), saved.clone());
        }
        if self.current == Some(i) {
            self.set_preset(Some(i), saved.clone());
        }
    }

    /// Reads the preset folder again, keeping the open preset; an unreadable folder changes nothing but `errors`.
    pub fn rescan(&mut self) -> Result<(), String> {
        let current = self.current.map(|i| self.key(i));
        let origin = self.origin.as_ref().and_then(|o| o.current).map(|i| self.key(i));
        match library_in(&self.dir.join("presets")) {
            Ok(library) => (self.entries, self.library_errors) = (library.entries, library.errors),
            Err(error) => {
                self.library_errors = vec![error.clone()];
                return Err(error);
            }
        }
        self.current = current.and_then(|key| self.position(&key));
        let origin = origin.and_then(|key| self.position(&key));
        if let Some(o) = &mut self.origin {
            o.current = origin;
        }
        Ok(())
    }

    pub fn is_installed(&self, e: &Entry) -> bool {
        e.group == Group::Saved || self.settings.installed.contains(&e.preset.name)
    }

    /// Settings without a leaving preset; links stay while another listed preset has its name.
    fn settings_without(&self, i: usize) -> Settings {
        let mut settings = self.settings.clone();
        let leaving = &self.entries[i];
        let same_name = |e: &Entry| e.preset.name.eq_ignore_ascii_case(&leaving.preset.name);
        if !self.entries.iter().enumerate().any(|(j, e)| j != i && self.is_installed(e) && same_name(e)) {
            settings.autoload.retain(|_, linked| !linked.eq_ignore_ascii_case(&leaving.preset.name));
        }
        if leaving.group == Group::AutoEq {
            settings.installed.remove(&leaving.preset.name);
        }
        settings
    }

    /// Closes a preset that left the library and drops its edits.
    fn close(&mut self, i: usize) {
        self.drafts.remove(&self.key(i));
        if self.current == Some(i) {
            self.open_flat();
        }
        if let Some(o) = self.origin.as_mut().filter(|o| o.current == Some(i)) {
            *o = Origin::new(None, flat("Flat"));
        }
    }

    /// Adds a bundled AutoEQ preset to the user's list, or takes it out.
    pub fn set_installed(&mut self, name: &str, on: bool) -> Result<(), String> {
        let i = self.bundled(name).ok_or_else(|| format!("no bundled preset matching \"{name}\""))?;
        let name = self.entries[i].preset.name.clone();
        if self.settings.installed.contains(&name) == on {
            return Ok(());
        }
        if on {
            return self.change_settings(|s| { s.installed.insert(name); });
        }
        let without = self.settings_without(i);
        self.change_settings(|s| *s = without)?;
        self.close(i);
        Ok(())
    }

    fn is_used(&self, i: usize) -> bool {
        self.current == Some(i) || self.settings.autoload.values().any(|linked| self.named(linked) == Some(Linked::Entry(i)))
    }

    fn passes(&self, i: usize, filter: PresetFilter) -> bool {
        let e = &self.entries[i];
        self.is_installed(e)
            && match filter {
                PresetFilter::All => true,
                PresetFilter::InUse => self.is_used(i),
                PresetFilter::Mine => e.group == Group::Saved,
                PresetFilter::AutoEq => e.group == Group::AutoEq,
            }
    }

    pub fn filter_count(&self, filter: PresetFilter) -> usize {
        (0..self.entries.len()).filter(|&i| self.passes(i, filter)).count()
    }

    /// Indices of one group's installed presets that match `query` and the filter, in the chosen order.
    pub fn listed(&self, group: Group, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let name = |i: usize| self.entries[i].preset.name.to_lowercase();
        let mut hits: Vec<usize> = (0..self.entries.len())
            .filter(|&i| self.entries[i].group == group && self.passes(i, self.settings.preset_filter))
            .filter(|&i| name(i).contains(&query) || group.title().to_lowercase().contains(&query))
            .collect();
        match self.settings.preset_sort {
            PresetSort::Library => {}
            PresetSort::Name => hits.sort_by_key(|&i| name(i)),
            PresetSort::Preamp => hits.sort_by(|&a, &b| {
                let preamp = |i: usize| self.entries[i].preset.preamp;
                preamp(a).total_cmp(&preamp(b)).then_with(|| name(a).cmp(&name(b)))
            }),
        }
        hits
    }

    pub fn select_band(&mut self, i: usize) {
        if i < self.preset.bands.len() {
            self.selected = i;
        }
    }

    /// Changes one band and clamps it to the supported ranges.
    pub fn edit_band(&mut self, i: usize, edit: impl FnOnce(&mut Band)) {
        let Some(band) = self.preset.bands.get_mut(i) else { return };
        edit(band);
        clamp_band(band, 1000.0);
        if band.kind != BandKind::Off {
            self.last_kind[i] = band.kind;
        }
        self.guard_preamp();
    }

    /// Turns a band off, or back on with the filter type it had.
    pub fn set_band_on(&mut self, i: usize, on: bool) {
        let Some(kind) = self.last_kind.get(i).copied() else { return };
        self.edit_band(i, |b| match (on, b.kind) {
            (true, BandKind::Off) => b.kind = kind,
            (false, _) => b.kind = BandKind::Off,
            _ => {}
        });
    }

    pub fn set_bypass(&mut self, on: bool) {
        self.bypass = on;
    }

    /// Sets the preamp by hand, which turns the guard off.
    pub fn set_preamp(&mut self, db: f32) -> Result<(), String> {
        self.change_settings(|s| s.auto_preamp = false)?;
        self.preset.preamp = finite(db, 0.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1);
        Ok(())
    }

    pub fn set_auto_preamp(&mut self, on: bool) -> Result<(), String> {
        self.change_settings(|s| s.auto_preamp = on)?;
        self.guard_preamp();
        Ok(())
    }

    /// The preamp that puts the loudest point of the response at 0 dB; cuts alone need none.
    pub fn guarded_preamp(&self) -> f32 {
        let freqs: Vec<f32> = (0..=200).map(|i| 20.0 * 1000f32.powf(i as f32 / 200.0)).collect();
        let unity = Preset { preamp: 0.0, ..self.preset.clone() };
        let peak = response(&unity, &freqs, SAMPLE_RATE as f32).into_iter().fold(0.0, f32::max);
        (-peak * 10.0).round().max(GAIN_RANGE.0 * 10.0) / 10.0
    }

    fn guard_preamp(&mut self) {
        if self.settings.auto_preamp {
            self.preset.preamp = self.guarded_preamp();
        }
    }

    /// Starts a new preset from a flat response.
    pub fn start_new(&mut self) {
        if self.origin.is_none() {
            self.stash_draft();
            self.origin = Some(Origin {
                current: self.current,
                is_flat: self.is_flat,
                preset: self.preset.clone(),
                selected: self.selected,
                last_kind: self.last_kind,
            });
        }
        self.open_preset(None, flat("Flat"));
    }

    /// Starts a new preset from the one that was open.
    pub fn start_copy(&mut self) {
        self.start_new();
        if let Some(preset) = self.origin.as_ref().map(|o| o.preset.clone()) {
            self.open_preset(None, preset);
        }
    }

    /// Starts a new preset from the text of the file called `file`.
    pub fn start_import(&mut self, file: &str, text: &str) -> Result<(), String> {
        let preset = parse_import(Path::new(file), text).map_err(|e| format!("Could not import {file}: {e}"))?;
        self.start_new();
        self.open_preset(None, preset);
        Ok(())
    }

    /// Writes the open preset with its edits to `path`, as EasyEffects reads it.
    pub fn export(&self, path: &Path) -> Result<(), String> {
        write_atomic(path, &to_easyeffects(&self.preset))
            .map_err(|cause| format!("Could not export preset to {}: {cause}.", path.display()))
    }

    /// Saves the community preset `id` in a new file of My presets under a name of its own, without opening it.
    pub fn add_community(&mut self, id: &str, preset: &Preset) -> Result<(), String> {
        let failed = |e: String| format!("Could not save preset: {e}");
        if id.is_empty() || id.len() > 512 || id.chars().any(char::is_control) {
            return Err("a catalog id of 1 to 512 bytes without control characters is required".into());
        }
        self.rescan()?;
        if self.entries.iter().any(|e| e.catalog_id.as_deref() == Some(id)) {
            return Ok(());
        }
        let taken = |name: &str| self.entries.iter().any(|e| e.preset.name.eq_ignore_ascii_case(name));
        let mut name = preset.name.clone();
        let mut n = 2;
        while taken(&name) {
            name = format!("{} ({n})", preset.name);
            n += 1;
        }
        let path = free_file(&self.dir.join("presets"), &name).map_err(failed)?;
        write_preset(&path, &normalize(Preset { name, ..preset.clone() }), Some(id)).map_err(failed)?;
        self.rescan()
    }

    /// Drops the new preset and returns to what was open before it.
    pub fn cancel_new(&mut self) {
        let Some(origin) = self.origin.take() else { return };
        self.opened += 1;
        self.current = origin.current;
        self.is_flat = origin.is_flat;
        self.preset = origin.preset;
        self.selected = origin.selected;
        self.last_kind = origin.last_kind;
        self.guard_preamp();
    }

    /// Saves the working copy as `name` in My presets and opens it.
    pub fn save_as(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give your preset a name first.".into());
        }
        if let Some(i) = self.bundled(name) {
            let taken = &self.entries[i];
            return Err(format!(
                "An {} preset is already named \"{}\". Choose another name.",
                taken.group.title(),
                taken.preset.name
            ));
        }
        let preset = normalize(Preset { name: name.into(), ..self.preset.clone() });
        let path = save_preset_in(&self.dir.join("presets"), &preset).map_err(|e| format!("Could not save preset: {e}"))?;
        self.open_saved(path)
    }

    /// Writes the open saved preset's edits to its file.
    pub fn save_changes(&mut self) -> Result<(), String> {
        let Some(entry) = self.current.map(|i| &self.entries[i]) else { return Ok(()) };
        let Some(path) = entry.path.clone() else { return Ok(()) };
        let preset = normalize(Preset { name: entry.preset.name.clone(), ..self.preset.clone() });
        write_preset(&path, &preset, entry.catalog_id.as_deref()).map_err(|e| format!("Could not save changes: {e}"))?;
        self.open_saved(path)
    }

    fn open_saved(&mut self, path: PathBuf) -> Result<(), String> {
        // `errors` keeps why the folder could not be read.
        let _ = self.rescan();
        let i = self.position(&Key::Saved(path)).ok_or("Saved preset was not found after rescanning.")?;
        if self.current != Some(i) {
            self.stash_draft();
        }
        self.drafts.remove(&self.key(i));
        self.origin = None;
        self.set_preset(Some(i), self.entries[i].preset.clone());
        Ok(())
    }

    /// Deletes a saved preset's file; bundled presets stay.
    pub fn delete(&mut self, i: usize) -> Result<(), String> {
        let Some(path) = self.entries.get(i).and_then(|e| e.path.clone()) else { return Ok(()) };
        let name = self.entries[i].preset.name.clone();
        let failed = |e: String| format!("Could not delete \"{name}\": {e}");
        let without = self.settings_without(i);
        if let Some(error) = self.settings_error.as_ref().filter(|_| without != self.settings) {
            return Err(failed(error.clone()));
        }
        remove_preset(&path).map_err(failed)?;
        let unlinked = self.change_settings(|s| *s = without);
        self.close(i);
        // `errors` keeps why the folder could not be read.
        let _ = self.rescan();
        unlinked.map_err(|cause| format!("Deleted preset {name}, but could not clear output links. {cause}"))
    }

    /// Links an output to the preset it loads, or unlinks it when the name is missing or blank.
    pub fn set_autoload(&mut self, output: &str, preset: Option<&str>) -> Result<(), String> {
        if output.is_empty() {
            return Ok(());
        }
        self.change_settings(|s| match preset.map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) => { s.autoload.insert(output.into(), name.into()); }
            None => { s.autoload.remove(output); }
        })
    }

    pub fn clear_autoload(&mut self) -> Result<(), String> {
        self.change_settings(|s| s.autoload.clear())
    }

    /// Records the output in use without opening its preset.
    pub fn note_output(&mut self, output: &str) {
        self.output = output.into();
    }

    /// Records the output in use and opens the preset linked to it.
    pub fn set_output(&mut self, output: &str) -> Result<(), String> {
        self.note_output(output);
        match self.linked(output)? {
            Some(Linked::Entry(i)) => self.select(i),
            Some(Linked::Flat) => {
                self.stash_draft();
                self.origin = None;
                self.open_flat();
            }
            None => {}
        }
        Ok(())
    }

    fn linked(&self, output: &str) -> Result<Option<Linked>, String> {
        let Some(name) = self.settings.autoload.get(output) else { return Ok(None) };
        self.named(name).map(Some).ok_or_else(|| format!("Could not find preset {name} for {output}."))
    }

    /// What a link by this name opens.
    fn named(&self, name: &str) -> Option<Linked> {
        let entry = self.entries.iter().position(|e| self.is_installed(e) && e.preset.name.eq_ignore_ascii_case(name));
        entry.map(Linked::Entry).or_else(|| name.eq_ignore_ascii_case("Flat").then_some(Linked::Flat))
    }

    /// What would open the open preset again; one that was never saved, or whose file is gone, has nothing.
    fn open_target(&self) -> Option<Linked> {
        let untouched = || self.is_flat && !self.differs(&flat("Flat"), &self.preset);
        self.current.map(Linked::Entry).or_else(|| untouched().then_some(Linked::Flat))
    }

    /// Whether this output opens the preset that is open now.
    pub fn is_linked(&self, output: &str) -> bool {
        self.linked(output).is_ok_and(|linked| linked.is_some() && linked == self.open_target())
    }

    /// Links an output to the open preset.
    pub fn link_open(&mut self, output: &str) -> Result<(), String> {
        // The files may have changed since they were read.
        self.rescan()?;
        let target = self.open_target().ok_or_else(|| {
            if self.is_flat || self.is_creating() {
                "Save this preset before linking it to an output.".to_string()
            } else {
                format!("Preset {} is no longer available.", self.preset.name)
            }
        })?;
        let name = match target {
            Linked::Entry(i) => self.entries[i].preset.name.clone(),
            Linked::Flat => "Flat".into(),
        };
        if self.named(&name) != Some(target) {
            return Err(format!("Could not link {name}: another preset with this name comes first. Save a copy with a new name."));
        }
        self.set_autoload(output, Some(&name))
    }

    /// Why the preset linked to this output cannot open, if it cannot.
    pub fn link_error(&self, output: &str) -> Option<String> {
        self.linked(output).err()
    }
}

/// The active band with the largest gain, or the one nearest 1 kHz when all are flat.
fn loudest_band(preset: &Preset) -> usize {
    let bands = || preset.bands.iter().enumerate();
    let loudest = bands()
        .filter(|(_, b)| b.kind != BandKind::Off && b.gain.abs() >= 0.05)
        .max_by(|(_, a), (_, b)| a.gain.abs().total_cmp(&b.gain.abs()));
    let middle = || bands().min_by(|(_, a), (_, b)| (a.freq - 1000.0).abs().total_cmp(&(b.freq - 1000.0).abs()));
    loudest.or_else(middle).map_or(0, |(i, _)| i)
}

fn active_kinds(preset: &Preset) -> [BandKind; BANDS] {
    std::array::from_fn(|i| match preset.bands.get(i).map(|b| b.kind) {
        None | Some(BandKind::Off) => BandKind::Peaking,
        Some(kind) => kind,
    })
}
