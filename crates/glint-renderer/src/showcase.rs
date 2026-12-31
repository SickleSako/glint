//! Deterministic layered landscape. QA never needs to save a user's screen.
use glint_core::*;
fn noise(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}
fn smooth(x: f32, seed: u32) -> f32 {
    let i = x.floor() as u32;
    let t = x.fract();
    noise(i + seed) * (1. - t) + noise(i + seed + 1) * t
}
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}
pub fn backdrop() -> CapturedDesktop {
    let r = Rect::new(0, 0, 1600, 1000);
    let mut desktop = CapturedDesktop::blank(
        r,
        vec![MonitorInfo {
            bounds: r,
            dpi: 120,
        }],
    );
    let layers = [
        [164., 146., 135.],
        [125., 132., 130.],
        [83., 112., 117.],
        [50., 84., 91.],
        [24., 60., 69.],
        [13., 39., 46.],
        [7., 24., 30.],
    ];
    for x in 0..r.w {
        let u = x as f32 / r.w as f32;
        let ridges: [f32; 7] = std::array::from_fn(|i| {
            let seed = i as u32 * 871;
            let mut h = 0.;
            for j in 0..9 {
                let f = 2f32.powi(j);
                h += (smooth(u * 6. * f, seed + 17 * j as u32) - 0.5) * 0.14 / f.powf(0.77)
            }
            let valley = 0.55 + (i as f32 * 3.75).sin() * 0.28;
            0.49 + 0.091 * i as f32 + h - (u - valley).abs() * (0.38 + i as f32 * 0.024)
        });
        for y in 0..r.h {
            let v = y as f32 / r.h as f32;
            let radius = (((u - 0.638) * 1.6).powi(2) + (v - 0.348).powi(2)).sqrt();
            let sky = mix([71., 121., 150.], [255., 200., 145.], v * 2.45);
            let mut rgb = mix(sky, [255., 220., 161.], (-radius * 3.9).exp());
            if radius < 0.057 {
                rgb = mix(rgb, [255., 250., 221.], (0.057 - radius) * 1000.)
            }
            for (i, base) in layers.iter().enumerate() {
                let depth = v - ridges[i];
                if depth >= 0. {
                    let mist = (depth * 4.).min(0.64) * (1. - i as f32 / 6.);
                    rgb = mix(*base, [255., 207., 160.], mist);
                    rgb = mix(
                        rgb,
                        [255., 186., 113.],
                        (-radius * 5.).exp() * (1. - i as f32 / 7.),
                    );
                }
            }
            let grain = (noise((x + y * r.w) as u32) - 0.5) * 5.;
            let [r1, g, b] = rgb.map(|v| (v + grain) as u8);
            let i = ((x + y * r.w) * 4) as usize;
            desktop.pixels[i..i + 4].copy_from_slice(&[b, g, r1, 255])
        }
    }
    // Conifers break up the nearer ridgelines.
    for i in 0..750u32 {
        let x = (noise(i + 300) * 1599.) as i32;
        let top =
            810 + (x as f32 * 0.0038).sin().mul_add(44., 0.) as i32 + (noise(i + 99) * 140.) as i32;
        let h = (noise(i + 133) * 110.) as i32 + 28;
        for j in 0..r.h - top {
            let half = if j >= h {
                (h / 15).max(2)
            } else {
                (j as f32 * (0.055 + noise(i * 453 + j as u32) * 0.115)) as i32
            };
            for xx in (x - half).max(0)..=(x + half).min(r.w - 1) {
                if top + j >= r.h {
                    break;
                }
                let k = (((top + j) * r.w + xx) * 4) as usize;
                desktop.pixels[k..k + 3].copy_from_slice(&[30, 25, 10])
            }
        }
    }
    desktop
}
