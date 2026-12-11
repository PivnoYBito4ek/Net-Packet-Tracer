//! Реальное воспроизведение видео через Windows Media Foundation.
//! Декодер работает в фоновом потоке, egui получает готовые RGBA-кадры.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::{ColorImage, TextureHandle, TextureOptions};
#[cfg(windows)]
use windows::core::{Interface, HSTRING, PCWSTR};
#[cfg(windows)]
use windows::Win32::Media::MediaFoundation::*;
#[cfg(windows)]
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

pub struct MediaPlayer {
    rx: Receiver<Frame>,
    stop: Arc<AtomicBool>,
    err: Arc<Mutex<Option<String>>>,
    paused: Arc<AtomicBool>,
    frames: Arc<std::sync::atomic::AtomicUsize>,
    source: String,
    texture: Option<TextureHandle>,
}

impl MediaPlayer {
    pub fn start(source: &str) -> Self {
        let (tx, rx) = sync_channel(2);
        let stop = Arc::new(AtomicBool::new(false));
        let err = Arc::new(Mutex::new(None));
        let paused = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let frames2 = frames.clone();
        let stop2 = stop.clone();
        let err2 = err.clone();
        let paused2 = paused.clone();
        let src = source.to_string();
        std::thread::spawn(move || {
            if let Err(e) = decode_loop(&src, tx, stop2, paused2, frames2) {
                if let Ok(mut g) = err2.lock() {
                    *g = Some(e);
                }
            }
        });
        Self {
            rx,
            stop,
            err,
            paused,
            frames,
            source: source.to_string(),
            texture: None,
        }
    }

    /// Загружает последний кадр в текстуру egui. Возвращает true, если был кадр.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let mut got = false;
        loop {
            match self.rx.try_recv() {
                Ok(f) => {
                    let img = ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                    if let Some(tex) = &mut self.texture {
                        tex.set(img, TextureOptions::LINEAR);
                    } else {
                        self.texture =
                            Some(ctx.load_texture("iptv_live", img, TextureOptions::LINEAR));
                    }
                    got = true;
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        got
    }

    pub fn frames(&self) -> usize {
        self.frames.load(Ordering::Relaxed)
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn texture(&self) -> Option<&TextureHandle> {
        self.texture.as_ref()
    }

    pub fn error(&self) -> Option<String> {
        self.err.lock().ok().and_then(|g| g.clone())
    }
}

impl Drop for MediaPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}


pub fn demo_video() -> String {
    // 1) рядом с исполняемым файлом (поставка)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for p in [dir.join("demo.mp4"), dir.join("assets").join("demo.mp4")] {
                if p.exists() && std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0) > 1024 {
                    return p.to_string_lossy().to_string();
                }
            }
        }
    }
    // 2) из каталога проекта (разработка)
    let asset = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("demo.mp4");
    if asset.exists() {
        return asset.to_string_lossy().to_string();
    }
    // 3) распаковать во временный каталог
    let dir = std::env::temp_dir().join("nts_iptv");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("demo.mp4");
    let _ = std::fs::write(&path, include_bytes!("../../assets/demo.mp4"));
    path.to_string_lossy().to_string()
}

#[cfg(not(windows))]
fn decode_loop(
    _source: &str,
    _tx: std::sync::mpsc::SyncSender<Frame>,
    _stop: Arc<AtomicBool>,
    _paused: Arc<AtomicBool>,
    _frames: Arc<std::sync::atomic::AtomicUsize>,
) -> Result<(), String> {
    Err("Видео недоступно на этой платформе: декодер Media Foundation работает только в Windows".to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(windows)]
    #[test]
    fn demo_video_decodes() {
        let src = super::demo_video();
        eprintln!("SRC={src}");
        let mut p = super::MediaPlayer::start(&src);
        let ctx = egui::Context::default();
        for i in 0..120 {
            if p.poll(&ctx) {
                eprintln!("FRAME at {i}");
                return;
            }
            if let Some(e) = p.error() {
                panic!("decode error: {e}");
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("no frames, error={:?}", p.error());
    }

    #[test]
    fn demo_video_extracts() {
        let p = super::demo_video();
        assert!(std::path::Path::new(&p).exists(), "{p}");
        assert!(std::fs::metadata(&p).unwrap().len() > 1000);
    }
}

#[cfg(windows)]
fn decode_loop(
    source: &str,
    tx: std::sync::mpsc::SyncSender<Frame>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    frames: Arc<std::sync::atomic::AtomicUsize>,
) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("MFStartup: {e}"))?;

        let result = (|| -> Result<(), String> {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| format!("MFCreateAttributes: {e}"))?;
            let attrs = attrs.ok_or("нет IMFAttributes")?;
            attrs
                .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                .map_err(|e| format!("атрибуты SourceReader: {e}"))?;

            let url = HSTRING::from(source);
            let reader = MFCreateSourceReaderFromURL(PCWSTR::from_raw(url.as_ptr()), &attrs)
                .map_err(|e| format!("Источник не открывается: {e}"))?;

            let mt = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
            mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| format!("major type: {e}"))?;
            mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| format!("RGB32: {e}"))?;
            reader
                .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &mt)
                .map_err(|e| format!("перевод в RGB32: {e}"))?;

            let cur = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .map_err(|e| format!("GetCurrentMediaType: {e}"))?;
            let size = cur
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map_err(|e| format!("frame size: {e}"))?;
            let width = (size >> 32) as usize;
            let height = (size & 0xffff_ffff) as usize;
            if width == 0 || height == 0 {
                return Err("не удалось определить размер видео".to_string());
            }
            let stride = cur
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or((width * 4) as i32);
            let stride_abs = stride.unsigned_abs() as usize;
            if stride_abs < width * 4 {
                return Err("некорректный stride видео".to_string());
            }
            let bottom_up = stride < 0;

            let mut rgba = vec![0u8; width * height * 4];
            for _ in 0..20_000 {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if paused.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(40));
                    continue;
                }
                let mut actual = 0u32;
                let mut flags = 0u32;
                let mut ts = 0i64;
                let mut sample: Option<IMFSample> = None;
                if let Err(e) = reader.ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    Some(&mut actual),
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut sample),
                ) {
                    return Err(format!("ReadSample: {e}"));
                }
                if frames.load(Ordering::Relaxed) == 0 {
                }
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    break;
                }
                let Some(sample) = sample else { break };
                let buffer = sample
                    .ConvertToContiguousBuffer()
                    .map_err(|e| format!("ConvertToContiguousBuffer: {e}"))?;
                let mut ptr: *mut u8 = std::ptr::null_mut();
                let mut max_len = 0u32;
                let mut cur_len = 0u32;
                buffer
                    .Lock(&mut ptr, Some(&mut max_len), Some(&mut cur_len))
                    .map_err(|e| format!("Lock: {e}"))?;
                if !ptr.is_null() && cur_len as usize >= width * height * 4 {
                    for y in 0..height {
                        let sy = if bottom_up { height - 1 - y } else { y };
                        let row = std::slice::from_raw_parts(
                            ptr.add(sy * stride_abs),
                            width * 4,
                        );
                        let dst = &mut rgba[y * width * 4..(y + 1) * width * 4];
                        for x in 0..width {
                            dst[x * 4] = row[x * 4 + 2];
                            dst[x * 4 + 1] = row[x * 4 + 1];
                            dst[x * 4 + 2] = row[x * 4];
                            dst[x * 4 + 3] = 255;
                        }
                    }
                }
                let _ = buffer.Unlock();
                if cur_len > 0 {
                    // Уменьшаем кадр до безопасного размера текстуры egui.
                    let max_side = 1280.0f32;
                    let scale = (max_side / width.max(height) as f32).min(1.0);
                    let ow = ((width as f32 * scale) as usize).max(2);
                    let oh = ((height as f32 * scale) as usize).max(2);
                    let mut out = vec![0u8; ow * oh * 4];
                    let step_y = height as f32 / oh as f32;
                    let step_x = width as f32 / ow as f32;
                    for y in 0..oh {
                        let sy = ((y as f32 * step_y) as usize).min(height - 1);
                        let src_row = sy * width * 4;
                        let dst_row = y * ow * 4;
                        let mut sxf = 0.0f32;
                        for x in 0..ow {
                            let sx = (sxf as usize).min(width - 1);
                            let si = src_row + sx * 4;
                            let di = dst_row + x * 4;
                            out[di] = rgba[si];
                            out[di + 1] = rgba[si + 1];
                            out[di + 2] = rgba[si + 2];
                            out[di + 3] = rgba[si + 3];
                            sxf += step_x;
                        }
                    }
                    if tx.try_send(Frame { w: ow, h: oh, rgba: out }).is_ok() {
                        frames.fetch_add(1, Ordering::Relaxed);
                    }
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Ok(())
        })();

        let _ = MFShutdown();
        CoUninitialize();
        result
    }
}
