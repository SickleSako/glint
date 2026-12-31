use crate::win::{self, Window};
use anyhow::{Context, Result};
use glint_core::*;
use glint_platform::{
    self as os, capture, clipboard,
    hotkey::{self, Hotkeys, Instance},
    ocr, pin,
    recorder::{Command, Recorder},
    tray::{self, Tray},
};
use glint_renderer::Renderer;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::Win32::{
    Graphics::Dwm::DwmFlush,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

struct Overlay {
    gpu: Renderer,
    window: Window,
    _markers: Vec<Window>,
    desktop: Option<CapturedDesktop>,
    shown_at: Instant,
}
impl Drop for Overlay {
    fn drop(&mut self) {
        hotkey::set_overlay_active(false);
        // SAFETY: Release any active pointer capture owned by this thread on teardown.
        unsafe {
            let _ = ReleaseCapture();
        }
    }
}
struct App {
    state: AppState,
    cfg: Config,
    overlay: Option<Overlay>,
    record: Option<Recorder>,
    ocr: Option<(mpsc::Sender<ocr::Request>, mpsc::Receiver<ocr::Response>)>,
    generation: u64,
    dirty: bool,
    last: Instant,
    keys: Hotkeys,
    tray: Tray,
    host: Window,
    taskbar: u32,
    quit: bool,
}
fn notice(message: &str) {
    let _ = tray::toast(message, None);
}
impl App {
    fn trigger(&mut self, mode: CaptureMode) -> Result<()> {
        if self.record.is_some() {
            return Ok(());
        }
        if self.overlay.is_some() {
            return self.dispatch(InputEvent::Invoke(Action::Mode(mode)));
        }
        if let Ok(mut cfg) = Config::load(&Config::path()) {
            if self.cfg.win_shift_s_override != cfg.win_shift_s_override
                && let Err(e) = self.keys.override_key(cfg.win_shift_s_override)
            {
                cfg.win_shift_s_override = self.cfg.win_shift_s_override;
                notice(&e.to_string())
            }
            if self.cfg.print_screen != cfg.print_screen
                && self.keys.print_screen(cfg.print_screen).is_err()
            {
                cfg.print_screen = self.cfg.print_screen;
                notice("Print Screen is in use")
            }
            if self.cfg.launch_at_startup != cfg.launch_at_startup {
                tray::startup(cfg.launch_at_startup)?
            }
            self.cfg = cfg
        }
        self.generation += 1;
        self.ocr = None;
        let (desktop, _) = capture::capture(&self.cfg)?;
        let bounds = desktop.bounds();
        let window = Window::overlay(bounds, false)?;
        let gpu = Renderer::for_window(window.0, &desktop)?;
        reduce(
            &mut self.state,
            InputEvent::Open {
                mode,
                bounds,
                monitors: desktop.monitors.clone(),
                windows: os::window_snap::windows(),
                cursor: win::cursor(),
                format: self.cfg.default_color_format,
                audio: self.cfg.recording_audio_loopback,
                instant: self.cfg.instant_capture,
            },
        );
        self.overlay = Some(Overlay {
            gpu,
            window,
            desktop: Some(desktop),
            _markers: vec![],
            shown_at: Instant::now(),
        });
        self.last = Instant::now();
        self.dirty = true;
        self.paint()?;
        if let Some(o) = &mut self.overlay {
            o.shown_at = Instant::now();
            o.window.show(false);
            hotkey::set_overlay_active(true);
        }
        Ok(())
    }
    fn paint(&mut self) -> Result<()> {
        let Some(o) = &self.overlay else {
            return Ok(());
        };
        let now = Instant::now();
        let mut dt = (now - self.last).as_secs_f32();
        // An idle overlay sleeps in GetMessage. Do not fast-forward newly started springs by that interval.
        if self.state.phase() != OverlayPhase::Recording {
            dt = dt.min(0.033)
        }
        self.last = now;
        reduce(&mut self.state, InputEvent::Tick(dt));
        if self.state.mode() == CaptureMode::ColorPicker
            && let Some(d) = &o.desktop
        {
            let p = self.state.cursor();
            let c = d.sample(p, self.state.average());
            reduce(&mut self.state, InputEvent::Sample(c));
        }
        let v = self.state.view();
        win::update_cursor(&v);
        o.gpu.draw(&v)?;
        self.dirty = v.animating && v.phase != OverlayPhase::Recording;
        Ok(())
    }
    fn dispatch(&mut self, event: InputEvent) -> Result<()> {
        if self.overlay.is_none() {
            return Ok(());
        }
        if let InputEvent::Down(p) = event
            && self.state.mode() == CaptureMode::ColorPicker
            && let Some(d) = self.overlay.as_ref().and_then(|o| o.desktop.as_ref())
        {
            let c = d.sample(p, self.state.average());
            reduce(&mut self.state, InputEvent::Sample(c));
        }
        self.dirty = true;
        for effect in reduce(&mut self.state, event) {
            self.execute(effect)?
        }
        Ok(())
    }
    fn crop(&self, r: Rect) -> Result<CapturedDesktop> {
        let d = self
            .overlay
            .as_ref()
            .and_then(|o| o.desktop.as_ref())
            .context("No desktop image")?;
        glint_renderer::export(d, &self.state.view(), r)
    }
    fn hide(&mut self) {
        hotkey::set_overlay_active(false);
        self.overlay = None;
        self.dirty = false;
        reduce(&mut self.state, InputEvent::Reset);
        // SAFETY: Release any active drag on the calling thread.
        unsafe {
            let _ = ReleaseCapture();
        }
    }
    fn execute(&mut self, e: Effect) -> Result<()> {
        match e {
            Effect::Hide => self.hide(),
            Effect::Color(c, f) => {
                let text = c.format(f);
                clipboard::text(self.host.0, &text)?;
                self.cfg.recent_colors.retain(|&x| x != c);
                self.cfg.recent_colors.insert(0, c);
                self.cfg.recent_colors.truncate(12);
                self.cfg.default_color_format = f;
                self.cfg.save(&Config::path())?;
                tray::toast(&format!("{text} copied"), Some(c))?
            }
            Effect::Copy(r) => {
                let d = self.crop(r)?;
                self.hide();
                if self.cfg.auto_save {
                    let path = os::filename(&self.cfg.save_directory, "png")?;
                    let png = clipboard::png_bytes(&d)?;
                    clipboard::encoded_image(self.host.0, &d, &png)?;
                    // Offload PNG disk flush to a worker thread so clipboard + toast return instantly.
                    std::thread::spawn(move || {
                        let _ = os::write_png(&png, &path);
                    });
                    notice("Copied & saved")
                } else {
                    clipboard::image(self.host.0, &d)?;
                    notice("Copied to clipboard")
                }
            }
            Effect::Save(r) => {
                let d = self.crop(r)?;
                self.hide();
                let path = os::filename(&self.cfg.save_directory, "png")?;
                let png = clipboard::png_bytes(&d)?;
                if self.cfg.auto_copy {
                    clipboard::encoded_image(self.host.0, &d, &png)?
                }
                std::thread::spawn(move || {
                    let _ = os::write_png(&png, &path);
                });
                notice("Screenshot saved")
            }
            Effect::Instant(on) => {
                self.cfg.instant_capture = on;
                self.cfg.save(&Config::path())?;
            }
            Effect::Pin(r) => {
                let d = self.crop(r)?;
                self.hide();
                pin::show(d, self.cfg.save_directory.clone())?
            }
            Effect::Ocr(r, redact) => {
                let image = self.crop(r)?;
                let handle = self.host.0.0 as isize;
                // A completed worker has no reason to retain its apartment while the tray is idle.
                if self.ocr.is_some() {
                    return Ok(());
                }
                let (tx, _) = self.ocr.get_or_insert_with(|| {
                    ocr::worker(move || win::notify(handle, win::OCR_READY))
                });
                tx.send(ocr::Request {
                    id: self.generation,
                    image,
                    redact,
                })
                .map_err(|_| anyhow::anyhow!("OCR worker unavailable"))?;
            }
            Effect::Record(r, audio) => {
                let path = os::filename(&self.cfg.save_directory, "mp4")?;
                let mut cfg = self.cfg.clone();
                cfg.recording_audio_loopback = audio;
                self.overlay = None;
                // SAFETY: Wait for DWM to remove the frozen overlay before starting duplication.
                unsafe {
                    let _ = ReleaseCapture();
                    DwmFlush()?
                }
                let dock = self.state.view().dock.inset(-12);
                let window = Window::overlay(dock, true)?;
                let gpu = Renderer::hud(window.0, dock)?;
                let markers = Window::markers(r)?;
                gpu.draw(&self.state.view())?;
                window.show(true);
                self.overlay = Some(Overlay {
                    gpu,
                    window,
                    _markers: markers,
                    desktop: None,
                    shown_at: Instant::now(),
                });
                let handle = self.host.0.0 as isize;
                self.record = Some(Recorder::start(r, path, cfg, move || {
                    win::notify(handle, win::RECORD_DONE)
                }));
                self.last = Instant::now()
            }
            Effect::Pause(p) => {
                if let Some(rec) = &self.record {
                    rec.send(Command::Pause(p))
                }
            }
            Effect::Audio(a) => {
                if let Some(rec) = &self.record {
                    rec.send(Command::Audio(a))
                }
            }
            Effect::Stop => {
                if let Some(rec) = &self.record {
                    rec.send(Command::Stop)
                }
            }
        }
        Ok(())
    }
    fn ocr_done(&mut self) -> Result<()> {
        if let Some(reply) = self.ocr.as_ref().and_then(|(_, rx)| rx.try_recv().ok()) {
            self.ocr = None;
            if reply.id != self.generation {
                return Ok(());
            }
            let result = reply.result?;
            if reply.redact {
                let boxes = find_sensitive_spans(&result.words);
                if boxes.is_empty() {
                    notice("No sensitive text found")
                }
                self.dispatch(InputEvent::Sensitive(boxes))?
            } else if result.full_text.trim().is_empty() {
                notice("No text found")
            } else {
                clipboard::text(self.host.0, &result.full_text)?;
                notice(&format!(
                    "Copied · {}",
                    result.full_text.chars().take(60).collect::<String>()
                ))
            }
        }
        Ok(())
    }
    fn command(&mut self, id: u32) -> Result<()> {
        match id {
            1..=5 => self.trigger(MODES[id as usize - 1])?,
            tray::FOLDER => {
                std::fs::create_dir_all(&self.cfg.save_directory)?;
                tray::open(&self.cfg.save_directory, false)?
            }
            tray::INSTANT => {
                self.cfg.instant_capture = !self.cfg.instant_capture;
                self.cfg.save(&Config::path())?
            }
            tray::OVERRIDE => {
                let on = !self.cfg.win_shift_s_override;
                self.keys.override_key(on)?;
                self.cfg.win_shift_s_override = on;
                self.cfg.save(&Config::path())?
            }
            tray::STARTUP => {
                let on = !self.cfg.launch_at_startup;
                tray::startup(on)?;
                self.cfg.launch_at_startup = on;
                self.cfg.save(&Config::path())?
            }
            tray::SETTINGS => tray::open(&Config::path(), true)?,
            tray::UNLOCK => pin::unlock(),
            tray::STOP => self.dispatch(InputEvent::Invoke(Action::Stop))?,
            tray::QUIT => self.quit = true,
            _ => {}
        }
        Ok(())
    }
    fn message(&mut self, m: &MSG) -> Result<bool> {
        use InputEvent::*;
        if m.hwnd == self.host.0 {
            match m.message {
                win::CANCEL => self.quit = true,
                hotkey::CANCEL_OVERLAY => {
                    if self.overlay.is_some() && self.record.is_none() {
                        self.hide();
                    }
                }
                hotkey::TRIGGER | WM_HOTKEY => {
                    if self.overlay.is_some() && self.record.is_none() {
                        self.hide();
                    } else {
                        self.trigger(CaptureMode::Region)?
                    }
                }
                win::TRAY_LEFT => {
                    if self.overlay.is_some() && self.record.is_none() {
                        self.hide();
                    } else {
                        self.trigger(CaptureMode::Region)?
                    }
                }
                win::TRAY_RIGHT => {
                    if self.overlay.is_some() && self.record.is_none() {
                        self.hide();
                    }
                    let cmd = tray::menu(self.host.0, &self.cfg, self.record.is_some())?;
                    if (1..=5).contains(&cmd) {
                        // Let Windows finish dismissing the tray menu & taskbar overflow before capturing.
                        std::thread::sleep(Duration::from_millis(35));
                        // SAFETY: Wait one DWM composition frame after menu dismissal.
                        unsafe {
                            let _ = DwmFlush();
                        }
                    }
                    self.command(cmd)?
                }
                win::OCR_READY => self.ocr_done()?,
                win::RECORD_DONE => {
                    if let Some(rec) = self.record.take() {
                        self.hide();
                        let path = rec.finish()?;
                        notice(&format!(
                            "Saved · {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ))
                    }
                }
                msg if msg == self.taskbar => self.tray.restore()?,
                _ => return Ok(false),
            }
            return Ok(true);
        }
        if self.overlay.as_ref().is_none_or(|o| o.window.0 != m.hwnd) {
            return Ok(false);
        }
        let hud = self.state.phase() == OverlayPhase::Recording;
        let p = Point::new(m.pt.x, m.pt.y);
        match m.message {
            WM_MOUSEMOVE => self.dispatch(Move(p))?,
            WM_LBUTTONDOWN => {
                if !hud {
                    // SAFETY: Reclaim foreground focus if needed and capture pointer events for this drag.
                    let shift = unsafe {
                        if GetForegroundWindow() != m.hwnd {
                            let _ = SetForegroundWindow(m.hwnd);
                            let _ = SetFocus(Some(m.hwnd));
                        }
                        SetCapture(m.hwnd);
                        GetKeyState(VK_SHIFT.0 as i32) < 0
                    };
                    self.dispatch(HoldEdit(shift))?;
                }
                self.dispatch(Down(p))?
            }
            WM_LBUTTONUP if !hud => {
                // SAFETY: Only the overlay owns the mouse at this point.
                let shift = unsafe {
                    let _ = ReleaseCapture();
                    GetKeyState(VK_SHIFT.0 as i32) < 0
                };
                self.dispatch(HoldEdit(shift))?;
                self.dispatch(Up(p))?
            }
            WM_MOUSEWHEEL if !hud => self.dispatch(Wheel((m.wParam.0 >> 16) as i16 as i32))?,
            WM_RBUTTONDOWN | win::CANCEL => self.dispatch(Invoke(Action::Close))?,
            win::OVERLAY_LOST_FOCUS if !hud => {
                let elapsed = self
                    .overlay
                    .as_ref()
                    .map(|o| o.shown_at.elapsed())
                    .unwrap_or_default();
                if elapsed >= Duration::from_millis(120) {
                    self.hide();
                }
            }
            win::CAPTURE_LOST if !hud => self.dispatch(CancelDrag)?,
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if let Some(a) = win::key(m.wParam.0) {
                    if m.lParam.0 & (1 << 30) != 0 && !matches!(a, Action::Undo | Action::Redo) {
                        return Ok(true);
                    }
                    self.dispatch(Invoke(a))?
                } else if let Some(&(dx, dy)) =
                    [(-1, 0), (0, -1), (1, 0), (0, 1)].get(m.wParam.0.wrapping_sub(0x25))
                {
                    // SAFETY: Shift state queried synchronously on the UI thread during key dispatch.
                    let step = if unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 } {
                        10
                    } else {
                        1
                    };
                    self.dispatch(Nudge(dx * step, dy * step))?
                } else {
                    return Ok(false);
                }
            }
            WM_TIMER if hud => self.dirty = true,
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn pump(&mut self) -> Result<()> {
        let mut msg = MSG::default();
        while !self.quit {
            // SAFETY: These calls execute on the thread that owns all application windows.
            let ready = unsafe {
                if self.dirty {
                    PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool()
                } else {
                    let result = GetMessageW(&mut msg, None, 0, 0).0;
                    if result < 0 {
                        return Err(windows::core::Error::from_thread().into());
                    }
                    if result == 0 {
                        break;
                    }
                    true
                }
            };
            if ready {
                if msg.message == WM_QUIT {
                    break;
                }
                match self.message(&msg) {
                    Ok(true) => {}
                    Ok(false) => {
                        // SAFETY: Message came directly from the thread queue.
                        unsafe {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    Err(e) => {
                        if self.record.is_none()
                            && (self.state.phase() == OverlayPhase::Hidden
                                || self.overlay.is_none())
                        {
                            self.hide()
                        }
                        notice(&format!("{e:#}"))
                    }
                }
            } else if let Err(e) = self.paint() {
                self.hide();
                notice(&e.to_string())
            }
        }
        Ok(())
    }
}
pub fn run(capture_now: bool) -> Result<()> {
    let Some(_lock) = Instance::acquire()? else {
        return Ok(());
    };
    let _com = os::Apartment::sta()?;
    let path = Config::path();
    let first = !path.exists();
    let mut cfg = if first {
        let c = Config::default();
        c.save(&path)?;
        c
    } else {
        Config::load(&path)?
    };
    let host = Window::host()?;
    let tray = Tray::add(host.0)?;
    let mut keys = Hotkeys::new(host.0);
    if keys.override_key(cfg.win_shift_s_override).is_err() {
        cfg.win_shift_s_override = false;
        notice("Win+Shift+S unavailable · Use tray capture")
    }
    if keys.print_screen(cfg.print_screen).is_err() {
        cfg.print_screen = false;
        notice("Print Screen is in use")
    }
    if cfg.launch_at_startup {
        tray::startup(true)?
    }
    let taskbar = win::taskbar_message();
    let mut app = App {
        state: AppState::default(),
        cfg,
        overlay: None,
        record: None,
        ocr: None,
        generation: 0,
        dirty: false,
        last: Instant::now(),
        keys,
        tray,
        host,
        taskbar,
        quit: false,
    };
    if capture_now {
        app.trigger(CaptureMode::Region)?
    } else if first {
        notice("Glint ready — Press Win+Shift+S")
    }
    app.pump()
}
