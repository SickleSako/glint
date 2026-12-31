# Glint

A native Windows 11 snipping and recording utility in Rust. Start `glint.exe` once, then press **Win+Shift+S** or click the tray icon. Drag a rectangle, adjust it with the handles, and press **Enter** to copy. Right-click the tray icon for other modes, settings, startup, and Quit.

Glint processes images and text locally. It uses Windows OCR language packs and the system media stack. FFmpeg is optional and only used for GIF export.

## Controls

| Key or gesture | Action |
|---|---|
| Win+Shift+S | Open the capture overlay while the tray override is checked |
| 1 / 2 / 3 / 4 / 5 | Region / Window / Record / Extract text / Pick color |
| Drag, then drag inside or on a handle | Select, move, or resize in physical desktop pixels |
| Arrow keys / Shift+Arrows | Move the selected rectangle by 1 px / 10 px |
| F | Select the full active monitor (or run OCR on it in Extract text mode) |
| Enter or Ctrl+C | Copy the selection, accept a color, or start recording |
| Ctrl+S | Save the snip as PNG and optionally copy it |
| O / P | Recognize text in the selection / pin the snip |
| X | Detect potentially sensitive words and add editable mosaic boxes |
| Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z | Undo / redo annotations |
| Tab / A / scroll | Cycle color format / toggle a 3×3 average / change loupe zoom |
| Escape or right-click | Cancel the capture overlay |
| Wheel / Shift+wheel on a pin | Zoom around the pointer / change opacity |
| Right-click a pin | Copy, save, enable click-through, or close |
| Double-click a pin or press Escape | Close the pin |

In **Window** mode, hover a top-level window and click to lock the selection. In **Extract text** mode, release the drag to run OCR. In **Region** mode the dock offers arrow, box, pen, highlighter, mosaic, auto-redact, numbered badges, swatches, undo, OCR, pin, save, and copy. Select a drawing tool again to return to adjustment. Restore click-through pins from the tray.

In **Record** mode, drag a region, choose system audio, and press **Record**. The HUD has pause, audio, and stop controls. Stop is also available from the tray. Glint trims at most one pixel from the right and bottom to keep NV12 dimensions even. Wait for the save notification before opening the MP4.

**Review redactions before sharing.** OCR can miss text, and a mosaic may preserve visual information. Windows can blank protected surfaces, secure desktops, or windows that explicitly exclude themselves from capture.

## Build and run

Use a current stable x64 MSVC Rust toolchain, Visual Studio C++ Build Tools, and a Windows SDK. The manifest is embedded by the MSVC linker.

```powershell
cargo build --release
.\target\release\glint.exe
.\target\release\glint.exe --capture
```

A second launch signals the existing tray process. Startup registration is off by default. The tray checkbox manages the Glint value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Keep the executable in a stable location when enabling startup.

The first launch creates `%APPDATA%\Glint\config.toml`. The tray **Settings** item opens it in Notepad. Saved files default to `%USERPROFILE%\Pictures\Glint`. Capture settings are reloaded on the next trigger. The tray override and startup items apply immediately.

| Option | Default | Meaning |
|---|---|---|
| `win_shift_s_override` | true | Install the low-level shortcut hook |
| `print_screen` | false | Also request Print Screen via RegisterHotKey, subject to availability |
| `launch_at_startup` | false | Run when signing into Windows |
| `auto_copy` | true | Copy when saving a PNG |
| `capture_cursor` | false | Composite the current system cursor |
| `default_color_format` | Hex | Hex, Rgb, Hsl, Hsv, or Oklch |
| `recent_colors` | [] | Last twelve distinct copied colors |
| `hdr_tonemap` | Aces | Aces or Reinhard for scRGB sources |
| `recording_fps` | 60 | Target frame rate, clamped to 1–240 |
| `recording_audio_loopback` | true | Start with system output audio enabled |

## Architecture

```text
          glint-app   Win32 pump, window lifetimes, CLI, effects
           /   |   \
          /    |    \
glint-platform | glint-renderer
 OS adapters   | GPU rendering and offscreen export
          \    |    /
           \   |   /
          glint-core
  geometry, colors, springs, config, annotations, reducer
```

* **glint-core** has no Windows dependencies. Input events go through `reduce`. The renderer reads a borrowed `UiViewModel`. Geometry uses signed physical coordinates and half-open rectangles.
* **glint-platform** owns capture, OCR, clipboard, recording, hotkeys, pins, and the tray. DXGI duplicates intersecting active outputs and crops on the GPU before mapped readback. GDI handles rotated displays, unavailable duplication, or lost access. HDR conversion caches the half-float transfer curve per output.
* **glint-renderer** shares the same Direct2D and DirectWrite passes across a DirectComposition flip swapchain and an offscreen bitmap. Annotation export omits all controls, dimming, and selection chrome. The tray holds no persistent renderer or desktop duplication session.
* **glint-app** owns the STA message pump and executes effects. It blocks in GetMessage when idle. OCR runs on a dedicated MTA worker. The recorder uses QPC time, BT.709 NV12, Media Foundation H.264 with hardware transforms requested, and optional WASAPI loopback AAC. Encoder selection depends on installed drivers. A muted start reserves a silent audio track for unmuting. An unavailable audio endpoint at startup falls back to video only.

## Verification

```powershell
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release

# Piping the GUI executable makes PowerShell wait and collect its JSON.
.\target\release\glint.exe --selftest | Out-String
.\target\release\glint.exe --test-render target\qa_renders | Out-Null
Get-ChildItem target\qa_renders\*.png
```

Self-test uses a private clipboard station, real display capture in memory, a hidden swapchain and recording HUD, a temporary synthetic H.264/AAC file, and in-memory text for OCR. It reports loopback availability separately. It never saves user screen pixels. The three 1600×1000 UI previews use a deterministic landscape. A single PNG path instead of a directory produces the selection preview alone.

For optional conversion, put FFmpeg on PATH and run `glint.exe --gif input.mp4 output.gif`. Existing GIFs are left intact.

