pub mod capture;
pub mod clipboard;
pub mod hotkey;
pub mod ocr;
pub mod pin;
pub mod recorder;
pub mod tray;
pub mod window_snap;
pub use glint_core::CapturedDesktop;
use windows::Win32::System::Com::*;
pub struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);
impl Apartment {
    pub fn mta() -> windows::core::Result<Self> {
        // SAFETY: Each successful initialization is balanced by Drop on the caller thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self(Default::default()))
    }
    pub fn sta() -> windows::core::Result<Self> {
        // SAFETY: The guard is !Send and balances initialization on the GUI thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self(Default::default()))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Constructed only after a successful CoInitializeEx.
        unsafe { CoUninitialize() }
    }
}
pub fn wide(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.as_ref().encode_wide().chain([0]).collect()
}
pub fn save_png(image: &CapturedDesktop, path: &std::path::Path) -> anyhow::Result<()> {
    write_png(&clipboard::png_bytes(image)?, path)
}
pub fn write_png(data: &[u8], path: &std::path::Path) -> anyhow::Result<()> {
    use std::io::Write;
    std::fs::File::create_new(path)?.write_all(data)?;
    Ok(())
}
pub fn filename(dir: &std::path::Path, ext: &str) -> anyhow::Result<std::path::PathBuf> {
    std::fs::create_dir_all(dir)?;
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    Ok(dir.join(format!("Glint-{id}.{ext}")))
}
