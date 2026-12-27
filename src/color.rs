use crate::error::{Result, VernisError};

/// Straight (non-premultiplied) sRGB color in 0.0..=1.0 range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Premultiplied sRGB 8-bit pixel `[r, g, b, a]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PremulRgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Color = Color::new(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Color = Color::new(0.0, 0.0, 0.0, 1.0);
    pub const WHITE: Color = Color::new(1.0, 1.0, 1.0, 1.0);

    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    #[inline]
    pub fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::from_rgba8(r, g, b, 255)
    }

    #[inline]
    pub fn with_alpha(self, a: f32) -> Self {
        Self {
            a: a.clamp(0.0, 1.0),
            ..self
        }
    }

    #[inline]
    pub fn mul_alpha(self, factor: f32) -> Self {
        Self {
            a: (self.a * factor).clamp(0.0, 1.0),
            ..self
        }
    }

    #[inline]
    pub fn to_premul_rgba8(self) -> PremulRgba8 {
        let a = self.a.clamp(0.0, 1.0);
        let r = (self.r.clamp(0.0, 1.0) * a * 255.0 + 0.5) as u8;
        let g = (self.g.clamp(0.0, 1.0) * a * 255.0 + 0.5) as u8;
        let b = (self.b.clamp(0.0, 1.0) * a * 255.0 + 0.5) as u8;
        let a8 = (a * 255.0 + 0.5) as u8;
        PremulRgba8 { r, g, b, a: a8 }
    }

    #[inline]
    pub fn to_straight_rgba8(self) -> [u8; 4] {
        [
            (self.r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            (self.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            (self.b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            (self.a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        ]
    }

    #[inline]
    pub fn to_premul_f32(self) -> [f32; 4] {
        let a = self.a.clamp(0.0, 1.0);
        [
            self.r.clamp(0.0, 1.0) * a,
            self.g.clamp(0.0, 1.0) * a,
            self.b.clamp(0.0, 1.0) * a,
            a,
        ]
    }

    #[inline]
    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        Color {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    /// Interpolates in premultiplied space so transparent stops don't bleed dark fringes.
    #[inline]
    pub fn lerp_premul(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let p0 = self.to_premul_f32();
        let p1 = other.to_premul_f32();
        let a = p0[3] + (p1[3] - p0[3]) * t;
        if a <= 1e-6 {
            return Color::TRANSPARENT;
        }
        let inv = 1.0 / a;
        Color {
            r: ((p0[0] + (p1[0] - p0[0]) * t) * inv).clamp(0.0, 1.0),
            g: ((p0[1] + (p1[1] - p0[1]) * t) * inv).clamp(0.0, 1.0),
            b: ((p0[2] + (p1[2] - p0[2]) * t) * inv).clamp(0.0, 1.0),
            a: a.clamp(0.0, 1.0),
        }
    }

    /// Converts sRGB channel to linear light (IEC 61966-2-1).
    #[inline]
    pub fn srgb_to_linear(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    /// Converts linear light channel back to sRGB.
    #[inline]
    pub fn linear_to_srgb(c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.0031308 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }

    /// WCAG 2.1 relative luminance in 0.0..=1.0.
    #[inline]
    pub fn relative_luminance(self) -> f32 {
        0.2126 * Self::srgb_to_linear(self.r)
            + 0.7152 * Self::srgb_to_linear(self.g)
            + 0.0722 * Self::srgb_to_linear(self.b)
    }

    /// WCAG 2.1 contrast ratio in 1.0..=21.0.
    #[inline]
    pub fn contrast_ratio(self, other: Color) -> f32 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    pub fn from_hsl(h_deg: f32, s: f32, l: f32, a: f32) -> Color {
        let h = ((h_deg % 360.0) + 360.0) % 360.0;
        let s = s.clamp(0.0, 1.0);
        let l = l.clamp(0.0, 1.0);
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c * 0.5;
        let (r1, g1, b1) = match h {
            h if h < 60.0 => (c, x, 0.0),
            h if h < 120.0 => (x, c, 0.0),
            h if h < 180.0 => (0.0, c, x),
            h if h < 240.0 => (0.0, x, c),
            h if h < 300.0 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        Color::new(r1 + m, g1 + m, b1 + m, a.clamp(0.0, 1.0))
    }

    /// Perceptually uniform OKLCH (`l` in 0..1, `c` in 0..0.4, `h_deg` in 0..360).
    pub fn from_oklch(l: f32, c: f32, h_deg: f32, a: f32) -> Color {
        let hr = h_deg.to_radians();
        let ok_a = c * hr.cos();
        let ok_b = c * hr.sin();

        let l_ = l + 0.396_337_78 * ok_a + 0.215_803_76 * ok_b;
        let m_ = l - 0.105_561_346 * ok_a - 0.063_854_17 * ok_b;
        let s_ = l - 0.089_484_18 * ok_a - 1.291_485_5 * ok_b;

        let l3 = l_ * l_ * l_;
        let m3 = m_ * m_ * m_;
        let s3 = s_ * s_ * s_;

        let lr = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
        let lg = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
        let lb = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;

        Color::new(
            Self::linear_to_srgb(lr),
            Self::linear_to_srgb(lg),
            Self::linear_to_srgb(lb),
            a.clamp(0.0, 1.0),
        )
    }

    /// Converts sRGB `Color` into perceptually uniform OKLCH `(l: 0..1, c: 0..0.4, h_deg: 0..360)`.
    pub fn to_oklch(self) -> (f32, f32, f32) {
        let lr = Self::srgb_to_linear(self.r.clamp(0.0, 1.0));
        let lg = Self::srgb_to_linear(self.g.clamp(0.0, 1.0));
        let lb = Self::srgb_to_linear(self.b.clamp(0.0, 1.0));

        let l = (0.412_221_46 * lr + 0.536_332_55 * lg + 0.051_445_995 * lb).max(0.0).cbrt();
        let m = (0.211_903_5 * lr + 0.680_699_5 * lg + 0.107_396_96 * lb).max(0.0).cbrt();
        let s = (0.088_302_46 * lr + 0.281_718_85 * lg + 0.629_978_7 * lb).max(0.0).cbrt();

        let ok_l = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
        let ok_a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
        let ok_b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;

        let c = (ok_a * ok_a + ok_b * ok_b).sqrt();
        let h = ok_b.atan2(ok_a).to_degrees().rem_euclid(360.0);
        (ok_l.clamp(0.0, 1.0), c, h)
    }

    pub fn lighten(self, amount: f32) -> Color {
        self.lerp(Color::WHITE.with_alpha(self.a), amount.clamp(0.0, 1.0))
    }

    pub fn darken(self, amount: f32) -> Color {
        self.lerp(Color::BLACK.with_alpha(self.a), amount.clamp(0.0, 1.0))
    }

    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.to_straight_rgba8();
        if a == 255 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
        }
    }

    /// Parses CSS hex (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`), `rgb(...)`, `rgba(...)`,
    /// `hsl(...)`, `hsla(...)`, `oklch(...)`, and common named colors.
    pub fn parse(input: &str) -> Result<Color> {
        let s = input.trim().trim_matches('"').trim();
        if let Some(hex) = s.strip_prefix('#') {
            return parse_hex(hex);
        }
        let lower = s.to_ascii_lowercase();
        match lower.as_str() {
            "transparent" | "none" => return Ok(Color::TRANSPARENT),
            "white" => return Ok(Color::WHITE),
            "black" => return Ok(Color::BLACK),
            "red" => return Ok(Color::from_rgb8(255, 0, 0)),
            "green" => return Ok(Color::from_rgb8(0, 128, 0)),
            "blue" => return Ok(Color::from_rgb8(0, 0, 255)),
            "cyan" => return Ok(Color::from_rgb8(0, 255, 255)),
            "magenta" => return Ok(Color::from_rgb8(255, 0, 255)),
            "yellow" => return Ok(Color::from_rgb8(255, 255, 0)),
            "gray" | "grey" => return Ok(Color::from_rgb8(128, 128, 128)),
            _ => {}
        }

        if let Some(inner) = strip_func(&lower, "rgba").or_else(|| strip_func(&lower, "rgb")) {
            let parts = split_color_args(inner);
            if parts.len() == 3 || parts.len() == 4 {
                let r = parse_channel(parts[0])?;
                let g = parse_channel(parts[1])?;
                let b = parse_channel(parts[2])?;
                let a = if parts.len() == 4 {
                    parse_alpha(parts[3])?
                } else {
                    1.0
                };
                return Ok(Color::new(r, g, b, a));
            }
        }

        if let Some(inner) = strip_func(&lower, "hsla").or_else(|| strip_func(&lower, "hsl")) {
            let parts = split_color_args(inner);
            if parts.len() == 3 || parts.len() == 4 {
                let h = parse_angle(parts[0])?;
                let sat = parse_percent_or_unit(parts[1])?;
                let lig = parse_percent_or_unit(parts[2])?;
                let a = if parts.len() == 4 {
                    parse_alpha(parts[3])?
                } else {
                    1.0
                };
                return Ok(Color::from_hsl(h, sat, lig, a));
            }
        }

        if let Some(inner) = strip_func(&lower, "oklch") {
            let parts = split_color_args(inner);
            if parts.len() == 3 || parts.len() == 4 {
                let l = parse_percent_or_unit(parts[0])?;
                let c: f32 = parts[1]
                    .parse()
                    .map_err(|_| VernisError::Parse(format!("Invalid oklch chroma: {}", parts[1])))?;
                let h = parse_angle(parts[2])?;
                let a = if parts.len() == 4 {
                    parse_alpha(parts[3])?
                } else {
                    1.0
                };
                return Ok(Color::from_oklch(l, c, h, a));
            }
        }

        Err(VernisError::Parse(format!("Invalid color: '{input}'")))
    }
}

impl PremulRgba8 {
    pub const TRANSPARENT: PremulRgba8 = PremulRgba8 {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    #[inline]
    pub const fn to_bytes(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    #[inline]
    pub const fn from_bytes(b: [u8; 4]) -> Self {
        Self {
            r: b[0],
            g: b[1],
            b: b[2],
            a: b[3],
        }
    }

    #[inline]
    pub fn to_straight_color(self) -> Color {
        if self.a == 0 {
            return Color::TRANSPARENT;
        }
        let a = self.a as f32 / 255.0;
        let inv = 1.0 / (self.a as f32);
        Color {
            r: (self.r as f32 * inv).clamp(0.0, 1.0),
            g: (self.g as f32 * inv).clamp(0.0, 1.0),
            b: (self.b as f32 * inv).clamp(0.0, 1.0),
            a,
        }
    }
}

fn parse_hex(hex: &str) -> Result<Color> {
    let bytes = hex.as_bytes();
    let hex_val = |b: u8| -> Result<u8> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            b'A'..=b'F' => Ok(b - b'A' + 10),
            _ => Err(VernisError::Parse(format!("Invalid hex digit in '#{hex}'"))),
        }
    };
    let pair = |a: u8, b: u8| -> Result<u8> { Ok((hex_val(a)? << 4) | hex_val(b)?) };
    match bytes.len() {
        3 => {
            let r = hex_val(bytes[0])? * 17;
            let g = hex_val(bytes[1])? * 17;
            let b = hex_val(bytes[2])? * 17;
            Ok(Color::from_rgb8(r, g, b))
        }
        4 => {
            let r = hex_val(bytes[0])? * 17;
            let g = hex_val(bytes[1])? * 17;
            let b = hex_val(bytes[2])? * 17;
            let a = hex_val(bytes[3])? * 17;
            Ok(Color::from_rgba8(r, g, b, a))
        }
        6 => Ok(Color::from_rgb8(
            pair(bytes[0], bytes[1])?,
            pair(bytes[2], bytes[3])?,
            pair(bytes[4], bytes[5])?,
        )),
        8 => Ok(Color::from_rgba8(
            pair(bytes[0], bytes[1])?,
            pair(bytes[2], bytes[3])?,
            pair(bytes[4], bytes[5])?,
            pair(bytes[6], bytes[7])?,
        )),
        _ => Err(VernisError::Parse(format!(
            "Unsupported hex color length: '#{hex}'"
        ))),
    }
}

fn strip_func<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    s.strip_prefix(name)
        .and_then(|rest| rest.trim_start().strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
}

fn split_color_args(inner: &str) -> Vec<&str> {
    inner
        .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
        .filter(|p| !p.is_empty())
        .collect()
}

fn parse_channel(s: &str) -> Result<f32> {
    if let Some(pct) = s.strip_suffix('%') {
        let v: f32 = pct
            .parse()
            .map_err(|_| VernisError::Parse(format!("Invalid channel percent: {s}")))?;
        Ok((v / 100.0).clamp(0.0, 1.0))
    } else {
        let v: f32 = s
            .parse()
            .map_err(|_| VernisError::Parse(format!("Invalid channel value: {s}")))?;
        Ok((v / 255.0).clamp(0.0, 1.0))
    }
}

fn parse_alpha(s: &str) -> Result<f32> {
    if let Some(pct) = s.strip_suffix('%') {
        let v: f32 = pct
            .parse()
            .map_err(|_| VernisError::Parse(format!("Invalid alpha percent: {s}")))?;
        Ok((v / 100.0).clamp(0.0, 1.0))
    } else {
        let v: f32 = s
            .parse()
            .map_err(|_| VernisError::Parse(format!("Invalid alpha value: {s}")))?;
        Ok(v.clamp(0.0, 1.0))
    }
}

fn parse_percent_or_unit(s: &str) -> Result<f32> {
    if let Some(pct) = s.strip_suffix('%') {
        let v: f32 = pct
            .parse()
            .map_err(|_| VernisError::Parse(format!("Invalid percent: {s}")))?;
        Ok((v / 100.0).clamp(0.0, 1.0))
    } else {
        let v: f32 = s
            .parse()
            .map_err(|_| VernisError::Parse(format!("Invalid unit float: {s}")))?;
        Ok(v.clamp(0.0, 1.0))
    }
}

fn parse_angle(s: &str) -> Result<f32> {
    let trimmed = s.strip_suffix("deg").unwrap_or(s);
    trimmed
        .parse::<f32>()
        .map_err(|_| VernisError::Parse(format!("Invalid angle: {s}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_color_parsing() {
        assert_eq!(Color::parse("#FFF").unwrap(), Color::WHITE);
        assert_eq!(Color::parse("#000000").unwrap(), Color::BLACK);
        let c = Color::parse("rgba(56, 189, 248, 0.5)").unwrap();
        assert!((c.r - 56.0 / 255.0).abs() < 1e-4);
        assert!((c.a - 0.5).abs() < 1e-4);
        let hsl = Color::parse("hsl(210, 100%, 50%)").unwrap();
        assert!(hsl.b > 0.9 && hsl.r < 0.05);
        let ok = Color::parse("oklch(0.7 0.15 240)").unwrap();
        assert!(ok.b > ok.r);
    }

    #[test]
    fn test_wcag_contrast() {
        let ratio = Color::WHITE.contrast_ratio(Color::BLACK);
        assert!((ratio - 21.0).abs() < 0.01);
        assert!((Color::WHITE.contrast_ratio(Color::WHITE) - 1.0).abs() < 0.01);
    }
}
