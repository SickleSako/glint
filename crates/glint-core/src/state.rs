use crate::*;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureMode {
    #[default]
    Region,
    Window,
    Record,
    Ocr,
    ColorPicker,
}
pub const MODES: [CaptureMode; 5] = [
    CaptureMode::Region,
    CaptureMode::Window,
    CaptureMode::Record,
    CaptureMode::Ocr,
    CaptureMode::ColorPicker,
];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverlayPhase {
    #[default]
    Hidden,
    HoverSnap,
    Dragging,
    Adjusting,
    Annotating,
    Recording,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Mode(CaptureMode),
    Close,
    Tool(Tool),
    Redact,
    Swatch,
    Undo,
    Redo,
    Ocr,
    Pin,
    Save,
    Copy,
    Start,
    Pause,
    Audio,
    Stop,
    Format,
    Average,
    Fullscreen,
    Instant,
}
#[derive(Debug)]
pub enum InputEvent {
    Reset,
    Open {
        mode: CaptureMode,
        bounds: Rect,
        monitors: Vec<MonitorInfo>,
        windows: Vec<Rect>,
        cursor: Point,
        format: ColorFormat,
        audio: bool,
        instant: bool,
    },
    Move(Point),
    Down(Point),
    Up(Point),
    Sample(Rgba8),
    Wheel(i32),
    Tick(f32),
    Invoke(Action),
    Sensitive(Vec<Rect>),
    Nudge(i32, i32),
    HoldEdit(bool),
    CancelDrag,
}
#[derive(Debug, PartialEq)]
pub enum Effect {
    Hide,
    Copy(Rect),
    Save(Rect),
    Pin(Rect),
    Ocr(Rect, bool),
    Color(Rgba8, ColorFormat),
    Record(Rect, bool),
    Pause(bool),
    Audio(bool),
    Instant(bool),
    Stop,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Drag {
    pub start: Point,
    pub rect: Rect,
    pub handle: ResizeHandle,
}
#[derive(Default)]
pub struct AppState {
    pub(crate) mode: CaptureMode,
    pub(crate) phase: OverlayPhase,
    pub(crate) bounds: Rect,
    pub(crate) monitors: Vec<MonitorInfo>,
    pub(crate) windows: Vec<Rect>,
    pub(crate) cursor: Point,
    pub(crate) selection: Option<Rect>,
    pub(crate) drag: Option<Drag>,
    pub(crate) tool: Option<Tool>,
    pub(crate) history: History,
    pub(crate) draft: Option<(Point, Annotation)>,
    pub(crate) swatch: usize,
    pub(crate) format: ColorFormat,
    pub(crate) average: bool,
    pub(crate) zoom: i32,
    pub(crate) sample: Rgba8,
    pub(crate) scrim: Spring,
    pub(crate) slide: Spring,
    pub(crate) indicator: Spring,
    pub(crate) loupe: Spring2D,
    pub(crate) snap_a: Spring2D,
    pub(crate) snap_b: Spring2D,
    pub(crate) highlight: Spring,
    pub(crate) animating: bool,
    pub(crate) elapsed: f32,
    pub(crate) paused: bool,
    pub(crate) audio: bool,
    pub(crate) instant: bool,
    pub(crate) hold_edit: bool,
}
pub const SWATCHES: [Rgba8; 6] = [
    Rgba8::rgb(255, 109, 85),
    Rgba8::rgb(255, 199, 83),
    Rgba8::rgb(80, 210, 169),
    Rgba8::rgb(103, 165, 255),
    Rgba8::rgb(250, 250, 255),
    Rgba8::rgb(28, 32, 40),
];
#[derive(Clone, Copy, Debug)]
pub struct Button {
    pub action: Action,
    pub rect: Rect,
}
pub struct UiViewModel<'a> {
    pub mode: CaptureMode,
    pub phase: OverlayPhase,
    pub cursor: Point,
    pub selection: Option<Rect>,
    pub frame: Option<Rect>,
    pub monitor: Rect,
    pub scale: f32,
    pub top: Rect,
    pub dock: Rect,
    pub buttons: Vec<Button>,
    pub indicator: f32,
    pub scrim: f32,
    pub highlight: f32,
    pub tool: Option<Tool>,
    pub swatch: Rgba8,
    pub annotations: &'a [Annotation],
    pub draft: Option<&'a Annotation>,
    pub format: ColorFormat,
    pub average: bool,
    pub zoom: i32,
    pub sample: Rgba8,
    pub loupe: Point,
    pub animating: bool,
    pub elapsed: f32,
    pub paused: bool,
    pub audio: bool,
    pub instant: bool,
}
impl UiViewModel<'_> {
    pub fn hit(&self, p: Point) -> Option<Action> {
        self.buttons
            .iter()
            .find(|b| b.rect.contains(p))
            .map(|b| b.action)
    }
}
impl AppState {
    pub fn cursor(&self) -> Point {
        self.cursor
    }
    pub fn phase(&self) -> OverlayPhase {
        self.phase
    }
    pub fn mode(&self) -> CaptureMode {
        self.mode
    }
    pub fn selection(&self) -> Option<Rect> {
        self.selection
    }
    pub fn average(&self) -> bool {
        self.average
    }
    pub fn active_monitor(&self) -> MonitorInfo {
        let anchor = if matches!(
            self.phase,
            OverlayPhase::Adjusting | OverlayPhase::Annotating | OverlayPhase::Recording
        ) {
            self.selection.map(Rect::center).unwrap_or(self.cursor)
        } else {
            self.cursor
        };
        self.monitors
            .iter()
            .find(|m| m.bounds.contains(anchor))
            .copied()
            .unwrap_or(MonitorInfo {
                bounds: self.bounds,
                dpi: 96,
            })
    }
    pub fn view(&self) -> UiViewModel<'_> {
        use Action::*;
        let mon = self.active_monitor();
        let m = mon.bounds;
        let s = mon.scale().min((m.w as f32 / 660.).max(0.5));
        let px = |v: f32| (v * s).round() as i32;
        let mut buttons = Vec::with_capacity(20);
        let mut top = Rect::default();
        let mut dock = Rect::default();
        let recording = self.phase == OverlayPhase::Recording;
        if !recording && self.phase != OverlayPhase::Hidden {
            let top_w = px(400.);
            top = Rect::new(
                m.center().x - top_w / 2,
                m.y + px(24. - 14. * (1. - self.scrim.value)),
                top_w,
                px(56.),
            );
            for (i, mode) in MODES.iter().enumerate() {
                buttons.push(Button {
                    action: Mode(*mode),
                    rect: Rect::new(
                        top.x + px(7. + i as f32 * 57.),
                        top.y + px(6.),
                        px(56.),
                        px(44.),
                    ),
                })
            }
            buttons.push(Button {
                action: Instant,
                rect: Rect::new(top.x + px(302.), top.y + px(6.), px(42.), px(44.)),
            });
            buttons.push(Button {
                action: Close,
                rect: Rect::new(top.x + px(351.), top.y + px(6.), px(42.), px(44.)),
            });
        }
        if let Some(r) = self.selection.filter(|_| {
            matches!(
                self.phase,
                OverlayPhase::Adjusting | OverlayPhase::Annotating | OverlayPhase::Recording
            )
        }) {
            let actions: &[(Action, f32)] = if recording {
                &[(Pause, 42.), (Audio, 42.), (Stop, 44.)]
            } else if self.mode == CaptureMode::Record {
                &[(Audio, 46.), (Start, 124.)]
            } else {
                &[
                    (Tool(crate::Tool::Arrow), 40.),
                    (Tool(crate::Tool::Box), 40.),
                    (Tool(crate::Tool::Pen), 40.),
                    (Tool(crate::Tool::Highlighter), 40.),
                    (Tool(crate::Tool::Mosaic), 40.),
                    (Redact, 40.),
                    (Tool(crate::Tool::Step), 40.),
                    (Swatch, 40.),
                    (Undo, 40.),
                    (Ocr, 42.),
                    (Pin, 42.),
                    (Save, 42.),
                    (Copy, 94.),
                ]
            };
            let pad = if recording { 112. } else { 7. };
            let gap = |i: usize| if matches!(i, 9 | 12) { 12. } else { 0. };
            let w = px(pad
                + 7.
                + actions
                    .iter()
                    .enumerate()
                    .map(|(i, a)| a.1 + gap(i))
                    .sum::<f32>());
            let h = px(54.);
            let y = if r.bottom() + px(18.) + h <= m.bottom() - px(8.) {
                r.bottom() + px(18.)
            } else if r.y - h - px(18.) > top.bottom() + px(8.) {
                r.y - h - px(18.)
            } else {
                m.bottom() - h - px(18.)
            };
            dock = Rect::new(
                r.center().x - w / 2,
                y + px(12. * (1. - self.slide.value)),
                w,
                h,
            )
            .fit(m.inset(px(6.)));
            let mut x = pad;
            for (i, &(action, width)) in actions.iter().enumerate() {
                x += gap(i);
                buttons.push(Button {
                    action,
                    rect: Rect::new(dock.x + px(x), dock.y + px(6.), px(width), px(42.)),
                });
                x += width;
            }
        }
        UiViewModel {
            mode: self.mode,
            phase: self.phase,
            cursor: self.cursor,
            selection: self.selection,
            frame: if self.phase == OverlayPhase::HoverSnap && self.mode == CaptureMode::Window {
                self.selection
                    .map(|_| Rect::from_points(self.snap_a.position(), self.snap_b.position()))
            } else {
                self.selection
            },
            monitor: m,
            scale: s,
            top,
            dock,
            buttons,
            indicator: self.indicator.value,
            scrim: self.scrim.value,
            highlight: self.highlight.value,
            tool: self.tool,
            swatch: SWATCHES[self.swatch],
            annotations: self.history.items(),
            draft: self.draft.as_ref().map(|d| &d.1),
            format: self.format,
            average: self.average,
            zoom: self.zoom,
            sample: self.sample,
            loupe: self.loupe.position(),
            animating: self.animating,
            elapsed: self.elapsed,
            paused: self.paused,
            audio: self.audio,
            instant: self.instant,
        }
    }
}
