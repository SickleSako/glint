use crate::*;
use OverlayPhase::*;
fn motion(s: &mut AppState, p: Point) {
    s.cursor = p;
    if s.mode == CaptureMode::ColorPicker {
        s.loupe.aim(p)
    }
    s.animating = true;
    if let Some((start, a)) = &mut s.draft {
        if let Some(b) = s.selection {
            a.update(*start, p.clamp(b))
        }
    } else if let Some(d) = s.drag {
        s.selection = Some(if d.handle == ResizeHandle::Outside {
            Rect::from_points(d.start, p.clamp(s.bounds))
        } else {
            d.rect
                .resize(d.handle, p.shift(-d.start.x, -d.start.y), s.bounds)
        });
    } else if s.phase == HoverSnap && s.mode == CaptureMode::Window {
        let snap = s
            .windows
            .iter()
            .find(|r| r.contains(p))
            .and_then(|r| r.intersect(s.bounds));
        if let Some(r) = snap {
            if s.selection.is_none() {
                s.snap_a = Spring2D::at(r.origin());
                s.snap_b = Spring2D::at(r.end())
            }
            s.snap_a.aim(r.origin());
            s.snap_b.aim(r.end());
        }
        s.selection = snap;
    }
}
fn adjust(s: &mut AppState) {
    s.phase = Adjusting;
    s.slide = Spring::at(0.35);
    s.slide.target = 1.;
    s.highlight.target = 1.;
    s.animating = true;
}
fn invoke(s: &mut AppState, a: Action) -> Vec<Effect> {
    use Action::*;
    if s.phase == Recording {
        return match a {
            Close | Stop => {
                s.phase = Hidden;
                vec![Effect::Stop, Effect::Hide]
            }
            Pause => {
                s.paused = !s.paused;
                vec![Effect::Pause(s.paused)]
            }
            Audio => {
                s.audio = !s.audio;
                vec![Effect::Audio(s.audio)]
            }
            _ => vec![],
        };
    }
    match a {
        Close => {
            s.phase = Hidden;
            return vec![Effect::Hide];
        }
        Mode(mode) => {
            s.mode = mode;
            s.loupe = Spring2D::at(s.cursor);
            s.phase = HoverSnap;
            s.selection = None;
            s.drag = None;
            s.tool = None;
            s.draft = None;
            s.history = History::default();
            s.slide = Spring::default();
            s.highlight = Spring::default();
            s.indicator.target = mode as u8 as f32;
            motion(s, s.cursor);
        }
        Format => s.format = s.format.next(),
        Average => s.average = !s.average,
        Audio => s.audio = !s.audio,
        Instant => {
            s.instant = !s.instant;
            return vec![Effect::Instant(s.instant)];
        }
        Fullscreen if s.mode != CaptureMode::ColorPicker => {
            if let Some(r) = s.active_monitor().bounds.intersect(s.bounds) {
                s.selection = Some(r);
                s.drag = None;
                s.draft = None;
                s.tool = None;
                s.history = History::default();
                if s.mode == CaptureMode::Ocr {
                    return invoke(s, Action::Ocr);
                }
                if s.mode == CaptureMode::Region && s.instant && !s.hold_edit {
                    return invoke(s, Action::Copy);
                }
                adjust(s);
            }
        }
        Copy if s.mode == CaptureMode::ColorPicker => {
            s.phase = Hidden;
            return vec![Effect::Color(s.sample, s.format), Effect::Hide];
        }
        _ => {
            let Some(r) = s.selection.filter(|r| r.w > 0 && r.h > 0) else {
                return vec![];
            };
            match a {
                Tool(t) => {
                    s.tool = if s.tool == Some(t) { None } else { Some(t) };
                    s.phase = if s.tool.is_some() {
                        Annotating
                    } else {
                        Adjusting
                    }
                }
                Undo => s.history.undo(),
                Redo => s.history.redo(),
                Swatch => s.swatch = (s.swatch + 1) % SWATCHES.len(),
                Redact => return vec![Effect::Ocr(r, true)],
                Start | Copy if s.mode == CaptureMode::Record => {
                    if let Some(r) = r.mod2() {
                        s.phase = Recording;
                        s.selection = Some(r);
                        s.slide = Spring::at(1.);
                        s.elapsed = 0.;
                        s.paused = false;
                        return vec![Effect::Record(r, s.audio)];
                    }
                }
                Copy | Pin | Save | Ocr => {
                    s.phase = Hidden;
                    return vec![
                        match a {
                            Save => Effect::Save(r),
                            Pin => Effect::Pin(r),
                            Ocr => Effect::Ocr(r, false),
                            _ => Effect::Copy(r),
                        },
                        Effect::Hide,
                    ];
                }
                _ => {}
            }
        }
    }
    vec![]
}
pub fn reduce(s: &mut AppState, event: InputEvent) -> Vec<Effect> {
    use InputEvent::*;
    match event {
        Open {
            mode,
            bounds,
            monitors,
            windows,
            cursor,
            format,
            audio,
            instant,
        } => {
            *s = AppState {
                mode,
                bounds,
                monitors,
                windows,
                cursor,
                format,
                audio,
                instant,
                phase: HoverSnap,
                zoom: 10,
                loupe: Spring2D::at(cursor),
                indicator: Spring::at(mode as u8 as f32),
                scrim: Spring::at(0.35),
                ..Default::default()
            };
            s.scrim.target = 1.;
            motion(s, cursor);
        }
        Reset => *s = AppState::default(),
        _ if s.phase == Hidden => {}
        Tick(dt) => {
            let dt = dt.max(0.);
            s.animating = s.scrim.tick(dt, 85.)
                | s.slide.tick(dt, 85.)
                | s.indicator.tick(dt, 65.)
                | s.snap_a.tick(dt, 65.)
                | s.snap_b.tick(dt, 65.)
                | s.loupe.tick(dt, 95.)
                | s.highlight.tick(dt, 75.);
            if s.phase == Recording && !s.paused {
                s.elapsed += dt
            }
        }
        Sample(c) => s.sample = c,
        Wheel(delta) => s.zoom = (s.zoom + delta.signum() * 2).clamp(4, 30),
        Invoke(a) => return invoke(s, a),
        Move(p) => motion(s, p),
        Down(p) => {
            let v = s.view();
            if let Some(a) = v.hit(p) {
                return invoke(s, a);
            }
            if v.top.contains(p) || v.dock.contains(p) || s.phase == Recording {
                return vec![];
            }
            motion(s, p);
            if s.mode == CaptureMode::ColorPicker {
                return invoke(s, Action::Copy);
            }
            if s.phase == HoverSnap && s.mode == CaptureMode::Window && s.selection.is_some() {
                if s.instant && !s.hold_edit {
                    return invoke(s, Action::Copy);
                }
                adjust(s);
                return vec![];
            }
            if let Some(t) = s.tool
                && s.selection.is_some_and(|r| r.contains(p))
            {
                let n = s
                    .history
                    .items()
                    .iter()
                    .filter(|a| matches!(a, Annotation::StepBadge(..)))
                    .count() as u32
                    + 1;
                s.draft = Some((p, Annotation::begin(t, p, SWATCHES[s.swatch], n)));
                return vec![];
            }
            let rect = s.selection.unwrap_or_default();
            let handle = s
                .selection
                .map(|r| r.hit(p, (7. * s.active_monitor().scale()) as i32))
                .unwrap_or(ResizeHandle::Outside);
            if handle == ResizeHandle::Outside {
                s.history = History::default();
                s.selection = Some(Rect::from_points(p, p));
                s.tool = None;
            }
            s.drag = Some(Drag {
                start: p,
                rect,
                handle,
            });
            s.phase = Dragging;
            s.slide = Spring::default();
            s.highlight.target = 1.;
        }
        Up(p) => {
            if s.draft.is_some() || s.drag.is_some() {
                motion(s, p)
            }
            if let Some((_, a)) = s.draft.take() {
                s.history.push(a)
            }
            if let Some(d) = s.drag.take() {
                if s.selection.is_none_or(|r| r.w < 1 || r.h < 1) {
                    s.selection = None;
                    s.phase = HoverSnap
                } else if s.mode == CaptureMode::Ocr {
                    return invoke(s, Action::Ocr);
                } else if s.mode == CaptureMode::Region
                    && s.tool.is_none()
                    && d.handle == ResizeHandle::Outside
                    && s.instant
                    && !s.hold_edit
                    && s.selection.is_some_and(|r| r.w >= 2 && r.h >= 2)
                {
                    return invoke(s, Action::Copy);
                } else {
                    adjust(s);
                    if s.tool.is_some() {
                        s.phase = Annotating
                    }
                }
            }
        }
        HoldEdit(h) => s.hold_edit = h,
        Sensitive(boxes) => {
            if let Some(r) = s.selection {
                for b in boxes {
                    if let Some(b) = b.intersect(r) {
                        s.history.push(Annotation::MosaicRedact(b))
                    }
                }
            }
        }
        Nudge(x, y) => {
            if let Some(r) = s.selection
                && s.phase != Recording
            {
                s.selection = Some(r.shift(x, y).fit(s.bounds))
            }
        }
        CancelDrag => {
            s.draft = None;
            if s.drag.take().is_some() {
                if s.selection.is_none_or(|r| r.w < 1 || r.h < 1) {
                    s.selection = None;
                    s.phase = HoverSnap;
                } else {
                    adjust(s);
                    if s.tool.is_some() {
                        s.phase = Annotating;
                    }
                }
            }
        }
    }
    vec![]
}
