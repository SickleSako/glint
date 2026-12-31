use crate::{Apartment, capture::Dib};
use anyhow::{Context, Result, ensure};
use glint_core::*;
use std::sync::mpsc;
use windows::{
    Graphics::Imaging::*, Media::Ocr::OcrEngine, Storage::Streams::DataWriter,
    Win32::Graphics::Gdi::*,
};
pub struct Request {
    pub id: u64,
    pub image: CapturedDesktop,
    pub redact: bool,
}
pub struct Response {
    pub id: u64,
    pub result: Result<OcrResult>,
    pub redact: bool,
}
pub fn worker(
    wake: impl Fn() + Send + 'static,
) -> (mpsc::Sender<Request>, mpsc::Receiver<Response>) {
    let (tx, rx) = mpsc::channel::<Request>();
    let (reply, out) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(job) = rx.recv() {
            let result = Apartment::mta()
                .map_err(anyhow::Error::from)
                .and_then(|_com| recognize(&job.image));
            if reply
                .send(Response {
                    id: job.id,
                    redact: job.redact,
                    result,
                })
                .is_err()
            {
                break;
            }
            wake();
        }
    });
    (tx, out)
}
pub fn recognize(image: &CapturedDesktop) -> Result<OcrResult> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let max = OcrEngine::MaxImageDimension()? as i32;
    ensure!(max > 0, "Invalid OCR engine limit");
    let mut result = OcrResult::default();
    let b = image.bounds();
    for y in (b.y..b.bottom()).step_by(max as usize) {
        for x in (b.x..b.right()).step_by(max as usize) {
            let tile;
            let data = if b.w <= max && b.h <= max {
                image
            } else {
                tile = image
                    .crop(Rect::new(x, y, max, max))
                    .context("Empty OCR tile")?;
                &tile
            };
            let writer = DataWriter::new()?;
            writer.WriteBytes(&data.pixels)?;
            let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
                &writer.DetachBuffer()?,
                BitmapPixelFormat::Bgra8,
                data.width as i32,
                data.height as i32,
                BitmapAlphaMode::Premultiplied,
            )?;
            let recognized = engine.RecognizeAsync(&bitmap)?.join()?;
            for line in recognized.Lines()? {
                if !result.full_text.is_empty() {
                    result.full_text.push('\n')
                }
                result.full_text.push_str(&line.Text()?.to_string());
                for w in line.Words()? {
                    let r = w.BoundingRect()?;
                    result.words.push(OcrWord {
                        text: w.Text()?.to_string(),
                        rect: Rect::new(
                            x + r.X.floor() as i32,
                            y + r.Y.floor() as i32,
                            r.Width.ceil() as i32,
                            r.Height.ceil() as i32,
                        ),
                    });
                }
            }
        }
    }
    Ok(result)
}
pub fn test_image() -> Result<CapturedDesktop> {
    let mut img = CapturedDesktop::blank(Rect::new(0, 0, 520, 112), vec![]);
    let mut dib = Dib::new(img.bounds())?;
    dib.pixels().fill(255);
    // SAFETY: The temporary font is restored and destroyed while the memory DC is still live.
    unsafe {
        let font = CreateFontW(
            -52,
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
            windows::core::w!("Segoe UI"),
        );
        let old = SelectObject(dib.dc, font.into());
        let text: Vec<_> = "Glint capture 2026".encode_utf16().collect();
        let ok = TextOutW(dib.dc, 20, 20, &text);
        SelectObject(dib.dc, old);
        let _ = DeleteObject(font.into());
        ok.ok()?;
    }
    img.pixels.copy_from_slice(dib.pixels());
    for p in img.pixels.as_chunks_mut::<4>().0 {
        p[3] = 255
    }
    Ok(img)
}
