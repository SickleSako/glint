//! Timestamp units throughout are 100 ns, shared with WASAPI's QPC positions.
use crate::{Apartment, capture::Session, wide};
use anyhow::{Context, Result, ensure};
use glint_core::{Config, Rect};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Media::{Audio::*, MediaFoundation::*},
        System::{Com::*, Performance::*},
    },
    core::PCWSTR,
};
const SECOND: i64 = 10_000_000;
const RATE: i64 = 48_000;
pub enum Command {
    Pause(bool),
    Audio(bool),
    Stop,
}
pub trait RecorderBackend {
    fn run(&self, area: Rect, path: &Path, cfg: &Config, rx: Receiver<Command>) -> Result<()>;
}
pub struct Recorder {
    tx: Sender<Command>,
    join: Option<thread::JoinHandle<Result<PathBuf>>>,
}
impl Recorder {
    pub fn start(
        area: Rect,
        path: PathBuf,
        cfg: Config,
        wake: impl FnOnce() + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let join = thread::spawn(move || {
            let result = MediaFoundation.run(area, &path, &cfg, rx).map(|_| path);
            wake();
            result
        });
        Self {
            tx,
            join: Some(join),
        }
    }
    pub fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }
    pub fn finish(mut self) -> Result<PathBuf> {
        self.send(Command::Stop);
        self.join
            .take()
            .unwrap()
            .join()
            .map_err(|_| anyhow::anyhow!("Recorder thread terminated"))?
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.send(Command::Stop);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}
pub struct MediaFoundation;
struct Runtime;
impl Runtime {
    fn startup() -> Result<Self> {
        // SAFETY: COM initialized by worker. MFShutdown follows writer destruction.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL)? };
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: Balances successful startup.
        unsafe {
            let _ = MFShutdown();
        }
    }
}
fn qpc() -> Result<i64> {
    // SAFETY: Both counters are valid output pointers. Widen the multiplication for long uptimes.
    unsafe {
        let (mut t, mut hz) = (0, 0);
        QueryPerformanceCounter(&mut t)?;
        QueryPerformanceFrequency(&mut hz)?;
        Ok((t as i128 * SECOND as i128 / hz as i128) as i64)
    }
}
fn video_type(w: u32, h: u32, fps: u32, encoded: bool) -> Result<IMFMediaType> {
    // SAFETY: Media Foundation copies all attribute values into this media type.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(
            &MF_MT_SUBTYPE,
            if encoded {
                &MFVideoFormat_H264
            } else {
                &MFVideoFormat_NV12
            },
        )?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | h as u64)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, ((fps as u64) << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        if encoded {
            t.SetUINT32(
                &MF_MT_AVG_BITRATE,
                ((w as u64 * h as u64 * fps as u64) / 8).clamp(1_000_000, 85_000_000) as u32,
            )?
        } else {
            t.SetUINT32(&MF_MT_DEFAULT_STRIDE, w)?
        }
        Ok(t)
    }
}
fn audio_type(encoded: bool) -> Result<IMFMediaType> {
    // SAFETY: Encoder and PCM source share the same rate and channel count.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(
            &MF_MT_SUBTYPE,
            if encoded {
                &MFAudioFormat_AAC
            } else {
                &MFAudioFormat_PCM
            },
        )?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            if encoded { 20000 } else { 192000 },
        )?;
        if encoded {
            t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?
        } else {
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?
        }
        Ok(t)
    }
}
struct Writer {
    sink: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    open: bool,
}
impl Writer {
    fn new(path: &Path, r: Rect, fps: u32, audio: bool) -> Result<Self> {
        let filename = wide(path);
        // SAFETY: The URL is terminated and lives through creation. MF owns all stream copies.
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 2)?;
            let attrs = attrs.context("MF attributes")?;
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let sink = MFCreateSinkWriterFromURL(PCWSTR(filename.as_ptr()), None, &attrs)?;
            let video = sink.AddStream(&video_type(r.w as u32, r.h as u32, fps, true)?)?;
            let audio = if audio {
                Some(sink.AddStream(&audio_type(true)?)?)
            } else {
                None
            };
            sink.SetInputMediaType(
                video,
                &video_type(r.w as u32, r.h as u32, fps, false)?,
                None,
            )?;
            if let Some(id) = audio {
                sink.SetInputMediaType(id, &audio_type(false)?, None)?
            }
            sink.BeginWriting()?;
            Ok(Self {
                sink,
                video,
                audio,
                open: true,
            })
        }
    }
    fn sample(&self, id: u32, data: &[u8], t: i64, duration: i64) -> Result<()> {
        // SAFETY: Allocate precisely the byte count written and unlock before passing the sample to MF.
        unsafe {
            let n = data.len().try_into()?;
            let buffer = MFCreateMemoryBuffer(n)?;
            let mut ptr = std::ptr::null_mut();
            buffer.Lock(&mut ptr, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(n)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&buffer)?;
            s.SetSampleTime(t)?;
            s.SetSampleDuration(duration)?;
            self.sink.WriteSample(id, &s)?;
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        // SAFETY: Exactly one Finalize after BeginWriting, even if a later sample failed.
        if std::mem::take(&mut self.open) {
            unsafe { self.sink.Finalize()? }
        }
        Ok(())
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

// Limited-range BT.709, 2x2 box-filtered chroma, top-down tightly packed NV12.
fn nv12(src: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let (luma, uv) = out.split_at_mut(w * h);
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let (mut red, mut green, mut blue) = (0, 0, 0);
            for i in [
                y * w + x,
                y * w + x + 1,
                (y + 1) * w + x,
                (y + 1) * w + x + 1,
            ] {
                let (b, g, r) = (
                    src[4 * i] as i32,
                    src[4 * i + 1] as i32,
                    src[4 * i + 2] as i32,
                );
                luma[i] = (16 + ((47 * r + 157 * g + 16 * b + 128) >> 8)) as u8;
                red += r;
                green += g;
                blue += b;
            }
            let i = y / 2 * w + x;
            uv[i] = (128 + ((-26 * red - 87 * green + 113 * blue + 512) >> 10)) as u8;
            uv[i + 1] = (128 + ((112 * red - 102 * green - 10 * blue + 512) >> 10)) as u8;
        }
    }
}
struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
}
impl Loopback {
    fn open() -> Result<Self> {
        // SAFETY: CoCreateInstance runs on the recorder MTA. The engine converts its mix to 48 kHz stereo PCM.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let endpoint = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: 1,
                nChannels: 2,
                nSamplesPerSec: 48000,
                nAvgBytesPerSec: 192000,
                nBlockAlign: 4,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                SECOND / 2,
                0,
                &format,
                None,
            )?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self { client, capture })
        }
    }
    fn drain(&self, mut consume: impl FnMut(i64, &[u8]) -> Result<()>) -> Result<()> {
        // SAFETY: Read at most frames * nBlockAlign bytes and release each packet before returning.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let mut ptr = std::ptr::null_mut();
                let (mut n, mut flags, mut ts) = (0, 0, 0);
                self.capture
                    .GetBuffer(&mut ptr, &mut n, &mut flags, None, Some(&mut ts))?;
                let result = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || ptr.is_null() {
                    Ok(())
                } else {
                    consume(ts as i64, std::slice::from_raw_parts(ptr, n as usize * 4))
                };
                self.capture.ReleaseBuffer(n)?;
                result?;
            }
        }
        Ok(())
    }
}
impl Drop for Loopback {
    fn drop(&mut self) {
        // SAFETY: The running client is stopped before COM teardown.
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
struct AudioClock {
    frames: i64,
    id: u32,
}
impl AudioClock {
    fn push(&mut self, w: &Writer, data: &[u8]) -> Result<()> {
        let start = self.frames * SECOND / RATE;
        self.frames += (data.len() / 4) as i64;
        w.sample(self.id, data, start, self.frames * SECOND / RATE - start)
    }
    fn silence_until(&mut self, w: &Writer, target: i64) -> Result<()> {
        while self.frames < target {
            let n = (target - self.frames).min(4800) as usize;
            self.push(w, &[0u8; 19200][..n * 4])?
        }
        Ok(())
    }
}
impl RecorderBackend for MediaFoundation {
    fn run(&self, area: Rect, path: &Path, cfg: &Config, rx: Receiver<Command>) -> Result<()> {
        let _com = Apartment::mta()?;
        let _runtime = Runtime::startup()?;
        let area = area.mod2().context("Select at least two pixels per axis")?;
        let mut cap = Session::new(area, cfg);
        let mut audible = cfg.recording_audio_loopback;
        let mut input = if audible { Loopback::open().ok() } else { None };
        let fps = cfg.recording_fps.clamp(1, 240);
        // The MP4 stream set is fixed at BeginWriting. When initially muted, reserve
        // a silent track for a later unmute without opening the endpoint yet.
        let reserve_audio = !audible || input.is_some();
        let mut writer = Writer::new(path, area, fps, reserve_audio).or_else(|e| {
            if reserve_audio {
                input = None;
                Writer::new(path, area, fps, false)
            } else {
                Err(e)
            }
        })?;
        let mut audio = writer.audio.map(|id| AudioClock { frames: 0, id });
        let mut buf = vec![0; area.w as usize * area.h as usize * 3 / 2];
        let mut origin = qpc()?;
        let mut paused = None;
        let step = SECOND / fps as i64;
        let mut next = 0;
        loop {
            let now = qpc()?;
            let elapsed = now - origin;
            if paused.is_none() && elapsed >= next {
                let img = cap.video_frame()?;
                nv12(&img.pixels, area.w as usize, area.h as usize, &mut buf);
                writer.sample(
                    writer.video,
                    &buf,
                    if next == 0 { 0 } else { elapsed },
                    step,
                )?;
                next = (elapsed / step + 1) * step;
            }
            if let Some(track) = audio.as_mut() {
                if let Some(source) = input.as_ref() {
                    let result = source.drain(|ts, data| {
                        if paused.is_some() || !audible {
                            return Ok(());
                        }
                        let at = (ts - origin) * RATE / SECOND;
                        if at > elapsed * RATE / SECOND + 4800 {
                            return Ok(());
                        }
                        if at > track.frames + 96 {
                            track.silence_until(&writer, at)?
                        }
                        let trim = if at + 96 < track.frames {
                            ((track.frames - at) as usize * 4).min(data.len())
                        } else {
                            0
                        };
                        if trim < data.len() {
                            track.push(&writer, &data[trim..])?
                        }
                        Ok(())
                    });
                    if result.is_err() {
                        input = None
                    }
                }
                if paused.is_none() {
                    track.silence_until(&writer, elapsed * RATE / SECOND - 2400)?
                }
            }
            let delay = if paused.is_some() {
                200_000
            } else {
                (next - (qpc()? - origin)).clamp(0, 200_000)
            };
            match rx.recv_timeout(Duration::from_nanos(delay as u64 * 100)) {
                Ok(Command::Pause(true)) => {
                    paused.get_or_insert(qpc()?);
                }
                Ok(Command::Pause(false)) => {
                    if let Some(start) = paused.take() {
                        origin += qpc()? - start
                    }
                }
                Ok(Command::Audio(on)) => {
                    audible = on;
                    if on && audio.is_some() && input.is_none() {
                        input = Loopback::open().ok()
                    }
                    if !on {
                        input = None
                    }
                }
                Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        if let Some(track) = audio.as_mut() {
            track.silence_until(&writer, next * RATE / SECOND)?
        }
        writer.finish()
    }
}
pub fn loopback_available() -> bool {
    Loopback::open().is_ok()
}
pub fn diagnostic(path: &Path) -> Result<()> {
    let _runtime = Runtime::startup()?;
    let r = Rect::new(0, 0, 640, 360);
    let mut w = Writer::new(path, r, 30, true)?;
    let mut frame = vec![128; 640 * 360 * 3 / 2];
    let mut bgra = vec![0; 640 * 360 * 4];
    for i in 0..15 {
        for p in bgra.as_chunks_mut::<4>().0 {
            *p = [60 + i * 7, 120, 200 - i * 6, 255]
        }
        nv12(&bgra, 640, 360, &mut frame);
        w.sample(w.video, &frame, i as i64 * SECOND / 30, SECOND / 30)?;
        w.sample(
            w.audio.unwrap(),
            &[0; 6400],
            i as i64 * SECOND / 30,
            SECOND / 30,
        )?;
    }
    w.finish()?;
    drop(w);
    let bytes = std::fs::read(path)?;
    ensure!(
        [b"moov", b"mdat", b"avc1", b"mp4a"]
            .iter()
            .all(|id| bytes.windows(4).any(|p| p == *id)),
        "Invalid finalized MP4"
    );
    Ok(())
}
pub fn export_gif(input: &Path, output: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let status = std::process::Command::new("ffmpeg")
        .creation_flags(0x08000000)
        .args(["-n", "-i"])
        .arg(input)
        .args([
            "-vf",
            "fps=15,split[a][b];[a]palettegen[p];[b][p]paletteuse",
        ])
        .arg(output)
        .status()?;
    ensure!(status.success(), "FFmpeg conversion failed");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nv12_studio_range_and_bgra_order() {
        let mut result = [0; 6];
        for (color, y, u, v) in [
            ([0, 0, 0, 255], 16, 128, 128),
            ([255, 255, 255, 255], 235, 128, 128),
            ([0, 0, 255, 0], 63, 102, 240),
        ] {
            nv12(&color.repeat(4), 2, 2, &mut result);
            assert_eq!(result, [y, y, y, y, u, v]);
        }
    }

    #[test]
    fn chroma_averages_four_luma_samples() {
        let mut result = [0; 6];
        let src = [0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 0, 0, 0, 255];
        nv12(&src, 2, 2, &mut result);
        assert_eq!(&result[4..], &[128, 128]);
        assert_eq!(result[3], 16);
    }
}
