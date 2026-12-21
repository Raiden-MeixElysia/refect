//! Preset formats: our own JSON, AutoEQ ParametricEQ text, and EasyEffects' equalizer JSON.

use crate::{Band, BandKind, Preset, DEFAULT_Q};
use serde_json::Value;

/// Imported files may carry more bands than the ten-fader interface (EasyEffects presets can
/// have 30). Keep them all through parsing so the app can pick the most significant ones.
const IMPORT_BAND_LIMIT: usize = 64;

fn finite(v: Option<f32>, default: f32) -> f32 {
    match v {
        Some(x) if x.is_finite() => x,
        _ => default,
    }
}

fn num_at(tok: &[&str], key: &str) -> Option<f32> {
    tok.iter().position(|t| *t == key).and_then(|i| tok.get(i + 1)).and_then(|v| v.parse::<f32>().ok())
}

/// AutoEQ `ParametricEQ.txt` (`Filter 1: ON PK Fc 125 Hz Gain -2.7 dB Q 0.55`).
pub fn parse_autoeq(text: &str, name: &str) -> Result<Preset, String> {
    let mut preamp = 0.0f32;
    let mut bands = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Preamp:") {
            if let Ok(v) = rest.trim().trim_end_matches("dB").trim().parse::<f32>() {
                if v.is_finite() {
                    preamp = v.clamp(-24.0, 24.0);
                }
            }
            continue;
        }
        if !line.to_ascii_lowercase().starts_with("filter") {
            continue;
        }
        let Some((_, rest)) = line.split_once(':') else { continue };
        let tok: Vec<&str> = rest.split_whitespace().collect();
        if tok.len() < 2 {
            continue;
        }
        let on = tok[0].eq_ignore_ascii_case("ON");
        let Some(kind) = BandKind::from_label(tok[1]) else { continue };
        let freq = finite(num_at(&tok, "Fc"), 1000.0);
        let gain = finite(num_at(&tok, "Gain"), 0.0);
        let q = finite(num_at(&tok, "Q"), DEFAULT_Q);
        if bands.len() == IMPORT_BAND_LIMIT {
            break;
        }
        bands.push(Band {
            freq: freq.clamp(10.0, 22000.0),
            gain: gain.clamp(-24.0, 24.0),
            q: q.clamp(0.05, 40.0),
            kind: if on { kind } else { BandKind::Off },
        });
    }
    if bands.is_empty() {
        return Err("no AutoEQ filters found".into());
    }
    Ok(Preset { name: name.into(), preamp, bands })
}

/// Our own JSON, or an EasyEffects preset JSON, or an AutoEQ text file.
pub fn parse_any(text: &str, fallback_name: &str) -> Result<Preset, String> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') {
        let v: Value = serde_json::from_str(trimmed).map_err(|e| format!("invalid JSON: {e}"))?;
        // Our own format first.
        if let Ok(mut p) = serde_json::from_value::<Preset>(v.clone()) {
            if !p.bands.is_empty() {
                p.bands.truncate(IMPORT_BAND_LIMIT);
                if p.name.trim().is_empty() {
                    p.name = fallback_name.into();
                }
                return Ok(p);
            }
        }
        parse_easyeffects_value(&v, fallback_name)
    } else {
        parse_autoeq(trimmed, fallback_name)
    }
}

fn parse_easyeffects_value(v: &Value, name: &str) -> Result<Preset, String> {
    let eq = find_equalizer(v).ok_or("no equalizer section in preset")?;
    let f = |key: &str| eq.get(key).and_then(Value::as_f64).map(|x| x as f32).unwrap_or(0.0);
    let preamp = (f("input-gain") + f("output-gain")).clamp(-24.0, 24.0);
    let channel = eq.get("left").or_else(|| eq.get("right")).ok_or("equalizer has no bands")?;
    let Some(obj) = channel.as_object() else { return Err("equalizer bands are not an object".into()) };
    let mut numbered: Vec<(usize, Band)> = Vec::new();
    for (key, b) in obj {
        let Some(idx) = key.strip_prefix("band").and_then(|s| s.parse::<usize>().ok()) else { continue };
        let kind = b.get("type").and_then(Value::as_str).and_then(BandKind::from_label).unwrap_or(BandKind::Peaking);
        let mute = b.get("mute").and_then(Value::as_bool).unwrap_or(false);
        numbered.push((
            idx,
            Band {
                freq: finite(b.get("frequency").and_then(Value::as_f64).map(|x| x as f32), 1000.0).clamp(10.0, 22000.0),
                gain: finite(b.get("gain").and_then(Value::as_f64).map(|x| x as f32), 0.0).clamp(-24.0, 24.0),
                q: finite(b.get("q").and_then(Value::as_f64).map(|x| x as f32), DEFAULT_Q).clamp(0.05, 40.0),
                kind: if mute { BandKind::Off } else { kind },
            },
        ));
    }
    numbered.sort_by_key(|(i, _)| *i);
    let mut bands: Vec<Band> = numbered.into_iter().map(|(_, b)| b).collect();
    bands.truncate(IMPORT_BAND_LIMIT);
    if bands.is_empty() {
        return Err("no bands in EasyEffects preset".into());
    }
    Ok(Preset { name: name.into(), preamp, bands })
}

/// EasyEffects writes `{ "output": { "<instance>": { "left": { "band0": .. }, .. } } }`.
fn find_equalizer(root: &Value) -> Option<&Value> {
    let looks_like_eq = |v: &Value| v.get("left").is_some() || v.get("right").is_some();
    for section in ["output", "input"] {
        let Some(sec) = root.get(section) else { continue };
        if let Some(eq) = sec.get("equalizer") {
            if looks_like_eq(eq) {
                return Some(eq);
            }
            if let Some(inner) = sec.get("equalizer").and_then(|e| e.as_object()).and_then(|o| o.values().find(|v| looks_like_eq(v))) {
                return Some(inner);
            }
        }
        if looks_like_eq(sec) {
            return Some(sec);
        }
        if let Some(obj) = sec.as_object() {
            if let Some(v) = obj.values().find(|v| looks_like_eq(v)) {
                return Some(v);
            }
            if let Some(v) = obj
                .values()
                .filter_map(|v| v.get("equalizer"))
                .find(|e| looks_like_eq(e))
            {
                return Some(v);
            }
        }
    }
    if let Some(eq) = root.get("equalizer") {
        if looks_like_eq(eq) {
            return Some(eq);
        }
    }
    looks_like_eq(root).then_some(root)
}

/// Render the preset in EasyEffects' equalizer preset JSON shape (output section).
pub fn to_easyeffects(preset: &Preset) -> String {
    let mut left = serde_json::Map::new();
    for (i, b) in preset.bands.iter().enumerate() {
        let (gain, kind) = (b.gain, b.kind);
        left.insert(
            format!("band{i}"),
            serde_json::json!({
                "type": kind.label(),
                "mode": "RLC (BT)",
                "slope": "x1",
                "solo": false,
                "mute": kind == BandKind::Off,
                "gain": gain,
                "frequency": b.freq,
                "q": b.q,
                "width": 4.0,
            }),
        );
    }
    let right = left.clone();
    let doc = serde_json::json!({
        "output": {
            "equalizer#0": {
                "bypass": false,
                "input-gain": preset.preamp,
                "output-gain": 0.0,
                "mode": "IIR",
                "num-bands": preset.bands.len(),
                "split-channels": false,
                "left": left,
                "right": right,
            }
        }
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD600: &str = "Preamp: -6.3 dB
Filter 1: ON LSC Fc 105 Hz Gain 6.5 dB Q 0.70
Filter 2: ON PK Fc 125 Hz Gain -2.7 dB Q 0.55
Filter 3: ON PK Fc 8445 Hz Gain 3.3 dB Q 1.61
Filter 4: ON PK Fc 522 Hz Gain 0.7 dB Q 1.02
Filter 5: ON PK Fc 1298 Hz Gain -1.2 dB Q 2.14
Filter 6: ON HSC Fc 10000 Hz Gain -3.1 dB Q 0.70
Filter 7: ON PK Fc 3158 Hz Gain -1.8 dB Q 3.67
Filter 8: ON PK Fc 2166 Hz Gain 0.9 dB Q 3.32
Filter 9: ON PK Fc 6639 Hz Gain 2.2 dB Q 5.82
Filter 10: ON PK Fc 5433 Hz Gain -1.2 dB Q 5.70
";

    #[test]
    fn parses_autoeq_parametric_text() {
        let p = parse_autoeq(HD600, "Sennheiser HD 600").unwrap();
        assert_eq!(p.name, "Sennheiser HD 600");
        assert!((p.preamp + 6.3).abs() < 1e-6);
        assert_eq!(p.bands.len(), 10);
        assert_eq!(p.bands[0].kind, BandKind::LowShelf);
        assert!((p.bands[0].freq - 105.0).abs() < 1e-3);
        assert!((p.bands[0].gain - 6.5).abs() < 1e-3);
        assert!((p.bands[0].q - 0.7).abs() < 1e-3);
        assert_eq!(p.bands[5].kind, BandKind::HighShelf);
        assert!((p.bands[2].freq - 8445.0).abs() < 1e-3);
        assert!((p.bands[9].q - 5.70).abs() < 1e-3);
    }

    #[test]
    fn parses_easyeffects_equalizer_json() {
        let doc = r#"{
          "output": {
            "equalizer#0": {
              "bypass": false, "input-gain": -2.0, "output-gain": -0.5,
              "num-bands": 3, "split-channels": false,
              "left": {
                "band0": {"type": "Bell", "mode": "RLC (BT)", "slope": "x1", "solo": false, "mute": false, "gain": 3.5, "frequency": 125.0, "q": 1.2, "width": 4.0},
                "band1": {"type": "Lo-shelf", "mode": "RLC (BT)", "slope": "x1", "solo": false, "mute": false, "gain": 2.0, "frequency": 80.0, "q": 0.7, "width": 4.0},
                "band2": {"type": "Hi-pass", "mode": "RLC (BT)", "slope": "x1", "solo": false, "mute": true, "gain": 0.0, "frequency": 30.0, "q": 0.7, "width": 4.0}
              },
              "right": {}
            }
          }
        }"#;
        let p = parse_any(doc, "from file").unwrap();
        assert_eq!(p.name, "from file");
        assert!((p.preamp + 2.5).abs() < 1e-5);
        assert_eq!(p.bands.len(), 3);
        assert_eq!(p.bands[0].kind, BandKind::Peaking);
        assert_eq!(p.bands[1].kind, BandKind::LowShelf);
        assert_eq!(p.bands[2].kind, BandKind::Off, "muted band comes in off");
        assert!((p.bands[0].freq - 125.0).abs() < 1e-3);
        assert!((p.bands[0].gain - 3.5).abs() < 1e-3);
    }

    #[test]
    fn export_then_import_easyeffects_round_trips() {
        let p = Preset {
            name: "mine".into(),
            preamp: 1.5,
            bands: vec![
                Band::new(100.0, 4.0, 0.7, BandKind::LowShelf),
                Band::new(1000.0, -3.0, 1.4, BandKind::Peaking),
                Band::new(12000.0, 2.0, 0.8, BandKind::HighShelf),
            ],
        };
        let text = to_easyeffects(&p);
        let back = parse_any(&text, "roundtrip").unwrap();
        assert!((back.preamp - 1.5).abs() < 1e-4);
        assert_eq!(back.bands.len(), 3);
        assert_eq!(back.bands[0].kind, BandKind::LowShelf);
        assert_eq!(back.bands[1].kind, BandKind::Peaking);
        assert_eq!(back.bands[2].kind, BandKind::HighShelf);
        assert!((back.bands[2].freq - 12000.0).abs() < 1e-2);
    }

    #[test]
    fn rejects_garbage_without_panicking() {
        assert!(parse_any("not a preset", "x").is_err());
        assert!(parse_any("{", "x").is_err());
        assert!(parse_any("{}", "x").is_err());
        assert!(parse_any(r#"{"output":{"equalizer":{"left":{}}}}"#, "x").is_err());
    }
}
