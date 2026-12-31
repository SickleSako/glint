//! DirectComposition and memory targets share a single 96-DPI rendering pass.
mod canvas;
mod chrome;
mod icons;
mod marks;
mod showcase;
use anyhow::{Context, Result};
use canvas::*;
use glint_core::*;
pub use showcase::backdrop;
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            Dxgi::{Common::*, *},
        },
    },
    core::Interface,
};

struct Presentation {
    chain: IDXGISwapChain1,
    _device: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
}
pub struct Renderer {
    canvas: Canvas,
    target: ID2D1Bitmap1,
    live: Option<Presentation>,
    viewport: Rect,
}
fn props(options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.,
        dpiY: 96.,
        bitmapOptions: options,
        ..Default::default()
    }
}
impl Renderer {
    pub fn for_window(hwnd: HWND, desktop: &CapturedDesktop) -> Result<Self> {
        Self::create(Some(hwnd), Some(desktop), desktop.bounds())
    }
    pub fn hud(hwnd: HWND, viewport: Rect) -> Result<Self> {
        Self::create(Some(hwnd), None, viewport)
    }
    fn create(
        hwnd: Option<HWND>,
        desktop: Option<&CapturedDesktop>,
        viewport: Rect,
    ) -> Result<Self> {
        // SAFETY: All COM resources are local to this renderer and used on its creating thread.
        unsafe {
            let mut d3d = None;
            for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                if D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    None,
                )
                .is_ok()
                {
                    break;
                }
            }
            let d3d = d3d.context("D3D11 is unavailable")?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let d2d = D2D1CreateDevice(&dxgi, None)?;
            let dc = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let size = D2D_SIZE_U {
                width: viewport.w as u32,
                height: viewport.h as u32,
            };
            let (target, live) = if let Some(h) = hwnd {
                let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.width,
                    Height: size.height,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    Scaling: DXGI_SCALING_STRETCH,
                    ..Default::default()
                };
                let chain = factory.CreateSwapChainForComposition(&d3d, &desc, None)?;
                dxgi.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1)?;
                let surface: IDXGISurface = chain.GetBuffer(0)?;
                let bitmap = dc.CreateBitmapFromDxgiSurface(
                    &surface,
                    Some(&props(
                        D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    )),
                )?;
                let comp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
                let target = comp.CreateTargetForHwnd(h, true)?;
                let visual = comp.CreateVisual()?;
                visual.SetContent(&chain)?;
                target.SetRoot(&visual)?;
                comp.Commit()?;
                (
                    bitmap,
                    Some(Presentation {
                        chain,
                        _device: comp,
                        _target: target,
                        _visual: visual,
                    }),
                )
            } else {
                (
                    dc.CreateBitmap(size, None, 0, &props(D2D1_BITMAP_OPTIONS_TARGET))?,
                    None,
                )
            };
            dc.SetTarget(&target);
            dc.SetDpi(96., 96.);
            let canvas = Canvas::new(dc, desktop, viewport)?;
            Ok(Self {
                canvas,
                target,
                live,
                viewport,
            })
        }
    }
    fn pass(&self, paint: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        // SAFETY: Every BeginDraw is closed, even when an individual drawing operation fails.
        unsafe {
            self.canvas.dc.BeginDraw();
            self.canvas.dc.Clear(Some(&rgba(0, 0.)));
            let result = paint(&self.canvas);
            self.canvas.dc.EndDraw(None, None)?;
            result?;
            if let Some(live) = &self.live {
                live.chain.Present(1, DXGI_PRESENT(0)).ok()?
            }
        }
        Ok(())
    }
    pub fn draw(&self, v: &UiViewModel) -> Result<()> {
        self.pass(|c| chrome::draw(c, v))
    }
    fn read(&self) -> Result<CapturedDesktop> {
        let mut image = CapturedDesktop::blank(self.viewport, vec![]);
        // SAFETY: CPU_READ is used only on a detached staging bitmap after EndDraw. Honor per-row padding.
        unsafe {
            let stage = self.canvas.dc.CreateBitmap(
                self.target.GetPixelSize(),
                None,
                0,
                &props(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW),
            )?;
            stage.CopyFromBitmap(None, &self.target, None)?;
            let map = stage.Map(D2D1_MAP_OPTIONS_READ)?;
            for (y, row) in image
                .pixels
                .chunks_exact_mut(image.width as usize * 4)
                .enumerate()
            {
                std::ptr::copy_nonoverlapping(
                    map.bits.add(y * map.pitch as usize),
                    row.as_mut_ptr(),
                    row.len(),
                );
            }
            stage.Unmap()?;
        }
        Ok(image)
    }
}
pub fn render_to_png(
    desktop: &CapturedDesktop,
    view_model: &UiViewModel,
    output_path: &Path,
) -> Result<()> {
    let renderer = Renderer::create(None, Some(desktop), desktop.bounds())?;
    renderer.draw(view_model)?;
    let mut image = renderer.read()?;
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2)
    }
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(output_path)?),
        image.width,
        image.height,
    );
    enc.set_depth(png::BitDepth::Eight);
    enc.set_color(png::ColorType::Rgba);
    let mut w = enc.write_header()?;
    w.write_image_data(&image.pixels)?;
    w.finish()?;
    Ok(())
}
pub fn export(desktop: &CapturedDesktop, v: &UiViewModel, area: Rect) -> Result<CapturedDesktop> {
    if v.annotations.is_empty() && v.draft.is_none() {
        return desktop.crop(area).context("Empty capture");
    }
    let renderer = Renderer::create(None, Some(desktop), area)?;
    renderer.pass(|c| {
        c.desktop();
        marks::paint(c, v, area)
    })?;
    renderer.read()
}
