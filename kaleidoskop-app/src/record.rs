//! Videoaufnahme (Linux): Jedes Bild wird vor dem Menü von der Grafikkarte zurückgelesen und
//! an ffmpeg weitergereicht; ffmpeg nimmt den Ton parallel aus PipeWire/PulseAudio auf.
//! Ist die App langsamer als 30 Bilder/s, werden Bilder wiederholt, damit Bild und Ton zusammenpassen.

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui_wgpu::wgpu;

use crate::settings::Source;

const FPS: f32 = 30.0;

struct Slot {
    buf: wgpu::Buffer,
    busy: bool,
    mapped: Arc<AtomicBool>,
    /// Lesen bei der Grafikkarte angefordert
    requested: bool,
    /// Wie oft dieses Bild in den Film geht (Wiederholung bei langsamer Darstellung)
    repeat: u32,
}

pub struct Recorder {
    width: u32,
    height: u32,
    row: u32,
    slots: Vec<Slot>,
    tx: Option<SyncSender<(Vec<u8>, u32)>>,
    started: Instant,
    secs: f32,
    frames_sent: u64,
    pub path: String,
    /// Wird gesetzt, sobald ffmpeg fertig geschrieben hat (Erfolg?)
    pub finished: Arc<Mutex<Option<bool>>>,
}

fn timestamp() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d_%H-%M-%S")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "aufnahme".into())
}

impl Recorder {
    /// Aufnahme starten. `format` ist das Bildformat der Zeichenfläche, `audio` die Tonquelle (None = ohne Ton).
    pub fn start(device: &wgpu::Device, width: u32, height: u32, format: wgpu::TextureFormat, secs: f32, audio: Option<Source>) -> Result<Recorder, String> {
        let pix = match format {
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => "bgra",
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => "rgba",
            f => return Err(format!("Bildformat {f:?} kann nicht aufgenommen werden")),
        };
        let dir = dirs::video_dir().or_else(dirs::home_dir).unwrap_or_else(|| ".".into());
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("Kaleidoskop-{}.mp4", timestamp())).to_string_lossy().to_string();
        let size = format!("{width}x{height}");
        let fps = format!("{FPS}");
        let mut args: Vec<String> = vec!["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", pix, "-s", &size, "-r", &fps, "-i", "pipe:0"]
            .into_iter()
            .map(String::from)
            .collect();
        if let Some(src) = audio {
            let dev = match src {
                Source::Playback => "@DEFAULT_MONITOR@",
                Source::Microphone => "@DEFAULT_SOURCE@",
            };
            // Tests: eigene Tonquelle, damit nichts aus den Lautsprechern kommt
            let test_dev = std::env::var("KAL_TEST_DEVICE").ok();
            let dev: &str = test_dev.as_deref().unwrap_or(dev);
            args.extend(["-f", "pulse", "-i", dev].map(String::from));
        }
        args.extend(
            [
                "-vf",
                "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "20",
            ]
            .map(String::from),
        );
        if audio.is_some() {
            args.extend(["-c:a", "aac", "-b:a", "192k", "-shortest"].map(String::from));
        }
        args.push(path.clone());
        let mut child: Child = Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("ffmpeg lässt sich nicht starten: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("ffmpeg ohne Eingabe")?;
        let (tx, rx): (SyncSender<(Vec<u8>, u32)>, Receiver<(Vec<u8>, u32)>) = sync_channel(6);
        let finished = Arc::new(Mutex::new(None));
        let fin = finished.clone();
        std::thread::spawn(move || {
            let mut ok = true;
            for (frame, n) in rx {
                for _ in 0..n {
                    if stdin.write_all(&frame).is_err() {
                        ok = false;
                        break;
                    }
                }
            }
            drop(stdin);
            let status = child.wait().map(|s| s.success()).unwrap_or(false);
            *fin.lock().unwrap() = Some(ok && status);
        });
        let row = (width * 4).div_ceil(256) * 256;
        let slots = (0..3)
            .map(|_| Slot {
                buf: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("aufnahme"),
                    size: (row * height) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                busy: false,
                mapped: Arc::new(AtomicBool::new(false)),
                requested: false,
                repeat: 0,
            })
            .collect();
        Ok(Recorder { width, height, row, slots, tx: Some(tx), started: Instant::now(), secs, frames_sent: 0, path, finished })
    }

    pub fn elapsed(&self) -> f32 {
        self.started.elapsed().as_secs_f32().min(self.secs)
    }

    pub fn recording(&self) -> bool {
        self.tx.is_some()
    }

    /// Vor dem Menü: das fertige Bild in einen freien Puffer kopieren, falls ein neues Filmbild fällig ist
    pub fn capture(&mut self, enc: &mut wgpu::CommandEncoder, tex: &wgpu::Texture) {
        if self.tx.is_none() {
            return;
        }
        let due = ((self.started.elapsed().as_secs_f32() * FPS) as u64 + 1).min((self.secs * FPS) as u64);
        let pending: u64 = self.slots.iter().filter(|s| s.busy).map(|s| s.repeat as u64).sum();
        let missing = due.saturating_sub(self.frames_sent + pending);
        if missing == 0 {
            return;
        }
        let Some(slot) = self.slots.iter_mut().find(|s| !s.busy) else { return };
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &slot.buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.row), rows_per_image: Some(self.height) },
            },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
        slot.busy = true;
        slot.repeat = missing as u32;
    }

    /// Nach dem Abschicken: Puffer zum Lesen anfordern, fertige Bilder an ffmpeg geben
    pub fn after_submit(&mut self, device: &wgpu::Device) {
        for slot in &mut self.slots {
            if slot.busy && !slot.requested {
                let flag = slot.mapped.clone();
                slot.buf.map_async(wgpu::MapMode::Read, .., move |r| flag.store(r.is_ok(), Ordering::Release));
                slot.requested = true;
            }
        }
        let _ = device.poll(wgpu::PollType::Poll);
        for slot in &mut self.slots {
            if slot.busy && slot.mapped.load(Ordering::Acquire) {
                let n = slot.repeat;
                let data = {
                    let view = slot.buf.get_mapped_range(..).expect("Aufnahmepuffer");
                    let mut px = Vec::with_capacity((self.width * self.height * 4) as usize);
                    for y in 0..self.height {
                        let o = (y * self.row) as usize;
                        px.extend_from_slice(&view[o..o + (self.width * 4) as usize]);
                    }
                    px
                };
                slot.buf.unmap();
                slot.mapped.store(false, Ordering::Release);
                slot.busy = false;
                slot.requested = false;
                slot.repeat = 0;
                if let Some(tx) = &self.tx {
                    let _ = tx.send((data, n));
                }
                self.frames_sent += n as u64;
            }
        }
        // Zeit um und alle Bilder unterwegs: Eingabe schließen, ffmpeg schreibt die Datei fertig
        if self.frames_sent >= (self.secs * FPS) as u64 && self.slots.iter().all(|s| !s.busy) {
            self.tx = None;
        }
    }
}
