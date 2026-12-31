use super::{canvas::*, icons::icon, marks};
use anyhow::Result;
use glint_core::*;
const ICE: u32 = 0xe8f1ff;
pub fn draw(c: &Canvas, v: &UiViewModel) -> Result<()> {
    if v.phase == OverlayPhase::Recording {
        return bars(c, v);
    }
    c.desktop();
    let s = v.scale;
    let dim = rgba(0x080a0e, 0.46 * v.scrim);
    if v.mode != CaptureMode::ColorPicker {
        c.fill(c.bounds, 0., dim)
    }
    if let Some(r) = v.frame.filter(|r| r.w > 0 && r.h > 0) {
        let snap = v.phase == OverlayPhase::HoverSnap;
        if snap {
            c.mask(r, 12. * s, || c.image(r, r))?
        } else {
            c.image(r, r)
        }
        marks::paint(c, v, r)?;
        frame(c, v, r, snap)?;
    }
    if v.mode == CaptureMode::ColorPicker {
        loupe(c, v)?
    }
    bars(c, v)
}
fn frame(c: &Canvas, v: &UiViewModel, r: Rect, snap: bool) -> Result<()> {
    let s = v.scale;
    let px = |u: f32| (u * s).round() as i32;
    let rad = if snap { 12. * s } else { 3. * s };
    c.rim(r.inset(-2), rad + 1., 1.8, rgba(0, 0.55));
    c.rim(r.inset(-1), rad, 1., rgba(0xe2ecf8, 0.72));
    let grip = (16. * s).min(r.w.min(r.h) as f32 / 3.);
    if v.phase == OverlayPhase::Dragging && r.w > px(150.) && r.h > px(100.) {
        for i in 1..=2 {
            c.fill(
                Rect::new(r.x + r.w * i / 3, r.y, 1, r.h),
                0.,
                rgba(0xffffff, 0.12),
            );
            c.fill(
                Rect::new(r.x, r.y + r.h * i / 3, r.w, 1),
                0.,
                rgba(0xffffff, 0.12),
            );
        }
    }
    if grip > 3. && !snap {
        for (x, dx) in [(r.x - 1, 1.), (r.right() + 1, -1.)] {
            for (y, dy) in [(r.y - 1, 1.), (r.bottom() + 1, -1.)] {
                let p = |a: f32, b: f32| xy(x as f32 + a * dx, y as f32 + b * dy);
                let hot = (v.cursor.x - x).abs() < px(15.) && (v.cursor.y - y).abs() < px(15.);
                let k = grip.min(5. * s);
                let path = [
                    p(grip, 0.),
                    p(k, 0.),
                    p(0.45 * k, 0.08 * k),
                    p(0.08 * k, 0.45 * k),
                    p(0., k),
                    p(0., grip),
                ];
                c.path(&path, 4.5 * s, rgba(0, 0.26))?;
                c.path(
                    &path,
                    if hot { 3.3 * s } else { 2.5 * s },
                    rgba(ICE, if hot { 1. } else { 0.72 + 0.21 * v.highlight }),
                )?
            }
        }
        if r.w > px(90.) && r.h > px(70.) {
            for g in [
                Rect::new(r.center().x - px(10.), r.y - 3, px(20.), 4),
                Rect::new(r.center().x - px(10.), r.bottom() - 1, px(20.), 4),
                Rect::new(r.x - 3, r.center().y - px(10.), 4, px(20.)),
                Rect::new(r.right() - 1, r.center().y - px(10.), 4, px(20.)),
            ] {
                c.rim(g, 2., 1.5, rgba(0, 0.38));
                c.fill(g, 2., rgba(ICE, 0.9))
            }
        }
    }
    let text = format!("{} × {}", r.w, r.h);
    let w = px(30. + text.chars().count() as f32 * 8.);
    let mut pill =
        Rect::new(r.center().x - w / 2, r.y - px(44.), w, px(30.)).fit(v.monitor.inset(px(8.)));
    if pill.bottom() >= r.y
        || pill.intersect(v.top.inset(-5)).is_some()
        || pill.intersect(v.dock).is_some()
    {
        pill.y = r.y + px(13.);
        pill.x = r.x + px(14.);
        pill = pill.fit(v.monitor.inset(px(8.)));
        if pill.intersect(v.top).is_some() {
            pill.y = v.top.bottom() + px(9.)
        }
    }
    c.glass(pill, 10. * s)?;
    c.label(pill, &text, 14. * s, true, rgba(ICE, 1.))
}
fn bars(c: &Canvas, v: &UiViewModel) -> Result<()> {
    use Action::*;
    let s = v.scale;
    let px = |n: f32| (n * s).round() as i32;
    let ink = rgba(ICE, 0.95);
    if v.top.w > 0 {
        c.glass(v.top, 19. * s)?;
        let indicator = Rect::new(
            v.top.x + px(9. + 57. * v.indicator),
            v.top.y + px(7.),
            px(52.),
            px(42.),
        );
        c.fill(indicator, 12. * s, rgba(0xa7bfdc, 0.21));
        c.rim(indicator, 12. * s, 1., rgba(ICE, 0.12));
        c.fill(
            Rect::new(
                indicator.center().x - px(7.),
                indicator.bottom() - px(4.),
                px(14.),
                px(2.),
            ),
            s,
            rgba(0xc2dcff, 0.95),
        );
        c.fill(
            Rect::new(v.top.x + px(296.), v.top.y + px(15.), 1, px(26.)),
            0.,
            rgba(ICE, 0.16),
        );
        c.fill(
            Rect::new(v.top.x + px(347.), v.top.y + px(15.), 1, px(26.)),
            0.,
            rgba(ICE, 0.16),
        );
    }
    if v.dock.w > 0 {
        c.glass(v.dock, 17. * s)?;
        if v.phase == OverlayPhase::Recording {
            let p = v.dock.center();
            let t = v.elapsed as u32;
            c.dot(
                Point::new(v.dock.x + px(21.), p.y),
                5. * s,
                rgba(0xff5454, 0.75 + 0.25 * (v.elapsed * 5.).cos()),
            );
            c.label(
                Rect::new(v.dock.x + px(31.), v.dock.y, px(76.), v.dock.h),
                &format!("{:02}:{:02}", t / 60, t % 60),
                17. * s,
                true,
                ink,
            )?;
        }
    }
    let hover = v.hit(v.cursor);
    for b in &v.buttons {
        let a = b.action;
        let r = b.rect;
        let active = matches!(a,Tool(t) if Some(t)==v.tool)
            || matches!(a, Audio if v.audio)
            || matches!(a, Instant if v.instant);
        if matches!(a, Ocr | Copy) {
            c.fill(
                Rect::new(r.x - px(6.), r.y + px(9.), 1, r.h - px(18.)),
                0.,
                rgba(ICE, 0.17),
            )
        }
        let primary = matches!(a, Copy | Start);
        let hovered = Some(a) == hover;
        if primary || hovered || active {
            c.fill(
                r.inset(1),
                11. * s,
                if primary {
                    rgba(if hovered { 0xffffff } else { 0xdfeafa }, 1.)
                } else if a == Close {
                    rgba(0xf15959, 0.6)
                } else if a == Instant && v.instant {
                    rgba(0xffd166, if hovered { 0.24 } else { 0.16 })
                } else {
                    rgba(0xbbd5fa, if active { 0.22 } else { 0.12 })
                },
            );
        }
        let mut col = if primary {
            rgba(0x131b27, 1.)
        } else if a == Swatch {
            color(v.swatch, 1.)
        } else if a == Instant && v.instant {
            rgba(0xffd878, 1.)
        } else {
            ink
        };
        if (a == Undo && v.annotations.is_empty())
            || (a == Audio && !v.audio)
            || (a == Instant && !v.instant)
        {
            col.a = 0.45
        }
        if a == Pause && v.paused {
            c.path(
                &[
                    pt(r.center().shift(-6, -9)),
                    pt(r.center().shift(8, 0)),
                    pt(r.center().shift(-6, 9)),
                    pt(r.center().shift(-6, -9)),
                ],
                2. * s,
                col,
            )?
        } else {
            let pos = if primary {
                Point::new(r.x + px(22.), r.center().y)
            } else {
                r.center()
            };
            icon(
                c,
                a,
                pos,
                s * if matches!(a, Mode(_)) { 1. } else { 0.89 },
                col,
            )?;
        }
        if primary {
            c.label(
                Rect::new(r.x + px(34.), r.y, r.w - px(42.), r.h),
                if a == Copy { "Copy" } else { "Record" },
                14. * s,
                false,
                col,
            )?
        }
    }
    if let Some(a) = hover
        && v.phase != OverlayPhase::Recording
    {
        let b = v.buttons.iter().find(|b| b.action == a).unwrap().rect;
        let label = match a {
            Mode(CaptureMode::Region) => "Region   1",
            Mode(CaptureMode::Window) => "Window   2",
            Mode(CaptureMode::Record) => "Record   3",
            Mode(CaptureMode::Ocr) => "Extract text   4",
            Mode(CaptureMode::ColorPicker) => "Pick color   5",
            Instant => {
                if v.instant {
                    "Instant copy: ON   I · Hold Shift to edit"
                } else {
                    "Instant copy: OFF   I · Opens edit dock"
                }
            }
            Close => "Close   Esc",
            Tool(crate_tool::Arrow) => "Arrow",
            Tool(crate_tool::Box) => "Box",
            Tool(crate_tool::Pen) => "Pen",
            Tool(crate_tool::Highlighter) => "Highlighter",
            Tool(crate_tool::Mosaic) => "Mosaic",
            Tool(crate_tool::Step) => "Step",
            Swatch => "Next color",
            Redact => "Auto-redact   X",
            Undo => "Undo   Ctrl+Z",
            Ocr => "Extract text   O",
            Pin => "Pin   P",
            Save => "Save   Ctrl+S",
            Copy => "Copy   Enter",
            Audio => "System audio",
            Start => "Record   Enter",
            _ => "",
        };
        let w = px(20. + label.len() as f32 * 7.);
        let tip = Rect::new(
            b.center().x - w / 2,
            if b.bottom() + px(52.) < v.monitor.bottom() {
                b.bottom() + px(16.)
            } else {
                b.y - px(44.)
            },
            w,
            px(28.),
        )
        .fit(v.monitor.inset(5));
        c.glass(tip, 8. * s)?;
        c.label(tip, label, 12. * s, false, ink)?;
    }
    Ok(())
}
use glint_core::Tool as crate_tool;
fn loupe(c: &Canvas, v: &UiViewModel) -> Result<()> {
    let s = v.scale;
    let px = |n: f32| (n * s).round() as i32;
    let d = px(148.);
    let p = v.loupe;
    let label = v.sample.format(v.format);
    let w = px((58. + label.len() as f32 * 8.).max(148.));
    let x = if p.x + w + px(34.) > v.monitor.right() {
        p.x - w - px(30.)
    } else {
        p.x + px(30.)
    };
    let group = Rect::new(x, p.y - d / 2, w, d + px(50.)).fit(v.monitor.inset(px(12.)));
    let lens = Rect::new(group.center().x - d / 2, group.y, d, d);
    c.glass(lens, px(38.) as f32)?;
    let z = v.zoom;
    let n = d / (2 * z) + 1;
    let dst = Rect::new(
        lens.center().x - n * z - z / 2,
        lens.center().y - n * z - z / 2,
        (2 * n + 1) * z,
        (2 * n + 1) * z,
    );
    c.mask(lens.inset(px(5.)), 33. * s, || {
        c.image(
            dst,
            Rect::new(v.cursor.x - n, v.cursor.y - n, 2 * n + 1, 2 * n + 1),
        );
        for i in 0..=2 * n {
            c.fill(Rect::new(dst.x + i * z, dst.y, 1, dst.h), 0., rgba(0, 0.16));
            c.fill(Rect::new(dst.x, dst.y + i * z, dst.w, 1), 0., rgba(0, 0.16));
        }
    })?;
    let reticle = Rect::new(dst.x + n * z, dst.y + n * z, z, z);
    c.rim(reticle.inset(-1), 1., 3., rgba(0, 0.8));
    c.rim(reticle, 1., 1.6, rgba(0xffffff, 1.));
    let pill = Rect::new(group.x, lens.bottom() + px(8.), w, px(40.));
    c.glass(pill, 13. * s)?;
    let chip = Point::new(pill.x + px(22.), pill.center().y);
    c.dot(chip, 10. * s, rgba(ICE, 0.8));
    c.dot(chip, 9. * s, color(v.sample, 1.));
    c.label(
        Rect::new(pill.x + px(34.), pill.y, pill.w - px(40.), pill.h),
        &label,
        14. * s,
        true,
        rgba(ICE, 1.),
    )?;
    if v.average {
        c.dot(chip.shift(px(10.), px(9.)), 3. * s, rgba(ICE, 1.))
    }
    Ok(())
}
