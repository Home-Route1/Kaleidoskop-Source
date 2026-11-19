//! Spiegeltunnel: Glasplättchen schweben in einem tiefen Spiegelrohr, die Kamera fliegt hindurch.
//!
//! Die Spiegel stehen parallel zur Flugrichtung. Ihre Spiegelungen vervielfältigen jedes Teil
//! zu einem Gitter von Kopien quer zur Flugrichtung; entlang der Flugrichtung wiederholt sich
//! der Raum periodisch. So entsteht ein endloser Raum voller Glas.
//! Farbiges Glas filtert das Licht nur (Multiplikation), darum müssen die Plättchen nicht sortiert werden.

use bytemuck::{Pod, Zeroable};

use crate::audio::Levels;
use crate::contents::mirror_geom;
use crate::pieces::{spawn_one, Kind, Library, Material, Rng};
use crate::settings::{Chamber, Mirror, Settings};

/// Länge eines Abschnitts des Raums; dahinter wiederholt er sich
const DEPTH: f32 = 18.0;
/// Wie weit Kopien quer zur Flugrichtung erzeugt werden (Kammerradien)
const REACH: f32 = 4.5;
/// Steine bei Füllmenge 1,0
const PIECES_FULL: f32 = 35.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Card {
    /// Mitte xyz, Abschwächung durch die Spiegelungen
    pub c: [f32; 4],
    /// halbe Breite als Vektor, Kartenebene
    pub u: [f32; 4],
    /// halbe Höhe als Vektor, Glanzstärke
    pub v: [f32; 4],
    /// Absorption rgb, halbe Höhe der Karte im Atlas
    pub sig: [f32; 4],
    /// Eigener Takt des Steins für sein inneres Lichtspiel: Phase, Tempo, frei, frei
    pub life: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Seam {
    /// Spiegelkante: x, y, Abschwächung, frei
    pub p: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct TunnelU {
    pub view_proj: [[f32; 4]; 4],
    /// Kamera xyz, Drehwinkel des Rohrs
    pub cam: [f32; 4],
    /// Rechts-Vektor, tan(halber Bildwinkel) · Seitenverhältnis
    pub right: [f32; 4],
    /// Oben-Vektor, tan(halber Bildwinkel)
    pub up: [f32; 4],
    /// Blickrichtung, Nebelweite
    pub fwd: [f32; 4],
    pub lines: [[f32; 4]; 4],
    /// Anzahl Spiegel, Reflexionsgrad, Lichtstärke, Glanzstärke
    pub misc: [f32; 4],
    /// Lichtfarbe rgb, Lichtkern
    pub light: [f32; 4],
    /// Dunkel (1) oder hell (0), Leuchtstärke der Steine, Farbsättigung, Zeit
    pub mode: [f32; 4],
    /// Musik: Bässe, Mitten, Höhen, Schlag (alle 0..1)
    pub music: [f32; 4],
    /// Schärfentiefe: Fokusabstand, Blendenstärke, frei, frei
    pub dof: [f32; 4],
    /// Lichtspuren: Länge, Stärke, Grundspur, frei
    pub trail: [f32; 4],
    /// Farbthema: Farbe für leise Passagen rgb, aktuelle Lautheit
    pub cool: [f32; 4],
    /// Farbthema: Farbe für laute Passagen rgb, Stärke
    pub hot: [f32; 4],
    /// Stereo und Drop: linker Pegel, rechter Pegel, Stereo-Stärke, Drop-Blitz
    pub music2: [f32; 4],
}

/// Farbton eines Glases (0 = Rot … 1 = Violett), für die Zuordnung der EQ-Bänder nach Farbe
fn glass_hue(sigma: [f32; 3]) -> f32 {
    let c = sigma.map(|s| (-s).exp());
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    if mx - mn < 1e-4 {
        return 0.5;
    }
    let h = if mx == c[0] {
        ((c[1] - c[2]) / (mx - mn)).rem_euclid(6.0)
    } else if mx == c[1] {
        (c[2] - c[0]) / (mx - mn) + 2.0
    } else {
        (c[0] - c[1]) / (mx - mn) + 4.0
    } / 6.0;
    // Magenta/Pink ans violette Ende legen, damit Rot klar der Bass bleibt
    (if h > 0.92 { h - 1.0 } else { h }).clamp(0.0, 0.83) / 0.83
}

struct Piece {
    pos: [f32; 3],
    u0: [f32; 3],
    v0: [f32; 3],
    axis: [f32; 3],
    /// Zweite Achse: der Stein kippt zusätzlich hin und her (Taumeln)
    wobble_axis: [f32; 3],
    spin: f32,
    phase: f32,
    life_phase: f32,
    life_speed: f32,
    ext: f32,
    half_h: f32,
    layer: u32,
    mat: Material,
    drift: [f32; 3],
    kind: Kind,
    /// Zusätzliche Geschwindigkeit nach dem Schütteln, klingt ab
    burst: [f32; 3],
    /// Ein- und Ausblenden: 0..1; Steine, die gehen sollen, schrumpfen und verschwinden
    fade: f32,
    leaving: bool,
}

/// Ein Spiegelbild der Grundfläche: q = m · p + t, nach `n` Spiegelungen
#[derive(Clone, Copy)]
struct Image {
    m: [f32; 4],
    t: [f32; 2],
    n: u32,
}

pub struct Tunnel {
    pieces: Vec<Piece>,
    images: Vec<Image>,
    seams: Vec<[f32; 3]>,
    poly: Vec<[f32; 2]>,
    lines: [[f32; 4]; 4],
    nlines: u32,
    mirror: Option<Mirror>,
    pub cam_z: f32,
    /// Drop-Blitz, klingt ab
    pub flash: f32,
    /// Ziel des Drop-Blitzes; der Blitz folgt ihm je nach Weichheit verzögert
    pub flash_target: f32,
    /// Schlag-Hüllkurve mit weichem Anstieg
    beat_env: f32,
    /// Sekunden seit dem letzten Bass-Schlag (für den Tanz der Steine)
    beat_age: f32,
    last_beat: f32,
    pub cards: Vec<Card>,
    pub seam_inst: Vec<Seam>,
}

fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt().max(1e-6);
    scale3(a, 1.0 / l)
}
/// Drehung um eine Achse (Rodrigues)
fn rotate(v: [f32; 3], axis: [f32; 3], ang: f32) -> [f32; 3] {
    let (s, c) = ang.sin_cos();
    let k = axis;
    add3(add3(scale3(v, c), scale3(cross(k, v), s)), scale3(k, dot3(k, v) * (1.0 - c)))
}
fn rand_dir(rng: &mut Rng) -> [f32; 3] {
    loop {
        let v = [rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)];
        let l = dot3(v, v);
        if l > 0.05 && l < 1.0 {
            return norm3(v);
        }
    }
}

impl Tunnel {
    pub fn new(lib: &Library, rng: &mut Rng) -> Tunnel {
        let mut t = Tunnel {
            pieces: Vec::new(),
            images: Vec::new(),
            seams: Vec::new(),
            poly: Vec::new(),
            lines: [[0.0; 4]; 4],
            nlines: 0,
            mirror: None,
            cam_z: 0.0,
            flash: 0.0,
            flash_target: 0.0,
            beat_env: 0.0,
            beat_age: 10.0,
            last_beat: 0.0,
            cards: Vec::new(),
            seam_inst: Vec::new(),
        };
        t.set_mirror(Mirror::Tri60);
        let s = Settings::default();
        while t.pieces.len() < Self::target_count(&s) {
            let Some(kind) = t.next_kind(lib, &s) else { break };
            t.spawn(lib, kind, rng, 1.0);
        }
        t
    }

    /// Anzahl Steine je Art, die gerade bleiben (für Tests)
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn counts(&self) -> (usize, usize) {
        (self.pieces.iter().filter(|p| !p.leaving).count(), self.pieces.len())
    }

    fn target_count(s: &Settings) -> usize {
        (PIECES_FULL * s.fill).round().clamp(4.0, 90.0) as usize
    }

    /// Die eingeschaltete Teileart, die im Tunnel gerade am seltensten ist
    fn next_kind(&self, lib: &Library, s: &Settings) -> Option<Kind> {
        Kind::ALL
            .iter()
            .copied()
            .filter(|k| s.kinds[k.index()] && lib.variants.iter().any(|v| v.kind == *k))
            .min_by_key(|k| self.pieces.iter().filter(|p| !p.leaving && p.kind == *k).count())
    }

    fn spawn(&mut self, lib: &Library, kind: Kind, rng: &mut Rng, fade: f32) {
        let Some(sp) = spawn_one(lib, kind, rng) else { return };
        let v = &lib.variants[sp.variant];
        let u0 = rand_dir(rng);
        let v0 = norm3(cross(rand_dir(rng), u0));
        let pos = self.random_point(rng);
        self.pieces.push(Piece {
            pos: [pos[0], pos[1], rng.range(0.0, DEPTH)],
            u0,
            v0,
            axis: rand_dir(rng),
            wobble_axis: rand_dir(rng),
            spin: rng.range(0.5, 1.3) * if rng.f() < 0.5 { -1.0 } else { 1.0 },
            phase: rng.range(0.0, std::f32::consts::TAU),
            life_phase: rng.range(0.0, std::f32::consts::TAU),
            life_speed: rng.range(0.7, 1.6),
            ext: sp.ext * 2.3,
            half_h: v.half_h,
            layer: v.layer,
            mat: sp.mat,
            drift: [rng.range(-0.04, 0.04), rng.range(-0.04, 0.04), rng.range(-0.08, 0.08)],
            kind,
            burst: [0.0; 3],
            fade,
            leaving: false,
        });
    }

    /// Anzahl und Arten der Steine an die Einstellungen angleichen; neue wachsen sanft heran,
    /// überzählige schrumpfen und verschwinden
    pub fn sync(&mut self, lib: &Library, s: &Settings, rng: &mut Rng) {
        for p in &mut self.pieces {
            if !s.kinds[p.kind.index()] {
                p.leaving = true;
            }
        }
        let target = Self::target_count(s);
        let staying = self.pieces.iter().filter(|p| !p.leaving).count();
        if staying > target {
            if let Some(p) = self.pieces.iter_mut().rev().find(|p| !p.leaving) {
                p.leaving = true;
            }
        } else if staying < target {
            if let Some(kind) = self.next_kind(lib, s) {
                self.spawn(lib, kind, rng, 0.0);
            }
        }
    }

    /// Alle Steine gegen neue austauschen (Überblendung)
    pub fn refill(&mut self, lib: &Library, s: &Settings, rng: &mut Rng) {
        for p in &mut self.pieces {
            p.leaving = true;
        }
        for _ in 0..Self::target_count(s) {
            let Some(kind) = self.next_kind(lib, s) else { break };
            self.spawn(lib, kind, rng, 0.0);
        }
    }

    /// Schütteln: die Steine stieben auseinander, wirbeln und finden langsam zurück
    pub fn shake(&mut self, rng: &mut Rng) {
        for p in &mut self.pieces {
            let r = (p.pos[0] * p.pos[0] + p.pos[1] * p.pos[1]).sqrt().max(0.05);
            p.burst = [p.pos[0] / r * rng.range(0.4, 1.2), p.pos[1] / r * rng.range(0.4, 1.2), rng.range(-2.5, 2.5)];
            p.phase += rng.range(-1.0, 1.0);
            p.spin *= rng.range(1.0, 2.0);
        }
    }

    /// Ruck am Gerät: die Steine bleiben träge zurück, also Schub gegen die Bewegung (`v` in der Bildebene)
    /// Kaum Tiefe, damit keine Steine vor die Kamera fliegen
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn jolt(&mut self, v: [f32; 2], rng: &mut Rng) {
        for p in &mut self.pieces {
            let k = rng.range(0.6, 1.3);
            p.burst = add3(p.burst, [v[0] * k + rng.range(-0.1, 0.1), v[1] * k + rng.range(-0.1, 0.1), rng.range(-0.15, 0.15)]);
            p.spin *= rng.range(1.0, 1.3);
        }
    }

    fn inside(&self, p: [f32; 2]) -> bool {
        self.lines[..self.nlines as usize].iter().all(|l| l[0] * p[0] + l[1] * p[1] - l[2] >= 0.0)
    }

    fn random_point(&self, rng: &mut Rng) -> [f32; 2] {
        for _ in 0..200 {
            let p = [rng.range(-1.2, 1.2), rng.range(-1.2, 1.2)];
            if self.inside(p) {
                return p;
            }
        }
        [0.0, 0.0]
    }

    /// Spiegelgitter aufbauen: alle Bilder der Grundfläche bis zur Reichweite, mit Anzahl Spiegelungen
    fn set_mirror(&mut self, mirror: Mirror) {
        // Zwei-Spiegel-Keile ergeben kein Raumgitter; dann das Dreieck verwenden
        let mirror = if matches!(mirror, Mirror::Tri60 | Mirror::Tri45 | Mirror::Tri30 | Mirror::Square) { mirror } else { Mirror::Tri60 };
        if self.mirror == Some(mirror) {
            return;
        }
        self.mirror = Some(mirror);
        let g = mirror_geom(mirror);
        // Grundfläche auf Kammerradius 1 strecken (mirror_geom liefert 0,86)
        let k = 1.0 / 0.86;
        self.nlines = g.n;
        self.lines = g.lines;
        for l in self.lines.iter_mut().take(g.n as usize) {
            l[2] *= k;
        }
        // Ecken der Grundfläche aus je zwei Spiegelgeraden
        let n = g.n as usize;
        self.poly.clear();
        for i in 0..n {
            let (a, b) = (self.lines[i], self.lines[(i + n - 1) % n]);
            let det = a[0] * b[1] - a[1] * b[0];
            if det.abs() > 1e-6 {
                self.poly.push([(a[2] * b[1] - a[1] * b[2]) / det, (a[0] * b[2] - a[2] * b[0]) / det]);
            }
        }
        // Breitensuche über Spiegelungen an den Kanten der jeweiligen Bildfläche
        let mut images = vec![Image { m: [1.0, 0.0, 0.0, 1.0], t: [0.0, 0.0], n: 0 }];
        let mut centers: Vec<[f32; 2]> = vec![[0.0, 0.0]];
        let mut head = 0;
        while head < images.len() && images.len() < 600 {
            let im = images[head];
            head += 1;
            for l in &self.lines[..n] {
                // Spiegelgerade im Bild: Normale und Abstand transformieren
                let nx = im.m[0] * l[0] + im.m[1] * l[1];
                let ny = im.m[2] * l[0] + im.m[3] * l[1];
                let d = l[2] + nx * im.t[0] + ny * im.t[1];
                let r = [1.0 - 2.0 * nx * nx, -2.0 * nx * ny, -2.0 * nx * ny, 1.0 - 2.0 * ny * ny];
                let m = [
                    r[0] * im.m[0] + r[1] * im.m[2],
                    r[0] * im.m[1] + r[1] * im.m[3],
                    r[2] * im.m[0] + r[3] * im.m[2],
                    r[2] * im.m[1] + r[3] * im.m[3],
                ];
                let t = [r[0] * im.t[0] + r[1] * im.t[1] + 2.0 * d * nx, r[2] * im.t[0] + r[3] * im.t[1] + 2.0 * d * ny];
                // Mittelpunkt der neuen Bildfläche, um doppelte zu erkennen
                let cx: f32 = self.poly.iter().map(|p| m[0] * p[0] + m[1] * p[1] + t[0]).sum::<f32>() / self.poly.len() as f32;
                let cy: f32 = self.poly.iter().map(|p| m[2] * p[0] + m[3] * p[1] + t[1]).sum::<f32>() / self.poly.len() as f32;
                if (cx * cx + cy * cy).sqrt() > REACH {
                    continue;
                }
                if centers.iter().any(|c| (c[0] - cx).abs() < 1e-3 && (c[1] - cy).abs() < 1e-3) {
                    continue;
                }
                centers.push([cx, cy]);
                images.push(Image { m, t, n: im.n + 1 });
            }
        }
        // Spiegelkanten: Bilder der Ecken, jede nur einmal
        let mut seams: Vec<[f32; 3]> = Vec::new();
        for im in &images {
            for p in &self.poly {
                let x = im.m[0] * p[0] + im.m[1] * p[1] + im.t[0];
                let y = im.m[2] * p[0] + im.m[3] * p[1] + im.t[1];
                if !seams.iter().any(|s| (s[0] - x).abs() < 1e-3 && (s[1] - y).abs() < 1e-3) {
                    seams.push([x, y, im.n as f32]);
                }
            }
        }
        self.images = images;
        self.seams = seams;
    }

    pub fn advance(&mut self, s: &Settings, dt: f32, music: Levels) {
        // Bässe treiben den Flug an, jeder Schlag ist ein kurzer Sprung nach vorn
        // Flug im Takt: alle n Schläge ein Abschnitt des Spiegelraums
        let speed = if s.tempo_flight && music.bpm > 0.0 { DEPTH / (s.tempo_beats.max(1) as f32 * 60.0 / music.bpm) } else { s.fly_speed };
        self.cam_z += speed * (1.0 + 1.6 * music.bass + 4.0 * music.beat) * dt;
        // Weiche Blitze: statt eines Sprungs steigt die Helligkeit an (Weichheit 0,5 ≈ 50 ms, 1 ≈ 170 ms)
        let attack = 1.0 - (-dt * 60.0 * 0.1f32.powf(s.flash_soft.clamp(0.0, 1.0))).exp();
        self.flash_target *= (-dt * 3.0).exp();
        self.flash += (self.flash_target - self.flash) * attack;
        if music.beat > self.beat_env {
            self.beat_env += (music.beat - self.beat_env) * attack;
        } else {
            self.beat_env = music.beat;
        }
        // Neuer Bass-Schlag: die Welle startet
        if music.beat > 0.95 && self.last_beat < 0.95 {
            self.beat_age = 0.0;
        }
        self.last_beat = music.beat;
        self.beat_age += dt;
        // Dreh-Kick: jeder Schlag gibt den Steinen einen Schwung in ihre Drehrichtung
        let kick = s.dance * 5.0 * (-self.beat_age * 5.0).exp();
        // In Öl gleiten die Steine langsam und weich; Lebhaftigkeit regelt das Tempo
        let lively = s.liveliness.max(0.1) * if s.chamber == Chamber::Oil { 0.35 } else { 1.0 };
        let burst_decay = (-dt * 1.2).exp();
        for p in &mut self.pieces {
            p.fade = if p.leaving { (p.fade - dt * 1.6).max(0.0) } else { (p.fade + dt * 1.2).min(1.0) };
            // nach dem Schütteln die Drehung langsam wieder beruhigen
            let base = p.spin.signum() * p.spin.abs().clamp(0.5, 1.3);
            p.spin += (base - p.spin) * (1.0 - (-dt * 0.5).exp());
            p.phase += p.spin.signum() * kick * dt;
            p.pos = add3(p.pos, scale3(add3(scale3(p.drift, lively), p.burst), dt));
            p.burst = scale3(p.burst, burst_decay);
            // an der Spiegelwand abprallen: zurück auf die Wand, Bewegung nach außen spiegeln
            // (früher kehrte nur die Drift um, und das in jedem Bild neu: Steine außerhalb blieben draußen hängen)
            for l in &self.lines[..self.nlines as usize] {
                let d = l[0] * p.pos[0] + l[1] * p.pos[1] - l[2];
                if d < 0.0 {
                    p.pos[0] -= l[0] * d;
                    p.pos[1] -= l[1] * d;
                    for v in [&mut p.drift, &mut p.burst] {
                        let out = l[0] * v[0] + l[1] * v[1];
                        if out < 0.0 {
                            v[0] -= 2.0 * l[0] * out;
                            v[1] -= 2.0 * l[1] * out;
                        }
                    }
                }
            }
            p.phase += p.spin * lively * dt;
        }
        self.pieces.retain(|p| !(p.leaving && p.fade <= 0.0));
    }

    /// Kamera und alle sichtbaren Kopien für ein Bild bestimmen
    #[allow(clippy::too_many_arguments)]
    pub fn build(&mut self, s: &Settings, time: f32, angle: f32, look: [f32; 2], width: u32, height: u32, music: Levels) -> TunnelU {
        self.set_mirror(s.mirror);
        let aspect = width as f32 / height.max(1) as f32;
        // Bildgröße wirkt im Tunnel als Zoom über den Bildwinkel
        let tan_h = (70f32.to_radians() * 0.5).tan() * (0.5 / s.size.max(0.05)).powf(0.7).clamp(0.3, 2.2);
        // Kamera schwebt nahe der Rohrmitte und schaut leicht umher
        let drift = if s.eye_drift { 1.0 } else { 0.0 };
        let cam = [
            0.25 * drift * (0.17 * time).sin(),
            0.2 * drift * (0.23 * time + 0.7).sin(),
            self.cam_z,
        ];
        let fwd = norm3([
            0.12 * drift * (0.11 * time + 1.1).sin() + 0.35 * look[0],
            0.1 * drift * (0.13 * time).sin() + 0.35 * look[1],
            1.0,
        ]);
        let right = norm3(cross([0.0, 1.0, 0.0], fwd));
        let up = cross(fwd, right);
        // Ansicht · Projektion (Spalten), Tiefe 0..1
        let (near, far) = (0.05f32, 200.0f32);
        let view = [
            [right[0], up[0], fwd[0], 0.0],
            [right[1], up[1], fwd[1], 0.0],
            [right[2], up[2], fwd[2], 0.0],
            [-dot3(right, cam), -dot3(up, cam), -dot3(fwd, cam), 1.0],
        ];
        let (sx, sy) = (1.0 / (tan_h * aspect), 1.0 / tan_h);
        let a = far / (far - near);
        let proj = [[sx, 0.0, 0.0, 0.0], [0.0, sy, 0.0, 0.0], [0.0, 0.0, a, 1.0], [0.0, 0.0, -near * a, 0.0]];
        let mut vp = [[0.0f32; 4]; 4];
        for c in 0..4 {
            for r in 0..4 {
                vp[c][r] = (0..4).map(|k| proj[k][r] * view[c][k]).sum();
            }
        }

        // Das ganze Rohr dreht sich wie die Kammer im klassischen Modus
        let (ca, sa) = (angle.cos(), angle.sin());
        let rot = |x: f32, y: f32| [ca * x - sa * y, sa * x + ca * y];
        let refl = s.reflectance;
        let cos_cull = (tan_h * aspect * 1.25).atan().cos();
        self.cards.clear();
        // Equalizer: jeder Stein bekommt ein Frequenzband, nach Größe (groß = Bass) oder Farbe (Rot = Bass)
        let nb = s.eq_bands.clamp(4, crate::audio::SPEC as u32) as usize;
        let mut order: Vec<usize> = (0..self.pieces.len()).collect();
        order.sort_by(|&a, &b| self.pieces[b].ext.total_cmp(&self.pieces[a].ext));
        let mut rank = vec![0usize; self.pieces.len()];
        for (r, &i) in order.iter().enumerate() {
            rank[i] = r;
        }
        // Frequenzgruppen: ausgeschaltete Gruppen zählen nicht; mit „verteilen“ teilen sich die
        // eingeschalteten Gruppen alle Steine, sonst bleiben die Steine der übrigen Gruppen ruhig
        use crate::settings::EQ_GROUP_INFO;
        let group_of = |bin: usize| EQ_GROUP_INFO.iter().position(|g| bin >= g.2 && bin < g.3).unwrap_or(0);
        let bins: Vec<usize> = (0..crate::audio::SPEC).filter(|&b| !s.eq_spread || s.eq_groups[group_of(b)]).collect();
        let nb = nb.min(bins.len().max(1));
        let eq_level = |band: usize| {
            let (a, b) = (band * bins.len() / nb, ((band + 1) * bins.len() / nb).max(band * bins.len() / nb + 1).min(bins.len()));
            let sl = &bins[a.min(b)..b];
            sl.iter()
                .map(|&k| {
                    let g = group_of(k);
                    if s.eq_groups[g] { music.spectrum[k] * s.eq_group_gain[g] } else { 0.0 }
                })
                .sum::<f32>()
                / sl.len().max(1) as f32
        };
        let n_pieces = self.pieces.len().max(1);
        for (pi, p) in self.pieces.iter().enumerate() {
            let band = if s.eq_by_color {
                ((glass_hue(p.mat.sigma) * nb as f32) as usize).min(nb - 1)
            } else {
                (rank[pi] * nb / n_pieces).min(nb - 1)
            };
            let eq = if s.eq_on && music.active && !bins.is_empty() { eq_level(band).clamp(0.0, 1.5).powf(s.eq_curve) * s.eq_strength } else { 0.0 };
            // Drehung um die eigene Achse plus Kippen um eine zweite: der Stein taumelt.
            // Höhen (Hi-Hats) lassen ihn zusätzlich zittern
            let jitter = s.dance * music.high * 0.35 * (time * 23.0 + p.life_phase * 7.0).sin();
            let wob = 0.55 * (p.phase * 0.63 + p.life_phase).sin() + jitter;
            let u = rotate(rotate(p.u0, p.axis, p.phase), p.wobble_axis, wob);
            let v = rotate(rotate(p.v0, p.axis, p.phase), p.wobble_axis, wob);
            let m = &p.mat;
            for k in -1..3 {
                let z = p.pos[2] + (((self.cam_z - p.pos[2]) / DEPTH).floor() + k as f32) * DEPTH;
                let zr = z - self.cam_z;
                if !(-1.0..=2.5 * DEPTH).contains(&zr) {
                    continue;
                }
                // Tanz zum Beat: die Welle läuft vom Betrachter in die Tiefe (etwa 30 Einheiten je Sekunde)
                let age = self.beat_age - zr.max(0.0) / 30.0;
                let pop = if age >= 0.0 && music.active { s.dance * (-age * 6.0).exp() * (1.0 - (-age * 60.0).exp()) } else { 0.0 };
                // Stoß nach außen, der zurückfedert; Pop lässt den Stein kurz größer werden
                let push = 1.0 + 0.28 * pop * (age * 18.0).cos();
                // Ein- und Ausblenden als sanftes Wachsen und Schrumpfen
                let f = p.fade * p.fade * (3.0 - 2.0 * p.fade);
                let grow = (1.0 + 0.4 * pop) * (1.0 + 0.3 * eq) * f;
                if f <= 0.001 {
                    continue;
                }
                let pos = [p.pos[0] * push, p.pos[1] * push];
                for im in &self.images {
                    let x = im.m[0] * pos[0] + im.m[1] * pos[1] + im.t[0];
                    let y = im.m[2] * pos[0] + im.m[3] * pos[1] + im.t[1];
                    let c = rot(x, y);
                    let w = [c[0], c[1], z];
                    let d = [w[0] - cam[0], w[1] - cam[1], w[2] - cam[2]];
                    let dist = dot3(d, d).sqrt();
                    // nur, was im Blickfeld liegt (großzügig wegen der Plättchengröße)
                    let ext = p.ext * grow;
                    if dist > ext * 2.0 && dot3(d, fwd) < cos_cull * dist - ext * 2.0 {
                        continue;
                    }
                    let mu = [im.m[0] * u[0] + im.m[1] * u[1], im.m[2] * u[0] + im.m[3] * u[1]];
                    let mv = [im.m[0] * v[0] + im.m[1] * v[1], im.m[2] * v[0] + im.m[3] * v[1]];
                    let ru = rot(mu[0], mu[1]);
                    let rv = rot(mv[0], mv[1]);
                    self.cards.push(Card {
                        c: [w[0], w[1], w[2], refl.powi(im.n as i32)],
                        u: [ru[0] * ext, ru[1] * ext, u[2] * ext, p.layer as f32],
                        v: [rv[0] * ext * p.half_h, rv[1] * ext * p.half_h, v[2] * ext * p.half_h, m.glint],
                        sig: [m.sigma[0], m.sigma[1], m.sigma[2], p.half_h],
                        life: [p.life_phase, p.life_speed, pop, eq],
                    });
                }
            }
        }
        self.seam_inst = self
            .seams
            .iter()
            .filter(|s| s[0] * s[0] + s[1] * s[1] < 3.2 * 3.2)
            .map(|s| {
                let c = rot(s[0], s[1]);
                Seam { p: [c[0], c[1], refl.powi(s[2] as i32), 0.0] }
            })
            .collect();

        let day = [1.0, 0.985, 0.96];
        let bulb = [1.0, 0.8, 0.56];
        let lc = [0, 1, 2].map(|i| day[i] + (bulb[i] - day[i]) * s.warmth);
        let mut lines = self.lines;
        for l in lines.iter_mut().take(self.nlines as usize) {
            l[3] = 0.0;
        }
        TunnelU {
            view_proj: vp,
            cam: [cam[0], cam[1], cam[2], angle],
            right: [right[0], right[1], right[2], tan_h * aspect],
            up: [up[0], up[1], up[2], tan_h],
            fwd: [fwd[0], fwd[1], fwd[2], 9.0],
            lines,
            misc: [self.nlines as f32, refl, 1.6, 1.6],
            light: [lc[0], lc[1], lc[2], s.hotspot],
            // OLED: reinere Glasfarben
            mode: [if s.tunnel_dark { 1.0 } else { 0.0 }, 0.95, 2.6 + if s.oled_on { 1.4 * s.oled_vivid } else { 0.0 }, time],
            // Blitze: Schlag und Drop mit der eingestellten Stärke
            music: [music.bass, music.mid, music.high, self.beat_env * s.flash_strength],
            music2: [music.left, music.right, if s.stereo_on && music.active { s.stereo_strength } else { 0.0 }, self.flash * s.flash_strength],
            // Der Fokus atmet mit dem Bass leicht nach vorn
            dof: [3.6 + 0.6 * (0.13 * time).sin() - 0.8 * music.bass, s.dof, 0.0, 0.0],
            trail: [1.6 * s.trail_len, s.trails, s.trail_base, s.flash_strength],
            cool: [s.theme_cool[0], s.theme_cool[1], s.theme_cool[2], music.loud],
            // Ohne Musik bleibt das Thema aus
            hot: [s.theme_hot[0], s.theme_hot[1], s.theme_hot[2], if music.active { s.theme } else { 0.0 }],
        }
    }
}

#[cfg(test)]
mod stay_test {
    use super::*;
    use crate::settings::Mirror;

    #[test]
    fn stones_stay_in_cell() {
        let lib = crate::pieces::Library::load(&crate::pieces::asset_dir().unwrap()).unwrap();
        let mut rng = Rng::new(3);
        let mut t = Tunnel::new(&lib, &mut rng);
        let mut s = Settings::default();
        s.tunnel = true;
        let mirrors = [Mirror::Tri60, Mirror::Square, Mirror::Tri45, Mirror::Tri30];
        let dt = 1.0 / 60.0;
        let mut worst = 0usize;
        for f in 0..(120.0 / dt) as usize {
            s.mirror = mirrors[(f / 300) % 4];
            t.set_mirror(s.mirror);
            if f % 9 == 0 {
                let a = f as f32 * 0.37;
                t.jolt([1.5 * a.cos(), 1.5 * a.sin()], &mut rng);
            }
            t.sync(&lib, &s, &mut rng);
            t.advance(&s, dt, Levels::default());
            let out = t.pieces.iter().filter(|p| !t.inside([p.pos[0] * 0.98, p.pos[1] * 0.98]) && !t.inside([p.pos[0], p.pos[1]])).count();
            if f % 300 == 299 {
                worst = worst.max(out);
            }
        }
        let (stay, all) = t.counts();
        eprintln!("Tunnel: {stay} Steine ({all} mit ausblendenden), höchstens {worst} außerhalb der Zelle");
        assert_eq!(worst, 0);
    }
}
