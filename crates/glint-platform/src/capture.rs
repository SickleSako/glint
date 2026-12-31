use anyhow::{Context, Result, ensure};
use glint_core::*;
use windows::{
    Win32::{
        Devices::Display::*,
        Foundation::*,
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::*,
        },
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Interface},
};

pub fn desktop_bounds() -> Rect {
    // SAFETY: Metric indices have no pointer arguments.
    unsafe {
        Rect::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}
pub fn monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn monitor(h: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: These callbacks are synchronous. The RECT is valid during this call.
        unsafe {
            let r = *r;
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (*(data.0 as *mut Vec<MonitorInfo>)).push(MonitorInfo {
                bounds: Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top),
                dpi: x.max(96),
            });
        }
        true.into()
    }
    let mut v = vec![];
    // SAFETY: The vector outlives the callback.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor), LPARAM((&raw mut v) as isize));
    }
    v
}
fn sdr_white(name: &[u16; 32]) -> Option<f32> {
    // SAFETY: Counts bound both arrays and each device-info header leads its typed payload.
    unsafe {
        let (mut np, mut nm) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm)
            .ok()
            .ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut np,
            paths.as_mut_ptr(),
            &mut nm,
            modes.as_mut_ptr(),
            None,
        )
        .ok()
        .ok()?;
        for p in &paths[..np as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: p.sourceInfo.adapterId,
                    id: p.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut src.header) == 0 && src.viewGdiDeviceName == *name {
                let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                        size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                        adapterId: p.targetInfo.adapterId,
                        id: p.targetInfo.id,
                    },
                    ..Default::default()
                };
                if DisplayConfigGetDeviceInfo(&mut white.header) == 0 {
                    return Some(80. * white.SDRWhiteLevel as f32 / 1000.);
                }
            }
        }
    }
    None
}

pub(crate) struct Dib {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    r: Rect,
}
impl Dib {
    pub fn new(r: Rect) -> Result<Self> {
        ensure!(r.w > 0 && r.h > 0, "Empty bitmap");
        // SAFETY: Top-down uncompressed 32bpp DIB has exactly width*4 bytes per row.
        unsafe {
            let dc = CreateCompatibleDC(None);
            ensure!(!dc.is_invalid(), "No memory DC");
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(
                Some(dc),
                &bitmap_info(r),
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            ) {
                Ok(v) => v,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e.into());
                }
            };
            let old = SelectObject(dc, bmp.into());
            Ok(Self {
                dc,
                bmp,
                old,
                bits: bits.cast(),
                r,
            })
        }
    }
    pub fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: Drain batched writes before CPU access. Exclusive borrow keeps the DIB selected and alive.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.r.w as usize * self.r.h as usize * 4)
        }
    }
    fn cursor(&self) {
        // SAFETY: GetIconInfo creates caller-owned bitmaps. The shared cursor is borrowed.
        unsafe {
            let mut ci = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            let mut info = ICONINFO::default();
            if GetCursorInfo(&mut ci).is_ok()
                && ci.flags == CURSOR_SHOWING
                && GetIconInfo(HICON(ci.hCursor.0), &mut info).is_ok()
            {
                let _ = DrawIconEx(
                    self.dc,
                    ci.ptScreenPos.x - self.r.x - info.xHotspot as i32,
                    ci.ptScreenPos.y - self.r.y - info.yHotspot as i32,
                    HICON(ci.hCursor.0),
                    0,
                    0,
                    0,
                    None,
                    DI_NORMAL,
                );
                let _ = DeleteObject(info.hbmMask.into());
                let _ = DeleteObject(info.hbmColor.into());
            }
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: Restore the stock object before deleting owned resources.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
pub fn bitmap_info(r: Rect) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: r.w,
            biHeight: -r.h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

struct Output {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    dup: IDXGIOutputDuplication,
    stage: Option<ID3D11Texture2D>,
    src: D3D11_BOX,
    region: Rect,
    white: f32,
    hdr_lut: Option<Box<[u8]>>,
    ready: bool,
}
fn outputs(bounds: Rect, monitors: &[MonitorInfo]) -> Result<Vec<Output>> {
    // SAFETY: All COM objects are RAII-owned on the capture thread. Only attached, intersecting outputs are duplicated.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut out = vec![];
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else {
                break;
            };
            for j in 0.. {
                let Ok(output) = adapter.EnumOutputs(j) else {
                    break;
                };
                let d = output.GetDesc()?;
                if !d.AttachedToDesktop.as_bool() {
                    continue;
                }
                let a = d.DesktopCoordinates;
                let Some(region) =
                    bounds.intersect(Rect::new(a.left, a.top, a.right - a.left, a.bottom - a.top))
                else {
                    continue;
                };
                ensure!(
                    d.Rotation == DXGI_MODE_ROTATION_IDENTITY,
                    "Rotated output uses GDI"
                );
                let (mut device, mut context) = (None, None);
                D3D11CreateDevice(
                    &adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )?;
                let device = device.context("No device")?;
                let context = context.context("No context")?;
                let hdr = output
                    .cast::<IDXGIOutput6>()
                    .and_then(|o| o.GetDesc1())
                    .is_ok_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020);
                let dup = if hdr {
                    output.cast::<IDXGIOutput5>()?.DuplicateOutput1(
                        &device,
                        0,
                        &[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM],
                    )?
                } else {
                    output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?
                };
                let src = D3D11_BOX {
                    left: (region.x - a.left) as u32,
                    top: (region.y - a.top) as u32,
                    right: (region.right() - a.left) as u32,
                    bottom: (region.bottom() - a.top) as u32,
                    front: 0,
                    back: 1,
                };
                out.push(Output {
                    device,
                    context,
                    dup,
                    stage: None,
                    src,
                    region,
                    white: if hdr {
                        sdr_white(&d.DeviceName).unwrap_or(80.)
                    } else {
                        80.
                    },
                    hdr_lut: None,
                    ready: false,
                });
            }
        }
        ensure!(
            !out.is_empty()
                && monitors
                    .iter()
                    .filter_map(|m| m.bounds.intersect(bounds))
                    .all(|r| out.iter().any(|o| o.region == r)),
            "Incomplete DXGI topology"
        );
        Ok(out)
    }
}
impl Output {
    fn refresh(&mut self, image: &mut CapturedDesktop, curve: Tonemap) -> Result<()> {
        // SAFETY: Each successful AcquireNextFrame is paired with ReleaseFrame, including error paths.
        unsafe {
            let tries = if self.ready { 1 } else { 2 };
            for _ in 0..tries {
                let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut res = None;
                match self.dup.AcquireNextFrame(
                    if self.ready { 0 } else { 16 },
                    &mut info,
                    &mut res,
                ) {
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT && self.ready => return Ok(()),
                    Err(e) => return Err(e.into()),
                    Ok(()) => {}
                }
                if info.AccumulatedFrames == 0 && info.LastPresentTime == 0 {
                    self.dup.ReleaseFrame()?;
                    if self.ready {
                        return Ok(());
                    }
                    continue;
                }
                let result = res
                    .context("Missing desktop resource")
                    .and_then(|x| self.read(&x, image, curve));
                self.dup.ReleaseFrame()?;
                result?;
                self.ready = true;
                return Ok(());
            }
        }
        anyhow::bail!("No desktop frame")
    }
    fn read(
        &mut self,
        res: &IDXGIResource,
        image: &mut CapturedDesktop,
        curve: Tonemap,
    ) -> Result<()> {
        // SAFETY: Crop is contained within this output. CPU access is bounded by the mapped row pitch and ends before Unmap.
        unsafe {
            let tex: ID3D11Texture2D = res.cast()?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut d);
            ensure!(
                d.Width >= self.src.right && d.Height >= self.src.bottom,
                "Output resized"
            );
            if let Some(stage) = &self.stage {
                let mut previous = D3D11_TEXTURE2D_DESC::default();
                stage.GetDesc(&mut previous);
                ensure!(previous.Format == d.Format, "Display format changed");
            }
            let hdr = d.Format == DXGI_FORMAT_R16G16B16A16_FLOAT;
            ensure!(
                hdr || d.Format == DXGI_FORMAT_B8G8R8A8_UNORM,
                "Unsupported format"
            );
            let r = self.region;
            if self.stage.is_none() {
                d.Width = r.w as u32;
                d.Height = r.h as u32;
                d.Usage = D3D11_USAGE_STAGING;
                d.BindFlags = 0;
                d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                d.MiscFlags = 0;
                self.device
                    .CreateTexture2D(&d, None, Some(&mut self.stage))?
            }
            // There are only 65,536 possible half-float bit patterns. Cache the
            // complete transfer curve per output instead of doing three powf calls per pixel.
            if hdr && self.hdr_lut.is_none() {
                self.hdr_lut = Some(
                    (0..=u16::MAX)
                        .map(|bits| {
                            let v = half::f16::from_bits(bits).to_f32();
                            tonemap([v; 3], self.white, curve).r
                        })
                        .collect(),
                );
            }
            let stage = self.stage.as_ref().context("Missing staging texture")?;
            self.context
                .CopySubresourceRegion(stage, 0, 0, 0, 0, &tex, 0, Some(&self.src));
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(stage, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            for y in 0..r.h {
                let start = ((r.y + y - image.vy) as usize * image.width as usize
                    + (r.x - image.vx) as usize)
                    * 4;
                let row = &mut image.pixels[start..start + r.w as usize * 4];
                let src = map
                    .pData
                    .cast::<u8>()
                    .add(y as usize * map.RowPitch as usize);
                if hdr && let Some(lut) = &self.hdr_lut {
                    for (i, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let channel = |k: usize| {
                            lut[src.cast::<u16>().add(i * 4 + k).read_unaligned() as usize]
                        };
                        *p = [channel(2), channel(1), channel(0), 255]
                    }
                } else {
                    std::ptr::copy_nonoverlapping(src, row.as_mut_ptr(), row.len())
                }
            }
            self.context.Unmap(stage, 0);
        }
        Ok(())
    }
}

/// The previous complete frame remains available when duplication reports a timeout.
pub struct Session {
    outputs: Vec<Output>,
    dib: Option<Dib>,
    image: CapturedDesktop,
    composited: Option<CapturedDesktop>,
    cursor: bool,
    curve: Tonemap,
}
impl Session {
    pub fn new(bounds: Rect, cfg: &Config) -> Self {
        let monitors = monitors();
        Self {
            outputs: outputs(bounds, &monitors).unwrap_or_default(),
            dib: None,
            image: CapturedDesktop::blank(bounds, monitors),
            composited: None,
            cursor: cfg.capture_cursor,
            curve: cfg.hdr_tonemap,
        }
    }
    pub fn backend(&self) -> &'static str {
        if self.outputs.is_empty() {
            "GDI"
        } else {
            "DXGI"
        }
    }
    pub fn next_frame(&mut self) -> Result<&CapturedDesktop> {
        self.frame(true)
    }
    pub(crate) fn video_frame(&mut self) -> Result<&CapturedDesktop> {
        self.frame(false)
    }
    fn frame(&mut self, opaque: bool) -> Result<&CapturedDesktop> {
        let r = self.image.bounds();
        for o in &mut self.outputs {
            if o.refresh(&mut self.image, self.curve).is_err() {
                // Includes DXGI_ERROR_ACCESS_LOST. Retire the whole topology instead of mixing stale frames.
                self.outputs.clear();
                break;
            }
        }
        if self.outputs.is_empty() || self.cursor {
            if self.dib.is_none() {
                self.dib = Some(Dib::new(r)?)
            }
            let dib = self.dib.as_mut().context("DIB unavailable")?;
            if self.outputs.is_empty() {
                // SAFETY: The screen DC is returned to the same thread immediately after the bounded copy.
                unsafe {
                    let screen = GetDC(None);
                    let result = BitBlt(
                        dib.dc,
                        0,
                        0,
                        r.w,
                        r.h,
                        Some(screen),
                        r.x,
                        r.y,
                        SRCCOPY | CAPTUREBLT,
                    );
                    ReleaseDC(None, screen);
                    result?;
                }
            } else {
                dib.pixels().copy_from_slice(&self.image.pixels)
            }
            if self.cursor {
                // Keep the last DXGI frame cursor-free when AcquireNextFrame times out.
                dib.cursor();
                let out = self
                    .composited
                    .get_or_insert_with(|| CapturedDesktop::blank(r, self.image.monitors.clone()));
                out.pixels.copy_from_slice(dib.pixels());
                if opaque {
                    for pixel in out.pixels.as_chunks_mut::<4>().0 {
                        pixel[3] = 255
                    }
                }
                return Ok(out);
            }
            self.image.pixels.copy_from_slice(dib.pixels());
        }
        if opaque {
            // Word-aligned alpha mask lets LLVM auto-vectorize (AVX2) over 8 pixels per cycle.
            let (head, words, tail) = unsafe { self.image.pixels.align_to_mut::<u32>() };
            if head.is_empty() && tail.is_empty() {
                for w in words {
                    *w |= 0xff00_0000;
                }
            } else {
                for p in self.image.pixels.as_chunks_mut::<4>().0 {
                    p[3] = 255
                }
            }
        }
        Ok(&self.image)
    }
}
pub fn gdi_diagnostic() -> Result<()> {
    let mut s = Session {
        outputs: vec![],
        dib: None,
        image: CapturedDesktop::blank(Rect::new(0, 0, 64, 64), vec![]),
        composited: None,
        cursor: false,
        curve: Tonemap::Aces,
    };
    ensure!(s.next_frame()?.pixels.len() == 64 * 64 * 4);
    Ok(())
}
pub fn capture(cfg: &Config) -> Result<(CapturedDesktop, &'static str)> {
    let mut session = Session::new(desktop_bounds(), cfg);
    session.next_frame()?;
    let backend = session.backend();
    Ok((session.composited.unwrap_or(session.image), backend))
}
