//! Refect's DSP core: RBJ biquads, frequency responses and preset formats.
//! No audio I/O lives here, so the PipeWire engine and the UI share one definition of the EQ.

pub mod preset;

use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

/// Upper bound on bands per preset.
pub const MAX_BANDS: usize = 16;
pub const DEFAULT_Q: f32 = 0.707;
/// The rate the engine runs at and responses are drawn for.
pub const SAMPLE_RATE: u32 = 48_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BandKind {
    Off,
    #[default]
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    BandPass,
    Notch,
    AllPass,
}

impl BandKind {
    pub const ALL: [BandKind; 9] = [
        BandKind::Off,
        BandKind::Peaking,
        BandKind::LowShelf,
        BandKind::HighShelf,
        BandKind::LowPass,
        BandKind::HighPass,
        BandKind::BandPass,
        BandKind::Notch,
        BandKind::AllPass,
    ];

    /// The names EasyEffects uses in its preset JSON.
    pub fn label(self) -> &'static str {
        match self {
            BandKind::Off => "Off",
            BandKind::Peaking => "Bell",
            BandKind::LowShelf => "Lo-shelf",
            BandKind::HighShelf => "Hi-shelf",
            BandKind::LowPass => "Lo-pass",
            BandKind::HighPass => "Hi-pass",
            BandKind::BandPass => "Bandpass",
            BandKind::Notch => "Notch",
            BandKind::AllPass => "Allpass",
        }
    }

    pub fn from_label(s: &str) -> Option<BandKind> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "off" => BandKind::Off,
            "bell" | "peak" | "peaking" | "pk" | "peq" | "modal" => BandKind::Peaking,
            "lo-shelf" | "low shelf" | "lowshelf" | "ls" | "lsc" | "lsq" | "ls_6db" | "ls_12db" => BandKind::LowShelf,
            "hi-shelf" | "high shelf" | "highshelf" | "hs" | "hsc" | "hsq" | "hs_6db" | "hs_12db" => BandKind::HighShelf,
            "lo-pass" | "low pass" | "lowpass" | "lp" | "lpq" => BandKind::LowPass,
            "hi-pass" | "high pass" | "highpass" | "hp" | "hpq" => BandKind::HighPass,
            "bandpass" | "band-pass" | "bp" => BandKind::BandPass,
            "notch" | "no" => BandKind::Notch,
            "allpass" | "all-pass" | "ap" => BandKind::AllPass,
            _ => return None,
        })
    }

    pub fn as_u8(self) -> u8 {
        match self {
            BandKind::Off => 0,
            BandKind::Peaking => 1,
            BandKind::LowShelf => 2,
            BandKind::HighShelf => 3,
            BandKind::LowPass => 4,
            BandKind::HighPass => 5,
            BandKind::BandPass => 6,
            BandKind::Notch => 7,
            BandKind::AllPass => 8,
        }
    }

    pub fn from_u8(v: u8) -> BandKind {
        Self::ALL.get(v as usize).copied().unwrap_or(BandKind::Peaking)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
    pub kind: BandKind,
}

impl Default for Band {
    fn default() -> Self {
        Band { freq: 1000.0, gain: 0.0, q: DEFAULT_Q, kind: BandKind::Peaking }
    }
}

impl Band {
    pub fn new(freq: f32, gain: f32, q: f32, kind: BandKind) -> Self {
        Band { freq, gain, q, kind }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub preamp: f32,
    pub bands: Vec<Band>,
}

/// A normalised biquad (already divided by a0), direct form II transposed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Biquad {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        Biquad::identity()
    }
}

impl Biquad {
    pub fn identity() -> Self {
        Biquad { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
    }

    pub fn is_identity(&self) -> bool {
        self.a1 == 0.0 && self.a2 == 0.0 && self.b1 == 0.0 && self.b2 == 0.0 && (self.b0 - 1.0).abs() < 1e-6
    }

    /// RBJ cookbook biquad. Shelves read `q` as shelf slope S (1/Q is not used here).
    pub fn new(kind: BandKind, freq: f32, gain_db: f32, q: f32, sr: f32) -> Self {
        if kind == BandKind::Off || sr <= 0.0 {
            return Self::identity();
        }
        let f = (freq / sr).clamp(1e-5, 0.499);
        let w0 = 2.0 * PI * f;
        let (sin, cos) = w0.sin_cos();
        let q = q.clamp(0.05, 40.0);
        let a = 10f32.powf(gain_db.clamp(-60.0, 40.0) / 40.0);
        let alpha = sin / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match kind {
            BandKind::Off => return Self::identity(),
            BandKind::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            BandKind::LowShelf => {
                let k = sin / 2.0 * (((a + 1.0 / a) * (1.0 / q - 1.0) + 2.0).max(0.0)).sqrt();
                let two = 2.0 * a.sqrt() * k;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + two),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - two),
                    (a + 1.0) + (a - 1.0) * cos + two,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - two,
                )
            }
            BandKind::HighShelf => {
                let k = sin / 2.0 * (((a + 1.0 / a) * (1.0 / q - 1.0) + 2.0).max(0.0)).sqrt();
                let two = 2.0 * a.sqrt() * k;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + two),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - two),
                    (a + 1.0) - (a - 1.0) * cos + two,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - two,
                )
            }
            BandKind::LowPass => (
                (1.0 - cos) / 2.0,
                1.0 - cos,
                (1.0 - cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            BandKind::HighPass => (
                (1.0 + cos) / 2.0,
                -(1.0 + cos),
                (1.0 + cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            BandKind::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            BandKind::Notch => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            BandKind::AllPass => (1.0 - alpha, -2.0 * cos, 1.0 + alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        };
        Biquad { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    #[inline]
    pub fn process(&self, x: f32, z: &mut [f32; 2]) -> f32 {
        let y = self.b0 * x + z[0];
        z[0] = self.b1 * x - self.a1 * y + z[1];
        z[1] = self.b2 * x - self.a2 * y;
        y
    }

    /// Magnitude response in dB at `freq` Hz.
    pub fn gain_db(&self, freq: f32, sr: f32) -> f32 {
        let w = 2.0 * PI * freq / sr;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = -(self.b1 * s1 + self.b2 * s2);
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = -(self.a1 * s1 + self.a2 * s2);
        let p = (num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im);
        10.0 * p.max(1e-12).log10()
    }
}

/// Total response (preamp included) at each frequency in `freqs`.
pub fn response(preset: &Preset, freqs: &[f32], sr: f32) -> Vec<f32> {
    let filters: Vec<Biquad> = preset
        .bands
        .iter()
        .map(|b| Biquad::new(b.kind, b.freq, b.gain, b.q, sr))
        .collect();
    freqs
        .iter()
        .map(|&f| preset.preamp + filters.iter().map(|bq| bq.gain_db(f, sr)).sum::<f32>())
        .collect()
}

/// Total response of one band (no preamp) at `freq`.
pub fn band_response_db(band: &Band, freq: f32, sr: f32) -> f32 {
    Biquad::new(band.kind, band.freq, band.gain, band.q, sr).gain_db(freq, sr)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn peaking_hits_its_gain_at_centre_and_zero_far_away() {
        let bq = Biquad::new(BandKind::Peaking, 1000.0, 6.0, 1.4, SR);
        assert!((bq.gain_db(1000.0, SR) - 6.0).abs() < 0.01, "{}", bq.gain_db(1000.0, SR));
        assert!(bq.gain_db(20.0, SR).abs() < 0.05);
        assert!(bq.gain_db(20000.0, SR).abs() < 0.05);
    }

    #[test]
    fn shelves_reach_their_gain_at_their_ends() {
        let low = Biquad::new(BandKind::LowShelf, 120.0, 5.0, 0.7, SR);
        assert!((low.gain_db(20.0, SR) - 5.0).abs() < 0.15, "{}", low.gain_db(20.0, SR));
        assert!(low.gain_db(12000.0, SR).abs() < 0.1, "{}", low.gain_db(12000.0, SR));
        let high = Biquad::new(BandKind::HighShelf, 6000.0, -4.0, 0.7, SR);
        assert!((high.gain_db(20000.0, SR) + 4.0).abs() < 0.3, "{}", high.gain_db(20000.0, SR));
        assert!(high.gain_db(60.0, SR).abs() < 0.1);
    }

    #[test]
    fn lowpass_is_minus_three_db_at_cutoff_for_butterworth_q() {
        let lp = Biquad::new(BandKind::LowPass, 1000.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, SR);
        assert!((lp.gain_db(1000.0, SR) + 3.0103).abs() < 0.02, "{}", lp.gain_db(1000.0, SR));
        let hp = Biquad::new(BandKind::HighPass, 1000.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, SR);
        assert!((hp.gain_db(1000.0, SR) + 3.0103).abs() < 0.02);
    }

    #[test]
    fn notch_and_allpass_have_expected_magnitude() {
        let notch = Biquad::new(BandKind::Notch, 1000.0, 0.0, 4.0, SR);
        assert!(notch.gain_db(1000.0, SR) < -60.0);
        assert!(notch.gain_db(100.0, SR).abs() < 0.1);
        let ap = Biquad::new(BandKind::AllPass, 1000.0, 0.0, 0.7, SR);
        for f in [50.0, 777.0, 1000.0, 9000.0, 18000.0] {
            assert!(ap.gain_db(f, SR).abs() < 0.01, "allpass at {f}: {}", ap.gain_db(f, SR));
        }
    }

    #[test]
    fn processing_a_sine_matches_the_response() {
        // A 1 kHz sine through a +6 dB bell must come out about twice as loud.
        let preset = Preset {
            name: "test".into(),
            preamp: -1.0,
            bands: vec![
                Band::new(1000.0, 6.0, 1.0, BandKind::Peaking),
                Band::new(60.0, 4.0, 0.7, BandKind::LowShelf),
            ],
        };
        let bqs: Vec<Biquad> = preset.bands.iter().map(|b| Biquad::new(b.kind, b.freq, b.gain, b.q, SR)).collect();
        let expected = response(&preset, &[1000.0], SR)[0];
        let pre = 10f32.powf(preset.preamp / 20.0);
        let mut z = [[0.0f32; 2]; 2];
        let mut peak_in = 0.0f32;
        let mut peak_out = 0.0f32;
        for i in 0..48_000 {
            let x = (2.0 * PI * 1000.0 * i as f32 / SR).sin();
            let mut y = x;
            for (bq, st) in bqs.iter().zip(z.iter_mut()) {
                y = bq.process(y, st);
            }
            y *= pre;
            if i > 40_000 {
                peak_in = peak_in.max(x.abs());
                peak_out = peak_out.max(y.abs());
            }
        }
        let got = 20.0 * (peak_out / peak_in).log10();
        assert!((got - expected).abs() < 0.15, "measured {got} dB, response {expected} dB");
        assert!((got - 5.0).abs() < 0.2, "6 dB bell, 1 dB preamp: {got}");
    }

    #[test]
    fn preset_json_round_trips() {
        let p = Preset { name: "x".into(), preamp: -3.5, bands: vec![Band::new(250.0, 2.5, 0.9, BandKind::Peaking)] };
        let text = serde_json::to_string(&p).unwrap();
        let back: Preset = serde_json::from_str(&text).unwrap();
        assert_eq!(p, back);
    }
}
