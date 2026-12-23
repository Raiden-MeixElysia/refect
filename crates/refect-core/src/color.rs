//! Colours in linear sRGB with straight alpha, written in OKLCH.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

fn decode(c: f32) -> f32 {
    if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn encode(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn byte(c: f32) -> u8 {
    (c * 255.0).round() as u8
}

pub fn oklch(lightness: f32, chroma: f32, hue: f32) -> Color {
    let (sin, cos) = hue.to_radians().sin_cos();
    let (a, b) = (chroma * cos, chroma * sin);
    let l = lightness + 0.396_337_78 * a + 0.215_803_76 * b;
    let m = lightness - 0.105_561_346 * a - 0.063_854_17 * b;
    let s = lightness - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    let [r, g, b] = [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
    .map(|c| c.clamp(0.0, 1.0));
    Color { r, g, b, a: 1.0 }
}

/// Reads `#rgb`, `#rrggbb` or `#rrggbbaa`.
pub fn hex(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?.chars().map(|c| c.to_digit(16)).collect::<Option<Vec<u32>>>()?;
    let bytes: Vec<u32> = match digits.len() {
        3 => digits.iter().map(|d| d * 17).collect(),
        6 | 8 => digits.chunks_exact(2).map(|pair| pair[0] * 16 + pair[1]).collect(),
        _ => return None,
    };
    let part = |i: usize| bytes[i] as f32 / 255.0;
    let a = if bytes.len() == 4 { part(3) } else { 1.0 };
    Some(Color { r: decode(part(0)), g: decode(part(1)), b: decode(part(2)), a })
}

impl Color {
    pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

    pub fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }

    /// `t` of the way to `other`, in linear light.
    pub fn mix(self, other: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b), a: m(self.a, other.a) }
    }

    pub fn luminance(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }

    /// `#AARRGGBB`, the form QML reads.
    pub fn qml(self) -> String {
        let [r, g, b] = [self.r, self.g, self.b].map(|c| byte(encode(c)));
        format!("#{:02x}{r:02x}{g:02x}{b:02x}", byte(self.a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_reads_back_as_qml() {
        assert_eq!(hex("#006ae6").unwrap().qml(), "#ff006ae6");
        assert_eq!(Color::WHITE.alpha(0.05).qml(), "#0dffffff");
        assert_eq!(hex("#06e").unwrap().qml(), "#ff0066ee");
        assert_eq!(hex("#006ae680").unwrap().qml(), "#80006ae6");
        for bad in ["006ae6", "#06", "#00ga00", "#+06ae6", "#é6ae6"] {
            assert_eq!(hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn oklch_reaches_white_and_black() {
        assert_eq!(oklch(1.0, 0.0, 0.0).qml(), "#ffffffff");
        assert_eq!(oklch(0.0, 0.0, 0.0).qml(), "#ff000000");
    }
}
