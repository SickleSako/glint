use crate::{capture::Dib, wide};
use anyhow::{Result, ensure};
use glint_core::{Config, Rect, Rgba8};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};
pub const CALLBACK: u32 = WM_APP + 2;
pub const FOLDER: u32 = 10;
pub const OVERRIDE: u32 = 11;
pub const STARTUP: u32 = 12;
pub const SETTINGS: u32 = 13;
pub const QUIT: u32 = 14;
pub const UNLOCK: u32 = 15;
pub const STOP: u32 = 16;
pub const INSTANT: u32 = 17;

static MENU_OPEN: AtomicBool = AtomicBool::new(false);
static LAST_TOAST: AtomicIsize = AtomicIsize::new(0);

pub fn menu_open() -> bool {
    MENU_OPEN.load(Ordering::Acquire)
}

struct MenuGuard;
impl MenuGuard {
    fn enter() -> Option<Self> {
        if MENU_OPEN
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Some(Self)
        } else {
            None
        }
    }
}
impl Drop for MenuGuard {
    fn drop(&mut self) {
        MENU_OPEN.store(false, Ordering::Release);
    }
}
pub struct Tray {
    data: NOTIFYICONDATAW,
}
fn icon() -> Result<HICON> {
    // Prefer the multi-resolution icon embedded in glint.exe (resource ID 1) loaded at the exact
    // system DPI-aware small icon dimensions so the tray icon stays razor-sharp at 100-200% scale.
    // SAFETY: Loads a fresh owned HICON handle (no LR_SHARED) that Tray::drop destroys.
    unsafe {
        if let Ok(module) = GetModuleHandleW(None) {
            let cx = GetSystemMetrics(SM_CXSMICON).max(16);
            let cy = GetSystemMetrics(SM_CYSMICON).max(16);
            if let Ok(handle) = LoadImageW(
                Some(module.into()),
                PCWSTR(std::ptr::without_provenance(1)),
                IMAGE_ICON,
                cx,
                cy,
                LR_DEFAULTCOLOR,
            ) && !handle.is_invalid()
            {
                return Ok(HICON(handle.0));
            }
        }
    }
    // Fallback procedural icon when running inside test harnesses without embedded resources.
    let mut dib = Dib::new(Rect::new(0, 0, 32, 32))?;
    for (i, pixel) in dib.pixels().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let mut a = 0;
        let mut b = 0;
        for j in 0..16 {
            let x = ((i % 32) as f32 + (j % 4) as f32 / 4. - 15.875).abs();
            let y = ((i / 32) as f32 + (j / 4) as f32 / 4. - 15.875).abs();
            if (x - 7.).max(0.).hypot((y - 7.).max(0.)) <= 8. {
                a += 1;
                if (x * y < 8. && x + y < 10.) || ((8.2..10.4).contains(&x.max(y)) && x.min(y) > 4.)
                {
                    b += 1
                }
            }
        }
        for (v, (bg, fg)) in pixel
            .iter_mut()
            .zip([(47, 255), (35, 239), (27, 216), (255, 255)])
        {
            *v = ((bg * (a - b) + fg * b) / 16) as u8
        }
    }
    // SAFETY: CreateIconIndirect copies both bitmaps. The mask is a 1bpp 32x32 buffer.
    unsafe {
        let mask = CreateBitmap(32, 32, 1, 1, Some([0u8; 128].as_ptr().cast()));
        let info = ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: HBITMAP(GetCurrentObject(dib.dc, OBJ_BITMAP).0),
            ..Default::default()
        };
        let result = CreateIconIndirect(&info);
        let _ = DeleteObject(mask.into());
        Ok(result?)
    }
}
impl Tray {
    pub fn add(hwnd: HWND) -> Result<Self> {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: CALLBACK,
            hIcon: icon()?,
            ..Default::default()
        };
        for (a, b) in data.szTip.iter_mut().zip("Glint · Capture".encode_utf16()) {
            *a = b
        }
        let tray = Self { data };
        tray.restore()?;
        Ok(tray)
    }
    pub fn restore(&self) -> Result<()> {
        // SAFETY: The shell copies a fully sized struct, and we retain the icon until deletion.
        unsafe { Shell_NotifyIconW(NIM_ADD, &self.data).ok()? }
        Ok(())
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: Delete the icon before freeing its handle.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            let _ = DestroyIcon(self.data.hIcon);
        }
    }
}
pub(crate) fn popup(hwnd: HWND, items: &[(u32, &str, bool)]) -> Result<u32> {
    let Some(_guard) = MenuGuard::enter() else {
        return Ok(0);
    };
    // SAFETY: Menu belongs to this thread and stays valid for the synchronous modal loop.
    unsafe {
        let menu = CreatePopupMenu()?;
        let result = (|| -> Result<u32> {
            for &(id, text, checked) in items {
                let flags = if id == 0 {
                    MF_SEPARATOR
                } else if checked {
                    MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(menu, flags, id as usize, PCWSTR(wide(text).as_ptr()))?;
            }
            let mut p = POINT::default();
            GetCursorPos(&mut p)?;
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenuEx(
                menu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                p.x,
                p.y,
                hwnd,
                None,
            )
            .0;
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            Ok(cmd as u32)
        })();
        let _ = DestroyMenu(menu);
        result
    }
}
pub fn menu(hwnd: HWND, cfg: &Config, recording: bool) -> Result<u32> {
    let mut items = vec![
        (1, "Capture region\tWin+Shift+S", false),
        (2, "Capture window", false),
        (3, "Record region", false),
        (4, "Extract text (OCR)", false),
        (5, "Color picker", false),
        (0, "", false),
        (FOLDER, "Open captures folder", false),
        (INSTANT, "Instant copy on release", cfg.instant_capture),
        (OVERRIDE, "Override Win+Shift+S", cfg.win_shift_s_override),
        (STARTUP, "Launch at Windows startup", cfg.launch_at_startup),
        (SETTINGS, "Settings", false),
        (UNLOCK, "Disable click-through on pins", false),
        (0, "", false),
        (QUIT, "Quit Glint", false),
    ];
    if recording {
        items.splice(..5, [(STOP, "Stop recording", false)]);
    }
    popup(hwnd, &items)
}
pub fn startup(on: bool) -> Result<()> {
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    // SAFETY: Writes a single quoted REG_SZ value including its terminator under the current user.
    unsafe {
        if on {
            let value = wide(format!("\"{}\"", std::env::current_exe()?.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key,
                w!("Glint"),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
            .ok()?;
        } else {
            let status = RegDeleteKeyValueW(HKEY_CURRENT_USER, key, w!("Glint"));
            if status != ERROR_FILE_NOT_FOUND {
                status.ok()?
            }
        }
    }
    Ok(())
}
pub fn open(path: &Path, editor: bool) -> Result<()> {
    let p = wide(path);
    let args = wide(format!("\"{}\"", path.display()));
    // SAFETY: Strings are terminated and valid until ShellExecute returns.
    let h = unsafe {
        if editor {
            ShellExecuteW(
                None,
                w!("open"),
                w!("notepad.exe"),
                PCWSTR(args.as_ptr()),
                None,
                SW_SHOWNORMAL,
            )
        } else {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(p.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        }
    };
    ensure!(h.0 as usize > 32, "Could not open {}", path.display());
    Ok(())
}
unsafe extern "system" fn toast_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: WM_TIMER runs on the owning thread, destruction cancels outstanding timers.
    unsafe {
        if msg == WM_TIMER || msg == WM_LBUTTONUP {
            let _ = DestroyWindow(h);
            LRESULT(0)
        } else {
            DefWindowProcW(h, msg, w, l)
        }
    }
}
pub fn toast(text: &str, swatch: Option<Rgba8>) -> Result<()> {
    toast_window(text, swatch, true)
}
pub fn diagnostic() -> Result<()> {
    toast_window("Glint", None, false)
}
fn toast_window(text: &str, swatch: Option<Rgba8>, visible: bool) -> Result<()> {
    // SAFETY: The layered window copies the prepared bitmap before this function releases it.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("Glint.Toast");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(toast_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let mut area = RECT::default();
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut area).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
        let size = SIZE { cx: 362, cy: 58 };
        let pos = POINT {
            x: area.right - size.cx - 20,
            y: area.bottom - size.cy - 20,
        };
        let mut dib = Dib::new(Rect::new(0, 0, size.cx, size.cy))?;
        for p in dib.pixels().as_chunks_mut::<4>().0 {
            p.copy_from_slice(&[32, 25, 22, 255])
        }
        let font = CreateFontW(
            -16,
            0,
            0,
            0,
            500,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old = SelectObject(dib.dc, font.into());
        SetBkMode(dib.dc, TRANSPARENT);
        SetTextColor(dib.dc, COLORREF(0x00fff3eb));
        let mut line: Vec<u16> = text
            .replace(['\n', '\r'], " ")
            .encode_utf16()
            .take(168)
            .collect();
        let mut bounds = RECT {
            left: 46,
            top: 0,
            right: size.cx - 16,
            bottom: size.cy,
        };
        DrawTextW(
            dib.dc,
            &mut line,
            &mut bounds,
            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(dib.dc, old);
        let _ = DeleteObject(font.into());
        let col = swatch.unwrap_or(Rgba8::rgb(154, 212, 194));
        let (w, h, rad) = (size.cx as f32, size.cy as f32, 14.0f32);
        for (i, p) in dib.pixels().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (xi, yi) = (i as i32 % size.cx, i as i32 / size.cx);
            let (xf, yf) = (xi as f32 + 0.5, yi as f32 + 0.5);
            // Signed distance to rounded rectangle for smooth anti-aliased edges + subtle 1px glass rim.
            let qx = (xf - w * 0.5).abs() - (w * 0.5 - rad);
            let qy = (yf - h * 0.5).abs() - (h * 0.5 - rad);
            let sd = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad;
            let cov = (0.5 - sd).clamp(0.0, 1.0);
            if cov <= 0.0 {
                p.fill(0);
                continue;
            }
            // Anti-aliased color swatch dot at (24, 29), radius 9.2
            let dot_sd = (xf - 24.0).hypot(yf - 29.0) - 9.2;
            let dot_t = (0.5 - dot_sd).clamp(0.0, 1.0);
            let mut b = p[0] as f32 * (1.0 - dot_t) + col.b as f32 * dot_t;
            let mut g = p[1] as f32 * (1.0 - dot_t) + col.g as f32 * dot_t;
            let mut r = p[2] as f32 * (1.0 - dot_t) + col.r as f32 * dot_t;
            // Subtle crisp translucent 1px inner border highlight.
            if (-1.2..0.2).contains(&sd) {
                let rim = 0.14;
                b = b * (1.0 - rim) + 255.0 * rim;
                g = g * (1.0 - rim) + 255.0 * rim;
                r = r * (1.0 - rim) + 255.0 * rim;
            }
            // Premultiply by coverage for UpdateLayeredWindow (AC_SRC_ALPHA).
            p[0] = (b * cov).round() as u8;
            p[1] = (g * cov).round() as u8;
            p[2] = (r * cov).round() as u8;
            p[3] = (255.0 * cov).round() as u8;
        }
        let h = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            class,
            None,
            WS_POPUP,
            pos.x,
            pos.y,
            size.cx,
            size.cy,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 250,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        if let Err(e) = UpdateLayeredWindow(
            h,
            None,
            Some(&pos),
            Some(&size),
            Some(dib.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        ) {
            let _ = DestroyWindow(h);
            return Err(e.into());
        }
        // Intentionally do NOT set WDA_EXCLUDEFROMCAPTURE on the post-capture toast:
        // NVIDIA ShadowPlay / Instant Replay treats any visible WDA_EXCLUDEFROMCAPTURE
        // window as DRM-protected content and can silently pause or disable replay capture.
        if !visible {
            DestroyWindow(h)?;
            return Ok(());
        }
        let prev = LAST_TOAST.swap(h.0 as isize, Ordering::AcqRel);
        if prev != 0 {
            let prev_hwnd = HWND(prev as _);
            if IsWindow(Some(prev_hwnd)).as_bool() {
                let _ = DestroyWindow(prev_hwnd);
            }
        }
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        SetTimer(Some(h), 1, 2300, None);
    }
    Ok(())
}
