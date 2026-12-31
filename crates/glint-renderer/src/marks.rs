use super::canvas::*;
use anyhow::Result;
use glint_core::*;
pub fn paint(c: &Canvas, v: &UiViewModel, area: Rect) -> Result<()> {
    use Annotation::*;
    let s = v.scale;
    c.clip(area, || {
        for a in v.annotations.iter().chain(v.draft) {
            match a {
                Arrow(a, b, col) => {
                    let ink = color(*col, 1.);
                    let t = ((b.y - a.y) as f32).atan2((b.x - a.x) as f32);
                    let wing = |angle: f32| {
                        xy(
                            b.x as f32 - 18. * s * angle.cos(),
                            b.y as f32 - 18. * s * angle.sin(),
                        )
                    };
                    c.line(pt(*a), pt(*b), 4. * s, ink);
                    c.path(&[wing(t - 0.56), pt(*b), wing(t + 0.56)], 4. * s, ink)?
                }
                RoundedRect(r, col) => c.rim(*r, 7. * s, 3.5 * s, color(*col, 1.)),
                Freehand(points, col) => c.path(
                    &points.iter().copied().map(pt).collect::<Vec<_>>(),
                    3. * s,
                    color(*col, 1.),
                )?,
                Highlighter(a, b, col) => c.line(pt(*a), pt(*b), 22. * s, color(*col, 0.46)),
                StepBadge(p, n, col) => {
                    c.dot(p.shift(0, 2), 17. * s, rgba(0, 0.32));
                    c.dot(*p, 16. * s, rgba(0xffffff, 0.96));
                    c.dot(*p, 14. * s, color(*col, 1.));
                    let ink = if col.contrast(Rgba8::rgb(0, 0, 0)) > 4.5 {
                        0x12151c
                    } else {
                        0xffffff
                    };
                    c.label(
                        Rect::new(p.x, p.y, 0, 0).inset(-(16. * s) as i32),
                        &n.to_string(),
                        15. * s,
                        false,
                        rgba(ink, 1.),
                    )?;
                }
                MosaicRedact(r) => {
                    // Sample each block inside the crop. Never redraw the original text at native resolution.
                    if let Some(r) = r.intersect(area) {
                        let block = (12. * s).max(8.) as i32;
                        for y in (r.y..r.bottom()).step_by(block as usize) {
                            for x in (r.x..r.right()).step_by(block as usize) {
                                let b = Rect::new(
                                    x,
                                    y,
                                    block.min(r.right() - x),
                                    block.min(r.bottom() - y),
                                );
                                let p = b.center();
                                c.image(b, Rect::new(p.x, p.y, 1, 1));
                            }
                        }
                        c.fill(r, 0., rgba(0x10151e, 0.42))
                    }
                }
            }
        }
        Ok(())
    })
}
