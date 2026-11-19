//! Musik hören wie cava: Den Ton, der gerade aus den Lautsprechern kommt („Monitor“ von
//! PipeWire/PulseAudio), per `parec` mitlesen, in Bässe, Mitten und Höhen zerlegen und
//! Bass-Schläge erkennen. Die Pegel passen sich wie bei cava automatisch an die Lautstärke an.
//! Auf Android hört die App über AAudio das Mikrofon (die Wiedergabe anderer Apps ist dort gesperrt).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub use crate::settings::Source;

const RATE: f32 = 48_000.0;
const N: usize = 1024;
/// Anzahl der Spektrum-Bänder (logarithmisch verteilt, 30 Hz bis 16 kHz)
pub const SPEC: usize = 32;

/// Pegel 0..1 je Band; `beat` springt bei einem Bass-Schlag auf 1 und klingt dann ab
#[derive(Clone, Copy, Debug)]
pub struct Levels {
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    pub beat: f32,
    /// true, sobald überhaupt hörbarer Ton ankommt
    pub active: bool,
    /// Lautheit über mehrere Sekunden geglättet, relativ zur lautesten Stelle der letzten Zeit (0..1)
    pub loud: f32,
    /// Spektrum in 32 logarithmischen Bändern, je Band automatisch angeglichen (0..1)
    pub spectrum: [f32; SPEC],
    /// Pegel des linken und rechten Kanals (0..1); bei Mono gleich
    pub left: f32,
    pub right: f32,
    /// Geschätztes Tempo in Schlägen je Minute (0 = unbekannt)
    pub bpm: f32,
    /// In diesem Bild wurde ein neuer Bass-Schlag erkannt
    pub beat_event: bool,
    /// In diesem Bild beginnt ein Drop: nach einer leisen Passage wird es plötzlich laut
    pub drop: bool,
    /// Stärke des letzten Bass-Schlags (0 = gerade so erkannt, 1 = sehr kräftig)
    pub accent: f32,
    /// In diesem Bild setzt ein Hi-Hat oder eine Snare zwischen den Bass-Schlägen ein
    pub hat_event: bool,
}

impl Default for Levels {
    fn default() -> Self {
        Levels {
            bass: 0.0,
            mid: 0.0,
            high: 0.0,
            beat: 0.0,
            active: false,
            loud: 0.0,
            spectrum: [0.0; SPEC],
            left: 0.0,
            right: 0.0,
            bpm: 0.0,
            beat_event: false,
            drop: false,
            accent: 0.0,
            hat_event: false,
        }
    }
}

pub struct Audio {
    samples: Arc<Mutex<VecDeque<[f32; 2]>>>,
    peak: [f32; 3],
    smooth: [f32; 3],
    bass_avg: f32,
    since_beat: f32,
    accent: f32,
    hat_avg: f32,
    since_hat: f32,
    beat: f32,
    /// gleitendes Mittel der Lautstärke über etwa 20 Sekunden
    loud_peak: f32,
    /// Lautstärke der letzten Sekunde
    loud: f32,
    /// Ab dieser Lautstärke (RMS) zählt Ton als Musik; beim Mikrofon höher, damit Raumrauschen nicht reicht
    gate: f32,
    /// Laufende Aufnahme; wird beim Wechsel der Quelle oder beim Beenden gestoppt
    capture: Option<Capture>,
    spec_peak: [f32; SPEC],
    spec_smooth: [f32; SPEC],
    lr_peak: f32,
    lr_smooth: [f32; 2],
    /// Abstände der letzten Bass-Schläge, für die Tempo-Schätzung
    intervals: VecDeque<f32>,
    /// Laufzeit und Lautheitsverlauf der letzten Sekunden, für die Drop-Erkennung
    clock: f32,
    loud_hist: VecDeque<(f32, f32)>,
    last_drop: f32,
    /// Schnell nachgeführte Lautstärke für die Drop-Erkennung
    loud_fast: f32,
    /// Musik erkannt, mit Schaltverzögerung: nach 0,15 Sekunden knapp über der Rauschschwelle an,
    /// erst nach 2 Sekunden darunter aus (sonst sprang es bei leisem Ton ständig hin und her)
    on: bool,
    above: f32,
    below: f32,
    /// Präsenz 0..1: wie weit der Ton über der Rauschschwelle liegt (voll ab etwa 12 dB darüber), weich nachgeführt.
    /// Alle Ausschläge, Schläge und Blitze werden damit gewichtet: leiser Ton ergibt sanfte Effekte.
    presence: f32,
    pub levels: Levels,
}

/// Die eigentliche Tonquelle: unter Linux ein `parec`-Prozess, auf Android ein AAudio-Strom
enum Capture {
    #[cfg(not(target_os = "android"))]
    Parec(std::process::Child),
    #[cfg(target_os = "android")]
    Stream(cpal::Stream),
}

impl Drop for Audio {
    fn drop(&mut self) {
        match self.capture.take() {
            #[cfg(not(target_os = "android"))]
            Some(Capture::Parec(mut c)) => {
                let _ = c.kill();
                let _ = c.wait();
            }
            #[cfg(target_os = "android")]
            Some(Capture::Stream(s)) => drop(s),
            None => {}
        }
    }
}

/// Neue Abtastwerte anhängen und nur die letzten paar Blöcke behalten
fn push_samples(q: &Mutex<VecDeque<[f32; 2]>>, it: impl Iterator<Item = [f32; 2]>) {
    let mut q = q.lock().unwrap();
    q.extend(it);
    while q.len() > N * 4 {
        q.pop_front();
    }
}

/// Schnelle Fourier-Transformation (Radix 2, an Ort und Stelle)
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// Energie je Band (Bass, Mitten, Höhen) und das Spektrum in 32 Bändern aus den letzten N Abtastwerten
pub fn bands(buf: &[f32]) -> ([f32; 3], [f32; SPEC]) {
    let mut re: Vec<f32> = buf
        .iter()
        .enumerate()
        .map(|(i, v)| v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (N - 1) as f32).cos()))
        .collect();
    let mut im = vec![0.0; N];
    fft(&mut re, &mut im);
    let hz = RATE / N as f32;
    let band = |lo: f32, hi: f32| {
        let (a, b) = ((lo / hz) as usize, ((hi / hz) as usize).min(N / 2));
        let s: f32 = (a.max(1)..b).map(|k| re[k] * re[k] + im[k] * im[k]).sum();
        (s / (b - a.max(1)).max(1) as f32).sqrt()
    };
    let mut spec = [0.0f32; SPEC];
    let (lo, hi) = (30.0f32, 16_000.0f32);
    for (k, v) in spec.iter_mut().enumerate() {
        let f0 = lo * (hi / lo).powf(k as f32 / SPEC as f32);
        let f1 = lo * (hi / lo).powf((k + 1) as f32 / SPEC as f32);
        // jedes Band bekommt mindestens eine FFT-Stufe, auch ganz unten im Bass
        let a = ((f0 / hz) as usize).max(1);
        let b = ((f1 / hz) as usize).max(a + 1).min(N / 2);
        let s: f32 = (a..b).map(|i| re[i] * re[i] + im[i] * im[i]).sum();
        *v = (s / (b - a) as f32).sqrt();
    }
    ([band(35.0, 160.0), band(160.0, 2000.0), band(2000.0, 11000.0)], spec)
}

impl Audio {
    /// Ohne Tonquelle, für Tests und Aufnahmen mit erzeugtem Signal
    pub fn offline() -> Audio {
        Audio {
            samples: Arc::new(Mutex::new(VecDeque::new())),
            peak: [1e-3; 3],
            smooth: [0.0; 3],
            bass_avg: 0.0,
            since_beat: 1.0,
            accent: 0.0,
            hat_avg: 0.0,
            since_hat: 1.0,
            beat: 0.0,
            loud_peak: 1e-3,
            loud: 0.0,
            gate: 1e-7,
            capture: None,
            spec_peak: [1e-4; SPEC],
            spec_smooth: [0.0; SPEC],
            lr_peak: 1e-4,
            lr_smooth: [0.0; 2],
            intervals: VecDeque::new(),
            clock: 0.0,
            loud_hist: VecDeque::new(),
            last_drop: -100.0,
            loud_fast: 0.0,
            on: false,
            above: 0.0,
            below: 0.0,
            presence: 0.0,
            levels: Levels::default(),
        }
    }

    fn with_capture(samples: Arc<Mutex<VecDeque<[f32; 2]>>>, microphone: bool, capture: Capture) -> Audio {
        let mut a = Audio::offline();
        a.samples = samples;
        // Mikrofon: etwa -54 dBFS als Rauschschwelle (Raum, Lüfter, Brummen zählen nicht)
        a.gate = if microphone { 0.002 * 0.002 } else { 1e-7 };
        a.capture = Some(capture);
        a
    }

    /// Android: Mikrofon über AAudio. Gibt None zurück, solange die Erlaubnis fehlt.
    #[cfg(target_os = "android")]
    pub fn start(_source: Source) -> Option<Audio> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        if !crate::android::ensure_record_permission() {
            return None;
        }
        let device = cpal::default_host().default_input_device()?;
        let config = cpal::StreamConfig { channels: 1, sample_rate: 48_000, buffer_size: cpal::BufferSize::Default };
        let samples = Arc::new(Mutex::new(VecDeque::with_capacity(N * 4)));
        let shared = samples.clone();
        let stream = device
            .build_input_stream::<f32, _, _>(
                config,
                move |data: &[f32], _| push_samples(&shared, data.iter().map(|v| [*v, *v])),
                |e| log::warn!("Mikrofon: {e}"),
                None,
            )
            .map_err(|e| log::warn!("Mikrofon lässt sich nicht öffnen: {e}"))
            .ok()?;
        stream.play().ok()?;
        log::info!("Mikrofon offen");
        Some(Audio::with_capture(samples, true, Capture::Stream(stream)))
    }

    /// Mitlesen starten; gibt None zurück, wenn kein Ton abgegriffen werden kann
    #[cfg(not(target_os = "android"))]
    pub fn start(source: Source) -> Option<Audio> {
        use std::io::Read;
        use std::process::{Command, Stdio};
        let device = match source {
            Source::Playback => "@DEFAULT_MONITOR@",
            Source::Microphone => "@DEFAULT_SOURCE@",
        };
        // Tests: eigene Tonquelle, damit nichts aus den Lautsprechern kommt
        let test_dev = std::env::var("KAL_TEST_DEVICE").ok();
        let device: &str = test_dev.as_deref().unwrap_or(device);
        let mut child = Command::new("parec")
            .args(["-d", device, "--format=float32le", "--rate=48000", "--channels=2", "--latency-msec=15"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut out = child.stdout.take()?;
        let samples = Arc::new(Mutex::new(VecDeque::with_capacity(N * 4)));
        let shared = samples.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                let Ok(n) = out.read(&mut buf) else { break };
                if n == 0 {
                    break;
                }
                push_samples(
                    &shared,
                    buf[..n - n % 8].chunks_exact(8).map(|c| {
                        [f32::from_le_bytes([c[0], c[1], c[2], c[3]]), f32::from_le_bytes([c[4], c[5], c[6], c[7]])]
                    }),
                );
            }
        });
        Some(Audio::with_capture(samples, source == Source::Microphone, Capture::Parec(child)))
    }

    /// Pegel für das nächste Bild berechnen (`sens` = Empfindlichkeit)
    pub fn update(&mut self, dt: f32, sens: f32) -> Levels {
        let pairs: Vec<[f32; 2]> = {
            let q = self.samples.lock().unwrap();
            if q.len() < N {
                return self.levels;
            }
            q.iter().skip(q.len() - N).copied().collect()
        };
        let left: Vec<f32> = pairs.iter().map(|p| p[0]).collect();
        let right: Vec<f32> = pairs.iter().map(|p| p[1]).collect();
        let mono: Vec<f32> = pairs.iter().map(|p| 0.5 * (p[0] + p[1])).collect();
        self.feed_lr(&mono, &left, &right, dt, sens)
    }

    /// Analyse eines Mono-Blocks; für Tests mit erzeugten Signalen
    pub fn feed(&mut self, buf: &[f32], dt: f32, sens: f32) -> Levels {
        self.feed_lr(buf, buf, buf, dt, sens)
    }

    /// Analyse eines Blocks mit getrennten Kanälen
    pub fn feed_lr(&mut self, buf: &[f32], left: &[f32], right: &[f32], dt: f32, sens: f32) -> Levels {
        self.clock += dt;
        let (raw, spec_raw) = bands(buf);
        let loud = buf.iter().map(|v| v * v).sum::<f32>() / buf.len() as f32;
        // Ein-/Ausschalten mit Abstand und Verzögerung: an ab +2 dB über der Schwelle für 0,15 s,
        // aus erst nach 2 s unter −1 dB (der Abstand dazwischen verhindert das Flackern)
        if loud > self.gate * 1.6 {
            self.above += dt;
            self.below = 0.0;
        } else if loud < self.gate * 0.8 {
            self.below += dt;
            self.above = 0.0;
        }
        if !self.on && self.above > 0.15 {
            self.on = true;
        } else if self.on && self.below > 2.0 {
            self.on = false;
        }
        let active = self.on;
        let over_db = 10.0 * (loud / self.gate.max(1e-12)).max(1e-6).log10();
        let target = if active { (over_db / 12.0).clamp(0.0, 1.0) } else { 0.0 };
        let rate = if target > self.presence { 6.0 } else { 1.5 };
        self.presence += (target - self.presence) * (1.0 - (-dt * rate).exp());
        let pres = self.presence;
        let mut out = [0.0f32; 3];
        for i in 0..3 {
            // Automatische Anpassung wie bei cava: der Höchstwert sinkt langsam, Spitzen heben ihn sofort
            self.peak[i] = (self.peak[i] * (-dt * 0.25).exp()).max(raw[i]).max(1e-4);
            let v = (raw[i] / self.peak[i] * sens).clamp(0.0, 1.0);
            // schnell hoch, langsamer zurück
            let k = if v > self.smooth[i] { 1.0 - (-dt * 30.0).exp() } else { 1.0 - (-dt * 6.0).exp() };
            self.smooth[i] += (v - self.smooth[i]) * k;
            out[i] = self.smooth[i] * pres;
        }
        // Bass-Schlag: deutlich über dem gleitenden Mittel, mit kurzer Pause dazwischen
        self.since_beat += dt;
        let b = raw[0] / self.peak[0];
        let mut beat_event = false;
        // Schläge erst, wenn der Ton deutlich über dem Rauschen liegt
        if active && pres > 0.35 && b > self.bass_avg * 1.45 && b > 0.35 && self.since_beat > 0.18 {
            // Tempo: Abstände zwischen den Schlägen, auf 70–150 BPM gefaltet (halbe/doppelte Zeit)
            let mut iv = self.since_beat;
            if (0.2..2.0).contains(&iv) {
                while iv < 0.4 {
                    iv *= 2.0;
                }
                while iv > 0.86 {
                    iv /= 2.0;
                }
                self.intervals.push_back(iv);
                if self.intervals.len() > 8 {
                    self.intervals.pop_front();
                }
            }
            self.beat = 1.0;
            // Akzent: wie weit der Schlag über dem Mittel liegt und wie laut er absolut ist
            let r = b / self.bass_avg.max(1e-3);
            self.accent = (0.5 * b.min(1.0) + 0.5 * ((r - 1.45) / 2.5)).clamp(0.0, 1.0);
            self.since_beat = 0.0;
            beat_event = true;
        }
        // Lange kein Schlag mehr: Tempo vergessen
        if self.since_beat > 4.0 {
            self.intervals.clear();
        }
        let bpm = if self.intervals.len() >= 3 {
            let mut v: Vec<f32> = self.intervals.iter().copied().collect();
            v.sort_by(f32::total_cmp);
            60.0 / v[v.len() / 2]
        } else {
            0.0
        };
        // Spektrum: jedes Band mit eigener automatischer Anpassung, wie bei cava
        let mut spectrum = [0.0f32; SPEC];
        for k in 0..SPEC {
            self.spec_peak[k] = (self.spec_peak[k] * (-dt * 0.3).exp()).max(spec_raw[k]).max(1e-5);
            let v = (spec_raw[k] / self.spec_peak[k] * sens).clamp(0.0, 1.0);
            let kk = if v > self.spec_smooth[k] { 1.0 - (-dt * 35.0).exp() } else { 1.0 - (-dt * 7.0).exp() };
            self.spec_smooth[k] += (v - self.spec_smooth[k]) * kk;
            spectrum[k] = self.spec_smooth[k] * pres;
        }
        // Stereo: Pegel je Kanal, gemeinsam angeglichen, damit die Balance erhalten bleibt
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
        let lr = [rms(left), rms(right)];
        self.lr_peak = (self.lr_peak * (-dt * 0.3).exp()).max(lr[0]).max(lr[1]).max(1e-5);
        for i in 0..2 {
            let v = (lr[i] / self.lr_peak).clamp(0.0, 1.0);
            self.lr_smooth[i] += (v - self.lr_smooth[i]) * (1.0 - (-dt * 12.0).exp());
        }
        self.bass_avg += (b - self.bass_avg) * (1.0 - (-dt * 1.5).exp());
        // Hi-Hats und Snares zwischen den Schlägen: Einsätze in den Höhen
        self.since_hat += dt;
        let h = raw[2] / self.peak[2];
        let hat_event = active && pres > 0.35 && !beat_event && h > self.hat_avg * 1.6 && h > 0.3 && self.since_hat > 0.09 && self.since_beat > 0.06;
        if hat_event {
            self.since_hat = 0.0;
        }
        self.hat_avg += (h - self.hat_avg) * (1.0 - (-dt * 3.0).exp());
        self.beat *= (-dt * 7.0).exp();
        // Lautheit für die Farbthemen: die letzte Sekunde im Vergleich zum Mittel der letzten
        // etwa 20 Sekunden. Leise Passagen ergeben Werte unter 0,5, laute darüber; je Verdopplung
        // bzw. Halbierung der Lautstärke um ein Drittel der Skala.
        let rms = loud.sqrt();
        if active {
            if self.loud_peak <= 1e-3 {
                self.loud_peak = rms.max(1e-4);
                self.loud = rms;
            }
            self.loud += (rms - self.loud) * (1.0 - (-dt * 1.2).exp());
            self.loud_fast += (rms - self.loud_fast) * (1.0 - (-dt * 8.0).exp());
            self.loud_peak += (rms - self.loud_peak) * (1.0 - (-dt / 20.0).exp());
        }
        let rel = if active {
            (0.5 + 0.5 * (self.loud / self.loud_peak.max(1e-5)).max(1e-4).log2() / 1.5).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Drop: jetzt mindestens dreimal so laut (etwa +10 dB) wie am leisesten Punkt der letzten vier Sekunden
        if active {
            self.loud_hist.push_back((self.clock, self.loud));
        }
        while self.loud_hist.front().is_some_and(|(t, _)| self.clock - t > 4.0) {
            self.loud_hist.pop_front();
        }
        let quiet_before = self.loud_hist.iter().map(|(_, v)| *v).fold(f32::MAX, f32::min);
        let drop = active && pres > 0.6 && self.loud_fast > 3.0 * quiet_before && rel > 0.4 && self.clock - self.last_drop > 8.0;
        if drop {
            self.last_drop = self.clock;
        }
        self.levels = Levels {
            bass: out[0],
            mid: out[1],
            high: out[2],
            beat: self.beat * pres,
            active,
            loud: rel,
            spectrum,
            left: self.lr_smooth[0] * pres,
            right: self.lr_smooth[1] * pres,
            bpm,
            beat_event: active && beat_event,
            drop,
            accent: self.accent * pres,
            hat_event,
        };
        self.levels
    }
}

#[cfg(test)]
mod quiet_test {
    use super::*;

    /// Leiser Ton am Mikrofon, der knapp um die Rauschschwelle pendelt: Die Erkennung soll nicht ständig
    /// umspringen, und Schläge, Blitze und Balken sollen sanft bleiben
    fn run(level: f32) -> (usize, usize, f32, f32, f32) {
        let mut a = Audio::offline();
        a.gate = 0.002 * 0.002;
        let (sr, fps) = (48_000.0f32, 60.0f32);
        let (mut toggles, mut beats, mut max_beat, mut max_spec) = (0, 0, 0.0f32, 0.0f32);
        let mut detected = f32::NAN;
        let mut was = false;
        let mut seed = 1u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let mut t = 0.0f32;
        for _ in 0..(20.0 * fps) as usize {
            // Lautstärke schwankt langsam um ±4 dB
            let wobble = 10f32.powf(0.2 * (t * 1.3).sin() + 0.1 * (t * 3.7).sin());
            let buf: Vec<f32> = (0..1024)
                .map(|i| {
                    let tt = t + i as f32 / sr;
                    let beat = (tt * 2.133).fract() / 2.133;
                    let kick = (std::f32::consts::TAU * 55.0 * tt).sin() * (-beat * 14.0).exp();
                    (kick * 0.6 + rnd() * 0.5) * level * wobble
                })
                .collect();
            t += 1.0 / fps;
            let m = a.feed(&buf, 1.0 / fps, 1.0);
            if m.active && detected.is_nan() {
                detected = t;
            }
            if m.active != was {
                toggles += 1;
                was = m.active;
            }
            beats += m.beat_event as usize;
            max_beat = max_beat.max(m.beat);
            max_spec = max_spec.max(m.spectrum.iter().fold(0.0, |x: f32, v| x.max(*v)));
        }
        (toggles, beats, max_beat, max_spec, detected)
    }

    #[test]
    fn quiet_microphone_stays_calm() {
        for (name, level) in [("knapp an der Schwelle", 0.004), ("sehr leise", 0.01), ("leise", 0.02), ("mittel", 0.04), ("normal laut", 0.1)] {
            let (toggles, beats, max_beat, max_spec, detected) = run(level);
            eprintln!("{name}: erkannt nach {detected:.2} s, {toggles} × umgesprungen, {beats} Schläge, stärkster Schlag {max_beat:.2}, höchster Balken {max_spec:.2}");
            // knapp an der Schwelle: höchstens selten umschalten und nur sanfte Schläge
            if level < 0.005 {
                assert!(toggles <= 6 && max_beat < 0.5);
            }
            // normale Musik wird sofort erkannt
            if level >= 0.04 {
                assert!(detected < 0.3);
            }
        }
    }
}
