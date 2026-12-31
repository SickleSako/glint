<p align="center">
  <img src="docs/glint-icon.png" alt="Glint app icon" width="128" height="128" />
</p>

<h1 align="center">Glint</h1>

<p align="center">
  <strong>Ultra-fast native Windows 11 screenshot, annotation, OCR, color picker, and screen recording utility</strong><br/>
  Written in Rust with Direct2D, DirectComposition, DXGI Desktop Duplication, WinRT OCR, and Media Foundation.
</p>

- **~1.8 MB** standalone executable — native Windows icon, no installer, no runtime, no telemetry
- **~2.1 MiB** idle private RAM (**0% CPU**, **0 MB VRAM** when idle in the system tray)
- **Instant Copy (`⚡`)** — drag & release copies to clipboard and auto-saves straight to `Pictures\Screenshots`, or hold `Shift` (or toggle `⚡` off) to open the full annotation/pin/redact dock
- **Dedicated keyboard hook thread** — zero keystroke lag, unblockable `Esc` dismiss, and clean `Win+Shift+S` override

![Glint selection and annotation dock](docs/overlay_selection.png)

## Download & Install (Windows 11 x64)

1. Download **`glint.exe`** from the [latest GitHub Release](https://github.com/SickleSako/glint/releases/latest).
2. Move `glint.exe` to a permanent folder (for example `%LOCALAPPDATA%\Glint\glint.exe`) and double-click it.
3. Glint starts quietly in your system tray (`^` overflow icon). Press **`Win+Shift+S`** anywhere to capture.
4. *(Optional)* Right-click the Glint tray icon and check **Launch at Windows startup** so it starts automatically every time you sign in.

> Glint processes all captures, OCR, and recordings 100% locally using native Windows APIs (DXGI, WinRT OCR, Media Foundation, WASAPI loopback). FFmpeg is optional and only used for `--gif` conversion.

## Modes & Previews

| Mode | Key | Behavior |
|---|---|---|
| **Region** | `1` | Drag a region — instantly copies & saves when **⚡ Instant** is ON (hold `Shift` on release or toggle `⚡` off to open the edit dock) |
| **Window** | `2` | Smoothly snaps to top-level windows — click to capture (or hold `Shift` to edit) |
| **Record** | `3` | Region video capture (H.264 MP4 + optional WASAPI system audio loopback) with floating pause/audio/stop HUD |
| **Extract text (OCR)** | `4` | Drag any region to copy recognized text via local WinRT OCR |
| **Color picker** | `5` | High-DPI magnified pixel loupe with `Hex / RGB / HSL / HSV / OKLCH`, 3×3 OLED subpixel averaging, and scroll zoom |

![Glint color picker and Instant mode toggle](docs/overlay_color_picker.png)

![Glint annotation tools](docs/overlay_annotations.png)

## Controls

| Key or gesture | Action |
|---|---|
| `Win+Shift+S` | Open the capture overlay (or close it if already open) |
| `1` / `2` / `3` / `4` / `5` | Region / Window / Record / Extract text / Pick color |
| `I` or `⚡` button | Toggle **Instant copy on release** (persists to config) |
| Hold `Shift` on release | Temporarily open the Edit/Annotate dock when Instant mode is ON |
| Drag / handles | Select, move, or resize in exact physical desktop pixels |
| `Arrow keys` / `Shift+Arrows` | Nudge the selection by 1 px / 10 px |
| `F` | Capture or select the full active monitor |
| `Enter` or `Ctrl+C` | Copy (& auto-save), accept a color, or start recording |
| `Ctrl+S` | Save PNG (and copy when `auto_copy` is enabled) |
| `O` / `P` | Extract text (OCR) / pin floating screenshot on top of windows |
| `X` | Auto-redact detected secrets/emails/IPs/tokens with mosaic boxes |
| `Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z` | Undo / redo annotations |
| `Tab` / `A` / scroll | Cycle color format / toggle 3×3 pixel averaging / change loupe zoom |
| `Esc` or right-click | Dismiss the overlay immediately |
| Wheel / `Shift+wheel` on a pin | Zoom around pointer / adjust pin opacity |
| Right-click / double-click a pin | Copy, save, toggle click-through, or close |

> **Review redactions before sharing.** OCR can miss text, and mosaic blocks may preserve partial visual information. Windows may blank DRM-protected surfaces, secure desktops, or windows that exclude themselves from capture.

## Configuration

The first launch creates `%APPDATA%\Glint\config.toml` (accessible via **Tray → Settings**). Saved captures default to `%USERPROFILE%\Pictures\Screenshots`.

| Option | Default | Meaning |
|---|---|---|
| `save_directory` | `%USERPROFILE%\Pictures\Screenshots` | Output folder for PNG screenshots and MP4 recordings |
| `win_shift_s_override` | `true` | Intercept `Win+Shift+S` via dedicated low-level hook thread |
| `print_screen` | `false` | Also register `Print Screen` hotkey |
| `auto_copy` | `true` | Copy image to clipboard when explicitly saving (`Ctrl+S`) |
| `auto_save` | `true` | Automatically save PNG to `save_directory` when copying |
| `instant_capture` | `true` | Immediately copy & save on mouse release (`Shift` opens edit dock) |
| `launch_at_startup` | `false` | Register under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` |
| `capture_cursor` | `false` | Composite the system mouse cursor into captures |
| `default_color_format` | `Hex` | `Hex`, `Rgb`, `Hsl`, `Hsv`, or `Oklch` |
| `hdr_tonemap` | `Aces` | `Aces` or `Reinhard` tonemapping for HDR (`scRGB`) displays |
| `recording_fps` | `60` | Target recording frame rate (`1–240`) |
| `recording_audio_loopback` | `true` | Record system audio via WASAPI loopback |

## Build from Source

Requires a current stable `x86_64-pc-windows-msvc` Rust toolchain, Visual Studio C++ Build Tools, and Windows SDK.

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release
.\target\release\glint.exe
```

### Architecture

```text
          glint-app   Win32 pump, window lifetimes, CLI, effects
           /   |   \
          /    |    \
glint-platform | glint-renderer
 OS adapters   | GPU Direct2D / DirectComposition rendering
          \    |    /
           \   |   /
          glint-core
  pure state machine, geometry, springs, colors, annotations, config
```

### Diagnostics & CLI

```powershell
.\target\release\glint.exe --capture                    # Launch straight into region capture
.\target\release\glint.exe --selftest | Out-String      # Run 8 local Windows diagnostics
.\target\release\glint.exe --test-render target\qa      # Render deterministic UI previews
.\target\release\glint.exe --gif clip.mp4 clip.gif      # Convert recording to palette GIF (requires FFmpeg)
```
