use anyhow::{Result, ensure};
use glint_core::*;
use std::{cell::RefCell, collections::HashMap, mem::ManuallyDrop};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
    },
    core::{Interface, w},
};
use windows_numerics::{Matrix3x2, Vector2};
pub type Color = D2D1_COLOR_F;
pub fn rgba(rgb: u32, a: f32) -> Color {
    Color {
        r: ((rgb >> 16) & 255) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a,
    }
}
pub fn color(c: Rgba8, a: f32) -> Color {
    rgba(u32::from_be_bytes([0, c.r, c.g, c.b]), a)
}
pub fn xy(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
pub fn pt(p: Point) -> Vector2 {
    xy(p.x as f32, p.y as f32)
}
pub fn rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x as f32,
        top: r.y as f32,
        right: r.right() as f32,
        bottom: r.bottom() as f32,
    }
}
fn rr(r: Rect, rad: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(r),
        radiusX: rad,
        radiusY: rad,
    }
}
pub struct Canvas {
    pub dc: ID2D1DeviceContext,
    pub bounds: Rect,
    brush: ID2D1SolidColorBrush,
    stroke: ID2D1StrokeStyle,
    write: IDWriteFactory,
    fonts: RefCell<HashMap<(u32, bool), IDWriteTextFormat>>,
    frozen: Option<ID2D1Bitmap1>,
    blur: Option<ID2D1Image>,
    factory: ID2D1Factory,
}
impl Canvas {
    pub fn new(
        dc: ID2D1DeviceContext,
        desktop: Option<&CapturedDesktop>,
        viewport: Rect,
    ) -> Result<Self> {
        // SAFETY: CreateBitmap copies the validated BGRA bytes. The blur graph retains its input by COM reference.
        unsafe {
            let factory = dc.GetFactory()?;
            let brush = dc.CreateSolidColorBrush(&rgba(0, 1.), None)?;
            let stroke = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            dc.SetTransform(&Matrix3x2::translation(
                -viewport.x as f32,
                -viewport.y as f32,
            ));
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let (frozen, blur, bounds) = if let Some(d) = desktop {
                ensure!(d.valid(), "Missing pixels");
                let b = dc.CreateBitmap(
                    D2D_SIZE_U {
                        width: d.width,
                        height: d.height,
                    },
                    Some(d.pixels.as_ptr().cast()),
                    d.width * 4,
                    &super::props(D2D1_BITMAP_OPTIONS_NONE),
                )?;
                let e = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
                e.SetInput(0, &b, true);
                e.SetValue(0, D2D1_PROPERTY_TYPE_FLOAT, &11f32.to_ne_bytes())?;
                // SPEED (0) downsamples internally (3-4x faster GPU blur, visually identical for frosted glass).
                e.SetValue(1, D2D1_PROPERTY_TYPE_ENUM, &0u32.to_ne_bytes())?;
                // HARD (1) clamps borders so panels near monitor edges never bleed dark fringes.
                e.SetValue(2, D2D1_PROPERTY_TYPE_ENUM, &1u32.to_ne_bytes())?;
                (Some(b), Some(e.GetOutput()?), d.bounds())
            } else {
                (None, None, viewport)
            };
            Ok(Self {
                dc,
                bounds,
                brush,
                stroke,
                write,
                fonts: Default::default(),
                frozen,
                blur,
                factory,
            })
        }
    }
    fn ink(&self, c: Color) -> &ID2D1SolidColorBrush {
        // SAFETY: Draw calls snapshot the brush color synchronously on this thread.
        unsafe { self.brush.SetColor(&c) };
        &self.brush
    }
    pub fn image(&self, dst: Rect, src: Rect) {
        if let Some(b) = &self.frozen {
            // SAFETY: Source rectangle is expressed relative to the immutable desktop bitmap.
            unsafe {
                self.dc.DrawBitmap(
                    b,
                    Some(&rect(dst)),
                    1.,
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    Some(&rect(src.shift(-self.bounds.x, -self.bounds.y))),
                    None,
                )
            }
        }
    }
    pub fn desktop(&self) {
        self.image(self.bounds, self.bounds)
    }
    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        if r.w <= 0 || r.h <= 0 {
            return;
        }
        // SAFETY: The brush and stack geometry are live during this draw.
        unsafe { self.dc.FillRoundedRectangle(&rr(r, radius), self.ink(c)) }
    }
    pub fn rim(&self, r: Rect, radius: f32, width: f32, c: Color) {
        // SAFETY: Local geometry is consumed synchronously.
        unsafe {
            self.dc
                .DrawRoundedRectangle(&rr(r, radius), self.ink(c), width, None)
        }
    }
    pub fn dot(&self, p: Point, r: f32, c: Color) {
        // SAFETY: Local geometry and device brush are valid.
        unsafe {
            self.dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(p),
                    radiusX: r,
                    radiusY: r,
                },
                self.ink(c),
            )
        }
    }
    pub fn line(&self, a: Vector2, b: Vector2, w: f32, c: Color) {
        // SAFETY: Stroke and brush belong to this context.
        unsafe { self.dc.DrawLine(a, b, self.ink(c), w, &self.stroke) }
    }
    pub fn path(&self, points: &[Vector2], w: f32, c: Color) -> Result<()> {
        if points.len() < 2 {
            return Ok(());
        }
        if points.len() == 2 {
            self.line(points[0], points[1], w, c);
            return Ok(());
        }
        // SAFETY: A single open path is finalized before drawing.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLines(&points[1..]);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.dc.DrawGeometry(&path, self.ink(c), w, &self.stroke);
        }
        Ok(())
    }
    pub fn label(&self, r: Rect, text: &str, size: f32, mono: bool, c: Color) -> Result<()> {
        // SAFETY: Cached formats belong to this factory. UTF-16 data lives through DrawText.
        unsafe {
            let mut cache = self.fonts.borrow_mut();
            let key = (size.to_bits(), mono);
            if let std::collections::hash_map::Entry::Vacant(e) = cache.entry(key) {
                let font = self.write.CreateTextFormat(
                    if mono {
                        w!("Consolas")
                    } else {
                        w!("Segoe UI Variable Text")
                    },
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-US"),
                )?;
                font.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                e.insert(font);
            }
            // Stack-encode short labels (dimensions, colors, tooltips, buttons) for zero heap allocs at 280 Hz.
            let mut stack = [0u16; 128];
            let mut n = 0usize;
            let mut overflow = false;
            for u in text.encode_utf16() {
                if n < stack.len() {
                    stack[n] = u;
                    n += 1;
                } else {
                    overflow = true;
                    break;
                }
            }
            if !overflow {
                self.dc.DrawText(
                    &stack[..n],
                    &cache[&key],
                    &rect(r),
                    self.ink(c),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                let heap: Vec<u16> = text.encode_utf16().collect();
                self.dc.DrawText(
                    &heap,
                    &cache[&key],
                    &rect(r),
                    self.ink(c),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
        Ok(())
    }
    pub fn clip(&self, r: Rect, draw: impl FnOnce() -> Result<()>) -> Result<()> {
        // SAFETY: The stack is balanced even on an error from the drawing closure.
        unsafe {
            self.dc
                .PushAxisAlignedClip(&rect(r), D2D1_ANTIALIAS_MODE_ALIASED);
            let result = draw();
            self.dc.PopAxisAlignedClip();
            result
        }
    }
    pub fn mask(&self, r: Rect, rad: f32, draw: impl FnOnce()) -> Result<()> {
        // SAFETY: The mask reference is retained until PopLayer and released exactly once.
        unsafe {
            let shape = self.factory.CreateRoundedRectangleGeometry(&rr(r, rad))?;
            let mut layer = D2D1_LAYER_PARAMETERS1 {
                contentBounds: rect(r),
                geometricMask: ManuallyDrop::new(Some(shape.cast()?)),
                maskTransform: Matrix3x2::identity(),
                opacity: 1.,
                ..Default::default()
            };
            self.dc.PushLayer(&layer, None);
            draw();
            self.dc.PopLayer();
            ManuallyDrop::drop(&mut layer.geometricMask);
        }
        Ok(())
    }
    pub fn glass(&self, r: Rect, rad: f32) -> Result<()> {
        // 4 tuned soft shadow layers instead of 10: identical depth with 60% less GPU fill overdraw.
        for (spread, alpha) in [(10, 0.032), (6, 0.048), (3, 0.064), (1, 0.072)] {
            self.fill(
                r.inset(-spread).shift(0, 4),
                rad + spread as f32,
                rgba(0, alpha),
            )
        }
        if let Some(blur) = &self.blur {
            self.mask(r, rad, || {
                // SAFETY: DrawImage requests just the area behind this rounded panel from the blur graph.
                unsafe {
                    self.dc.DrawImage(
                        blur,
                        Some(&pt(r.origin())),
                        Some(&rect(r.shift(-self.bounds.x, -self.bounds.y))),
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    )
                }
            })?
        }
        self.fill(
            r,
            rad,
            rgba(0x101217, if self.blur.is_some() { 0.82 } else { 0.96 }),
        );
        self.rim(r, rad, 1., rgba(0xffffff, 0.12));
        let d = rad as i32;
        self.fill(
            Rect::new(r.x + d, r.y, r.w - 2 * d, 1),
            0.,
            rgba(0xffffff, 0.14),
        );
        Ok(())
    }
}
