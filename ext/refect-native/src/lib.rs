//! Refect's equalizer math and presets, as the `refect-native` module its TSX imports.

use nsh_core::prelude::*;
use refect_dsp::{Band, BandKind, Preset, response};

const SAMPLE_RATE: f32 = 48_000.0;

/// Reads frequency, gain, Q and kind index per band, and rejects a partial band or an unknown kind.
fn read_bands(values: &[f64]) -> Result<Vec<Band>, String> {
    if values.len() % 4 != 0 {
        return Err(format!("bands hold 4 values each, got {} values", values.len()));
    }
    values
        .chunks_exact(4)
        .map(|b| {
            let kind = BandKind::ALL
                .into_iter()
                .find(|kind| f64::from(kind.as_u8()) == b[3])
                .ok_or_else(|| format!("unknown band kind {}", b[3]))?;
            Ok(Band::new(b[0] as f32, b[1] as f32, b[2] as f32, kind))
        })
        .collect()
}

/// The equalizer's math.
#[module]
pub struct Equalizer;

#[module]
impl Equalizer {
    /// The response in dB at each of `freqs`; `bands` holds frequency, gain, Q and kind index per band.
    pub fn response(preamp: f64, bands: Vec<f64>, freqs: Vec<f64>) -> Result<Vec<f64>, String> {
        let preset = Preset { name: String::new(), preamp: preamp as f32, bands: read_bands(&bands)? };
        let freqs: Vec<f32> = freqs.iter().map(|&f| f as f32).collect();
        Ok(response(&preset, &freqs, SAMPLE_RATE).into_iter().map(f64::from).collect())
    }
}

#[native_module("refect-native")]
fn native(registry: &mut Registry) {
    registry.module::<Equalizer>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_band_kind_is_read_back() {
        for kind in BandKind::ALL {
            let bands = read_bands(&[1000.0, 3.0, 0.7, f64::from(kind.as_u8())]).unwrap();
            assert_eq!(bands, vec![Band::new(1000.0, 3.0, 0.7, kind)]);
        }
    }

    #[test]
    fn a_partial_band_and_an_unknown_kind_are_rejected() {
        assert!(read_bands(&[1000.0, 3.0, 0.7]).unwrap_err().contains("got 3 values"));
        for kind in [99.0, -1.0, 1.5, f64::NAN] {
            assert!(read_bands(&[1000.0, 3.0, 0.7, kind]).unwrap_err().contains("unknown band kind"));
        }
    }
}
