use anyhow::{Context, Result, ensure};
use glint_core::*;
use glint_platform::{self as os, capture, ocr, recorder};
use serde_json::{Value, json};
use std::path::Path;
fn check(result: Result<String>) -> Value {
    match result {
        Ok(detail) => json!({"pass":true,"detail":detail}),
        Err(e) => json!({"pass":false,"detail":format!("{e:#}")}),
    }
}
pub fn selftest() -> Result<()> {
    let clipboard = check(
        os::clipboard::isolated_roundtrip().map(|_| "PNG, DIBV5, Unicode (private station)".into()),
    );
    let _com = os::Apartment::mta()?;
    let monitors = check((|| {
        let displays = capture::monitors();
        ensure!(
            !displays.is_empty()
                && displays
                    .iter()
                    .all(|m| m.dpi > 0 && m.bounds.w > 0 && m.bounds.h > 0),
            "No displays"
        );
        Ok(format!("{displays:?}"))
    })());
    let capture = check((|| {
        let (d, backend) = capture::capture(&Config::default())?;
        ensure!(d.pixels.len() == d.width as usize * d.height as usize * 4 && !d.pixels.is_empty());
        Ok(format!(
            "{backend} {}x{} at {},{}",
            d.width, d.height, d.vx, d.vy
        ))
    })());
    let ocr = check((|| {
        let image = ocr::test_image()?;
        let result = std::thread::spawn(move || {
            let _com = os::Apartment::mta()?;
            ocr::recognize(&image)
        })
        .join()
        .map_err(|_| anyhow::anyhow!("OCR worker stopped"))??;
        ensure!(
            result.full_text.contains("2026") && !result.words.is_empty(),
            "Unexpected text {}",
            result.full_text
        );
        Ok(result.full_text)
    })());
    let file = os::filename(&std::env::temp_dir(), "mp4")?;
    let media =
        check(recorder::diagnostic(&file).map(|_| "H.264 + AAC, moov, mdat, avc1 and mp4a".into()));
    let _ = std::fs::remove_file(file);
    let presentation = check(presentation());
    let loopback = if recorder::loopback_available() {
        "available"
    } else {
        "unavailable, video only"
    };
    let gdi = check(capture::gdi_diagnostic().map(|_| "BitBlt / CAPTUREBLT".into()));
    let toast = check(os::tray::diagnostic().map(|_| "Hidden layered notification".into()));
    let checks = json!({"toast":toast,"gdi_fallback":gdi,"direct_composition":presentation,"clipboard":clipboard,"monitors_dpi":monitors,"capture":capture,"winrt_ocr":ocr,"media_foundation":media});
    let passed = checks
        .as_object()
        .unwrap()
        .values()
        .all(|c| c["pass"] == true);
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"passed":passed,"checks":checks,"wasapi_loopback":loopback})
        )?
    );
    ensure!(passed, "One or more diagnostics failed");
    Ok(())
}
fn presentation() -> Result<String> {
    use crate::win::Window;
    use InputEvent::*;
    use glint_renderer::Renderer;
    let mut d = ocr::test_image()?;
    d.vx = -600;
    d.vy = 50;
    let mut s = AppState::default();
    let monitor = MonitorInfo {
        bounds: Rect::new(-1920, 0, 1920, 1080),
        dpi: 96,
    };
    let start = Point::new(-560, 90);
    let end = Point::new(-140, 146);
    reduce(
        &mut s,
        Open {
            mode: CaptureMode::Region,
            bounds: d.bounds(),
            monitors: vec![monitor],
            windows: vec![],
            cursor: start,
            format: ColorFormat::Hex,
            audio: true,
            instant: false,
        },
    );
    reduce(&mut s, Down(start));
    reduce(&mut s, Up(end));
    reduce(&mut s, Tick(1.));
    let win = Window::overlay(d.bounds(), false)?;
    let gpu = Renderer::for_window(win.0, &d)?;
    gpu.draw(&s.view())?;
    let area = Rect::from_points(start, end);
    reduce(&mut s, Sensitive(vec![Rect::new(-490, 100, 100, 27)]));
    let clean = d.crop(area).context("Empty selection")?;
    let export = glint_renderer::export(&d, &s.view(), area)?;
    ensure!(
        clean.pixels != export.pixels && clean.pixels[..80] == export.pixels[..80],
        "Annotation crop error"
    );
    reduce(&mut s, Invoke(Action::Mode(CaptureMode::Record)));
    reduce(&mut s, Down(start));
    reduce(&mut s, Up(end));
    reduce(&mut s, Invoke(Action::Start));
    let dock = s.view().dock.inset(-12);
    let hud = Window::overlay(dock, true)?;
    Renderer::hud(hud.0, dock)?.draw(&s.view())?;
    Ok("Flip presentation, negative-origin crop, annotated export and excluded HUD".into())
}
pub fn renders(path: &Path) -> Result<()> {
    let _com = os::Apartment::mta()?;
    let d = glint_renderer::backdrop();
    let single = path.extension().is_some_and(|s| s == "png");
    if !single {
        std::fs::create_dir_all(path)?
    }
    for (mode, name) in [
        (CaptureMode::Region, "overlay_selection.png"),
        (CaptureMode::ColorPicker, "overlay_color_picker.png"),
        (CaptureMode::Region, "overlay_annotations.png"),
    ] {
        use InputEvent::*;
        let mut s = AppState::default();
        let cursor = Point::new(792, 548);
        reduce(
            &mut s,
            Open {
                mode,
                bounds: d.bounds(),
                monitors: d.monitors.clone(),
                windows: vec![],
                cursor,
                format: ColorFormat::Hex,
                audio: true,
                instant: mode == CaptureMode::ColorPicker,
            },
        );
        reduce(&mut s, Tick(1.));
        if mode == CaptureMode::ColorPicker {
            reduce(&mut s, Sample(d.sample(cursor, false)));
        } else {
            reduce(&mut s, Down(Point::new(236, 219)));
            reduce(&mut s, Up(Point::new(1364, 793)));
            if name.ends_with("annotations.png") {
                for (t, a, b) in [
                    (Tool::Box, (927, 253), (1116, 438)),
                    (Tool::Arrow, (781, 477), (911, 402)),
                    (Tool::Step, (747, 503), (747, 503)),
                    (Tool::Highlighter, (470, 625), (687, 603)),
                    (Tool::Mosaic, (1052, 645), (1270, 710)),
                ] {
                    reduce(&mut s, Invoke(Action::Tool(t)));
                    reduce(&mut s, Down(Point::new(a.0, a.1)));
                    reduce(&mut s, Up(Point::new(b.0, b.1)));
                }
            }
            reduce(&mut s, Move(Point::new(1364, 793)));
        }
        reduce(&mut s, Tick(1.));
        let out = if single {
            path.to_owned()
        } else {
            path.join(name)
        };
        glint_renderer::render_to_png(&d, &s.view(), &out)?;
        ensure!(out.metadata()?.len() > 1000);
        if single {
            break;
        }
    }
    Ok(())
}
