//! Preset library: bundled AutoEQ corrections and presets saved for Refect.

use crate::autoeq_data::AUTOEQ;
use refect_dsp::preset::{parse_any, parse_autoeq};
use refect_dsp::{Band, BandKind, Preset, DEFAULT_Q};
use std::path::{Path, PathBuf};

/// Bands shown in the interface: ten filters across the audible range.
pub const BANDS: usize = 10;

/// Where a freshly padded band sits: one per octave across the audible range.
pub const NOMINAL_FREQS: [f32; BANDS] = [
    31.0, 63.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    AutoEq,
    Saved,
}

impl Group {
    #[allow(dead_code)]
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
}

impl Entry {
    fn new(group: Group, preset: Preset) -> Entry {
        Entry { group, preset: normalize(preset) }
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

/// Coerce an imported or edited preset into what the interface can show:
/// ten bands, finite values, frequencies in 20 Hz..20 kHz, gains in +-24 dB, Q in 0.1..20.
pub fn normalize(mut preset: Preset) -> Preset {
    let name = preset.name.trim();
    preset.name = if name.is_empty() { "Untitled".into() } else { name.to_string() };
    preset.preamp = finite(preset.preamp, 0.0).clamp(-24.0, 24.0);
    if preset.bands.len() > BANDS {
        // Wide presets (EasyEffects graphic EQs can have 30 bands) keep their ten strongest
        // filters, then return to frequency order so the faders still read left to right.
        preset.bands.sort_by(|a, b| {
            let weight = |band: &Band| if band.kind == BandKind::Off { 0.0 } else { band.gain.abs() };
            weight(b).total_cmp(&weight(a)).then_with(|| a.freq.total_cmp(&b.freq))
        });
        preset.bands.truncate(BANDS);
        preset.bands.sort_by(|a, b| a.freq.total_cmp(&b.freq));
    }
    for (i, b) in preset.bands.iter_mut().enumerate() {
        b.freq = finite(b.freq, NOMINAL_FREQS[i]).clamp(20.0, 20_000.0);
        b.gain = finite(b.gain, 0.0).clamp(-24.0, 24.0);
        b.q = finite(b.q, DEFAULT_Q).clamp(0.1, 20.0);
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

fn finite(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

pub fn autoeq_entries() -> Vec<Entry> {
    AUTOEQ
        .iter()
        .filter_map(|(name, text)| parse_autoeq(text, name).ok())
        .map(|p| Entry::new(Group::AutoEq, p))
        .collect()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Parse every `.json` in `dir` (Refect JSON or an imported equalizer preset), sorted by file name.
fn presets_in(dir: &Path, group: Group) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = read
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json")))
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            let stem = path.file_stem()?.to_str()?.to_string();
            parse_any(&text, &stem).ok().map(|p| Entry::new(group, p))
        })
        .collect()
}

/// Refect's own saved presets: `~/.config/refect/presets/*.json`.
pub fn saved_entries() -> Vec<Entry> {
    let Some(dir) = saved_dir() else { return Vec::new() };
    presets_in(&dir, Group::Saved)
}

pub fn saved_dir() -> Option<PathBuf> {
    home_dir().map(|home| home.join(".config").join("refect").join("presets"))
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

fn saved_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = read
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json")))
        .collect();
    files.sort();
    files
}

fn saved_file_named(dir: &Path, name: &str) -> Option<PathBuf> {
    saved_files(dir).into_iter().find(|path| {
        let Some(text) = std::fs::read_to_string(path).ok() else { return false };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("preset");
        parse_any(&text, stem)
            .map(|p| normalize(p).name.eq_ignore_ascii_case(name.trim()))
            .unwrap_or(false)
    })
}

/// Write a preset into Refect's own saved folder, overwriting the file of a saved preset with
/// the same name and otherwise picking a unique slug. Returns the path written.
pub fn save_preset(preset: &Preset) -> Result<PathBuf, String> {
    let dir = saved_dir().ok_or_else(|| "cannot find home directory".to_string())?;
    save_preset_in(&dir, preset)
}

pub fn save_preset_in(dir: &Path, preset: &Preset) -> Result<PathBuf, String> {
    let preset = normalize(preset.clone());
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let path = saved_file_named(dir, &preset.name).unwrap_or_else(|| {
        let base = slug(&preset.name);
        let mut candidate = dir.join(format!("{base}.json"));
        let mut n = 2;
        while candidate.exists() {
            candidate = dir.join(format!("{base}-{n}.json"));
            n += 1;
        }
        candidate
    });
    let text = serde_json::to_string_pretty(&preset).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(path)
}

/// Remove a saved preset by name; bundled AutoEQ presets are not touched.
#[allow(dead_code)]
pub fn delete_saved(name: &str) -> Result<PathBuf, String> {
    let dir = saved_dir().ok_or_else(|| "cannot find home directory".to_string())?;
    delete_saved_in(&dir, name)
}

#[allow(dead_code)]
pub fn delete_saved_in(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = saved_file_named(dir, name)
        .ok_or_else(|| format!("no saved preset named \"{}\"", name.trim()))?;
    std::fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
    Ok(path)
}

pub fn load_library() -> Vec<Entry> {
    let mut entries = autoeq_entries();
    entries.extend(saved_entries());
    entries
}

/// Read one preset file from disk: Refect JSON, EasyEffects JSON or AutoEQ text, normalized
/// into the ten-band shape the interface edits. Missing files, oversized files and malformed
/// presets come back as a readable error for the New preset tab.
#[allow(dead_code)]
pub fn read_import(path: &Path) -> Result<Preset, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("preset file is too large (limit 4 MB)".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "preset file is not UTF-8 text".to_string())?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported");
    parse_any(&text, stem).map(normalize)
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
    fn saving_a_preset_writes_a_json_file_that_loads_back() {
        let dir = std::env::temp_dir().join(format!("refect-save-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let preset = normalize(Preset {
            name: "Desk Comfy".into(),
            preamp: -3.0,
            bands: vec![Band { kind: BandKind::LowShelf, freq: 90.0, gain: 4.5, q: 0.8 }],
        });
        let path = save_preset_in(&dir, &preset).expect("save works");
        assert_eq!(path.file_name().and_then(|s| s.to_str()), Some("desk-comfy.json"));
        // Saving the same name again overwrites the same file.
        let again = save_preset_in(&dir, &preset).expect("overwrite works");
        assert_eq!(again, path);
        let loaded = presets_in(&dir, Group::Saved);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].preset.name, "Desk Comfy");
        assert_eq!(loaded[0].preset.bands.len(), BANDS);
        assert!((loaded[0].preset.bands[0].gain - 4.5).abs() < 1e-4);
        let _ = std::fs::remove_dir_all(&dir);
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

    #[test]
    fn disk_presets_import_from_both_refect_and_easyeffects_json() {
        let dir = std::env::temp_dir().join(format!("refect-presets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Our own Preset JSON.
        std::fs::write(
            dir.join("01-own.json"),
            r#"{"name":"Desk Speakers","preamp":-2.0,"bands":[{"freq":80.0,"gain":3.0,"q":0.7,"kind":"LowShelf"}]}"#,
        )
        .unwrap();
        // An EasyEffects equalizer preset, named by its file.
        std::fs::write(
            dir.join("02-ee.json"),
            r#"{"output":{"equalizer#0":{"input-gain":-1.5,"output-gain":0.0,"left":{"band0":{"type":"Bell","gain":4.0,"frequency":1000.0,"q":1.2,"mute":false}},"right":{}}}}"#,
        )
        .unwrap();
        // Garbage is skipped, not fatal.
        std::fs::write(dir.join("03-broken.json"), "{ not json").unwrap();
        std::fs::write(dir.join("ignore.txt"), "{}").unwrap();

        let got = presets_in(&dir, Group::Saved);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].preset.name, "Desk Speakers");
        assert_eq!(got[0].preset.bands.len(), BANDS);
        assert_eq!(got[1].preset.name, "02-ee");
        assert!((got[1].preset.preamp + 1.5).abs() < 1e-5);
        assert_eq!(got[1].preset.bands[0].kind, BandKind::Peaking);
        assert_eq!(got[1].group, Group::Saved);
    }
}
