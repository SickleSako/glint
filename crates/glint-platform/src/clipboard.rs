use anyhow::{Result, ensure};
use glint_core::CapturedDesktop;
use windows::{
    Win32::{
        Foundation::*,
        System::{
            DataExchange::*, Memory::*, StationsAndDesktops::*, Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};
const CF_DIBV5: u32 = 17;
const CF_UNICODETEXT: u32 = 13;

pub fn png_bytes(image: &CapturedDesktop) -> Result<Vec<u8>> {
    let mut pixels = image.pixels.clone();
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    let mut data = Vec::with_capacity(pixels.len() / 8);
    let mut encoder = png::Encoder::new(&mut data, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.set_filter(png::Filter::Sub);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(data)
}
fn dib_bytes(img: &CapturedDesktop) -> Vec<u8> {
    // Explicit little-endian BITMAPV5HEADER avoids reading struct padding.
    let mut data = Vec::with_capacity(124 + img.pixels.len());
    data.resize(124, 0);
    for (offset, value) in [
        (0, 124u32),
        (4, img.width),
        (8, img.height),
        (12, 1 | (32 << 16)),
        (16, 3),
        (20, img.pixels.len() as u32),
        (40, 0x00ff0000),
        (44, 0x0000ff00),
        (48, 0x000000ff),
        (52, 0xff000000),
        (56, 0x73524742),
        (108, 4),
    ] {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    for row in img.pixels.chunks_exact(img.width as usize * 4).rev() {
        data.extend_from_slice(row)
    }
    data
}
struct Open;
impl Open {
    fn acquire(hwnd: HWND) -> Result<Self> {
        for _ in 0..10 {
            // SAFETY: The host window owns clipboard data until Windows takes ownership.
            if unsafe { OpenClipboard(Some(hwnd)) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        anyhow::bail!("Clipboard is busy")
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: Balanced with successful OpenClipboard.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
fn put(format: u32, data: &[u8]) -> Result<()> {
    // SAFETY: Allocation exactly fits data and stays locked during the copy. Only successful SetClipboardData transfers ownership.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            let _ = GlobalFree(Some(mem));
            anyhow::bail!("Clipboard lock failed")
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
        let _ = GlobalUnlock(mem);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(mem.0))) {
            let _ = GlobalFree(Some(mem));
            return Err(e.into());
        }
    }
    Ok(())
}
fn publish(hwnd: HWND, formats: &[(u32, &[u8])]) -> Result<()> {
    let _guard = Open::acquire(hwnd)?;
    // SAFETY: An owning HWND has opened the clipboard.
    unsafe { EmptyClipboard()? }
    for &(format, data) in formats {
        put(format, data)?
    }
    Ok(())
}
fn png_format() -> u32 {
    // SAFETY: Static NUL-terminated string.
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}
pub fn image(hwnd: HWND, img: &CapturedDesktop) -> Result<()> {
    encoded_image(hwnd, img, &png_bytes(img)?)
}
pub fn encoded_image(hwnd: HWND, img: &CapturedDesktop, png: &[u8]) -> Result<()> {
    publish(hwnd, &[(png_format(), png), (CF_DIBV5, &dib_bytes(img))])
}
fn unicode(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
pub fn text(hwnd: HWND, s: &str) -> Result<()> {
    publish(hwnd, &[(CF_UNICODETEXT, &unicode(s))])
}

fn verify(hwnd: HWND, format: u32, expected: &[u8]) -> Result<()> {
    let _guard = Open::acquire(hwnd)?;
    // SAFETY: Size checked before reading. No borrowed data survives unlock.
    unsafe {
        let block = HGLOBAL(GetClipboardData(format)?.0);
        ensure!(GlobalSize(block) >= expected.len());
        let ptr = GlobalLock(block);
        ensure!(!ptr.is_null());
        let equal = std::slice::from_raw_parts(ptr.cast::<u8>(), expected.len()) == expected;
        let _ = GlobalUnlock(block);
        ensure!(equal, "Clipboard mismatch");
    }
    Ok(())
}
/// Call before COM and GUI initialization, in the standalone diagnostics process only.
pub fn isolated_roundtrip() -> Result<()> {
    // SAFETY: No other threads or windows exist in this process at this point. The temporary
    // noninteractive station has its own clipboard. Always switch back before closing handles.
    unsafe {
        let original = GetProcessWindowStation()?;
        let desktop = GetThreadDesktop(GetCurrentThreadId())?;
        let station = CreateWindowStationW(PCWSTR::null(), 0, 0x37f, None)?;
        SetProcessWindowStation(station)?;
        let mut temp = None;
        let result = (|| -> Result<()> {
            let d = CreateDesktopW(
                w!("GlintDiagnostics"),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                0x1ff,
                None,
            )?;
            temp = Some(d);
            SetThreadDesktop(d)?;
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Glint"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )?;
            let result = (|| -> Result<()> {
                let s = "Glint · 測試";
                text(h, s)?;
                verify(h, CF_UNICODETEXT, &unicode(s))?;
                let mut img = CapturedDesktop::blank(glint_core::Rect::new(0, 0, 2, 1), vec![]);
                img.pixels.copy_from_slice(&[1, 2, 3, 255, 4, 5, 6, 255]);
                image(h, &img)?;
                verify(h, png_format(), &png_bytes(&img)?)?;
                verify(h, CF_DIBV5, &dib_bytes(&img))
            })();
            let _ = DestroyWindow(h);
            result
        })();
        SetProcessWindowStation(original)?;
        SetThreadDesktop(desktop)?;
        if let Some(d) = temp {
            let _ = CloseDesktop(d);
        }
        let _ = CloseWindowStation(station);
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dibv5_header_masks_and_bottom_up_rows() {
        let mut d = CapturedDesktop::blank(glint_core::Rect::new(-700, 10, 1, 2), vec![]);
        d.pixels = vec![1, 2, 3, 255, 4, 5, 6, 255];
        let bytes = dib_bytes(&d);
        let read = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        assert_eq!(read(0), 124);
        assert_eq!(read(8), 2);
        assert_eq!(read(12), 0x00200001);
        assert_eq!(read(40), 0x00ff0000);
        assert_eq!(read(52), 0xff000000);
        assert_eq!(&bytes[124..], &[4, 5, 6, 255, 1, 2, 3, 255]);
    }
    #[test]
    fn utf16_surrogate_pair_and_terminator() {
        assert_eq!(unicode("𐐀"), [1, 216, 0, 220, 0, 0])
    }
}
