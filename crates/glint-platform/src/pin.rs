use crate::{capture::bitmap_info, clipboard, filename, save_png, tray};
use anyhow::Result;
use glint_core::{CapturedDesktop, Point};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

struct Pin {
    image: CapturedDesktop,
    dir: PathBuf,
    zoom: f32,
    alpha: u8,
}
thread_local! {static PINS:RefCell<HashMap<isize,Rc<RefCell<Pin>>>>=RefCell::new(HashMap::new());}
pub fn unlock() {
    let handles = PINS.with(|pins| {
        pins.borrow()
            .keys()
            .map(|k| HWND(*k as _))
            .collect::<Vec<_>>()
    });
    for h in handles {
        // SAFETY: All tracked windows are owned by this UI thread.
        unsafe {
            let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, style & !(WS_EX_TRANSPARENT.0 as isize));
        }
    }
}
pub fn show(image: CapturedDesktop, dir: PathBuf) -> Result<()> {
    anyhow::ensure!(image.valid(), "Invalid pinned image");
    // SAFETY: Only plain handles cross the callback boundary. The per-window allocation remains in thread-local storage.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("Glint.Pin");
        RegisterClassW(&WNDCLASSW {
            style: CS_DBLCLKS | CS_DROPSHADOW,
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_SIZEALL)?,
            ..Default::default()
        });
        let r = image.bounds().inset(-1);
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class,
            w!("Glint pinned snip"),
            WS_POPUP,
            r.x,
            r.y,
            r.w,
            r.h,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?;
        let pin = Pin {
            image,
            dir,
            zoom: 1.,
            alpha: 255,
        };
        PINS.with(|pins| {
            pins.borrow_mut()
                .insert(h.0 as isize, Rc::new(RefCell::new(pin)))
        });
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
    }
    Ok(())
}
fn menu(h: HWND, pin: &RefCell<Pin>) -> Result<()> {
    let action = tray::popup(
        h,
        &[
            (1, "Copy", false),
            (2, "Save", false),
            (3, "Click-through", false),
            (4, "Close", false),
        ],
    )?;
    match action {
        1 => {
            clipboard::image(h, &pin.borrow().image)?;
            tray::toast("Pinned snip copied", None)?
        }
        2 => {
            let p = pin.borrow();
            save_png(&p.image, &filename(&p.dir, "png")?)?;
            tray::toast("Pinned snip saved", None)?
        }
        3 => {
            // SAFETY: The layered pin receives no input until unlocked from the tray.
            unsafe {
                let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
                SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_TRANSPARENT.0 as isize);
            }
            tray::toast("Click-through on · Restore from the tray", None)?
        }
        4 => {
            // SAFETY: HWND belongs to this callback thread.
            unsafe { DestroyWindow(h)? }
        }
        _ => {}
    }
    Ok(())
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: A local Rc keeps the pin alive across synchronous nested messages.
    unsafe {
        let Some(pin) = PINS.with(|p| p.borrow().get(&(h.0 as isize)).cloned()) else {
            return DefWindowProcW(h, msg, w, l);
        };
        match msg {
            WM_NCDESTROY => {
                PINS.with(|p| p.borrow_mut().remove(&(h.0 as isize)));
                return DefWindowProcW(h, msg, w, l);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                let pin = pin.borrow();
                let d = &pin.image;
                SetStretchBltMode(dc, HALFTONE);
                StretchDIBits(
                    dc,
                    1,
                    1,
                    r.right - 2,
                    r.bottom - 2,
                    0,
                    0,
                    d.width as i32,
                    d.height as i32,
                    Some(d.pixels.as_ptr().cast()),
                    &bitmap_info(d.bounds()),
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                let brush = CreateSolidBrush(COLORREF(0x00c5b6a9));
                FrameRect(dc, &r, brush);
                let _ = DeleteObject(brush.into());
                let _ = EndPaint(h, &ps);
            }
            WM_LBUTTONDOWN => {
                let _ = ReleaseCapture();
                SendMessageW(
                    h,
                    WM_NCLBUTTONDOWN,
                    Some(WPARAM(HTCAPTION as usize)),
                    Some(l),
                );
            }
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => {
                let _ = DestroyWindow(h);
            }
            WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => {
                let _ = DestroyWindow(h);
            }
            WM_RBUTTONUP => {
                if let Err(e) = menu(h, &pin) {
                    let _ = tray::toast(&e.to_string(), None);
                }
            }
            WM_MOUSEWHEEL => {
                let steps = (w.0 >> 16) as i16 as f32 / 120.;
                if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                    let a = {
                        let mut p = pin.borrow_mut();
                        p.alpha = (p.alpha as f32 + steps * 16.).clamp(32., 255.) as u8;
                        p.alpha
                    };
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA);
                } else {
                    let mut r = RECT::default();
                    let _ = GetWindowRect(h, &mut r);
                    let cursor = Point::new(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
                    let (width, height, ratio) = {
                        let mut p = pin.borrow_mut();
                        let old = p.zoom;
                        p.zoom = (old * 1.12f32.powf(steps)).clamp(0.08, 8.);
                        (
                            (p.image.width as f32 * p.zoom).round().max(1.) as i32 + 2,
                            (p.image.height as f32 * p.zoom).round().max(1.) as i32 + 2,
                            p.zoom / old,
                        )
                    };
                    let x = cursor.x - ((cursor.x - r.left) as f32 * ratio) as i32;
                    let y = cursor.y - ((cursor.y - r.top) as f32 * ratio) as i32;
                    let _ =
                        SetWindowPos(h, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
                    let _ = InvalidateRect(Some(h), None, false);
                }
            }
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}
