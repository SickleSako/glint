use anyhow::{Result, ensure};
use glint_core::{Action, MODES, Point, Rect, ResizeHandle, UiViewModel};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{AttachThreadInput, GetCurrentThreadId},
        },
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};
pub const CANCEL: u32 = WM_APP + 8;
pub const OCR_READY: u32 = WM_APP + 9;
pub const RECORD_DONE: u32 = WM_APP + 10;
pub const TRAY_LEFT: u32 = WM_APP + 11;
pub const TRAY_RIGHT: u32 = WM_APP + 12;
pub const OVERLAY_LOST_FOCUS: u32 = WM_APP + 13;
pub const CAPTURE_LOST: u32 = WM_APP + 15;
pub const CLOCK: usize = 7;
pub fn notify(handle: isize, msg: u32) {
    // SAFETY: PostMessage passes no pointers and Windows rejects stale handles.
    unsafe {
        let _ = PostMessageW(Some(HWND(handle as _)), msg, WPARAM(0), LPARAM(0));
    }
}
pub fn cursor() -> Point {
    let mut p = POINT::default();
    // SAFETY: Valid stack output.
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    Point::new(p.x, p.y)
}
pub fn update_cursor(v: &UiViewModel) {
    use ResizeHandle::*;
    let h = v
        .selection
        .map(|r| r.hit(v.cursor, (7. * v.scale) as i32))
        .unwrap_or(Outside);
    let id = if v.hit(v.cursor).is_some() {
        IDC_HAND
    } else if v.phase == glint_core::OverlayPhase::Recording {
        IDC_ARROW
    } else if v.tool.is_some() {
        IDC_CROSS
    } else {
        match h {
            NE | SW => IDC_SIZENESW,
            NW | SE => IDC_SIZENWSE,
            W | E => IDC_SIZEWE,
            N | S => IDC_SIZENS,
            Move => IDC_SIZEALL,
            Outside => IDC_CROSS,
        }
    };
    // SAFETY: Loaded system cursors are shared and must not be destroyed.
    unsafe {
        if let Ok(c) = LoadCursorW(None, id) {
            SetCursor(Some(c));
        }
    }
}
pub fn key(vk: usize) -> Option<Action> {
    // SAFETY: Called while dispatching keyboard events on the UI thread.
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
    Some(match vk as u16 {
        0x1b => Action::Close,
        0x0d => Action::Copy,
        0x31..=0x35 => Action::Mode(MODES[vk - 0x31]),
        0x53 if ctrl => Action::Save,
        0x5a if ctrl && shift => Action::Redo,
        0x5a if ctrl => Action::Undo,
        0x59 if ctrl => Action::Redo,
        0x43 if ctrl => Action::Copy,
        0x46 if !ctrl => Action::Fullscreen,
        0x49 if !ctrl => Action::Instant,
        0x4f => Action::Ocr,
        0x50 => Action::Pin,
        0x58 => Action::Redact,
        0x09 => Action::Format,
        0x41 => Action::Average,
        0x20 => Action::Pause,
        _ => return None,
    })
}
pub fn taskbar_message() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: Static broadcast message name.
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Synchronous callbacks never borrow application state. Defer changes to the outer pump.
    unsafe {
        let is_interactive_overlay = || {
            let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
            ex.contains(WS_EX_TOPMOST) && !ex.contains(WS_EX_NOACTIVATE)
        };
        match msg {
            WM_CLOSE => {
                notify(h.0 as isize, CANCEL);
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                if GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0 {
                    notify(h.0 as isize, CANCEL);
                }
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if (w.0 & 0xffff) == WA_INACTIVE as usize && is_interactive_overlay() {
                    notify(h.0 as isize, OVERLAY_LOST_FOCUS);
                }
                DefWindowProcW(h, msg, w, l)
            }
            WM_CANCELMODE => {
                if is_interactive_overlay() {
                    notify(h.0 as isize, CANCEL);
                }
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                if is_interactive_overlay() {
                    notify(h.0 as isize, CAPTURE_LOST);
                }
                LRESULT(0)
            }
            m if m >= 0xc000 && m == taskbar_message() => {
                if GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize == 0 {
                    notify(h.0 as isize, m)
                }
                LRESULT(0)
            }
            glint_platform::tray::CALLBACK => {
                // NEVER re-post tray::CALLBACK itself: TrackPopupMenuEx runs a nested modal
                // message loop that dispatches queued messages straight back into this proc,
                // which would create an infinite 100% CPU spin loop. Translate only the two
                // user actions into distinct message IDs not handled by this proc.
                if !glint_platform::tray::menu_open() {
                    match l.0 as u32 {
                        WM_LBUTTONUP => notify(h.0 as isize, TRAY_LEFT),
                        WM_RBUTTONUP => notify(h.0 as isize, TRAY_RIGHT),
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_ERASEBKGND | WM_SETCURSOR => LRESULT(1),
            WM_PAINT => {
                let _ = ValidateRect(Some(h), None);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
pub struct Window(pub HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Windows are destroyed by the pump thread only.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
impl Window {
    fn create(class: PCWSTR, r: Rect, ex: WINDOW_EX_STYLE) -> Result<Self> {
        // SAFETY: Static class strings and proc outlive each HWND. No Rust pointers are passed to Windows.
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let app_icon = LoadIconW(
                Some(instance.into()),
                PCWSTR(std::ptr::without_provenance(1)),
            )
            .unwrap_or_default();
            RegisterClassW(&WNDCLASSW {
                hInstance: instance.into(),
                hIcon: app_icon,
                lpszClassName: class,
                lpfnWndProc: Some(proc),
                ..Default::default()
            });
            Ok(Self(CreateWindowExW(
                ex,
                class,
                w!("Glint"),
                WS_POPUP,
                r.x,
                r.y,
                r.w,
                r.h,
                None,
                None,
                Some(instance.into()),
                None,
            )?))
        }
    }
    pub fn host() -> Result<Self> {
        Self::create(w!("Glint.Host"), Rect::default(), WS_EX_TOOLWINDOW)
    }
    pub fn overlay(r: Rect, hud: bool) -> Result<Self> {
        let mut ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP;
        if hud {
            ex |= WS_EX_NOACTIVATE
        }
        let win = Self::create(w!("Glint.Overlay"), r, ex)?;
        // SAFETY: Capture exclusion applies to this owned top-level window only.
        if hud {
            unsafe { SetWindowDisplayAffinity(win.0, WDA_EXCLUDEFROMCAPTURE)? }
        }
        Ok(win)
    }
    pub fn show(&self, hud: bool) {
        // SAFETY: Owned by the calling thread. The recording HUD is deliberately nonactivating.
        unsafe {
            if !hud {
                let _ = SetWindowPos(
                    self.0,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = BringWindowToTop(self.0);
                let _ = SetForegroundWindow(self.0);
                if GetForegroundWindow() != self.0 {
                    let fg = GetForegroundWindow();
                    let cur_tid = GetCurrentThreadId();
                    let fg_tid = if !fg.0.is_null() {
                        GetWindowThreadProcessId(fg, None)
                    } else {
                        0
                    };
                    if fg_tid != 0 && fg_tid != cur_tid {
                        let attached = AttachThreadInput(cur_tid, fg_tid, true).as_bool();
                        let _ = BringWindowToTop(self.0);
                        let _ = SetForegroundWindow(self.0);
                        if attached {
                            let _ = AttachThreadInput(cur_tid, fg_tid, false);
                        }
                    }
                }
                let _ = SetFocus(Some(self.0));
            } else {
                let _ = ShowWindow(self.0, SW_SHOWNOACTIVATE);
                SetTimer(Some(self.0), CLOCK, 100, None);
            }
        }
    }
    pub fn markers(r: Rect) -> Result<Vec<Self>> {
        let mut markers = vec![];
        let size = 26.min(r.w / 2).min(r.h / 2);
        if size < 8 {
            return Ok(markers);
        }
        // SAFETY: UpdateLayeredWindow commits a persistent per-pixel alpha bitmap to DWM so markers
        // never vanish on WM_PAINT or occlusion, and WDA_EXCLUDEFROMCAPTURE keeps them out of video.
        unsafe {
            let dc = CreateCompatibleDC(None);
            ensure!(!dc.is_invalid(), "No memory DC for markers");
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size,
                    biHeight: -size,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e.into());
                }
            };
            let old = SelectObject(dc, bmp.into());
            let pixels =
                std::slice::from_raw_parts_mut(bits.cast::<u8>(), (size * size * 4) as usize);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let sz = SIZE { cx: size, cy: size };
            let src_pt = POINT::default();

            let result = (|| -> Result<()> {
                for (x, left) in [(r.x, true), (r.right() - size, false)] {
                    for (y, top) in [(r.y, true), (r.bottom() - size, false)] {
                        pixels.fill(0);
                        for py in 0..size {
                            let dy = if top { py } else { size - 1 - py };
                            for px in 0..size {
                                let dx = if left { px } else { size - 1 - px };
                                // Crisp 3px coral-red (#FF5454) corner L-bracket with 1px dark contrast halo.
                                let in_core =
                                    (dx < 3 && dy < size - 2) || (dy < 3 && dx < size - 2);
                                let in_halo =
                                    (dx < 4 && dy < size - 1) || (dy < 4 && dx < size - 1);
                                let idx = ((py * size + px) * 4) as usize;
                                if in_core {
                                    // Premultiplied BGRA (#FF5454 @ alpha 240)
                                    pixels[idx..idx + 4].copy_from_slice(&[79, 79, 240, 240]);
                                } else if in_halo {
                                    // Subtle dark outer halo for visibility over white backgrounds
                                    pixels[idx..idx + 4].copy_from_slice(&[0, 0, 0, 115]);
                                }
                            }
                        }
                        let _ = GdiFlush();
                        let win = Self::create(
                            w!("Glint.Marker"),
                            Rect::new(x, y, size, size),
                            WS_EX_LAYERED
                                | WS_EX_TRANSPARENT
                                | WS_EX_TOPMOST
                                | WS_EX_TOOLWINDOW
                                | WS_EX_NOACTIVATE,
                        )?;
                        SetWindowDisplayAffinity(win.0, WDA_EXCLUDEFROMCAPTURE)?;
                        let pos = POINT { x, y };
                        UpdateLayeredWindow(
                            win.0,
                            None,
                            Some(&pos),
                            Some(&sz),
                            Some(dc),
                            Some(&src_pt),
                            COLORREF(0),
                            Some(&blend),
                            ULW_ALPHA,
                        )?;
                        let _ = ShowWindow(win.0, SW_SHOWNOACTIVATE);
                        markers.push(win);
                    }
                }
                Ok(())
            })();
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            result?;
        }
        Ok(markers)
    }
}
