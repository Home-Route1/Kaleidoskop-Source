//! Verbindet Physik und Grafik: Zwischenbilder, Bewegungsunschärfe, Spiegel- und Lichtwerte.

use crate::audio::Levels;
use crate::contents::{lerp_tf, mirror_geom, unwrap, Contents};
use crate::pieces::Library;
use crate::render::{Globals, Instance, MirrorU, ToneU, CELL};
use crate::settings::Settings;
use crate::tunnel::{Tunnel, TunnelU};

/// Color-Boost gibt es nur am Desktop: Er ahmt dort den OLED-Modus des Handys nach, kräftiger,
/// weil ein LCD-Schwarz immer etwas leuchtet. Er nutzt den OLED-Schalter und dessen Regler.
fn boosting(s: &Settings) -> bool {
    s.oled_on && !cfg!(target_os = "android")
}

/// Schwarzer Hintergrund im OLED-Modus (und beim Color-Boost): das Licht hinter den Gläsern fällt weg.
/// Nur in der klassischen Ansicht: Der dunkle Tunnel ist schon schwarz, der helle hat farbiges Licht
/// (würde grell statt schwarz) und ist eine bewusste Wahl.
fn black_u(s: &Settings, light: [f32; 3]) -> [f32; 4] {
    let on = s.oled_on && !s.tunnel;
    [light[0], light[1], light[2], if on { 1.0 } else { 0.0 }]
}

/// Farbe des Lichts hinter der Mattscheibe: Tageslicht bis Glühlampe
fn light_col(s: &Settings) -> [f32; 3] {
    let day = [1.0, 0.985, 0.96];
    let bulb = [1.0, 0.8, 0.56];
    [0, 1, 2].map(|i| day[i] + (bulb[i] - day[i]) * s.warmth)
}

fn boost_u(s: &Settings) -> [f32; 4] {
    [if boosting(s) { 1.0 } else { 0.0 }, s.boost_contrast, s.boost_glow, 0.0]
}

/// Leuchten: Der Boost lässt helle Stellen stärker in die Umgebung strahlen
fn boost_glow(s: &Settings, glow: f32) -> f32 {
    if boosting(s) { (glow + 0.12 * s.boost_glow).min(0.6) } else { glow }
}

pub struct Sim {
    pub c: Contents,
    /// Blickneigung durch die Maus, -1..1 je Achse
    pub look: [f32; 2],
    pub tunnel: Tunnel,
    /// Schwerkraftrichtung aus dem Neigungssensor (Bildschirmkoordinaten, Länge 1 = aufrecht)
    pub tilt: Option<[f32; 2]>,
    /// Die Schwerkraft ist gerade durch Neigen verdreht
    tilted: bool,
    /// Aktuelle Musikpegel (leer, wenn keine Musik läuft oder die Reaktion aus ist)
    pub music: Levels,
    /// Klassisch: Musik-Puls 0..1 (Bässe und Schläge, weich angestiegen und abgeklungen) für Licht und Pumpen
    pulse: f32,
    last_beat: f32,
    /// Lage aller Teile im zuletzt gezeigten Bild (für die Bewegungsunschärfe)
    last_tf: Vec<[f32; 3]>,
    pub lower: Vec<Instance>,
    pub top: Vec<Instance>,
    pub glint: Vec<Instance>,
    frame_no: u32,
}

impl Sim {
    pub fn new(settings: &Settings, seed: u64, lib: Library) -> Sim {
        let mut c = Contents::new(settings, seed, lib);
        let tunnel = Tunnel::new(&c.lib, &mut c.rng);
        Sim {
            c,
            tunnel,
            tilt: None,
            tilted: false,
            music: Levels::default(),
            last_beat: 0.0,
            pulse: 0.0,
            look: [0.0; 2],
            last_tf: Vec::new(),
            lower: Vec::new(),
            top: Vec::new(),
            glint: Vec::new(),
            frame_no: 0,
        }
    }

    pub fn refill(&mut self, s: &Settings) {
        self.c.refill(s);
        self.tunnel.refill(&self.c.lib, s, &mut self.c.rng);
        self.last_tf.clear();
    }

    pub fn advance(&mut self, s: &Settings, dt: f32) {
        // Jeder neue Bass-Schlag gibt dem Rohr einen kleinen Dreh
        // (Bei „Drehung im Takt“ übernimmt die App die Drehung)
        if !s.beat_rot && self.music.beat > 0.95 && self.last_beat < 0.95 {
            let dir = if self.c.phys.omega >= 0.0 { 1.0 } else { -1.0 };
            self.c.phys.omega += dir * 0.35 * s.music_sens.min(2.0);
        }
        self.last_beat = self.music.beat;
        // Klassisch: Die Steine hüpfen auf jeden Bassschlag (kräftige Schläge höher), Stärke über „Steine tanzen“
        let m = self.music;
        if !s.tunnel && m.beat_event {
            let k = s.dance.clamp(0.0, 2.0) * s.music_sens.min(2.0) * (0.6 + 0.9 * m.accent);
            let side = self.c.rng.range(-0.25, 0.25);
            self.c.phys.jolt([side * k, 1.3 * k], &mut self.c.rng);
        }
        // Musik-Puls für Licht und Pumpen: steigt so weich an, wie die Lichtblitze eingestellt sind, klingt rasch ab
        let target = (0.45 * m.bass + 0.8 * m.beat).min(1.0);
        let attack = 1.0 - (-dt * 60.0 * 0.1f32.powf(s.flash_soft.clamp(0.0, 1.0))).exp();
        self.pulse = if target > self.pulse { self.pulse + (target - self.pulse) * attack } else { self.pulse + (target - self.pulse) * (1.0 - (-dt * 5.0).exp()) };
        let g = 9.0 * s.liveliness;
        if let Some(t) = self.tilt {
            // Neigen: die Teile fallen dorthin, wo beim Gerät „unten“ ist
            let k = s.tilt_strength.clamp(0.0, 1.0);
            self.c.phys.set_gravity([k * t[0] * g, (1.0 - k) * -g + k * t[1] * g]);
            self.tilted = true;
        } else if self.tilted {
            // Neigen ausgeschaltet: Schwerkraft wieder senkrecht nach unten
            self.c.phys.set_gravity([0.0, -g]);
            self.tilted = false;
        }
        self.c.advance(s, dt, &mut self.last_tf);
        if s.tunnel {
            self.tunnel.sync(&self.c.lib, s, &mut self.c.rng);
            self.tunnel.advance(s, dt, self.music);
        }
    }

    /// Schütteln wirkt in beiden Ansichten
    pub fn shake(&mut self) {
        self.c.phys.shake(&mut self.c.rng);
        self.tunnel.shake(&mut self.c.rng);
    }

    /// Ruck am Gerät: `v` = Schubgeschwindigkeit in Bildkoordinaten (Kammerradien je Sekunde)
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn jolt(&mut self, v: [f32; 2]) {
        self.c.phys.jolt(v, &mut self.c.rng);
        self.tunnel.jolt([v[0] * 0.5, v[1] * 0.5], &mut self.c.rng);
    }

    pub fn build_tunnel(&mut self, s: &Settings, width: u32, height: u32, manual_srgb: bool) -> (TunnelU, ToneU) {
        self.frame_no = self.frame_no.wrapping_add(1);
        let angle = self.c.angle();
        let tu = self.tunnel.build(s, self.c.time, angle, self.look, width, height, self.music);
        // Im dunklen Raum strahlen die Steine mit kräftigerem Glühen
        let glow = if s.tunnel_dark { (s.glow + 0.22).min(0.5) } else { s.glow };
        // Guckloch: im Tunnel als runde Maske in der Farbumwandlung
        let eye = if s.eyepiece { 0.47 * width.min(height) as f32 } else { 0.0 };
        let tone = ToneU {
            v: [2f32.powf(s.exposure), boost_glow(s, glow), (self.frame_no % 977) as f32, if manual_srgb { 1.0 } else { 0.0 }],
            eye: [eye, s.oled_black, s.oled_vivid, if s.oled_on { 1.0 } else { 0.0 }],
            boost: boost_u(s),
            black: black_u(s, light_col(s)),
        };
        (tu, tone)
    }

    pub fn build(&mut self, s: &Settings, width: u32, height: u32, manual_srgb: bool) -> (Globals, MirrorU, ToneU, [f32; 4]) {
        self.frame_no = self.frame_no.wrapping_add(1);
        let alpha = self.c.alpha();
        let cur: Vec<[f32; 3]> = self
            .c
            .phys
            .pieces
            .iter()
            .map(|p| lerp_tf(p.prev, p.cur, alpha))
            .collect();
        if self.last_tf.len() != cur.len() {
            self.last_tf = cur.clone();
        }
        let nsub = if s.motion_blur { 3 } else { 1 };
        self.lower.clear();
        self.top.clear();
        self.glint.clear();
        for k in 0..nsub {
            // Belichtungszeit: die zweite Hälfte des Bildintervalls
            let t = if nsub == 1 { 1.0 } else { 0.5 + 0.5 * (k + 1) as f32 / nsub as f32 };
            for (i, p) in self.c.phys.pieces.iter().enumerate() {
                let last = self.last_tf[i];
                let mut c = cur[i];
                c[2] = unwrap(last[2], c[2]);
                let tf = lerp_tf(last, c, t);
                let m = &p.mat;
                let inst = Instance {
                    pr: [tf[0], tf[1], tf[2], p.ext],
                    sig: [m.sigma[0], m.sigma[1], m.sigma[2], m.frost],
                    sig2: [m.sigma2[0], m.sigma2[1], m.sigma2[2], m.dichroic],
                    // Schichthöhe über der Mattscheibe: Lupen-Teile liegen oben auf
                    prm: [if p.top { 0.12 } else { 0.0 }, m.glint, p.ext, p.layer as f32],
                    prm2: [p.half_h, 0.0, 0.0, m.dispersion],
                };
                if p.top { self.top.push(inst) } else { self.lower.push(inst) }
                // Glanzlichter nur für Teile, die merklich glänzen, und nur einmal je Bild
                if k == nsub - 1 && m.glint >= 0.5 {
                    let mut g = inst;
                    g.prm[1] *= nsub as f32;
                    self.glint.push(g);
                }
            }
        }
        self.last_tf = cur;

        let angle = self.c.angle();
        let lc = light_col(s);
        let l = [-0.45f32, 0.6, 0.66];
        let ln = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        let h = [l[0] / ln, l[1] / ln, l[2] / ln + 1.0];
        let hn = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt();
        let globals = Globals {
            cell: [angle.cos(), angle.sin(), angle, self.c.time],
            light: [0.16, 0.24, s.hotspot, 0.34],
            light_col: [lc[0], lc[1], lc[2], 1.25],
            params: [1.0 / nsub as f32, 1.0, 2.5, 0.0],
            half: [h[0] / hn, h[1] / hn, h[2] / hn, 220.0],
        };

        let g = mirror_geom(s.mirror);
        let min_dim = width.min(height) as f32;
        // Pumpen: das Bild zoomt im Takt ganz leicht hinein (Stärke über „Steine tanzen“)
        let pump = 1.0 + 0.08 * s.dance.clamp(0.0, 2.0) * self.pulse;
        let scale = pump * if g.limit > 0.0 { (0.47 * min_dim / g.limit) * (s.size / 0.5) } else { s.size * min_dim / g.span };
        let texels_per_px = (CELL as f32 / 2.0) / scale;
        // Abtastungen je Bildpunkt: weit herausgezoomt fallen viele Glasteile in einen Bildpunkt. Statt sie nur
        // weichzuzeichnen (grauer Brei), wird mehrfach abgetastet, bis jede Abtastung höchstens ~8 Texel überdeckt:
        // 1 oder 4, am Handy 1 (mehr kostet zu viel: jede Abtastung verfolgt den Strahl durch die 3D-Kammer).
        let max_k: f32 = if cfg!(target_os = "android") { 1.0 } else { 2.0 };
        let base_k: f32 = if s.antialias { 2.0 } else { 1.0 };
        let k = (texels_per_px / 8.0).ceil().clamp(base_k, max_k.max(base_k));
        let samples = k * k;
        // Ein Hauch Weichheit wie beim Blick durch ein echtes Okular; je Abtastung entsprechend schärfer
        let lod = (texels_per_px / k).max(1.0).log2() + 0.25 - if s.antialias { 0.25 } else { 0.0 };
        let r = s.reflectance;
        let t = ((0.95 - r) / 0.13).clamp(0.0, 1.0);
        let mut mirror = MirrorU {
            lines: g.lines,
            res: [width as f32, height as f32, scale, g.n as f32],
            att: [r * (1.0 - 0.025 * t), r, r * (1.0 - 0.015 * t), g.limit],
            eye: [
                if s.eyepiece { 0.47 * min_dim } else { 0.0 },
                lod.max(0.0),
                (1.0 - r) * 0.6,
                samples,
            ],
            view: [0.0; 4],
            glint: [0.0; 4],
            lat: [0.0; 4],
            lat_inv: [0.0; 4],
        };
        // Blickpunkt: schwebt langsam auf einer Lissajous-Bahn, die Maus neigt ihn zusätzlich
        let t = self.c.time;
        let drift = if s.eye_drift { 0.3 * s.depth.min(1.5) } else { 0.0 };
        let eye = [
            drift * (0.21 * t).sin() + 0.5 * self.look[0],
            drift * 0.75 * (0.29 * t + 1.3).sin() + 0.5 * self.look[1],
        ];
        mirror.view = [eye[0], eye[1], 2.4, s.depth];
        mirror.glint = [2.2, 220.0, g.reduce_r, 0.0];
        mirror.lat = g.lattice;
        mirror.lat_inv = g.lattice_inv;
        let tone = ToneU {
            // Lichtpuls: mit Bässen und Schlägen heller, so stark wie die Lichtblitze eingestellt sind
            v: [
                2f32.powf(s.exposure) * (1.0 + 1.6 * s.flash_strength * self.pulse),
                boost_glow(s, s.glow) + 0.25 * s.flash_strength * self.pulse,
                (self.frame_no % 977) as f32,
                if manual_srgb { 1.0 } else { 0.0 },
            ],
            eye: [0.0, s.oled_black, s.oled_vivid, if s.oled_on { 1.0 } else { 0.0 }],
            boost: boost_u(s),
            black: black_u(s, lc),
        };
        (globals, mirror, tone, g.rect)
    }
}
