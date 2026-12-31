use glint_core::Rect;
use windows::{
    Win32::{Foundation::*, Graphics::Dwm::*, UI::WindowsAndMessaging::*},
    core::BOOL,
};
pub fn windows() -> Vec<Rect> {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumWindows calls synchronously with our live vector. DWM receives exact attribute sizes.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let mut hidden = 0u32;
            if pid != std::process::id()
                && IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut hidden).cast(), 4).is_ok()
                && hidden == 0
            {
                let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
                if ex.contains(WS_EX_TOOLWINDOW) && GetWindowTextLengthW(hwnd) == 0 {
                    return true.into();
                }
                if ex.contains(WS_EX_LAYERED) {
                    let (mut alpha, mut flags) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
                    if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags))
                        .is_ok()
                        && flags.contains(LWA_ALPHA)
                        && alpha == 0
                    {
                        return true.into();
                    }
                }
                let mut class_buf = [0u16; 64];
                let class_len = GetClassNameW(hwnd, &mut class_buf) as usize;
                let class_name = String::from_utf16_lossy(&class_buf[..class_len]);
                if matches!(class_name.as_str(), "Progman" | "WorkerW") {
                    return true.into();
                }
                let mut r = RECT::default();
                if DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    (&raw mut r).cast(),
                    size_of::<RECT>() as u32,
                )
                .is_ok()
                    && r.right > r.left
                    && r.bottom > r.top
                {
                    (*(data.0 as *mut Vec<Rect>)).push(Rect::new(
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                    ))
                }
            }
        }
        true.into()
    }
    let mut result = Vec::new();
    // SAFETY: No pointer escapes this enumeration.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&raw mut result) as isize));
    }
    result
}
