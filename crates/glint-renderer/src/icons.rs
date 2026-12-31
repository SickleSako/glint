use super::canvas::*;
use anyhow::Result;
use glint_core::*;
/// Icons share a 24-unit grid, round caps and a single optical stroke weight.
pub fn icon(c: &Canvas, a: Action, center: Point, s: f32, ink: Color) -> Result<()> {
    use Action::*;
    use glint_core::Tool as T;
    let p = |x: i32, y: i32| {
        center.shift(
            ((x - 12) as f32 * s).round() as i32,
            ((y - 12) as f32 * s).round() as i32,
        )
    };
    let r = |x, y, w, h| Rect::from_points(p(x, y), p(x + w, y + h));
    let w = 1.7 * s;
    let line = |points: &[(i32, i32)]| -> Result<()> {
        let mut buf = [xy(0., 0.); 12];
        let n = points.len().min(buf.len());
        for (dst, &(x, y)) in buf.iter_mut().zip(points.iter().take(n)) {
            *dst = pt(p(x, y));
        }
        c.path(&buf[..n], w, ink)
    };
    let corners = || -> Result<()> {
        for path in [
            [(3, 8), (3, 4), (8, 4)],
            [(16, 4), (21, 4), (21, 8)],
            [(21, 16), (21, 20), (16, 20)],
            [(8, 20), (3, 20), (3, 16)],
        ] {
            line(&path)?
        }
        Ok(())
    };
    match a {
        Mode(CaptureMode::Region) => {
            corners()?;
            line(&[(7, 12), (17, 12)])?;
            line(&[(12, 8), (12, 16)])?
        }
        Mode(CaptureMode::Window) => {
            c.rim(r(2, 4, 20, 16), 3. * s, w, ink);
            line(&[(3, 9), (21, 9)])?;
            c.dot(p(6, 7), s, ink)
        }
        Mode(CaptureMode::Record) | Start => {
            c.rim(r(2, 2, 20, 20), 10. * s, w, ink);
            c.dot(center, 5. * s, rgba(0xff6b65, 1.))
        }
        Mode(CaptureMode::Ocr) | Ocr => {
            corners()?;
            line(&[(8, 9), (8, 8), (16, 8), (16, 9)])?;
            line(&[(12, 8), (12, 16)])?;
            line(&[(10, 16), (14, 16)])?
        }
        Mode(CaptureMode::ColorPicker) => {
            line(&[(5, 15), (13, 7), (17, 11), (9, 19), (4, 20), (5, 15)])?;
            line(&[(11, 5), (19, 13)])?;
            line(&[(14, 7), (18, 3), (21, 6), (17, 10)])?
        }
        Close => {
            line(&[(6, 6), (18, 18)])?;
            line(&[(18, 6), (6, 18)])?
        }
        Tool(T::Arrow) => {
            line(&[(4, 20), (19, 5)])?;
            line(&[(8, 5), (19, 5), (19, 16)])?
        }
        Tool(T::Box) => c.rim(r(3, 5, 18, 14), 3. * s, w, ink),
        Tool(T::Pen) => {
            line(&[(4, 15), (16, 3), (21, 8), (9, 20), (3, 21), (4, 15)])?;
            line(&[(13, 6), (18, 11)])?
        }
        Tool(T::Highlighter) => {
            line(&[(14, 3), (5, 12), (12, 19), (21, 10)])?;
            line(&[(6, 14), (3, 18), (6, 21), (10, 17)])?;
            line(&[(14, 21), (21, 21)])?
        }
        Tool(T::Mosaic) => {
            for i in 0..3 {
                for j in 0..3 {
                    c.fill(
                        r(4 + i * 6, 4 + j * 6, 4, 4),
                        s,
                        Color {
                            a: if (i + j) % 2 == 0 { ink.a } else { 0.45 },
                            ..ink
                        },
                    )
                }
            }
        }
        Redact => {
            line(&[
                (12, 3),
                (14, 9),
                (20, 11),
                (14, 13),
                (12, 20),
                (10, 13),
                (4, 11),
                (10, 9),
                (12, 3),
            ])?;
            line(&[(19, 2), (19, 6)])?;
            line(&[(17, 4), (21, 4)])?
        }
        Tool(T::Step) => {
            c.rim(r(3, 3, 18, 18), 9. * s, w, ink);
            line(&[(10, 10), (13, 8), (13, 16)])?
        }
        Swatch => {
            c.dot(center, 8. * s, ink);
            c.rim(r(2, 2, 20, 20), 10. * s, 1., rgba(0xffffff, 0.42))
        }
        Undo | Redo => {
            line(&[
                (4, 9),
                (14, 9),
                (18, 10),
                (20, 13),
                (20, 16),
                (18, 19),
                (14, 20),
            ])?;
            line(&[(9, 4), (4, 9), (9, 14)])?
        }
        Pin => {
            line(&[(12, 3), (21, 12)])?;
            line(&[
                (13, 5),
                (8, 10),
                (5, 10),
                (3, 12),
                (12, 21),
                (14, 19),
                (14, 16),
                (19, 11),
            ])?;
            line(&[(8, 16), (3, 21)])?
        }
        Save => {
            line(&[(12, 3), (12, 15)])?;
            line(&[(7, 10), (12, 15), (17, 10)])?;
            line(&[(3, 15), (3, 20), (21, 20), (21, 15)])?
        }
        Copy => {
            c.rim(r(8, 8, 13, 13), 3. * s, w, ink);
            line(&[(5, 16), (3, 15), (3, 5), (5, 3), (15, 3), (16, 5)])?
        }
        Pause => {
            c.fill(r(6, 4, 4, 16), s, ink);
            c.fill(r(14, 4, 4, 16), s, ink)
        }
        Stop => c.fill(r(5, 5, 14, 14), 3. * s, rgba(0xff6767, 1.)),
        Audio => {
            line(&[(3, 9), (7, 9), (12, 5), (12, 19), (7, 15), (3, 15), (3, 9)])?;
            line(&[(16, 9), (17, 12), (16, 15)])?;
            line(&[(19, 6), (21, 12), (19, 18)])?
        }
        Instant => {
            line(&[
                (13, 3),
                (6, 13),
                (12, 13),
                (11, 21),
                (18, 11),
                (12, 11),
                (13, 3),
            ])?;
        }
        Format | Average | Fullscreen => {}
    }
    Ok(())
}
