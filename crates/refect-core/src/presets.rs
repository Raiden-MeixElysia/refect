//! Preset library: bundled AutoEQ corrections and presets saved for Refect.

use crate::autoeq_data::AUTOEQ;
use refect_dsp::preset::{parse_any, parse_autoeq};
use refect_dsp::{Band, BandKind, Preset, DEFAULT_Q};
use serde::Serialize;
use serde_json::Value;
use crate::paths::write_atomic;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Bands shown in the interface: ten filters across the audible range.
pub const BANDS: usize = 10;

/// Where a freshly padded band sits: one per octave across the audible range.
pub const NOMINAL_FREQS: [f32; BANDS] = [
    31.0, 63.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

pub const FREQ_RANGE: (f32, f32) = (20.0, 20_000.0);
pub const GAIN_RANGE: (f32, f32) = (-24.0, 24.0);
pub const Q_RANGE: (f32, f32) = (0.1, 20.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    AutoEq,
    Saved,
}

impl Group {
        pub const ALL: [Group; 2] = [Group::AutoEq, Group::Saved];

    pub fn title(self) -> &'static str {
        match self {
            Group::AutoEq => "AutoEQ",
            Group::Saved => "My presets",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Group::AutoEq => "autoeq",
            Group::Saved => "saved",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub group: Group,
    pub preset: Preset,
    /// The file a saved preset came from; bundled presets have none.
    pub path: Option<PathBuf>,
    /// The online catalog's id, while the file is the one installed from there.
    pub catalog_id: Option<String>,
}

/// What a saved preset's file holds.
#[derive(Serialize)]
struct Saved<P> {
    #[serde(flatten)]
    preset: P,
    #[serde(skip_serializing_if = "Option::is_none")]
    catalog_id: Option<String>,
}

impl Entry {
    /// The name of the file a saved preset is in.
    pub fn file(&self) -> Option<&str> {
        self.path.as_deref()?.file_name()?.to_str()
    }
}

/// A flat response with the ten bands parked on the nominal frequencies.
pub fn flat(name: &str) -> Preset {
    Preset {
        name: name.into(),
        preamp: 0.0,
        bands: NOMINAL_FREQS
            .iter()
            .map(|&freq| Band { freq, gain: 0.0, q: DEFAULT_Q, kind: BandKind::Peaking })
            .collect(),
    }
}

/// Shapes any preset into ten bands of finite values within the supported ranges.
pub fn normalize(mut preset: Preset) -> Preset {
    let name = preset.name.trim();
    preset.name = if name.is_empty() { "Untitled".into() } else { name.to_string() };
    preset.preamp = finite(preset.preamp, 0.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1);
    if preset.bands.len() > BANDS {
        // Wider presets keep their ten strongest filters, back in frequency order.
        preset.bands.sort_by(|a, b| {
            let weight = |band: &Band| if band.kind == BandKind::Off { 0.0 } else { band.gain.abs() };
            weight(b).total_cmp(&weight(a)).then_with(|| a.freq.total_cmp(&b.freq))
        });
        preset.bands.truncate(BANDS);
        preset.bands.sort_by(|a, b| a.freq.total_cmp(&b.freq));
    }
    for (i, b) in preset.bands.iter_mut().enumerate() {
        clamp_band(b, NOMINAL_FREQS[i]);
    }
    for i in preset.bands.len()..BANDS {
        preset.bands.push(Band {
            freq: NOMINAL_FREQS[i],
            gain: 0.0,
            q: DEFAULT_Q,
            kind: BandKind::Peaking,
        });
    }
    preset
}

/// Clamps a band to the supported ranges, replacing values that are not finite.
pub(crate) fn clamp_band(b: &mut Band, default_freq: f32) {
    b.freq = finite(b.freq, default_freq).clamp(FREQ_RANGE.0, FREQ_RANGE.1);
    b.gain = finite(b.gain, 0.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1);
    b.q = finite(b.q, DEFAULT_Q).clamp(Q_RANGE.0, Q_RANGE.1);
}

pub(crate) fn finite(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

pub fn autoeq_entries() -> Vec<Entry> {
    AUTOEQ
        .iter()
        .filter_map(|(name, text)| parse_autoeq(text, name).ok())
        .map(|p| Entry { group: Group::AutoEq, preset: normalize(p), path: None, catalog_id: None })
        .collect()
}

/// The presets that loaded, and an error for each file that did not.
pub struct Library {
    pub entries: Vec<Entry>,
    pub errors: Vec<String>,
}

/// The bundled presets followed by those saved in `dir`, in file name order; fails if `dir` cannot be read.
pub fn library_in(dir: &Path) -> Result<Library, String> {
    let mut library = Library { entries: autoeq_entries(), errors: Vec::new() };
    let files = json_files(dir).map_err(|e| format!("Could not read presets folder {}: {e}.", dir.display()))?;
    for path in files {
        match read_saved(&path).unwrap_or_else(|e| Err(e.to_string())) {
            Ok((preset, catalog_id)) => library.entries.push(Entry { group: Group::Saved, preset, path: Some(path), catalog_id }),
            Err(e) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                library.errors.push(format!("Skipped invalid preset {file}: {e}."));
            }
        }
    }
    Ok(library)
}

pub fn load_library() -> Result<Library, String> {
    library_in(&saved_dir()?)
}

pub fn saved_dir() -> Result<PathBuf, String> {
    Ok(crate::paths::config_dir()?.join("presets"))
}

/// File-system friendly stem for a preset name.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.len() > 64 {
        out.truncate(64);
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() { "preset".into() } else { out }
}

/// The `.json` files in `dir`, sorted; a folder that does not exist yet has none.
fn json_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut files = read.map(|e| e.map(|e| e.path())).collect::<std::io::Result<Vec<_>>>()?;
    files.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")));
    files.sort();
    Ok(files)
}

/// Reads a saved preset and its catalog id; the inner error is about what the file holds.
pub(crate) fn read_saved(path: &Path) -> std::io::Result<Result<(Preset, Option<String>), String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(parse_saved(path, &text)),
        Err(e) if e.kind() == ErrorKind::InvalidData => Ok(Err(e.to_string())),
        Err(e) => Err(e),
    }
}

fn parse_saved(path: &Path, text: &str) -> Result<(Preset, Option<String>), String> {
    let stem = path.file_stem().and_then(|stem| stem.to_str()).ok_or("the file name is not UTF-8")?;
    // `parse_any` skips this space too, which JSON itself may not allow.
    let text = text.trim_start();
    let preset = parse_any(text, stem).map(normalize)?;
    // Other formats a user copied here carry no id.
    let id = match serde_json::from_str::<Value>(text).ok().and_then(|mut saved| saved.get_mut("catalog_id").map(Value::take)) {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) => check_catalog_id(&id).map(|()| Some(id))?,
        Some(_) => return Err("catalog_id must be a string".into()),
    };
    Ok((preset, id))
}

/// Whether the online catalog may tell a preset by this id.
pub fn check_catalog_id(id: &str) -> Result<(), String> {
    if id.trim().is_empty() || id.len() > 512 || id.chars().any(char::is_control) {
        return Err("a catalog id of 1 to 512 bytes without control characters is required".into());
    }
    Ok(())
}

/// The file of the saved preset called `name`, preferring the same letter case.
fn saved_file(library: &Library, name: &str) -> Option<PathBuf> {
    let saved = || library.entries.iter().filter(|e| e.path.is_some());
    saved()
        .find(|e| e.preset.name == name.trim())
        .or_else(|| saved().find(|e| e.preset.name.eq_ignore_ascii_case(name.trim())))
        .and_then(|e| e.path.clone())
}

/// A file name in `dir` that no file has yet.
pub(crate) fn free_file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let base = slug(name);
    let mut path = dir.join(format!("{base}.json"));
    let mut n = 2;
    while path.try_exists().map_err(|e| format!("read {}: {e}", path.display()))? {
        path = dir.join(format!("{base}-{n}.json"));
        n += 1;
    }
    Ok(path)
}

/// Writes a preset's file; without the catalog's id it is the user's own.
pub(crate) fn write_preset(path: &Path, preset: &Preset, catalog_id: Option<&str>) -> Result<(), String> {
    let saved = Saved { preset, catalog_id: catalog_id.map(Into::into) };
    let text = serde_json::to_string_pretty(&saved).map_err(|e| e.to_string())? + "\n";
    write_atomic(path, &text).map_err(|e| format!("write {}: {e}", path.display()))
}

pub(crate) fn remove_preset(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| format!("remove {}: {e}", path.display()))
}

/// Saves into Refect's preset folder.
pub fn save_preset(preset: &Preset) -> Result<PathBuf, String> {
    save_preset_in(&saved_dir()?, preset)
}

/// Overwrites the saved preset of the same name, or writes a new file under a free name.
pub fn save_preset_in(dir: &Path, preset: &Preset) -> Result<PathBuf, String> {
    let preset = normalize(preset.clone());
    let path = match saved_file(&library_in(dir)?, &preset.name) {
        Some(path) => path,
        None => free_file(dir, &preset.name)?,
    };
    write_preset(&path, &preset, None)?;
    Ok(path)
}

/// Removes a preset from Refect's preset folder.
pub fn delete_saved(name: &str) -> Result<PathBuf, String> {
    let library = load_library()?;
    let Some(path) = saved_file(&library, name) else {
        let missing = format!("no saved preset named \"{}\"", name.trim());
        return Err([vec![missing], library.errors].concat().join("\n"));
    };
    remove_preset(&path)?;
    Ok(path)
}

/// Reads Refect JSON, EasyEffects JSON or AutoEQ text into the ten-band shape.
pub fn read_import(path: &Path) -> Result<Preset, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|_| "preset file is not UTF-8 text".to_string())?;
    parse_import(path, &text)
}

/// Reads what a file at `path` holds as `read_import` does.
pub fn parse_import(path: &Path, text: &str) -> Result<Preset, String> {
    if text.len() > 4 * 1024 * 1024 {
        return Err("preset file is too large (limit 4 MB)".into());
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported");
    parse_any(text, stem).map(normalize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_starting_point_is_truly_flat_and_library_has_no_builtin_group() {
        let p = flat("Flat");
        assert_eq!(p.bands.len(), BANDS);
        assert!(p.bands.iter().all(|b| b.freq.is_finite() && b.gain == 0.0 && b.q.is_finite()));
        assert!(p.bands.iter().all(|b| b.kind == BandKind::Peaking));
        assert!(p.preamp == 0.0);
    }

    #[test]
    fn every_bundled_autoeq_preset_parses_into_ten_bands() {
        let entries = autoeq_entries();
        assert_eq!(entries.len(), AUTOEQ.len(), "some bundled AutoEQ preset failed to parse");
        assert!(entries.iter().any(|e| e.preset.name == "Sennheiser HD 600"));
        for e in &entries {
            assert_eq!(e.group, Group::AutoEq);
            assert_eq!(e.preset.bands.len(), BANDS, "{}", e.preset.name);
            assert!(!e.preset.name.is_empty());
            // Every AutoEQ preset ships a negative preamp and at least one active filter.
            assert!(e.preset.preamp < 0.0 && e.preset.preamp >= -24.0, "{}: {}", e.preset.name, e.preset.preamp);
            assert!(e.preset.bands.iter().any(|b| b.gain.abs() > 0.01));
        }
    }

    #[test]
    fn library_has_no_easyeffects_group() {
        assert_eq!(Group::ALL.len(), 2);
        assert!(!Group::ALL.iter().any(|g| g.title().eq_ignore_ascii_case("easyeffects")));
    }

    #[test]
    fn normalize_pads_and_clamps_wild_inputs() {
        let p = normalize(Preset {
            name: "  ".into(),
            preamp: 90.0,
            bands: vec![Band { kind: BandKind::LowShelf, freq: 5.0, gain: -80.0, q: 0.0 }],
        });
        assert_eq!(p.name, "Untitled");
        assert_eq!(p.preamp, 24.0);
        assert_eq!(p.bands.len(), BANDS);
        assert_eq!(p.bands[0].freq, 20.0);
        assert_eq!(p.bands[0].gain, -24.0);
        assert_eq!(p.bands[0].q, 0.1);
        assert_eq!(p.bands[9].freq, NOMINAL_FREQS[9]);
    }

    #[test]
    fn wide_easyeffects_presets_keep_their_ten_strongest_bands() {
        let mut left = serde_json::Map::new();
        for i in 0..30 {
            let freq = 20.0 * 1000f32.powf(i as f32 / 29.0);
            let gain = if i == 22 {
                -3.6
            } else if (7..=12).contains(&i) {
                4.0
            } else if (15..=19).contains(&i) {
                -1.0
            } else {
                0.0
            };
            left.insert(
                format!("band{i}"),
                serde_json::json!({"type": "Bell", "frequency": freq, "gain": gain, "q": 4.36, "mute": false}),
            );
        }
        let doc = serde_json::json!({"output": {"equalizer": {"input-gain": 0.0, "output-gain": 0.0, "left": left, "right": {}}}});
        let p = normalize(parse_any(&doc.to_string(), "Wide").unwrap());
        assert_eq!(p.bands.len(), BANDS);
        assert!(p.bands.iter().any(|b| (b.gain + 3.6).abs() < 1e-4), "the strongest dip survives");
        assert_eq!(p.bands.iter().filter(|b| (b.gain - 4.0).abs() < 1e-4).count(), 6);
        assert!(p.bands.windows(2).all(|w| w[0].freq <= w[1].freq), "faders stay in frequency order");
    }

}
