use crate::*;
use CaptureMode::*;
use InputEvent::*;
use OverlayPhase::*;
use ResizeHandle as H;
const DESKTOP: Rect = Rect::new(-1920, -200, 4480, 1640);
const START: Point = Point::new(300, 300);
const END: Point = Point::new(1101, 901);
const REGION: Rect = Rect::new(300, 300, 801, 601);
fn open(mode: CaptureMode) -> AppState {
    let mut s = AppState::default();
    reduce(
        &mut s,
        Open {
            mode,
            bounds: DESKTOP,
            monitors: vec![
                MonitorInfo {
                    bounds: Rect::new(-1920, -200, 1920, 1080),
                    dpi: 144,
                },
                MonitorInfo {
                    bounds: Rect::new(0, 0, 2560, 1440),
                    dpi: 96,
                },
            ],
            windows: vec![REGION, Rect::new(100, 100, 1800, 1100)],
            cursor: START,
            format: ColorFormat::Hex,
            audio: true,
            instant: false,
        },
    );
    reduce(&mut s, Tick(1.));
    s
}
fn select(mode: CaptureMode) -> AppState {
    let mut s = open(mode);
    reduce(&mut s, Down(START));
    reduce(&mut s, Move(END));
    reduce(&mut s, Up(END));
    reduce(&mut s, Tick(1.));
    s
}
#[test]
fn virtual_coordinates() {
    let r = Rect::from_points(Point::new(40, 90), Point::new(-801, -17));
    assert_eq!(r, Rect::new(-801, -17, 841, 107));
    assert!(r.contains(r.origin()));
    assert!(!r.contains(r.end()));
    assert_eq!(
        r.intersect(Rect::new(0, 0, 200, 200)),
        Some(Rect::new(0, 0, 40, 90))
    );
    assert_eq!(
        r.shift(-5000, -5000).fit(DESKTOP).origin(),
        DESKTOP.origin()
    );
    assert!(r.intersect(Rect::new(40, 90, 30, 30)).is_none());
}
#[test]
fn all_handles() {
    let r = Rect::new(-100, -100, 200, 200);
    for (x, y, h) in [
        (-103, -102, H::NW),
        (0, -98, H::N),
        (100, -100, H::NE),
        (103, 4, H::E),
        (98, 102, H::SE),
        (0, 97, H::S),
        (-104, 101, H::SW),
        (-100, 0, H::W),
        (0, 0, H::Move),
        (106, 0, H::Outside),
    ] {
        assert_eq!(r.hit(Point::new(x, y), 5), h)
    }
}
#[test]
fn resize_past_opposite_corner() {
    let r = Rect::new(-20, 50, 100, 100);
    assert_eq!(
        r.resize(H::NW, Point::new(140, 160), DESKTOP),
        Rect::new(80, 150, 40, 60)
    );
    assert_eq!(r.resize(H::E, Point::new(3000, 0), DESKTOP).right(), 2560);
    assert_eq!(r.resize(H::Move, Point::new(-3000, 0), DESKTOP).x, -1920);
}
#[test]
fn video_alignment() {
    assert_eq!(
        Rect::new(-99, 3, 401, 91).mod2(),
        Some(Rect::new(-99, 3, 400, 90))
    );
    assert_eq!(Rect::new(1, 0, 1, 99).mod2(), None);
    assert_eq!(Rect::new(-6, 4, 2, 2).mod2().unwrap().w, 2)
}
#[test]
fn spring_invariant_under_subdivision() {
    let mut a = Spring::at(-100.);
    a.target = 730.;
    let mut b = a;
    a.tick(0.1, 25.);
    for _ in 0..28 {
        b.tick(1. / 280., 25.);
    }
    assert!((a.value - b.value).abs() < 0.001);
    let mut prev = b.value;
    for _ in 0..560 {
        b.tick(1. / 280., 25.);
        assert!(b.value >= prev && b.value <= 730.);
        prev = b.value;
    }
    assert_eq!(b.value, 730.);
}
#[test]
fn loupe_spring() {
    let mut s = Spring2D::at(Point::new(-45, 370));
    s.aim(END);
    assert!(s.tick(0.015, 36.));
    assert!(!s.tick(2., 36.));
    assert_eq!(s.position(), END)
}
#[test]
fn color_conversions() {
    let red = Rgba8::rgb(255, 0, 0);
    assert_eq!(red.format(ColorFormat::Hex), "#FF0000");
    assert_eq!(red.format(ColorFormat::Rgb), "rgb(255, 0, 0)");
    assert_eq!(red.format(ColorFormat::Hsl), "hsl(0, 100%, 50%)");
    assert_eq!(red.format(ColorFormat::Hsv), "hsv(0, 100%, 100%)");
    assert_eq!(red.format(ColorFormat::Oklch), "oklch(62.8% 0.258 29.2)");
    assert_eq!(
        Rgba8::rgb(0, 255, 0).format(ColorFormat::Hsl),
        "hsl(120, 100%, 50%)"
    );
    assert_eq!(
        Rgba8::rgb(0, 0, 255).format(ColorFormat::Hsv),
        "hsv(240, 100%, 100%)"
    );
    assert_eq!(
        Rgba8::rgb(128, 128, 128).format(ColorFormat::Hsl),
        "hsl(0, 0%, 50%)"
    );
    assert_eq!(
        Rgba8::rgb(0, 0, 0).format(ColorFormat::Oklch),
        "oklch(0.0% 0.000 0.0)"
    );
    assert_eq!(ColorFormat::Oklch.next(), ColorFormat::Hex);
}
#[test]
fn wcag() {
    let white = Rgba8::rgb(255, 255, 255);
    let black = Rgba8::rgb(0, 0, 0);
    assert!((white.contrast(black) - 21.).abs() < 1e-6);
    assert_eq!(white.contrast(white), 1.);
    assert!(white.contrast(Rgba8::rgb(118, 118, 118)) > 4.5)
}
#[test]
fn sampling_and_crop() {
    let mut d = CapturedDesktop::blank(Rect::new(-4, -4, 3, 3), vec![]);
    d.pixels[16..20].copy_from_slice(&[45, 90, 180, 255]);
    assert_eq!(d.sample(Point::new(-3, -3), false), Rgba8::rgb(180, 90, 45));
    assert_eq!(d.sample(Point::new(-3, -3), true), Rgba8::rgb(20, 10, 5));
    assert_eq!(d.sample(Point::new(-4, -4), true), Rgba8::rgb(45, 23, 11));
    let small = d.crop(Rect::new(-3, -3, 10, 10)).unwrap();
    assert_eq!((small.width, small.height), (2, 2));
    assert_eq!(&small.pixels[..4], &[45, 90, 180, 255]);
}
#[test]
fn hdr_white_scaling() {
    let c = tonemap([1., -0.5, 100.], 80., Tonemap::Reinhard);
    assert_eq!(c.r, 188);
    assert_eq!(c.g, 0);
    assert!(c.b >= 253);
    assert_eq!(
        tonemap([1.; 3], 80., Tonemap::Aces),
        tonemap([2.; 3], 160., Tonemap::Aces)
    );
    assert!(tonemap([1.; 3], 250., Tonemap::Aces).r < tonemap([1.; 3], 80., Tonemap::Aces).r)
}
fn words(text: &str) -> Vec<OcrWord> {
    text.split_whitespace()
        .enumerate()
        .map(|(i, t)| OcrWord {
            text: t.to_owned(),
            rect: Rect::new(i as i32 * 120, 50, 100, 20),
        })
        .collect()
}
#[test]
fn sensitive_patterns() {
    for sample in [
        "sk-proj-0123456789abcdef",
        "ghp_a1b2c3d4e5f67891234",
        "AKIAABCDEFGHIJKLMNOP",
        "eyJabc.deF-gh.klmnop",
        "demo+glint@example.org",
        "192.168.1.30",
        "api_key=demo0123456",
        "Bearer fake-token",
        "token: xyz123",
    ] {
        let w = words(sample);
        assert_eq!(
            find_sensitive_spans(&w),
            vec![w.last().unwrap().rect.inset(-3)],
            "{sample}"
        );
    }
    assert!(
        find_sensitive_spans(&words(
            "readme.md hello 900.123.0.1 @example.com release v3.5"
        ))
        .is_empty()
    )
}
#[test]
fn history_forks() {
    let mut h = History::default();
    h.undo();
    h.redo();
    h.push(Annotation::MosaicRedact(REGION));
    h.undo();
    assert!(h.items().is_empty());
    h.redo();
    assert_eq!(h.items().len(), 1);
    h.undo();
    h.push(Annotation::MosaicRedact(DESKTOP));
    h.redo();
    assert_eq!(h.items(), &[Annotation::MosaicRedact(DESKTOP)]);
}
#[test]
fn configuration_defaults_and_roundtrip() {
    let c = Config::default();
    assert!(
        c.win_shift_s_override
            && c.auto_copy
            && c.auto_save
            && c.instant_capture
            && !c.launch_at_startup
            && c.recording_audio_loopback
    );
    assert_eq!(c.recording_fps, 60);
    assert!(c.save_directory.ends_with("Pictures/Screenshots"));
    let text = toml::to_string_pretty(&c).unwrap();
    assert_eq!(toml::from_str::<Config>(&text).unwrap(), c);
    assert_eq!(
        toml::from_str::<Config>("recording_fps = 30")
            .unwrap()
            .recording_fps,
        30
    );
}
#[test]
fn region_flow() {
    let mut s = open(Region);
    assert_eq!(s.phase(), HoverSnap);
    reduce(&mut s, Down(START));
    assert_eq!(s.phase(), Dragging);
    reduce(&mut s, Up(END));
    assert_eq!(s.selection(), Some(REGION));
    assert_eq!(s.phase(), Adjusting);
    reduce(&mut s, Down(END));
    let p = END.shift(25, -15);
    reduce(&mut s, Up(p));
    assert_eq!(s.selection(), Some(Rect::from_points(START, p)));
    reduce(&mut s, Down(REGION.center()));
    reduce(&mut s, Up(REGION.center().shift(-2, 4)));
    assert_eq!(s.selection().unwrap().origin(), START.shift(-2, 4));
    assert_eq!(reduce(&mut s, Invoke(Action::Close)), vec![Effect::Hide]);
    assert_eq!(s.phase(), Hidden);
    assert!(reduce(&mut s, Down(START)).is_empty())
}
#[test]
fn zero_area_cancel() {
    let mut s = open(Region);
    reduce(&mut s, Down(START));
    reduce(&mut s, Up(START));
    assert_eq!(s.selection(), None);
    assert!(reduce(&mut s, Invoke(Action::Copy)).is_empty());
}
#[test]
fn mode_bar_and_window_snap() {
    let mut s = open(Region);
    let target = s.view().buttons[1].rect.center();
    reduce(&mut s, Down(target));
    assert_eq!(s.mode(), Window);
    reduce(&mut s, Move(START));
    reduce(&mut s, Tick(1.));
    assert_eq!(s.view().frame, Some(REGION));
    let p = Point::new(1400, 560);
    reduce(&mut s, Move(p));
    assert_ne!(s.view().frame, s.selection());
    reduce(&mut s, Tick(1.));
    assert_eq!(s.view().frame, s.selection());
    reduce(&mut s, Down(p));
    assert_eq!(s.phase(), Adjusting);
}
#[test]
fn negative_monitor_bar() {
    let mut s = open(Region);
    reduce(&mut s, Move(Point::new(-1500, 200)));
    let v = s.view();
    assert_eq!(v.scale, 1.5);
    assert_eq!(v.top.center().x, -960);
    assert!(
        v.buttons
            .iter()
            .all(|b| v.monitor.contains(b.rect.center()))
    )
}
#[test]
fn recording_flow() {
    let mut s = select(Record);
    let area = REGION.mod2().unwrap();
    assert_eq!(
        reduce(&mut s, Invoke(Action::Copy)),
        vec![Effect::Record(area, true)]
    );
    assert_eq!(s.phase(), Recording);
    reduce(&mut s, Tick(2.));
    assert_eq!(
        reduce(&mut s, Invoke(Action::Pause)),
        vec![Effect::Pause(true)]
    );
    reduce(&mut s, Tick(5.));
    assert_eq!(s.view().elapsed, 2.);
    assert_eq!(
        reduce(&mut s, Invoke(Action::Audio)),
        vec![Effect::Audio(false)]
    );
    reduce(&mut s, Invoke(Action::Pause));
    reduce(&mut s, Tick(3.));
    assert_eq!(s.view().elapsed, 5.);
    assert_eq!(
        reduce(&mut s, Invoke(Action::Stop)),
        vec![Effect::Stop, Effect::Hide]
    );
    assert_eq!(s.phase(), Hidden)
}
#[test]
fn ocr_and_redaction() {
    let mut s = open(Ocr);
    reduce(&mut s, Down(START));
    assert_eq!(
        reduce(&mut s, Up(END)),
        vec![Effect::Ocr(REGION, false), Effect::Hide]
    );
    let mut s = select(Region);
    assert_eq!(
        reduce(&mut s, Invoke(Action::Redact)),
        vec![Effect::Ocr(REGION, true)]
    );
    reduce(&mut s, Sensitive(vec![REGION.inset(-8)]));
    assert_eq!(s.view().annotations, &[Annotation::MosaicRedact(REGION)]);
    reduce(&mut s, Invoke(Action::Undo));
    assert!(s.view().annotations.is_empty());
}
#[test]
fn picker_flow() {
    let mut s = open(ColorPicker);
    let color = Rgba8::rgb(17, 33, 49);
    reduce(&mut s, Sample(color));
    reduce(&mut s, Invoke(Action::Format));
    reduce(&mut s, Invoke(Action::Average));
    reduce(&mut s, Wheel(1));
    assert_eq!(s.view().zoom, 12);
    assert!(s.average());
    assert_eq!(
        reduce(&mut s, Down(START)),
        vec![Effect::Color(color, ColorFormat::Rgb), Effect::Hide]
    );
}
#[test]
fn all_annotation_gestures() {
    let mut s = select(Region);
    for t in [
        Tool::Arrow,
        Tool::Box,
        Tool::Pen,
        Tool::Highlighter,
        Tool::Mosaic,
        Tool::Step,
    ] {
        reduce(&mut s, Invoke(Action::Tool(t)));
        assert_eq!(s.phase(), Annotating);
        reduce(&mut s, Down(REGION.center()));
        reduce(&mut s, Move(REGION.center().shift(20, -1)));
        assert!(s.view().draft.is_some());
        reduce(&mut s, Up(REGION.center().shift(50, 10)));
    }
    assert_eq!(s.view().annotations.len(), 6);
    reduce(&mut s, Invoke(Action::Undo));
    assert_eq!(s.view().annotations.len(), 5);
    reduce(&mut s, Invoke(Action::Redo));
    assert_eq!(s.view().annotations.len(), 6);
}
#[test]
fn output_actions() {
    for (a, e) in [
        (Action::Copy, Effect::Copy(REGION)),
        (Action::Save, Effect::Save(REGION)),
        (Action::Pin, Effect::Pin(REGION)),
        (Action::Ocr, Effect::Ocr(REGION, false)),
    ] {
        let mut s = select(Region);
        assert_eq!(reduce(&mut s, Invoke(a)), vec![e, Effect::Hide]);
        assert_eq!(s.phase(), Hidden)
    }
}
#[test]
fn reset_discards_sensitive_overlay_data() {
    let mut s = select(Region);
    reduce(&mut s, Sensitive(vec![REGION]));
    reduce(&mut s, Reset);
    assert_eq!(s.phase(), Hidden);
    assert!(s.view().annotations.is_empty());
    assert!(s.selection().is_none());
    assert!(s.windows.is_empty());
}
#[test]
fn actions_are_clickable_and_stay_on_screen() {
    let mut s = select(Region);
    for _ in 0..3 {
        reduce(&mut s, Nudge(1800, 1200));
        let v = s.view();
        assert_eq!(v.buttons.len(), 20);
        for b in &v.buttons {
            assert_eq!(v.hit(b.rect.center()), Some(b.action));
            assert_eq!(v.monitor.intersect(b.rect), Some(b.rect))
        }
    }
    let b = s.view().buttons.last().unwrap().rect.center();
    let r = s.selection().unwrap();
    assert_eq!(reduce(&mut s, Down(b)), vec![Effect::Copy(r), Effect::Hide])
}
#[test]
fn persisted_config_is_replaced_without_losing_colors() {
    let dir = std::env::temp_dir().join(format!("glint-test-{}", std::process::id()));
    let path = dir.join("config.toml");
    let mut cfg = Config::default();
    cfg.save(&path).unwrap();
    cfg.recent_colors.push(Rgba8::rgb(1, 2, 3));
    cfg.recording_fps = 120;
    cfg.save(&path).unwrap();
    assert_eq!(Config::load(&path).unwrap(), cfg);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
#[test]
fn fullscreen_shortcut_and_multimonitor_anchor() {
    let mut s = open(Region);
    reduce(&mut s, Move(Point::new(-500, 200)));
    reduce(&mut s, Invoke(Action::Fullscreen));
    assert_eq!(s.phase(), Adjusting);
    assert_eq!(s.selection(), Some(Rect::new(-1920, -200, 1920, 1080)));
    // Moving cursor onto the second monitor must NOT yank the dock off the selection's monitor.
    reduce(&mut s, Move(Point::new(1200, 400)));
    let v = s.view();
    assert_eq!(v.monitor, Rect::new(-1920, -200, 1920, 1080));
    assert_eq!(v.monitor.intersect(v.dock), Some(v.dock));
}
#[test]
fn inset_and_invalid_desktop_never_panic() {
    let collapsed = Rect::new(10, 10, 4, 4).inset(10);
    assert_eq!((collapsed.w, collapsed.h), (0, 0));
    assert_eq!(
        Rect::new(0, 0, 50, 50).fit(collapsed),
        Rect::new(0, 0, 50, 50)
    );
    let invalid = CapturedDesktop {
        vx: 0,
        vy: 0,
        width: 10,
        height: 10,
        pixels: vec![],
        monitors: vec![],
    };
    assert!(invalid.crop(Rect::new(0, 0, 5, 5)).is_none());
    assert_eq!(invalid.sample(Point::new(1, 1), true), Rgba8::default());
}
#[test]
fn cancel_drag_recovers_cleanly() {
    let mut s = open(Region);
    reduce(&mut s, Down(START));
    assert_eq!(s.phase(), Dragging);
    reduce(&mut s, CancelDrag);
    assert_eq!(s.phase(), HoverSnap);
    assert_eq!(s.selection(), None);

    reduce(&mut s, Down(START));
    reduce(&mut s, Move(END));
    reduce(&mut s, CancelDrag);
    assert_eq!(s.phase(), Adjusting);
    assert_eq!(s.selection(), Some(REGION));
}
#[test]
fn instant_capture_region_window_and_shift_override() {
    let mut s = AppState::default();
    reduce(
        &mut s,
        Open {
            mode: Region,
            bounds: DESKTOP,
            monitors: vec![MonitorInfo {
                bounds: Rect::new(0, 0, 2560, 1440),
                dpi: 96,
            }],
            windows: vec![REGION],
            cursor: START,
            format: ColorFormat::Hex,
            audio: true,
            instant: true,
        },
    );
    // Drag & release in instant mode copies and hides immediately.
    reduce(&mut s, Down(START));
    assert_eq!(
        reduce(&mut s, Up(END)),
        vec![Effect::Copy(REGION), Effect::Hide]
    );
    assert_eq!(s.phase(), Hidden);

    // Holding Shift on release opens the edit dock instead of auto-copying.
    reduce(
        &mut s,
        Open {
            mode: Region,
            bounds: DESKTOP,
            monitors: vec![MonitorInfo {
                bounds: Rect::new(0, 0, 2560, 1440),
                dpi: 96,
            }],
            windows: vec![REGION],
            cursor: START,
            format: ColorFormat::Hex,
            audio: true,
            instant: true,
        },
    );
    reduce(&mut s, Down(START));
    reduce(&mut s, HoldEdit(true));
    assert!(reduce(&mut s, Up(END)).is_empty());
    assert_eq!(s.phase(), Adjusting);

    // Toggle instant off via Action::Instant persists via Effect::Instant(false).
    assert_eq!(
        reduce(&mut s, Invoke(Action::Instant)),
        vec![Effect::Instant(false)]
    );
    assert!(!s.view().instant);
}
