#![windows_subsystem = "windows"]
mod app;
mod qa;
#[path = "windows.rs"]
mod win;
use anyhow::{Context, Result};
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let arg = args.next().unwrap_or_default();
    if arg == "--selftest" || arg == "--test-render" {
        // SAFETY: Optional console attachment for a GUI binary launched by a terminal.
        unsafe {
            let _ = windows::Win32::System::Console::AttachConsole(
                windows::Win32::System::Console::ATTACH_PARENT_PROCESS,
            );
        }
        if arg == "--selftest" {
            return qa::selftest();
        }
        return qa::renders(std::path::Path::new(
            &args.next().context("Expected output directory")?,
        ));
    }
    if arg == "--gif" {
        let src = args.next().context("Expected source MP4")?;
        let dst = args.next().context("Expected output GIF")?;
        return glint_platform::recorder::export_gif(src.as_ref(), dst.as_ref());
    }
    app::run(arg == "--capture")
}
