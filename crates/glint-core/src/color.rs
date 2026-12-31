use serde::{Deserialize, Serialize};
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorFormat {
    #[default]
    Hex,
    Rgb,
    Hsl,
    Hsv,
    Oklch,
}
impl ColorFormat {
    pub fn next(self) -> Self {
        use ColorFormat::*;
        match self {
            Hex => Rgb,
            Rgb => Hsl,
            Hsl => Hsv,
            Hsv => Oklch,
            Oklch => Hex,
        }
    }
}
impl Rgba8 {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
    fn encoded(self) -> [f64; 3] {
        [self.r, self.g, self.b].map(|v| v as f64 / 255.)
    }
    fn linear(self) -> [f64; 3] {
        self.encoded().map(|x| {
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        })
    }
    pub fn contrast(self, other: Self) -> f64 {
        let y = |c: Self| {
            let [r, g, b] = c.linear();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let a = y(self);
        let b = y(other);
        a.max(b) / a.min(b)
    }
    pub fn format(self, f: ColorFormat) -> String {
        use ColorFormat::*;
        match f {
            Hex => format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b),
            Rgb => format!("rgb({}, {}, {})", self.r, self.g, self.b),
            Hsl | Hsv => {
                let [r, g, b] = self.encoded();
                let max = r.max(g).max(b);
                let min = r.min(g).min(b);
                let d = max - min;
                let h = if d == 0. {
                    0.
                } else if max == r {
                    (g - b) / d
                } else if max == g {
                    (b - r) / d + 2.
                } else {
                    (r - g) / d + 4.
                };
                let h = (h * 60.).round().rem_euclid(360.) as i32;
                if f == Hsl {
                    let l = (max + min) / 2.;
                    let s = if d == 0. {
                        0.
                    } else {
                        d / (1. - (2. * l - 1.).abs())
                    };
                    format!("hsl({h}, {:.0}%, {:.0}%)", s * 100., l * 100.)
                } else {
                    let s = if max == 0. { 0. } else { d / max };
                    format!("hsv({h}, {:.0}%, {:.0}%)", s * 100., max * 100.)
                }
            }
            Oklch => {
                let [r, g, b] = self.linear();
                let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
                let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
                let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
                let light = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
                let a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
                let b = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
                let c = a.hypot(b);
                let h = if c < 1e-6 {
                    0.
                } else {
                    b.atan2(a).to_degrees().rem_euclid(360.)
                };
                format!("oklch({:.1}% {c:.3} {h:.1})", light * 100.)
            }
        }
    }
}
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tonemap {
    #[default]
    Aces,
    Reinhard,
}
/// scRGB linear 1.0 corresponds to 80 nits.
pub fn tonemap(rgb: [f32; 3], white_nits: f32, curve: Tonemap) -> Rgba8 {
    let [r, g, b] = rgb.map(|v| {
        let x = (v * 80. / white_nits.max(1.)).clamp(0., 65504.);
        let y = match curve {
            Tonemap::Aces => x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14),
            Tonemap::Reinhard => x / (1. + x),
        }
        .clamp(0., 1.);
        let srgb = if y <= 0.0031308 {
            12.92 * y
        } else {
            1.055 * y.powf(1. / 2.4) - 0.055
        };
        (srgb * 255.).round() as u8
    });
    Rgba8::rgb(r, g, b)
}
