//! Equalizer-Anzeige in sechs Stilen: Cava, Hi-Fi LED, Hi-Fi blau (mit Punkteskala), Regenbogen, Spiegel
//! und zwei analoge VU-Meter mit Zeigern.
//! Gemeinsam für das Terminal und die Grafik-Apps: hier liegen Bewegung und Farben.

use crate::settings::EqStyle;

/// Ab dieser Höhe (Anteil der Anzeige) leuchten die Striche rot
pub const RED_FROM: f32 = 2.0 / 3.0;
/// Fugen und Konturen: fast schwarz, damit sich jeder Balken klar vom Kaleidoskop abhebt
pub const DARK: [f32; 3] = [0.012, 0.014, 0.018];

/// Leuchtring von VU Neon an der Stelle `t` (0..1): Türkis, Blau, Magenta, ab 0 dB Rot bis Weißglut
pub fn neon(t: f32) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 5] =
        [(0.0, [0.0, 0.95, 1.0]), (0.4, [0.25, 0.45, 1.0]), (0.7, [1.0, 0.2, 0.95]), (0.8, [1.0, 0.15, 0.25]), (1.0, [1.0, 0.85, 0.75])];
    let t = t.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if t <= b {
            let k = (t - a) / (b - a);
            return [0, 1, 2].map(|i| ca[i] + (cb[i] - ca[i]) * k);
        }
    }
    STOPS[4].1
}

/// Farbe `c` mit Anteil `k` über den Grund `base` gelegt (deckend gemalter Schein)
pub fn mix(base: [f32; 3], c: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| base[i] + (c[i] - base[i]) * k.clamp(0.0, 1.0))
}

/// Zeigerlage (0..1) in dB auf der VU-Skala, zwischen den Marken gemischt
pub fn vu_db(pos: f32) -> f32 {
    const DB: [f32; 9] = [-20.0, -10.0, -7.0, -5.0, -3.0, -1.0, 0.0, 1.0, 3.0];
    let pos = pos.clamp(0.0, 1.0);
    for k in 0..8 {
        let (a, b) = (VU_MARKS[k].0, VU_MARKS[k + 1].0);
        if pos <= b {
            return DB[k] + (DB[k + 1] - DB[k]) * (pos - a) / (b - a);
        }
    }
    3.0
}

/// Ausschlag der runden Neon-Instrumente zu beiden Seiten (je 120°)
pub const NEON_SWING: f32 = 2.094;
/// Länge des Lichtschweifs hinter dem Neon-Zeiger (Bilder)
pub const TRAIL: usize = 10;

/// Reiner Farbton (0..1 rund um den Farbkreis), volle Sättigung
fn hue(h: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    match h as u32 {
        0 => [1.0, x, 0.0],
        1 => [x, 1.0, 0.0],
        2 => [0.0, 1.0, x],
        3 => [0.0, x, 1.0],
        4 => [x, 0.0, 1.0],
        _ => [1.0, 0.0, x],
    }
}

/// Punkt der Skala (Stil „Hi-Fi blau“) in Höhe `t`: hellgrau, im oberen Drittel rot
pub fn dot_color(t: f32) -> [f32; 3] {
    if t >= RED_FROM - 0.01 { [1.0, 0.25, 0.2] } else { [0.78, 0.8, 0.82] }
}

/// Punkte der Skala je Balken
pub const DOTS: usize = 6;

/// VU-Skala: Lage der Marken auf dem Bogen (0 = linker Anschlag, 1 = rechter) und ihre Beschriftung in dB.
/// Ab 0 dB (Lage 0,8) ist der Bogen rot.
pub const VU_MARKS: [(f32, &str); 9] =
    [(0.0, "20"), (0.25, "10"), (0.38, "7"), (0.48, "5"), (0.6, "3"), (0.73, "1"), (0.8, "0"), (0.9, "+1"), (1.0, "+3")];
pub const VU_RED: f32 = 0.8;
/// Ausschlag des Zeigers zu beiden Seiten, in Bogenmaß (je 48°)
pub const VU_SWING: f32 = 0.84;

/// Balkenhöhen 0..1 mit weichem Steigen, Fallen mit Schwerkraft und kurz stehenbleibenden Spitzen;
/// dazu die beiden Zeiger der VU-Meter
pub struct Bars {
    pub h: Vec<f32>,
    pub peak: Vec<f32>,
    v: Vec<f32>,
    hold: Vec<f32>,
    /// Wie hoch die Balken in den letzten Sekunden gekommen sind (langsam abklingend): daran richtet sich die Skala
    reach: f32,
    /// Zeigerlage links/rechts (0..1, darf leicht überschwingen) und Zeigergeschwindigkeit
    pub needle: [f32; 2],
    needle_v: [f32; 2],
    /// Neon: frühere Zeigerlagen (neueste zuerst), stehenbleibende Spitze, Peak-Leuchte 0..1, Taktpuls 0..1
    pub trail: [[f32; TRAIL]; 2],
    pub vu_peak: [f32; 2],
    vu_hold: [f32; 2],
    pub flash: [f32; 2],
    pub pulse: f32,
}

impl Bars {
    pub fn new() -> Bars {
        Bars {
            h: Vec::new(),
            peak: Vec::new(),
            v: Vec::new(),
            hold: Vec::new(),
            reach: 0.3,
            needle: [0.0; 2],
            needle_v: [0.0; 2],
            trail: [[0.0; TRAIL]; 2],
            vu_peak: [0.0; 2],
            vu_hold: [0.0; 2],
            flash: [0.0; 2],
            pulse: 0.0,
        }
    }

    /// Skalenhöhe (Anteil der Anzeige): etwas über dem höchsten Ausschlag der letzten Sekunden.
    /// Die Skala schrumpft auf den Bereich, den die Balken wirklich erreichen, statt die Balken zu strecken.
    pub fn axis(&self) -> f32 {
        (self.reach * 1.1).clamp(0.2, 1.0)
    }

    /// Zeiger wie ein Drehspulinstrument: träge Feder mit etwas Überschwingen, Anschläge bei 0 und knapp über 1.
    /// Dazu für VU Neon: Lichtschweif, Spitze (hält kurz, sinkt dann), Peak-Leuchte über 0 dB, Taktpuls (`beat` 0..1)
    pub fn update_vu(&mut self, left: f32, right: f32, beat: f32, dt: f32) {
        for i in 0..2 {
            self.trail[i].rotate_right(1);
            self.trail[i][0] = self.needle[i];
        }
        self.pulse = self.pulse.max(beat) * (-dt * 4.0).exp();
        let k = (std::f32::consts::TAU * 2.0).powi(2);
        let c = 2.0 * 0.72 * k.sqrt();
        let n = (dt / 0.004).ceil().max(1.0);
        let h = dt / n;
        for (i, lv) in [left, right].into_iter().enumerate() {
            let target = (lv.clamp(0.0, 1.0).powf(0.8) * 1.02).min(1.04);
            for _ in 0..n as usize {
                self.needle_v[i] += (k * (target - self.needle[i]) - c * self.needle_v[i]) * h;
                self.needle[i] += self.needle_v[i] * h;
            }
            if self.needle[i] < 0.0 || self.needle[i] > 1.06 {
                self.needle[i] = self.needle[i].clamp(0.0, 1.06);
                self.needle_v[i] = 0.0;
            }
            let pos = self.needle[i].min(1.0);
            if pos >= self.vu_peak[i] {
                self.vu_peak[i] = pos;
                self.vu_hold[i] = 1.2;
            } else if self.vu_hold[i] > 0.0 {
                self.vu_hold[i] -= dt;
            } else {
                self.vu_peak[i] = (self.vu_peak[i] - 0.35 * dt).max(pos);
            }
            self.flash[i] = if pos >= VU_RED { 1.0 } else { self.flash[i] * (-dt * 3.0).exp() };
        }
    }

    /// Höhen nachführen; `n` Balken über das Spektrum verteilt (zwischen den Bändern weich gemischt)
    pub fn update(&mut self, spec: &[f32], n: usize, dt: f32, calm: bool) {
        if self.h.len() != n {
            // Zeiger behalten ihre Lage, nur die Balken beginnen neu
            self.h = vec![0.0; n];
            self.peak = vec![0.0; n];
            self.v = vec![0.0; n];
            self.hold = vec![0.0; n];
        }
        let last = spec.len().saturating_sub(1);
        let gravity = if calm { 1.6 } else { 3.2 };
        for i in 0..n {
            let f = if n > 1 { i as f32 / (n - 1) as f32 * last as f32 } else { 0.0 };
            let (a, t) = (f as usize, f.fract());
            let raw = spec[a] * (1.0 - t) + spec[(a + 1).min(last)] * t;
            let target = raw.clamp(0.0, 1.0).powf(0.85) * if calm { 0.8 } else { 0.95 };
            if target > self.h[i] {
                self.h[i] += (target - self.h[i]) * (1.0 - (-dt * if calm { 12.0 } else { 30.0 }).exp());
                self.v[i] = 0.0;
            } else {
                self.v[i] += gravity * dt;
                self.h[i] = (self.h[i] - self.v[i] * dt).max(target);
            }
            if self.h[i] >= self.peak[i] {
                self.peak[i] = self.h[i];
                self.hold[i] = 0.6;
            } else if self.hold[i] > 0.0 {
                self.hold[i] -= dt;
            } else {
                self.peak[i] = (self.peak[i] - 0.45 * dt).max(self.h[i]);
            }
        }
        let top = self.peak.iter().fold(0.0f32, |m, v| m.max(*v));
        self.reach = (self.reach * (-dt * 0.12).exp()).max(top);
    }
}

/// Farbe in Höhe `t` (0 unten, 1 oben) des Balkens `x` (0 = tiefste, 1 = höchste Frequenz), Bildschirmwerte 0..1.
/// LED: unten zwei Drittel grün, oben rot. VFD: eisblau wie die Leuchtanzeige der Hi-Fi-Geräte der 80er.
/// Cava: Verlauf Nachtblau, Violett, Pink, Orange. Regenbogen: Farbton nach Frequenz, nach oben heller.
/// Spiegel: `t` ist der Abstand zur Mittellinie; innen Türkis, außen Magenta.
pub fn color(style: EqStyle, x: f32, t: f32, peak: bool) -> [f32; 3] {
    let c = match style {
        EqStyle::Led if t >= RED_FROM => [1.0, 0.18, 0.14],
        EqStyle::Led => [0.27, 1.0, 0.30],
        EqStyle::Vfd => [0.62, 0.84, 1.0],
        EqStyle::Cava => {
            const STOPS: [[f32; 3]; 4] = [[0.22, 0.36, 1.0], [0.62, 0.30, 1.0], [1.0, 0.30, 0.68], [1.0, 0.70, 0.28]];
            let f = t.clamp(0.0, 1.0) * 3.0;
            let i = (f as usize).min(2);
            let k = f - i as f32;
            [0, 1, 2].map(|c| STOPS[i][c] + (STOPS[i + 1][c] - STOPS[i][c]) * k)
        }
        EqStyle::Rainbow => {
            let h = hue(x * 0.85);
            let k = 0.55 + 0.45 * t.clamp(0.0, 1.0);
            h.map(|v| v * k + (1.0 - k) * 0.15)
        }
        EqStyle::Vu | EqStyle::VuSmall => [0.05, 0.05, 0.05],
        EqStyle::VuNeon | EqStyle::VuNeonSmall => neon(t),
        EqStyle::Mirror => {
            let t = t.clamp(0.0, 1.0);
            [0.1 + 0.9 * t, 0.95 - 0.75 * t, 1.0]
        }
    };
    // Die stehengebliebene Spitze leuchtet etwas heller
    if peak { c.map(|v| v + (1.0 - v) * 0.45) } else { c }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Audio;

    /// Höhen der Balken bei einem synthetischen Stück (Bassdrum, Bass, Melodie, Hi-Hats), dessen Bänder mit
    /// `scale` leiser gemacht werden: Mittel, 90 %-Wert und Höchstwert über alle Balken und Bilder, dazu die Skalenhöhe
    fn heights(scale: f32) -> (f32, f32, f32, f32) {
        let mut a = Audio::offline();
        let mut bars = Bars::new();
        let (sr, fps) = (48_000.0f32, 60.0f32);
        let mut hs = Vec::new();
        let mut t = 0.0f32;
        for f in 0..(20.0 * fps) as usize {
            let n = 1024;
            let buf: Vec<f32> = (0..n)
                .map(|i| {
                    let tt = t + i as f32 / sr - n as f32 / sr;
                    let beat = (tt * 2.133).fract() / 2.133; // 128 BPM
                    let kick = (std::f32::consts::TAU * 55.0 * tt).sin() * (-beat * 14.0).exp() * 0.8;
                    let bass = (std::f32::consts::TAU * 110.0 * tt).sin() * 0.25;
                    let mel = (std::f32::consts::TAU * (440.0 + 110.0 * ((tt * 2.0) as i32 % 4) as f32) * tt).sin() * 0.15;
                    let hat = ((i as f32 * 12.9898 + tt * 78.233).sin() * 43758.5).fract() * 2.0 - 1.0;
                    let hat = hat * (-((tt * 4.266).fract() / 4.266) * 40.0).exp() * 0.12;
                    kick + bass + mel + hat
                })
                .collect();
            t += 1.0 / fps;
            let m = a.feed(&buf, 1.0 / fps, 1.0);
            let spec: Vec<f32> = m.spectrum.iter().map(|v| v * scale).collect();
            bars.update(&spec, 32, 1.0 / fps, false);
            if f as f32 > 4.0 * fps {
                hs.extend_from_slice(&bars.h);
            }
        }
        hs.sort_by(|a, b| a.total_cmp(b));
        (hs.iter().sum::<f32>() / hs.len() as f32, hs[hs.len() * 9 / 10], hs[hs.len() - 1], bars.axis())
    }

    /// Die Balken bleiben so hoch, wie die Musik es hergibt; die Skala schrumpft auf diesen Bereich:
    /// knapp über dem höchsten Ausschlag, nie darunter
    #[test]
    fn scale_follows_the_bars() {
        for scale in [1.0, 0.35] {
            let (mean, p90, max, axis) = heights(scale);
            eprintln!("Bänder ×{scale}: Balkenhöhe Mittel {mean:.2}, 90 % {p90:.2}, Höchstwert {max:.2} · Skala bis {axis:.2}");
            assert!(axis >= max * 0.95 && axis <= max * 1.25 + 0.05);
        }
    }
}
